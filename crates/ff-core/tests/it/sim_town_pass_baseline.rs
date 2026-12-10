//! The limit baseline's open-road line (`sim_limit_baseline`) measured with
//! Towns on the highway at Hold highway speed, at 10x and 20x. A report, not
//! a baseline: the baseline stays the game's posted limits, which the
//! default trip options still play. Same definitions as the baseline's
//! sweep: open road is more than 10 miles from both leg ends, a mile under
//! 49 mph is counted unless an agency vouched for its posting, and the
//! miles before a leg's low first posting are counted apart. The baseline's
//! third line, passed cities without a window, reads only the passed-city
//! windows, which the hold does not touch.

use std::collections::BTreeMap;
use std::sync::Arc;

use ff_core::data::world_models::Route;
use ff_core::data::world_parsing::is_agency_read;
use ff_core::sim::town_pass::TownsOnHighway;
use ff_core::sim::trip::{Trip, TripOptions};
use ff_core::sim::trip_models::highway_class;
use ff_core::sim::vehicle::{TruckState, KG_PER_TON};

use crate::sim_support::*;

const LOW_MPH: f64 = 49.0;
const OPEN_ROAD_MI: f64 = 10.0;
const STEP_MI: f64 = 0.1;

fn loaded_trip(route: Route, towns: TownsOnHighway, time_scale: f64) -> Trip {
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
            towns_on_highway: towns,
            time_scale,
            ..Default::default()
        },
    );
    trip.traffic_manager.rolling_bubble = false;
    trip
}

#[test]
#[ignore = "measurement: run by name with --ignored --nocapture"]
fn open_road_miles_under_49_with_passed_towns_held() {
    let w = world();
    let cases = [
        ("slow for towns 20x", TownsOnHighway::Slow, 20.0),
        ("hold 10x", TownsOnHighway::Hold, 10.0),
        ("hold 20x", TownsOnHighway::Hold, 20.0),
    ];
    let mut by_case: Vec<BTreeMap<String, f64>> = vec![BTreeMap::new(); cases.len()];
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
        let key = format!("{country} | {class}");
        let samples = leg.speed_limits();
        for (i, (_, towns, scale)) in cases.iter().enumerate() {
            let route = Route::new(vec![leg.a.clone(), leg.b.clone()], vec![Arc::clone(leg)]);
            let trip = loaded_trip(route, *towns, *scale);
            let total = trip.total_miles();
            let mut m = OPEN_ROAD_MI + STEP_MI / 2.0;
            while m < total - OPEN_ROAD_MI {
                let vouched = samples
                    .iter()
                    .rfind(|s| s.at_mi <= m)
                    .is_some_and(is_agency_read);
                if !vouched && trip.corridor_limit_at(m) < LOW_MPH {
                    *by_case[i].entry(key.clone()).or_default() += STEP_MI;
                    let first_is_low = samples
                        .first()
                        .is_some_and(|s| s.mph.is_some_and(|x| x < LOW_MPH));
                    if samples.first().is_some_and(|s| m < s.at_mi) && first_is_low {
                        *by_case[i]
                            .entry("capped by a first posting".to_string())
                            .or_default() += STEP_MI;
                    }
                }
                m += STEP_MI;
            }
        }
    }
    for ((name, _, _), counts) in cases.iter().zip(&by_case) {
        let total: f64 = counts
            .iter()
            .filter(|(k, _)| k.contains('|'))
            .map(|(_, v)| v)
            .sum();
        println!("{name}: total {total:.1}");
        for (key, value) in counts {
            println!("  {key}: {value:.1}");
        }
    }
}
