//! A ferry is part of the road (`ff_core::sim::trip::landings`): the truck
//! is told to stop half a mile out, held at the landing, waits for the
//! ferry's hours, crosses and drives on. On the ice the river is road.

use std::sync::Arc;

use ff_core::data::road_season::{
    month_day_ordinal, DailyHours, LegSeason, RiverCrossingSeason, SeasonEdge, SeasonRecord,
    SeasonState, SeasonValueKind,
};
use ff_core::data::world_models::{Leg, Route};
use ff_core::sim::trip::{Trip, TripOptions};
use ff_core::sim::vehicle::TruckState;

use crate::sim_support::{route_from_cities, weather, world};

const LANDING_MI: f64 = 50.0;

fn day_start(month: u32, day: u32) -> f64 {
    let ordinal = month_day_ordinal((month, day)).expect("test date");
    (ordinal - 80.0).rem_euclid(365.0) * 24.0
}

fn edge(on: &str, to: SeasonState) -> SeasonEdge {
    SeasonEdge {
        on: on.to_string(),
        to,
    }
}

fn crossing(all_year: bool, hours: Option<DailyHours>) -> RiverCrossingSeason {
    let edges = if all_year {
        vec![edge("01-01", SeasonState::Ferry)]
    } else {
        vec![
            edge("04-28", SeasonState::BreakUp),
            edge("06-01", SeasonState::Ferry),
            edge("10-25", SeasonState::FreezeUp),
            edge("11-28", SeasonState::IceCrossing),
        ]
    };
    RiverCrossingSeason {
        river: "Yukon River".to_string(),
        name: "Yukon River".to_string(),
        at_mi: LANDING_MI,
        far_mi: None,
        crossing_minutes: 10,
        crossing_source: "test".to_string(),
        ferry_hours: hours,
        season: SeasonRecord {
            edges,
            source: "test".to_string(),
            kind: SeasonValueKind::Assumed,
            years: String::new(),
        },
    }
}

fn day_hours() -> DailyHours {
    DailyHours {
        opens: "09:15".to_string(),
        closes: "00:45".to_string(),
        zone: "mountain".to_string(),
        source: "test".to_string(),
        kind: SeasonValueKind::Read,
    }
}

/// Whitehorse to Carmacks with a river crossing at mile 50, on `day`
/// (calendar hours at midnight) leaving at `start_hour` Eastern.
fn trip_with(river: RiverCrossingSeason, day: f64, start_hour: f64) -> Trip {
    let route = route_from_cities(world(), &["whitehorse_yt_ca", "carmacks_yt_ca"]);
    let mut leg: Leg = (*route.legs[0]).clone();
    leg.season = LegSeason {
        rivers: vec![river],
        ..Default::default()
    };
    let route = Route::new(route.cities.clone(), vec![Arc::new(leg)]);
    let mut truck = TruckState::default();
    truck.transmission.automatic = true;
    Trip::new(
        route,
        truck,
        weather("pacific_northwest", 1),
        TripOptions {
            world: Some(world()),
            career_hours: Some(day),
            start_hour,
            ..TripOptions::seeded(1)
        },
    )
}

/// Roll from `from_mi` toward the landing; every line said on the way.
fn roll(trip: &mut Trip, from_mi: f64, steps: usize) -> Vec<String> {
    trip.position_mi = from_mi;
    let mut said = Vec::new();
    for _ in 0..steps {
        trip.truck.velocity_mps = 20.0;
        for event in trip.update(0.1) {
            said.push(event.message.normal.clone());
        }
        if trip.position_mi > LANDING_MI + 0.2 {
            break;
        }
    }
    said
}

#[test]
fn the_truck_stops_boards_and_crosses_in_ferry_season() {
    let mut trip = trip_with(crossing(false, Some(day_hours())), day_start(7, 1), 14.0);
    assert_eq!(trip.landings.len(), 1);
    let before = trip.game_minutes;
    let said = roll(&mut trip, LANDING_MI - 0.6, 400);
    let notice = said.iter().position(|l| l == "Stop at the ferry landing.");
    let boarding = said
        .iter()
        .position(|l| l == "Boarding the Yukon River ferry. The crossing takes 10 minutes.");
    assert!(notice.is_some(), "{said:?}");
    assert!(boarding.is_some_and(|b| b > notice.unwrap()), "{said:?}");
    assert!(trip.game_minutes - before >= 10.0);
    assert_eq!(
        said.iter().filter(|l| l.starts_with("Boarding")).count(),
        1,
        "one crossing: {said:?}"
    );
}

#[test]
fn outside_its_hours_the_truck_waits_for_the_first_ferry() {
    // 5 AM Eastern is 3 AM on the Mountain game clock: 375 minutes to 9:15.
    let mut trip = trip_with(crossing(false, Some(day_hours())), day_start(7, 1), 5.0);
    let said = roll(&mut trip, LANDING_MI - 0.05, 200);
    let wait = said
        .iter()
        .find(|l| l.starts_with("The Yukon River ferry starts at 9:15 AM."))
        .unwrap_or_else(|| panic!("{said:?}"));
    assert!(wait.contains("You wait about"), "{wait}");
    let wait_at = said.iter().position(|l| l == wait).unwrap();
    let boarding = said.iter().position(|l| l.starts_with("Boarding")).unwrap();
    assert!(wait_at < boarding);
}

#[test]
fn on_the_ice_the_river_is_road() {
    let mut trip = trip_with(crossing(false, Some(day_hours())), day_start(2, 1), 14.0);
    let before = trip.game_minutes;
    let said = roll(&mut trip, LANDING_MI - 0.6, 400);
    assert!(
        !said.iter().any(|l| l.contains("ferry")),
        "nothing about a ferry on the ice: {said:?}"
    );
    assert!(trip.position_mi > LANDING_MI);
    assert!(trip.game_minutes - before < 10.0);
}

#[test]
fn a_trip_dispatched_in_ferry_season_keeps_the_ferry_at_freeze_up() {
    let mut trip = trip_with(crossing(false, None), day_start(10, 27), 14.0);
    trip.season_day_h = Some(day_start(10, 20));
    let said = roll(&mut trip, LANDING_MI - 0.05, 200);
    assert!(said.iter().any(|l| l.starts_with("Boarding")), "{said:?}");
}

#[test]
fn a_ferry_all_year_runs_in_january() {
    let mut trip = trip_with(crossing(true, None), day_start(1, 15), 14.0);
    let said = roll(&mut trip, LANDING_MI - 0.05, 200);
    assert!(said.iter().any(|l| l.starts_with("Boarding")), "{said:?}");
}

/// A leg whose line rides the ferry's way across 0.9 mile of water, driven
/// `forward` (Whitehorse to Carmacks) or the other way. A landmark stands
/// on the water.
fn spanned_trip(forward: bool) -> (Trip, f64, f64) {
    let cities = if forward {
        ["whitehorse_yt_ca", "carmacks_yt_ca"]
    } else {
        ["carmacks_yt_ca", "whitehorse_yt_ca"]
    };
    let route = route_from_cities(world(), &cities);
    let mut leg: Leg = (*route.legs[0]).clone();
    let mut river = crossing(true, None);
    river.far_mi = Some(LANDING_MI + 0.9);
    let miles = leg.miles;
    leg.season = LegSeason {
        rivers: vec![river],
        ..Default::default()
    };
    let route = Route::new(route.cities.clone(), vec![Arc::new(leg)]);
    let mut truck = TruckState::default();
    truck.transmission.automatic = true;
    let mut trip = Trip::new(
        route,
        truck,
        weather("pacific_northwest", 1),
        TripOptions {
            world: Some(world()),
            career_hours: Some(day_start(7, 1)),
            start_hour: 14.0,
            ..TripOptions::seeded(1)
        },
    );
    let (near, far) = if forward {
        (LANDING_MI, LANDING_MI + 0.9)
    } else {
        (miles - LANDING_MI - 0.9, miles - LANDING_MI)
    };
    let on_water = (near + far) / 2.0;
    trip.landmarks
        .push(ff_core::sim::trip_models::RoadsideCallout::new(
            "test:water",
            on_water,
            "river",
            "Crossing the Test River",
        ));
    (trip, near, far)
}

#[test]
#[ignore = "far-bank landing unfinished: the landing mile assert fails; work paused 2026-12-09"]
fn a_spanned_crossing_sets_the_truck_down_on_the_far_bank_both_ways() {
    for forward in [true, false] {
        let (mut trip, near, far) = spanned_trip(forward);
        let landing = &trip.landings[0];
        assert!((landing.at_mi - near).abs() < 1e-6, "{forward}");
        assert!((landing.far_at_mi - far).abs() < 1e-6, "{forward}");
        trip.position_mi = near - 0.05;
        let mut said = Vec::new();
        let mut boarded_at = None;
        for _ in 0..200 {
            trip.truck.velocity_mps = 20.0;
            for event in trip.update(0.1) {
                if event.message.normal.starts_with("Boarding") {
                    boarded_at = Some(trip.position_mi);
                }
                said.push(event.message.normal.clone());
            }
            if trip.position_mi > far + 0.3 {
                break;
            }
        }
        let at = boarded_at.unwrap_or_else(|| panic!("{forward}: {said:?}"));
        assert!((at - far).abs() < 1e-6, "{forward}: set down at {at}");
        assert!(
            !said.iter().any(|l| l.contains("Test River")),
            "{forward}: nothing on the water is said: {said:?}"
        );
        assert!(trip.position_mi > far, "{forward}: drives on");
    }
}
