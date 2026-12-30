//! When the crossing's sounds may carry its warning, and when the call is
//! spoken (design rule, 2026-12-30: silence is never the default).

use ff_core::sim::trains::route::{Horn, Warning};
use ff_core::sim::trains::staged::staged_rail;

use crate::playtest::breaker::{Rig, RigOptions, DT};

const CALL: &str = "Train at the crossing.";

struct Case {
    speech: &'static str,
    audible: bool,
    trains_volume: f64,
    master_volume: f64,
    passive_unsounded: bool,
}

const QUIET_AUDIBLE: Case = Case {
    speech: "quiet",
    audible: true,
    trains_volume: 0.65,
    master_volume: 1.0,
    passive_unsounded: false,
};

/// A gated crossing a mile up, a train due, the truck at 45: how many times
/// the call is said by the time the truck is past it.
fn calls(case: &Case) -> usize {
    let mut rig = Rig::new(RigOptions::default());
    rig.app.ctx.settings.driving_speech = case.speech.to_string();
    rig.app.ctx.settings.trains_volume = case.trains_volume;
    rig.app.ctx.settings.master_volume = case.master_volume;
    let at = rig.drive.trip.position_mi + 1.0;
    let mut rail = staged_rail("rail_crossing", at, Warning::Gates).expect("a staged crossing");
    if case.passive_unsounded {
        rail.crossings[0].warning = Warning::Passive;
        rail.crossings[0].horn = Horn::QuietZone;
    }
    rig.drive.trip.set_route_rail(rail);
    rig.drive.trip.trains.sim.force_draw = true;
    rig.prepare(45.0, None);
    rig.drive.train_sounds_audible = case.audible;
    rig.step(
        (120.0 / DT) as usize,
        DT,
        Some(&move |rig: &Rig| rig.drive.trip.position_mi > at + 0.05),
    );
    rig.said(CALL)
}

#[test]
fn with_no_word_from_the_sounds_every_level_hears_the_call() {
    for speech in ["quiet", "urgent_only"] {
        let case = Case {
            speech,
            audible: false,
            ..QUIET_AUDIBLE
        };
        assert_eq!(calls(&case), 1, "{speech}");
    }
}

#[test]
fn audible_sounds_at_a_gated_crossing_carry_the_warning() {
    for speech in ["quiet", "urgent_only"] {
        let case = Case {
            speech,
            ..QUIET_AUDIBLE
        };
        assert_eq!(calls(&case), 0, "{speech}");
    }
}

#[test]
fn audible_sounds_with_no_way_to_be_heard_still_get_the_call() {
    let cases = [
        (
            "Trains volume at zero",
            Case {
                trains_volume: 0.0,
                ..QUIET_AUDIBLE
            },
        ),
        (
            "master volume at zero",
            Case {
                master_volume: 0.0,
                ..QUIET_AUDIBLE
            },
        ),
        (
            "a passive crossing in a quiet zone",
            Case {
                passive_unsounded: true,
                ..QUIET_AUDIBLE
            },
        ),
    ];
    for (what, case) in cases {
        assert_eq!(calls(&case), 1, "{what}");
    }
}

#[test]
fn every_drive_starts_with_the_sounds_unheard() {
    let mut rig = Rig::new(RigOptions::default());
    assert!(!rig.drive.train_sounds_audible, "a new drive");
    rig.drive.train_sounds_audible = true;
    rig.drive.reset_trains();
    assert!(!rig.drive.train_sounds_audible, "a resumed or staged drive");
}

/// Urgent only, the driver holds the throttle through the active signal: the
/// citation is said once, and nothing tells the cab to clear a crossing it
/// ran (reviewer's drive on 0106b439, where the clear line cut the citation
/// and the pacer said it twice).
#[test]
fn running_the_signal_in_urgent_only_cites_once() {
    let mut rig = Rig::new(RigOptions::default());
    rig.app.ctx.settings.driving_speech = "urgent_only".to_string();
    let at = rig.drive.trip.position_mi + 1.0;
    let rail = staged_rail("rail_crossing", at, Warning::Gates).expect("a staged crossing");
    rig.drive.trip.set_route_rail(rail);
    rig.drive.trip.trains.sim.force_draw = true;
    rig.prepare(30.0, None);
    rig.hold(crate::states::base::Key::Up);
    rig.step(
        (120.0 / DT) as usize,
        DT,
        Some(&move |rig: &Rig| rig.drive.trip.position_mi > at + 0.3),
    );
    // Let the pacer drain.
    rig.release(crate::states::base::Key::Up);
    rig.step((15.0 / DT) as usize, DT, None);
    assert_eq!(rig.said(CALL), 1, "{:?}", rig.transcript());
    assert_eq!(
        rig.said("run a railroad crossing signal"),
        1,
        "{:?}",
        rig.transcript()
    );
    assert_eq!(rig.said("Clear the crossing."), 0, "{:?}", rig.transcript());
}

/// All assists with no speed control armed: the assist stops the truck for
/// the crossing and lets go of the brake when it clears, and the pedal is
/// the driver's, as after a red light's green. It used to crawl the truck to
/// walking pace, hand back and let it creep to a stop (reviewer's drive).
#[test]
fn with_no_cruise_the_truck_waits_for_the_pedal_after_the_crossing() {
    let mut rig = Rig::new(RigOptions::default());
    rig.app.ctx.settings.lane_keeping = "full".to_string();
    rig.app.ctx.settings.destination_approach_assist = true;
    let at = rig.drive.trip.position_mi + 1.0;
    let rail = staged_rail("rail_crossing", at, Warning::Gates).expect("a staged crossing");
    rig.drive.trip.set_route_rail(rail);
    rig.drive.trip.trains.sim.force_draw = true;
    rig.prepare(45.0, None);
    rig.drive.speed_control_armed = false;
    rig.step(
        (120.0 / DT) as usize,
        DT,
        Some(&|rig: &Rig| rig.drive.trip.rail_holding()),
    );
    assert!(
        rig.drive.trip.rail_holding(),
        "the crossing never held the truck"
    );
    rig.step(
        (180.0 / DT) as usize,
        DT,
        Some(&|rig: &Rig| !rig.drive.trip.rail_holding()),
    );
    assert!(
        !rig.drive.trip.rail_holding(),
        "the crossing never let the truck go"
    );
    let mut fastest = 0.0f64;
    for _ in 0..(30.0 / DT) as usize {
        rig.step(1, DT, None);
        fastest = fastest.max(rig.drive.trip.truck.speed_mph());
    }
    assert!(
        fastest < 0.5,
        "the truck crept to {fastest:.1} mph with nobody driving"
    );
    assert!(
        !rig.drive.rail_pull_away,
        "the pull-away is still holding the pedal"
    );
    assert!(
        rig.drive.trip.truck.brake < 0.05,
        "the assist kept the brake on"
    );
}

/// Run the signal, be cited, and be hit by the train while the citation is
/// still being spoken: what the voice receives, at one speech level.
fn run_cited_and_hit(speech: &str) -> Rig {
    let mut rig = Rig::new(RigOptions::default());
    rig.app.ctx.settings.driving_speech = speech.to_string();
    let at = rig.drive.trip.position_mi + 1.0;
    let rail = staged_rail("rail_crossing", at, Warning::Gates).expect("a staged crossing");
    rig.drive.trip.set_route_rail(rail);
    rig.drive.trip.trains.sim.force_draw = true;
    rig.prepare(30.0, None);
    rig.hold(crate::states::base::Key::Up);
    rig.step(
        (120.0 / DT) as usize,
        DT,
        Some(&move |rig: &Rig| rig.drive.trip.position_mi > at + 0.3),
    );
    rig.release(crate::states::base::Key::Up);
    rig.step((15.0 / DT) as usize, DT, None);
    rig
}

/// The citation and the hit each reach the voice once. (The load's
/// condition after the hit is not pinned here: a later line's backlog flush
/// hands it back, which is the shared pacer's ruling, not a train line's.)
#[test]
fn a_hit_during_the_citation_says_each_line_once() {
    for speech in ["standard", "quiet", "urgent_only"] {
        let rig = run_cited_and_hit(speech);
        let t = rig.transcript();
        assert_eq!(rig.said("crossing signal"), 1, "{speech}: {t:?}");
        assert_eq!(rig.said("The train hit the truck."), 1, "{speech}: {t:?}");
    }
}
