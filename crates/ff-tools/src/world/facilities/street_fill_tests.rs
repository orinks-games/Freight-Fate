//! The router times each edge at the limit its stored segment gives the game
//! there (`street_fill.rs`), on a street tagged along part of its length.

use std::collections::HashMap;

use super::clip::{Clip, ClipWay};
use super::router::*;
use super::street_chain::*;
use super::street_cost::edge_mph;
use super::street_fill::{fill_limits, TownCache};
use super::town::TownJudge;
use crate::util::repo_root;

struct InTown;

impl TownJudge for InTown {
    fn in_town(&self, _lat: f64, _lon: f64) -> bool {
        true
    }

    fn source_text(&self) -> &str {
        "fixture"
    }
}

type Tags = Vec<(String, String)>;

fn tags(pairs: &[(&str, &str)]) -> Tags {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

const WAREHOUSE: (f64, f64) = (41.0080, -86.9950);

/// Terminal Road north from 1 to 4 in two ways: 1-2-21 (0.33 mile) and
/// 21-3-4 (0.22 mile). `south` and `north` are the two ways' maxspeed tags.
/// A service drive runs east from 4 to the warehouse at 5.
fn town(south: Option<&str>, north: Option<&str>) -> Clip {
    town_from(41.0000, south, north)
}

/// [`town`] with Terminal Road starting at latitude `start_lat`, to make
/// the south way longer.
fn town_from(start_lat: f64, south: Option<&str>, north: Option<&str>) -> Clip {
    let nodes = [
        (1, start_lat, -87.0000),
        (2, 41.0030, -87.0000),
        (21, 41.0048, -87.0000),
        (3, 41.0050, -87.0000),
        (4, 41.0080, -87.0000),
        (5, 41.0080, -86.9950),
    ];
    let road = |speed: Option<&str>| {
        let mut t = tags(&[("highway", "tertiary"), ("name", "Terminal Road")]);
        if let Some(speed) = speed {
            t.push(("maxspeed".into(), speed.into()));
        }
        t
    };
    let ways: [(&[i64], Tags); 3] = [
        (&[1, 2, 21], road(south)),
        (&[21, 3, 4], road(north)),
        (
            &[4, 5],
            tags(&[("highway", "service"), ("name", "Warehouse Drive")]),
        ),
    ];
    Clip {
        nodes: nodes
            .iter()
            .map(|&(id, lat, lon)| (id, (lat, lon)))
            .collect(),
        node_tags: HashMap::new(),
        ways: ways
            .into_iter()
            .enumerate()
            .map(|(i, (refs, tags))| ClipWay {
                id: 10 + i as i64,
                tags,
                refs: refs.to_vec(),
                gaps: vec![],
            })
            .collect(),
    }
}

/// Each street's stored limit at every edge of the path (the span in force
/// there), beside the limit the router timed that edge at, street by street.
fn stored_and_priced(clip: &Clip) -> Vec<(String, Vec<(f64, f64)>)> {
    let opts = GraphOpts {
        truck_legal: true,
        yard_roads: true,
        bare_kmh: false,
    };
    let bounds = target_bounds((41.0, -87.0), WAREHOUSE, &[]);
    let limits = LimitTable::load(&repo_root().join("data/street_limits.json")).unwrap();
    let mut g = RoadNet::new(clip, opts).graph(&bounds);
    fill_limits(
        &mut g,
        &InTown,
        &limits,
        "Illinois",
        &mut TownCache::default(),
    );
    let mut routed = route(&g, Start::Terminal(1), WAREHOUSE, 1.2, None).unwrap();
    annotate(
        &mut routed.segments,
        &routed.path,
        &g,
        &InTown,
        &limits,
        "Illinois",
    );
    let nodes = &routed.path.nodes;
    routed
        .segments
        .iter()
        .map(|seg| {
            let detail = seg.detail.as_ref().unwrap();
            let mut at = 0.0;
            let pairs = (seg.first_edge..seg.end_edge)
                .map(|e| {
                    let edge = g.edges[&nodes[e]]
                        .iter()
                        .find(|edge| edge.to == nodes[e + 1])
                        .unwrap();
                    let stored = detail
                        .limit_changes
                        .iter()
                        .rev()
                        .find(|span| span.at_mi <= at + 1e-6)
                        .map_or(detail.limit_mph, |span| span.mph);
                    at += edge.miles;
                    (stored, edge_mph(&g, nodes[e], edge))
                })
                .collect();
            (seg.road.clone(), pairs)
        })
        .collect()
}

fn every_edge_priced_as_stored(streets: &[(String, Vec<(f64, f64)>)]) {
    for (road, pairs) in streets {
        assert!(
            pairs.iter().all(|(stored, priced)| stored == priced),
            "{road}: (stored, priced) {pairs:?}"
        );
    }
}

/// The street's limits by edge, in order, with repeats dropped.
fn limits_along(pairs: &[(f64, f64)]) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    for &(stored, _) in pairs {
        if out.last() != Some(&stored) {
            out.push(stored);
        }
    }
    out
}

#[test]
fn a_short_untagged_end_takes_the_reading_and_is_priced_at_the_statute() {
    // Tagged 35 on the first 0.33 of 0.55 mile: the untagged 0.22 mile at
    // the end of the street is inside the 2-mile cutoff for 35, so the
    // segment keeps 35 there. The router cannot see a street's ends while
    // it searches, so it times that stretch at Illinois's 30 in town.
    let streets = stored_and_priced(&town(Some("35 mph"), None));
    assert_eq!(limits_along(&streets[0].1), vec![35.0]);
    let priced: Vec<f64> = streets[0].1.iter().map(|&(_, priced)| priced).collect();
    assert_eq!(priced.first(), Some(&35.0));
    assert_eq!(priced.last(), Some(&30.0));
    assert_eq!(streets[1].0, "Warehouse Drive");
    assert_eq!(limits_along(&streets[1].1), vec![25.0]);
}

#[test]
fn a_reading_on_part_of_a_street_holds_only_there() {
    // Tagged 25 on the last 0.22 mile: the untagged 0.6 mile before it is
    // past the half-mile cutoff for 25, so it takes the statute, 30, stored
    // and priced, and the tagged stretch keeps its 25.
    let streets = stored_and_priced(&town_from(40.9961, None, Some("25 mph")));
    every_edge_priced_as_stored(&streets);
    assert_eq!(limits_along(&streets[0].1), vec![30.0, 25.0]);
}
