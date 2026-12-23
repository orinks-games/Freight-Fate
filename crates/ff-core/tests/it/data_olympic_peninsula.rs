//! Forks, Washington and US-101 round the Olympic Peninsula (Liam Erven's
//! stream feedback, 2026-12-22): Port Angeles to Forks and Forks to Aberdeen
//! close the loop, so a load from Port Angeles to Aberdeen takes the west
//! side through Forks, and Forks ships and receives real freight.

use crate::data_support::world;

const PORT_ANGELES: &str = "port_angeles_wa_us";
const FORKS: &str = "forks_wa_us";
const ABERDEEN: &str = "aberdeen_wa_us";
const OLYMPIA: &str = "olympia_wa_us";

fn route_miles(route: &ff_core::data::world_models::Route) -> f64 {
    route.legs.iter().map(|leg| leg.miles).sum()
}

#[test]
fn port_angeles_to_aberdeen_goes_round_by_forks() {
    let world = world();
    for (a, b) in [(PORT_ANGELES, ABERDEEN), (ABERDEEN, PORT_ANGELES)] {
        let found = world
            .supported_route(a, b, None)
            .unwrap()
            .unwrap_or_else(|| panic!("no route from {a} to {b}"));
        let want: Vec<&str> = if a == PORT_ANGELES {
            vec![PORT_ANGELES, FORKS, ABERDEEN]
        } else {
            vec![ABERDEEN, FORKS, PORT_ANGELES]
        };
        assert_eq!(found.cities, want, "{a} to {b}");
        for leg in &found.legs {
            assert_eq!(leg.highway, "US-101", "{a} to {b}: {} to {}", leg.a, leg.b);
        }
        let east = world
            .route_from_cities(&[a, OLYMPIA, b])
            .unwrap_or_else(|| panic!("no road from {a} to {b} by Olympia"));
        assert!(
            route_miles(&found) < route_miles(&east),
            "by Forks {} mi, by Olympia {} mi",
            route_miles(&found),
            route_miles(&east)
        );
    }
}

/// Alt+5 along each new leg, read in the stored direction: Port Angeles to
/// Forks stays in Clallam County (Lake Crescent included); south of Forks
/// US-101 enters Jefferson County on the west side, touches Grays Harbor
/// County at the Queets corner, and runs on into Grays Harbor County to
/// Aberdeen.
#[test]
fn the_new_legs_name_their_counties_in_order() {
    let world = world();
    let names = |a: &str, b: &str| -> Vec<String> {
        let leg = world
            .legs
            .iter()
            .find(|l| l.a == a && l.b == b)
            .unwrap_or_else(|| panic!("{a} -> {b} is not stored"));
        leg.counties().iter().map(|c| c.name.clone()).collect()
    };
    assert_eq!(names(PORT_ANGELES, FORKS), ["Clallam County"]);
    assert_eq!(
        names(FORKS, ABERDEEN),
        [
            "Clallam County",
            "Jefferson County",
            "Grays Harbor County",
            "Jefferson County",
            "Grays Harbor County",
        ]
    );
}

#[test]
fn forks_and_port_angeles_are_curated_markets_that_ship_and_receive() {
    let world = world();
    for slug in [FORKS, PORT_ANGELES] {
        let city = world.cities.get(slug).unwrap_or_else(|| panic!("{slug}"));
        assert!(
            ff_core::data::world_constants::is_curated_complete_market(slug),
            "{slug} is not curated complete"
        );
        assert!(
            city.locations.iter().any(|l| !l.ships.is_empty()),
            "{slug} ships nothing"
        );
        assert!(
            city.locations.iter().any(|l| !l.receives.is_empty()),
            "{slug} receives nothing"
        );
    }
    assert_eq!(world.cities.get(FORKS).unwrap().name, "Forks");
}

/// "Passing Lake Crescent." is placed both ways, at least 8 miles past the
/// scenery line before it. Scenery waits 90 real seconds after the last
/// line; placed a tenth of a mile past the Olympic National Park line, the
/// lake was never named on a drive at relaxed pacing.
#[test]
fn lake_crescent_is_named_both_ways() {
    use crate::sim_support::{route_from_cities, weather};
    use ff_core::sim::trip::{Trip, TripOptions};
    use ff_core::sim::vehicle::TruckState;

    let world = world();
    for cities in [[PORT_ANGELES, FORKS], [FORKS, PORT_ANGELES]] {
        let trip = Trip::new(
            route_from_cities(world, &cities),
            TruckState::default(),
            weather("pacific_northwest", 1),
            TripOptions {
                world: Some(world),
                ..TripOptions::seeded(1)
            },
        );
        let lake: Vec<f64> = trip
            .landmarks
            .iter()
            .filter(|c| c.spoken == "Passing Lake Crescent.")
            .map(|c| c.at_mi)
            .collect();
        assert_eq!(lake.len(), 1, "{cities:?}: {lake:?}");
        let before = trip
            .landmarks
            .iter()
            .filter(|c| c.waits_for_chatter_budget() && c.at_mi < lake[0])
            .map(|c| c.at_mi)
            .fold(f64::NEG_INFINITY, f64::max);
        assert!(
            lake[0] - before >= 8.0,
            "{cities:?}: lake at {} only {:.1} miles after the last scenery line",
            lake[0],
            lake[0] - before
        );
    }
}
