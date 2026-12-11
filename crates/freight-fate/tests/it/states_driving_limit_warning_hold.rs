//! The advance limit warning outlasts a long callout.
//!
//! With a voice that reports whether it is speaking, a road line waits for
//! it to fall quiet, and a route line that waited eight seconds was dropped.
//! Westbound out of St. John's, "Speed limit drops to 70 in 5 kilometers."
//! waited behind the Whitbourne fuel station callout and was lost, and the
//! sign said nothing either, because the warning had marked the 70 as
//! announced (real-speech playtest, 2026-12-11). The warning is kept now
//! and said once the voice is free, late past the sign if need be.

use ff_core::sim::trip_models::{TripEvent, TripEventData, TripEventKind};
use ff_core::speech_text::SpokenMessage;

use freight_fate::app::SayEvent;
use freight_fate::playtest::harness::{PlaytestHarness, StartDelivery};
use freight_fate::speech::EventPriority;

const CALLOUT: &str = "Truck fuel station: Whitbourne Ultramar at exit 28 in 8 kilometers. \
                       Limited truck parking. Fuel. Press X to signal for the exit.";
const WARNING: &str = "Speed limit drops to 70 in 5 kilometers.";

/// A drive with the long callout already being spoken by a voice that
/// reports, and the warning raised behind it with the sign `sign_in_mi`
/// ahead.
fn a_callout_then_the_warning(name: &str, sign_in_mi: f64) -> PlaytestHarness {
    let mut harness = PlaytestHarness::new();
    harness.start_delivery(StartDelivery::named(name));
    harness.app.ctx.settings.sapi_events = true;
    harness.with_drive(|drive, _| drive.tutorial = None);
    harness.clear_speech();
    harness.app.ctx.say_event_with(
        CALLOUT,
        SayEvent::queued().priority(EventPriority::Important),
    );
    voice(&mut harness, true);
    let event = TripEvent {
        kind: TripEventKind::GpsCue,
        message: SpokenMessage::new(WARNING),
        data: TripEventData {
            limit_change: Some(true),
            ahead_mi: Some(sign_in_mi),
            ..Default::default()
        },
    };
    harness.with_drive(move |drive, ctx| drive.handle_trip_event(ctx, &event));
    voice(&mut harness, true);
    harness
}

/// The voice reports, and the per-frame release runs.
fn voice(harness: &mut PlaytestHarness, speaking: bool) {
    harness.app.speech_mut().set_voice_speaking(Some(speaking));
    harness.app.ctx.update_event_voice_report();
}

/// Let `seconds` pass with the voice talking the whole time.
fn talk_for(harness: &mut PlaytestHarness, seconds: f64) {
    for _ in 0..(seconds / 0.5) as usize {
        harness.advance_clock(0.5);
        voice(harness, true);
    }
}

fn calls(harness: &PlaytestHarness) -> Vec<String> {
    harness
        .app
        .event_calls()
        .into_iter()
        .map(|(text, _)| text)
        .collect()
}

#[test]
fn the_warning_waits_out_a_long_callout_and_is_said_once() {
    let mut harness = a_callout_then_the_warning("Limit Warning Waits", 3.1);
    assert_eq!(
        harness.app.ctx.held_event_count(),
        1,
        "held behind the callout"
    );
    // Longer than the eight seconds a held route line used to get.
    talk_for(&mut harness, 12.0);
    harness.advance_clock(0.5);
    voice(&mut harness, false);
    let said = calls(&harness);
    assert_eq!(said, vec![CALLOUT.to_string(), WARNING.to_string()]);
    assert!(
        harness
            .app
            .event_calls()
            .iter()
            .all(|(_, interrupt)| !interrupt),
        "nothing is cut: {said:?}"
    );
    assert_eq!(harness.app.ctx.handed_back_count(""), 0);
    assert_eq!(harness.app.ctx.held_event_count(), 0);
}

#[test]
fn a_warning_still_waiting_at_the_sign_is_said_late_once() {
    // A moment past the sign, "in a quarter mile" still tells a driver
    // without cruise to slow; silence tells them nothing.
    let mut harness = a_callout_then_the_warning("Limit Warning Late", 0.3);
    talk_for(&mut harness, 2.0);
    harness.with_drive(|drive, _| {
        drive.trip.position_mi += 0.4;
        drive.refresh_live_facts();
    });
    talk_for(&mut harness, 1.0);
    harness.advance_clock(0.5);
    voice(&mut harness, false);
    assert_eq!(
        calls(&harness),
        vec![CALLOUT.to_string(), WARNING.to_string()]
    );
    assert_eq!(harness.app.ctx.handed_back_count(""), 0);
    assert_eq!(harness.app.ctx.held_event_count(), 0);
}
