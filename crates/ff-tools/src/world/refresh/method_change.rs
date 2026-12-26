//! A method-change record: one line in the resolutions file that accepts,
//! on a sample, the flags a change in how a layer is read raises, where a
//! flag-by-flag check is not the right tool.
//!
//! The 2026-12-24 exit read is the case it was made for. Each carriageway's
//! exits and signs were read apart for the first time, so nearly every
//! exit's signs changed and many exits lost the side the driver never
//! passed: about 12,000 flags, each the read's doing, not the map's. Two
//! readers checked them on samples instead.
//!
//! The record is narrow by construction. It covers only the exits layer,
//! only `name-changed`, `exit-gone` and `exit-renumbered`, and only flags where the base
//! record carries no `ways` key and the refreshed leg reads its exits by
//! way ([`super::rules::Flag::first_directed`]). Once the map carries
//! `ways`, no later monthly change can match. A per-flag resolution and a
//! ledger pin both come first, so a refused reading still fails the gate.

use serde_json::{Map, Value};

use super::rules::{self, Flag};
use crate::util::Result;

/// The value `kind` takes on a method-change line.
pub const KIND: &str = "method-change";

/// The rules a method change may speak for.
const RULES: [&str; 3] = [
    rules::NAME_CHANGED.name,
    rules::EXIT_GONE.name,
    rules::EXIT_RENUMBERED.name,
];

#[derive(Debug, Clone)]
pub struct MethodChange {
    pub date: String,
    pub rules: Vec<String>,
}

impl MethodChange {
    /// Whether this record speaks for `flag`.
    pub fn covers(&self, flag: &Flag) -> bool {
        flag.first_directed && self.rules.iter().any(|r| r == flag.rule.name)
    }
}

/// Parse one method-change line. Every field is required: what it covers,
/// why, the samples it rests on and two different readers.
pub fn parse(raw: &Map<String, Value>) -> Result<MethodChange> {
    let text = |k: &str| {
        raw.get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("a method change needs `{k}`"))
    };
    if text("layer")? != "exits" {
        return Err("a method change covers only the exits layer".into());
    }
    if text("state")? != "confirmed" {
        return Err("a method change is recorded confirmed, or not at all".into());
    }
    for k in ["date", "reason", "ruled_by", "reader", "second_reader"] {
        text(k)?;
    }
    if text("reader")? == text("second_reader")? {
        return Err("the second reader must be someone other than the first".into());
    }
    let list = |k: &str| -> Result<Vec<String>> {
        let items: Vec<String> = raw
            .get(k)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        if items.is_empty() {
            return Err(format!("a method change needs `{k}`, a list"));
        }
        Ok(items)
    };
    list("samples")?;
    let rules = list("rules")?;
    if let Some(r) = rules.iter().find(|r| !RULES.contains(&r.as_str())) {
        return Err(format!(
            "a method change speaks only for {}, not {r}",
            RULES.join(" and ")
        ));
    }
    Ok(MethodChange {
        date: text("date")?.to_string(),
        rules,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn record() -> Map<String, Value> {
        let Value::Object(o) = json!({
            "kind": KIND, "layer": "exits", "rules": ["name-changed", "exit-gone", "exit-renumbered"],
            "state": "confirmed", "date": "2026-12-24",
            "reason": "Each carriageway's exits read apart for the first time.",
            "ruled_by": "Orinks", "samples": ["brief-c/second-reader.md"],
            "reader": "Claude (Opus 5.5)", "second_reader": "Claude (Opus 5.5, separate session)",
        }) else {
            unreachable!()
        };
        o
    }

    #[test]
    fn a_method_change_needs_every_field_and_two_readers() {
        assert!(parse(&record()).is_ok());
        for key in ["reason", "ruled_by", "samples", "second_reader", "date"] {
            let mut r = record();
            r.remove(key);
            assert!(parse(&r).is_err(), "{key}");
        }
        let mut same = record();
        same.insert("second_reader".into(), json!("Claude (Opus 5.5)"));
        assert!(parse(&same).is_err());
    }

    #[test]
    fn a_method_change_stays_on_exits_and_its_three_rules() {
        let mut lanes = record();
        lanes.insert("layer".into(), json!("lanes"));
        assert!(parse(&lanes).is_err());
        let mut limits = record();
        limits.insert("rules".into(), json!(["drop-10-mph"]));
        assert!(parse(&limits).is_err());
        let mut open = record();
        open.insert("state".into(), json!("open"));
        assert!(parse(&open).is_err());
    }
}
