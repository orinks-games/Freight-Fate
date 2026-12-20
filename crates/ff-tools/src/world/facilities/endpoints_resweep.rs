//! The re-sweep: re-judge a city's kept facility endpoints instead of
//! rebuilding them.
//!
//! * A sourced endpoint whose own object still passes the screen is kept byte
//!   for byte apart from the verdict, and its object is reserved: it is never
//!   replaced by a worse one and never lost. A row this matcher wrote itself
//!   (it carries `match_kind`) must also still state the facility's trade
//!   under the matcher, so a rule that turns out too broad can be tightened
//!   and re-judged by a re-run.
//!   It must also not have become another city's site: across the national
//!   border, or across a provincial or state line and nearer a city there.
//! * A sourced endpoint that fails is replaced when the matcher finds a
//!   candidate. When it finds none the row keeps its endpoint and carries the
//!   verdict (`endpoint_screen: refused` and the sentence why).
//! * A representative fallback takes a candidate when there is one.
//! * An estimated row (owner ruling, 2026-09-16) is never touched.
//! * A facility with no row yet is an unfilled fallback.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use super::common::Target;
use super::endpoints::{another_citys_site, assign, crosses_border, no_endpoint_reason, Candidate};
use super::endpoints_record::{fallback_record, sourced_record};
use super::matcher::match_roles;
use super::screen::{screen_endpoint, BORDER_REFUSAL, MATCHER_REFUSAL, STATE_LINE_REFUSAL};
use crate::pyjson::{Object, Value};
use crate::pyobj;

/// Counts by outcome: `kept_passing`, `replaced`, `filled_fallback`,
/// `refused_unreplaced`, `fallback_unfilled`, `estimated_untouched` and
/// `trade_assumed` (a new row whose trade the matcher assumed).
pub type Summary = BTreeMap<&'static str, i64>;

/// One city's share of a re-sweep.
pub struct CityInput<'a> {
    pub targets: &'a [Target],
    /// The city's existing rows by facility id.
    pub existing: &'a BTreeMap<String, Object>,
    /// The city's candidates, already screened against the border.
    pub cands: &'a [Candidate],
    /// The re-read tags of the existing rows' objects, by `source_ref`.
    pub object_tags: &'a HashMap<String, Vec<(String, String)>>,
    /// The national border segments near the city.
    pub border: &'a [[(f64, f64); 2]],
    /// The provincial or state line segments near the city, and the map
    /// cities across it (see `another_citys_site`).
    pub state_line: &'a [[(f64, f64); 2]],
    pub rivals: &'a [(f64, f64)],
    pub radius_mi: f64,
    pub accessed: &'a str,
    /// The extract's file name, for the fallback sentence.
    pub extract: &'a str,
}

fn text<'a>(row: &'a Object, key: &str) -> &'a str {
    row.get(key).and_then(Value::as_str).unwrap_or("")
}

fn is_true(row: &Object, key: &str) -> bool {
    row.get(key) == Some(&Value::Bool(true))
}

/// Whether a sourced row still stands, and the sentence why not.
fn judge(row: &Object, target: &Target, input: &CityInput) -> Result<(), String> {
    let kind = target.facility_type.as_str();
    let name = text(row, "endpoint_name");
    let tags = input
        .object_tags
        .get(text(row, "source_ref"))
        .map(Vec::as_slice);
    let (accepted, why) = screen_endpoint(kind, name, tags);
    if !accepted {
        return Err(why);
    }
    if row.contains_key("match_kind") && !text(row, "match_kind").is_empty() {
        let stated = tags.is_some_and(|t| match_roles(t, name).contains_key(kind));
        if !stated {
            return Err(MATCHER_REFUSAL.to_string());
        }
    }
    let at = |key: &str| row.get(key).and_then(Value::as_f64).unwrap_or(0.0);
    let anchor = (target.city_lat, target.city_lon);
    if crosses_border(anchor, (at("lat"), at("lon")), input.border) {
        return Err(BORDER_REFUSAL.to_string());
    }
    if another_citys_site(
        anchor,
        (at("lat"), at("lon")),
        input.state_line,
        input.rivals,
    ) {
        return Err(STATE_LINE_REFUSAL.to_string());
    }
    Ok(())
}

fn count(summary: &mut Summary, label: &'static str) {
    *summary.entry(label).or_insert(0) += 1;
}

/// The city's rows after the re-sweep, in facility id order. `by_type` takes
/// the same labels per facility type.
pub fn resweep_city(
    input: &CityInput,
    summary: &mut Summary,
    by_type: &mut BTreeMap<String, Summary>,
) -> Vec<(String, Value)> {
    let mut out: BTreeMap<String, Value> = BTreeMap::new();
    let mut reserved: HashSet<String> = HashSet::new();
    let mut open: Vec<Target> = Vec::new();
    let mut verdicts: HashMap<String, String> = HashMap::new();
    let mut tally = |summary: &mut Summary, kind: &str, label: &'static str| {
        count(summary, label);
        count(by_type.entry(kind.to_string()).or_default(), label);
    };
    for target in input.targets {
        let id = &target.facility_id;
        let Some(row) = input.existing.get(id) else {
            open.push(target.clone());
            continue;
        };
        if is_true(row, "estimated") {
            count(summary, "estimated_untouched");
            out.insert(id.clone(), Value::Object(row.clone()));
            continue;
        }
        if is_true(row, "source_backed") {
            match judge(row, target, input) {
                Ok(()) => {
                    reserved.insert(text(row, "source_ref").to_string());
                    let mut kept = row.clone();
                    kept.insert("endpoint_screen", Value::from("passed"));
                    kept.remove("endpoint_screen_reason");
                    out.insert(id.clone(), Value::Object(kept));
                    tally(summary, &target.facility_type, "kept_passing");
                    continue;
                }
                Err(why) => {
                    verdicts.insert(id.clone(), why);
                }
            }
        }
        open.push(target.clone());
    }
    for (id, pick) in assign(&open, input.cands, &reserved, input.radius_mi) {
        let Some(target) = open.iter().find(|t| t.facility_id == id) else {
            continue;
        };
        let old = input.existing.get(&id);
        let verdict = verdicts.get(&id);
        let (row, label) = match (pick, old, verdict) {
            (Some(i), Some(old), Some(why)) => {
                let replaced = pyobj! {
                    "endpoint_name" => text(old, "endpoint_name"),
                    "reason" => why.as_str(),
                    "accessed" => input.accessed,
                };
                let new = sourced_record(target, &input.cands[i], input.accessed, Some(replaced));
                (new, "replaced")
            }
            (Some(i), _, _) => (
                sourced_record(target, &input.cands[i], input.accessed, None),
                "filled_fallback",
            ),
            (None, Some(old), Some(why)) => {
                let mut refused = old.clone();
                refused.insert("endpoint_screen", Value::from("refused"));
                refused.insert("endpoint_screen_reason", Value::from(why.as_str()));
                (refused, "refused_unreplaced")
            }
            (None, Some(old), None) => (old.clone(), "fallback_unfilled"),
            (None, None, _) => (
                fallback_record(target, &no_endpoint_reason(input.radius_mi, input.extract)),
                "fallback_unfilled",
            ),
        };
        if pick.is_some() && text(&row, "match_kind") == "assumed" {
            count(summary, "trade_assumed");
        }
        tally(summary, &target.facility_type, label);
        out.insert(id, Value::Object(row));
    }
    out.into_iter().collect()
}

/// The `generated.resweep` block: every province swept so far, and what the
/// last run did.
pub fn resweep_block(
    prior: Option<&Object>,
    provinces: &BTreeSet<String>,
    summary: &Summary,
    radius_mi: f64,
    accessed: &str,
) -> Object {
    let mut swept: BTreeSet<String> = prior
        .and_then(|p| p.get("states"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    swept.extend(provinces.iter().cloned());
    let names = |set: &BTreeSet<String>| {
        Value::Array(set.iter().map(|s| Value::from(s.as_str())).collect())
    };
    let mut last = pyobj! { "states" => names(provinces) };
    for (label, n) in summary {
        last.insert(*label, Value::from(*n));
    }
    pyobj! {
        "accessed" => accessed,
        "radius_mi" => radius_mi,
        "states" => names(&swept),
        "matcher" => "matcher::match_roles gated by screen::screen_endpoint",
        "last_batch" => last,
    }
}
