//! Touch holds at the wheel run what the touch bindings put on them
//! (`states/driving_controls/touch.rs`, `ff_core::touch_holds`): a held
//! control stays pressed until the lift, a one-time command runs once, and
//! the rules gas and the emergency brake bring by touch go with the
//! control. Settings keeps Accelerate and Brake on a hold.

use ff_core::app_lifecycle::AppEvent;
use ff_core::sim::weather::WeatherKind;

use freight_fate::bindings::{Action, TouchCommand};
use freight_fate::playtest::harness::{PlaytestHarness, StartDelivery};
use freight_fate::states::base::{InputEvent, Key};
use freight_fate::states::main_menu::{
    DrivingGesturesState, GestureGroupState, TouchCommandPickerState, TouchGesturesState,
};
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

fn touch(harness: &mut PlaytestHarness, input: &mut TouchInput, gesture: Gesture) {
    for event in input.handle(gesture).events {
        harness.app.handle_event(&event);
    }
}

fn put(harness: &mut PlaytestHarness, gesture: Gesture, command: TouchCommand) {
    harness.app.ctx.bindings.set_touch_command(gesture, command);
}

fn held(harness: &PlaytestHarness, action: Action) -> bool {
    harness.app.ctx.control_held(action)
}

fn run(action: Action) -> TouchCommand {
    TouchCommand::Action(action)
}

#[test]
fn with_gas_and_brake_swapped_a_swipe_down_drives_and_releases_the_parking_brake() {
    let mut harness = a_drive("Touch Swapped Pedals");
    put(
        &mut harness,
        Gesture::HoldLowerBegan,
        run(Action::Accelerate),
    );
    assert_eq!(
        harness
            .app
            .ctx
            .bindings
            .touch_command(Gesture::HoldUpperBegan),
        Some(run(Action::Brake))
    );
    rolling(&mut harness, 0.0);
    harness.with_drive(|drive, _| {
        drive.trip.truck.set_air_pressure_psi(120.0);
        drive.trip.truck.parking_brake = true;
    });
    let mut input = TouchInput::new();
    touch(&mut harness, &mut input, Gesture::HoldLowerBegan);
    assert!(held(&harness, Action::Accelerate));
    assert!(!held(&harness, Action::Brake));
    assert!(!harness.with_drive(|drive, _| drive.trip.truck.parking_brake));
    touch(&mut harness, &mut input, Gesture::HoldEnded);
    assert!(!held(&harness, Action::Accelerate));

    touch(&mut harness, &mut input, Gesture::HoldUpperBegan);
    assert!(held(&harness, Action::Brake));
    assert!(!held(&harness, Action::Accelerate));
    touch(&mut harness, &mut input, Gesture::HoldEnded);
    assert_eq!(harness.app.ctx.touch_holds.describe(), "none");
}

#[test]
fn nothing_on_the_deep_swipe_keeps_the_brake_on() {
    let mut harness = a_drive("Touch Deep Nothing");
    put(
        &mut harness,
        Gesture::DeepSwipeDownBegan,
        TouchCommand::Nothing,
    );
    rolling(&mut harness, 40.0);
    let mut input = TouchInput::new();
    touch(&mut harness, &mut input, Gesture::HoldLowerBegan);
    touch(&mut harness, &mut input, Gesture::DeepSwipeDownBegan);
    assert!(held(&harness, Action::Brake));
    assert!(!held(&harness, Action::EmergencyBrake));
    assert!(
        harness.transcript().is_empty(),
        "{:?}",
        harness.transcript()
    );
    touch(&mut harness, &mut input, Gesture::HoldEnded);
    assert!(!held(&harness, Action::Brake));
}

#[test]
fn a_one_time_command_on_a_hold_runs_once_and_the_lift_does_nothing() {
    let expected = {
        let mut by_key = a_drive("Touch Hold Once Key");
        by_key.key(InputEvent::key(Action::Fuel.default_chords()[0].key));
        by_key.transcript()
    };
    let mut harness = a_drive("Touch Hold Once");
    put(&mut harness, Gesture::HornHoldBegan, run(Action::Fuel));
    let mut input = TouchInput::new();
    touch(&mut harness, &mut input, Gesture::HornHoldBegan);
    assert_eq!(harness.transcript(), expected);
    assert!(!harness.with_drive(|drive, _| drive.trip.truck.horn_on));
    harness.clear_speech();
    touch(&mut harness, &mut input, Gesture::HoldEnded);
    assert!(
        harness.transcript().is_empty(),
        "{:?}",
        harness.transcript()
    );
    assert_eq!(harness.app.ctx.touch_holds.describe(), "none");
}

#[test]
fn a_one_time_command_on_the_deep_swipe_lets_the_brake_go_and_runs() {
    let mut harness = a_drive("Touch Deep Once");
    put(
        &mut harness,
        Gesture::DeepSwipeDownBegan,
        run(Action::Speed),
    );
    rolling(&mut harness, 40.0);
    let mut input = TouchInput::new();
    touch(&mut harness, &mut input, Gesture::HoldLowerBegan);
    harness.clear_speech();
    touch(&mut harness, &mut input, Gesture::DeepSwipeDownBegan);
    assert!(!held(&harness, Action::Brake));
    assert!(!harness.transcript().is_empty());
}

#[test]
fn the_horn_on_a_moved_hold_sounds_until_the_lift() {
    let mut harness = a_drive("Touch Horn Moved");
    rolling(&mut harness, 30.0);
    put(&mut harness, Gesture::StillHoldBegan, run(Action::Horn));
    let mut input = TouchInput::new();
    touch(&mut harness, &mut input, Gesture::StillHoldBegan);
    assert!(harness.with_drive(|drive, _| drive.trip.truck.horn_on));
    assert!(!held(&harness, Action::Straighten));
    touch(&mut harness, &mut input, Gesture::HoldEnded);
    assert!(!harness.with_drive(|drive, _| drive.trip.truck.horn_on));
}

#[test]
fn a_second_finger_runs_what_the_one_finger_hold_runs() {
    let mut harness = a_drive("Touch Second Follows");
    rolling(&mut harness, 45.0);
    harness.app.ctx.settings.lane_keeping = "off".to_string();
    put(&mut harness, Gesture::HoldLeftBegan, run(Action::Horn));
    let mut input = TouchInput::new();
    touch(&mut harness, &mut input, Gesture::HoldUpperBegan);
    touch(&mut harness, &mut input, Gesture::SecondSteerLeftBegan);
    assert!(harness.with_drive(|drive, _| drive.trip.truck.horn_on));
    assert!(!held(&harness, Action::SteerLeft));
    assert_eq!(
        harness.app.ctx.touch_holds.describe(),
        "first accelerate, second horn"
    );
    touch(&mut harness, &mut input, Gesture::SecondSteerEnded);
    assert!(!harness.with_drive(|drive, _| drive.trip.truck.horn_on));
    assert!(held(&harness, Action::Accelerate));
}

#[test]
fn the_app_leaving_lets_go_of_every_hold() {
    let mut harness = a_drive("Touch Holds Leaving");
    rolling(&mut harness, 45.0);
    harness.app.ctx.settings.lane_keeping = "off".to_string();
    put(&mut harness, Gesture::HoldRightBegan, run(Action::Horn));
    let mut input = TouchInput::new();
    touch(&mut harness, &mut input, Gesture::HoldUpperBegan);
    touch(&mut harness, &mut input, Gesture::SecondSteerRightBegan);
    assert!(harness.with_drive(|drive, _| drive.trip.truck.horn_on));
    harness
        .app
        .handle_event(&InputEvent::App(AppEvent::WillResignActive));
    assert_eq!(harness.app.ctx.touch_holds.describe(), "none");
    assert!(!held(&harness, Action::Accelerate));
    assert!(!harness.with_drive(|drive, _| drive.trip.truck.horn_on));
}

#[test]
fn the_picker_swaps_refuses_and_names_a_lost_horn() {
    let mut harness = PlaytestHarness::new();
    harness.app.push_state(TouchGesturesState::new());
    harness.select_menu_item("Driving gestures");
    assert!(harness.state_is::<DrivingGesturesState>());
    harness.select_menu_item("One finger");
    let labels = harness.menu_labels();
    let at = |label: &str| labels.iter().position(|l| l == label);
    let flick = at("Flick right: Steer right").expect("the flick");
    let gas = at("Swipe up and hold: Accelerate").expect("the gas hold");
    assert_eq!(flick + 1, gas, "{labels:#?}");
    for wanted in [
        "Swipe down and hold: Brake",
        "Swipe left and hold: Steer left",
        "Swipe right and hold: Steer right",
        "Deep swipe down: Emergency brake",
        "Hold still: Straighten up",
    ] {
        assert!(at(wanted).is_some(), "{wanted:?} not in {labels:#?}");
    }

    // A hold's picker: Nothing, then the seven held controls.
    harness.select_menu_item("Swipe down and hold: Brake");
    assert!(harness.state_is::<TouchCommandPickerState>());
    let picker = harness.menu_labels();
    assert_eq!(
        picker[..8],
        [
            "Nothing",
            "Accelerate",
            "Brake",
            "Steer left",
            "Steer right",
            "Emergency brake",
            "Straighten up",
            "Horn",
        ]
    );
    assert_eq!(picker.iter().filter(|l| *l == "Steer left").count(), 1);
    harness.clear_speech();
    harness.select_menu_item("Accelerate");
    assert!(harness.state_is::<GestureGroupState>());
    assert!(
        harness
            .transcript()
            .iter()
            .any(|l| l
                == "Swipe down and hold now runs Accelerate. Swipe up and hold now runs Brake."),
        "{:?}",
        harness.transcript()
    );
    assert_eq!(
        harness.app.ctx.settings.touch_bindings,
        "swipe_up_hold=brake;swipe_down_hold=accelerate"
    );

    // Fuel on the hold that runs Brake is refused, and the picker stays.
    harness.select_menu_item("Swipe up and hold: Brake");
    harness.select_menu_item("Truck");
    harness.clear_speech();
    harness.select_menu_item(Action::Fuel.label());
    assert!(harness.state_is::<TouchCommandPickerState>());
    assert_eq!(
        harness.transcript().last().map(String::as_str),
        Some("Brake needs a gesture. Put it on another gesture first.")
    );
    assert_eq!(
        harness.app.ctx.settings.touch_bindings,
        "swipe_up_hold=brake;swipe_down_hold=accelerate"
    );
    harness.key(InputEvent::key(Key::Escape));
    harness.key(InputEvent::key(Key::Escape));
    assert!(harness.state_is::<GestureGroupState>());
    harness.select_menu_item("Back");

    // Radio on the two-finger hold leaves the horn with no gesture.
    harness.select_menu_item("Two fingers");
    harness.select_menu_item("Two-finger hold: Horn");
    harness.select_menu_item("Radio and CB");
    harness.clear_speech();
    harness.select_menu_item(Action::Radio.label());
    assert!(
        harness.transcript().iter().any(|l| l
            == &format!(
                "Two-finger hold now runs {}. Horn has no gesture now.",
                Action::Radio.label()
            )),
        "{:?}",
        harness.transcript()
    );
}
