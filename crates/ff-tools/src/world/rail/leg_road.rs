//! Which road a leg drives at a mile, from its way list, checkpoints and
//! the roads its archived line follows. Split from `layer.rs`.

use std::collections::BTreeMap;

use super::roads::RoadAt;
use super::way_tags::WayTags;

/// Which road the leg drives at a mile. A way's `ref` tag is read the
/// Canadian way (a bare number is a highway) only where the way lies in
/// one of `canada`'s spans.
pub fn road_at(
    leg_highway: &str,
    ways: &[(f64, f64, i64)],
    checkpoints: &[(f64, String)],
    tags: &BTreeMap<i64, WayTags>,
    canada: &[(f64, f64)],
    follows: &[super::follow::FollowPlace],
    mile: f64,
) -> RoadAt {
    let mut road = RoadAt::default();
    road.add_ref_text(leg_highway);
    road.add_name(leg_highway);
    for (at, h) in checkpoints {
        if (at - mile).abs() <= 1.0 {
            road.add_ref_text(h);
        }
    }
    let mut all_oneway = true;
    let mut covering = RoadAt::default();
    let mut slack = RoadAt::default();
    for &(a, b, w) in ways {
        if let Some(t) = tags.get(&w).filter(|_| a - 0.2 <= mile && mile <= b + 0.2) {
            if a <= mile && mile <= b {
                covering.add_name(&t.name);
            } else {
                slack.add_name(&t.name);
            }
        }
        if a - 0.2 <= mile && mile <= b + 0.2 {
            road.ways.insert(w);
            all_oneway &= tags.get(&w).is_some_and(|t| t.oneway);
            road.motorway |=
                a <= mile && mile <= b && tags.get(&w).is_some_and(|t| t.highway == "motorway");
            if let Some(t) = tags.get(&w) {
                let mid = (a + b) / 2.0;
                if canada.iter().any(|&(f, t)| f <= mid && mid <= t) {
                    road.add_way_ref_ca(&t.reference);
                }
                road.add_ref_text(&t.reference);
                road.add_name(&t.name);
            }
        }
    }
    road.oneway = all_oneway && !road.ways.is_empty();
    road.slack_names = slack
        .names
        .difference(&covering.names)
        .filter(|n| !road_named(leg_highway, checkpoints, mile, n))
        .cloned()
        .collect();
    let in_canada = canada.iter().any(|&(f, t)| f <= mile && mile <= t);
    for (at, roads) in follows {
        if (at - mile).abs() <= super::follow::PLACE_MI {
            for (r, len) in roads {
                road.add_followed(&r[0], &r[1], in_canada, *len);
            }
        }
    }
    road
}

/// Whether `name` is the leg's own highway field or a checkpoint's road
/// here, so a way in the slack is not its only source.
fn road_named(leg_highway: &str, checkpoints: &[(f64, String)], mile: f64, name: &str) -> bool {
    let mut own = RoadAt::default();
    own.add_name(leg_highway);
    for (at, h) in checkpoints {
        if (at - mile).abs() <= 1.0 {
            own.add_name(h);
        }
    }
    own.names.contains(name)
}
