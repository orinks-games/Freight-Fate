//! A vehicle stopped on the shoulder with no lane open beside the truck.
//!
//! Drive sweep for the thirteenth 2.0 alpha, I-55 at pacing 20: "Brake! A
//! vehicle stopped on the shoulder. No lane open. Cruise paused." and six
//! seconds later "Collision! Damage 14 percent. Cruise off." at 55, with the
//! collision line spoken twice. Automatic braking was off in that run, so
//! nothing braked; with it on, the truck slows to the move-over speed and
//! passes. Either way the collision is said once.

use ff_core::sim::traffic_manager::TrafficVehicle;
use freight_fate::playtest::harness::PlaytestHarness;

use crate::states_driving_debris_pass_called_off::on_the_bench;
use crate::transcript_cruise_support::*;

/// The right lane of two at `mph` on cruise, a car keeping pace in the left
/// lane beside the trailer, and the stopped vehicle staged.
fn boxed_in(time_scale: f64, braking: bool, mph: f64) -> PlaytestHarness {
    let mut harness = on_the_bench("Shoulder No Lane", time_scale);
    harness.app.ctx.settings.automatic_emergency_braking = braking;
    harness.with_drive(move |d, _| {
        d.truck_mut().velocity_mps = mph / MPH_PER_MPS;
        d.cruise_mph = Some(mph);
        let at = d.trip.position_mi - 0.005;
        d.trip.set_npc_vehicles(vec![TrafficVehicle::new(
            "bench:beside",
            at,
            mph,
            mph,
            0,
            "cruising",
            "car",
        )
        .with_lane(1)]);
        d.trip
            .stage_hazard("stopped vehicle")
            .expect("the stopped vehicle is in the catalog");
    });
    harness
}

/// Frames until the hazard has come and gone.
fn through_the_hazard(harness: &mut PlaytestHarness) {
    let mut armed = false;
    let mut elapsed = 0.0;
    while elapsed < 30.0 {
        frame(harness, DT);
        elapsed += DT;
        let live = harness.read_drive(|d| d.hazard_deadline.is_some());
        if armed && !live {
            // A little more, for anything queued behind the outcome.
            for _ in 0..(10.0 / DT) as usize {
                frame(harness, DT);
                harness.app.ctx.update_event_voice_report();
            }
            return;
        }
        armed |= live;
    }
    panic!("the hazard never resolved: {:#?}", spoken(harness));
}

fn brakes_and_passes(time_scale: f64, mph: f64) {
    let mut harness = boxed_in(time_scale, true, mph);
    through_the_hazard(&mut harness);
    let lines = spoken(&harness);
    assert!(
        said_any(
            &harness,
            "Brake! A vehicle stopped on the shoulder. No lane open."
        ),
        "{lines:#?}"
    );
    assert!(said_any(&harness, "Automatic braking."), "{lines:#?}");
    assert!(
        said_any(&harness, "Clear of the stopped vehicle."),
        "{lines:#?}"
    );
    assert!(!said_any(&harness, "Collision"), "{lines:#?}");
    assert_eq!(harness.read_drive(|d| d.trip.truck.damage_pct), 0.0);
}

#[test]
fn automatic_braking_passes_a_stopped_vehicle_with_no_lane_open() {
    brakes_and_passes(1.0, 55.0);
}

#[test]
fn automatic_braking_passes_a_stopped_vehicle_with_no_lane_open_at_pacing_twenty() {
    brakes_and_passes(20.0, 55.0);
    brakes_and_passes(20.0, 65.0);
}

#[test]
fn a_collision_that_damages_the_load_is_said_once() {
    // Braking off and nobody on the pedal: the sweep's own run.
    let mut harness = boxed_in(20.0, false, 55.0);
    through_the_hazard(&mut harness);
    let lines = spoken(&harness);
    let collisions: Vec<_> = lines.iter().filter(|l| l.contains("Collision!")).collect();
    assert_eq!(collisions.len(), 1, "{lines:#?}");
    let collision = lines.iter().position(|l| l.contains("Collision!"));
    let load = lines
        .iter()
        .position(|l| l.contains("The load has shifted hard"));
    assert!(
        matches!((collision, load), (Some(c), Some(l)) if c < l),
        "the load report follows the collision: {lines:#?}"
    );
}
