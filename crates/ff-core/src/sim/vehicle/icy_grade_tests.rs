//! A loaded truck stopped on an icy upgrade (2.0 release gate, 2026-12-11):
//! where the tires can climb it, the assists' capped throttle climbs it
//! slowly; where they cannot, the truck stands still on its grade and
//! reports `ClimbState::CannotClimb`, and chains climb it.

use super::*;

const DT: f64 = 1.0 / 60.0;
const ICE: f64 = 0.15;

/// The default rig at its legal gross (80,000 lb), stopped, engine running.
fn loaded_on(grip: f64, grade: f64, mode: DrivingPhysicsMode) -> TruckState {
    let mut t = TruckState::default();
    t.transmission.automatic = true;
    t.start_engine();
    t.set_air_ready(false);
    t.physics_mode = mode;
    t.cargo_kg = t.gross_weight_margin_with_cargo_kg(0.0);
    t.grip = grip;
    t.surface = "ice".to_string();
    t.grade = grade;
    t
}

/// An assist holding all the throttle it may for `seconds`; the top speed.
fn assisted_pull(t: &mut TruckState, seconds: f64) -> f64 {
    let mut top = 0.0f64;
    let mut lowest_v = 0.0f64;
    for _ in 0..((seconds / DT) as usize) {
        t.throttle = t.assist_throttle_cap();
        t.auto_shift();
        t.update(DT);
        top = top.max(t.speed_mph());
        lowest_v = lowest_v.min(t.velocity_mps);
    }
    assert!(lowest_v >= 0.0, "the truck slid back down the grade");
    top
}

const MODES: [DrivingPhysicsMode; 2] = [DrivingPhysicsMode::Chill, DrivingPhysicsMode::Realistic];

#[test]
fn a_loaded_truck_stopped_on_four_percent_glaze_climbs_it_slowly() {
    // The game's ice holds a loaded rig on 4.0 percent with a hair to spare
    // (16,740 N of reach against 16,542 N of pull), so it climbs, at a walk.
    for mode in MODES {
        let mut t = loaded_on(ICE, 0.04, mode);
        let event = t.climb_event();
        assert!(event.reach_n > event.pull_n, "{mode:?}");
        let top = assisted_pull(&mut t, 120.0);
        assert!(
            top > 0.5,
            "{mode:?}: reached only {top:.2} mph in two minutes"
        );
        assert_eq!(t.climb_state, ClimbState::Able, "{mode:?}");
        assert!(
            !t.drive_wheels_spinning(),
            "{mode:?}: an assist spun the wheels"
        );
    }
}

#[test]
fn a_loaded_truck_stopped_on_steeper_glaze_cannot_climb_and_stays_put() {
    for mode in MODES {
        let mut t = loaded_on(ICE, 0.045, mode);
        let event = t.climb_event();
        assert!(
            event.reach_n < event.pull_n,
            "{mode:?}: reach {:.0} N against pull {:.0} N",
            event.reach_n,
            event.pull_n
        );
        let top = assisted_pull(&mut t, 60.0);
        assert!(top < CLIMB_STALLED, "{mode:?}: moved to {top:.2} mph");
        assert_eq!(t.climb_state, ClimbState::CannotClimb, "{mode:?}");
        assert!(
            !t.drive_wheels_spinning(),
            "{mode:?}: an assist spun the wheels"
        );
    }
}

#[test]
fn chains_climb_the_same_grade() {
    for mode in MODES {
        let mut t = loaded_on(ICE, 0.045, mode);
        assisted_pull(&mut t, 2.0);
        assert!(t.cannot_climb(), "{mode:?}");
        t.chains_on = true;
        let top = assisted_pull(&mut t, 30.0);
        assert!(
            top > 5.0,
            "{mode:?}: chained truck reached only {top:.1} mph"
        );
        assert_eq!(t.climb_state, ClimbState::Able, "{mode:?}");
    }
}

#[test]
fn a_gentler_icy_grade_is_climbed_slowly_by_the_assists() {
    for mode in MODES {
        let mut t = loaded_on(ICE, 0.02, mode);
        let top = assisted_pull(&mut t, 60.0);
        assert!(top > 5.0, "{mode:?}: reached only {top:.1} mph in a minute");
        assert_eq!(t.climb_state, ClimbState::Able, "{mode:?}");
        assert!(!t.drive_wheels_spinning(), "{mode:?}");
    }
}

#[test]
fn a_dry_or_wet_grade_never_reads_as_too_icy() {
    for grip in [1.0, 0.80, 0.62] {
        for grade in [0.04, 0.07] {
            let mut t = loaded_on(grip, grade, DrivingPhysicsMode::Realistic);
            t.surface = "wet".to_string();
            t.throttle = 0.0;
            t.update(DT);
            assert_eq!(t.climb_state, ClimbState::Able, "grip {grip} grade {grade}");
        }
    }
}

const CLIMB_STALLED: f64 = climb::CLIMB_STALLED_MPH;
