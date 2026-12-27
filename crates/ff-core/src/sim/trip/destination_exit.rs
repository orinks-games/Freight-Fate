//! Which interchange is the destination exit, off the trip and the world
//! alone. It lives here rather than in the driving state because the trip
//! needs the answer before the drive starts: a work zone keeps its closure
//! off the lane the destination exit is taken from (`Trip::exit_windows`).

use crate::data::world::World;
use crate::sim::trip_models::{DESTINATION_EXIT_SCAN_WINDOW_MI, DESTINATION_LOCAL_APPROACH_MI};
use crate::sim::trip_route_helpers::stop_offset_for_direction;

use super::Trip;

/// Where a delivery leaves the road, decided off the trip and the world.
///
/// One answer, read by the drive (which exit it announces and takes), by the
/// work zones (which lane stays open) and by the agent server's `status`. It
/// moves only as the truck passes the exit it names: with that exit behind,
/// the next one inside the window wins, and with none left the trip ends in
/// town.
#[derive(Debug, Clone, PartialEq)]
pub enum DestinationArrival {
    /// A signed exit inside the last [`DESTINATION_EXIT_SCAN_WINDOW_MI`] of
    /// the trip: the delivery leaves the road at its gore.
    Exit {
        at_mi: f64,
        label: String,
        phrase: String,
    },
    /// No signed exit that close: the trip runs on to town and leaves the
    /// road [`DESTINATION_LOCAL_APPROACH_MI`] before its end, the way every
    /// route that finishes on a two-lane highway does.
    InTown { at_mi: f64 },
}

impl DestinationArrival {
    /// The route mile the delivery leaves the road at.
    pub fn at_mi(&self) -> f64 {
        match self {
            DestinationArrival::Exit { at_mi, .. } | DestinationArrival::InTown { at_mi } => *at_mi,
        }
    }

    /// The name `status` reports it by.
    pub fn key(&self) -> &'static str {
        match self {
            DestinationArrival::Exit { .. } => "exit",
            DestinationArrival::InTown { .. } => "in_town",
        }
    }
}

/// Where this trip's delivery leaves the road (see [`DestinationArrival`]).
///
/// `include_past` keeps an exit the truck has passed in the running, for the
/// questions that are about the trip as planned rather than the road ahead.
pub fn destination_arrival(world: &World, trip: &Trip, include_past: bool) -> DestinationArrival {
    match scan_destination_exit(world, trip, include_past) {
        Some((at_mi, label, phrase)) => DestinationArrival::Exit {
            at_mi,
            label,
            phrase,
        },
        None => DestinationArrival::InTown {
            at_mi: in_town_mile(world, trip),
        },
    }
}

/// How far past a customs booth or a toll plaza the delivery may leave the
/// road, at the earliest: room to pull away from the stop.
const PAST_BOOTH_MI: f64 = 0.1;

/// Room past a bridge toll before the truck leaves the road, so the
/// charged-toll line is spoken whole before the ramp line. At 0.1 mile the
/// ramp line cut it on the Peace Bridge and it was said twice.
const PAST_TOLL_MI: f64 = 0.3;

/// The first route mile where the truck may leave the road for town: just
/// past the last customs booth, or a little farther past a bridge toll on a
/// final leg that crosses the border (the Peace Bridge collects at the Fort
/// Erie plaza, past its customs booth). Tolls on other legs are left out: a
/// ticket road collects at the exit the delivery takes.
fn past_last_booth_mi(world: &World, trip: &Trip) -> Option<f64> {
    let booths = trip
        .border_booths
        .iter()
        .map(|booth| booth.at_mi + PAST_BOOTH_MI);
    let route = &trip.route;
    let country = |key: &str| world.cities.get(key).map(|c| c.country.as_str());
    let final_crossing = route
        .legs
        .len()
        .checked_sub(1)
        .filter(|&i| country(&route.legs[i].a) != country(&route.legs[i].b));
    let tolls = final_crossing.into_iter().flat_map(|i| {
        let leg = &route.legs[i];
        let forward = route.cities.get(i).map(String::as_str) == Some(leg.a.as_str());
        let start = trip.leg_starts.get(i).copied().unwrap_or(0.0);
        leg.toll_events()
            .iter()
            .filter(move |toll| toll.applies_to_direction(forward) && toll.amount > 0.0)
            .map(move |toll| {
                start + stop_offset_for_direction(toll.at_mi, leg.miles, forward) + PAST_TOLL_MI
            })
    });
    booths.chain(tolls).reduce(f64::max)
}

/// Where a trip with no signed exit near its end leaves the road: a mile
/// short of the end, but never before the last customs booth or bridge toll
/// (0.1 mile past a booth, 0.3 past a toll). A city a
/// bridge from the border sits under a mile past its booth (Fort Erie is
/// 0.8 miles past the Peace Bridge booth, Edmundston 1 mile past its own),
/// and a delivery that left the road a mile out skipped customs and the
/// bridge toll.
pub fn in_town_mile(world: &World, trip: &Trip) -> f64 {
    let total = trip.total_miles();
    let mut at_mi = (total - DESTINATION_LOCAL_APPROACH_MI).max(0.0);
    if let Some(past) = past_last_booth_mi(world, trip) {
        at_mi = at_mi.max(past.min(total));
    }
    at_mi
}

/// The winning destination exit on a trip, off the trip alone.
///
/// Free rather than a method because the playtest road finder has to point at
/// exactly the interchange the drive will announce, and it runs against the
/// world data with no `App` and so no `DrivingState` to ask. Two copies of
/// this ranking would be two answers, and a finder that lands somewhere the
/// game does not call the destination exit is worse than no finder.
///
/// `trip.route` is the drive's own route (`DrivingState` clones it into the
/// trip at construction), so reading it here is the same scan.
pub fn scan_destination_exit(
    world: &World,
    trip: &Trip,
    include_past: bool,
) -> Option<(f64, String, String)> {
    let route = &trip.route;
    if route.legs.is_empty() {
        return None;
    }
    // Matched against real interchange sign text, so compare the spoken
    // city name ("Nashville"), never the slug key.
    let destination = world
        .spoken_city(
            route.cities.last().map(String::as_str).unwrap_or(""),
            Some(false),
        )
        .to_lowercase();
    let mainline_cities: Vec<String> = route
        .cities
        .iter()
        .map(|c| world.spoken_city(c, Some(false)))
        .collect();
    // No exit before the last customs booth: the booth stands past the
    // line, so the line alone (below) lets an exit between the two win.
    let scan_floor = (trip.total_miles() - DESTINATION_EXIT_SCAN_WINDOW_MI)
        .max(past_last_booth_mi(world, trip).unwrap_or(f64::NEG_INFINITY));
    // (legs from the end, distance from the leg's destination end, whether
    // the sign does NOT name the destination, route mile, label, phrase)
    let mut candidates: Vec<(usize, f64, bool, f64, String, String)> = Vec::new();
    for i in (0..route.legs.len()).rev() {
        let leg = &route.legs[i];
        if trip.leg_starts[i] + leg.miles < scan_floor {
            // This leg ends before the final approach; every earlier leg
            // is farther out still.
            break;
        }
        let forward = route.cities.get(i).map(String::as_str) == Some(leg.a.as_str());
        let target = if forward { leg.miles } else { 0.0 };
        let along = |at_mi: f64| if forward { at_mi } else { leg.miles - at_mi };
        // On a leg that crosses into another country, an exit before the
        // last line is still in the country being left: Detroit's exit 47B
        // sits nearer the Windsor end than any numbered exit in Windsor, and
        // taking it would end the trip short of the bridge and the customs
        // booth. Only exits past the line can be the destination exit.
        let country = |key: &str| world.cities.get(key).map(|c| c.country.as_str());
        let border_floor = if country(&leg.a) != country(&leg.b) {
            leg.state_crossings()
                .iter()
                .map(|crossing| along(crossing.at_mi))
                .fold(0.0, f64::max)
        } else {
            0.0
        };
        for ix in leg.interchanges_toward(forward) {
            if !ix.can_be_destination_exit() {
                continue;
            }
            // An exit with no number only where the street chain from its
            // ramp to the facility is baked: the chains were baked from
            // numbered exits, and a delivery that left the highway where no
            // chain starts would lose its streets. Each such trip switches
            // over as its chain is baked.
            if ix.exit_ref.trim().is_empty() {
                let terminal = if forward {
                    ix.ramp_terminal_node_forward
                } else {
                    ix.ramp_terminal_node_backward
                };
                let chained = match (&trip.arrival_facility, terminal) {
                    (Some((city, location)), Some(node)) => {
                        world.facility_has_exit_chain(city, location, node)
                    }
                    _ => false,
                };
                if !chained {
                    continue;
                }
            }
            // Empty for an exit with no number: the drive then calls it by
            // its phrase ("exit for NJ-129 North toward Trenton").
            let exit_label = ix.exit_label();
            let offset = along(ix.at_mi);
            if offset < border_floor {
                continue;
            }
            let route_mile = trip.leg_starts[i] + offset;
            if route_mile < scan_floor {
                continue;
            }
            if !include_past && route_mile <= trip.position_mi + 0.05 {
                continue;
            }
            let dist_from_destination = (ix.at_mi - target).abs();
            // An exit nearer the city the leg leaves than the one it reaches
            // is the leaving city's exit: on a short leg the scan window
            // reaches back to it. Flagstaff to Sedona (29 miles) crowned
            // I-17 exit 337, 4.7 miles out of Flagstaff, and the drive
            // would have settled 24 miles short (2026-11-22).
            if dist_from_destination > leg.miles - dist_from_destination {
                continue;
            }
            let matches_destination = ix
                .destinations
                .iter()
                .any(|part| part.to_lowercase().contains(&destination));
            let siblings: Vec<String> = leg
                .interchanges_toward(forward)
                .filter(|other| other.at_mi != ix.at_mi)
                .flat_map(|other| other.destinations.iter().cloned())
                .collect();
            candidates.push((
                route.legs.len() - 1 - i,
                dist_from_destination,
                !matches_destination,
                route_mile,
                exit_label,
                ix.spoken_phrase_on(&leg.highway, &mainline_cities, &siblings),
            ));
        }
    }
    if candidates.is_empty() {
        return None;
    }
    candidates.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.total_cmp(&b.1))
            .then(a.2.cmp(&b.2))
            .then(a.3.total_cmp(&b.3))
            .then(a.4.cmp(&b.4))
            .then(a.5.cmp(&b.5))
    });
    let winner = &candidates[0];
    Some((winner.3, winner.4.clone(), winner.5.clone()))
}
