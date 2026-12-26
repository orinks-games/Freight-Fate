//! The refresh gate: compare a refreshed `world_source` tree with the one
//! before it, leg by leg, and list every flag (refresh gate plan, Parts 3
//! and 4).
//!
//! It judges the source tree, not the loaded game. The game's loader drops
//! zones a truck crosses in under six seconds, so a wrong short zone would
//! be invisible in the loaded map and come back the moment that rule
//! changes.
//!
//! Pins: a flag on a stretch a corrections ledger holds is not open; the
//! ledger already decided that stretch. Any ledger record is a pin, whatever
//! its `kind` or `verdict`, but only for the flags its ledger's row in
//! [`LEDGERS`] says it covers ([`Covers`]): a pin holds one layer. Resolutions:
//! a flag the resolutions file has decided takes that state, except that a
//! refused reading found again fails the run ([`Status::StillShips`]).

use std::collections::BTreeMap;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::layers::{Covers, LEDGERS, RESOLUTIONS_FILE};
use super::legview as lv;
use super::method_change::MethodChange;
use super::resolution::{self, FlagState, Resolution};
use super::rules::{self, Flag};
use super::tree::Tree;
use crate::util::Result;

/// A stretch of one leg a corrections ledger holds.
#[derive(Debug, Clone)]
pub struct Pin {
    pub ledger: &'static str,
    pub covers: Covers,
    pub leg: String,
    pub from_mi: f64,
    pub to_mi: f64,
    /// The exit number an exit sign record holds.
    pub exit_ref: Option<String>,
}

impl Pin {
    /// Whether this pin excuses `flag`: same leg, a flag its ledger covers,
    /// and inside its span (an exit sign pin goes by exit number instead).
    pub fn covers(&self, flag: &Flag) -> bool {
        let inside = self.from_mi <= flag.from_mi + 0.1 && flag.to_mi <= self.to_mi + 0.1;
        let name_changed = flag.rule.name == rules::NAME_CHANGED.name;
        self.leg == flag.leg
            && match self.covers {
                Covers::Layer(layer) => flag.rule.layer == layer && inside,
                Covers::ExitSign => {
                    name_changed && flag.exit.is_some() && flag.exit == self.exit_ref
                }
                Covers::PlaceName => name_changed && flag.exit.is_none() && inside,
                Covers::KeptExit => {
                    (name_changed || flag.rule.name == rules::EXIT_GONE.name)
                        && flag.exit.is_some()
                        && flag.exit == self.exit_ref
                }
                Covers::Nothing => false,
            }
    }
}

/// The ledger that could hold the old value against `flag`, if any.
pub fn ledger_for(flag: &Flag) -> Option<&'static str> {
    LEDGERS
        .iter()
        .find(|l| {
            let probe = Pin {
                ledger: l.file,
                covers: l.covers,
                leg: flag.leg.clone(),
                from_mi: f64::NEG_INFINITY,
                to_mi: f64::INFINITY,
                exit_ref: flag.exit.clone(),
            };
            probe.covers(flag)
        })
        .map(|l| l.file)
}

/// How far either side of a point record (`at_mi`) its pin reaches.
const POINT_PIN_MI: f64 = 0.25;

/// Every ledger record of the tree, as a pin.
pub fn pins(tree: &Tree) -> Result<Vec<Pin>> {
    let mut out = Vec::new();
    for ledger in LEDGERS {
        let Some(text) = tree.read(&format!("corrections/{}", ledger.file))? else {
            continue;
        };
        for (n, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let r: Value = serde_json::from_str(line)
                .map_err(|e| format!("corrections/{}:{}: {e}", ledger.file, n + 1))?;
            let Some(leg) = r.get("leg").and_then(Value::as_str) else {
                continue;
            };
            let num = |k: &str| r.get(k).and_then(Value::as_f64);
            let (from_mi, to_mi) = match (num("from_mi"), num("to_mi"), num("at_mi")) {
                (Some(a), Some(b), _) => (a, b),
                (_, _, Some(m)) => (m - POINT_PIN_MI, m + POINT_PIN_MI),
                _ => (0.0, f64::INFINITY),
            };
            out.push(Pin {
                ledger: ledger.file,
                covers: ledger.covers,
                leg: leg.to_string(),
                from_mi,
                to_mi,
                // An exit sign record names its exit; a kept exit record
                // holds the whole old exit, number and all.
                exit_ref: r
                    .get("exit_ref")
                    .or_else(|| r.get("exit").and_then(|e| e.get("exit_ref")))
                    .and_then(Value::as_str)
                    .map(|s| s.split_whitespace().collect()),
            });
        }
    }
    Ok(out)
}

/// Where a flag stands after pins and resolutions.
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// A corrections ledger holds this stretch.
    Pinned(&'static str),
    State(FlagState),
    /// The flag was resolved as refused (rejected, or kept with no
    /// source), yet the refreshed map still holds the refused reading: a
    /// resolution records a verdict, and only a ledger pin keeps the old
    /// value. Fails the run on any rule. Names the ledger that can hold the
    /// old value, when one can.
    StillShips(FlagState, Option<&'static str>),
    /// A method-change record of this date accepts the flag on a sample
    /// (see [`super::method_change`]).
    MethodChange(String),
}

impl Status {
    pub fn word(&self) -> String {
        match self {
            Status::Pinned(l) => format!("pinned by {l}"),
            Status::MethodChange(d) => format!("accepted by the {d} method change"),
            Status::State(s) => s.word().to_string(),
            Status::StillShips(s, Some(l)) => format!(
                "{}, but the map still holds the refused reading; pin the old value in {l}",
                s.word()
            ),
            Status::StillShips(s, None) => format!(
                "{}, but the map still holds the refused reading, and no corrections ledger \
                 holds this layer yet; the layer tool must keep the old value",
                s.word()
            ),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Found {
    pub id: String,
    pub flag: Flag,
    pub status: Status,
}

impl Found {
    /// A blocking rule whose flag is still open, or a refused reading the
    /// map still holds (on any rule: a person's verdict says it is wrong).
    pub fn fails(&self) -> bool {
        match self.status {
            Status::State(s) => self.flag.rule.blocking && s.blocks(),
            Status::StillShips(..) => true,
            Status::Pinned(_) | Status::MethodChange(_) => false,
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "rule": self.flag.rule.name,
            "layer": self.flag.rule.layer,
            "blocking": self.flag.rule.blocking,
            "leg": self.flag.leg,
            "from_mi": self.flag.from_mi,
            "to_mi": self.flag.to_mi,
            "reading": self.flag.reading,
            "was": self.flag.was,
            "status": self.status.word(),
        })
    }
}

pub fn flag_id(f: &Flag) -> String {
    let key = format!("{}|{}|{}|{:.1}", f.rule.name, f.leg, f.reading, f.from_mi);
    let digest = Sha256::digest(key.as_bytes());
    digest.iter().take(5).map(|b| format!("{b:02x}")).collect()
}

/// One leg's changed miles, for the biggest-changes table.
#[derive(Debug, Clone, Default)]
pub struct LegChange {
    pub leg: String,
    pub state: String,
    pub highway: String,
    pub limit_mi: f64,
    pub lane_mi: f64,
}

#[derive(Debug, Default)]
pub struct Stats {
    pub legs: usize,
    pub new_legs: Vec<String>,
    pub gone_legs: Vec<String>,
    /// Legs whose `corridor` key changed, by key.
    pub legs_changed: BTreeMap<String, usize>,
    pub road_mi: f64,
    pub limit_changed_mi: f64,
    pub lane_changed_mi: f64,
    pub postings: usize,
    pub postings_agency: usize,
    pub postings_assumed: usize,
    pub changes: Vec<LegChange>,
}

pub struct GateResult {
    pub base: String,
    pub new: String,
    pub found: Vec<Found>,
    pub stats: Stats,
    pub pins: usize,
}

impl GateResult {
    pub fn failing(&self) -> usize {
        self.found.iter().filter(|f| f.fails()).count()
    }
}

/// The corridor keys whose change share the report gives.
const SHARE_KEYS: &[&str] = &[
    "speed_limits",
    "interchanges",
    "lane_segments",
    "restrictions",
    "landmarks",
];

/// A layer's records with their `source` notes dropped: a re-read restamps
/// every note with the new planet date, which is not a change of value.
fn values(rows: &[Value]) -> Vec<Value> {
    fn strip(v: &Value) -> Value {
        match v {
            Value::Object(m) => Value::Object(
                m.iter()
                    .filter(|(k, _)| k.as_str() != "source")
                    .map(|(k, v)| (k.clone(), strip(v)))
                    .collect(),
            ),
            Value::Array(a) => Value::Array(a.iter().map(strip).collect()),
            other => other.clone(),
        }
    }
    rows.iter().map(strip).collect()
}

fn changed_miles(base: &Value, new: &Value) -> (f64, f64) {
    let total = lv::miles(new);
    let (bp, np) = (lv::postings(base), lv::postings(new));
    let (bl, nl) = (lv::lanes(base), lv::lanes(new));
    let mut limit = 0.0;
    let mut lane = 0.0;
    for m in lv::samples(total) {
        let (b, n) = (lv::posting_at(&bp, m), lv::posting_at(&np, m));
        let differs = match (b, n) {
            (Some(b), Some(n)) => b.sample.mph != n.sample.mph || b.sample.hgv != n.sample.hgv,
            (None, None) => false,
            _ => true,
        };
        if differs {
            limit += lv::STEP_MI;
        }
        if lv::lanes_at(&bl, m) != lv::lanes_at(&nl, m) {
            lane += lv::STEP_MI;
        }
    }
    (limit, lane)
}

/// Run every rule over every leg of `new`, against the same leg in `base`.
pub fn compare(base: &Tree, new: &Tree) -> Result<GateResult> {
    let pins = pins(new)?;
    let label = format!("corrections/{RESOLUTIONS_FILE}");
    let (resolutions, methods) = match new.read(&label)? {
        Some(text) => (
            resolution::parse(&text, &label)?,
            resolution::method_changes(&text, &label)?,
        ),
        None => (Vec::new(), Vec::new()),
    };
    let mut flags: Vec<Flag> = Vec::new();
    let mut stats = Stats::default();
    let mut shards = base.shards()?;
    shards.extend(new.shards()?);
    shards.sort();
    shards.dedup();
    for shard in shards {
        let old: BTreeMap<String, Value> = base
            .legs(&shard)?
            .into_iter()
            .map(|l| (lv::leg_id(&l), l))
            .collect();
        let legs = new.legs(&shard)?;
        let ids: std::collections::HashSet<String> = legs.iter().map(lv::leg_id).collect();
        stats
            .gone_legs
            .extend(old.keys().filter(|k| !ids.contains(*k)).cloned());
        for leg in &legs {
            let id = lv::leg_id(leg);
            let prior = old.get(&id);
            stats.legs += 1;
            stats.road_mi += lv::miles(leg);
            for p in lv::postings(leg) {
                stats.postings += 1;
                if p.agency() {
                    stats.postings_agency += 1;
                }
                if p.sample.source.to_lowercase().contains("assumed") {
                    stats.postings_assumed += 1;
                }
            }
            rules::speed_limits(prior, leg, &mut flags);
            rules::lanes(prior, leg, &mut flags);
            rules::restrictions(prior, leg, &mut flags);
            rules::exits_stops_names(prior, leg, &mut flags);
            let Some(prior) = prior else {
                stats.new_legs.push(id);
                continue;
            };
            for key in SHARE_KEYS {
                if values(lv::corridor(prior, key)) != values(lv::corridor(leg, key)) {
                    *stats.legs_changed.entry(key.to_string()).or_default() += 1;
                }
            }
            let (limit_mi, lane_mi) = changed_miles(prior, leg);
            stats.limit_changed_mi += limit_mi;
            stats.lane_changed_mi += lane_mi;
            if limit_mi + lane_mi > 0.0 {
                stats.changes.push(LegChange {
                    leg: id,
                    state: lv::state_at(leg, 0.0),
                    highway: lv::highway(leg).to_string(),
                    limit_mi,
                    lane_mi,
                });
            }
        }
    }
    stats
        .changes
        .sort_by(|a, b| (b.limit_mi + b.lane_mi).total_cmp(&(a.limit_mi + a.lane_mi)));
    let found = flags
        .into_iter()
        .map(|flag| {
            let status = status_with(&flag, &pins, &resolutions, &methods);
            Found {
                id: flag_id(&flag),
                flag,
                status,
            }
        })
        .collect();
    Ok(GateResult {
        base: base.describe(),
        new: new.describe(),
        found,
        stats,
        pins: pins.len(),
    })
}

/// A flag's standing with no method-change record.
#[cfg(test)]
pub fn status(flag: &Flag, pins: &[Pin], resolutions: &[Resolution]) -> Status {
    status_with(flag, pins, resolutions, &[])
}

/// A flag's standing: a resolution decides it first, then a pin, then a
/// method-change record.
pub fn status_with(
    flag: &Flag,
    pins: &[Pin],
    resolutions: &[Resolution],
    methods: &[MethodChange],
) -> Status {
    if let Some(r) = resolutions.iter().find(|r| {
        r.covers(
            flag.rule.name,
            &flag.leg,
            &flag.reading,
            flag.from_mi,
            flag.to_mi,
        )
    }) {
        // A flag is about a reading the refreshed map holds, so a refused
        // reading found again is one that would ship.
        if r.state.refused() {
            return Status::StillShips(r.state, ledger_for(flag));
        }
        return Status::State(r.state);
    }
    // A pin covers a flag of its own layer that lies inside its span. A
    // lost pin is the pin's own alarm; the pin cannot excuse it.
    if flag.rule.name != rules::AGENCY_DIFFERS.name {
        if let Some(p) = pins.iter().find(|p| p.covers(flag)) {
            return Status::Pinned(p.ledger);
        }
    }
    if let Some(m) = methods.iter().find(|m| m.covers(flag)) {
        return Status::MethodChange(m.date.clone());
    }
    Status::State(FlagState::Open)
}
