//! Menu gestures the player moved (`bindings/touch/menu.rs`): a gesture in
//! a menu runs the menu command on its row, screens answer the command
//! rather than the gesture, and what has no row stays fixed.

use freight_fate::app::testing::TestApp;
use freight_fate::bindings::{MenuCommand, MenuSet};
use freight_fate::playtest::harness::PlaytestHarness;
use freight_fate::states::base::{MenuItem, SimpleMenuState, TimedMessageState};
use freight_fate::states::main_menu::{
    InputPracticeState, MenuCommandPickerState, MenuGestureGroupState, MenuGesturesState,
    TouchGesturesState,
};
use freight_fate::states::main_menu_help::HelpState;
use freight_fate::states::text_entry::TextEntryState;
use freight_fate::touch::Gesture;

use crate::states_city_support::*;

fn on_touch() -> TestApp {
    let mut app = TestApp::new();
    app.dispatch_gesture(Gesture::KeyboardDisconnected);
    app
}

fn three_rows() -> SimpleMenuState {
    SimpleMenuState::new(
        "Rows",
        vec![
            MenuItem::inert("First"),
            MenuItem::inert("Second"),
            MenuItem::inert("Third"),
        ],
    )
}

fn set(app: &mut TestApp, gesture: Gesture, command: MenuCommand) -> MenuSet {
    app.ctx.bindings.set_menu_command(gesture, command)
}

#[test]
fn a_moved_flick_moves_through_a_list_and_its_holds_follow_it() {
    let mut app = on_touch();
    app.push_state(three_rows());
    set(&mut app, Gesture::SwipeUp, MenuCommand::NextOption);
    app.dispatch_gesture(Gesture::SwipeUp);
    assert_eq!(current_label::<SimpleMenuState>(&app), "Second");
    // A swipe and hold up runs what the flick up runs now.
    app.dispatch_gesture(Gesture::HoldUpperBegan);
    app.dispatch_gesture(Gesture::HoldEnded);
    assert_eq!(current_label::<SimpleMenuState>(&app), "Third");

    // Previous option on flick down; the deep swipe follows it.
    set(&mut app, Gesture::SwipeDown, MenuCommand::PreviousOption);
    app.dispatch_gesture(Gesture::DeepSwipeDownBegan);
    app.dispatch_gesture(Gesture::HoldEnded);
    assert_eq!(current_label::<SimpleMenuState>(&app), "Second");

    // A second finger's swipe and hold follows the side flick: flick
    // right moved to Previous option.
    set(&mut app, Gesture::SwipeRight, MenuCommand::PreviousOption);
    app.dispatch_gesture(Gesture::SecondSteerRightBegan);
    assert_eq!(current_label::<SimpleMenuState>(&app), "First");
}

#[test]
fn choose_on_a_tap_chooses_and_the_old_double_tap_reads_again() {
    let mut app = on_touch();
    app.push_state(three_rows());
    assert_eq!(
        set(&mut app, Gesture::Tap, MenuCommand::Choose),
        MenuSet::Set
    );
    set(&mut app, Gesture::DoubleTap, MenuCommand::ReadAgain);
    app.dispatch_gesture(Gesture::SwipeRight);
    app.clear_speech();
    app.dispatch_gesture(Gesture::DoubleTap);
    let row = current_text::<SimpleMenuState>(&app);
    assert_eq!(app.main_lines(), vec![row]);
}

#[test]
fn read_it_again_on_another_gesture_reads_a_list_a_manual_and_a_status() {
    // A list.
    let mut app = on_touch();
    app.push_state(three_rows());
    set(&mut app, Gesture::RotateRight, MenuCommand::ReadAgain);
    app.clear_speech();
    app.dispatch_gesture(Gesture::RotateRight);
    let row = current_text::<SimpleMenuState>(&app);
    assert_eq!(app.main_lines(), vec![row]);
    // The tap reads nothing now that it runs nothing.
    set(&mut app, Gesture::Tap, MenuCommand::Nothing);
    app.clear_speech();
    app.dispatch_gesture(Gesture::Tap);
    assert!(app.main_lines().is_empty(), "{:?}", app.main_lines());
    drop(app);

    // A line in How to play.
    let mut app = on_touch();
    app.push_state(HelpState::new());
    set(
        &mut app,
        Gesture::ThreeFingerHoldBegan,
        MenuCommand::ReadAgain,
    );
    app.dispatch_gesture(Gesture::SwipeRight);
    let line = app.main_lines().last().cloned().unwrap_or_default();
    app.clear_speech();
    app.dispatch_gesture(Gesture::ThreeFingerHoldBegan);
    assert_eq!(app.main_lines(), vec![line]);
    drop(app);

    // The status of a timed message.
    let mut app = on_touch();
    app.push_state(TimedMessageState::new(
        "Wait",
        "Waiting.",
        "Still waiting.",
        60.0,
        |_| {},
    ));
    set(&mut app, Gesture::RotateLeft, MenuCommand::ReadAgain);
    app.clear_speech();
    app.dispatch_gesture(Gesture::RotateLeft);
    assert_eq!(app.main_lines(), vec!["Still waiting.".to_string()]);
}

#[test]
fn resume_from_pause_on_another_gesture_does_nothing_in_another_menu() {
    let mut app = on_touch();
    app.push_state(three_rows());
    set(&mut app, Gesture::RotateRight, MenuCommand::Resume);
    app.dispatch_gesture(Gesture::SwipeRight);
    app.clear_speech();
    app.dispatch_gesture(Gesture::RotateRight);
    assert!(is::<SimpleMenuState>(&app));
    assert_eq!(current_label::<SimpleMenuState>(&app), "Second");
    assert!(app.main_lines().is_empty(), "{:?}", app.main_lines());
}

#[test]
fn with_every_row_it_may_lose_on_nothing_the_scrub_and_voiceover_still_work() {
    let mut app = on_touch();
    for row in freight_fate::bindings::MENU_ROWS {
        set(&mut app, row.gesture, MenuCommand::Nothing);
    }
    // The three that must keep a gesture kept theirs.
    for command in freight_fate::bindings::MUST_KEEP {
        assert!(app.ctx.bindings.menu_runs(command), "{command:?}");
    }
    app.push_state(TimedMessageState::new(
        "Under",
        "Under.",
        "Under.",
        60.0,
        |_| {},
    ));
    app.push_state(three_rows());
    app.push_state(three_rows());
    // VoiceOver's swipes move, its double tap chooses nothing harmful,
    // and the scrub goes back.
    app.dispatch_gesture(Gesture::Decrement);
    assert_eq!(current_label::<SimpleMenuState>(&app), "Second");
    app.dispatch_gesture(Gesture::Increment);
    assert_eq!(current_label::<SimpleMenuState>(&app), "First");
    app.dispatch_gesture(Gesture::Escape);
    assert!(is::<SimpleMenuState>(&app));
    app.dispatch_gesture(Gesture::Escape);
    assert!(!is::<SimpleMenuState>(&app));
}

#[test]
fn a_name_field_keeps_its_gestures_with_a_moved_menu_layout() {
    let mut app = on_touch();
    for gesture in [Gesture::Tap, Gesture::MagicTap, Gesture::TwoFingerSwipeLeft] {
        set(&mut app, gesture, MenuCommand::Choose);
    }
    app.push_state(TextEntryState::new("Name", "Name", |_, _| {}));
    for gesture in [
        Gesture::Tap,
        Gesture::MagicTap,
        Gesture::TwoFingerSwipeLeft,
        Gesture::TwoFingerSwipeRight,
    ] {
        app.dispatch_gesture(gesture);
    }
    assert!(is::<TextEntryState>(&app));
    let name = with_state::<TextEntryState, _>(&app, |s, _| s.name());
    assert_eq!(name, "");
}

#[test]
fn practice_names_gestures_and_leaves_on_the_gesture_that_goes_back() {
    let mut app = on_touch();
    set(&mut app, Gesture::RotateLeft, MenuCommand::Back);
    set(&mut app, Gesture::TwoFingerSwipeDown, MenuCommand::Nothing);
    app.push_state(three_rows());
    app.push_state(InputPracticeState::gestures());
    let opening = app.main_lines().join(" ");
    assert!(
        opening.contains("Turn two fingers left twice to leave."),
        "{opening}"
    );
    // The old back gesture is named, not obeyed.
    app.dispatch_gesture(Gesture::TwoFingerSwipeDown);
    app.dispatch_gesture(Gesture::TwoFingerSwipeDown);
    assert!(is::<InputPracticeState>(&app));
    app.dispatch_gesture(Gesture::RotateLeft);
    app.dispatch_gesture(Gesture::RotateLeft);
    assert!(is::<SimpleMenuState>(&app));
}

#[test]
fn menu_help_names_the_moved_gestures() {
    let mut app = on_touch();
    app.push_state(SimpleMenuState::new("Empty", Vec::new()));
    set(&mut app, Gesture::SwipeUp, MenuCommand::NextOption);
    set(&mut app, Gesture::SwipeRight, MenuCommand::NextValue);
    app.dispatch_gesture(Gesture::TwoFingerSwipeUp);
    assert_eq!(
        app.main_lines().last().cloned().unwrap_or_default(),
        "Flick up to move to the next option, or flick left to move to the previous one, \
         and double tap to choose. Flick down with two fingers to go back."
    );
}

fn said(harness: &PlaytestHarness, text: &str) -> bool {
    harness.transcript().iter().any(|line| line == text)
}

#[test]
fn the_menu_gestures_screen_swaps_refuses_saves_and_resets() {
    let mut harness = PlaytestHarness::new();
    harness.app.push_state(TouchGesturesState::new());
    harness.select_menu_item("Menu gestures");
    assert!(harness.state_is::<MenuGesturesState>());
    assert_eq!(
        harness.menu_labels(),
        ["One finger", "Two fingers", "Three fingers", "Back"]
    );
    harness.select_menu_item("One finger");
    assert!(harness.state_is::<MenuGestureGroupState>());
    let labels = harness.menu_labels();
    for wanted in [
        "Tap: Read it again",
        "Double tap: Choose",
        "Flick up: Next value",
        "Flick right: Next option",
    ] {
        assert!(
            labels.iter().any(|l| l == wanted),
            "{wanted:?} in {labels:#?}"
        );
    }

    // A plain change, and the command it left.
    harness.select_menu_item("Tap: Read it again");
    assert!(harness.state_is::<MenuCommandPickerState>());
    let picker = harness.menu_labels();
    assert_eq!(picker.first().map(String::as_str), Some("Nothing"));
    assert_eq!(picker.len(), 18);
    harness.select_menu_item("Choose");
    assert!(harness.state_is::<MenuGestureGroupState>());
    assert!(said(
        &harness,
        "Tap now runs Choose. Read it again has no gesture now."
    ));
    assert_eq!(harness.app.ctx.settings.touch_menu_bindings, "tap=choose");

    // A swap: Help on flick left, Previous option's only gesture.
    harness.select_menu_item("Flick left: Previous option");
    harness.select_menu_item("Help");
    assert!(said(
        &harness,
        "Flick left now runs Help. Two-finger flick up now runs Previous option."
    ));

    // A refusal: Choose's last gesture, and Read it again runs on none.
    harness.select_menu_item("Double tap: Choose");
    harness.select_menu_item("Next value");
    harness.select_menu_item("Tap: Choose");
    harness.select_menu_item("Read it again");
    assert!(harness.state_is::<MenuCommandPickerState>());
    assert!(said(
        &harness,
        "Choose needs a gesture. Put it on another gesture first."
    ));
    harness.app.dispatch_gesture(Gesture::Escape);
    assert!(harness.state_is::<MenuGestureGroupState>());

    // Go back never "has no gesture": the scrub goes back.
    harness.select_menu_item("Back");
    harness.select_menu_item("Two fingers");
    harness.select_menu_item("Two-finger flick down: Go back");
    harness.select_menu_item("Nothing");
    assert!(said(&harness, "Two-finger flick down now runs Nothing."));
    // Stop speech is missed like any other command.
    harness.select_menu_item("Two-finger tap: Stop speech");
    harness.select_menu_item("Nothing");
    assert!(said(
        &harness,
        "Two-finger tap now runs Nothing. Stop speech has no gesture now."
    ));

    harness.select_menu_item("Back");
    harness.select_menu_item("Back");
    assert!(harness.state_is::<TouchGesturesState>());
    harness.select_menu_item("Reset every touch gesture to its default");
    assert_eq!(harness.app.ctx.settings.touch_menu_bindings, "");
    assert!(harness.app.ctx.bindings.is_default());
}
