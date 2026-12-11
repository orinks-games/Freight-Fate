//! "Low traction limits descent control." once a slick stretch, not once a
//! grade (alpha 14 sweep, 2026-12-11: on one icy road it came back with
//! every downgrade, about every 40 seconds).
//!
//! A stretch ends only after the road has had grip again for
//! `CHAIN_OFF_BARE_MI`, the bare road the chain cue already takes; see
//! `ff_core::sim::slick_stretch` for the transition table.

use ff_core::sim::slick_stretch::CHAIN_OFF_BARE_MI;
use ff_core::sim::weather::WeatherKind;
use freight_fate::playtest::harness::PlaytestHarness;

use crate::transcript_cruise_support::*;

const TRACTION_LINE: &str = "Low traction limits descent control.";

/// What the road is between two miles of the plan: its grade in percent,
/// and whether it is icy.
#[derive(Clone, Copy)]
struct Piece {
    miles: f64,
    grade_pct: f64,
    icy: bool,
}

const fn piece(miles: f64, grade_pct: f64, icy: bool) -> Piece {
    Piece {
        miles,
        grade_pct,
        icy,
    }
}

/// Cruise at 30 down a road built from `plan`, from `START_MI`, under the
/// weather each piece names; how many times the traction line was said, and
/// the transcript.
fn drive(name: &str, plan: &[Piece]) -> (usize, Vec<String>) {
    let mut grades = vec![(0.0, START_MI, 0.0)];
    let mut weather = Vec::new();
    let mut at = START_MI;
    for p in plan {
        grades.push((at, at + p.miles - 1e-9, p.grade_pct));
        weather.push((at + p.miles, p.icy));
        at += p.miles;
    }
    let end = at;
    grades.push((end, BENCH_MILES, 0.0));
    let mut harness: PlaytestHarness = cruising(name, 30.0, 45.0, &grades);
    harness.app.ctx.settings.driving_speech = "standard".to_string();
    harness.app.ctx.settings.descent_speed_control = "realistic".to_string();
    harness.clear_speech();
    let mut frames_left = 60 * 60 * 20;
    loop {
        let pos = harness.read_drive(|d| d.trip.position_mi);
        if pos >= end {
            break;
        }
        frames_left -= 1;
        assert!(frames_left > 0, "{name}: stuck at mile {pos:.2}");
        let icy = weather
            .iter()
            .find(|(until, _)| pos < *until)
            .is_some_and(|(_, icy)| *icy);
        let kind = if icy {
            WeatherKind::Ice
        } else {
            WeatherKind::Clear
        };
        harness.with_drive(move |d, _| {
            d.trip.weather.forced = Some(kind);
            d.weather_mut().current = kind;
        });
        frame(&mut harness, DT);
    }
    let lines = spoken(&harness);
    let said = lines.iter().filter(|l| l.contains(TRACTION_LINE)).count();
    (said, lines)
}

#[test]
fn one_icy_road_is_told_once_across_its_grades() {
    // Slick grade, level ice, slick grade, a longer level, slick grade: the
    // road never had grip, so one line. Before, one a grade.
    let (said, lines) = drive(
        "Slick Once",
        &[
            piece(0.8, -5.0, true),
            piece(0.3, 0.0, true),
            piece(0.8, -5.0, true),
            piece(CHAIN_OFF_BARE_MI + 0.3, 0.0, true),
            piece(0.8, -5.0, true),
        ],
    );
    assert_eq!(said, 1, "{lines:#?}");
}

#[test]
fn grip_for_the_bare_road_distance_ends_the_stretch() {
    // Slick, a short dry patch, slick: one stretch, one line.
    let (said, lines) = drive(
        "Slick Patch",
        &[
            piece(0.8, -5.0, true),
            piece(CHAIN_OFF_BARE_MI - 0.2, 0.0, false),
            piece(0.8, -5.0, true),
        ],
    );
    assert_eq!(said, 1, "{lines:#?}");
    // Slick, dry for the bare-road distance, slick: two stretches, two lines.
    let (said, lines) = drive(
        "Slick Twice",
        &[
            piece(0.8, -5.0, true),
            piece(CHAIN_OFF_BARE_MI + 0.2, 0.0, false),
            piece(0.8, -5.0, true),
        ],
    );
    assert_eq!(said, 2, "{lines:#?}");
}

#[test]
fn the_status_names_the_stretch() {
    let mut harness = cruising("Slick Status", 30.0, 45.0, &[(0.0, BENCH_MILES, -5.0)]);
    harness.with_drive(|d, _| {
        d.trip.weather.forced = Some(WeatherKind::Ice);
        d.weather_mut().current = WeatherKind::Ice;
    });
    frames(&mut harness, 60 * 5, DT);
    assert_eq!(
        harness.read_drive(|d| d.slick_stretch.label()),
        "slick_told"
    );
}
