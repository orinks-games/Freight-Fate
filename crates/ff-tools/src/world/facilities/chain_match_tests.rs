//! The kept-chain matcher (`chain_match.rs`), on small hand-made graphs, the
//! cases the Python tool's tests pinned.

use std::sync::Arc;

use super::approaches_merge::{merge_existing, FreshRow};
use super::chain_match::*;
use super::router::RouteGraph;
use crate::pyjson::{Object, Value};
use crate::pyobj;

fn seg(road: &str, miles: f64) -> Value {
    Value::Object(
        pyobj! { "road" => road, "miles" => miles, "cue" => format!("Turn onto {road}.") },
    )
}

/// A straight line of streets, each drawn as 0.1 mile pieces the way a map
/// draws a street as many nodes: `(road, miles)` in travel order. Returns the
/// graph and the last node.
fn line(streets: &[(&str, f64)]) -> (RouteGraph, i64) {
    let mut g = RouteGraph::default();
    let mut lon = 0.0;
    let mut node = 0i64;
    g.nodes.insert(node, (45.0, lon));
    for (road, miles) in streets {
        let road: Arc<str> = Arc::from(*road);
        let pieces = (miles / 0.1).round() as i64;
        for _ in 0..pieces {
            lon += 0.1 / 49.0;
            g.nodes.insert(node + 1, (45.0, lon));
            g.add_edge(node, node + 1, &road, 0.1, None);
            node += 1;
        }
    }
    (g, node)
}

#[test]
fn norm_drops_route_refs_and_case() {
    assert_eq!(norm("13th Street (I 35 Business)"), "13th street");
    assert_eq!(norm("Main Street;US 30"), "main street");
    assert_eq!(norm("a side street"), norm("unnamed public road"));
}

#[test]
fn groups_join_one_street_split_under_its_refs() {
    let recorded = [
        seg("13th Street (I 35 Business)", 0.3),
        seg("13th Street", 0.2),
        seg("Elm Street", 0.4),
        seg("a side street", 0.1),
        seg("a service road", 0.1),
    ];
    // Two different stand-ins are not one named street.
    assert_eq!(
        groups(&recorded),
        vec![vec![0, 1], vec![2], vec![3], vec![4]]
    );
}

#[test]
fn same_chain_exempts_only_the_first_run_length() {
    let recorded = [seg("Oak Avenue", 1.0), seg("Mill Road", 0.5)];
    let fresh_ok = [seg("Oak Avenue", 1.06), seg("Mill Road", 0.51)];
    let fresh_inner_off = [seg("Oak Avenue", 1.0), seg("Mill Road", 0.6)];
    let fresh_other_street = [seg("Oak Avenue", 1.0), seg("Pine Road", 0.5)];
    assert!(same_chain(&fresh_ok, &recorded));
    assert!(!same_chain(&fresh_inner_off, &recorded));
    assert!(!same_chain(&fresh_other_street, &recorded));
}

#[test]
fn match_path_reads_the_named_streets_back_in_travel_order() {
    let (g, end) = line(&[("Oak Avenue", 1.0), ("Mill Road", 0.5), ("Dock Lane", 0.2)]);
    // The recorded chain starts part way along Oak Avenue.
    let recorded = [
        seg("Oak Avenue", 0.8),
        seg("Mill Road", 0.5),
        seg("Dock Lane", 0.2),
    ];
    let path = match_path(&g, end, &recorded).expect("a path with these streets");
    assert_eq!(*path.nodes.last().unwrap(), end);
    let miles: f64 = path.edges.iter().map(|e| e.miles).sum();
    assert!((miles - 1.5).abs() < 0.11, "{miles}");
    let mut roads: Vec<&str> = path.edges.iter().map(|e| e.road.as_str()).collect();
    roads.dedup();
    assert_eq!(roads, ["Oak Avenue", "Mill Road", "Dock Lane"]);
}

#[test]
fn match_path_refuses_streets_the_map_does_not_have() {
    let (g, end) = line(&[("Oak Avenue", 1.0), ("Mill Road", 0.5)]);
    let recorded = [seg("Oak Avenue", 1.0), seg("Harbor Road", 0.5)];
    assert_eq!(match_path(&g, end, &recorded), Err(MATCH_NO_PATH));
    assert_eq!(match_path(&g, 99, &recorded), Err(MATCH_NO_END));
}

#[test]
fn adopt_keeps_the_chain_and_takes_the_detail() {
    let recorded = [seg("Oak Avenue", 1.0), seg("Mill Road", 0.5)];
    let control = Value::Object(pyobj! { "at_mi" => 0.3, "kind" => "stop" });
    let fresh = [
        Value::Object(pyobj! {
            "road" => "Oak Avenue", "miles" => 1.05, "limit_mph" => 30.0,
            "limit_source" => "statutory", "limit_basis" => "town", "controls" => Vec::<Value>::new(),
        }),
        Value::Object(pyobj! {
            "road" => "Mill Road", "miles" => 0.5, "limit_mph" => 45.0,
            "limit_source" => "read", "controls" => vec![control],
        }),
    ];
    let out = adopt(&recorded, &fresh);
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].get("miles").and_then(Value::as_f64), Some(1.0));
    assert_eq!(out[0].get("limit_mph").and_then(Value::as_f64), Some(30.0));
    assert_eq!(
        out[1].get("limit_source").and_then(Value::as_str),
        Some("read")
    );
    let controls = out[1].get("controls").and_then(Value::as_array).unwrap();
    assert_eq!(controls.len(), 1);
}

fn chain_row(segments: Vec<Value>, measured: bool) -> Value {
    let mut o = pyobj! {
        "turn_level" => true,
        "city" => "reading_pa_us",
        "endpoint_name" => "Plant",
        "source_note" => "note",
        "segments" => segments,
    };
    if measured {
        o.insert("street_counts", Value::Object(Object::new()));
    }
    Value::Object(o)
}

#[test]
fn legacy_chains_are_the_unmeasured_turn_level_ones() {
    let mut rows = Object::new();
    rows.insert("old", chain_row(vec![seg("Oak Avenue", 1.0)], false));
    rows.insert("new", chain_row(vec![seg("Oak Avenue", 1.0)], true));
    let found = legacy_chains(&rows);
    assert!(found.contains_key("old"));
    assert!(!found.contains_key("new"));
}

/// The merge keeps a legacy chain the fresh route could not better, with
/// the matched detail on it; the chain's streets and miles do not move.
#[test]
fn merge_keeps_a_legacy_chain_and_adds_its_detail() {
    let recorded = vec![seg("Oak Avenue", 1.0), seg("Mill Road", 0.5)];
    let mut old = Object::new();
    old.insert("f", chain_row(recorded.clone(), false));
    let fallback = Value::Object(pyobj! {
        "turn_level" => false, "city" => "reading_pa_us",
        "endpoint_name" => "Plant", "source_note" => "note",
        "route_failure" => "disconnected",
    });
    let found = Value::Object(pyobj! {
        "segments" => vec![
            Value::Object(pyobj! { "road" => "Oak Avenue", "miles" => 1.0, "limit_mph" => 30.0, "limit_source" => "statutory", "controls" => Vec::<Value>::new() }),
            Value::Object(pyobj! { "road" => "Mill Road", "miles" => 0.5, "limit_mph" => 45.0, "limit_source" => "read", "controls" => Vec::<Value>::new() }),
        ],
        "street_counts" => Value::Object(pyobj! { "intersections" => 1i64 }),
    });
    let fresh = [FreshRow {
        id: "f".into(),
        row: fallback,
        attempted: true,
        left_across_a_line: None,
        matched: Some(found),
    }];
    let (merged, summary) = merge_existing(
        &old,
        &fresh,
        &|_, _| true,
        "2026-12-09",
        &Default::default(),
    );
    assert_eq!(summary.kept_turn_level, 1);
    assert_eq!(summary.matched, 1);
    let row = merged.get("f").unwrap();
    assert_eq!(
        row.get("street_detail").and_then(Value::as_str),
        Some("matched")
    );
    let segs = row.get("segments").and_then(Value::as_array).unwrap();
    assert_eq!(segs.len(), 2);
    assert_eq!(segs[1].get("limit_mph").and_then(Value::as_f64), Some(45.0));
    assert_eq!(segs[0].get("miles").and_then(Value::as_f64), Some(1.0));
}

#[test]
fn a_failed_match_keeps_the_chain_and_says_why() {
    let old = chain_row(vec![seg("Oak Avenue", 1.0)], false);
    let out = apply_match(&old, &Value::Object(pyobj! { "failure" => MATCH_NO_PATH }));
    assert_eq!(out.get("turn_level"), Some(&Value::Bool(true)));
    assert_eq!(
        out.get("street_match_failure").and_then(Value::as_str),
        Some(MATCH_NO_PATH)
    );
    assert!(out.get("street_detail").is_none());
}
