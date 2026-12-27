//! `cargo tools facility-limit-merge`: put re-annotated street limits on the
//! stored chains without moving a chain.
//!
//! Brief C (2026-12-11) changed how a street's limits are stored: one span
//! per signed stretch inside a segment, gaps filled by the rules in
//! `street_spans`. The chains themselves were not to move. The bake replays
//! each site's recorded paths (`FF_REPLAY_PATHS`), and this tool is the gate
//! between that run and the committed file: a chain takes the fresh street
//! detail only when the fresh chain drives the same streets in the same
//! order, each within rounding of its stored miles, to the same end. Any
//! other chain stays exactly as it was stored, and the tool counts why.
//!
//! Only the street detail moves (`segments`, `street_counts`). Every other
//! field of a chain (its corner reading, its driveway, its end) is the
//! stored one. The coverage is recomputed over the whole file, with a
//! `street_limits` block that says how much of it was read, derived or
//! assumed.

use std::collections::BTreeMap;
use std::path::Path;

use ff_core::pyfmt::round_py_n;

use super::approaches_coverage::coverage_keeping_other_passes;
use super::chain_match::{norm, MILES_TOLERANCE};
use super::common::write_payload;
use super::street_spans::END_GAP_CUTOFF_MI;
use crate::cli::{Args, Spec};
use crate::pyjson::{self, Object, Value};
use crate::util::Result;

const USAGE: &str = "usage: cargo tools facility-limit-merge --base FILE --fresh FILE[,FILE...] \
                     --output FILE [--write]";

/// Street counts each chain carries that the meta sums over the file.
const SUMMED_COUNTS: [&str; 5] = [
    "junction_readings_left_out",
    "end_gaps_to_reading",
    "end_gaps_to_statute",
    "end_gaps_past_cutoff",
    "end_gaps_longer_than_reading",
];

/// Fields of a chain that the re-annotation rewrites.
const DETAIL_FIELDS: [&str; 2] = ["segments", "street_counts"];

/// Why a stored chain kept its old detail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kept {
    /// No fresh run changed this row: the site was not re-run, or no
    /// recorded path reached it, so the bake kept the stored row.
    NotRerun,
    /// The fresh run has no chain of this kind for the site.
    Missing,
    /// The fresh chain drives other streets, or the same streets other
    /// distances, or ends elsewhere.
    Moved,
}

impl Kept {
    fn key(self) -> &'static str {
        match self {
            Kept::NotRerun => "row_unchanged_by_the_run",
            Kept::Missing => "chain_not_rebuilt",
            Kept::Moved => "chain_moved",
        }
    }
}

fn segs(chain: &Value) -> &[Value] {
    chain
        .get("segments")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
}

fn num(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

fn text(v: &Value, k: &str) -> String {
    v.get(k).map_or(String::new(), Value::py_str)
}

/// Whether `fresh` is `stored` with new street detail: the same streets in
/// the same order (a name may be spelled out now), each within rounding of
/// its stored miles, and the same end node where the chain records one.
pub fn same_streets(stored: &Value, fresh: &Value) -> bool {
    let (a, b) = (segs(stored), segs(fresh));
    if a.is_empty() || a.len() != b.len() {
        return false;
    }
    let streets = a.iter().zip(b).all(|(x, y)| {
        norm(&text(x, "road")) == norm(&text(y, "road"))
            && (num(x, "miles") - num(y, "miles")).abs() <= MILES_TOLERANCE
    });
    let end = |c: &Value| c.get("terminal_node").and_then(Value::as_i64);
    streets && end(stored) == end(fresh)
}

/// `stored` with the street detail of `fresh`.
fn with_detail(stored: &Value, fresh: &Value) -> Value {
    let mut out = stored.as_object().cloned().unwrap_or_default();
    for key in DETAIL_FIELDS {
        match fresh.get(key) {
            Some(v) => out.insert(key, v.clone()),
            None => {
                out.remove(key);
            }
        }
    }
    Value::Object(out)
}

/// What the merge did, for the report and the file's meta.
#[derive(Default, Debug)]
pub struct MergeCounts {
    pub reannotated: usize,
    pub kept: BTreeMap<Kept, usize>,
    pub names_spelled_out: usize,
}

impl MergeCounts {
    fn take(&mut self, stored: &Value, fresh: Option<&Value>, rerun: bool) -> Value {
        let why = match fresh {
            _ if !rerun => Kept::NotRerun,
            None => Kept::Missing,
            Some(f) if same_streets(stored, f) => {
                self.reannotated += 1;
                self.names_spelled_out += segs(stored)
                    .iter()
                    .zip(segs(f))
                    .filter(|(x, y)| text(x, "road") != text(y, "road"))
                    .count();
                return with_detail(stored, f);
            }
            Some(_) => Kept::Moved,
        };
        *self.kept.entry(why).or_insert(0) += 1;
        stored.clone()
    }
}

/// One stored row with whatever fresh detail passes [`same_streets`].
pub fn merge_row(stored: &Value, fresh: Option<&Value>, counts: &mut MergeCounts) -> Value {
    let rerun = fresh.is_some_and(|f| f != stored);
    let fresh = fresh.filter(|_| rerun);
    let mut out = stored.as_object().cloned().unwrap_or_default();
    if !segs(stored).is_empty() && truthy(stored.get("turn_level")) {
        let merged = counts.take(stored, fresh, rerun);
        out = merged.as_object().cloned().unwrap_or_default();
        if rerun && merged != *stored {
            if let Some(road) = fresh.and_then(|f| f.get("approach_road")) {
                out.insert("approach_road", road.clone());
            }
        }
    }
    if let Some(dep) = stored.get("departure").filter(|d| !segs(d).is_empty()) {
        let f = fresh.and_then(|f| f.get("departure"));
        out.insert("departure", counts.take(dep, f, rerun));
    }
    if let Some(exits) = stored.get("exit_chains").and_then(Value::as_array) {
        let fresh_exits = fresh
            .and_then(|f| f.get("exit_chains"))
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        let merged: Vec<Value> = exits
            .iter()
            .map(|chain| {
                let f = fresh_exits.iter().find(|c| {
                    c.get("exit") == chain.get("exit")
                        && c.get("terminal_node") == chain.get("terminal_node")
                });
                counts.take(chain, f, rerun)
            })
            .collect();
        out.insert("exit_chains", Value::Array(merged));
    }
    Value::Object(out)
}

fn truthy(v: Option<&Value>) -> bool {
    matches!(v, Some(Value::Bool(true)))
}

/// Every stored chain of a row: the default one (when turn level), the
/// departure and each exit chain, with a label.
pub fn chains_of(row: &Value) -> Vec<(String, &Value)> {
    let mut out = Vec::new();
    if truthy(row.get("turn_level")) && !segs(row).is_empty() {
        out.push(("default".to_string(), row));
    }
    if let Some(dep) = row.get("departure").filter(|d| !segs(d).is_empty()) {
        out.push(("departure".to_string(), dep));
    }
    for (i, chain) in row
        .get("exit_chains")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .enumerate()
    {
        let node = chain
            .get("terminal_node")
            .and_then(Value::as_i64)
            .unwrap_or(-1);
        out.push((format!("exit{i}:{node}"), chain));
    }
    out
}

/// A chain's limits in driving order: (miles from its start, mph, source,
/// basis or input).
pub fn limit_spans(chain: &Value) -> Vec<(f64, f64, String, String)> {
    let mut out = Vec::new();
    let mut start = 0.0;
    for seg in segs(chain) {
        let miles = num(seg, "miles");
        let Some(mph) = seg.get("limit_mph").and_then(Value::as_f64) else {
            start += miles;
            continue;
        };
        let kind = |v: &Value| {
            let input = text(v, "limit_input");
            if input.is_empty() {
                text(v, "limit_basis")
            } else {
                input
            }
        };
        out.push((start, mph, text(seg, "limit_source"), kind(seg)));
        for change in seg
            .get("limit_changes")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
        {
            out.push((
                start + num(change, "at_mi"),
                num(change, "limit_mph"),
                text(change, "limit_source"),
                kind(change),
            ));
        }
        start += miles;
    }
    out
}

/// How many times the limit changes along a chain: the lines a driver
/// hears, since a new limit is spoken where it differs from the last one.
pub fn spoken_changes(chain: &Value) -> usize {
    let spans = limit_spans(chain);
    spans.windows(2).filter(|w| w[0].1 != w[1].1).count()
}

fn chain_miles(chain: &Value) -> f64 {
    segs(chain).iter().map(|s| num(s, "miles")).sum()
}

/// The `street_limits` meta block: miles by kind of value, the spans inside
/// streets, the folded short stretches and the spoken changes per chain.
pub fn limit_meta(rows: &Object, counts: &MergeCounts, business_assumed: &[String]) -> Value {
    let mut by_kind: BTreeMap<String, f64> = BTreeMap::new();
    let mut inside = 0i64;
    let mut folded = 0i64;
    let mut per_chain: Vec<(usize, String)> = Vec::new();
    let mut summed: BTreeMap<&str, i64> = BTreeMap::new();
    for (id, row) in rows.iter() {
        for (label, chain) in chains_of(row) {
            let spans = limit_spans(chain);
            let total = chain_miles(chain);
            for (i, span) in spans.iter().enumerate() {
                let end = spans.get(i + 1).map_or(total, |s| s.0);
                let key = if span.3.is_empty() {
                    span.2.clone()
                } else {
                    format!("{}_{}", span.2, span.3)
                };
                *by_kind.entry(key).or_insert(0.0) += (end - span.0).max(0.0);
                if span.3 == "short_stretch_lower_neighbour" {
                    folded += 1;
                }
            }
            inside += segs(chain)
                .iter()
                .map(|s| {
                    s.get("limit_changes")
                        .and_then(Value::as_array)
                        .map_or(0, Vec::len) as i64
                })
                .sum::<i64>();
            per_chain.push((spoken_changes(chain), format!("{id} {label}")));
            for key in SUMMED_COUNTS {
                *summed.entry(key).or_insert(0) += chain
                    .get("street_counts")
                    .and_then(|c| c.get(key))
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
            }
        }
    }
    per_chain.sort();
    let pick = |q: f64| {
        let i = ((per_chain.len().saturating_sub(1)) as f64 * q).round() as usize;
        per_chain.get(i).map_or(0, |c| c.0) as i64
    };
    let total: f64 = by_kind.values().sum();
    let mut miles = Object::new();
    for (k, v) in &by_kind {
        miles.insert(k.as_str(), round_py_n(*v, 2).into());
    }
    let derived: f64 = by_kind
        .iter()
        .filter(|(k, _)| k.starts_with("derived"))
        .map(|(_, v)| v)
        .sum();
    let read: f64 = by_kind
        .iter()
        .filter(|(k, _)| k.starts_with("read"))
        .map(|(_, v)| v)
        .sum();
    let mut kept = Object::new();
    for (why, n) in &counts.kept {
        kept.insert(why.key(), (*n as i64).into());
    }
    let mut o = Object::new();
    o.insert("chains_reannotated", (counts.reannotated as i64).into());
    o.insert("chains_kept_as_stored", Value::Object(kept));
    o.insert("miles_by_kind", Value::Object(miles));
    if total > 0.0 {
        o.insert("read_share", round_py_n(read / total, 4).into());
        o.insert("derived_share", round_py_n(derived / total, 4).into());
    }
    o.insert("limit_changes_inside_streets", inside.into());
    o.insert("short_stretches_folded", folded.into());
    o.insert(
        "spoken_limit_changes_per_chain",
        Value::Object({
            let mut s = Object::new();
            s.insert("median", pick(0.5).into());
            s.insert("p90", pick(0.9).into());
            if let Some((n, which)) = per_chain.last() {
                s.insert("worst", (*n as i64).into());
                s.insert("worst_chain", which.as_str().into());
            }
            s.insert(
                "total",
                (per_chain.iter().map(|c| c.0).sum::<usize>() as i64).into(),
            );
            s
        }),
    );
    o.insert(
        "street_names_spelled_out",
        (counts.names_spelled_out as i64).into(),
    );
    for (key, n) in summed {
        o.insert(key, n.into());
    }
    o.insert(
        "end_gap_cutoffs_mi",
        Value::Object({
            let mut c = Object::new();
            let mut lower = 0.0;
            for (upper, cutoff) in END_GAP_CUTOFF_MI {
                let label = if upper.is_finite() {
                    format!("{lower:.0}_to_{upper:.0}_mph")
                } else {
                    format!("over_{lower:.0}_mph")
                };
                c.insert(label, cutoff.into());
                lower = upper;
            }
            c
        }),
    );
    o.insert(
        "town_limit_business_district_assumed",
        Value::Array(business_assumed.iter().map(|s| s.as_str().into()).collect()),
    );
    Value::Object(o)
}

/// States whose town figure assumes a business district
/// (`data/street_limits.json`).
fn business_assumed_states() -> Vec<String> {
    let path = crate::util::repo_root().join("data/street_limits.json");
    let Ok(table) = pyjson::load_path(&path) else {
        return Vec::new();
    };
    let mut out: Vec<String> = table
        .get("limits")
        .and_then(Value::as_object)
        .map(|states| {
            states
                .iter()
                .filter(|(_, row)| truthy(row.get("business_district_assumed")))
                .map(|(k, _)| k.clone())
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

pub fn main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &["base", "fresh", "output"],
            flags: &["write"],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let base_path = args.value("base").ok_or(USAGE)?;
    let output = args.value("output").ok_or(USAGE)?;
    let base = pyjson::load_path(Path::new(base_path))?;
    let fresh: Vec<Value> = args
        .value("fresh")
        .ok_or(USAGE)?
        .split(',')
        .filter(|f| !f.is_empty())
        .map(|f| pyjson::load_path(Path::new(f)))
        .collect::<std::result::Result<_, _>>()?;
    let empty = Object::new();
    let stored = base
        .get("approaches")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let mut counts = MergeCounts::default();
    let mut merged = Object::new();
    for (id, row) in stored.iter() {
        // Each site is re-run in one fresh file; the others hold its stored row.
        let new = fresh
            .iter()
            .filter_map(|f| f.get("approaches").and_then(|a| a.get(id)))
            .find(|r| *r != row)
            .or_else(|| fresh.first().and_then(|f| f.get("approaches")?.get(id)));
        merged.insert(id.as_str(), merge_row(row, new, &mut counts));
    }
    let mut coverage = coverage_keeping_other_passes(&merged, base.get("coverage"));
    let business = business_assumed_states();
    let limits = limit_meta(&merged, &counts, &business);
    if let Some(c) = coverage.as_object_mut() {
        c.insert("street_limits", limits.clone());
    }
    let mut payload = base.as_object().cloned().unwrap_or_default();
    payload.insert("coverage", coverage);
    payload.insert("approaches", Value::Object(merged));
    println!(
        "{}",
        pyjson::dumps(&limits, &pyjson::Options::indent(2).sorted())
    );
    if args.flag("write") {
        write_payload(Path::new(output), &Value::Object(payload))?;
        println!("Wrote {output}");
    } else {
        println!("Dry run: pass --write to write {output}");
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pyobj;

    fn seg(road: &str, miles: f64, mph: f64, changes: &[(f64, f64)]) -> Value {
        let mut o = pyobj! {
            "road" => road, "miles" => miles, "limit_mph" => mph, "limit_source" => "read",
        };
        if !changes.is_empty() {
            let list: Vec<Value> = changes
                .iter()
                .map(|&(at, mph)| {
                    Value::Object(pyobj! {
                        "at_mi" => at, "limit_mph" => mph, "limit_source" => "read",
                    })
                })
                .collect();
            o.insert("limit_changes", Value::Array(list));
        }
        Value::Object(o)
    }

    fn chain(segments: Vec<Value>) -> Value {
        Value::Object(pyobj! {
            "terminal_node" => 7i64,
            "corner_reading" => "after_lookout",
            "segments" => segments,
        })
    }

    #[test]
    fn a_chain_on_the_same_streets_takes_the_new_limits_and_keeps_the_rest() {
        let stored = chain(vec![
            seg("E 4th St", 0.5, 25.0, &[]),
            seg("Phillips Avenue", 3.05, 15.0, &[]),
        ]);
        let mut fresh = chain(vec![
            seg("East 4th Street", 0.5, 25.0, &[]),
            seg("Phillips Avenue", 3.04, 25.0, &[(1.29, 15.0), (2.25, 20.0)]),
        ]);
        fresh
            .as_object_mut()
            .unwrap()
            .insert("corner_reading", Value::Null);
        let mut counts = MergeCounts::default();
        let out = counts.take(&stored, Some(&fresh), true);
        assert_eq!(counts.reannotated, 1);
        assert_eq!(counts.names_spelled_out, 1);
        assert_eq!(out.get("segments"), fresh.get("segments"));
        assert_eq!(
            out.get("corner_reading").and_then(Value::as_str),
            Some("after_lookout")
        );
        assert_eq!(spoken_changes(&out), 2);
    }

    #[test]
    fn a_chain_that_would_move_keeps_its_stored_limits() {
        let stored = chain(vec![seg("Main Street", 1.0, 25.0, &[])]);
        let longer = chain(vec![seg("Main Street", 1.1, 25.0, &[])]);
        let other = chain(vec![seg("Oak Street", 1.0, 25.0, &[])]);
        let mut counts = MergeCounts::default();
        assert_eq!(counts.take(&stored, Some(&longer), true), stored);
        assert_eq!(counts.take(&stored, Some(&other), true), stored);
        assert_eq!(counts.take(&stored, None, true), stored);
        assert_eq!(counts.take(&stored, Some(&other), false), stored);
        assert_eq!(counts.reannotated, 0);
        assert_eq!(counts.kept.get(&Kept::Moved), Some(&2));
        assert_eq!(counts.kept.get(&Kept::Missing), Some(&1));
        assert_eq!(counts.kept.get(&Kept::NotRerun), Some(&1));
    }

    #[test]
    fn spoken_changes_count_new_numbers_across_streets_and_stretches() {
        // 25, 25 (a new street, the same number: nothing said), 15, 20, 30.
        let c = chain(vec![
            seg("A Street", 0.5, 25.0, &[]),
            seg("B Street", 1.0, 25.0, &[(0.4, 15.0), (0.8, 20.0)]),
            seg("C Street", 0.5, 30.0, &[]),
        ]);
        assert_eq!(spoken_changes(&c), 3);
        let spans = limit_spans(&c);
        assert_eq!(spans[2].0, 0.9);
    }
}
