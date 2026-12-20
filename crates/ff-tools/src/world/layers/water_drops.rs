//! The ledger of villages dropped as across water:
//! `data/world_source/corrections/villages_across_water.jsonl`.
//!
//! A run of `osm-villages --water` decides which towns are across wide water
//! from the road and writes its verdicts here. Every run of `osm-villages`,
//! with or without the water files, leaves out a village whose leg and node
//! id are in the ledger, so a re-read of the villages layer cannot bring a
//! dropped town back. A new town across water is only caught by a run with
//! the water files.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::town_water::Kind;
use crate::util::Result;

/// Names the rule that wrote a record, so a later change to the rule can
/// tell its own records from older ones.
pub const RULE: &str = "town-water-1: a quarter mile of water on the line, no way across by \
                        land or bridge, and no road bridge over it, within 4 miles";

/// One village left out because it is across water from the road.
#[derive(Debug, Clone, PartialEq)]
pub struct Drop {
    pub leg: String,
    pub name: String,
    pub node: i64,
    pub kind: Kind,
    pub water: String,
    pub span_mi: f64,
    pub crossing_mi: Option<f64>,
}

pub fn path() -> PathBuf {
    crate::world::source_root()
        .join("corrections")
        .join("villages_across_water.jsonl")
}

/// The ledger's lines, as `(leg, node)` keys and the raw records.
#[derive(Debug, Default)]
pub struct Ledger {
    keys: HashSet<(String, i64)>,
    lines: Vec<(String, Value)>,
}

impl Ledger {
    /// Reads the ledger; a missing file is an empty ledger.
    pub fn read(path: &Path) -> Result<Self> {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Ok(Self::default());
        };
        let mut ledger = Self::default();
        for (i, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let v: Value = serde_json::from_str(line)
                .map_err(|e| format!("{}:{}: {e}", path.display(), i + 1))?;
            let leg = v.get("leg").and_then(Value::as_str);
            let node = v.get("osm_node").and_then(Value::as_i64);
            let (Some(leg), Some(node)) = (leg, node) else {
                return Err(format!(
                    "{}:{}: a record needs leg and osm_node",
                    path.display(),
                    i + 1
                ));
            };
            ledger.keys.insert((leg.to_string(), node));
            ledger.lines.push((leg.to_string(), v));
        }
        Ok(ledger)
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Whether the ledger leaves out this node on this leg.
    pub fn holds(&self, leg: &str, node: i64) -> bool {
        self.keys.contains(&(leg.to_string(), node))
    }

    /// The ledger after a water run: the records of the legs it ran are
    /// replaced by its own verdicts, and every other leg's records stay.
    pub fn rewritten(&self, ran: &HashSet<String>, drops: &[Drop], planet: &str) -> String {
        let mut by_leg: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        for (leg, v) in &self.lines {
            if !ran.contains(leg) {
                by_leg.entry(leg.clone()).or_default().push(v.clone());
            }
        }
        for d in drops {
            by_leg.entry(d.leg.clone()).or_default().push(json!({
                "leg": d.leg,
                "name": d.name,
                "osm_node": d.node,
                "water_kind": d.kind.word(),
                "water": d.water,
                "width_mi": (d.span_mi * 100.0).round() / 100.0,
                "nearest_bridge_mi": d.crossing_mi.map(|c| (c * 100.0).round() / 100.0),
                "planet": planet,
                "rule": RULE,
            }));
        }
        let mut out = String::new();
        for (_, mut rows) in by_leg {
            rows.sort_by_key(|v| v.get("osm_node").and_then(Value::as_i64).unwrap_or(0));
            for v in rows {
                out.push_str(&v.to_string());
                out.push('\n');
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drop(leg: &str, node: i64) -> Drop {
        Drop {
            leg: leg.into(),
            name: "Hope".into(),
            node,
            kind: Kind::Bay,
            water: "Turnagain Arm".into(),
            span_mi: 4.434,
            crossing_mi: Some(5.16),
        }
    }

    #[test]
    fn a_water_run_replaces_only_the_legs_it_ran() {
        let first = Ledger::default().rewritten(
            &HashSet::from(["a:b".to_string(), "c:d".to_string()]),
            &[drop("a:b", 1), drop("c:d", 2)],
            "2026-11-16",
        );
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ledger.jsonl");
        std::fs::write(&file, &first).unwrap();
        let ledger = Ledger::read(&file).unwrap();
        assert!(ledger.holds("a:b", 1) && ledger.holds("c:d", 2));
        // A later run over a:b alone that drops nothing there keeps c:d.
        let second = ledger.rewritten(&HashSet::from(["a:b".to_string()]), &[], "2026-11-30");
        std::fs::write(&file, &second).unwrap();
        let ledger = Ledger::read(&file).unwrap();
        assert!(!ledger.holds("a:b", 1));
        assert!(ledger.holds("c:d", 2));
    }
}
