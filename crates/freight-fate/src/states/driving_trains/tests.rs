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
    // The real hook refreshes this value every frame. Supply the scenario's
    // output status for each speech decision, including a simulated live
    // device in tests whose headless audio would otherwise report silence.
    for _ in 0..(120.0 / DT) as usize {
        rig.drive.train_sounds_audible = case.audible;
        rig.step(1, DT, None);
        if rig.drive.trip.position_mi > at + 0.05 {
            break;
        }
    }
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

const CITED: &str = "crossing signal";
const HIT: &str = "The train hit the truck.";
const LOAD: &str = "badly damaged";

/// A truck that runs the signal and is hit by the train is not cited: the
/// hit is the consequence. The hit line is heard whole at the moment of the
/// hit, and the load's condition after it (reviewer's seed, where the
/// citation, the hit and the load line used to pile up and repeat).
#[test]
fn a_truck_hit_after_running_the_signal_is_not_cited() {
    use super::heard_tests::{hit_rig, replay};
    for speech in ["standard", "quiet", "urgent_only"] {
        let (rig, voice) = replay(hit_rig(speech), 60.0, None);
        let t = voice.summary();
        assert_eq!(rig.said(CALL), 1, "{speech}: {t:?}");
        assert_eq!(rig.said(CITED), 0, "{speech}: {t:?}");
        assert_eq!(rig.said(HIT), 1, "{speech}: {t:?}");
        assert!(voice.heard_once(HIT), "{speech}: {t:?}");
        assert!(voice.heard_once(LOAD), "{speech}: {t:?}");
        assert_eq!(rig.said("Clear the crossing."), 0, "{speech}: {t:?}");
    }
}

/// A truck that runs the signal and clears the crossing unhit is cited once,
/// after it clears.
#[test]
fn a_truck_that_runs_the_signal_and_clears_is_cited_once() {
    use super::heard_tests::{clear_rig, replay};
    for speech in ["standard", "quiet", "urgent_only"] {
        let (rig, voice) = replay(clear_rig(speech), 60.0, None);
        let t = voice.summary();
        assert_eq!(rig.said(CALL), 1, "{speech}: {t:?}");
        assert_eq!(rig.said(CITED), 1, "{speech}: {t:?}");
        assert!(voice.heard_once(CITED), "{speech}: {t:?}");
        assert_eq!(rig.said(HIT), 0, "{speech}: {t:?}");
    }
}

/// The guard: a fourth line arriving the moment the train line is out.
/// The hit is heard whole in the hit case. In the clear case the citation is
/// delivered once and never purged unheard. A flush by the lines behind it
/// may still cut its tail, which the speech layer allows for any line of its
/// priority; on this road the rig's own "Speed limit raised to 55." follows
/// the fourth line and does.
#[test]
fn a_flush_never_loses_the_train_lines() {
    use super::heard_tests::{clear_rig, hit_rig, replay, Heard};
    for speech in ["standard", "quiet", "urgent_only"] {
        let (_, voice) = replay(hit_rig(speech), 60.0, Some(HIT));
        assert!(voice.heard_once(HIT), "{speech} hit: {:?}", voice.summary());
        let (_, voice) = replay(clear_rig(speech), 60.0, Some(CITED));
        let cited = voice.of(CITED);
        assert_eq!(cited.len(), 1, "{speech} clear: {:?}", voice.summary());
        assert_ne!(
            cited[0],
            Heard::Purged,
            "{speech} clear: {:?}",
            voice.summary()
        );
    }
}
