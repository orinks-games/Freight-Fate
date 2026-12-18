//! The gesture translator, the route table and the agent names.
use super::*;

/// Every gesture on every kind of screen, written out: a new gesture or
/// a new mode fails here until its row says what it does.
#[test]
fn every_gesture_has_a_route_on_every_screen() {
    use Route as R;
    use TouchMode as M;
    // (gesture, menu, field, wheel). Practice names every gesture.
    let table: &[(Gesture, Route, Route, Route)] = &[
        (Gesture::Tap, R::Screen(None), R::Nothing, R::Screen(None)),
        (
            Gesture::DoubleTap,
            R::Screen(Some(Key::Return)),
            R::Screen(Some(Key::Return)),
            R::Screen(None),
        ),
        (
            Gesture::SwipeUp,
            R::Screen(Some(Key::Right)),
            R::Screen(Some(Key::Up)),
            R::Screen(None),
        ),
        (
            Gesture::SwipeDown,
            R::Screen(Some(Key::Left)),
            R::Screen(Some(Key::Down)),
            R::Screen(None),
        ),
        (
            Gesture::SwipeLeft,
            R::Screen(Some(Key::Up)),
            R::Screen(Some(Key::Left)),
            R::Screen(None),
        ),
        (
            Gesture::SwipeRight,
            R::Screen(Some(Key::Down)),
            R::Screen(Some(Key::Right)),
            R::Screen(None),
        ),
        (
            Gesture::TwoFingerTap,
            R::StopSpeech,
            R::StopSpeech,
            R::Screen(None),
        ),
        (
            Gesture::TwoFingerSwipeUp,
            R::Screen(Some(Key::F1)),
            R::Screen(Some(Key::F1)),
            R::Screen(None),
        ),
        (
            Gesture::TwoFingerSwipeDown,
            R::Screen(Some(Key::Escape)),
            R::Screen(Some(Key::Escape)),
            R::Screen(None),
        ),
        (
            Gesture::TwoFingerSwipeLeft,
            R::Screen(Some(Key::Comma)),
            R::Screen(None),
            R::Screen(None),
        ),
        (
            Gesture::TwoFingerSwipeRight,
            R::Screen(Some(Key::Period)),
            R::Screen(None),
            R::Screen(None),
        ),
        (
            Gesture::ThreeFingerSwipeUp,
            R::Screen(Some(Key::Home)),
            R::Screen(Some(Key::Home)),
            R::Screen(None),
        ),
        (
            Gesture::ThreeFingerSwipeDown,
            R::Screen(Some(Key::End)),
            R::Screen(Some(Key::End)),
            R::Screen(None),
        ),
        (
            Gesture::ThreeFingerSwipeLeft,
            R::Screen(Some(Key::PageUp)),
            R::Screen(Some(Key::PageUp)),
            R::Screen(None),
        ),
        (
            Gesture::ThreeFingerSwipeRight,
            R::Screen(Some(Key::PageDown)),
            R::Screen(Some(Key::PageDown)),
            R::Screen(None),
        ),
        (
            Gesture::ThreeFingerTap,
            R::Screen(Some(Key::Tab)),
            R::Screen(Some(Key::F2)),
            R::Screen(None),
        ),
        (
            Gesture::ThreeFingerHoldBegan,
            R::Screen(None),
            R::Screen(None),
            R::Screen(None),
        ),
        (
            Gesture::HoldUpperBegan,
            R::Screen(Some(Key::Right)),
            R::Key(Key::Up),
            R::Screen(None),
        ),
        (
            Gesture::HoldLowerBegan,
            R::Screen(Some(Key::Left)),
            R::Key(Key::Down),
            R::Screen(None),
        ),
        (Gesture::HoldEnded, R::Lift, R::Lift, R::Lift),
        (
            Gesture::Escape,
            R::Screen(Some(Key::Escape)),
            R::Screen(Some(Key::Escape)),
            R::Screen(Some(Key::Escape)),
        ),
        (
            Gesture::MagicTap,
            R::Screen(None),
            R::Nothing,
            R::Screen(None),
        ),
        (
            Gesture::Activate,
            R::Screen(Some(Key::Return)),
            R::Screen(Some(Key::Return)),
            R::Screen(Some(Key::Return)),
        ),
        (
            Gesture::Increment,
            R::Screen(Some(Key::Up)),
            R::Nothing,
            R::Screen(Some(Key::Up)),
        ),
        (
            Gesture::Decrement,
            R::Screen(Some(Key::Down)),
            R::Nothing,
            R::Screen(Some(Key::Down)),
        ),
        (
            Gesture::UpperHoldTap,
            R::Screen(None),
            R::Screen(None),
            R::Screen(None),
        ),
        (
            Gesture::UpperHoldDoubleTap,
            R::Screen(None),
            R::Screen(None),
            R::Screen(None),
        ),
        (
            Gesture::UpperHoldSwipeUp,
            R::Screen(None),
            R::Screen(None),
            R::Screen(None),
        ),
        (
            Gesture::UpperHoldSwipeDown,
            R::Screen(None),
            R::Screen(None),
            R::Screen(None),
        ),
        (
            Gesture::UpperHoldSwipeLeft,
            R::Screen(None),
            R::Screen(None),
            R::Screen(None),
        ),
        (
            Gesture::UpperHoldSwipeRight,
            R::Screen(None),
            R::Screen(None),
            R::Screen(None),
        ),
        (
            Gesture::LowerHoldTap,
            R::Screen(None),
            R::Screen(None),
            R::Screen(None),
        ),
        (
            Gesture::LowerHoldDoubleTap,
            R::Screen(None),
            R::Screen(None),
            R::Screen(None),
        ),
        (
            Gesture::LowerHoldSwipeUp,
            R::Screen(None),
            R::Screen(None),
            R::Screen(None),
        ),
        (
            Gesture::LowerHoldSwipeDown,
            R::Screen(None),
            R::Screen(None),
            R::Screen(None),
        ),
        (
            Gesture::LowerHoldSwipeLeft,
            R::Screen(None),
            R::Screen(None),
            R::Screen(None),
        ),
        (
            Gesture::LowerHoldSwipeRight,
            R::Screen(None),
            R::Screen(None),
            R::Screen(None),
        ),
        (
            Gesture::EmergencyBrakeHoldBegan,
            R::Nothing,
            R::Nothing,
            R::Screen(None),
        ),
        (
            Gesture::HornHoldBegan,
            R::Nothing,
            R::Nothing,
            R::Screen(None),
        ),
        (
            Gesture::HoldLeftBegan,
            R::Screen(Some(Key::Up)),
            R::Key(Key::Left),
            R::Screen(None),
        ),
        (
            Gesture::HoldRightBegan,
            R::Screen(Some(Key::Down)),
            R::Key(Key::Right),
            R::Screen(None),
        ),
        (
            Gesture::DeepSwipeDownBegan,
            R::Screen(Some(Key::Left)),
            R::Screen(Some(Key::Down)),
            R::Screen(None),
        ),
        (
            Gesture::StillHoldBegan,
            R::Nothing,
            R::Nothing,
            R::Screen(None),
        ),
        (
            Gesture::SecondSteerLeftBegan,
            R::Screen(Some(Key::Up)),
            R::Key(Key::Left),
            R::Screen(None),
        ),
        (
            Gesture::SecondSteerRightBegan,
            R::Screen(Some(Key::Down)),
            R::Key(Key::Right),
            R::Screen(None),
        ),
        (
            Gesture::SecondSteerEnded,
            R::Nothing,
            R::Nothing,
            R::Nothing,
        ),
        (
            Gesture::RotateRight,
            R::Screen(None),
            R::Screen(None),
            R::Screen(None),
        ),
        (
            Gesture::RotateLeft,
            R::Screen(None),
            R::Screen(None),
            R::Screen(None),
        ),
        (
            Gesture::KeyboardConnected,
            R::Keyboard,
            R::Keyboard,
            R::Keyboard,
        ),
        (
            Gesture::KeyboardDisconnected,
            R::Keyboard,
            R::Keyboard,
            R::Keyboard,
        ),
        (Gesture::Travel(64), R::Nothing, R::Nothing, R::Nothing),
    ];
    assert_eq!(TouchMode::ALL.len(), 4, "a new mode needs its column");
    for code in 0..64 {
        if let Some(gesture) = Gesture::from_code(code) {
            assert!(
                table.iter().any(|(g, ..)| *g == gesture),
                "{gesture:?} has no row"
            );
        }
    }
    // The menu column is the fixed match menus had before their gestures
    // could move: with the default layout, a menu row's command does what
    // that match did.
    let defaults = crate::bindings::KeyBindings::default();
    let as_before = |route: Route| match route {
        R::Menu(gesture) => match defaults.menu_command(gesture) {
            Some(crate::bindings::MenuCommand::StopSpeech) => R::StopSpeech,
            Some(command) => R::Screen(command.key()),
            None => panic!("{gesture:?} routed to a menu row it does not have"),
        },
        other => other,
    };
    for (gesture, menu, field, wheel) in table {
        for (mode, expected) in [(M::Menu, menu), (M::Field, field), (M::Wheel, wheel)] {
            let got = route(mode, *gesture);
            let got = if mode == M::Menu { as_before(got) } else { got };
            assert_eq!(got, *expected, "{gesture:?} in {mode:?}");
        }
        let practice = route(M::Practice, *gesture);
        let keyboard = matches!(
            gesture,
            Gesture::KeyboardConnected | Gesture::KeyboardDisconnected
        );
        assert_eq!(
            practice,
            if keyboard { R::Keyboard } else { R::Practice },
            "{gesture:?} in practice"
        );
    }
}

#[test]
fn every_gesture_has_an_agent_name() {
    for code in 0..64 {
        let Some(gesture) = Gesture::from_code(code) else {
            continue;
        };
        assert!(!gesture.name().is_empty(), "{gesture:?}");
        assert_eq!(Gesture::from_name(gesture.name()), Some(gesture));
    }
    let mut names: Vec<&str> = Gesture::names().collect();
    let count = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), count, "a name is used twice");
}

#[test]
fn every_native_code_round_trips_and_unknown_codes_are_ignored() {
    for code in (0..51).filter(|code| *code != 13) {
        assert!(Gesture::from_code(code).is_some(), "code {code}");
    }
    // 13 was the three-finger double tap, retired with the keyboard toggle.
    assert_eq!(Gesture::from_code(13), None);
    assert_eq!(Gesture::from_code(51), None);
    assert_eq!(Gesture::from_code(-1), None);
}

#[test]
fn a_swipe_length_decodes_at_both_ends_of_its_range() {
    assert_eq!(
        Gesture::from_code(TRAVEL_CODE_BASE),
        Some(Gesture::Travel(0))
    );
    assert_eq!(
        Gesture::from_code(TRAVEL_CODE_BASE + 999),
        Some(Gesture::Travel(MAX_TRAVEL_POINTS))
    );
    assert_eq!(Gesture::from_code(TRAVEL_CODE_BASE - 1), None);
    assert_eq!(Gesture::from_code(TRAVEL_CODE_BASE + 1000), None);
    // A length presses nothing, and only practice hears it.
    assert_eq!(Gesture::Travel(90).key(), None);
    assert_eq!(
        route(TouchMode::Practice, Gesture::Travel(90)),
        Route::Practice
    );
}

#[test]
fn discrete_gestures_reach_the_state_as_gestures() {
    let mut touch = TouchInput::new();
    for gesture in [
        Gesture::Tap,
        Gesture::MagicTap,
        Gesture::ThreeFingerTap,
        Gesture::UpperHoldTap,
    ] {
        assert_eq!(
            touch.handle(gesture).events,
            vec![InputEvent::Gesture(gesture)]
        );
    }
    assert!(!touch.down());
}

#[test]
fn menu_gestures_press_and_release_the_menu_keys() {
    for (gesture, key) in [
        (Gesture::SwipeUp, Key::Up),
        (Gesture::SwipeDown, Key::Down),
        (Gesture::DeepSwipeDownBegan, Key::Down),
        (Gesture::DoubleTap, Key::Return),
        (Gesture::Activate, Key::Return),
        (Gesture::TwoFingerSwipeDown, Key::Escape),
        (Gesture::Escape, Key::Escape),
        (Gesture::Increment, Key::Up),
        (Gesture::Decrement, Key::Down),
        (Gesture::TwoFingerSwipeUp, Key::F1),
        (Gesture::ThreeFingerTap, Key::Tab),
        (Gesture::TwoFingerTap, Key::LCtrl),
    ] {
        assert_eq!(
            gesture.key_events(),
            vec![
                InputEvent::KeyDown {
                    key,
                    mods: Mods::NONE,
                    text: None,
                    repeat: false,
                },
                InputEvent::KeyUp {
                    key,
                    mods: Mods::NONE,
                },
            ],
            "{gesture:?}"
        );
    }
}

#[test]
fn a_second_finger_during_a_hold_presses_no_key() {
    assert!(Gesture::UpperHoldTap.key_events().is_empty());
    assert!(Gesture::LowerHoldSwipeRight.key_events().is_empty());
}

#[test]
fn review_gestures_carry_the_typed_character() {
    assert!(matches!(
        Gesture::TwoFingerSwipeLeft.key_events().first(),
        Some(InputEvent::KeyDown {
            key: Key::Comma,
            text: Some(','),
            ..
        })
    ));
    assert!(matches!(
        Gesture::MagicTap.key_events().first(),
        Some(InputEvent::KeyDown {
            key: Key::Space,
            text: Some(' '),
            ..
        })
    ));
}

#[test]
fn every_hold_goes_out_as_itself_and_the_translator_remembers_it_is_down() {
    let mut touch = TouchInput::new();
    for gesture in [
        Gesture::HoldUpperBegan,
        Gesture::HoldLowerBegan,
        Gesture::HoldLeftBegan,
        Gesture::HoldRightBegan,
        Gesture::DeepSwipeDownBegan,
        Gesture::StillHoldBegan,
        Gesture::HornHoldBegan,
        Gesture::EmergencyBrakeHoldBegan,
        Gesture::SecondSteerLeftBegan,
        Gesture::SecondSteerRightBegan,
        Gesture::SecondSteerEnded,
    ] {
        assert_eq!(
            touch.handle(gesture).events,
            vec![InputEvent::Gesture(gesture)],
            "{gesture:?}"
        );
        assert!(touch.down(), "{gesture:?}");
    }
    assert_eq!(
        touch.handle(Gesture::HoldEnded).events,
        vec![InputEvent::Gesture(Gesture::HoldEnded)]
    );
    assert!(!touch.down());
}

#[test]
fn the_touches_taken_away_end_a_hold_once() {
    let mut touch = TouchInput::new();
    let mut events = Vec::new();
    touch.release_into(&mut events);
    assert!(events.is_empty(), "nothing was down");
    touch.handle(Gesture::HoldUpperBegan);
    touch.release_into(&mut events);
    assert_eq!(events, vec![InputEvent::Gesture(Gesture::HoldEnded)]);
    touch.release_into(&mut events);
    assert_eq!(events.len(), 1);
    // The three-finger hold has no lift, so it never counts as down.
    touch.handle(Gesture::ThreeFingerHoldBegan);
    assert!(!touch.down());
}
