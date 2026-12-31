//! Trains at a railroad crossing, played badly on purpose: floor it at a
//! closing gate, and stop on the tracks. The railway is hand-made
//! (`ff_core::sim::trains::staged`), a mile up the rig's road.

use std::cell::Cell;
use std::rc::Rc;

use ff_core::sim::trains::route::Warning;
use ff_core::sim::trains::scene::MAX_SOURCES;
use ff_core::sim::trains::schedule::Plan;
use ff_core::sim::trains::signal::CrossingSignal;
use ff_core::sim::trains::staged::staged_rail;
use ff_core::sim::trains::train::Consist;

use crate::playtest::breaker::{outcome, Outcome, Rig, RigOptions, DT};
use crate::states::base::Key;

const CALL: &str = "Train at the crossing.";
const HIT: &str = "The train hit the truck.";
const CLEAR: &str = "Train coming. Clear the crossing.";

/// A rig with a gated crossing `ahead_mi` up the road.
fn crossing_rig(ahead_mi: f64) -> (Rig, f64) {
    let mut rig = Rig::new(RigOptions::default());
    let at = rig.drive.trip.position_mi + ahead_mi;
    let rail = staged_rail("rail_crossing", at, Warning::Gates).expect("a staged crossing");
    rig.drive.trip.set_route_rail(rail);
    (rig, at)
}

/// Hold the floor from 30 mph into a crossing whose train was drawn as the
/// truck came within reach. Whatever the truck does, the hold must end once
/// the truck is across, the clock must come back, and the call is said at
/// most once. A truck told to stop is never told to clear the crossing it
/// ran.
pub fn floor_it_at_a_closing_gate() -> Outcome {
    let name = "floor_it_at_a_closing_gate";
    let (mut rig, at) = crossing_rig(1.0);
    rig.drive.trip.trains.sim.force_draw = true;
    let mut findings = Vec::new();
    rig.prepare(30.0, None);
    rig.hold(Key::Up);
    let most_sources = Rc::new(Cell::new(0usize));
    let seen = Rc::clone(&most_sources);
    let target = at + 0.3;
    rig.step(
        6000,
        DT,
        Some(&move |rig: &Rig| {
            let n = rig.drive.trip.train_scene().sources.len();
            seen.set(seen.get().max(n));
            rig.drive.trip.position_mi >= target
        }),
    );
    rig.release(Key::Up);
    if rig.drive.trip.position_mi < target {
        findings.push(format!(
            "the truck never got across: it stopped at mile {:.3}, the crossing is at {at:.3}",
            rig.drive.trip.position_mi
        ));
    }
    if rig.drive.trip.rail_holding() {
        findings.push("the crossing still holds a truck that is past it".to_string());
    }
    if rig.drive.trip.real_time_override() == Some("railroad crossing") {
        findings.push("the clock is still pinned real past the crossing".to_string());
    }
    if rig.said(CALL) > 1 {
        findings.push(format!("the call was said {} times", rig.said(CALL)));
    }
    if most_sources.get() > MAX_SOURCES {
        findings.push(format!(
            "the scene held {} sources, over the limit of {MAX_SOURCES}",
            most_sources.get()
        ));
    }
    if rig.said(HIT) > 1 {
        findings.push("one collision was announced more than once".to_string());
    }
    if rig.said(CALL) > 0 && rig.said(CLEAR) > 0 {
        findings.push("a truck that ran the call was told to clear the crossing".to_string());
    }
    outcome(
        name,
        &rig,
        findings,
        "the hold ended across the crossing and the clock came back",
    )
}

/// Stop with the trailer on the tracks and put a train on the crossing.
/// The cab is told to clear it, no hit comes sooner than twenty seconds
/// after the signal, and the hit is spoken once and damages the truck once.
pub fn stop_on_the_tracks() -> Outcome {
    let name = "stop_on_the_tracks";
    let (mut rig, at) = crossing_rig(1.0);
    let mut findings = Vec::new();
    rig.prepare(0.0, None);
    // 20 feet past the crossing: the cab is over, the trailer is on it.
    rig.drive.trip.position_mi = at + 20.0 / 5_280.0;
    rig.drive.trip.place_trains();
    rig.run_frames(10);
    let damage_before = rig.drive.trip.truck.damage_pct;
    let plan = Plan {
        consist: Consist::Unit,
        speed_mph: 40.0,
        length_ft: 3_000.0,
        arrive_s: 6.0,
        clear_s: 6.0 + 3_000.0 / (40.0 * 5_280.0 / 3_600.0),
        wait_s: 30.0,
    };
    rig.drive
        .trip
        .trains
        .sim
        .place_crossing_train(0, plan, true, 1.0);
    rig.drive
        .trip
        .trains
        .sim
        .force_signal(0, CrossingSignal::Warning);
    // The train is due in six seconds; the warning holds it to twenty.
    rig.step((19.0 / DT) as usize, DT, None);
    if rig.said(HIT) > 0 {
        findings.push("the train hit sooner than twenty seconds after its signal".to_string());
    }
    rig.step((11.0 / DT) as usize, DT, None);
    if rig.said(CLEAR) != 1 {
        findings.push(format!(
            "\"{CLEAR}\" was spoken {} times, not once",
            rig.said(CLEAR)
        ));
    }
    let hits = rig.said(HIT);
    if hits != 1 {
        findings.push(format!("the hit was spoken {hits} times, not once"));
    }
    let damage = rig.drive.trip.truck.damage_pct;
    if damage <= damage_before {
        findings.push(format!(
            "the train hit and the damage stayed at {damage_before:.0} percent"
        ));
    }
    let after_hit = damage;
    rig.step((60.0 / DT) as usize, DT, None);
    if rig.said(HIT) > hits {
        findings.push("the same train hit the truck a second time".to_string());
    }
    if rig.drive.trip.truck.damage_pct > after_hit + 0.01 {
        findings.push("damage kept rising after the one hit".to_string());
    }
    outcome(
        name,
        &rig,
        findings,
        "told to clear, then one hit after the warning, spoken once",
    )
}
