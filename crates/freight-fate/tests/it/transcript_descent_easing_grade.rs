//! Descent control where a steep pitch eases onto a gentler grade.
//!
//! The Coquihalla southbound (Merritt to Hope, 30 tonnes, Strong descent
//! control, cruise set): descent control held 32 km/h down the 7.3 percent
//! pitch, then raised its number to 72 where the grade eased to 5. The
//! retarder stayed at full stage, cruise gave no fuel because gravity was
//! "pulling", and the held gear kept stepping down as the truck slowed, so
//! the engine brake bit harder each time. The truck slid to a stop in first
//! gear and sat there with cruise still set (map roadmap drive, 2026-12-10).

use crate::transcript_cruise_support::*;

/// On the Mammoth Lakes downgrade, six, five, seven used to repeat
/// every eight seconds. Holding the gear must not brake the rig to a stop.
#[test]
fn cruise_holds_a_slow_descent_without_hunting() {
    let grades = [(0.0, BENCH_MILES, -8.6)];
    let mut harness = cruising("Slow downgrade", 20.0, 55.0, &grades);
    harness.app.ctx.settings.descent_speed_control = "interactive".to_string();
    harness.app.ctx.settings.automatic_jake = false;
    harness.with_drive(|d, _| {
        d.auto_jake = false;
        let truck = d.truck_mut();
        truck.cargo_kg = 12_000.0;
        truck.velocity_mps = 19.0 * MPS_PER_MPH;
        truck.transmission.gear = 6;
        truck.rpm = truck.coupled_rpm(None);
    });
    for _ in 0..45 {
        frames(&mut harness, 60, DT);
        harness.read_drive(|d| {
            let truck = d.truck();
            assert_eq!(truck.transmission.gear, 6);
            let speed = truck.speed_mph();
            assert!((17.5..=21.0).contains(&speed), "lost the hold at {speed}");
        });
    }
}

/// 30 tonnes aboard, cruise set at 75 on a 75 road: the end of a 7.3 percent
/// pitch at 20 mph in sixth, then 5 percent all the way down. Returns the
/// speed, gear and retarder stage, one a second, over `seconds` of driving.
fn coquihalla_easing(seconds: usize, auto_jake: bool) -> (Vec<f64>, Vec<i32>, Vec<i32>) {
    let grades = [
        (0.0, START_MI + 0.05, -7.3),
        (START_MI + 0.05, BENCH_MILES, -5.0),
    ];
    let mut harness = cruising("Coquihalla Easing", 75.0, 75.0, &grades);
    harness.app.ctx.settings.descent_speed_control = "interactive".to_string();
    harness.app.ctx.settings.automatic_jake = auto_jake;
    harness.app.ctx.settings.time_scale = 10.0;
    harness.with_drive(move |d, _| {
        d.trip.time_scale = 10.0;
        d.auto_jake = auto_jake;
        d.truck_mut().cargo_kg = 27_215.0;
        d.truck_mut().velocity_mps = 20.0 * MPS_PER_MPH;
        d.truck_mut().transmission.gear = 6;
    });
    let mut speeds = Vec::new();
    let mut gears = Vec::new();
    let mut stages = Vec::new();
    for _ in 0..seconds {
        frames(&mut harness, 60, DT);
        speeds.push(harness.read_drive(|d| d.truck().speed_mph()));
        gears.push(harness.read_drive(|d| d.truck().transmission.gear));
        stages.push(harness.read_drive(|d| d.truck().engine_brake_stage));
    }
    (speeds, gears, stages)
}

/// The run up and the hold, with the retarder manager or cruise's own
/// retarder staging working the stalk.
fn check_easing(auto_jake: bool) {
    let (speeds, gears, stages) = coquihalla_easing(150, auto_jake);
    let trace =
        format!("auto jake {auto_jake}\nspeeds {speeds:.0?}\ngears {gears:?}\nstages {stages:?}");
    // It never sags toward a stop on the 5 percent...
    let slowest = min_of(&speeds);
    assert!(slowest >= 19.0, "slowed to {slowest:.1} mph:\n{trace}");
    // ...it takes taller gears and runs up to the hill's own number (65 for
    // this load and grade)...
    let fastest = speeds.iter().copied().fold(0.0, f64::max);
    assert!(fastest >= 62.0, "never reached the hill's number:\n{trace}");
    assert!(*gears.last().expect("gears") >= 9, "{trace}");
    // ...and holds it there without running over.
    assert!(fastest <= 68.0, "ran past the hill's number:\n{trace}");
    let settled = &speeds[speeds.len() - 30..];
    assert!(min_of(settled) >= 58.0, "did not hold the number:\n{trace}");
    // Once set at the number the retarder stays set: no stage hunting.
    let changes = stages.windows(2).filter(|w| w[0] != w[1]).count();
    assert!(changes <= 2, "retarder hunted:\n{trace}");
}

#[test]
fn test_descent_control_lets_the_truck_run_up_where_a_steep_pitch_eases() {
    check_easing(true);
}

#[test]
fn test_cruise_retarder_lets_the_truck_run_up_where_a_steep_pitch_eases() {
    check_easing(false);
}

/// The same truck already stopped on the 5 percent in first gear, with the
/// retarder at stage 2 and cruise still set, as the drive left it.
#[test]
fn test_a_truck_stopped_on_a_downgrade_with_cruise_set_rolls_again() {
    let grades = [(0.0, BENCH_MILES, -5.0)];
    let mut harness = cruising("Coquihalla Standstill", 75.0, 75.0, &grades);
    harness.app.ctx.settings.descent_speed_control = "interactive".to_string();
    harness.app.ctx.settings.automatic_jake = true;
    harness.with_drive(|d, _| {
        d.auto_jake = true;
        d.truck_mut().cargo_kg = 27_215.0;
        d.truck_mut().velocity_mps = 0.0;
        d.truck_mut().transmission.gear = 1;
        d.truck_mut().engine_brake_stage = 2;
    });
    let mut speeds = Vec::new();
    for _ in 0..30 {
        frames(&mut harness, 60, DT);
        speeds.push(harness.read_drive(|d| d.truck().speed_mph()));
    }
    let last = *speeds.last().expect("speeds");
    assert!(last > 10.0, "still stopped with cruise set: {speeds:.1?}");
}
