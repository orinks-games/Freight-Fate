//! Recover the path of a facility chain baked before the street detail was
//! (the port of the deleted `tools/chain_match.py`).
//!
//! Hundreds of United States turn-level chains came from earlier bakes that
//! today's route could not reproduce (rules have tightened since: gates,
//! truck bans, the endpoint screen). Their records carry street names, miles
//! and cues, not geometry. A chain is a sequence of named streets ending at a
//! known endpoint, though, so its path can be read back off the map: search
//! backwards from the endpoint over the road graph, allowed onto an edge only
//! when it carries the street the chain says comes next, until the chain's
//! own mileage is used up. The recovered path is accepted only when
//! collapsing it reproduces the chain's streets one for one, each after the
//! first within rounding of its recorded miles ([`same_chain`] says why the
//! first is exempt). Then its limits, controls and driveway are the chain's,
//! READ off the same ways, and nothing about the chain itself changes.
//!
//! The merge keeps such a chain whenever a fresh route does not reach turn
//! level (`approaches_merge.rs`); the match only adds the street detail.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use ff_core::pyfmt::round_py_n;

use super::router::{EdgeKind, RouteGraph, RoutePath};
use super::segments::{RawEdge, JUNCTION_LINK, UNNAMED_SERVICE, UNNAMED_STREET};
use crate::pyjson::{Object, Value};

/// Every stand-in for a missing name is one identity.
const GENERIC: &str = "~generic";
/// The record rounds each street to 0.01 mi; two roundings apart is the most
/// an honest match can differ by.
pub const MILES_TOLERANCE: f64 = 0.02;
/// The collapse floors a street at 0.05 mi, so a recorded 0.05 is any length
/// up to it.
pub const MILES_FLOOR: f64 = 0.05;
/// Every label standing in for a missing name ("unnamed public road" is the
/// label records carried before 2026-08-25).
pub const GENERIC_LABELS: [&str; 3] = [UNNAMED_SERVICE, UNNAMED_STREET, "unnamed public road"];

pub const MATCH_NO_END: &str = "no_endpoint_road";
pub const MATCH_NO_PATH: &str = "no_path_with_these_streets";
pub const MATCH_SHAPE: &str = "streets_or_miles_differ";

/// Keys a match writes on a kept record, so a re-run can clear its own.
const MATCH_KEYS: [&str; 4] = [
    "street_counts",
    "driveway",
    "street_detail",
    "street_match_failure",
];
/// Keys of a segment's street detail.
const DETAIL_KEYS: [&str; 4] = ["limit_mph", "limit_source", "limit_basis", "controls"];

fn is_generic(road: &str) -> bool {
    GENERIC_LABELS.contains(&road)
}

/// A street's identity for matching: its name without route refs, lower
/// case; every stand-in for a missing name is one identity.
pub fn norm(road: &str) -> String {
    if is_generic(road) {
        return GENERIC.to_string();
    }
    let mut text = road.split(';').next().unwrap_or("");
    if text.ends_with(')') {
        if let Some(at) = text.rfind(" (") {
            text = &text[..at];
        }
    }
    text.trim().to_lowercase()
}

fn road_of(seg: &Value) -> String {
    seg.get("road").map_or(String::new(), Value::py_str)
}

fn miles_of(seg: &Value) -> f64 {
    seg.get("miles").and_then(Value::as_f64).unwrap_or(0.0)
}

/// Runs of recorded streets that today's collapse would hear as one. Chains
/// baked before 2026-09-17 split one street under several route refs
/// ("13th Street (I 35 Business)", "13th Street"); the collapse now joins a
/// named street's neighbours with the same name, and any two equal labels.
/// The recorded split is kept; the match compares per run.
pub fn groups(recorded: &[Value]) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = Vec::new();
    for (i, seg) in recorded.iter().enumerate() {
        let road = road_of(seg);
        if let Some(last) = out.last_mut() {
            let prev = road_of(&recorded[*last.last().unwrap_or(&0)]);
            let named = !is_generic(&road) && !is_generic(&prev);
            if road == prev || (named && norm(&road) == norm(&prev)) {
                last.push(i);
                continue;
            }
        }
        out.push(vec![i]);
    }
    out
}

/// Whether a recovered chain collapses to the recorded one: the same streets
/// in the same order, each run after the first within rounding of its
/// recorded miles (every recorded street in it rounded once).
///
/// The first run's length is not evidence: the search ends it wherever the
/// chain's total is used up, within its slack, so its start is placed by
/// arithmetic, not read. CALIBRATED in the Python tool on 71 chains in five
/// states whose street names all matched: the inner runs agreed exactly on 57
/// and to 0.01-0.02 on 5 more, and the rest differed by 0.03 to 0.20 (a
/// different block of the same streets); the first run differed by up to
/// 0.06 on chains whose inner runs agreed exactly, which is the search
/// slack, not a different road.
pub fn same_chain(fresh: &[Value], recorded: &[Value]) -> bool {
    let runs = groups(recorded);
    if fresh.len() != runs.len() {
        return false;
    }
    for (n, (new, run)) in fresh.iter().zip(&runs).enumerate() {
        if norm(&road_of(new)) != norm(&road_of(&recorded[run[0]])) {
            return false;
        }
        if n == 0 {
            continue;
        }
        let a = miles_of(new);
        let b: f64 = run.iter().map(|&i| miles_of(&recorded[i])).sum();
        if (a - b).abs() > MILES_TOLERANCE * run.len() as f64
            && !(a <= MILES_FLOOR && b <= MILES_FLOOR)
        {
            return false;
        }
    }
    true
}

/// How much longer the recovered first run is than the recorded one: the
/// offset between the two chains' mileposts everywhere after it.
pub fn first_run_shift(recorded: &[Value], fresh: &[Value]) -> f64 {
    let first = groups(recorded).into_iter().next().unwrap_or_default();
    let recorded_first: f64 = first.iter().map(|&i| miles_of(&recorded[i])).sum();
    fresh.first().map_or(0.0, miles_of) - recorded_first
}

/// The recorded segments with the recovered path's street detail: each run's
/// limit on every street in it, each control on the street its offset falls
/// in. The first run is aligned at its END, the junction both chains share.
pub fn adopt(recorded: &[Value], fresh: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    let shift = first_run_shift(recorded, fresh);
    for (r, (new, run)) in fresh.iter().zip(groups(recorded)).enumerate() {
        let mut start = if r == 0 { shift } else { 0.0 };
        let controls: Vec<&Value> = new
            .get("controls")
            .and_then(Value::as_array)
            .map(|a| a.iter().collect())
            .unwrap_or_default();
        for (n, &i) in run.iter().enumerate() {
            let old = &recorded[i];
            let miles = miles_of(old);
            let last = n == run.len() - 1;
            let mine: Vec<Value> = controls
                .iter()
                .filter_map(|c| {
                    let at = c.get("at_mi").and_then(Value::as_f64)?;
                    let inside = at >= start && (last || at < start + miles);
                    inside.then(|| {
                        let mut o = Object::new();
                        o.insert("at_mi", round_py_n((at - start).min(miles), 2).into());
                        o.insert("kind", c.get("kind").cloned().unwrap_or(Value::Null));
                        Value::Object(o)
                    })
                })
                .collect();
            let mut row = old.as_object().cloned().unwrap_or_default();
            for key in ["limit_mph", "limit_source"] {
                row.insert(key, new.get(key).cloned().unwrap_or(Value::Null));
            }
            row.insert("controls", Value::Array(mine));
            if let Some(basis) = new.get("limit_basis").filter(|v| !v.py_str().is_empty()) {
                row.insert("limit_basis", basis.clone());
            }
            out.push(Value::Object(row));
            start += miles;
        }
    }
    out
}

/// Facility id -> recorded segments of every turn-level chain whose street
/// detail can only come from a match: never measured, or matched before (a
/// re-run matches it again). A chain leading to a replaced endpoint is left
/// out: there is nothing to match its end against.
pub fn legacy_chains(rows: &Object) -> HashMap<String, Vec<Value>> {
    let mut out = HashMap::new();
    for (id, row) in rows.iter() {
        if row.get("turn_level") != Some(&Value::Bool(true)) {
            continue;
        }
        let Some(segments) = row.get("segments").and_then(Value::as_array) else {
            continue;
        };
        if segments.is_empty() || row.get("stale_endpoint").is_some() {
            continue;
        }
        let measured = row.get("street_counts").is_some();
        let matched = row.get("street_detail").and_then(Value::as_str) == Some("matched");
        if measured && !matched {
            continue;
        }
        out.insert(id.clone(), segments.clone());
    }
    out
}

#[derive(PartialEq)]
struct Visit(f64, i64, usize);

impl Eq for Visit {}

impl Ord for Visit {
    fn cmp(&self, other: &Self) -> Ordering {
        // A min-heap on miles; node and step break ties for a stable order.
        other
            .0
            .total_cmp(&self.0)
            .then_with(|| other.1.cmp(&self.1))
            .then_with(|| other.2.cmp(&self.2))
    }
}

impl PartialOrd for Visit {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

struct Step {
    before: (i64, usize),
    road: String,
    miles: f64,
    mph: Option<f64>,
    kind: EdgeKind,
}

/// The path, in travel order, whose streets are `segments` in order and
/// whose length is theirs, or a failure code. The search runs backwards from
/// `end`; the graph's private yard edges count as a service road.
pub fn match_path(
    g: &RouteGraph,
    end: i64,
    segments: &[Value],
) -> std::result::Result<RoutePath, &'static str> {
    if !g.nodes.contains_key(&end) && !g.yard_nodes.contains_key(&end) {
        return Err(MATCH_NO_END);
    }
    let mut wanted: Vec<String> = groups(segments)
        .iter()
        .map(|run| norm(&road_of(&segments[run[0]])))
        .collect();
    wanted.reverse();
    let total: f64 = segments.iter().map(miles_of).sum();
    let slack = MILES_TOLERANCE * segments.len() as f64 + MILES_FLOOR;
    let last = wanted.len() - 1;

    let start = (end, 0usize);
    let mut dist: HashMap<(i64, usize), f64> = HashMap::from([(start, 0.0)]);
    let mut prev: HashMap<(i64, usize), Step> = HashMap::new();
    let mut heap = BinaryHeap::from([Visit(0.0, end, 0)]);
    let mut best: Option<(f64, (i64, usize))> = None;
    while let Some(Visit(miles, node, k)) = heap.pop() {
        if miles > dist.get(&(node, k)).copied().unwrap_or(f64::INFINITY) || miles > total + slack {
            continue;
        }
        if k == last && best.is_none_or(|(d, _)| (miles - total).abs() < d) {
            best = Some(((miles - total).abs(), (node, k)));
        }
        let streets = g.edges.get(&node).into_iter().flatten().map(|e| {
            let kind = if g.service.contains(&(node, e.to)) {
                EdgeKind::Service
            } else {
                EdgeKind::Street
            };
            (e.to, e.miles, e.road.to_string(), e.mph, kind)
        });
        let yard = g
            .yard_edges
            .get(&node)
            .into_iter()
            .flatten()
            .map(|&(to, m)| (to, m, UNNAMED_SERVICE.to_string(), None, EdgeKind::Private));
        for (next, edge_miles, road, mph, kind) in streets.chain(yard).collect::<Vec<_>>() {
            let nk = if road == JUNCTION_LINK {
                k
            } else {
                let label = norm(&road);
                if label == wanted[k] {
                    k
                } else if k < last && label == wanted[k + 1] {
                    k + 1
                } else {
                    continue;
                }
            };
            let nd = miles + edge_miles;
            if nd < dist.get(&(next, nk)).copied().unwrap_or(f64::INFINITY) {
                dist.insert((next, nk), nd);
                prev.insert(
                    (next, nk),
                    Step {
                        before: (node, k),
                        road,
                        miles: edge_miles,
                        mph,
                        kind,
                    },
                );
                heap.push(Visit(nd, next, nk));
            }
        }
    }
    let Some((gap, mut state)) = best else {
        return Err(MATCH_NO_PATH);
    };
    if gap > slack {
        return Err(MATCH_NO_PATH);
    }
    // Walking back to the endpoint IS travel order.
    let coord = |n: i64| {
        g.nodes
            .get(&n)
            .or_else(|| g.yard_nodes.get(&n))
            .copied()
            .unwrap_or_default()
    };
    let mut nodes = vec![state.0];
    let mut edges = Vec::new();
    let mut kinds = Vec::new();
    let mut yard_miles = 0.0;
    while state != start {
        let Some(step) = prev.get(&state) else {
            return Err(MATCH_NO_PATH);
        };
        if step.kind == EdgeKind::Private {
            yard_miles += step.miles;
        }
        edges.push(RawEdge {
            road: step.road.clone(),
            miles: step.miles,
            mph: step.mph,
            roundabout: false,
        });
        kinds.push(step.kind);
        nodes.push(step.before.0);
        state = step.before;
    }
    let coords = nodes.iter().map(|&n| coord(n)).collect();
    Ok(RoutePath {
        nodes,
        coords,
        edges,
        kinds,
        yard_miles: round_py_n(yard_miles, 2),
    })
}

/// A kept chain with its matched street detail (the chain itself is
/// unchanged), or labelled with why none could be matched. `found` is the
/// recovered chain's segments, driveway and counts, or the failure code.
pub fn apply_match(old: &Value, found: &Value) -> Value {
    let mut out = old.as_object().cloned().unwrap_or_default();
    for key in MATCH_KEYS {
        out.remove(key);
    }
    let bare: Vec<Value> = old
        .get("segments")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|seg| {
            let mut s = seg.as_object().cloned().unwrap_or_default();
            for key in DETAIL_KEYS {
                s.remove(key);
            }
            Value::Object(s)
        })
        .collect();
    if let Some(failure) = found.get("failure") {
        out.insert("segments", Value::Array(bare));
        out.insert("street_match_failure", failure.clone());
        return Value::Object(out);
    }
    let fresh: Vec<Value> = found
        .get("segments")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    out.insert("segments", Value::Array(adopt(&bare, &fresh)));
    out.insert(
        "street_counts",
        found.get("street_counts").cloned().unwrap_or(Value::Null),
    );
    out.insert("street_detail", "matched".into());
    if let Some(driveway) = found.get("driveway").and_then(Value::as_object) {
        let shift = first_run_shift(&bare, &fresh);
        let at = driveway.get("at_mi").and_then(Value::as_f64).unwrap_or(0.0) - shift;
        let at = round_py_n(at, 2);
        if at >= 0.0 {
            let mut d = driveway.clone();
            d.insert("at_mi", at.into());
            out.insert("driveway", Value::Object(d));
        }
    }
    Value::Object(out)
}
