//! The router times a street at the limit its stored segment gives the game
//! (`street_fill.rs`), on a street tagged along part of its length.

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
    let nodes = [
        (1, 41.0000, -87.0000),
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

/// Each street's stored limit, and the limit the router timed every edge of
/// the path at, street by street.
fn stored_and_priced(clip: &Clip) -> Vec<(String, f64, Vec<f64>)> {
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
            let priced = (seg.first_edge..seg.end_edge)
                .map(|e| {
                    let edge = g.edges[&nodes[e]]
                        .iter()
                        .find(|edge| edge.to == nodes[e + 1])
                        .unwrap();
                    edge_mph(&g, nodes[e], edge)
                })
                .collect();
            (
                seg.road.clone(),
                seg.detail.as_ref().unwrap().limit_mph,
                priced,
            )
        })
        .collect()
}

#[test]
fn an_untagged_stretch_is_timed_at_the_streets_reading() {
    // Tagged on 0.33 of 0.55 mile: the whole street is read at 35, and the
    // untagged 0.22 mile is driven at 35 too.
    let streets = stored_and_priced(&town(Some("35 mph"), None));
    for (road, stored, priced) in &streets {
        assert!(
            priced.iter().all(|mph| mph == stored),
            "{road}: stored {stored}, priced {priced:?}"
        );
    }
    assert_eq!(streets[0].1, 35.0);
    assert_eq!(
        streets[1],
        ("Warehouse Drive".to_string(), 25.0, vec![25.0])
    );
}

#[test]
fn a_minority_reading_gives_way_to_the_statute() {
    // Tagged 40 on 0.22 of 0.55 mile: the street takes Illinois's 30 in
    // town, and so does its tagged stretch.
    let streets = stored_and_priced(&town(None, Some("40 mph")));
    assert_eq!(streets[0].1, 30.0);
    for (road, stored, priced) in &streets {
        assert!(
            priced.iter().all(|mph| mph == stored),
            "{road}: stored {stored}, priced {priced:?}"
        );
    }
}
