//! The wheel gestures that became rows of the touch binding table
//! (`bindings/touch/table.rs`): with the default layout each one says and
//! does what its fixed meaning did, a moved one runs its new command, and
//! the rules that were tied to a gesture follow the command.

use ff_core::sim::weather::WeatherKind;

use freight_fate::bindings::Action;
use freight_fate::playtest::harness::{PlaytestHarness, StartDelivery};
use freight_fate::states::base::{InputEvent, Key};
use freight_fate::states::driving::DrivingState;
use freight_fate::states::driving_menu_states::DrivingCommandsState;
use freight_fate::states::driving_pause_states::PauseMenuState;
use freight_fate::states::main_menu::InputPracticeState;
use freight_fate::touch::{Gesture, TouchInput};

const MPH_PER_MPS: f64 = 2.236_936_292_054_402;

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
    });
    harness.clear_speech();
    harness
}

fn rolling(harness: &mut PlaytestHarness, mph: f64) {
    harness.with_drive(|drive, _| {
        drive.trip.truck.start_engine();
        drive.trip.truck.parking_brake = false;
        drive.trip.truck.velocity_mps = mph / MPH_PER_MPS;
    });
    harness.clear_speech();
}

fn touch(harness: &mut PlaytestHarness, gesture: Gesture) {
    let mut input = TouchInput::new();
    for event in input.handle(gesture).events {
        harness.app.handle_event(&event);
    }
}

fn press(harness: &mut PlaytestHarness, key: Key) {
    harness.key(InputEvent::KeyDown {
        key,
        mods: Default::default(),
        text: match key {
            Key::Comma => Some(','),
            Key::Period => Some('.'),
            _ => None,
        },
        repeat: false,
    });
}

fn moved(harness: &mut PlaytestHarness, saved: &str) {
    harness.app.ctx.settings.touch_bindings = saved.to_string();
    harness.app.ctx.apply_bindings();
}

/// What a drive says after `key`, then after `gesture` on a twin drive.
/// The message log is filled the same way first, so review has lines.
fn key_then_gesture(name: &str, key: Key, gesture: Gesture) -> (Vec<String>, Vec<String>) {
    let run = |by_gesture: bool| {
        let mut harness = a_drive(name);
        rolling(&mut harness, 30.0);
        harness.app.ctx.say("First line.");
        harness.app.ctx.say("Second line.");
        harness.clear_speech();
        if by_gesture {
            touch(&mut harness, gesture);
        } else {
            // The way the gesture's key used to arrive: after a touch, so
            // hints and help are the touch ones.
            harness.app.ctx.controller.note_touch();
            harness.app.ctx.controller.touch_keys = true;
            press(&mut harness, key);
            harness.app.ctx.controller.touch_keys = false;
        }
        harness.transcript()
    };
    (run(false), run(true))
}

/// Each drive rolls its own ramp ends, so a signal line is compared up to
/// them.
fn ramp_cut(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .map(|l| l.split(" Ramp ends").next().unwrap_or_default().to_string())
        .collect()
}

#[test]
fn the_wheel_rows_say_what_their_keys_say() {
    for (key, gesture) in [
        (Key::F1, Gesture::TwoFingerSwipeUp),
        (Key::Comma, Gesture::TwoFingerSwipeLeft),
        (Key::Period, Gesture::TwoFingerSwipeRight),
        (Key::PageUp, Gesture::ThreeFingerSwipeLeft),
        (Key::PageDown, Gesture::ThreeFingerSwipeRight),
        (Key::LCtrl, Gesture::TwoFingerTap),
    ] {
        let (by_key, by_gesture) = key_then_gesture("Touch Rows Keys", key, gesture);
        assert_eq!(by_gesture, by_key, "{gesture:?} against {key:?}");
    }
}

#[test]
fn a_two_finger_tap_stops_the_event_voice_as_control_does() {
    let mut harness = a_drive("Touch Rows Stop Voice");
    touch(&mut harness, Gesture::TwoFingerTap);
    assert_eq!(
        harness.with_drive(|drive, _| drive.status_text.clone()),
        "Event voice stopped."
    );
}

#[test]
fn the_double_tap_with_nothing_asked_is_the_exit_key() {
    let (by_key, by_gesture) = key_then_gesture(
        "Touch Rows Double Tap",
        Action::TakeExit.default_chords()[0].key,
        Gesture::DoubleTap,
    );
    assert!(
        by_key.iter().any(|l| l.starts_with("Signal set")),
        "{by_key:?}"
    );
    assert_eq!(ramp_cut(&by_gesture), ramp_cut(&by_key));
}

#[test]
fn the_two_finger_flick_down_pauses_and_the_three_finger_tap_lists() {
    let mut harness = a_drive("Touch Rows Pause");
    touch(&mut harness, Gesture::TwoFingerSwipeDown);
    assert!(harness.state_is::<PauseMenuState>());
    drop(harness);

    let mut harness = a_drive("Touch Rows List");
    touch(&mut harness, Gesture::ThreeFingerTap);
    assert!(harness.state_is::<DrivingCommandsState>());
}

#[test]
fn a_flick_left_moved_to_fuel_reads_fuel_and_keeps_the_lane() {
    let mut expected = a_drive("Touch Rows Fuel Key");
    rolling(&mut expected, 55.0);
    press(&mut expected, Action::Fuel.default_chords()[0].key);
    let expected_lines = expected.transcript();
    drop(expected);
    let expected = expected_lines;

    let mut harness = a_drive("Touch Rows Fuel");
    rolling(&mut harness, 55.0);
    harness.with_drive(|drive, _| {
        drive.lane.lane_count = 2;
        drive.lane.lane = 0;
    });
    moved(&mut harness, "swipe_left=fuel");
    touch(&mut harness, Gesture::SwipeLeft);
    assert_eq!(harness.transcript(), expected);
    assert_eq!(
        harness.with_drive(|drive, _| drive.lane_change_target),
        None
    );
    // The gesture that took its old command changes the lane.
    moved(&mut harness, "swipe_left=fuel;tap=steer_left");
    touch(&mut harness, Gesture::Tap);
    assert_eq!(
        harness.with_drive(|drive, _| drive.lane_change_target),
        Some(1)
    );
}

#[test]
fn raise_the_cruise_target_on_a_tap_turns_cruise_on() {
    let mut harness = a_drive("Touch Rows Cruise Tap");
    rolling(&mut harness, 50.0);
    moved(&mut harness, "tap=cruise_up;swipe_down=fuel");
    let on = |h: &mut PlaytestHarness| {
        h.with_drive(|drive, _| drive.speed_authority_engaged() || drive.speed_control_armed)
    };
    assert!(!on(&mut harness));
    touch(&mut harness, Gesture::Tap);
    assert!(on(&mut harness), "{:?}", harness.transcript());
    drop(harness);

    // Lower the cruise target with cruise off does nothing, on any gesture.
    let mut harness = a_drive("Touch Rows Cruise Down");
    rolling(&mut harness, 50.0);
    moved(&mut harness, "tap=cruise_down");
    touch(&mut harness, Gesture::Tap);
    assert!(!on(&mut harness));
    assert!(
        harness.transcript().is_empty(),
        "{:?}",
        harness.transcript()
    );
}

#[test]
fn stop_the_engine_on_a_flick_waits_for_the_truck_to_stop() {
    let mut harness = a_drive("Touch Rows Engine");
    rolling(&mut harness, 30.0);
    moved(&mut harness, "three_finger_swipe_left=stop_engine");
    touch(&mut harness, Gesture::ThreeFingerSwipeLeft);
    assert!(harness.with_drive(|drive, _| drive.trip.truck.engine_on));
    assert!(
        harness.transcript().is_empty(),
        "{:?}",
        harness.transcript()
    );

    rolling(&mut harness, 0.0);
    touch(&mut harness, Gesture::ThreeFingerSwipeLeft);
    assert!(!harness.with_drive(|drive, _| drive.trip.truck.engine_on));
    // The engine turn now runs what it was given.
    moved(&mut harness, "two_finger_turn_right=speed");
    touch(&mut harness, Gesture::RotateRight);
    assert!(!harness.with_drive(|drive, _| drive.trip.truck.engine_on));
}

#[test]
fn a_moved_road_answer_runs_from_its_new_gesture() {
    let (by_key, _) = key_then_gesture(
        "Touch Rows Answer",
        Action::TakeExit.default_chords()[0].key,
        Gesture::DoubleTap,
    );
    let mut harness = a_drive("Touch Rows Answer");
    rolling(&mut harness, 30.0);
    harness.app.ctx.say("First line.");
    harness.app.ctx.say("Second line.");
    harness.clear_speech();
    moved(
        &mut harness,
        "double_tap=none;three_finger_swipe_up=answer_road",
    );
    touch(&mut harness, Gesture::DoubleTap);
    assert!(
        harness.transcript().is_empty(),
        "{:?}",
        harness.transcript()
    );
    touch(&mut harness, Gesture::ThreeFingerSwipeUp);
    assert_eq!(ramp_cut(&harness.transcript()), ramp_cut(&by_key));
    assert!(harness.state_is::<DrivingState>());
}

#[test]
fn a_moved_radio_station_command_tunes() {
    let (by_key, _) = key_then_gesture(
        "Touch Rows Tune",
        Key::PageDown,
        Gesture::ThreeFingerSwipeRight,
    );
    let mut harness = a_drive("Touch Rows Tune");
    rolling(&mut harness, 30.0);
    harness.app.ctx.say("First line.");
    harness.app.ctx.say("Second line.");
    harness.clear_speech();
    moved(&mut harness, "tap=radio_tune_next");
    touch(&mut harness, Gesture::Tap);
    assert_eq!(harness.transcript(), by_key);
}

#[test]
fn practice_names_a_moved_gesture_with_its_new_command() {
    let mut harness = a_drive("Touch Rows Practice");
    harness.app.push_state(InputPracticeState::gestures());
    harness.clear_speech();
    harness.app.dispatch_gesture(Gesture::RotateRight);
    assert_eq!(
        harness.transcript(),
        vec!["Two-finger turn right: start the engine."]
    );
    moved(
        &mut harness,
        "two_finger_turn_right=fuel;two_finger_swipe_up=none",
    );
    harness.clear_speech();
    harness.app.dispatch_gesture(Gesture::RotateRight);
    harness.app.dispatch_gesture(Gesture::TwoFingerSwipeUp);
    assert_eq!(
        harness.transcript(),
        vec![
            format!("Two-finger turn right: {}.", Action::Fuel.label()),
            "Two-finger flick up: Nothing.".to_string(),
        ]
    );
}
