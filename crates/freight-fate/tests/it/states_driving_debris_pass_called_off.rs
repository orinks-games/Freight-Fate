//! Lumber in the lane, the pass called off, and the truck still has to
//! brake for it.
//!
//! Drive sweep for the twelfth 2.0 alpha, I-70 at pacing 10, all assists:
//! "Loose lumber dropped across the lane. Passing on the left." then
//! "Staying in the right lane." as a vehicle took the left lane, and the
//! truck hit the lumber at 59 mph. Lane keeping going around was the answer
//! the call promised; once a vehicle takes that lane, braking is the only
//! answer left, and it has to arrive in time to take the lumber at 30.

use ff_core::sim::traffic_manager::TrafficVehicle;
use ff_core::sim::trip_models::BIG_DEBRIS_TAKE_MPH;
use freight_fate::playtest::harness::{PlaytestHarness, RouteSetup};

use crate::states_driving_traffic_rate::lane_bench;
use crate::transcript_cruise_support::*;

/// Right lane of two at 65 on cruise, full lane keeping, automatic braking
/// on, nothing else on the road, at `time_scale`.
pub(crate) fn on_the_bench(name: &str, time_scale: f64) -> PlaytestHarness {
    let mut harness = PlaytestHarness::new();
    harness.app.ctx.settings.speed_keeper = false;
    harness.app.ctx.settings.automatic_emergency_braking = true;
    harness.app.ctx.settings.lane_keeping = "full".to_string();
    harness.app.ctx.settings.time_scale = time_scale;
    harness.start_route(
        "aberdeen_sd_us",
        "pierre_sd_us",
        RouteSetup::seeded(7).named(name),
    );
    harness.with_drive(move |d, ctx| {
        lane_bench(d, 65.0, 2);
        d.trip.time_scale = time_scale;
        d.trip.hazard_check_mi = 1e9;
        d.trip.inspection_check_mi = 1e9;
        d.trip.posts.clear();
        d.weather_mut().current = ff_core::sim::weather::WeatherKind::Clear;
        d.departure_checked = true;
        d.truck_mut().start_engine();
        d.truck_mut().transmission.automatic = true;
        d.truck_mut().set_air_ready(false);
        d.truck_mut().grip = 1.0;
        d.truck_mut().grade = 0.0;
        d.trip.position_mi = 20.0;
        d.truck_mut().velocity_mps = 65.0 / MPH_PER_MPS;
        d.trip.traffic_manager.rolling_bubble = false;
        d.trip.traffic_pressures.clear();
        d.lane.set_lane_count(2);
        d.lane.lane = 0;
        d.trip.traffic_manager.player_lane = 0;
        d.speed_control_armed = true;
        d.cruise_mph = Some(65.0);
        if let Some(profile) = ctx.profile.as_mut() {
            profile.tutorial_done = true;
        }
        d.tutorial = None;
        d.trip.set_npc_vehicles(Vec::new());
    });
    harness.clear_speech();
    release_keys(&mut harness);
    harness
}

/// Stage the lumber through the trip's own emitter and run frames until
/// lane keeping has started the pass.
fn lumber_and_the_pass_begins(harness: &mut PlaytestHarness) {
    harness.with_drive(|d, _| {
        d.trip
            .stage_hazard("lumber")
            .expect("lumber is in the catalog");
    });
    let mut elapsed = 0.0;
    while harness.read_drive(|d| d.lane_change_target) != Some(1) {
        assert!(
            elapsed < 2.0,
            "the pass never began: {:#?}",
            spoken(harness)
        );
        frame(harness, DT);
        elapsed += DT;
    }
    assert!(
        said_any(harness, "Passing on the left."),
        "{:#?}",
        spoken(harness)
    );
}

/// A car coming up the left lane fast, beside the trailer: the lane the
/// pass was moving into is no longer open.
fn a_car_takes_the_left_lane(harness: &mut PlaytestHarness) {
    harness.with_drive(|d, _| {
        let at = d.trip.position_mi - 0.02;
        d.trip.set_npc_vehicles(vec![TrafficVehicle::new(
            "bench:closer",
            at,
            67.0,
            67.0,
            0,
            "cruising",
            "car",
        )
        .with_lane(1)]);
    });
}

/// Frames until the lumber is resolved; the truck's speed at that moment.
fn to_the_lumber(harness: &mut PlaytestHarness, limit_s: f64) -> f64 {
    let mut elapsed = 0.0;
    let mut speed = harness.read_drive(|d| d.trip.truck.speed_mph());
    while harness.read_drive(|d| d.hazard_deadline.is_some()) {
        assert!(elapsed < limit_s, "never resolved: {:#?}", spoken(harness));
        speed = harness.read_drive(|d| d.trip.truck.speed_mph());
        frame(harness, DT);
        elapsed += DT;
    }
    speed
}

fn called_off_then_braked(time_scale: f64, after_s: f64) {
    let mut harness = on_the_bench("Lumber Pass Called Off", time_scale);
    lumber_and_the_pass_begins(&mut harness);
    // Part of the way into the move, the car arrives beside it.
    for _ in 0..(after_s / DT) as usize {
        frame(&mut harness, DT);
    }
    a_car_takes_the_left_lane(&mut harness);
    let speed = to_the_lumber(&mut harness, 60.0);
    let lines = spoken(&harness);
    assert!(
        said_any(&harness, "Staying in the right lane."),
        "the pass was not called off: {lines:#?}"
    );
    assert_eq!(harness.read_drive(|d| d.lane.lane), 0, "{lines:#?}");
    assert!(
        speed <= BIG_DEBRIS_TAKE_MPH + 0.5,
        "took the lumber at {speed:.1} mph after the pass was called off \
         (pacing {time_scale}, car after {after_s} s): {lines:#?}"
    );
    assert!(
        !said_any(&harness, "Collision with the lumber"),
        "{lines:#?}"
    );
}

#[test]
fn a_pass_called_off_early_still_brakes_for_the_lumber() {
    called_off_then_braked(1.0, 0.3);
}

#[test]
fn a_pass_called_off_late_still_brakes_for_the_lumber() {
    called_off_then_braked(1.0, 2.0);
}

#[test]
fn a_pass_called_off_late_at_pacing_ten_still_brakes_for_the_lumber() {
    called_off_then_braked(10.0, 2.0);
}

#[test]
fn a_pass_called_off_late_at_pacing_twenty_still_brakes_for_the_lumber() {
    called_off_then_braked(20.0, 2.0);
}

/// Whole-game frames of `frame_s` seconds each, the way a machine under
/// load hands them to the drive, until the lumber is resolved.
fn stalled_frames_to_the_lumber(harness: &mut PlaytestHarness, frame_s: f64) -> f64 {
    let mut speed = harness.read_drive(|d| d.trip.truck.speed_mph());
    for _ in 0..2000 {
        if !harness.read_drive(|d| d.hazard_deadline.is_some()) {
            return speed;
        }
        speed = harness.read_drive(|d| d.trip.truck.speed_mph());
        harness.advance_clock(frame_s);
        harness.app.tick(frame_s);
    }
    panic!("never resolved: {:#?}", spoken(harness));
}

#[test]
fn a_stalled_game_still_brakes_for_the_lumber_after_the_pass_is_called_off() {
    // The sweep's strike came only with the machine loaded down: three games
    // and a full test run on four cores. A frame that long carried the
    // lumber's whole countdown past the moment the automatic brake acts, so
    // the brake never came on and the truck met the lumber at 59.
    let mut harness = on_the_bench("Lumber Under Load", 10.0);
    lumber_and_the_pass_begins(&mut harness);
    for _ in 0..(0.5 / DT) as usize {
        frame(&mut harness, DT);
    }
    a_car_takes_the_left_lane(&mut harness);
    let speed = stalled_frames_to_the_lumber(&mut harness, 5.0);
    let lines = spoken(&harness);
    assert!(
        said_any(&harness, "Staying in the right lane."),
        "the pass was not called off: {lines:#?}"
    );
    assert!(said_any(&harness, "Automatic braking."), "{lines:#?}");
    // Read a quarter second before the frame that cleared it.
    assert!(
        speed <= BIG_DEBRIS_TAKE_MPH + 2.0,
        "took the lumber at {speed:.1} mph on five-second frames: {lines:#?}"
    );
    assert!(said_any(&harness, "Clear of the lumber."), "{lines:#?}");
    assert!(
        !said_any(&harness, "Collision with the lumber"),
        "{lines:#?}"
    );
}
