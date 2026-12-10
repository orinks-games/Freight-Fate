//! Under Relaxed no spoken hours line outside the logbook names on-duty
//! time, the work day, a window, weekly hours or a restart (Orinks,
//! 2026-12-09: "duty time ... seems to trip up a lot of people"). Relaxed
//! enforces neither, so each of those words tells the player nothing.
//!
//! The test walks the readout probe's cases: a set of clock states under
//! every rule set, read through every readout, the countdown and the
//! result lines the clock words.

use super::*;

const FORBIDDEN: [&str; 5] = ["duty", "work day", "window", "weekly", "restart"];

/// The probe's staged states, each a fresh clock under `rules`.
fn cases(rules: HosRules) -> Vec<(&'static str, HosClock)> {
    let clock = || {
        let mut c = HosClock::new();
        c.set_rules(rules);
        c
    };
    let mut out = Vec::new();
    out.push(("fresh", clock()));
    let mut c = clock();
    c.drive(300.0);
    out.push(("break near", c));
    let mut c = clock();
    c.drive(400.0);
    c.take_break(30.0);
    c.drive(200.0);
    out.push(("driving binds", c));
    let mut c = clock();
    c.drive(240.0);
    c.on_duty(16.0 * 60.0);
    c.drive(120.0);
    out.push(("long day", c));
    let mut c = clock();
    for _ in 0..7 {
        c.drive(9.0 * 60.0);
        c.on_duty(60.0);
        c.sleep();
    }
    c.drive(60.0);
    out.push(("long week", c));
    let mut c = clock();
    c.drive(11.0 * 60.0 + 30.0);
    out.push(("out of driving", c.clone()));
    c.safe_parking_grace = SafeParkingGrace::Active;
    out.push(("grace", c));
    let mut c = clock();
    c.drive(481.0);
    out.push(("break overdue", c));
    let mut c = clock();
    c.drive(300.0);
    c.sleeper_split_rest(480.0);
    out.push(("split", c));
    let mut c = clock();
    c.drive(300.0);
    c.waive_break();
    out.push(("cattle", c));
    out
}

fn said_lines(c: &mut HosClock, mode: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for stays in [true, false] {
        lines.push(c.summary_ahead(mode, stays));
        for terse in [false, true] {
            lines.push(c.clock_clause(mode, stays, terse));
            lines.push(c.break_summary(mode, stays, terse));
            lines.push(c.drive_time_summary(mode, stays, terse));
        }
    }
    for terse in [false, true] {
        lines.push(c.wheel_time_summary(mode, terse));
    }
    for eta in [15.0, 60.0, 600.0, 2000.0] {
        lines.push(c.arrival_note(mode, eta));
    }
    lines.extend(c.cycle_still_used_up_text(mode));
    let offer = c.restart_offer(mode);
    for place in [
        RestartPlace::Terminal,
        RestartPlace::Sleeper,
        RestartPlace::Lot,
        RestartPlace::Motel,
    ] {
        lines.extend(offer.label(place));
        lines.extend(offer.help(place));
    }
    lines.extend(c.split_pending_spoken().map(str::to_string));
    // The countdown and the violation, driving on from here.
    for _ in 0..200 {
        c.drive(5.0);
        lines.extend(c.check_warnings(mode).into_iter().map(|n| n.text));
    }
    lines
}

#[test]
fn relaxed_lines_never_name_duty_the_work_day_or_weekly_hours() {
    let rules = [
        HosRules::Us,
        HosRules::Alaska,
        HosRules::CanadaSouth60,
        HosRules::CanadaNorth60,
    ];
    let mut checked = 0;
    for rule in rules {
        for (name, mut clock) in cases(rule) {
            for line in said_lines(&mut clock, "relaxed") {
                let lower = line.to_lowercase();
                for word in FORBIDDEN {
                    assert!(
                        !lower.contains(word),
                        "{rule:?}, {name}: \"{line}\" says \"{word}\""
                    );
                }
                checked += 1;
            }
        }
    }
    for weekly in [false, true] {
        let line = hours_reset_text("relaxed", weekly).to_lowercase();
        assert!(FORBIDDEN.iter().all(|word| !line.contains(word)), "{line}");
    }
    assert!(!work_minutes_sentence("relaxed", 20.0).contains("duty"));
    assert!(checked > 900, "{checked} lines");
}

/// The same cases under the full rules do name them: the test would catch
/// nothing if the words were gone everywhere.
#[test]
fn realistic_lines_still_name_the_work_day_and_weekly_hours() {
    let all: Vec<String> = cases(HosRules::Us)
        .into_iter()
        .flat_map(|(_, mut c)| said_lines(&mut c, "realistic"))
        .collect();
    assert!(all.iter().any(|line| line.contains("work day")));
    assert!(all.iter().any(|line| line.contains("Weekly hours")));
}

/// What limits the driver next, by state: the one value every readout
/// words itself from.
#[test]
fn hours_state_table() {
    let rest = HoursOwed::Rest { hours: 10 };
    let left = |limit, left_min, owed| HoursLeft {
        limit,
        left_min,
        owed,
    };
    let mut fresh = HosClock::new();
    assert_eq!(fresh.hours_state("off", true), HoursState::NotEnforced);
    assert_eq!(
        fresh.hours_state("relaxed", true),
        HoursState::CanDrive {
            next: left(HoursLimit::Break, 480.0, HoursOwed::Break),
            after_break: Some(left(HoursLimit::Driving, 660.0, rest)),
        }
    );
    fresh.drive(400.0);
    fresh.take_break(30.0);
    fresh.drive(200.0);
    assert_eq!(
        fresh.hours_state("relaxed", true),
        HoursState::CanDrive {
            next: left(HoursLimit::Driving, 60.0, rest),
            after_break: None,
        }
    );
    let mut long_day = HosClock::new();
    long_day.on_duty(13.0 * 60.0);
    assert_eq!(
        long_day.hours_state("realistic", true),
        HoursState::CanDrive {
            next: left(HoursLimit::WorkDay, 60.0, rest),
            after_break: None,
        }
    );
    assert!(matches!(
        long_day.hours_state("relaxed", true),
        HoursState::CanDrive {
            next: HoursLeft {
                limit: HoursLimit::Break,
                ..
            },
            ..
        }
    ));
    let mut out = HosClock::new();
    out.drive(11.0 * 60.0 + 1.0);
    assert_eq!(
        out.hours_state("relaxed", true),
        HoursState::OutOfHours {
            limit: HoursLimit::Driving,
            owed: rest,
            grace: false,
            after_break: None,
        }
    );
    out.safe_parking_grace = SafeParkingGrace::Active;
    assert_eq!(
        out.hours_state("relaxed", true).status_text(),
        "hours=out_of_hours limit=driving owed=rest_10 grace=true"
    );
    let mut canada = HosClock::new();
    canada.set_rules(HosRules::CanadaSouth60);
    assert_eq!(
        canada.hours_state("relaxed", true),
        HoursState::CanDrive {
            next: left(
                HoursLimit::Driving,
                13.0 * 60.0,
                HoursOwed::Rest { hours: 8 }
            ),
            after_break: None,
        }
    );
    // Toward the US the nearer US limit binds, with the 10-hour rest.
    assert_eq!(
        canada.hours_state("relaxed", false),
        HoursState::CanDrive {
            next: left(HoursLimit::Break, 480.0, HoursOwed::Break),
            after_break: Some(left(HoursLimit::Driving, 660.0, rest)),
        }
    );
}
