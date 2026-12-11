//! A vehicle stopped in the truck's lane, met at 45 mph with the default
//! assists: on a street, where the speed keeper has the pedals, and on a
//! highway, where adaptive cruise has them. Automatic emergency braking on
//! and off, at several distances (ROADMAP "2.0 at a glance", 2026-12-09:
//! the keeper shed about 2 mph a second and ran through a vehicle staged a
//! hundred feet ahead at about 26 mph).

use ff_core::data::world_models::{Leg, Route};
use ff_core::sim::traffic_manager::TrafficVehicle;
use ff_core::sim::trip_models::Zone;
use ff_core::sim::weather::WeatherKind;
use freight_fate::playtest::harness::{PlaytestHarness, RouteSetup};

use crate::states_driving_close_landing::cruising_gear;
use crate::states_driving_traffic_rate::lane_bench;
use crate::transcript_cruise_support::*;

const FT: f64 = 1.0 / 5280.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Road {
    /// A 45 mph town street (a facility approach): the keeper drives.
    Street,
    /// A one-lane-each-way highway, adaptive cruise set to 45.
    Highway,
}

/// What became of one approach.
#[derive(Debug)]
pub struct Met {
    /// Feet short of the vehicle's rear where the truck stopped; negative
    /// when it went past.
    pub stopped_short_ft: f64,
    /// The truck's speed as its front reached the vehicle's rear, 0 when
    /// it never did.
    pub through_mph: f64,
    pub said: Vec<String>,
    pub min_air_psi: f64,
}

fn stage(road: Road, aeb: bool) -> PlaytestHarness {
    let mut harness = PlaytestHarness::new();
    harness.app.ctx.settings.lane_keeping = "full".to_string();
    harness.app.ctx.settings.speed_keeper = true;
    harness.app.ctx.settings.automatic_emergency_braking = aeb;
    harness.app.ctx.settings.time_scale = 1.0;
    harness.start_route(
        "aberdeen_sd_us",
        "pierre_sd_us",
        RouteSetup::seeded(7).named("Stopped Lead"),
    );
    harness.with_drive(move |d, ctx| {
        lane_bench(d, 45.0, 1);
        if road == Road::Street {
            let city = d.trip.route.cities[0].clone();
            let leg = Leg::local(&city, 5.0, "Main Street", "Start on Main Street.", 45.0);
            d.trip.route = Route::from_legs(vec![city.clone(), city], vec![leg]);
            d.trip
                .traffic_manager
                .set_route(&d.trip.route, &d.trip.leg_starts);
            d.reset_turn_state_for_trip();
            d.destination_exit_taken = true;
        }
        d.trip.time_scale = 1.0;
        d.trip.hazard_check_mi = 1e9;
        d.trip.inspection_check_mi = 1e9;
        d.trip.posts.clear();
        d.trip.zones.clear();
        if road == Road::Street {
            d.trip.zones = vec![Zone::new(
                0.0,
                5.0,
                45.0,
                ff_core::sim::trip::STREET_ZONE,
            )];
        }
        d.weather_mut().current = WeatherKind::Clear;
        d.departure_checked = true;
        d.truck_mut().start_engine();
        d.truck_mut().transmission.automatic = true;
        d.truck_mut().set_air_ready(false);
        d.trip.position_mi = 1.0;
        d.truck_mut().velocity_mps = 45.0 / MPH_PER_MPS;
        let gear = cruising_gear(&d.trip.truck);
        d.truck_mut().transmission.gear = gear;
        d.trip.traffic_manager.rolling_bubble = false;
        if let Some(profile) = ctx.profile.as_mut() {
            profile.tutorial_done = true;
        }
        d.tutorial = None;
    });
    release_keys(&mut harness);
    harness
}

/// Engage the assist that owns this road at 45 and settle a moment.
fn engage(harness: &mut PlaytestHarness, road: Road) {
    match road {
        Road::Street => press(harness, freight_fate::states::base::Key::K, None),
        Road::Highway => harness.with_drive(|d, _| {
            d.speed_control_armed = true;
            d.cruise_mph = Some(45.0);
        }),
    }
    frames(harness, 30, DT);
    harness.with_drive(|d, _| d.truck_mut().velocity_mps = 45.0 / MPH_PER_MPS);
}

pub fn meet_stopped(road: Road, aeb: bool, gap_ft: f64) -> Met {
    let mut harness = stage(road, aeb);
    engage(&mut harness, road);
    let (keeper, cruise) = harness.read_drive(|d| (d.keeper_mph, d.cruise_mph));
    match road {
        Road::Street => assert!(keeper.is_some(), "keeper not engaged: cruise {cruise:?}"),
        Road::Highway => assert!(cruise.is_some(), "cruise not engaged"),
    }
    harness.clear_speech();
    let at = harness.read_drive(|d| d.trip.position_mi) + gap_ft * FT;
    let pin = move |d: &mut freight_fate::states::driving::DrivingState| {
        let mut car = TrafficVehicle::new("bench:stopped", at, 0.0, 0.0, -1, "braking", "car");
        car.lane = 0;
        d.trip.set_npc_vehicles(vec![car]);
    };
    harness.with_drive(move |d, _| pin(d));
    let mut through_mph = 0.0;
    let mut min_air: f64 = f64::INFINITY;
    for _ in 0..(60 * 60) {
        harness.with_drive(move |d, _| pin(d));
        frame(&mut harness, DT);
        let (front, mph, air) = harness.read_drive(|d| {
            (
                d.trip.position_mi,
                d.truck().speed_mph(),
                d.trip.truck.primary_air_psi,
            )
        });
        min_air = min_air.min(air);
        if front >= at && through_mph == 0.0 {
            through_mph = mph.max(0.01);
        }
        if mph < 0.3 {
            break;
        }
    }
    let front = harness.read_drive(|d| d.trip.position_mi);
    Met {
        stopped_short_ft: (at - front) / FT,
        through_mph,
        said: spoken(&harness),
        min_air_psi: min_air,
    }
}

/// The measurement table the roadmap bullet quotes. Prints only.
#[test]
#[ignore = "measurement table; run by name with --ignored --nocapture"]
fn stopped_lead_table() {
    for road in [Road::Street, Road::Highway] {
        for aeb in [true, false] {
            for gap_ft in [100.0, 200.0, 300.0, 500.0, 1000.0, 2640.0] {
                let met = meet_stopped(road, aeb, gap_ft);
                println!(
                    "{road:?} braking {} gap {gap_ft:5.0} ft: stopped short {:6.0} ft, through at {:4.1} mph, min air {:3.0} psi, said {:?}",
                    if aeb { "on " } else { "off" },
                    met.stopped_short_ft,
                    met.through_mph,
                    met.min_air_psi,
                    met.said
                );
            }
        }
    }
}

/// On a street the keeper has the pedals and nothing else brakes for traffic
/// (no hazard call, no automatic emergency braking on a facility approach).
/// A car stopped 300 feet or more ahead at 45 is stopped for, short of it,
/// on one steady application. Before, the keeper's comfort snub ran through
/// it at 36 mph from 300 feet and 29 from 500.
#[test]
fn the_keeper_stops_for_a_stopped_car_on_a_street() {
    for gap_ft in [300.0, 500.0, 1000.0] {
        let met = meet_stopped(Road::Street, true, gap_ft);
        println!("{gap_ft} ft: {met:?}");
        assert!(
            met.stopped_short_ft > 0.0 && met.through_mph == 0.0,
            "{gap_ft} ft: {met:?}"
        );
        // One held application, not the pumping issue 520 was about.
        assert!(met.min_air_psi > 110.0, "{gap_ft} ft: {met:?}");
    }
    // Closer than any service brake can stop from 45, it still sheds all
    // it can: well under the 42 mph the comfort snub hit at.
    let met = meet_stopped(Road::Street, true, 100.0);
    assert!(met.through_mph < 35.0, "{met:?}");
}
