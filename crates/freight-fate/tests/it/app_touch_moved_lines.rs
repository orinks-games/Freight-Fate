//! Spoken lines at the wheel name the gesture the player chose: the road's
//! answer, gas and brake, the engine turn, the lane flicks, and How to
//! play (`bindings/touch/words.rs`).

use ff_core::sim::weather::WeatherKind;

use freight_fate::app::testing::TestApp;
use freight_fate::bindings::{Action, TouchCommand};
use freight_fate::playtest::harness::{PlaytestHarness, StartDelivery};
use freight_fate::states::main_menu::{controls_help_page, help_page, help_pages};
use freight_fate::touch::Gesture;

fn a_drive(name: &str) -> PlaytestHarness {
    let mut harness = PlaytestHarness::new();
    harness.start_delivery(StartDelivery::named(name));
    harness.with_drive(|drive, _| {
        drive.tutorial = None;
        drive.departure_checked = true;
        drive.trip.hazard_check_mi = 1e9;
        drive.trip.inspection_check_mi = 1e9;
        drive.trip.traffic_manager.rolling_bubble = false;
        drive.trip.set_npc_vehicles(Vec::new());
        drive.trip.traffic_pressures.clear();
        drive.trip.weather.current = WeatherKind::Clear;
        drive.trip.set_patrols(Vec::new());
        drive.trip.posts.clear();
    });
    // Touch hints: the screen was touched last.
    harness.app.dispatch_gesture(Gesture::KeyboardDisconnected);
    harness.app.dispatch_gesture(Gesture::Tap);
    harness.clear_speech();
    harness
}

/// The road's answer moved to the three-finger flick up.
fn road_answer_moved(harness: &mut PlaytestHarness) {
    let b = &mut harness.app.ctx.bindings;
    b.set_touch_command(Gesture::DoubleTap, TouchCommand::Nothing);
    b.set_touch_command(Gesture::ThreeFingerSwipeUp, TouchCommand::AnswerRoad);
}

fn said(harness: &PlaytestHarness) -> String {
    harness.transcript().join("\n")
}

#[test]
fn the_exit_hint_follows_the_road_answer() {
    let mut harness = a_drive("Moved Exit Hint");
    road_answer_moved(&mut harness);
    harness.with_drive(|drive, ctx| drive.refresh_exit_hint(ctx));
    let hint = harness.read_drive(|drive| drive.trip.exit_hint.clone());
    assert_eq!(
        ff_core::speech_text::signal_for_the_exit_sentence(&hint),
        "Flick up with three fingers to signal for the exit."
    );
    // No gesture answers the road: no hint, and no command list detour,
    // though the three-finger tap still opens the list.
    harness
        .app
        .ctx
        .bindings
        .set_touch_command(Gesture::ThreeFingerSwipeUp, TouchCommand::Nothing);
    harness.with_drive(|drive, ctx| drive.refresh_exit_hint(ctx));
    assert_eq!(harness.read_drive(|drive| drive.trip.exit_hint.clone()), "");
}

#[test]
fn the_pull_over_line_names_the_moved_road_answer() {
    let mut harness = a_drive("Moved Pull Over");
    road_answer_moved(&mut harness);
    harness.with_drive(|drive, ctx| {
        drive.trip.truck.velocity_mps = 75.0 / 2.236_936_292_054_402;
        drive.begin_pull_over(ctx, 55.0);
    });
    let text = said(&harness);
    assert!(
        text.contains("Flick up with three fingers to signal, then stop on the shoulder."),
        "{text}"
    );
    assert!(!text.contains("Double tap"), "{text}");
}

#[test]
fn the_pull_over_line_keeps_double_tap_by_default() {
    let mut harness = a_drive("Default Pull Over");
    harness.with_drive(|drive, ctx| {
        drive.trip.truck.velocity_mps = 75.0 / 2.236_936_292_054_402;
        drive.begin_pull_over(ctx, 55.0);
    });
    let text = said(&harness);
    assert!(
        text.contains("Double tap to signal, then stop on the shoulder."),
        "{text}"
    );
}

#[test]
fn gas_and_brake_swapped_name_the_swipe_down_for_gas() {
    let mut harness = a_drive("Swapped Pedals");
    harness
        .app
        .ctx
        .bindings
        .set_touch_command(Gesture::HoldUpperBegan, TouchCommand::Action(Action::Brake));
    let line = harness.with_drive(|drive, ctx| {
        drive.trip.truck.parking_brake = true;
        drive.air_start_instruction(ctx)
    });
    assert!(
        line.contains("swipe down and hold to release the parking brake and drive."),
        "{line}"
    );
    let tail = harness.with_drive(|drive, ctx| drive.parking_brake_hint_tail(ctx));
    assert_eq!(
        tail,
        "At air ready, swipe down and hold to release the parking brake and drive."
    );
}

#[test]
fn the_engine_line_follows_the_engine_turn() {
    let mut harness = a_drive("Moved Engine");
    let b = &mut harness.app.ctx.bindings;
    b.set_touch_command(Gesture::RotateRight, TouchCommand::Nothing);
    b.set_touch_command(Gesture::ThreeFingerSwipeDown, TouchCommand::StartEngine);
    let line = harness.with_drive(|drive, ctx| {
        drive.trip.truck.engine_on = false;
        drive.engine_entry_instruction(ctx)
    });
    assert_eq!(line, "Flick down with three fingers to start the engine.");
}

#[test]
fn the_gate_brake_line_follows_the_emergency_brake() {
    let mut harness = a_drive("Moved Gate Brake");
    harness.with_drive(|drive, ctx| drive.say_gate_brake_line(ctx, true));
    assert!(
        said(&harness).contains("Swipe down deep to set the parking brake and check in."),
        "{}",
        said(&harness)
    );
    harness.clear_speech();
    harness.app.ctx.bindings.set_touch_command(
        Gesture::HornHoldBegan,
        TouchCommand::Action(Action::EmergencyBrake),
    );
    harness
        .app
        .ctx
        .bindings
        .set_touch_command(Gesture::DeepSwipeDownBegan, TouchCommand::Nothing);
    harness.with_drive(|drive, ctx| drive.say_gate_brake_line(ctx, true));
    assert!(
        said(&harness).contains("Hold two fingers to set the parking brake and check in."),
        "{}",
        said(&harness)
    );
}

#[test]
fn full_lane_keeping_names_the_moved_lane_gestures() {
    let mut harness = a_drive("Moved Lane Flicks");
    harness.app.ctx.settings.lane_keeping = "full".to_string();
    let b = &mut harness.app.ctx.bindings;
    b.set_touch_command(Gesture::SwipeLeft, TouchCommand::Nothing);
    b.set_touch_command(Gesture::SwipeRight, TouchCommand::Nothing);
    b.set_touch_command(
        Gesture::TwoFingerTap,
        TouchCommand::Action(Action::SteerLeft),
    );
    b.set_touch_command(Gesture::MagicTap, TouchCommand::Action(Action::SteerRight));
    harness.app.dispatch_gesture(Gesture::HoldLeftBegan);
    harness.app.dispatch_gesture(Gesture::HoldEnded);
    let text = said(&harness);
    assert!(
        text.contains(
            "Lane keeping is on full. Tap with two fingers to change lanes left, or double tap \
             with two fingers to change lanes right."
        ),
        "{text}"
    );
}

/// Plays this test's thread as a phone until dropped.
struct Phone;

impl Phone {
    fn on(app: &mut TestApp) -> Self {
        freight_fate::device::force_phone(true);
        app.ctx.controller.restart_input(true);
        Phone
    }
}

impl Drop for Phone {
    fn drop(&mut self) {
        freight_fate::device::force_phone(false);
    }
}

#[test]
fn how_to_play_follows_a_moved_layout() {
    let mut app = TestApp::new();
    let _phone = Phone::on(&mut app);
    let before = help_pages(&app.ctx);
    app.ctx
        .bindings
        .set_touch_command(Gesture::DoubleTap, TouchCommand::Nothing);
    app.ctx
        .bindings
        .set_touch_command(Gesture::ThreeFingerSwipeUp, TouchCommand::AnswerRoad);
    let (_, lines) = help_page(&app.ctx, controls_help_page());
    let text = lines.join("\n");
    assert!(
        text.contains(
            "Flick up with three fingers to signal for an announced exit or cancel the signal."
        ),
        "{text}"
    );
    app.ctx.bindings.reset_touch();
    assert_eq!(help_pages(&app.ctx), before, "the reset reads as before");
}
