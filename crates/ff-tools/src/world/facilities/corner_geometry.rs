//! The angle of a corner as the router prices it, read the way the spoken
//! cue reads it (`segments::turn_geometry`): bearings taken
//! [`TURN_LOOKOUT_MI`] back along the path and ahead along the new street,
//! not along the one OSM way each edge sits on. A street drawn as several
//! short ways, a slip lane, or a kink just past the junction then gives the
//! router the corner the cue will call and the truck will slow for.
//!
//! Behind the junction the router knows the path it came by. Ahead it does
//! not yet, so it follows the straightest way on, by the bearing to each
//! next node. That is where the cue's own lookout runs unless the chain
//! turns again within 0.04 mile, which the bake's price check counts.

use super::router::{Edge, RouteGraph};
use super::segments::{bearing_deg, turn_geometry, Turn, TURN_LOOKOUT_MI};
use super::street_cost::heading_change;

/// Points from the junction `at` ahead along `first` and then the
/// straightest way on, until [`TURN_LOOKOUT_MI`] is covered or the road
/// ends. The junction comes first.
pub fn ahead_points(g: &RouteGraph, at: i64, first: &Edge) -> Vec<(f64, f64)> {
    let mut points = Vec::with_capacity(4);
    let Some(&start) = g.nodes.get(&at) else {
        return points;
    };
    points.push(start);
    let Some(&to) = g.nodes.get(&first.to) else {
        return points;
    };
    points.push(to);
    let (mut total, mut prev, mut cur) = (first.miles, at, first.to);
    while total < TURN_LOOKOUT_MI {
        let here = points[points.len() - 1];
        let heading = bearing_deg(points[points.len() - 2], here);
        // The straightest way on, by the bearing to its next node: the way
        // a truck that turns again only after the lookout drives.
        let on = g
            .edges
            .get(&cur)
            .into_iter()
            .flatten()
            .filter(|e| e.to != prev)
            .filter_map(|e| g.nodes.get(&e.to).map(|&at| (e, at)))
            .min_by(|(_, a), (_, b)| {
                let turn = |p: &(f64, f64)| heading_change(heading, bearing_deg(here, *p)).abs();
                turn(a).total_cmp(&turn(b))
            });
        let Some((on, next)) = on else { break };
        points.push(next);
        total += on.miles;
        (prev, cur) = (cur, on.to);
    }
    points
}

/// The signed heading change of a corner, right positive, from `back` (the
/// junction first, then points going back along the path) to `ahead` (the
/// junction first). Zero under the cue's least corner, as the cue reads it.
pub fn corner_delta(back: &[(f64, f64)], ahead: &[(f64, f64)]) -> f64 {
    if back.len() < 2 || ahead.len() < 2 {
        return 0.0;
    }
    let mut coords: Vec<(f64, f64)> = back.iter().rev().copied().collect();
    let junction = coords.len() - 1;
    coords.extend(&ahead[1..]);
    let last = coords.len() - 1;
    match turn_geometry(&coords, junction, 0, last) {
        (Some(Turn::Right), deg) => deg,
        (Some(Turn::Left), deg) => -deg,
        (None, _) => 0.0,
    }
}
