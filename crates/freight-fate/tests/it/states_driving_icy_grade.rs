//! A loaded truck stopped on ice (2.0 release gate, icy ramp drives
//! 2026-12-11): on a grade the drive wheels cannot climb, the game says why
//! once, at every speech level, and the truck stays where it stopped; on
//! level ice, a tap gets it rolling and armed speed control takes it on.

use ff_core::sim::vehicle::ClimbState;
use ff_core::sim::weather::WeatherKind;
use freight_fate::playtest::harness::PlaytestHarness;
use freight_fate::states::base::Key;

use crate::transcript_cruise_support::*;

const CLIMB_LINE: &str = "Too icy to climb this grade.";
const SPIN_LINE: &str = "Drive wheels spinning. Ease off the throttle.";

fn count(harness: &PlaytestHarness, line: &str) -> usize {
    spoken(harness)
        .iter()
        .filter(|said| said.contains(line))
        .count()
}

/// The rig at its legal gross, stopped on glaze on a grade of `grade_pct`.
fn stopped_on_ice(name: &str, grade_pct: f64, speech: &str) -> PlaytestHarness {
    let mut harness = bench_drive(name, 45.0, grade_pct);
    harness.app.ctx.settings.driving_speech = speech.to_string();
    release_keys(&mut harness);
    press(&mut harness, Key::E, None);
    harness.with_drive(|d, _| {
        d.trip.weather.forced = Some(WeatherKind::Ice);
        d.weather_mut().current = WeatherKind::Ice;
        let legal = d.truck().gross_weight_margin_with_cargo_kg(0.0);
        let t = d.truck_mut();
        t.cargo_kg = legal;
        t.velocity_mps = 0.0;
        t.throttle = 0.0;
        t.parking_brake = false;
        d.speed_control_armed = true;
    });
    harness
}

#[test]
fn a_stopped_truck_on_glaze_too_steep_to_climb_is_told_why_once_at_every_level() {
    for speech in ["standard", "quiet", "urgent_only"] {
        let mut harness = stopped_on_ice(&format!("Icy Grade {speech}"), 4.5, speech);
        frames(&mut harness, 60 * 5, DT);
        assert_eq!(
            harness.read_drive(|d| d.truck().climb_state),
            ClimbState::CannotClimb,
            "{speech}"
        );
        assert_eq!(
            count(&harness, CLIMB_LINE),
            1,
            "{speech}: {:?}",
            spoken(&harness)
        );
        // The driver floors it anyway: no "ease off" line, no second climb
        // line, and the truck neither climbs nor slides back.
        let mut lowest = 0.0f64;
        let mut highest = 0.0f64;
        for _ in 0..3 {
            hold(&mut harness, &[Key::Up]);
            for _ in 0..(60 * 3) {
                frame(&mut harness, DT);
                let v = harness.read_drive(|d| d.truck().velocity_mps);
                lowest = lowest.min(v);
                highest = highest.max(v);
            }
            release_keys(&mut harness);
            frames(&mut harness, 60 * 2, DT);
        }
        assert!(lowest >= 0.0, "{speech}: slid back at {lowest:.2} m/s");
        assert!(highest < 0.5, "{speech}: moved at {highest:.2} m/s");
        assert_eq!(
            count(&harness, SPIN_LINE),
            0,
            "{speech}: {:?}",
            spoken(&harness)
        );
        assert_eq!(
            count(&harness, CLIMB_LINE),
            1,
            "{speech}: {:?}",
            spoken(&harness)
        );
    }
}

#[test]
fn chains_lift_the_verdict_and_a_tap_climbs_the_grade() {
    let mut harness = stopped_on_ice("Icy Grade Chains", 4.5, "standard");
    frames(&mut harness, 60 * 3, DT);
    assert!(harness.read_drive(|d| d.truck().cannot_climb()));
    harness.with_drive(|d, _| d.truck_mut().chains_on = true);
    hold(&mut harness, &[Key::Up]);
    frames(&mut harness, 60 * 3, DT);
    release_keys(&mut harness);
    frames(&mut harness, 60 * 20, DT);
    let mph = harness.read_drive(|d| d.truck().speed_mph());
    assert!(mph > 5.0, "{mph:.1} mph\n{}", spoken(&harness).join("\n"));
    assert_eq!(
        harness.read_drive(|d| d.truck().climb_state),
        ClimbState::Able
    );
}

#[test]
fn on_level_ice_a_tap_gets_the_truck_rolling_and_speed_control_takes_it_on() {
    let mut harness = stopped_on_ice("Icy Yard Tap", 0.0, "standard");
    frames(&mut harness, 30, DT);
    hold(&mut harness, &[Key::Up]);
    frames(&mut harness, 60 * 3, DT);
    release_keys(&mut harness);
    frames(&mut harness, 60 * 40, DT);
    let mph = harness.read_drive(|d| d.truck().speed_mph());
    assert!(
        mph > 5.0,
        "{mph:.1} mph forty seconds after the tap\n{}",
        spoken(&harness).join("\n")
    );
    assert!(harness.read_drive(|d| d.keeper_mph.is_some() || d.cruise_mph.is_some()));
    assert_eq!(count(&harness, CLIMB_LINE), 0);
}
