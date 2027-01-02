//! Whole-map counts of known bad speed limit readings, held to a baseline
//! that only moves down (`sim_limit_baseline.json`, beside this file).
//!
//! These were the probes that found the speed limit faults of 2026-12-08
//! and 2026-12-09: town postings read for miles of open road, a far town's
//! first posting capping the road before it, and passed cities with no
//! through-town window. A count above its baseline fails and prints the
//! figures. A count below it by more than rounding fails too, and says to
//! lower the baseline in the same change, so each line only moves down.
//! A count may go up only in a change that says why.

use std::collections::BTreeMap;
use std::sync::Arc;

use ff_core::data::world_models::Route;
use ff_core::data::world_parsing::is_agency_read;
use ff_core::sim::through_town::ThroughTownKind;
use ff_core::sim::trip::{Trip, TripOptions};
use ff_core::sim::trip_models::highway_class;
use ff_core::sim::vehicle::{TruckState, KG_PER_TON};

use crate::sim_passed_city::PASSED_ROUTES;
use crate::sim_support::*;
use crate::sim_through_town::LONG_ROUTES;

const BASELINE: &str = include_str!("sim_limit_baseline.json");

/// How far a count of miles may fall below its baseline before the test
/// asks for the baseline to be lowered: one sample step, the rounding.
const MILES_ROUNDING: f64 = 0.1;

/// A limit under this on open road is the probe's "low" (stage 1).
const LOW_MPH: f64 = 49.0;

/// Open road: more than this far from both ends of the leg.
const OPEN_ROAD_MI: f64 = 10.0;

/// The probe's sample step along each leg.
const STEP_MI: f64 = 0.1;

fn baseline() -> serde_json::Value {
    serde_json::from_str(BASELINE).expect("sim_limit_baseline.json is JSON")
}

fn loaded_trip(route: Route) -> Trip {
    let mut truck = TruckState::default();
    truck.transmission.automatic = true;
    truck.trailer_attached = true;
    truck.cargo_kg = 20.0 * KG_PER_TON;
    truck.start_engine();
    let mut trip = Trip::new(
        route,
        truck,
        weather("great_lakes", 1),
        TripOptions {
            seed: Some(1),
            world: Some(world()),
            ..Default::default()
        },
    );
    trip.traffic_manager.rolling_bubble = false;
    trip
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// Compare measured figures with the baseline's, key by key. A key the
/// baseline lacks has a baseline of 0.
fn hold(
    section: &str,
    measured: &BTreeMap<String, f64>,
    tolerance: f64,
    failures: &mut Vec<String>,
) {
    let base = baseline();
    let table = base.get(section).and_then(|v| v.as_object());
    let mut keys: Vec<String> = measured.keys().cloned().collect();
    keys.extend(table.into_iter().flat_map(|t| t.keys().cloned()));
    keys.sort();
    keys.dedup();
    for key in keys {
        let got = round1(measured.get(&key).copied().unwrap_or(0.0));
        let want = table
            .and_then(|t| t.get(&key))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        if got > want + 1e-9 {
            failures.push(format!(
                "{section} / {key}: {got} is above the baseline {want}"
            ));
        } else if got < want - tolerance - 1e-9 {
            failures.push(format!(
                "{section} / {key}: {got} is below the baseline {want}; lower the baseline \
                 to {got} in this change"
            ));
        }
    }
}

fn report(section: &str, measured: &BTreeMap<String, f64>) {
    println!("{section}:");
    for (key, value) in measured {
        println!("  \"{key}\": {:.1}", round1(*value));
    }
}

/// Over every leg, driven alone: the open-road miles under 49 mph by
/// country and road class, and the open-road miles under 49 that lie
/// before a leg's first posting when that posting is under 49 (stage 1's
/// cause A). The definitions are the map cause probe's, with one change
/// (brief 8b, 2026-12-09): a mile whose posting is an agency reading, or a
/// zone derived from agency readings, is not counted. An agency vouched for
/// that number, so it is not a suspect.
#[test]
#[cfg_attr(
    not(feature = "slow-tests"),
    ignore = "a sweep over every leg of the map; cargo test-all runs it"
)]
fn open_road_miles_under_49_hold_their_baseline() {
    let w = world();
    let mut by_class: BTreeMap<String, f64> = BTreeMap::new();
    let mut first_posting: BTreeMap<String, f64> = BTreeMap::new();
    for leg in &w.legs {
        if leg.a == leg.b {
            continue;
        }
        let class = highway_class(&leg.highway).to_string();
        let country_of = |id: &str| {
            w.cities
                .get(id)
                .map(|c| c.country.clone())
                .unwrap_or_default()
        };
        let (ca, cb) = (country_of(&leg.a), country_of(&leg.b));
        let country = if ca == cb { ca } else { "border".to_string() };
        let route = Route::new(vec![leg.a.clone(), leg.b.clone()], vec![Arc::clone(leg)]);
        let trip = loaded_trip(route);
        let total = trip.total_miles();
        let samples = leg.speed_limits();
        let key = format!("{country} | {class}");
        let mut m = OPEN_ROAD_MI + STEP_MI / 2.0;
        while m < total - OPEN_ROAD_MI {
            let vouched = samples
                .iter()
                .rfind(|s| s.at_mi <= m)
                .is_some_and(is_agency_read);
            if !vouched && trip.corridor_limit_at(m) < LOW_MPH {
                *by_class.entry(key.clone()).or_default() += STEP_MI;
                let first_is_low = samples
                    .first()
                    .is_some_and(|s| s.mph.is_some_and(|x| x < LOW_MPH));
                if samples.first().is_some_and(|s| m < s.at_mi) && first_is_low {
                    *first_posting.entry("all legs".to_string()).or_default() += STEP_MI;
                }
            }
            m += STEP_MI;
        }
    }
    report("open_road_miles_under_49", &by_class);
    report("open_road_miles_capped_by_a_first_posting", &first_posting);
    let mut failures = Vec::new();
    hold(
        "open_road_miles_under_49",
        &by_class,
        MILES_ROUNDING,
        &mut failures,
    );
    hold(
        "open_road_miles_capped_by_a_first_posting",
        &first_posting,
        MILES_ROUNDING,
        &mut failures,
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Over the long routes and the passed-city routes, both ways: every city
/// the route only passes, other than one at a country border, gets a
/// through-town window (`sim_passed_city`'s sweep, counted).
#[test]
#[cfg_attr(
    not(feature = "slow-tests"),
    ignore = "a sweep over 90 routes; cargo test-all runs it"
)]
fn passed_cities_without_a_window_hold_their_baseline() {
    let mut missing: Vec<String> = Vec::new();
    let mut nodes = 0;
    for (a, b) in LONG_ROUTES.iter().chain(PASSED_ROUTES) {
        for (from, to) in [(a, b), (b, a)] {
            let trip = make_trip(world(), from, to, 1);
            let country = |i: usize| {
                world()
                    .cities
                    .get(&trip.route.cities[i])
                    .map(|c| c.country.clone())
            };
            for k in 1..trip.route.legs.len() {
                if country(k) != country(k - 1) || country(k) != country(k + 1) {
                    continue;
                }
                nodes += 1;
                let window = trip
                    .through_towns
                    .iter()
                    .any(|w| w.kind == ThroughTownKind::Passed && w.node == k);
                if !window {
                    missing.push(format!("{from} to {to}: {}", trip.route.cities[k]));
                }
            }
        }
    }
    let measured: BTreeMap<String, f64> = [("all routes".to_string(), missing.len() as f64)].into();
    println!(
        "{nodes} passed nodes off a border, {} without a window",
        missing.len()
    );
    for line in &missing {
        println!("  {line}");
    }
    report("passed_cities_without_a_window", &measured);
    let mut failures = Vec::new();
    hold(
        "passed_cities_without_a_window",
        &measured,
        0.0,
        &mut failures,
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn main_street_keeps_its_posted_limit_at_the_presque_isle_gates() {
    for cities in [
        ["bangor_me_us", "madawaska_me_us"],
        ["madawaska_me_us", "bangor_me_us"],
    ] {
        let mut trip = loaded_trip(world().route_from_cities(&cities).unwrap());
        let rail = trip.place_rail();
        let gates: Vec<_> = rail
            .crossings
            .iter()
            .filter(|c| c.id == "fra:051068D")
            .collect();
        assert_eq!(gates.len(), 1);
        assert!(!rail.crossings.iter().any(|c| c.id == "fra:051067W"));
        let at = gates[0].at_mi;
        assert_eq!(trip.raw_corridor_limit_at(at), 25.0);
        assert_eq!(trip.speed_limit_at(at).0, 25.0, "{cities:?} at {at}");
    }
}
