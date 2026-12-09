//! Cruise reaches a lower posted limit a few real seconds before its sign,
//! at every pacing, and never over it.
//!
//! The window used to be the slowdown at the compression the truck started
//! at plus a quarter mile of road, so at standard pacing the truck sat at
//! La Crosse's 25 for forty seconds of open 65 before the sign (agent drive
//! on US-183, 2026-12-09). The bench and the whole matrix are in
//! `cruise_ease_bench`; these pin a few of its rows.

use ff_core::sim::weather::WeatherKind;

use crate::cruise_ease_bench::{measure, EaseCase};

/// Real seconds on the number before the sign: a few, never none.
const EARLY_MIN_S: f64 = 4.0;
const EARLY_MAX_S: f64 = 12.0;
/// How far over the hold speed a sign may be passed: the closing trim lets
/// go a mile an hour over and the road takes the rest.
const OVER_MAX_MPH: f64 = 0.5;

fn assert_on_time(case: EaseCase) {
    let outcome = measure(&case);
    let row = outcome.row(&case);
    for sign in &outcome.signs {
        assert!(sign.over_mph <= OVER_MAX_MPH, "{row}");
    }
    assert!(!outcome.overspeed_warned && !outcome.over_limit_accrued, "{row}");
}

#[test]
fn a_dry_level_drop_is_on_its_number_a_few_seconds_early_at_every_pacing() {
    for pacing in [1.0, 10.0, 20.0] {
        let case = EaseCase::new(pacing, 65.0, 45.0);
        let outcome = measure(&case);
        let row = outcome.row(&case);
        let sign = &outcome.signs[0];
        assert!(
            (EARLY_MIN_S..=EARLY_MAX_S).contains(&sign.early_s),
            "{row}"
        );
        assert!(sign.over_mph <= OVER_MAX_MPH, "{row}");
        // Told before it eases: the pacenote comes first or with it.
        let warned = outcome.warning_lead_mi.expect("the drop was announced");
        assert!(warned >= outcome.ease_lead_mi - 0.01, "{row}");
    }
}

#[test]
fn rain_does_not_carry_the_truck_over_the_number() {
    for pacing in [1.0, 10.0, 20.0] {
        assert_on_time(EaseCase {
            weather: WeatherKind::Rain,
            ..EaseCase::new(pacing, 55.0, 35.0)
        });
    }
}

#[test]
fn a_downgrade_does_not_carry_the_truck_over_the_number() {
    for pacing in [1.0, 10.0, 20.0] {
        assert_on_time(EaseCase {
            grade_pct: -5.0,
            ..EaseCase::new(pacing, 65.0, 35.0)
        });
    }
}

#[test]
fn a_stair_of_two_postings_is_one_easing_line() {
    // La Crosse's shape at full pace: 30, then 20 under a mile on.
    let case = EaseCase {
        stair: Some((0.85, 20.0)),
        ..EaseCase::new(20.0, 65.0, 30.0)
    };
    let outcome = measure(&case);
    let row = outcome.row(&case);
    let lines: Vec<&str> = outcome
        .easing_lines
        .iter()
        .map(|(_, line)| line.as_str())
        .collect();
    assert_eq!(lines, ["Cruise easing to 25."], "{row}");
    for sign in &outcome.signs {
        assert!(sign.over_mph <= OVER_MAX_MPH, "{row}");
    }
}

#[test]
fn the_hold_keeps_a_drop_once_cruise_has_eased_for_it() {
    // The window is priced from the truck's speed and shrinks as it slows;
    // the hold must keep the cap on all the way to the sign.
    for pacing in [1.0, 10.0, 20.0] {
        let case = EaseCase::new(pacing, 70.0, 35.0);
        let outcome = measure(&case);
        let row = outcome.row(&case);
        assert!(
            outcome.max_held_after_ease_mph <= 40.0 + 0.01,
            "held {:.1}: {row}",
            outcome.max_held_after_ease_mph
        );
    }
}
