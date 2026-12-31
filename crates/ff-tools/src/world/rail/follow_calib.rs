//! The follow rule's calibration trace (director, 2026-12-30): at every
//! level crossing node within 60 m of a leg's line, what the leg's own way
//! list says the road is, and every road the line runs on there with the
//! metres followed. `RAIL_FOLLOW_CALIB=1 rail-layer --osm-cut DIR` prints
//! one `FOLLOWCAL` line per node; the batch report's script reads them.

use std::collections::BTreeMap;

use super::follow::{measure, places, RoadIndex};
use super::geom::Plane;
use super::osm_cut::Cut;
use super::roads::{way_matches_in, RoadAt};
use super::way_tags::WayTags;
use crate::world::layers::Route;

/// The bound the trace reads to, past the rule's own 30 m.
const TRACE_NODE_M: f64 = 60.0;

pub fn trace(
    leg: &str,
    route: &Route,
    cut: &Cut,
    index: &RoadIndex,
    ways: &[(f64, f64, i64)],
    tags: &BTreeMap<i64, WayTags>,
    canada: &[(f64, f64)],
) {
    let plane = Plane::around(&route.points);
    for (mi, node_m, node) in places(route, cut, TRACE_NODE_M) {
        let in_canada = canada.iter().any(|&(f, t)| f <= mi && mi <= t);
        // The leg's own ways that cover this very mile, no slack.
        let mut cover = RoadAt::default();
        let mut names: Vec<String> = Vec::new();
        for &(a, b, w) in ways {
            if a <= mi && mi <= b {
                if let Some(t) = tags.get(&w) {
                    if in_canada {
                        cover.add_way_ref_ca(&t.reference);
                    }
                    cover.add_ref_text(&t.reference);
                    cover.add_name(&t.name);
                    names.push(format!("{}|{}", t.reference, t.name));
                }
            }
        }
        let measured = measure(route, &plane, index, mi);
        let roads: Vec<String> = measured
            .iter()
            .map(|(r, (len, mean))| {
                let same =
                    !names.is_empty() && way_matches_in(&cover, &r[0], &r[1], in_canada).matched();
                format!("{}|{}|{len:.0}|{mean:.1}|{}", r[0], r[1], u8::from(same))
            })
            .collect();
        println!(
            "FOLLOWCAL\t{leg}\t{mi:.3}\t{node_m:.1}\tn{node}\t{}\t{}",
            names.join(";;"),
            roads.join(";;")
        );
    }
}
