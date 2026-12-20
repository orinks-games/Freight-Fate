//! The menu layer: its rows, the commands that must keep a gesture, and
//! the saved string.

use super::*;
use crate::bindings::{touch_rows, Action, KeyBindings, TouchCommand};
use ff_core::settings::Settings;

#[test]
fn every_menu_row_borrows_a_driving_row_and_its_saved_id() {
    assert_eq!(MENU_ROWS.len(), 20);
    for row in MENU_ROWS {
        let words = row.words();
        assert_eq!(words.gesture, row.gesture);
        assert!(!row.group().second_finger(), "{:?}", row.gesture);
        assert!(MENU_GROUPS.contains(&row.group()));
    }
    // Screen order is the driving table's order.
    let driving: Vec<Gesture> = touch_rows().map(|row| row.gesture).collect();
    let positions: Vec<usize> = MENU_ROWS
        .iter()
        .map(|row| driving.iter().position(|g| *g == row.gesture).unwrap())
        .collect();
    assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn every_command_but_nothing_has_one_default_row() {
    for command in MenuCommand::ALL {
        let rows = MENU_ROWS
            .iter()
            .filter(|row| row.default == command)
            .count();
        match command {
            MenuCommand::Nothing => assert_eq!(rows, 3),
            _ => assert_eq!(rows, 1, "{command:?}"),
        }
        assert_eq!(MenuCommand::from_id(command.id()), Some(command));
    }
}

#[test]
fn the_defaults_are_the_table_in_the_brief() {
    let b = KeyBindings::default();
    let expect = [
        (Gesture::SwipeRight, MenuCommand::NextOption),
        (Gesture::SwipeLeft, MenuCommand::PreviousOption),
        (Gesture::SwipeUp, MenuCommand::NextValue),
        (Gesture::SwipeDown, MenuCommand::PreviousValue),
        (Gesture::DoubleTap, MenuCommand::Choose),
        (Gesture::Tap, MenuCommand::ReadAgain),
        (Gesture::TwoFingerTap, MenuCommand::StopSpeech),
        (Gesture::MagicTap, MenuCommand::Resume),
        (Gesture::TwoFingerSwipeUp, MenuCommand::Help),
        (Gesture::TwoFingerSwipeDown, MenuCommand::Back),
        (Gesture::TwoFingerSwipeLeft, MenuCommand::PreviousMessage),
        (Gesture::TwoFingerSwipeRight, MenuCommand::NextMessage),
        (Gesture::ThreeFingerSwipeUp, MenuCommand::FirstOption),
        (Gesture::ThreeFingerSwipeDown, MenuCommand::LastOption),
        (Gesture::ThreeFingerSwipeLeft, MenuCommand::TenBack),
        (Gesture::ThreeFingerSwipeRight, MenuCommand::TenForward),
        (Gesture::ThreeFingerTap, MenuCommand::ScreenSummary),
        (Gesture::RotateRight, MenuCommand::Nothing),
        (Gesture::RotateLeft, MenuCommand::Nothing),
        (Gesture::ThreeFingerHoldBegan, MenuCommand::Nothing),
    ];
    for (gesture, command) in expect {
        assert_eq!(b.menu_command(gesture), Some(command), "{gesture:?}");
    }
    // The fixed gestures have no row.
    for gesture in [
        Gesture::Escape,
        Gesture::Activate,
        Gesture::Increment,
        Gesture::Decrement,
        Gesture::StillHoldBegan,
        Gesture::HornHoldBegan,
        Gesture::HoldUpperBegan,
        Gesture::DeepSwipeDownBegan,
    ] {
        assert_eq!(b.menu_command(gesture), None, "{gesture:?}");
    }
}

#[test]
fn a_swipe_and_hold_follows_the_flick_in_its_direction() {
    assert_eq!(menu_follows(Gesture::HoldUpperBegan), Gesture::SwipeUp);
    assert_eq!(menu_follows(Gesture::HoldLowerBegan), Gesture::SwipeDown);
    assert_eq!(
        menu_follows(Gesture::DeepSwipeDownBegan),
        Gesture::SwipeDown
    );
    assert_eq!(menu_follows(Gesture::HoldLeftBegan), Gesture::SwipeLeft);
    assert_eq!(
        menu_follows(Gesture::SecondSteerLeftBegan),
        Gesture::SwipeLeft
    );
    assert_eq!(menu_follows(Gesture::HoldRightBegan), Gesture::SwipeRight);
    assert_eq!(
        menu_follows(Gesture::SecondSteerRightBegan),
        Gesture::SwipeRight
    );
    assert_eq!(menu_follows(Gesture::Tap), Gesture::Tap);
}

#[test]
fn a_moved_row_runs_its_new_command_and_saves_only_the_move() {
    let mut b = KeyBindings::default();
    assert_eq!(
        b.set_menu_command(Gesture::Tap, MenuCommand::Choose),
        MenuSet::Set
    );
    assert_eq!(b.menu_command(Gesture::Tap), Some(MenuCommand::Choose));
    assert_eq!(
        b.menu_command(Gesture::DoubleTap),
        Some(MenuCommand::Choose)
    );
    assert!(!b.menu_runs(MenuCommand::ReadAgain));
    assert_eq!(b.menu_saved(), "tap=choose");
    // Back to its default, the entry goes.
    b.set_menu_command(Gesture::Tap, MenuCommand::ReadAgain);
    assert_eq!(b.menu_saved(), "");
}

#[test]
fn each_command_that_must_keep_a_gesture_swaps() {
    // Help on flick left, Previous option's only gesture: the two-finger
    // flick up, which ran Help, takes Previous option.
    let cases = [
        (
            Gesture::SwipeLeft,
            MenuCommand::Help,
            Gesture::TwoFingerSwipeUp,
            MenuCommand::PreviousOption,
        ),
        (
            Gesture::SwipeRight,
            MenuCommand::NextValue,
            Gesture::SwipeUp,
            MenuCommand::NextOption,
        ),
        (
            Gesture::DoubleTap,
            MenuCommand::NextOption,
            Gesture::SwipeRight,
            MenuCommand::Choose,
        ),
    ];
    for (gesture, command, other, stranded) in cases {
        let mut b = KeyBindings::default();
        assert_eq!(
            b.set_menu_command(gesture, command),
            MenuSet::Swapped { other, stranded },
            "{command:?} on {gesture:?}"
        );
        assert_eq!(b.menu_command(gesture), Some(command));
        assert_eq!(b.menu_command(other), Some(stranded));
    }
}

#[test]
fn each_command_that_must_keep_a_gesture_is_refused_with_nothing_to_swap() {
    for (gesture, stranded) in [
        (Gesture::SwipeRight, MenuCommand::NextOption),
        (Gesture::SwipeLeft, MenuCommand::PreviousOption),
        (Gesture::DoubleTap, MenuCommand::Choose),
    ] {
        let mut b = KeyBindings::default();
        // Read it again on no row first, so nothing else runs it.
        b.set_menu_command(Gesture::Tap, MenuCommand::Nothing);
        let before = b.clone();
        assert_eq!(
            b.set_menu_command(gesture, MenuCommand::ReadAgain),
            MenuSet::Refused { stranded }
        );
        assert_eq!(b, before, "a refusal changes nothing");
    }
}

#[test]
fn a_saved_layout_without_a_command_that_must_keep_a_gesture_is_repaired() {
    for (saved, gesture, command) in [
        (
            "swipe_right=help",
            Gesture::SwipeRight,
            MenuCommand::NextOption,
        ),
        (
            "swipe_left=help",
            Gesture::SwipeLeft,
            MenuCommand::PreviousOption,
        ),
        ("double_tap=none", Gesture::DoubleTap, MenuCommand::Choose),
    ] {
        let settings = Settings {
            touch_menu_bindings: format!("{saved};tap=stop_speech"),
            ..Settings::default()
        };
        let b = KeyBindings::from_settings(&settings);
        assert_eq!(b.menu_command(gesture), Some(command), "{saved}");
        // The rest of the layout stays.
        assert_eq!(b.menu_command(Gesture::Tap), Some(MenuCommand::StopSpeech));
    }
}

#[test]
fn unreadable_entries_are_dropped() {
    let settings = Settings {
        touch_menu_bindings: "tap=fuel;nowhere=choose;two_finger_tap=help;rotate=x".to_string(),
        ..Settings::default()
    };
    let b = KeyBindings::from_settings(&settings);
    assert_eq!(b.menu_saved(), "");
}

#[test]
fn driving_and_menu_layouts_round_trip_without_leaking_into_each_other() {
    let mut b = KeyBindings::default();
    b.set_touch_command(Gesture::Tap, TouchCommand::Action(Action::Fuel));
    b.set_menu_command(Gesture::Tap, MenuCommand::Choose);
    b.set_menu_command(Gesture::ThreeFingerHoldBegan, MenuCommand::Help);
    let mut settings = Settings::default();
    b.store(&mut settings);
    assert_eq!(settings.touch_bindings, "tap=fuel");
    assert_eq!(
        settings.touch_menu_bindings,
        "tap=choose;three_finger_hold=help"
    );
    let back = KeyBindings::from_settings(&settings);
    assert_eq!(back, b);
    // The same saved id names the gesture in each layer, each with its own
    // command.
    assert_eq!(
        back.touch_command(Gesture::Tap),
        Some(TouchCommand::Action(Action::Fuel))
    );
    assert_eq!(back.menu_command(Gesture::Tap), Some(MenuCommand::Choose));
    // A driving entry is never read as a menu one, nor the other way.
    let crossed = Settings {
        touch_bindings: "tap=choose".to_string(),
        touch_menu_bindings: "tap=fuel".to_string(),
        ..Settings::default()
    };
    let crossed = KeyBindings::from_settings(&crossed);
    assert!(crossed.is_default());
}

#[test]
fn the_reset_clears_both_layers() {
    let mut b = KeyBindings::default();
    b.set_touch_command(Gesture::Tap, TouchCommand::Action(Action::Fuel));
    b.set_menu_command(Gesture::Tap, MenuCommand::Choose);
    b.reset_touch();
    assert!(b.is_default());
}

#[test]
fn nothing_never_swaps_a_command_that_must_keep_a_gesture() {
    // The two-finger turns and the three-finger hold run Nothing by
    // default, yet Nothing on Choose's only gesture is refused, not a swap.
    for (gesture, stranded) in [
        (Gesture::SwipeRight, MenuCommand::NextOption),
        (Gesture::SwipeLeft, MenuCommand::PreviousOption),
        (Gesture::DoubleTap, MenuCommand::Choose),
    ] {
        let mut b = KeyBindings::default();
        let before = b.clone();
        assert_eq!(
            b.set_menu_command(gesture, MenuCommand::Nothing),
            MenuSet::Refused { stranded }
        );
        assert_eq!(b, before, "a refusal changes nothing");
    }
}

#[test]
fn only_nothing_and_go_back_are_never_missed() {
    for command in MenuCommand::ALL {
        assert_eq!(
            command.never_missed(),
            matches!(command, MenuCommand::Nothing | MenuCommand::Back),
            "{command:?}"
        );
    }
}
