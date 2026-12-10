//! What a street chain costs a truck: the seconds the player spends at the
//! wheel, not miles.
//!
//! The router used to take the shortest path by miles, every class and every
//! turn alike. A street the game's truck drives is timed by two things: the
//! street's limit and its corners. A corner costs the time to shed from the
//! street's speed to the corner speed and build back, less the time the same
//! road takes at speed. Both rates and the corner speed are the game's own,
//! so the chain the bake picks is the one the game's truck drives fastest.
//!
//! # The clock (director ruling 2026-12-10)
//!
//! A chain is priced at the game's default pacing, relaxed
//! ([`priced_time_scale`], from `Settings`). The game compresses the road a
//! truck covers by its speed (`limit_ease::paced_time_scale`: 4x crawling,
//! rising to the full pace at 50 mph), but it pins the clock to real time
//! from a street corner's brake point until the corner is driven
//! (`Trip::real_time_override`, "street corner"). So:
//!
//! * a link costs its world seconds over the compression at its speed;
//! * the shed into a corner costs its whole duration in real seconds, less
//!   the paced seconds the same road would take at the street's speed;
//! * the build out of a corner runs on the paced clock: its real seconds are
//!   the same at any pacing (the truck's physics steps in real seconds), but
//!   the road it covers is compressed by the rising speed, from 4x at the
//!   corner toward the full pace, so it covers more road than at real time
//!   and costs less against the street.
//!
//! Priced in world seconds, a corner was worth seven times too little street
//! at relaxed pacing, and the router traded short corners for long detours
//! that were slower at the wheel (Carlisle, 2026-12-10). At real-time pacing
//! the chains come out a little longer in world time than the fastest; that
//! is accepted, and a combination prefers fewer corners anyway.
//!
//! # Inputs, each named
//!
//! * **Link time** is length over speed. The speed is the one the bake
//!   already resolves for a street: the way's posted `maxspeed` (READ), else
//!   the statutory default in `data/street_limits.json` judged at the edge's
//!   midpoint, in town or outside (STATUTORY), else the bake's assumed
//!   defaults: 25 mph for a named street, 15 for a nameless one (ASSUMED,
//!   `segments::resolve_speed`). No class table is added.
//! * **Corner speed** is `ff_core::data::corners::corner_speed_side_mph` at
//!   the corner's measured angle and side, priced loaded
//!   ([`PLANNED_LOAD_FRACTION`]).
//! * **Shed rate** is `APPROACH_DECEL_MPS2`, the rate the speed keeper plans
//!   a slowdown at. **Build rate** is `KEEPER_BUILD_MPS2`, the rate it
//!   builds speed on a street at.
//! * **What counts as a turn** is what gets a turn cue in the chain:
//!   a change of street (`segments::collapse_segments`) whose heading swings
//!   [`TURN_MIN_DEG`] or more. A straight-through, a gentle "Continue onto"
//!   and a bend within one street cost nothing.
//!
//! The shed and the build are priced apart, each against its own street, so
//! two corners a short block apart are charged a little more than a truck
//! that never reaches the street's speed between them spends. The search
//! never turns back on the edge it arrived on: a combination cannot U-turn
//! on a street.
//!
//! Nor does it turn around through a short connector: two corners that bring
//! the truck back onto the street it just left, heading the other way, with
//! no more than [`TURNAROUND_MAX_MI`] between them. That is a U-turn through
//! a median opening or around a short cross piece, which a combination
//! cannot make. The search allows one only where no other path reaches the
//! end.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::sync::Arc;

use ff_core::data::corners::{corner_speed_side_mph, CornerSide};
use ff_core::settings::Settings;
use ff_core::sim::limit_ease::{paced_time_scale, slowdown_mi, EaseClock};
use ff_core::sim::trip_models::{APPROACH_DECEL_MPS2, KEEPER_BUILD_MPS2, MPH_PER_MPS};

use super::router::{Edge, Miles, RouteGraph};
use super::segments::{
    is_named, street_name, RawEdge, JUNCTION_LINK, TURN_LOOKOUT_MI, TURN_MIN_DEG,
};
use crate::pyjson::Value;
use crate::pyobj;

/// The load a corner is priced at: full. A chain is baked once for every
/// trip, and the loaded corner is the slower one.
pub const PLANNED_LOAD_FRACTION: f64 = 1.0;
/// The bake's assumed limit for a named street with no reading and no
/// statute (`segments::resolve_speed`).
pub const ASSUMED_NAMED_MPH: f64 = 25.0;
/// The same for a road with no name of its own.
pub const ASSUMED_NAMELESS_MPH: f64 = 15.0;

/// The longest connector a turnaround is counted through: 420 ft, the
/// short block of the facility-streets playtest survey. Of the reversals
/// the time search first baked, 296 of 303 ran through a piece this short or
/// shorter; the shortest-by-miles router had made 7.
pub const TURNAROUND_MAX_MI: f64 = 420.0 / 5280.0;
/// The heading swing, across both corners, that counts as turning around.
pub const TURNAROUND_DEG: f64 = 150.0;

/// The leading or trailing compass word of a street name: "Northwest 36th
/// Street" and "North 36th Street" are one street whose quadrant changed.
const COMPASS_WORDS: [&str; 16] = [
    "north",
    "south",
    "east",
    "west",
    "northeast",
    "northwest",
    "southeast",
    "southwest",
    "n",
    "s",
    "e",
    "w",
    "ne",
    "nw",
    "se",
    "sw",
];

/// The street name with any leading or trailing compass word dropped, in
/// lower case: the part a quadrant change does not touch.
pub fn street_stem(road: &str) -> String {
    let base = street_name(road).to_lowercase();
    let mut words: Vec<&str> = base.split_whitespace().collect();
    let is_compass = |w: &str| COMPASS_WORDS.contains(&w.trim_end_matches('.'));
    if words.len() > 2 && words.first().is_some_and(|w| is_compass(w)) {
        words.remove(0);
    }
    if words.len() > 2 && words.last().is_some_and(|w| is_compass(w)) {
        words.pop();
    }
    words.join(" ")
}

/// The layer's provenance for how a chain's streets are chosen, written to
/// `generated.street_choice` on every run.
pub fn street_choice_sources() -> Value {
    Value::Object(pyobj! {
        "cost" => "derived: the fastest path in seconds at the wheel at the game's default \
            pacing (relaxed). Each edge's world time, at its read maxspeed (a km/h sign \
            converted exactly), else 25 mph on a named street and 15 mph on a nameless one \
            (assumed), is divided by the game's clock compression at that speed. A change of \
            street that turns 28 degrees or more adds the truck's corner losses: braking from \
            the street's speed to the loaded corner speed of ff_core's corner model at the \
            keeper's planning rate on the real clock (the game pins a street corner to real \
            time), and building back at the keeper's build rate on the paced clock. The \
            search runs on edges, so no chain turns back on itself, and it takes no turnaround: \
            two corners back onto the street just left, the other way, through a median opening \
            or cross piece of 420 ft or less, unless no other path reaches the end.",
        "truck_rules" => "read: oneway=* (a roundabout is one way unless tagged), maxheight \
            under 13 ft 6 in, maxweight or maxweight:hgv under 40 tons, hgv, motor_vehicle, \
            vehicle or goods=no, closed access, and blocking barrier nodes. read, by topology: a \
            lift_gate with no access tag on a public way of a movable bridge, or on a public \
            way sharing a node with one, is the bridge's traffic gate and does not close the \
            street.",
        "departure" => "derived: each chain's departure starts where its arrival ends, leaves \
            by the yard road the arrival came in on, and is routed to the node the arrival \
            starts from under the same rules, so it keeps to one-way streets; a row without \
            one departs on its arrival reversed.",
        "snap" => "derived: where the road node nearest the endpoint, or nearest the town \
            centre, cannot be reached (or left) on legal streets while the two meet once \
            one-way streets are ignored, the chain ends (or starts) at the nearest node that \
            can, within the same radius; a row so ended says how far in end_resnapped. An \
            endpoint cut off by a way closed to the truck stays disconnected.",
        "counted_not_weighed" => "read and counted in coverage.streets: miles on \
            highway=residential and on hgv=designated ways. The router weighs neither \
            (rulings of 2026-12-10).",
    })
}

/// The limit an edge is timed at, in mph.
pub fn edge_mph(g: &RouteGraph, from: i64, edge: &Edge) -> f64 {
    // The limit the stored segment will give the game (`street_fill`)
    // first: a street's own reading may not be the one its segment keeps.
    if let Some(&mph) = g.fill_mph.get(&(from.min(edge.to), from.max(edge.to))) {
        return mph;
    }
    if let Some(mph) = edge.mph {
        return mph;
    }
    if is_named(&edge.road) {
        ASSUMED_NAMED_MPH
    } else {
        ASSUMED_NAMELESS_MPH
    }
}

/// The pacing a chain is priced at: the game's default (`Settings`), which
/// is relaxed. A chain is baked once for every pacing; the default is the
/// one most players drive.
pub fn priced_time_scale() -> f64 {
    Settings::default().time_scale
}

/// Seconds at the wheel to drive `miles` at `mph` on a clock paced at
/// `full`: world seconds over the game's compression at that speed
/// (`limit_ease::paced_time_scale`).
pub fn link_secs(miles: f64, mph: f64, full: f64) -> f64 {
    let mph = mph.max(1.0);
    miles * 3600.0 / (mph * paced_time_scale(full.max(1.0), mph))
}

/// Seconds at the wheel lost changing speed between `street_mph` and
/// `corner_mph` at `rate_mps2`, against driving the same road at the
/// street's speed on the `full` clock. `clock` is the clock the change runs
/// on. Zero where the corner is as fast as the street.
pub fn change_loss_s(
    street_mph: f64,
    corner_mph: f64,
    rate_mps2: f64,
    clock: EaseClock,
    full: f64,
) -> f64 {
    if street_mph <= corner_mph || rate_mps2 <= 0.0 {
        return 0.0;
    }
    let rate_mph_s = rate_mps2 * MPH_PER_MPS;
    let taken = (street_mph - corner_mph) / rate_mph_s;
    let miles = slowdown_mi(street_mph, corner_mph, rate_mph_s, clock);
    taken - link_secs(miles, street_mph, full)
}

/// The signed heading change from `inbound` to `outbound`, degrees, right
/// positive (as `segments::turn_geometry` reads it).
pub fn heading_change(inbound: f64, outbound: f64) -> f64 {
    (outbound - inbound + 180.0).rem_euclid(360.0) - 180.0
}

/// The seconds at the wheel a corner of `delta` degrees costs between a
/// street at `in_mph` and one at `out_mph`, on a clock paced at `full`.
/// Zero under [`TURN_MIN_DEG`]. The shed runs on the real clock (the game
/// pins it from the corner's brake point in, `Trip::real_time_override`);
/// the build runs on the paced clock, compressed by the truck's speed.
pub fn turn_secs(delta: f64, in_mph: f64, out_mph: f64, full: f64) -> f64 {
    if delta.abs() < TURN_MIN_DEG {
        return 0.0;
    }
    let side = if delta > 0.0 {
        CornerSide::Right
    } else {
        CornerSide::Left
    };
    let corner = corner_speed_side_mph(Some(delta.abs()), side, PLANNED_LOAD_FRACTION);
    let full = full.max(1.0);
    change_loss_s(
        in_mph,
        corner.min(in_mph),
        APPROACH_DECEL_MPS2,
        EaseClock::Fixed(1.0),
        full,
    ) + change_loss_s(
        out_mph,
        corner.min(out_mph),
        KEEPER_BUILD_MPS2,
        EaseClock::Paced(full),
        full,
    )
}

/// The limit an edge is driven at on a path: a slip lane after a street
/// takes that street's (`on_street`), the segment it joins; any other edge
/// its own ([`edge_mph`]).
fn step_mph(g: &RouteGraph, from: i64, edge: &Edge, on_street: Option<f64>) -> f64 {
    match on_street {
        Some(mph) if edge.road.as_ref() == JUNCTION_LINK => mph,
        _ => edge_mph(g, from, edge),
    }
}

/// The seconds of the corner from a street left at `(tail heading, mph)`
/// onto one entered at `(head heading, mph)`. On a turned-around graph the
/// truck drives the corner the other way, so the angle falls on the other
/// hand and the two streets' speeds swap ends.
fn corner_secs(
    g: &RouteGraph,
    (tail, in_mph): (f64, f64),
    (head, out_mph): (f64, f64),
    full: f64,
) -> f64 {
    let delta = heading_change(tail, head);
    if g.mirrored {
        turn_secs(-delta, out_mph, in_mph, full)
    } else {
        turn_secs(delta, in_mph, out_mph, full)
    }
}

/// The router's price, in seconds at the wheel at `full`, of a path found on
/// `g` ([`fastest`]) and given as its nodes: the same links and corners the
/// search added up. An edge `g` does not hold (the facility's private road)
/// is timed at its own limit, or 15 mph, with no corner. With `limits`,
/// edge `i` is timed at `limits[i]` instead (the stored segments' limits),
/// which tells a limit the router guessed apart from a corner it measured
/// apart. For the bake's check of the router against the stored chain.
pub fn path_secs(
    g: &RouteGraph,
    nodes: &[i64],
    raw: &[RawEdge],
    full: f64,
    limits: Option<&[f64]>,
) -> f64 {
    let mut secs = 0.0;
    let mut street: Option<Arc<str>> = None;
    let (mut tail, mut mph_on, mut link_mi) = (0.0, 0.0, 0.0);
    for (i, pair) in nodes.windows(2).enumerate() {
        let (from, to) = (pair[0], pair[1]);
        let found = g
            .edges
            .get(&from)
            .into_iter()
            .flatten()
            .filter(|e| e.to == to)
            .min_by(|a, b| a.miles.total_cmp(&b.miles));
        let Some(edge) = found else {
            let (miles, mph) = raw
                .get(i)
                .map_or((0.0, 15.0), |e| (e.miles, e.mph.unwrap_or(15.0)));
            secs += link_secs(miles, mph, full);
            continue;
        };
        let link = edge.road.as_ref() == JUNCTION_LINK;
        let mph = match limits.and_then(|l| l.get(i)) {
            Some(&mph) => mph,
            None => step_mph(g, from, edge, street.is_some().then_some(mph_on)),
        };
        if matches!(&street, Some(current) if !link && new_street(current, &edge.road)) {
            secs += corner_secs(g, (tail, mph_on), (edge.head_deg, mph), full);
        }
        secs += link_secs(edge.miles, mph, full);
        if link && street.is_some() {
            link_mi += edge.miles;
            tail = carried_tail(tail, link_mi, edge.tail_deg);
        } else {
            if !link {
                street = Some(Arc::clone(&edge.road));
            }
            tail = edge.tail_deg;
            mph_on = mph;
            link_mi = 0.0;
        }
    }
    secs
}

/// Does going from the street `current` onto `next` start a new spoken
/// street? The same rule `collapse_segments` joins runs by: the same label,
/// or one named street whose route ref or compass word changed.
pub fn new_street(current: &str, next: &str) -> bool {
    if current == next {
        return false;
    }
    if !(is_named(current) && is_named(next)) {
        return true;
    }
    street_name(current) != street_name(next) && street_stem(current) != street_stem(next)
}

/// One search state: the edge `edges[from][idx]` just driven, and where
/// the chain stands in [`Stretch`] order.
type State = (i64, u32, Stretch);

/// A public service way belongs at a chain's ends, where a yard or a ramp
/// is reached; a chain that leaves a street for one and comes back to a
/// street cuts through somebody's lot (director ruling 2026-12-10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Stretch {
    /// Only service ways so far: the yard a departure starts in.
    Lead,
    /// A street has been driven.
    Streets,
    /// Untyped service ways after the streets. A street may follow only
    /// where no path keeps them at the end (port and industrial park roads
    /// are often untyped).
    Tail,
    /// A service way tagged no through road after the streets
    /// (`router::NOT_THROUGH_SERVICE`). No street ever follows.
    ClosedTail,
}

/// The kind of way an edge runs on, for [`Stretch`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Street,
    Service,
    NotThrough,
}

impl Stretch {
    /// The stretch after driving a `way` edge, or `None` where the rule
    /// forbids it. `lenient` lets an untyped service way lie between streets.
    fn next(self, way: Way, lenient: bool) -> Option<Stretch> {
        match (self, way) {
            (Stretch::Lead, Way::Service | Way::NotThrough) => Some(Stretch::Lead),
            (Stretch::Lead | Stretch::Streets, Way::Street) => Some(Stretch::Streets),
            (Stretch::Streets | Stretch::Tail, Way::Service) => Some(Stretch::Tail),
            (_, Way::NotThrough) | (Stretch::ClosedTail, Way::Service) => Some(Stretch::ClosedTail),
            (Stretch::Tail, Way::Street) => lenient.then_some(Stretch::Streets),
            (Stretch::ClosedTail, Way::Street) => None,
        }
    }
}

struct Reached {
    secs: f64,
    miles: f64,
    prev: Option<State>,
    /// The street the truck is on; `None` before the first named street
    /// (a junction link at the very start joins the street after it).
    street: Option<Arc<str>>,
    /// Miles driven on `street` so far.
    street_mi: f64,
    /// The street before `street`, and the heading the truck left it on.
    before: Option<(Arc<str>, f64)>,
    /// The heading the next corner is measured from, and the limit of the
    /// last street driven ([`carried_tail`]).
    street_tail: f64,
    street_mph: f64,
    /// Miles of junction link driven since that street.
    link_mi: f64,
}

/// The heading a corner after a junction link is measured from: the street
/// the truck left while the link is shorter than [`TURN_LOOKOUT_MI`], the
/// link's own beyond that. The spoken cue reads its corner that far back
/// along the path (`segments::turn_geometry`), so a slip lane's bend is part
/// of the corner and a long connector's is not.
fn carried_tail(street_tail: f64, link_mi: f64, link_tail: f64) -> f64 {
    if link_mi < TURN_LOOKOUT_MI {
        street_tail
    } else {
        link_tail
    }
}

/// The fastest path, as nodes and the edges between them, from `start` to
/// `end`, never past `limit_mi` road miles. `None` when the end is not
/// reached. Service ways stay at the chain's ends ([`Stretch`]). An untyped
/// one may lie between streets only where no path keeps it at the end; one
/// tagged no through road never does.
///
/// A turnaround through a short connector ([`TURNAROUND_MAX_MI`]) is taken
/// only where no path without one reaches the end.
pub fn fastest(g: &RouteGraph, start: i64, end: i64, limit_mi: f64) -> Option<Vec<(i64, Edge)>> {
    fastest_with(g, start, end, limit_mi, true, true)
        .or_else(|| fastest_with(g, start, end, limit_mi, false, true))
        .or_else(|| fastest_with(g, start, end, limit_mi, true, false))
        .or_else(|| fastest_with(g, start, end, limit_mi, false, false))
}

/// Does turning, after `street_mi` on the current street, onto `next`, at heading
/// `next_head`, bring the truck back onto the street it just left, the
/// other way, through a connector of [`TURNAROUND_MAX_MI`] or less?
fn turns_around(
    street_mi: f64,
    before: Option<&(Arc<str>, f64)>,
    next: &str,
    next_head: f64,
) -> bool {
    let Some((left, left_heading)) = before else {
        return false;
    };
    street_mi <= TURNAROUND_MAX_MI
        && !new_street(left, next)
        && heading_change(*left_heading, next_head).abs() >= TURNAROUND_DEG
}

fn fastest_with(
    g: &RouteGraph,
    start: i64,
    end: i64,
    limit_mi: f64,
    service_at_ends: bool,
    no_turnaround: bool,
) -> Option<Vec<(i64, Edge)>> {
    let stretch_after = |stretch: Stretch, from: i64, to: i64| {
        let way = if g.not_through.contains(&(from, to)) {
            Way::NotThrough
        } else if g.service.contains(&(from, to)) {
            Way::Service
        } else {
            Way::Street
        };
        stretch.next(way, !service_at_ends)
    };
    let full = priced_time_scale();
    let mut best: HashMap<State, Reached> = HashMap::new();
    let mut heap: BinaryHeap<Reverse<(Miles, State)>> = BinaryHeap::new();
    let allowed =
        |from: i64, edge: &Edge| !(g.truck_legal && g.no_truck.contains(&(from, edge.to)));
    let offer = |best: &mut HashMap<State, Reached>,
                 heap: &mut BinaryHeap<Reverse<(Miles, State)>>,
                 state: State,
                 reached: Reached| {
        if reached.miles > limit_mi {
            return;
        }
        if best.get(&state).is_none_or(|have| reached.secs < have.secs) {
            heap.push(Reverse((Miles(reached.secs), state)));
            best.insert(state, reached);
        }
    };
    for (idx, edge) in g.edges.get(&start).into_iter().flatten().enumerate() {
        if !allowed(start, edge) {
            continue;
        }
        let Some(stretch) = stretch_after(Stretch::Lead, start, edge.to) else {
            continue;
        };
        let street = (edge.road.as_ref() != JUNCTION_LINK).then(|| Arc::clone(&edge.road));
        let mph = edge_mph(g, start, edge);
        let reached = Reached {
            secs: link_secs(edge.miles, mph, full),
            miles: edge.miles,
            prev: None,
            street,
            street_mi: edge.miles,
            before: None,
            street_tail: edge.tail_deg,
            street_mph: mph,
            link_mi: 0.0,
        };
        offer(&mut best, &mut heap, (start, idx as u32, stretch), reached);
    }
    let mut done: Option<State> = None;
    while let Some(Reverse((Miles(secs), state))) = heap.pop() {
        let Some(at) = best.get(&state) else { continue };
        if secs > at.secs {
            continue;
        }
        let (from, idx, stretch) = state;
        let edge = &g.edges[&from][idx as usize];
        let node = edge.to;
        if node == end {
            done = Some(state);
            break;
        }
        // A gate is reached and never driven through.
        if g.truck_legal && g.barriers.contains(&node) {
            continue;
        }
        let (miles, street) = (at.miles, at.street.clone());
        let (street_mi, before) = (at.street_mi, at.before.clone());
        let (in_tail, in_mph, link_mi) = (at.street_tail, at.street_mph, at.link_mi);
        for (next_idx, next) in g.edges.get(&node).into_iter().flatten().enumerate() {
            if next.to == from || !allowed(node, next) {
                continue;
            }
            let Some(next_stretch) = stretch_after(stretch, node, next.to) else {
                continue;
            };
            let link = next.road.as_ref() == JUNCTION_LINK;
            let out_mph = step_mph(g, node, next, street.is_some().then_some(in_mph));
            let changes =
                matches!(&street, Some(current) if !link && new_street(current, &next.road));
            if changes
                && no_turnaround
                && turns_around(street_mi, before.as_ref(), &next.road, next.head_deg)
            {
                continue;
            }
            let turn = if changes {
                corner_secs(g, (in_tail, in_mph), (next.head_deg, out_mph), full)
            } else {
                0.0
            };
            let reached = Reached {
                secs: secs + turn + link_secs(next.miles, out_mph, full),
                miles: miles + next.miles,
                prev: Some(state),
                street: if link {
                    street.clone()
                } else {
                    Some(Arc::clone(&next.road))
                },
                street_mi: if changes {
                    next.miles
                } else {
                    street_mi + next.miles
                },
                before: match &street {
                    Some(current) if changes => Some((Arc::clone(current), in_tail)),
                    _ => before.clone(),
                },
                street_tail: if link {
                    carried_tail(in_tail, link_mi + next.miles, next.tail_deg)
                } else {
                    next.tail_deg
                },
                street_mph: if link { in_mph } else { out_mph },
                link_mi: if link { link_mi + next.miles } else { 0.0 },
            };
            offer(
                &mut best,
                &mut heap,
                (node, next_idx as u32, next_stretch),
                reached,
            );
        }
    }
    let mut state = done?;
    let mut steps = Vec::new();
    loop {
        let (from, idx, _) = state;
        steps.push((from, g.edges[&from][idx as usize].clone()));
        match best[&state].prev {
            Some(prev) => state = prev,
            None => break,
        }
    }
    steps.reverse();
    Some(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_service_way_stays_at_the_chains_ends() {
        // Main Street (1-2-3) and a driveway shortcut (2-5-4) to Oak Street
        // (4-6), against the long way round on Main and Oak (3-4).
        let mut g = RouteGraph::default();
        let main: Arc<str> = Arc::from("Main Street");
        let oak: Arc<str> = Arc::from("Oak Street");
        let lane: Arc<str> = Arc::from("a service road");
        g.add_edge(1, 2, &main, 0.1, Some(25.0));
        g.add_edge(2, 3, &main, 0.5, Some(25.0));
        g.add_edge(3, 4, &oak, 0.5, Some(25.0));
        g.add_edge(4, 6, &oak, 0.1, Some(25.0));
        g.add_edge(2, 5, &lane, 0.05, Some(25.0));
        g.add_edge(5, 4, &lane, 0.05, Some(25.0));
        for pair in [(2, 5), (5, 2), (5, 4), (4, 5)] {
            g.service.insert(pair);
        }
        let nodes = |steps: Vec<(i64, Edge)>| -> Vec<i64> {
            steps.iter().map(|(_, edge)| edge.to).collect()
        };
        assert_eq!(nodes(fastest(&g, 1, 6, 5.0).unwrap()), vec![2, 3, 4, 6]);
        // Into a yard at the end, the service way is the way in.
        assert_eq!(nodes(fastest(&g, 1, 5, 5.0).unwrap()), vec![2, 5]);
        // Where only the cut-through connects, an untyped service way stands
        // in; a driveway never does.
        g.edges.get_mut(&3).unwrap().retain(|edge| edge.to != 4);
        assert_eq!(nodes(fastest(&g, 1, 6, 5.0).unwrap()), vec![2, 5, 4, 6]);
        g.not_through.extend([(2, 5), (5, 2)]);
        assert!(fastest(&g, 1, 6, 5.0).is_none());
    }

    #[test]
    fn the_truck_does_not_turn_around_through_a_median_opening() {
        // A divided Main Street: east carriageway 1-2-3-4, west 14-13-12-11,
        // a 0.02 mile opening 2-12. The end, 11, lies back west. The opening
        // is the quick way; the long way round leaves at 4 by Oak Street
        // (4-5, 5-6) and comes back on Elm Street (6-13).
        let mut g = RouteGraph::default();
        let main: Arc<str> = Arc::from("Main Street");
        let gap: Arc<str> = Arc::from("Cross Street");
        let oak: Arc<str> = Arc::from("Oak Street");
        let elm: Arc<str> = Arc::from("Elm Street");
        let mut one_way = |a: i64, b: i64, road: &Arc<str>, mi: f64, head: f64| {
            g.add_directed(a, b, road, mi, Some(25.0), (head, head));
        };
        one_way(1, 2, &main, 0.1, 90.0);
        one_way(2, 3, &main, 0.1, 90.0);
        one_way(3, 4, &main, 0.1, 90.0);
        one_way(14, 13, &main, 0.1, 270.0);
        one_way(13, 12, &main, 0.1, 270.0);
        one_way(12, 11, &main, 0.1, 270.0);
        one_way(2, 12, &gap, 0.02, 0.0);
        one_way(4, 5, &oak, 0.3, 0.0);
        one_way(5, 6, &oak, 0.3, 270.0);
        one_way(6, 13, &elm, 0.2, 180.0);
        let nodes = |steps: Vec<(i64, Edge)>| -> Vec<i64> {
            steps.iter().map(|(_, edge)| edge.to).collect()
        };
        assert_eq!(
            nodes(fastest(&g, 1, 11, 5.0).unwrap()),
            vec![2, 3, 4, 5, 6, 13, 12, 11]
        );
        // With no way round, the opening is still taken.
        g.edges.get_mut(&4).unwrap().clear();
        assert_eq!(nodes(fastest(&g, 1, 11, 5.0).unwrap()), vec![2, 12, 11]);
    }

    #[test]
    fn a_right_taken_on_a_slip_lane_costs_the_whole_corner() {
        // Commerce Street east (1-2), then a slip lane (2-3) that bends 45
        // degrees right before it meets Riverfront Boulevard south (3-4):
        // a square right in all. Staying on Commerce (2-5-4) is 0.6 mile
        // longer but has no corner. Measured from the slip lane's end the
        // right is 45 degrees and costs nothing at 25 mph; measured from
        // Commerce, as the cue is, it costs more than the extra street.
        let mut g = RouteGraph::default();
        let commerce: Arc<str> = Arc::from("Commerce Street");
        let link: Arc<str> = Arc::from(JUNCTION_LINK);
        let riverfront: Arc<str> = Arc::from("Riverfront Boulevard");
        g.add_directed(1, 2, &commerce, 0.1, Some(25.0), (90.0, 90.0));
        g.add_directed(2, 3, &link, 0.02, Some(25.0), (100.0, 135.0));
        g.add_directed(3, 4, &riverfront, 0.1, Some(25.0), (180.0, 180.0));
        g.add_directed(2, 5, &commerce, 0.35, Some(25.0), (90.0, 90.0));
        g.add_directed(5, 4, &commerce, 0.35, Some(25.0), (200.0, 200.0));
        let nodes = |steps: Vec<(i64, Edge)>| -> Vec<i64> {
            steps.iter().map(|(_, edge)| edge.to).collect()
        };
        let full = priced_time_scale();
        assert_eq!(turn_secs(45.0, 25.0, 25.0, full), 0.0);
        assert!(turn_secs(90.0, 25.0, 25.0, full) > link_secs(0.6, 25.0, full));
        assert_eq!(nodes(fastest(&g, 1, 4, 5.0).unwrap()), vec![2, 5, 4]);
        // A connector longer than the cue's lookout is a road of its own:
        // the cue reads the corner off its end, and so does the price.
        let mut long = RouteGraph::default();
        long.add_directed(1, 2, &commerce, 0.1, Some(25.0), (90.0, 90.0));
        long.add_directed(2, 3, &link, 0.1, Some(25.0), (100.0, 135.0));
        long.add_directed(3, 4, &riverfront, 0.1, Some(25.0), (180.0, 180.0));
        long.add_directed(2, 5, &commerce, 0.35, Some(25.0), (90.0, 90.0));
        long.add_directed(5, 4, &commerce, 0.35, Some(25.0), (200.0, 200.0));
        assert_eq!(nodes(fastest(&long, 1, 4, 5.0).unwrap()), vec![2, 3, 4]);
    }

    #[test]
    fn a_square_right_off_a_25_street_costs_the_shed_and_the_build() {
        // At real time: 25 mph is 11.18 m/s; a loaded square right is 9 mph,
        // 4.02 m/s.
        let v: f64 = 25.0 / MPH_PER_MPS;
        let vc: f64 = 9.0 / MPH_PER_MPS;
        let want = (v - vc).powi(2) / (2.0 * APPROACH_DECEL_MPS2 * v)
            + (v - vc).powi(2) / (2.0 * KEEPER_BUILD_MPS2 * v);
        assert!((turn_secs(90.0, 25.0, 25.0, 1.0) - want).abs() < 1e-9);
        assert!(turn_secs(90.0, 25.0, 25.0, 1.0) > 10.0);
        // A square left is taken faster, so it costs less.
        assert!(turn_secs(-90.0, 25.0, 25.0, 1.0) < turn_secs(90.0, 25.0, 25.0, 1.0));
    }

    #[test]
    fn under_compression_a_corner_costs_more_than_the_street_it_replaces() {
        // Relaxed pacing: a mile of 25 mph street goes by at 7x (the game's
        // paced clock at 25 mph), but the shed into the corner runs on the
        // real clock, so the corner is worth far more street than at 1x.
        let full = priced_time_scale();
        assert_eq!(full, 10.0);
        let mile_real = link_secs(1.0, 25.0, 1.0);
        let mile_paced = link_secs(1.0, 25.0, full);
        assert!((mile_real / mile_paced - paced_time_scale(full, 25.0)).abs() < 1e-9);
        let corner_real = turn_secs(90.0, 25.0, 25.0, 1.0);
        let corner_paced = turn_secs(90.0, 25.0, 25.0, full);
        assert!(corner_paced / mile_paced > 3.0 * corner_real / mile_real);
        // The shed alone is all real seconds less the road it covers at pace.
        let a = APPROACH_DECEL_MPS2 * MPH_PER_MPS;
        let shed = change_loss_s(25.0, 9.0, APPROACH_DECEL_MPS2, EaseClock::Fixed(1.0), full);
        let road = (25.0_f64.powi(2) - 81.0) / (7200.0 * a);
        assert!((shed - (16.0 / a - link_secs(road, 25.0, full))).abs() < 1e-9);
    }

    #[test]
    fn a_straight_through_and_a_slow_street_cost_no_corner() {
        assert_eq!(turn_secs(20.0, 45.0, 45.0, 10.0), 0.0);
        assert_eq!(turn_secs(-27.9, 45.0, 45.0, 10.0), 0.0);
        // A street already under the corner speed loses nothing to it.
        assert_eq!(turn_secs(90.0, 8.0, 8.0, 10.0), 0.0);
    }

    #[test]
    fn a_quadrant_change_is_one_street() {
        assert!(!new_street("Northwest 36th Street", "North 36th Street"));
        assert!(!new_street("Main Street NW", "Main Street NE"));
        assert!(!new_street("Gateway Drive (US 2)", "Gateway Drive"));
        assert!(new_street("North Street", "South Street"));
        assert!(new_street("Bay Street", "East 26th Street"));
        assert!(new_street("a side street", "a service road"));
        assert!(!new_street("a side street", "a side street"));
    }
}
