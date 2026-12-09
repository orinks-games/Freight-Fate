//! Which interchange is the destination exit, off the trip and the world
//! alone. It lives here rather than in the driving state because the trip
//! needs the answer before the drive starts: a work zone keeps its closure
//! off the lane the destination exit is taken from (`Trip::exit_windows`).

use crate::data::world::World;
use crate::sim::trip_models::{DESTINATION_EXIT_SCAN_WINDOW_MI, DESTINATION_LOCAL_APPROACH_MI};

use super::Trip;

/// Where a delivery leaves the road, decided off the trip and the world.
///
/// The same answer the drive gives: its destination exit is the scan's
/// winner ([`scan_destination_exit`]), and a route with none places a
/// synthetic exit [`DESTINATION_LOCAL_APPROACH_MI`] before its end
/// (`DESTINATION_EXIT_BEFORE_END_MI` in the driving state).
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
    /// road [`DESTINATION_LOCAL_APPROACH_MI`] before its end.
    InTown { at_mi: f64 },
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
            at_mi: (trip.total_miles() - DESTINATION_LOCAL_APPROACH_MI).max(0.0),
        },
    }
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
    let scan_floor = trip.total_miles() - DESTINATION_EXIT_SCAN_WINDOW_MI;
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
        for ix in leg.interchanges() {
            let exit_label = ix.exit_label();
            if exit_label.is_empty() {
                continue;
            }
            let offset = if forward {
                ix.at_mi
            } else {
                leg.miles - ix.at_mi
            };
            let route_mile = trip.leg_starts[i] + offset;
            if route_mile < scan_floor {
                continue;
            }
            if !include_past && route_mile <= trip.position_mi + 0.05 {
                continue;
            }
            let dist_from_destination = (ix.at_mi - target).abs();
            let matches_destination = ix
                .destinations
                .iter()
                .any(|part| part.to_lowercase().contains(&destination));
            let siblings: Vec<String> = leg
                .interchanges()
                .iter()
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
