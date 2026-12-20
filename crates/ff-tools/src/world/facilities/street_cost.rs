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

use std::cell::Cell;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::sync::Arc;

use ff_core::data::corners::{corner_speed_side_mph, CornerSide};
use ff_core::settings::Settings;
use ff_core::sim::limit_ease::{paced_time_scale, slowdown_mi, EaseClock};
use ff_core::sim::trip_models::{APPROACH_DECEL_MPS2, KEEPER_BUILD_MPS2, MPH_PER_MPS};

use super::corner_geometry::{ahead_points, corner_delta, Pending};
use super::router::{Edge, Miles, RouteGraph};
use super::segments::{
    is_named, street_name, RawEdge, JUNCTION_LINK, TURN_LOOKOUT_MI, TURN_MIN_DEG, UNNAMED_SERVICE,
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

/// The seconds of a corner of `delta` degrees (`corner_geometry`) from a
/// street at `in_mph` onto one at `out_mph`. On a turned-around graph the
/// truck drives the corner the other way, so the angle falls on the other
/// hand and the two streets' speeds swap ends.
fn corner_secs(g: &RouteGraph, delta: f64, in_mph: f64, out_mph: f64, full: f64) -> f64 {
    if g.mirrored {
        turn_secs(-delta, out_mph, in_mph, full)
    } else {
        turn_secs(delta, in_mph, out_mph, full)
    }
}

/// Points from the node `state` reached back along the path the search
/// came by, while it stays on the street being left (or a junction link),
/// until [`TURN_LOOKOUT_MI`] is covered. The node itself comes first.
fn back_points(g: &RouteGraph, best: &HashMap<State, Reached>, state: State) -> Vec<(f64, f64)> {
    let (from, idx, ..) = state;
    let edge = &g.edges[&from][idx as usize];
    let (Some(&end), Some(&start)) = (g.nodes.get(&edge.to), g.nodes.get(&from)) else {
        return Vec::new();
    };
    let mut points = vec![end, start];
    let street = best.get(&state).and_then(|r| r.street.clone());
    let (mut total, mut cur) = (edge.miles, state);
    while total < TURN_LOOKOUT_MI {
        let Some(prev) = best.get(&cur).and_then(|r| r.prev) else {
            break;
        };
        let (pf, pi, ..) = prev;
        let pe = &g.edges[&pf][pi as usize];
        let on_street = pe.road.as_ref() == JUNCTION_LINK
            || street.as_ref().is_none_or(|s| !new_street(s, &pe.road));
        let Some(&point) = g.nodes.get(&pf).filter(|_| on_street) else {
            break;
        };
        points.push(point);
        total += pe.miles;
        cur = prev;
    }
    points
}

/// The router's price, in seconds at the wheel at `full`, of a path found on
/// `g` ([`fastest`]) and given as its nodes: the same links and corners the
/// search added up, each corner read by `corner_geometry`. The facility's
/// private road, which `g` does not hold, is one more street ("a service
/// road", as it is spoken): timed at its own limit or 15 mph, with the
/// corner onto it or off it read off the path. With `limits`, edge `i` is
/// timed at `limits[i]` instead (the stored segments' limits), which tells a
/// limit the router guessed apart from a corner it measured apart. For the
/// bake's check of the router against the stored chain.
pub fn path_secs(
    g: &RouteGraph,
    nodes: &[i64],
    raw: &[RawEdge],
    full: f64,
    limits: Option<&[f64]>,
) -> f64 {
    let point = |n: i64| g.nodes.get(&n).or_else(|| g.yard_nodes.get(&n)).copied();
    // Points back from nodes[i] to nodes[start], the junction first.
    let back_from = |i: usize, start: usize| -> Vec<(f64, f64)> {
        let mut points: Vec<(f64, f64)> = point(nodes[i]).into_iter().collect();
        let (mut k, mut total) = (i, 0.0);
        while k > start && total < TURN_LOOKOUT_MI {
            k -= 1;
            total += raw.get(k).map_or(0.0, |e| e.miles);
            points.extend(point(nodes[k]));
        }
        points
    };
    let yard: Arc<str> = Arc::from(UNNAMED_SERVICE);
    let mut secs = 0.0;
    let mut street: Option<Arc<str>> = None;
    let (mut mph_on, mut street_from) = (0.0, 0);
    let mut pending: Option<Pending> = None;
    for (i, pair) in nodes.windows(2).enumerate() {
        let (from, to) = (pair[0], pair[1]);
        let found = g
            .edges
            .get(&from)
            .into_iter()
            .flatten()
            .filter(|e| e.to == to)
            .min_by(|a, b| a.miles.total_cmp(&b.miles));
        let (road, miles, link) = match found {
            Some(edge) => (
                Arc::clone(&edge.road),
                edge.miles,
                edge.road.as_ref() == JUNCTION_LINK,
            ),
            None => (
                Arc::clone(&yard),
                raw.get(i).map_or(0.0, |e| e.miles),
                false,
            ),
        };
        let mph = match (limits.and_then(|l| l.get(i)), found) {
            (Some(&mph), _) => mph,
            (None, Some(edge)) => step_mph(g, from, edge, street.is_some().then_some(mph_on)),
            (None, None) => raw.get(i).and_then(|e| e.mph).unwrap_or(15.0),
        };
        let new = matches!(&street, Some(current) if !link && new_street(current, &road));
        let named_on = matches!(&street, Some(current) if !link && quadrant_only(current, &road));
        let last = i + 2 == nodes.len();
        if let Some(mut p) = pending.take() {
            if new || named_on || p.extend(point(to), miles) || last {
                secs += corner_secs(g, p.delta(), p.in_mph, p.out_mph, full);
            } else {
                pending = Some(p);
            }
        }
        if new || named_on {
            let mut p = Pending::new(back_from(i, street_from), mph_on, mph);
            if p.extend(point(to), miles) || last {
                secs += corner_secs(g, p.delta(), p.in_mph, p.out_mph, full);
            } else {
                pending = Some(p);
            }
            if new {
                street_from = i;
            }
        }
        secs += link_secs(miles, mph, full);
        if !(link && street.is_some()) {
            if street.is_none() && !link {
                street_from = i;
            }
            if !link {
                street = Some(road);
            }
            mph_on = mph;
        }
    }
    secs
}

/// Does going from the street `current` onto `next` start a new spoken
/// street? The same rule `collapse_segments` joins runs by: the same label,
/// or one named street whose route ref or compass word changed.
/// Is `next` the street `current` under another compass word, quadrant or
/// suffix ("Enterprise Drive" and "West Enterprise Drive")? Not a new
/// street ([`new_street`]), but the cue joins the two only where the truck
/// runs straight on (`segments::merge_same_street`): where it turns, the cue
/// calls the turn and the truck slows for it, so the router prices it.
fn quadrant_only(current: &str, next: &str) -> bool {
    !new_street(current, next) && street_name(current) != street_name(next)
}

pub fn new_street(current: &str, next: &str) -> bool {
    if current == next {
        return false;
    }
    if !(is_named(current) && is_named(next)) {
        return true;
    }
    street_name(current) != street_name(next) && street_stem(current) != street_stem(next)
}

/// The width of a band of driven miles that tells two states apart in a
/// search under a mileage bound ([`fastest`]). Inside one band a quicker
/// state still shuts out a shorter one, so a path that fits by less than a
/// band can be lost: at 0.25 mile the Jamestown cross-dock's exit 1 chain
/// lost a path 43 seconds quicker that fit by 0.16 mile.
const MILE_BAND: f64 = 0.05;

/// Wider bands for a bounded search that outgrows [`BOUNDED_STATE_CAP`].
/// 0.25 mile is the band every chain was baked with before 2026-12-11.
const WIDER_BANDS: [f64; 2] = [0.25, 1.0];

/// The most states a search under a mileage bound may hold before it
/// gives up and is run again with a wider band. A band of 0.05 mile over a
/// long budget multiplies every state by the bands it can be reached in:
/// Raleigh's company yard reached 3.7 GB in one table and the bake ran out
/// of memory (2026-12-11). Each state also holds the corner still waiting
/// on its lookout, so a state costs a few hundred bytes.
const BOUNDED_STATE_CAP: usize = 3_000_000;

/// One search state: the edge `edges[from][idx]` just driven, where the
/// chain stands in [`Stretch`] order, and the corner still waiting on its
/// lookout ([`Pending::key`], 0 for none). The waiting corner is part of
/// the state because its price is added later: a path that has paid its
/// corners must not lose this edge to one that only owes them. Under a
/// mileage bound, last, the band of miles driven ([`MILE_BAND`]).
type State = (i64, u32, Stretch, u64, u32);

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
    /// The last corner, until the path has run far enough to read it.
    pending: Option<Pending>,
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
///
/// The search first runs with no mileage bound and keeps its path if that
/// is within `limit_mi`. A bound applied edge by edge depends on the path
/// behind a state, so a quicker but longer path could take a state from a
/// shorter one, run out of miles past it, and leave the end unreached
/// (Augusta parcel hub, 2026-12-10). Only when the quickest path is too long
/// does the bounded search look for a shorter one.
pub fn fastest(g: &RouteGraph, start: i64, end: i64, limit_mi: f64) -> Option<Vec<(i64, Edge)>> {
    if let Some(replayed) = REPLAY.with(|r| {
        r.borrow()
            .as_ref()
            .map(|paths| replay(g, paths, start, end))
    }) {
        return replayed;
    }
    for (service_at_ends, no_turnaround) in
        [(true, true), (false, true), (true, false), (false, false)]
    {
        let Some(steps) =
            fastest_with(g, start, end, f64::INFINITY, service_at_ends, no_turnaround)
        else {
            // Unreached with no bound, so unreached within one.
            continue;
        };
        let miles: f64 = steps.iter().map(|(_, edge)| edge.miles).sum();
        if miles <= limit_mi {
            return Some(steps);
        }
        for band_mi in std::iter::once(MILE_BAND).chain(WIDER_BANDS) {
            match fastest_with_band(
                g,
                start,
                end,
                limit_mi,
                band_mi,
                service_at_ends,
                no_turnaround,
            ) {
                Searched::Found(steps) => return Some(steps),
                Searched::Unreached => break,
                Searched::TooManyStates => continue,
            }
        }
    }
    None
}

/// When the search prices a corner. Neither is exact: the cue reads a
/// corner's angle from the path the truck drives on past it, which the
/// search does not know at the turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CornerReading {
    /// At the turn, reading ahead along the straightest way on
    /// (`corner_geometry::ahead_points`). The state is exact; the angle is
    /// a guess where the path turns again within the lookout.
    AtTurn,
    /// Once the path has run the lookout past the corner ([`Pending`]).
    /// The angle is the cue's; the state keeps only part of the history
    /// the price reads.
    AfterLookout,
}

/// Recorded node paths, each labelled with its chain.
type ReplayPaths = Vec<(String, Vec<i64>)>;

thread_local! {
    static READING: Cell<CornerReading> = const { Cell::new(CornerReading::AfterLookout) };
    static REPLAY: std::cell::RefCell<Option<ReplayPaths>> = const { std::cell::RefCell::new(None) };
    static REPLAY_CHAIN: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// Runs `f` with every search answered from `paths`, recorded node paths,
/// in place of a search: a stored chain re-annotated on the path it was
/// routed on, never re-routed (`FF_REPLAY_PATHS`). Each path is labelled
/// with the chain it was recorded for (`default`, `departure`,
/// `exit:<terminal node>`). A search whose start and end no recorded path
/// runs through, in that order, finds nothing.
pub fn with_replay<T>(paths: Vec<(String, Vec<i64>)>, f: impl FnOnce() -> T) -> T {
    let before = REPLAY.with(|r| r.replace(Some(paths)));
    let out = f();
    REPLAY.with(|r| r.replace(before));
    out
}

/// Runs `f` with replayed searches preferring paths recorded for `chain`.
/// One site's chains share streets, so a start and an end can lie on the
/// path of another chain too, in the same order: the arrival runs through
/// an exit chain's ramp end, and a departure and the reversed arrival join
/// the same two nodes.
pub fn with_replay_chain<T>(chain: &str, f: impl FnOnce() -> T) -> T {
    let before = REPLAY_CHAIN.with(|c| c.replace(chain.to_string()));
    let out = f();
    REPLAY_CHAIN.with(|c| c.replace(before));
    out
}

/// The steps of the first recorded path that runs from `start` to `end`,
/// each edge the shortest one between its two nodes: a path recorded for
/// the chain being routed first ([`with_replay_chain`]), then any.
fn replay(
    g: &RouteGraph,
    paths: &[(String, Vec<i64>)],
    start: i64,
    end: i64,
) -> Option<Vec<(i64, Edge)>> {
    let chain = REPLAY_CHAIN.with(|c| c.borrow().clone());
    let mine = paths.iter().filter(|(c, _)| *c == chain);
    let others = paths.iter().filter(|(c, _)| *c != chain);
    mine.chain(others).find_map(|(_, path)| {
        let i = path.iter().position(|&n| n == start)?;
        let j = i + path[i..].iter().position(|&n| n == end)?;
        path[i..=j]
            .windows(2)
            .map(|pair| {
                let edge = g
                    .edges
                    .get(&pair[0])?
                    .iter()
                    .filter(|e| e.to == pair[1])
                    .min_by(|a, b| a.miles.total_cmp(&b.miles))?;
                Some((pair[0], edge.clone()))
            })
            .collect()
    })
}

/// Runs `f` with the search pricing corners by `reading`.
pub fn with_corner_reading<T>(reading: CornerReading, f: impl FnOnce() -> T) -> T {
    let before = READING.with(|r| r.replace(reading));
    let out = f();
    READING.with(|r| r.set(before));
    out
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

/// What one search found.
enum Searched {
    Found(Vec<(i64, Edge)>),
    Unreached,
    /// A bounded search passed [`BOUNDED_STATE_CAP`].
    TooManyStates,
}

/// The search with no mileage bound, which needs no band.
fn fastest_with(
    g: &RouteGraph,
    start: i64,
    end: i64,
    limit_mi: f64,
    service_at_ends: bool,
    no_turnaround: bool,
) -> Option<Vec<(i64, Edge)>> {
    match fastest_with_band(
        g,
        start,
        end,
        limit_mi,
        MILE_BAND,
        service_at_ends,
        no_turnaround,
    ) {
        Searched::Found(steps) => Some(steps),
        Searched::Unreached | Searched::TooManyStates => None,
    }
}

fn fastest_with_band(
    g: &RouteGraph,
    start: i64,
    end: i64,
    limit_mi: f64,
    band_mi: f64,
    service_at_ends: bool,
    no_turnaround: bool,
) -> Searched {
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
    // Under a mileage bound, a quicker but longer path must not take a state
    // from a shorter one that still fits: states differ by band of miles.
    let band = |miles: f64| {
        if limit_mi.is_finite() {
            (miles / band_mi).floor() as u32
        } else {
            0
        }
    };
    let full = priced_time_scale();
    let at_turn = READING.with(Cell::get) == CornerReading::AtTurn;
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
            pending: None,
        };
        offer(
            &mut best,
            &mut heap,
            (start, idx as u32, stretch, 0, 0),
            reached,
        );
    }
    let mut done: Option<State> = None;
    while let Some(Reverse((Miles(secs), state))) = heap.pop() {
        if limit_mi.is_finite() && best.len() > BOUNDED_STATE_CAP {
            return Searched::TooManyStates;
        }
        let Some(at) = best.get(&state) else { continue };
        if secs > at.secs {
            continue;
        }
        let (from, idx, stretch, ..) = state;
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
        let waiting = at.pending.clone();
        // The path behind this node, for the corners off it; read once.
        let mut back: Option<Vec<(f64, f64)>> = None;
        for (next_idx, next) in g.edges.get(&node).into_iter().flatten().enumerate() {
            if next.to == from || !allowed(node, next) {
                continue;
            }
            let Some(next_stretch) = stretch_after(stretch, node, next.to) else {
                continue;
            };
            let link = next.road.as_ref() == JUNCTION_LINK;
            let out_mph = step_mph(g, node, next, street.is_some().then_some(in_mph));
            let named_on =
                matches!(&street, Some(current) if !link && quadrant_only(current, &next.road));
            let changes =
                matches!(&street, Some(current) if !link && new_street(current, &next.road));
            if changes
                && no_turnaround
                && turns_around(street_mi, before.as_ref(), &next.road, next.head_deg)
            {
                continue;
            }
            // A corner waiting on its lookout is read once this edge ends its
            // street or covers the lookout; a corner turned here waits the
            // same way. The end of the search reads whatever waits.
            let to_point = g.nodes.get(&next.to).copied();
            let ends = next.to == end;
            let mut turn = 0.0;
            let mut pending = waiting.clone();
            if let Some(mut p) = pending.take() {
                if changes || named_on || p.extend(to_point, next.miles) || ends {
                    turn += corner_secs(g, p.delta(), p.in_mph, p.out_mph, full);
                } else {
                    pending = Some(p);
                }
            }
            if (changes || named_on) && at_turn {
                let back = back.get_or_insert_with(|| back_points(g, &best, state));
                let delta = corner_delta(back, &ahead_points(g, node, next));
                turn += corner_secs(g, delta, in_mph, out_mph, full);
            } else if changes || named_on {
                let back = back.get_or_insert_with(|| back_points(g, &best, state));
                let mut p = Pending::new(back.clone(), in_mph, out_mph);
                if p.extend(to_point, next.miles) || ends {
                    turn += corner_secs(g, p.delta(), p.in_mph, p.out_mph, full);
                } else {
                    pending = Some(p);
                }
            }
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
                pending,
            };
            let waits = reached.pending.as_ref().map_or(0, Pending::key);
            offer(
                &mut best,
                &mut heap,
                (
                    node,
                    next_idx as u32,
                    next_stretch,
                    waits,
                    band(reached.miles),
                ),
                reached,
            );
        }
    }
    let Some(mut state) = done else {
        return Searched::Unreached;
    };
    let mut steps = Vec::new();
    loop {
        let (from, idx, ..) = state;
        steps.push((from, g.edges[&from][idx as usize].clone()));
        match best[&state].prev {
            Some(prev) => state = prev,
            None => break,
        }
    }
    steps.reverse();
    Searched::Found(steps)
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

    /// Commerce Street east (1-2), a junction link from 2 to 3, and
    /// Riverfront Boulevard south from 3 to 4; Commerce also runs on 2-5-4,
    /// 0.6 mile longer than the corner but with no corner of its own.
    fn junction(link_end: (f64, f64), link_mi: f64) -> RouteGraph {
        let mut g = RouteGraph::default();
        let commerce: Arc<str> = Arc::from("Commerce Street");
        let link: Arc<str> = Arc::from(JUNCTION_LINK);
        let riverfront: Arc<str> = Arc::from("Riverfront Boulevard");
        let (lat3, lon3) = link_end;
        for (node, at) in [
            (1, (0.0, -0.002)),
            (2, (0.0, 0.0)),
            (3, link_end),
            (4, (lat3 - 0.0015, lon3)),
            (5, (0.0, 0.005)),
        ] {
            g.nodes.insert(node, at);
        }
        g.add_directed(1, 2, &commerce, 0.14, Some(25.0), (90.0, 90.0));
        g.add_directed(2, 3, &link, link_mi, Some(25.0), (100.0, 135.0));
        g.add_directed(3, 4, &riverfront, 0.1, Some(25.0), (180.0, 180.0));
        g.add_directed(2, 5, &commerce, 0.35, Some(25.0), (90.0, 90.0));
        g.add_directed(5, 4, &commerce, 0.35, Some(25.0), (200.0, 200.0));
        g
    }

    #[test]
    fn a_right_taken_on_a_slip_lane_costs_the_whole_corner() {
        // The slip lane (0.02 mile) bends 45 degrees right before it meets
        // Riverfront: a square right in all. Read off the slip lane's own
        // end the right is 45 degrees and costs nothing at 25 mph; read
        // 0.04 mile back along the path, as the cue reads it, it costs
        // more than the extra street.
        let nodes = |steps: Vec<(i64, Edge)>| -> Vec<i64> {
            steps.iter().map(|(_, edge)| edge.to).collect()
        };
        let full = priced_time_scale();
        assert_eq!(turn_secs(45.0, 25.0, 25.0, full), 0.0);
        assert!(turn_secs(90.0, 25.0, 25.0, full) > link_secs(0.6, 25.0, full));
        let slip = junction((-0.0002, 0.0002), 0.02);
        assert_eq!(nodes(fastest(&slip, 1, 4, 5.0).unwrap()), vec![2, 5, 4]);
        // A connector longer than the cue's lookout is a road of its own:
        // the cue reads the corner off its end, and so does the price.
        let long = junction((-0.001, 0.001), 0.1);
        assert_eq!(nodes(fastest(&long, 1, 4, 5.0).unwrap()), vec![2, 3, 4]);
    }

    #[test]
    fn the_turn_into_a_private_yard_road_is_priced_like_any_corner() {
        // Oak Street east (1-2), then the facility's private road south
        // from 2 to 3: a square right the cue calls and the truck slows for.
        let mut g = RouteGraph::default();
        let oak: Arc<str> = Arc::from("Oak Street");
        g.nodes.insert(1, (0.0, -0.003));
        g.nodes.insert(2, (0.0, 0.0));
        g.yard_nodes.insert(3, (-0.003, 0.0));
        g.add_directed(1, 2, &oak, 0.2, Some(25.0), (90.0, 90.0));
        let raw = [
            RawEdge {
                road: "Oak Street".into(),
                miles: 0.2,
                mph: Some(25.0),
                roundabout: false,
            },
            RawEdge {
                road: UNNAMED_SERVICE.into(),
                miles: 0.2,
                mph: None,
                roundabout: false,
            },
        ];
        let full = priced_time_scale();
        let links = link_secs(0.2, 25.0, full) + link_secs(0.2, 15.0, full);
        let corner = turn_secs(90.0, 25.0, 15.0, full);
        assert!(corner > 5.0);
        let priced = path_secs(&g, &[1, 2, 3], &raw, full, None);
        assert!(
            (priced - links - corner).abs() < 0.5,
            "{priced} against {}",
            links + corner
        );
    }

    #[test]
    fn a_turn_onto_the_same_street_under_a_compass_word_is_a_corner() {
        // Enterprise Drive east (1-2), then West Enterprise Drive: south
        // from 2 to 3 (a square right the cue calls), or straight on east
        // from 2 to 4 (one street, no cue).
        let mut g = RouteGraph::default();
        let main: Arc<str> = Arc::from("Enterprise Drive");
        let west: Arc<str> = Arc::from("West Enterprise Drive");
        g.nodes.insert(1, (0.0, -0.003));
        g.nodes.insert(2, (0.0, 0.0));
        g.nodes.insert(3, (-0.003, 0.0));
        g.nodes.insert(4, (0.0, 0.003));
        g.add_directed(1, 2, &main, 0.2, Some(25.0), (90.0, 90.0));
        g.add_directed(2, 3, &west, 0.2, Some(25.0), (180.0, 180.0));
        g.add_directed(2, 4, &west, 0.2, Some(25.0), (90.0, 90.0));
        assert!(!new_street("Enterprise Drive", "West Enterprise Drive"));
        let raw = |to: i64| {
            [(&main, 1), (&west, to)].map(|(road, _)| RawEdge {
                road: road.to_string(),
                miles: 0.2,
                mph: Some(25.0),
                roundabout: false,
            })
        };
        let full = priced_time_scale();
        let links = 2.0 * link_secs(0.2, 25.0, full);
        let straight = path_secs(&g, &[1, 2, 4], &raw(4), full, None);
        let turned = path_secs(&g, &[1, 2, 3], &raw(3), full, None);
        assert!((straight - links).abs() < 1e-9);
        assert!((turned - links - turn_secs(90.0, 25.0, 25.0, full)).abs() < 0.5);
    }

    #[test]
    fn a_corner_still_owed_does_not_cost_a_path_its_edge() {
        // Two ways from 0 onto Oak Street east of 2: straight along Oak
        // (0-2, 0.8 mile), or up Elm Street (0-7-2, 0.2 mile) and a sharp
        // left at 2. The left is read only past the lookout, 2-5 is shorter,
        // so on 2-5 the Elm path still owes it. It must not take the edge
        // from the Oak path, which has paid all it owes and is quicker.
        let mut g = RouteGraph::default();
        let oak: Arc<str> = Arc::from("Oak Street");
        let elm: Arc<str> = Arc::from("Elm Street");
        g.nodes.insert(0, (0.0, -0.0116));
        g.nodes.insert(7, (0.002, 0.001));
        g.nodes.insert(2, (0.0, 0.0));
        g.nodes.insert(5, (0.0, 0.0003));
        g.nodes.insert(6, (0.0, 0.0046));
        g.add_directed(0, 7, &elm, 0.1, Some(25.0), (60.0, 60.0));
        g.add_directed(7, 2, &elm, 0.1, Some(25.0), (207.0, 207.0));
        g.add_directed(0, 2, &oak, 0.8, Some(25.0), (90.0, 90.0));
        g.add_directed(2, 5, &oak, 0.02, Some(25.0), (90.0, 90.0));
        g.add_directed(5, 6, &oak, 0.3, Some(25.0), (90.0, 90.0));
        let full = priced_time_scale();
        let left = turn_secs(-117.0, 25.0, 25.0, full);
        assert!(left > link_secs(0.6, 25.0, full));
        let nodes: Vec<i64> = fastest(&g, 0, 6, 5.0)
            .unwrap()
            .iter()
            .map(|(_, edge)| edge.to)
            .collect();
        assert_eq!(nodes, vec![2, 5, 6]);
    }

    #[test]
    fn a_quicker_longer_path_does_not_shut_out_a_shorter_one_within_the_miles() {
        // Main Street from 0 to 9 within 1.6 miles: fast and long by 7
        // (1.7 miles), or slow and short by 8 (1.2 miles). Both drive 5-6;
        // the fast path reaches it first and only runs out of miles after.
        let mut g = RouteGraph::default();
        let main: Arc<str> = Arc::from("Main Street");
        for (a, b, miles, mph) in [
            (0, 7, 1.0, 55.0),
            (7, 5, 0.2, 55.0),
            (0, 8, 0.5, 15.0),
            (8, 5, 0.2, 15.0),
            (5, 6, 0.2, 25.0),
            (6, 9, 0.3, 25.0),
        ] {
            g.add_directed(a, b, &main, miles, Some(mph), (90.0, 90.0));
        }
        let nodes = |limit: f64| -> Option<Vec<i64>> {
            fastest(&g, 0, 9, limit).map(|steps| steps.iter().map(|(_, e)| e.to).collect())
        };
        assert_eq!(nodes(5.0), Some(vec![7, 5, 6, 9]));
        assert_eq!(nodes(1.6), Some(vec![8, 5, 6, 9]));
    }

    #[test]
    fn a_shorter_path_that_fits_by_less_than_a_quarter_mile_is_found() {
        // Main Street from 0 to 9 within 1.40 miles: fast by 7 (1.45 miles)
        // or slow by 8 (1.35 miles). Both drive 5-6 a tenth of a mile apart,
        // inside one quarter-mile band, and only the slow one fits.
        let mut g = RouteGraph::default();
        let main: Arc<str> = Arc::from("Main Street");
        for (a, b, miles, mph) in [
            (0, 7, 0.95, 55.0),
            (7, 5, 0.2, 55.0),
            (0, 8, 0.85, 15.0),
            (8, 5, 0.2, 15.0),
            (5, 6, 0.2, 25.0),
            (6, 9, 0.1, 25.0),
        ] {
            g.add_directed(a, b, &main, miles, Some(mph), (90.0, 90.0));
        }
        let nodes = |limit: f64| -> Option<Vec<i64>> {
            fastest(&g, 0, 9, limit).map(|steps| steps.iter().map(|(_, e)| e.to).collect())
        };
        assert_eq!(nodes(5.0), Some(vec![7, 5, 6, 9]));
        assert_eq!(nodes(1.40), Some(vec![8, 5, 6, 9]));
    }

    #[test]
    fn both_corner_readings_route_a_corner_with_a_bend_past_it() {
        // A right off Oak Street (1-2) onto Elm Street, which bends right
        // again just past the corner (2-3-4). At the turn the search reads
        // ahead along the straightest way on; after the lookout it reads
        // the path driven. Both are priced, and both route the chain.
        let mut g = RouteGraph::default();
        let oak: Arc<str> = Arc::from("Oak Street");
        let elm: Arc<str> = Arc::from("Elm Street");
        g.nodes.insert(1, (0.0, -0.003));
        g.nodes.insert(2, (0.0, 0.0));
        g.nodes.insert(3, (-0.0003, 0.0));
        g.nodes.insert(4, (-0.0006, -0.003));
        g.add_directed(1, 2, &oak, 0.2, Some(25.0), (90.0, 90.0));
        g.add_directed(2, 3, &elm, 0.02, Some(25.0), (180.0, 180.0));
        g.add_directed(3, 4, &elm, 0.2, Some(25.0), (264.0, 264.0));
        for reading in [CornerReading::AtTurn, CornerReading::AfterLookout] {
            let found = with_corner_reading(reading, || fastest(&g, 1, 4, 5.0));
            let nodes: Vec<i64> = found.unwrap().iter().map(|(_, e)| e.to).collect();
            assert_eq!(nodes, vec![2, 3, 4]);
        }
        assert_eq!(READING.with(Cell::get), CornerReading::AfterLookout);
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
