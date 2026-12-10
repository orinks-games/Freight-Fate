//! Folding a batch of fresh approach rows into the committed file without
//! losing a chain, and the guard that refuses a write that would lose one.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::chain_match::apply_match;
use super::screen::SCREEN_REFUSAL_PREFIX;
use crate::pyjson::{Object, Value};
use crate::pyobj;
use crate::util::Result;

/// One freshly built row and whether routing was attempted for it.
#[derive(Clone, Debug)]
pub struct FreshRow {
    pub id: String,
    pub row: Value,
    pub attempted: bool,
    /// The endpoint the re-sweep replaced for lying across a border or a
    /// provincial or state line (`ApproachTarget::left_across_a_line`).
    pub left_across_a_line: Option<String>,
    /// The street detail recovered for the committed chain of a facility
    /// whose chain predates the street detail (`chain_match.rs`), applied
    /// when the merge keeps that chain.
    pub matched: Option<Value>,
}

/// What a merge did, for the `generated.merge` block.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MergeSummary {
    pub new_geometry: i64,
    pub kept_turn_level: i64,
    pub refreshed: i64,
    pub kept: i64,
    pub added: i64,
    pub rebuilt: i64,
    pub stale: i64,
    pub demoted: i64,
    /// Chains dropped because the endpoint they led to is now refused, or
    /// was replaced for lying across a border or a state line.
    pub refused: i64,
    /// Kept chains given street detail read back off the map, and kept
    /// chains whose streets could not be found again.
    pub matched: i64,
    pub match_failed: i64,
    /// Kept chains from an older bake, by why this run's fresh route for
    /// the facility failed: they were never checked against the rules of
    /// the router that made this run (one-way streets among them).
    pub kept_why: BTreeMap<String, i64>,
}

impl MergeSummary {
    /// The chains this merge took away on purpose, each for a stated fact.
    pub fn dropped_on_purpose(&self) -> usize {
        usize::try_from(self.demoted + self.refused).unwrap_or(0)
    }
}

impl MergeSummary {
    /// The `generated.merge` block, in the committed file's shape.
    pub fn to_value(&self, accessed: &str, batch_states: &[String]) -> Value {
        let mut o = pyobj! {
            "accessed" => accessed,
            "batch_states" => Value::Array(batch_states.iter().map(|s| Value::from(s.as_str())).collect()),
            "new_geometry" => self.new_geometry,
            "kept_turn_level" => self.kept_turn_level,
            "refreshed" => self.refreshed,
            "kept" => self.kept,
            "added" => self.added,
        };
        if self.rebuilt > 0 || self.stale > 0 {
            // Only a batch that met a re-swept endpoint reports these.
            o.insert("rebuilt_to_new_endpoint", self.rebuilt.into());
            o.insert("stale_chain_kept", self.stale.into());
        }
        if self.demoted > 0 {
            o.insert("chain_dropped_truck_banned", self.demoted.into());
        }
        if self.refused > 0 {
            o.insert("chain_dropped_endpoint_refused", self.refused.into());
        }
        if self.matched > 0 || self.match_failed > 0 {
            o.insert("kept_chain_street_detail_matched", self.matched.into());
            o.insert("kept_chain_street_match_failed", self.match_failed.into());
        }
        if !self.kept_why.is_empty() {
            let mut why = Object::new();
            for (k, v) in &self.kept_why {
                why.insert(k.clone(), Value::from(*v));
            }
            o.insert("kept_turn_level_fresh_route_failed", Value::Object(why));
        }
        Value::Object(o)
    }
}

fn is_turn_level(row: &Value) -> bool {
    row.get("turn_level") == Some(&Value::Bool(true))
}

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Whether the prior chain was routed to the endpoint the facility has NOW:
/// a row copies its endpoint's name and source note when it is built, and
/// the endpoint re-sweep rewrites both when it replaces an endpoint.
pub fn chain_is_current(old: &Value, fresh: &Value) -> bool {
    text(old, "endpoint_name") == text(fresh, "endpoint_name")
        && text(old, "source_note") == text(fresh, "source_note")
}

fn with_fields(old: &Value, fields: Vec<(&str, Value)>) -> Value {
    let mut o = old.as_object().cloned().unwrap_or_default();
    for (k, v) in fields {
        o.insert(k, v);
    }
    Value::Object(o)
}

/// Fold a batch of fresh rows into the committed row map.
///
/// `owned` says which committed rows this run answers for (the facilities of
/// the selected cities, narrowed by `--only-ids`); every other row is kept
/// untouched and in place. An owned row the batch no longer builds is
/// dropped: the world retired the facility, or it has no endpoint or local
/// approach row to build from (as in the Python tool). Per owned facility,
/// in order:
///
/// 1. not in the old file: added;
/// 2. the fresh row is turn level: taken;
/// 3. the old row was turn level and the fresh failure is `truck_banned`:
///    the fresh row is taken (the one case where a chain is taken away: a
///    way signed against trucks is a fact about the road);
/// 4. the old row was turn level and the endpoint is now refused by the
///    freight-site screen: the fresh row is taken. The chain led to a site
///    that is not this facility's (a passenger rail yard, another city's
///    yard), so keeping it keeps the untrue streets. The same when the old
///    chain leads to an endpoint the re-sweep replaced for lying across a
///    border or a provincial or state line, whatever became of the re-route:
///    a stale chain is kept elsewhere because it still ends in the right
///    town, and this one does not;
/// 5. the old row was turn level otherwise: kept (with a `stale_endpoint`
///    note when its endpoint was replaced and the new one was tried and not
///    reached), taking only this run's exit chains;
/// 6. attempted, or a chainless row whose sourced endpoint was replaced
///    inside the batch's provinces: the fresh row is taken;
/// 7. otherwise the old row is kept.
///
/// In step 5 a chain baked before the street detail takes the detail the
/// router read back off the map for it (`FreshRow::matched`, see
/// `chain_match.rs`); the chain's streets and miles never change.
pub fn merge_existing(
    old: &Object,
    fresh: &[FreshRow],
    owned: &dyn Fn(&str, &Value) -> bool,
    accessed: &str,
    batch_states: &BTreeSet<String>,
) -> (Object, MergeSummary) {
    let by_id: HashMap<&str, &FreshRow> = fresh.iter().map(|f| (f.id.as_str(), f)).collect();
    let mut summary = MergeSummary::default();
    let mut out = Object::new();
    for (key, old_row) in old.iter() {
        if !owned(key, old_row) {
            out.insert(key.clone(), old_row.clone());
            continue;
        }
        let Some(f) = by_id.get(key.as_str()) else {
            continue; // the world no longer has it
        };
        let record = &f.row;
        let kept = if record.get("turn_level") == Some(&Value::Bool(true)) {
            summary.new_geometry += 1;
            if is_turn_level(old_row) && !chain_is_current(old_row, record) {
                summary.rebuilt += 1;
            }
            record.clone()
        } else if is_turn_level(old_row) && text(record, "route_failure") == "truck_banned" {
            summary.demoted += 1;
            record.clone()
        } else if is_turn_level(old_row)
            && (text(record, "route_failure").starts_with(SCREEN_REFUSAL_PREFIX)
                || f.left_across_a_line.as_deref() == Some(text(old_row, "endpoint_name")))
        {
            summary.refused += 1;
            record.clone()
        } else if is_turn_level(old_row) {
            let mut row = old_row.clone();
            if f.attempted && !chain_is_current(old_row, record) {
                row = with_fields(
                    &row,
                    vec![(
                        "stale_endpoint",
                        Value::Object(pyobj! {
                            "leads_to" => text(old_row, "endpoint_name"),
                            "endpoint_now" => text(record, "endpoint_name"),
                            "rebuild_failed" => text(record, "fallback_reason"),
                            "accessed" => accessed,
                        }),
                    )],
                );
                summary.stale += 1;
            }
            if let Some(chains) = record.get("exit_chains") {
                let failed = record
                    .get("exit_chains_failed")
                    .cloned()
                    .unwrap_or_else(|| Value::Array(Vec::new()));
                row = with_fields(
                    &row,
                    vec![
                        ("exit_chains", chains.clone()),
                        ("exit_chains_failed", failed),
                    ],
                );
            }
            if let Some(found) = &f.matched {
                if found.get("failure").is_some() {
                    summary.match_failed += 1;
                } else {
                    summary.matched += 1;
                }
                row = apply_match(&row, found);
            }
            summary.kept_turn_level += 1;
            let why = match text(record, "route_failure") {
                "" if f.attempted => "fresh_route_not_turn_level",
                "" => "not_attempted",
                why => why,
            };
            *summary.kept_why.entry(why.to_string()).or_insert(0) += 1;
            row
        } else if f.attempted
            || (batch_states.contains(text(record, "state"))
                && record.get("endpoint_source_backed") == Some(&Value::Bool(true))
                && text(old_row, "endpoint_name") != text(record, "endpoint_name"))
        {
            summary.refreshed += 1;
            record.clone()
        } else {
            summary.kept += 1;
            old_row.clone()
        };
        out.insert(key.clone(), kept);
    }
    for f in fresh {
        if !old.contains_key(&f.id) {
            out.insert(f.id.clone(), f.row.clone());
            summary.added += 1;
        }
    }
    (out, summary)
}

/// Turn-level counts before and after a merge over the facilities both maps
/// know, so a facility the world retired does not read as a lost chain.
pub fn shared_turn_level(old: &Object, merged: &Object) -> (usize, usize) {
    let (mut before, mut after) = (0, 0);
    for (key, row) in old.iter() {
        if let Some(now) = merged.get(key) {
            before += usize::from(is_turn_level(row));
            after += usize::from(is_turn_level(now));
        }
    }
    (before, after)
}

/// Refuses a write in which a facility both files know lost its chain, past
/// the `on_purpose` chains the merge dropped for a stated fact (a way signed
/// against trucks, an endpoint the screen now refuses).
pub fn shared_turn_level_guard(old: &Object, merged: &Object, on_purpose: usize) -> Result<()> {
    let (before, after) = shared_turn_level(old, merged);
    if after + on_purpose < before {
        return Err(format!(
            "refusing to write: a facility lost its turn-level chain in the merge \
             ({before} before, {after} after)"
        ));
    }
    Ok(())
}
