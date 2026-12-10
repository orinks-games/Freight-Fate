//! Towns on the highway: under a compressed driving mode, Hold highway
//! speed keeps the highway's limit through a short town the route only
//! passes (`sim::town_pass`). Real time, Slow for towns, and a trip built
//! without the setting play every posted limit.

use std::sync::Arc;

use ff_core::data::world_models::{CorridorDetail, Leg, Route, SpeedLimitSample, StateMileage};
use ff_core::sim::through_town::ThroughTownKind;
use ff_core::sim::town_pass::{TownPass, TownsOnHighway};
use ff_core::sim::trip::{Trip, TripOptions};
use ff_core::sim::vehicle::{TruckState, KG_PER_TON};

use crate::sim_support::*;

fn sample(at_mi: f64, mph: f64) -> SpeedLimitSample {
    SpeedLimitSample {
        at_mi,
        mph: Some(mph),
        source: String::new(),
        hgv: false,
    }
}

/// A one-leg US route posted 65, with a town posted 35 from mile 30 to 31.5.
fn town_leg(samples: Vec<SpeedLimitSample>) -> Route {
    let cities = ["peoria_il_us", "miami_fl_us"].map(str::to_string);
    let leg = Arc::new(
        Leg::new(&cities[0], &cities[1], 60.0, "US-24", "flat", Vec::new()).with_detail(
            CorridorDetail {
                state_miles: vec![StateMileage::new("Illinois", 60.0)],
                speed_limits: samples,
                ..Default::default()
            },
        ),
    );
    Route::new(cities.to_vec(), vec![leg])
}

fn town() -> Vec<SpeedLimitSample> {
    vec![sample(0.0, 65.0), sample(30.0, 35.0), sample(31.5, 65.0)]
}

fn loaded_truck() -> TruckState {
    let mut truck = TruckState::default();
    truck.transmission.automatic = true;
    truck.trailer_attached = true;
    truck.cargo_kg = 20.0 * KG_PER_TON;
    truck.start_engine();
    truck
}

fn trip_on(route: Route, setting: Option<TownsOnHighway>, time_scale: f64) -> Trip {
    let mut options = TripOptions {
        seed: Some(1),
        world: Some(world()),
        time_scale,
        ..Default::default()
    };
    if let Some(setting) = setting {
        options.towns_on_highway = setting;
    }
    let mut trip = Trip::new(route, loaded_truck(), weather("heartland", 1), options);
    trip.traffic_manager.rolling_bubble = false;
    trip
}

#[test]
fn a_short_passed_town_holds_the_highway_limit_under_compression() {
    for scale in [10.0, 20.0] {
        let trip = trip_on(town_leg(town()), Some(TownsOnHighway::Hold), scale);
        assert_eq!(trip.town_pass, TownPass::Held);
        assert_eq!(trip.raw_corridor_limit_at(30.7), 35.0);
        assert_eq!(trip.corridor_limit_at(30.7), 65.0, "at {scale}x");
        let held = trip.passed_town_at(30.7).expect("a held passed town");
        assert_eq!(held.kind, ThroughTownKind::PassedTown);
        assert!(held.from_mi <= 30.0 && held.to_mi >= 31.5, "{held:?}");
        assert_eq!(trip.corridor_limit_at(29.0), 65.0);
        assert_eq!(trip.corridor_limit_at(33.0), 65.0);
    }
}

#[test]
fn real_time_slow_for_towns_and_the_default_play_the_posting() {
    let cases = [
        (Some(TownsOnHighway::Hold), 1.0, TownPass::RealTime),
        (Some(TownsOnHighway::Slow), 20.0, TownPass::Posted),
        (Some(TownsOnHighway::Slow), 10.0, TownPass::Posted),
        (None, 20.0, TownPass::Posted),
    ];
    for (setting, scale, state) in cases {
        let trip = trip_on(town_leg(town()), setting, scale);
        assert_eq!(trip.town_pass, state, "{setting:?} at {scale}x");
        assert_eq!(
            trip.corridor_limit_at(30.7),
            35.0,
            "{setting:?} at {scale}x"
        );
        assert!(trip.passed_town_at(30.7).is_none());
    }
    assert_eq!(
        TripOptions::default().towns_on_highway,
        TownsOnHighway::Slow
    );
}

#[test]
fn a_driving_mode_change_at_a_stop_places_and_drops_the_hold() {
    let mut trip = trip_on(town_leg(town()), Some(TownsOnHighway::Hold), 20.0);
    assert_eq!(trip.corridor_limit_at(30.7), 65.0);
    trip.set_driving_mode(1.0);
    assert_eq!(trip.town_pass, TownPass::RealTime);
    assert_eq!(trip.time_scale, 1.0);
    assert_eq!(trip.corridor_limit_at(30.7), 35.0);
    assert_eq!(trip.traffic_manager.posted_limit_at(30.7), 35.0);
    trip.set_driving_mode(10.0);
    assert_eq!(trip.town_pass, TownPass::Held);
    assert_eq!(trip.corridor_limit_at(30.7), 65.0);
    assert_eq!(trip.traffic_manager.posted_limit_at(30.7), 65.0);
    // Slow for towns never moves.
    let mut slow = trip_on(town_leg(town()), Some(TownsOnHighway::Slow), 20.0);
    slow.set_driving_mode(10.0);
    assert_eq!(slow.corridor_limit_at(30.7), 35.0);
}

#[test]
fn a_town_the_truck_is_inside_for_a_minute_or_more_is_road_to_drive() {
    // Twelve miles at 35: minutes at either driving mode.
    let long = vec![sample(0.0, 65.0), sample(20.0, 35.0), sample(32.0, 65.0)];
    let trip = trip_on(town_leg(long), Some(TownsOnHighway::Hold), 20.0);
    assert_eq!(trip.corridor_limit_at(25.0), 35.0);
    // The same town at 45 for a mile and a half is short at both.
    let short = vec![sample(0.0, 65.0), sample(20.0, 45.0), sample(21.5, 65.0)];
    for scale in [10.0, 20.0] {
        let trip = trip_on(town_leg(short.clone()), Some(TownsOnHighway::Hold), scale);
        assert_eq!(trip.corridor_limit_at(20.7), 65.0, "{scale}x");
    }
}

#[test]
fn a_truck_posting_or_a_low_neighbour_is_not_a_town_to_pass() {
    let mut hgv = town();
    hgv[1].hgv = true;
    let trip = trip_on(town_leg(hgv), Some(TownsOnHighway::Hold), 20.0);
    assert_eq!(trip.corridor_limit_at(30.7), 35.0);
    // A 45 before the town: the run runs from it, and its neighbour is
    // not highway.
    let low = vec![
        sample(0.0, 65.0),
        sample(28.0, 45.0),
        sample(30.0, 35.0),
        sample(31.5, 40.0),
        sample(33.0, 65.0),
    ];
    let trip = trip_on(town_leg(low), Some(TownsOnHighway::Hold), 20.0);
    assert_eq!(
        trip.corridor_limit_at(30.7),
        65.0,
        "one run of town limits, 28 to 33"
    );
    let lower = vec![
        sample(0.0, 65.0),
        sample(28.0, 48.0),
        sample(30.0, 35.0),
        sample(31.5, 65.0),
    ];
    let trip = trip_on(town_leg(lower), Some(TownsOnHighway::Hold), 20.0);
    assert_eq!(
        trip.corridor_limit_at(30.7),
        35.0,
        "a 48 is no highway neighbour"
    );
}

#[test]
fn traffic_runs_the_held_limit_and_the_town_keeps_its_lanes() {
    let held = trip_on(town_leg(town()), Some(TownsOnHighway::Hold), 20.0);
    let posted = trip_on(town_leg(town()), Some(TownsOnHighway::Slow), 20.0);
    assert_eq!(held.traffic_manager.posted_limit_at(30.7), 65.0);
    assert_eq!(posted.traffic_manager.posted_limit_at(30.7), 35.0);
    assert_eq!(held.lane_road_mile(30.7), 30.7);
    assert_eq!(
        held.traffic_manager.lane_count_at(30.7),
        posted.traffic_manager.lane_count_at(30.7)
    );
    assert_eq!(held.lanes_at(Some(30.7)), posted.lanes_at(Some(30.7)));
}

#[test]
fn sultan_on_us_2_is_said_at_sparse_once_its_town_is_held() {
    // Wenatchee to Everett passes Sultan, posted 40 and 35 between a 50
    // and a 55. Today the name does not explain a limit drop by the pair
    // rule; held, it names the town the truck holds 50 through.
    let route = Route::new(
        vec!["wenatchee_wa_us".to_string(), "everett_wa_us".to_string()],
        vec![Arc::clone(
            world()
                .legs
                .iter()
                .find(|l| l.a == "wenatchee_wa_us" && l.b == "everett_wa_us")
                .expect("the US-2 leg"),
        )],
    );
    let sultan = |trip: &Trip| {
        trip.landmarks
            .iter()
            .find(|c| c.place == "Sultan")
            .map(|c| c.explains_limit)
    };
    let held = trip_on(route.clone(), Some(TownsOnHighway::Hold), 20.0);
    let posted = trip_on(route, Some(TownsOnHighway::Slow), 20.0);
    assert_eq!(sultan(&posted), Some(false));
    assert_eq!(sultan(&held), Some(true));
    let mid = held
        .through_towns
        .iter()
        .find(|w| w.kind == ThroughTownKind::PassedTown && w.from_mi > 95.0 && w.to_mi < 102.0)
        .expect("Sultan held");
    assert_eq!(mid.held_mph, 50.0);
}

fn every_leg(mut each: impl FnMut(&Route)) {
    for leg in &world().legs {
        if leg.a == leg.b {
            continue;
        }
        each(&Route::new(
            vec![leg.a.clone(), leg.b.clone()],
            vec![Arc::clone(leg)],
        ));
    }
}

/// Over every leg: Slow for towns and real time read today's limits, and
/// what is held never touches a leg end or the trip's own towns.
#[test]
#[cfg_attr(
    not(feature = "slow-tests"),
    ignore = "a sweep over every leg of the map; cargo test-all runs it"
)]
fn off_and_real_time_change_nothing_and_no_held_town_touches_a_trip_end() {
    let mut failures = Vec::new();
    let mut held_legs = 0;
    every_leg(|route| {
        let today = trip_on(route.clone(), None, 20.0);
        let slow = trip_on(route.clone(), Some(TownsOnHighway::Slow), 20.0);
        let real = trip_on(route.clone(), Some(TownsOnHighway::Hold), 1.0);
        let held = trip_on(route.clone(), Some(TownsOnHighway::Hold), 20.0);
        let total = today.total_miles();
        let label = format!("{} to {}", route.cities[0], route.cities[1]);
        let mut m = 0.0;
        while m <= total {
            let want = today.corridor_limit_at(m);
            for (name, trip) in [("slow for towns", &slow), ("real time", &real)] {
                let got = trip.corridor_limit_at(m);
                if got != want {
                    failures.push(format!("{label} {name} at {m:.2}: {got} not {want}"));
                }
            }
            m += 0.1;
        }
        let towns: Vec<_> = held
            .through_towns
            .iter()
            .filter(|w| w.kind == ThroughTownKind::PassedTown)
            .collect();
        if !towns.is_empty() {
            held_legs += 1;
        }
        let ends = held.town_ends.first();
        for w in towns {
            if w.from_mi <= 0.05 || w.to_mi >= total - 0.05 {
                failures.push(format!("{label}: {w:?} touches a leg end"));
            }
            let in_end = ends.is_some_and(|e| {
                [e.start.as_ref(), e.end.as_ref()]
                    .into_iter()
                    .flatten()
                    .any(|s| s.from_mi <= w.to_mi && s.to_mi >= w.from_mi)
            });
            if in_end {
                failures.push(format!("{label}: {w:?} is in the trip's own town"));
            }
            if w.held_mph < today.corridor_limit_at((w.from_mi + w.to_mi) / 2.0) {
                failures.push(format!("{label}: {w:?} holds under the posting"));
            }
        }
    });
    println!("{held_legs} legs hold a passed town at 20x");
    assert!(held_legs > 500, "{held_legs}");
    assert!(
        failures.is_empty(),
        "{}",
        failures[..failures.len().min(40)].join("\n")
    );
}

/// Over every leg at both compressed driving modes: no bend left inside a
/// held passed town costs the truck at the held limit, by the held-run bend
/// rule (`Trip::stray_bend_safe_mph`).
#[test]
#[cfg_attr(
    not(feature = "slow-tests"),
    ignore = "a sweep over every leg of the map; cargo test-all runs it"
)]
fn no_bend_inside_a_held_passed_town_costs_the_truck_at_the_held_limit() {
    let mut failures = Vec::new();
    for scale in [10.0, 20.0] {
        every_leg(|route| {
            let trip = trip_on(route.clone(), Some(TownsOnHighway::Hold), scale);
            for w in trip
                .through_towns
                .iter()
                .filter(|w| w.kind == ThroughTownKind::PassedTown)
            {
                for c in &trip.curves {
                    let (lo, hi) = (c.start_mi.min(c.end_mi), c.start_mi.max(c.end_mi));
                    if hi > w.from_mi + 1e-6 && lo < w.to_mi - 1e-6 {
                        let safe = trip.stray_bend_safe_mph(c);
                        if safe < w.held_mph {
                            failures.push(format!(
                                "{} to {} at {scale}x: a bend at {lo:.2} takes {safe:.0}, held {}",
                                route.cities[0], route.cities[1], w.held_mph
                            ));
                        }
                    }
                }
            }
        });
    }
    assert!(
        failures.is_empty(),
        "{}",
        failures[..failures.len().min(40)].join("\n")
    );
}

/// The held passed towns on brief 12's eight roads, for the drive report.
#[test]
#[ignore = "measurement: run by name with --ignored --nocapture"]
fn held_towns_on_the_brief_12_roads() {
    let roads = [
        ("fallon_nv_us", "tonopah_nv_us"),
        ("lewiston_id_us", "coeur_d_alene_id_us"),
        ("great_bend_ks_us", "hays_ks_us"),
        ("brownwood_tx_us", "lampasas_tx_us"),
        ("wolf_point_mt_us", "glendive_mt_us"),
        ("calgary_ab_ca", "brooks_ab_ca"),
        ("flagstaff_az_us", "kingman_az_us"),
        ("everett_wa_us", "wenatchee_wa_us"),
    ];
    for (a, b) in roads {
        let route = world()
            .supported_route(a, b, None)
            .ok()
            .flatten()
            .expect("a brief 12 road");
        for scale in [10.0, 20.0] {
            let trip = trip_on(route.clone(), Some(TownsOnHighway::Hold), scale);
            for j in trip.judge_town_runs(
                &trip
                    .through_towns
                    .iter()
                    .filter(|w| w.kind != ThroughTownKind::PassedTown)
                    .cloned()
                    .collect::<Vec<_>>(),
                scale,
            ) {
                let lowest = (0..=((j.run.to_mi - j.run.from_mi) / 0.05) as usize)
                    .map(|k| trip.raw_corridor_limit_at(j.run.from_mi + k as f64 * 0.05))
                    .fold(f64::INFINITY, f64::min);
                println!(
                    "RUN {a} {b} {scale} {:.2} {:.2} posted {lowest:.0} held {:?} real_s {:.0} {:?} pieces {:?}",
                    j.run.from_mi,
                    j.run.to_mi,
                    j.run.held.map(|h| h.0),
                    j.real_s,
                    j.verdict,
                    j.held
                );
            }
        }
    }
}
