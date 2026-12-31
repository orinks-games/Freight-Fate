//! Whose time a group of hazards runs on.
//!
//! Review drive of the 2026-12-29 beta, I-10 at pacing 20, no lane open: a
//! lane closure alone struck 13.5 seconds after its call. With tire debris
//! called half a second later it struck at 8.5 seconds, the tread's own
//! time, for 16 percent damage. Tread and animals ask for no stop, so they
//! must not set the time a real obstacle is answered in, whichever comes
//! first.

use ff_core::sim::traffic_manager::TrafficVehicle;
use freight_fate::playtest::harness::PlaytestHarness;

use crate::states_driving_debris_pass_called_off::on_the_bench;
use crate::transcript_cruise_support::*;

/// Half a second: long enough for a staged hazard to fire and be folded.
const FOLD_FRAMES: usize = 30;
const FOLD_S: f64 = FOLD_FRAMES as f64 * DT;

/// Right lane of two at 65, pacing 20, automatic braking off, and a car
/// beside the cab so nothing has a lane to go to.
fn boxed_in(name: &str) -> PlaytestHarness {
    let mut h = on_the_bench(name, 20.0);
    h.app.ctx.settings.automatic_emergency_braking = false;
    h.with_drive(|d, _| {
        let at = d.trip.position_mi - 0.005;
        d.trip.set_npc_vehicles(vec![TrafficVehicle::new(
            "bench:beside",
            at,
            65.0,
            65.0,
            0,
            "cruising",
            "car",
        )
        .with_lane(1)]);
    });
    h
}

/// Fire a catalog hazard and return the seconds the group has left.
fn call(h: &mut PlaytestHarness, hazard: &str) -> f64 {
    h.with_drive(|d, _| {
        d.trip.stage_hazard(hazard).expect("a catalog hazard");
    });
    frames(h, FOLD_FRAMES, DT);
    h.read_drive(|d| d.hazard_deadline)
        .unwrap_or_else(|| panic!("no hazard pending after {hazard}: {:#?}", spoken(h)))
}

fn run_for(h: &mut PlaytestHarness, seconds: f64) {
    frames(h, (seconds / DT).ceil() as usize, DT);
}

#[test]
fn tread_called_after_a_closure_leaves_the_closure_its_time() {
    let tread_alone = call(&mut boxed_in("Group Time Tread Alone"), "tire debris");
    let mut h = boxed_in("Group Time Tread Second");
    let closure = call(&mut h, "lane closure");
    assert!(said_any(&h, "A sudden lane closure."), "{:#?}", spoken(&h));
    assert!(
        tread_alone + 2.0 < closure,
        "the bench needs tread's time ({tread_alone:.1} s) well inside the closure's ({closure:.1} s)"
    );
    let group = call(&mut h, "tire debris");
    assert_eq!(h.read_drive(|d| d.hazard_names.len()), 2);
    assert!(
        approx_abs(group, closure - FOLD_S, 0.25),
        "the closure had {closure:.1} s, and {group:.1} s after tread folded in"
    );
    // Past the tread's own time nothing has struck, and the closure still
    // costs a truck that does nothing about it.
    run_for(&mut h, group - 1.0);
    assert!(!said_any(&h, "Collision!"), "{:#?}", spoken(&h));
    run_for(&mut h, 2.0);
    assert!(said_any(&h, "Collision!"), "{:#?}", spoken(&h));
}

#[test]
fn a_closure_called_after_tread_brings_its_own_time() {
    let alone = call(&mut boxed_in("Group Time Closure Alone"), "lane closure");
    let mut h = boxed_in("Group Time Tread First");
    let tread = call(&mut h, "tire debris");
    let group = call(&mut h, "lane closure");
    assert_eq!(h.read_drive(|d| d.hazard_names.len()), 2);
    assert!(
        group > tread,
        "tread had {tread:.1} s and the closure got {group:.1} s"
    );
    assert!(
        approx_abs(group, alone, 1.0),
        "a closure alone has {alone:.1} s, and after tread it got {group:.1} s"
    );
}

#[test]
fn a_deer_called_after_a_closure_leaves_the_closure_its_time() {
    let mut h = boxed_in("Group Time Deer Second");
    let closure = call(&mut h, "lane closure");
    let group = call(&mut h, "deer");
    assert_eq!(h.read_drive(|d| d.hazard_names.len()), 2);
    assert!(
        approx_abs(group, closure - FOLD_S, 0.25),
        "the closure had {closure:.1} s, and {group:.1} s after the deer folded in"
    );
}

#[test]
fn two_real_obstacles_still_run_on_the_shorter_time() {
    let mut h = boxed_in("Group Time Two Real");
    let ladder = call(&mut h, "ladder");
    let group = call(&mut h, "lane closure");
    assert_eq!(h.read_drive(|d| d.hazard_names.len()), 2);
    assert!(
        group <= ladder - FOLD_S + 0.25,
        "the ladder had {ladder:.1} s and the pair got {group:.1} s"
    );
}
