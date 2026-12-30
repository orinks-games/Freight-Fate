//! The sudden lane closure is retired from the random hazard draw.
//!
//! Owner, 2026-12-29: "I wonder if the hazard for an unexpected lane
//! closure should be removed. It feels quite weird and out of place."
//! Roadwork and road closures close lanes from the map; this one came from
//! nowhere. The catalog row stays, so it can still be staged by name and
//! nothing that names it breaks, and its share of the draw yields no hazard.

use crate::sim_support::*;
use ff_core::sim::trip::{Trip, TripOptions};
use ff_core::sim::trip_models::{
    eligible_hazards, hazard_by_name, hazard_draw_slots, hazard_is_in_lane, hazard_name,
    TripEventKind, HAZARDS,
};
use ff_core::sim::vehicle::TruckState;
use ff_core::sim::weather::{WeatherKind, REGION_WEIGHTS};

const CLOSURE_TEXT: &str = "a sudden lane closure";
const CLOSURE_NAME: &str = "the lane closure";

const ROUTE_PAIRS: [(&str, &str); 5] = [
    ("Buffalo", "Rochester"),
    ("Chicago", "Indianapolis"),
    ("Chicago", "St. Louis"),
    ("Denver", "Cheyenne"),
    ("Memphis", "Nashville"),
];

#[test]
fn no_context_can_draw_the_sudden_lane_closure() {
    for (region, _) in REGION_WEIGHTS.iter() {
        for weather in WeatherKind::ALL {
            for terrain in ["flat", "hills", "mountain"] {
                for hour in [3.0, 12.0, 19.0] {
                    let pool = eligible_hazards(region, weather, terrain, hour);
                    assert!(
                        pool.iter().all(|(text, _)| *text != CLOSURE_TEXT),
                        "{region} {weather:?} {terrain} {hour}"
                    );
                    // Its slot is still in the draw, at its old weight, and
                    // empty: the others keep their share and their order.
                    let slots = hazard_draw_slots(region, weather, terrain, hour);
                    let empty: Vec<f64> = slots
                        .iter()
                        .filter(|(text, _)| text.is_none())
                        .map(|(_, weight)| *weight)
                        .collect();
                    assert_eq!(empty, vec![0.8], "{region} {weather:?} {terrain} {hour}");
                    let drawn: Vec<(&str, f64)> = slots
                        .iter()
                        .filter_map(|(text, weight)| Some(((*text)?, *weight)))
                        .collect();
                    assert_eq!(drawn, pool);
                }
            }
        }
    }
}

#[test]
fn the_catalog_row_is_kept_for_staging_and_for_what_names_it() {
    let retired: Vec<&str> = HAZARDS
        .iter()
        .filter(|hazard| hazard.retired)
        .map(|hazard| hazard.text)
        .collect();
    assert_eq!(retired, vec![CLOSURE_TEXT]);
    let row = hazard_by_name("lane closure").expect("the row is still in the catalog");
    assert_eq!(row.text, CLOSURE_TEXT);
    assert!(row.in_lane);
    assert_eq!(hazard_name(CLOSURE_TEXT), CLOSURE_NAME);
    assert!(hazard_is_in_lane(CLOSURE_TEXT));
}

/// The names of the hazards one seeded trip draws over forty forced checks.
fn drawn_names(pair: (&str, &str), seed: i64) -> Vec<String> {
    let w = world();
    let route = supported(w, pair.0, pair.1);
    let region = w.cities[&route.cities[0]].region.clone();
    let mut trip = Trip::new(
        route,
        TruckState::default(),
        weather(&region, seed),
        TripOptions {
            seed: Some(seed),
            world: Some(w),
            ..Default::default()
        },
    );
    let mut names = Vec::new();
    for _ in 0..40 {
        trip.events.clear();
        trip.hazard_check_mi = 0.0;
        trip.check_hazards(1.0);
        for event in &trip.events {
            if event.kind == TripEventKind::Hazard {
                names.push(event.data.name.clone().unwrap_or_default());
            }
        }
    }
    names
}

#[test]
fn seeded_drives_never_draw_it_and_still_draw_the_rest() {
    let mut seen = std::collections::BTreeSet::new();
    for pair in ROUTE_PAIRS {
        for seed in 0..40 {
            let names = drawn_names(pair, seed);
            assert!(
                names.iter().all(|name| name != CLOSURE_NAME),
                "{pair:?} seed {seed}: {names:?}"
            );
            // The same seed draws the same hazards, in the same order.
            assert_eq!(names, drawn_names(pair, seed), "{pair:?} seed {seed}");
            seen.extend(names);
        }
    }
    for kept in [
        "the stopped traffic",
        "the stopped vehicle",
        "the tire debris",
    ] {
        assert!(seen.contains(kept), "{kept} was never drawn: {seen:?}");
    }
    assert!(
        seen.iter()
            .any(|name| hazard_by_name(name).is_some_and(|row| row.animal)),
        "no animal was ever drawn: {seen:?}"
    );
}

#[test]
fn a_staged_sudden_lane_closure_still_fires() {
    let w = world();
    let route = supported(w, "Chicago", "St. Louis");
    let region = w.cities[&route.cities[0]].region.clone();
    let mut trip = Trip::new(
        route,
        TruckState::default(),
        weather(&region, 1),
        TripOptions {
            seed: Some(1),
            world: Some(w),
            ..Default::default()
        },
    );
    assert_eq!(trip.stage_hazard("lane closure"), Ok(CLOSURE_NAME));
    trip.events.clear();
    trip.check_hazards(0.0);
    assert!(
        trip.events.iter().any(|event| {
            event.kind == TripEventKind::Hazard && event.data.name.as_deref() == Some(CLOSURE_NAME)
        }),
        "{:#?}",
        trip.events
    );
}
