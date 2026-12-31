//! The lines at a state, province or country line are said once: a status
//! readout, the customs booth or a police stop that cuts one does not bring
//! it back in full after (cross-border drives, 2026-11-23: the crossing call
//! and the hours rules were each heard twice).

use ff_core::speech_pacing::SpeechCategory;
use freight_fate::app::SayEvent;
use freight_fate::playtest::harness::{PlaytestHarness, RouteSetup};
use freight_fate::speech::EventPriority;
use freight_fate::states::driving_updates::after_crossing::AfterCrossing;

const HOURS_LINE: &str =
    "Canadian hours rules: 13 hours of driving and 14 on duty in a 16-hour work day.";
const CUTTER: &str = "Lights behind you. Signal and stop on the shoulder.";

#[test]
fn a_repeat_crossing_keeps_the_old_history_and_the_new_readout() {
    use ff_core::achievements::{add_unique_stat, list_stat};
    use ff_core::sim::trip_models::{TripEvent, TripEventData, TripEventKind};
    use ff_core::speech_text::SpokenMessage;

    let mut harness = PlaytestHarness::new();
    harness.start_route(
        "indianapolis_in_us",
        "nashville_tn_us",
        RouteSetup::seeded(2202).cities(&["indianapolis_in_us", "nashville_tn_us"]),
    );
    harness.with_drive(|drive, ctx| {
        let cue = drive
            .trip
            .navigation_cues
            .iter()
            .find(|cue| cue.key.ends_with(":Kentucky"))
            .unwrap()
            .clone();
        let old = "Crossing into Kentucky near Indiana-Kentucky line on I-65.";
        let spoken = "Crossing into Kentucky on I-65.";
        assert_eq!(cue.near_text, spoken);
        // The welcome sign reads the name between these two delimiters.
        assert_eq!(
            cue.text,
            "crossing from Indiana into Kentucky near Indiana-Kentucky line on I-65"
        );
        drive.trip.position_mi = cue.at_mi - 0.1;
        for imperial in [true, false] {
            let line = drive.trip.next_navigation_context(imperial);
            assert!(line.ends_with(spoken), "{line}");
        }
        add_unique_stat(ctx.profile.as_mut().unwrap(), "states_crossed", old);
        let event = TripEvent {
            kind: TripEventKind::StateCrossing,
            message: SpokenMessage::new(spoken),
            data: TripEventData {
                cue: Some(cue),
                ..TripEventData::default()
            },
        };
        drive.handle_trip_event(ctx, &event);
        assert_eq!(
            list_stat(ctx.profile.as_mut().unwrap(), "states_crossed"),
            vec![old]
        );
    });
}

fn a_drive() -> PlaytestHarness {
    let mut harness = PlaytestHarness::new();
    harness.start_route(
        "whitehorse_yt_ca",
        "tok_ak_us",
        RouteSetup::seeded(2202).cities(&[
            "whitehorse_yt_ca",
            "haines_junction_yt_ca",
            "tok_ak_us",
        ]),
    );
    harness.with_drive(|drive, _| {
        drive.tutorial = None;
        drive.departure_checked = true;
    });
    harness.clear_speech();
    harness
}

/// Speak `line` through `say`, cut it a moment in with an interrupting
/// line, and let a few seconds pass. Returns how often the line was heard
/// and how often it was handed back.
fn cut_a_moment_in(
    harness: &mut PlaytestHarness,
    say: impl FnOnce(&mut PlaytestHarness),
) -> (usize, usize) {
    say(harness);
    harness.advance_clock(0.3);
    harness.with_drive(|_, ctx| {
        ctx.say_event_with(
            CUTTER,
            SayEvent::new()
                .priority(EventPriority::Critical)
                .category(SpeechCategory::Safety),
        );
    });
    for _ in 0..600 {
        harness.advance_clock(1.0 / 60.0);
        harness.with_drive(|drive, ctx| drive.update_after_crossing(ctx, 1.0 / 60.0));
    }
    let heard = harness
        .app
        .event_calls()
        .iter()
        .filter(|(text, _)| text == HOURS_LINE)
        .count();
    (heard, harness.app.ctx.handed_back_count("hours rules"))
}

#[test]
fn a_cut_hours_rules_line_is_said_once() {
    let mut harness = a_drive();
    let (heard, handed_back) = cut_a_moment_in(&mut harness, |harness| {
        harness.with_drive(|drive, ctx| {
            drive.queue_after_crossing(
                AfterCrossing::HoursRules,
                HOURS_LINE,
                Some(SpeechCategory::Navigation),
            );
            drive.update_after_crossing(ctx, 0.0);
        });
    });
    assert_eq!(heard, 1, "{:?}", harness.app.event_calls());
    assert_eq!(handed_back, 0);
}

/// The same line said any other way is handed back when cut: what the test
/// above pins is the crossing lines' own rule, not a cut that never landed.
#[test]
fn the_same_line_outside_the_crossing_queue_is_handed_back() {
    let mut harness = a_drive();
    let (heard, handed_back) = cut_a_moment_in(&mut harness, |harness| {
        harness.with_drive(|_, ctx| {
            ctx.say_event_with(
                HOURS_LINE,
                SayEvent::queued()
                    .priority(EventPriority::Important)
                    .category(SpeechCategory::Navigation),
            );
        });
    });
    assert_eq!(handed_back, 1, "{:?}", harness.app.event_calls());
    assert_eq!(heard, 2);
}

const WELCOME: &str = "Crossing into Washington near the Pacific Highway border crossing. \
Welcome to Washington, the Evergreen State, home of the Cascade Range, the Olympic \
Peninsula and the apple orchards of the Wenatchee valley.";
const CLOCK_LINE: &str = "The clock moves back one hour. It is now 6:04 AM.";
const UNITS_LINE: &str = "Miles and miles per hour from here.";

/// The voice reports whether it is speaking, and the per-frame release runs.
fn voice(harness: &mut PlaytestHarness, speaking: bool) {
    harness.app.speech_mut().set_voice_speaking(Some(speaking));
    harness.app.ctx.update_event_voice_report();
}

/// A voice that reads the welcome line `reading_s` seconds, longer than the
/// game expects, while the crossing queue runs each frame. Returns every
/// road line said, with whether it interrupted.
fn a_long_welcome(reading_s: f64) -> (PlaytestHarness, Vec<(String, bool)>) {
    let mut harness = a_drive();
    harness.app.ctx.settings.sapi_events = true;
    voice(&mut harness, false);
    harness.with_drive(|drive, ctx| {
        drive.queue_crossing_call(WELCOME, Some(SpeechCategory::Navigation), None);
        drive.queue_after_crossing(
            AfterCrossing::TimeZone,
            CLOCK_LINE,
            Some(SpeechCategory::Navigation),
        );
        drive.queue_after_crossing(
            AfterCrossing::Units,
            UNITS_LINE,
            Some(SpeechCategory::Navigation),
        );
        drive.update_after_crossing(ctx, 0.0);
    });
    let dt = 1.0 / 60.0;
    let mut t = 0.0;
    while t < reading_s + 20.0 {
        harness.advance_clock(dt);
        t += dt;
        voice(&mut harness, t < reading_s);
        harness.with_drive(|drive, ctx| drive.update_after_crossing(ctx, dt));
    }
    let calls = harness.app.event_calls();
    (harness, calls)
}

/// The welcome line at a state line can run longer than the game expects.
/// The clock line waited behind it at chatter's priority and was dropped
/// after three seconds (Blaine playtest, 2026-12-11). Every line at the
/// crossing is Important now: the clock and units lines wait out the
/// welcome, in order, and neither cuts it.
#[test]
fn the_clock_and_units_lines_wait_out_a_long_welcome_line() {
    let (harness, calls) = a_long_welcome(14.0);
    let order: Vec<&str> = calls
        .iter()
        .map(|(text, _)| text.as_str())
        .filter(|text| [WELCOME, CLOCK_LINE, UNITS_LINE].contains(text))
        .collect();
    assert_eq!(order, vec![WELCOME, CLOCK_LINE, UNITS_LINE], "{calls:?}");
    assert!(
        calls.iter().all(|(_, interrupt)| !interrupt),
        "a crossing line cut the voice: {calls:?}"
    );
    assert_eq!(harness.app.ctx.held_event_count(), 0);
    for kind in [AfterCrossing::TimeZone, AfterCrossing::Units] {
        assert_eq!(kind.priority(), Some(EventPriority::Important));
    }
}

/// A hazard call raised while the clock line waits goes first and is not
/// cut; the clock line follows it.
#[test]
fn a_hazard_call_goes_ahead_of_a_waiting_clock_line() {
    const HAZARD: &str = "Brake! Debris in your lane.";
    let mut harness = a_drive();
    harness.app.ctx.settings.sapi_events = true;
    voice(&mut harness, false);
    harness.with_drive(|drive, ctx| {
        drive.queue_crossing_call(WELCOME, Some(SpeechCategory::Navigation), None);
        drive.queue_after_crossing(
            AfterCrossing::TimeZone,
            CLOCK_LINE,
            Some(SpeechCategory::Navigation),
        );
        drive.update_after_crossing(ctx, 0.0);
    });
    let dt = 1.0 / 60.0;
    let mut t = 0.0;
    let mut hazard_said = false;
    while t < 30.0 {
        harness.advance_clock(dt);
        t += dt;
        voice(&mut harness, t < 12.0 || (hazard_said && t < 15.0));
        if !hazard_said && t > 9.0 {
            hazard_said = true;
            harness.app.ctx.say_event_with(
                HAZARD,
                SayEvent::queued()
                    .priority(EventPriority::Critical)
                    .category(SpeechCategory::Safety),
            );
        }
        harness.with_drive(|drive, ctx| drive.update_after_crossing(ctx, dt));
    }
    let calls = harness.app.event_calls();
    let order: Vec<&str> = calls
        .iter()
        .map(|(text, _)| text.as_str())
        .filter(|text| [WELCOME, CLOCK_LINE, HAZARD].contains(text))
        .collect();
    assert_eq!(order.first(), Some(&WELCOME), "{calls:?}");
    let hazard_at = order.iter().position(|text| *text == HAZARD);
    let clock_at = order.iter().position(|text| *text == CLOCK_LINE);
    assert!(hazard_at.is_some() && clock_at.is_some(), "{calls:?}");
    assert!(
        calls
            .iter()
            .filter(|(text, _)| text == CLOCK_LINE)
            .all(|(_, interrupt)| !interrupt),
        "{calls:?}"
    );
}
