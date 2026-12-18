use super::*;
use ff_core::settings::Settings;

fn run(action: Action) -> TouchCommand {
    TouchCommand::Action(action)
}

#[test]
fn touch_hints_name_the_gesture_or_the_command_list() {
    let mut b = KeyBindings::default();
    assert_eq!(
        b.hint_touch_phrase("engine").as_deref(),
        Some("a two-finger turn to the right")
    );
    assert_eq!(b.hint_touch_phrase("accelerate"), None);
    assert_eq!(
        b.hint_touch_phrase("take_exit").as_deref(),
        Some("a double tap")
    );
    assert_eq!(
        b.hint_touch_phrase("status_menu").as_deref(),
        Some("a three-finger tap then a double tap")
    );
    assert_eq!(
        b.touch_noun(Action::Rest),
        "Rest stop from the three-finger tap list"
    );
    // A command with a fixed gesture keeps naming it when a slot holds
    // it too; a list command names the slot it was moved to.
    b.set_touch_command(Gesture::UpperHoldDoubleTap, run(Action::TakeExit));
    assert_eq!(
        b.hint_touch_phrase("take_exit").as_deref(),
        Some("a double tap")
    );
    b.set_touch_command(Gesture::UpperHoldDoubleTap, run(Action::Rest));
    assert_eq!(
        b.hint_touch_phrase("rest").as_deref(),
        Some("a second-finger double tap while holding gas")
    );
}

/// A phone player changes lanes with a plain flick and turns cruise on
/// with a flick up, so those are named before the second-finger slots.
#[test]
fn the_plain_gesture_is_named_first() {
    let mut b = KeyBindings::default();
    for (action, instruction, noun) in [
        (Action::SteerLeft, "Flick left", "a flick left"),
        (Action::SteerRight, "Flick right", "a flick right"),
        (Action::Cruise, "Flick up", "a flick up"),
        (Action::CruiseUp, "Flick up", "a flick up"),
        (Action::CruiseDown, "Flick down", "a flick down"),
    ] {
        assert_eq!(
            b.touch_instruction(action).as_deref(),
            Some(instruction),
            "{action:?}"
        );
        assert_eq!(
            b.touch_gesture_for(action).as_deref(),
            Some(noun),
            "{action:?}"
        );
        assert_eq!(b.touch_noun(action), noun, "{action:?}");
    }
    assert_eq!(
        b.hint_touch_phrase("cruise_set").as_deref(),
        Some("a flick up")
    );
    // A sentence about a held pedal names the second-finger slot.
    assert_eq!(
        b.touch_instruction_while_pedal(Action::Cruise).as_deref(),
        Some("Hold gas and tap with a second finger")
    );
    assert_eq!(
        b.touch_instruction_while_pedal(Action::SteerLeft)
            .as_deref(),
        Some("Hold gas and flick left with a second finger")
    );
    // A command only the list has is named by its row, everywhere.
    assert_eq!(b.touch_instruction(Action::SpeedLimit).as_deref(), None);
    assert_eq!(b.touch_gesture_for(Action::SpeedLimit), None);
    assert_eq!(
        b.touch_noun(Action::SpeedLimit),
        "Posted speed limit from the three-finger tap list"
    );
    // The engine brake has a default slot; emptied, it is named by its
    // row in the list.
    assert_eq!(
        b.hint_touch_phrase("engine_brake").as_deref(),
        Some("a second-finger tap while holding brake")
    );
    b.set_touch_command(Gesture::LowerHoldTap, TouchCommand::Nothing);
    assert_eq!(
        b.hint_touch_phrase("engine_brake").as_deref(),
        Some("Engine brake from the three-finger tap list")
    );
    // Flick up moved elsewhere: cruise is the second-finger tap again.
    b.set_touch_command(Gesture::SwipeUp, run(Action::Fuel));
    assert_eq!(
        b.touch_instruction(Action::Cruise).as_deref(),
        Some("Hold gas and tap with a second finger")
    );
    assert_eq!(
        b.touch_instruction(Action::Fuel).as_deref(),
        Some("Flick up")
    );
    // A one-finger slot comes before a second-finger one.
    b.set_touch_command(Gesture::Tap, run(Action::Cruise));
    assert_eq!(b.touch_instruction(Action::Cruise).as_deref(), Some("Tap"));
}

#[test]
fn the_defaults_are_the_agreed_layout() {
    let b = KeyBindings::default();
    let on = |g| b.touch_command(g);
    assert_eq!(on(Gesture::UpperHoldTap), Some(run(Action::Cruise)));
    assert_eq!(on(Gesture::LowerHoldTap), Some(run(Action::EngineBrake)));
    assert_eq!(on(Gesture::LowerHoldDoubleTap), Some(TouchCommand::Nothing));
    assert_eq!(on(Gesture::UpperHoldDoubleTap), Some(TouchCommand::Nothing));
    assert_eq!(on(Gesture::UpperHoldSwipeUp), Some(run(Action::ShiftUp)));
    assert_eq!(
        on(Gesture::UpperHoldSwipeDown),
        Some(run(Action::ShiftDown))
    );
    assert_eq!(
        on(Gesture::UpperHoldSwipeLeft),
        Some(run(Action::SteerLeft))
    );
    assert_eq!(
        on(Gesture::UpperHoldSwipeRight),
        Some(run(Action::SteerRight))
    );
    assert_eq!(on(Gesture::MagicTap), Some(TouchCommand::Pause));
    assert_eq!(on(Gesture::Tap), Some(run(Action::Speed)));
    assert_eq!(on(Gesture::SwipeUp), Some(run(Action::CruiseUp)));
}

#[test]
fn fixed_gestures_are_not_slots() {
    let b = KeyBindings::default();
    for gesture in [
        Gesture::SecondSteerLeftBegan,
        Gesture::HoldEnded,
        Gesture::Escape,
        Gesture::Activate,
    ] {
        assert_eq!(b.touch_command(gesture), None, "{gesture:?}");
        assert_eq!(touch_gesture_name(gesture), None, "{gesture:?}");
    }
}

#[test]
fn only_a_hold_defaults_to_a_held_control() {
    for row in touch_rows() {
        let (gesture, command) = (&row.gesture, &row.default);
        assert!(command.runs_on(row.carry), "{gesture:?}");
        if !row.carry.holds() {
            assert!(TouchCommand::all().any(|c| c == *command), "{gesture:?}");
        }
    }
}

#[test]
fn moved_gestures_round_trip_through_settings() {
    let mut b = KeyBindings::default();
    b.set_touch_command(Gesture::Tap, run(Action::Fuel));
    b.set_touch_command(Gesture::MagicTap, TouchCommand::Nothing);
    b.set_touch_command(Gesture::LowerHoldSwipeUp, TouchCommand::Pause);
    b.set_touch_command(Gesture::SwipeDown, TouchCommand::CommandList);
    let mut settings = Settings::default();
    b.store(&mut settings);
    assert_eq!(
        settings.touch_bindings,
        "tap=fuel;swipe_down=command_list;magic_tap=none;bottom_hold_swipe_up=pause"
    );
    assert_eq!(KeyBindings::from_settings(&settings), b);
    // Back to the default clears the override.
    b.set_touch_command(Gesture::Tap, run(Action::Speed));
    b.set_touch_command(Gesture::MagicTap, TouchCommand::Pause);
    b.set_touch_command(Gesture::SwipeDown, run(Action::CruiseDown));
    b.reset_touch();
    assert!(b.is_default());
}

#[test]
fn held_controls_and_garbage_are_ignored_on_load() {
    let settings = Settings {
        touch_bindings: "tap=accelerate;swipe_up=teleport;wiggle=fuel;;two_finger_tap=fuel".into(),
        ..Settings::default()
    };
    let b = KeyBindings::from_settings(&settings);
    assert_eq!(b.touch_command(Gesture::Tap), Some(run(Action::Speed)));
    assert_eq!(
        b.touch_command(Gesture::SwipeUp),
        Some(run(Action::CruiseUp))
    );
    // Two-finger tap stops speech; its old slot entry (before 2026-11-16,
    // under a reused id) is dropped, so it keeps its default.
    assert_eq!(
        b.touch_command(Gesture::TwoFingerTap),
        Some(TouchCommand::StopSpeech)
    );
    assert!(b.is_default());
}

#[test]
fn a_moved_command_names_its_new_gesture() {
    let mut b = KeyBindings::default();
    assert_eq!(
        b.touch_spoken(Action::Cruise),
        Some("Gas hold, tap with a second finger")
    );
    b.set_touch_command(Gesture::UpperHoldTap, TouchCommand::Nothing);
    assert_eq!(b.touch_spoken(Action::Cruise), None);
    b.set_touch_command(Gesture::Tap, run(Action::Cruise));
    assert_eq!(b.touch_spoken(Action::Cruise), Some("Tap"));
}

#[test]
fn the_brake_hold_tap_defaults_to_the_engine_brake_and_keeps_a_saved_choice() {
    // Only moved slots are saved, so a file from before this default
    // has no entry for the slot and now gets the engine brake.
    let b = KeyBindings::from_settings(&Settings::default());
    assert_eq!(
        b.touch_command(Gesture::LowerHoldTap),
        Some(run(Action::EngineBrake))
    );
    assert_eq!(
        b.touch_instruction(Action::EngineBrake).as_deref(),
        Some("Hold the brake and tap with a second finger")
    );
    // A command the player put there stays.
    let saved = Settings {
        touch_bindings: "bottom_hold_tap=fuel".into(),
        ..Settings::default()
    };
    let b = KeyBindings::from_settings(&saved);
    assert_eq!(
        b.touch_command(Gesture::LowerHoldTap),
        Some(run(Action::Fuel))
    );
    assert_eq!(
        b.touch_instruction(Action::EngineBrake).as_deref(),
        None,
        "with the slot moved, only the command list has it"
    );
    // Nothing chosen from now on is saved, and survives a reload.
    let mut b = KeyBindings::default();
    b.set_touch_command(Gesture::LowerHoldTap, TouchCommand::Nothing);
    let mut settings = Settings::default();
    b.store(&mut settings);
    assert_eq!(settings.touch_bindings, "bottom_hold_tap=none");
    assert_eq!(
        KeyBindings::from_settings(&settings).touch_command(Gesture::LowerHoldTap),
        Some(TouchCommand::Nothing)
    );
}

/// Every gesture is a driving row, a fixed gesture with a reason, or a hold
/// that follows a row. A new gesture fails here until someone decides.
#[test]
fn every_gesture_is_a_row_fixed_or_follows_a_row() {
    for code in 0..64 {
        let Some(gesture) = Gesture::from_code(code) else {
            continue;
        };
        let rows = touch_rows().filter(|row| row.gesture == gesture).count();
        let fixed = table::FIXED.iter().any(|(g, _)| *g == gesture);
        let follows = table::FOLLOWS.iter().find(|(g, _)| *g == gesture);
        assert_eq!(
            usize::from(rows > 0) + usize::from(fixed) + usize::from(follows.is_some()),
            1,
            "{gesture:?} must be exactly one of: a row, fixed, following a row"
        );
        if let Some((_, row)) = follows {
            assert!(touch_row(*row).is_some_and(|row| row.carry.holds()));
        }
        assert!(rows <= 1, "{gesture:?} has {rows} driving rows");
    }
    // Saved ids are unique, and none is the stale two-finger tap slot.
    let mut ids: Vec<&str> = touch_rows().map(|row| row.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), touch_rows().count());
    assert!(!ids.contains(&"two_finger_tap"));
    // A hold carries a hold, the three-finger hold one without a lift;
    // every other row is a step.
    for row in touch_rows() {
        let carry = match row.gesture {
            Gesture::ThreeFingerHoldBegan => Carry::HoldWithoutLift,
            g if crate::touch::lifts(g) => Carry::Hold,
            _ => Carry::Step,
        };
        assert_eq!(row.carry, carry, "{:?}", row.gesture);
        assert_eq!(
            row.group.second_finger(),
            row.name.contains("second finger"),
            "{:?}",
            row.gesture
        );
    }
}

#[test]
fn the_fixed_wheel_gestures_default_to_what_they_did() {
    let b = KeyBindings::default();
    for (gesture, command) in [
        (Gesture::DoubleTap, TouchCommand::AnswerRoad),
        (Gesture::SwipeLeft, run(Action::SteerLeft)),
        (Gesture::SwipeRight, run(Action::SteerRight)),
        (Gesture::TwoFingerTap, TouchCommand::StopSpeech),
        (Gesture::TwoFingerSwipeUp, TouchCommand::Help),
        (Gesture::TwoFingerSwipeDown, TouchCommand::Pause),
        (Gesture::TwoFingerSwipeLeft, TouchCommand::PreviousMessage),
        (Gesture::TwoFingerSwipeRight, TouchCommand::NextMessage),
        (Gesture::RotateRight, TouchCommand::StartEngine),
        (Gesture::RotateLeft, TouchCommand::StopEngine),
        (Gesture::ThreeFingerTap, TouchCommand::CommandList),
        (Gesture::ThreeFingerSwipeLeft, run(Action::RadioTunePrev)),
        (Gesture::ThreeFingerSwipeRight, run(Action::RadioTuneNext)),
        (Gesture::HoldUpperBegan, run(Action::Accelerate)),
        (Gesture::HoldLowerBegan, run(Action::Brake)),
        (Gesture::HoldLeftBegan, run(Action::SteerLeft)),
        (Gesture::HoldRightBegan, run(Action::SteerRight)),
        (Gesture::DeepSwipeDownBegan, run(Action::EmergencyBrake)),
        (Gesture::StillHoldBegan, run(Action::Straighten)),
        (Gesture::HornHoldBegan, run(Action::Horn)),
    ] {
        assert_eq!(b.touch_command(gesture), Some(command), "{gesture:?}");
        assert_eq!(
            b.resolve(TouchLayer::Driving, gesture),
            Some(command),
            "{gesture:?}"
        );
        assert_eq!(b.resolve(TouchLayer::Menus, gesture), None, "{gesture:?}");
    }
    assert!(b.is_default());
}

#[test]
fn the_new_commands_save_and_load_by_their_ids() {
    for (command, id, label) in [
        (
            TouchCommand::AnswerRoad,
            "answer_road",
            "Take an exit, pull over or confirm arrival",
        ),
        (TouchCommand::StopSpeech, "stop_speech", "Stop speech"),
        (TouchCommand::Help, "help", "Driving help"),
        (
            TouchCommand::PreviousMessage,
            "previous_message",
            "Previous message",
        ),
        (TouchCommand::NextMessage, "next_message", "Next message"),
        (
            TouchCommand::StartEngine,
            "start_engine",
            "Start the engine",
        ),
        (TouchCommand::StopEngine, "stop_engine", "Stop the engine"),
    ] {
        assert_eq!(command.saved(), id);
        assert_eq!(TouchCommand::parse(id, Carry::Step), Some(command));
        assert_eq!(command.label(), label);
        assert!(TouchCommand::all().any(|c| c == command), "{id}");
    }
    let mut b = KeyBindings::default();
    b.set_touch_command(Gesture::Tap, TouchCommand::AnswerRoad);
    b.set_touch_command(Gesture::DoubleTap, run(Action::Speed));
    b.set_touch_command(Gesture::TwoFingerTap, TouchCommand::Help);
    b.set_touch_command(Gesture::RotateLeft, TouchCommand::Nothing);
    let mut settings = Settings::default();
    b.store(&mut settings);
    assert_eq!(
        settings.touch_bindings,
        "tap=answer_road;double_tap=speed;two_finger_single_tap=help;two_finger_turn_left=none"
    );
    assert_eq!(KeyBindings::from_settings(&settings), b);
    b.reset_touch();
    assert!(b.is_default());
}

/// Pause has two default gestures; the two-finger flick down names it, as
/// it did while it was fixed, until it moves.
#[test]
fn a_moved_pause_names_the_gesture_left() {
    let mut b = KeyBindings::default();
    assert_eq!(
        b.hint_touch_phrase("pause").as_deref(),
        Some("a two-finger flick down")
    );
    b.set_touch_command(Gesture::TwoFingerSwipeDown, run(Action::Fuel));
    assert_eq!(
        b.hint_touch_phrase("pause").as_deref(),
        Some("a two-finger double tap")
    );
    b.set_touch_command(Gesture::MagicTap, TouchCommand::Nothing);
    assert_eq!(
        b.hint_touch_phrase("pause").as_deref(),
        Some("a two-finger scrub"),
        "the scrub always pauses"
    );
    b.set_touch_command(Gesture::Tap, TouchCommand::Pause);
    assert_eq!(b.hint_touch_phrase("pause").as_deref(), Some("a tap"));
}

#[test]
fn a_moved_road_answer_names_its_new_gesture() {
    let mut b = KeyBindings::default();
    assert_eq!(
        b.touch_instruction(Action::TakeExit).as_deref(),
        Some("Double tap")
    );
    b.set_touch_command(Gesture::DoubleTap, run(Action::Speed));
    b.set_touch_command(Gesture::ThreeFingerSwipeUp, TouchCommand::AnswerRoad);
    assert_eq!(
        b.touch_instruction(Action::TakeExit).as_deref(),
        Some("Flick up with three fingers")
    );
    assert_eq!(
        b.hint_touch_phrase("take_exit").as_deref(),
        Some("a three-finger flick up")
    );
    // A gesture on Take exit itself comes first.
    b.set_touch_command(Gesture::Tap, run(Action::TakeExit));
    assert_eq!(b.hint_touch_phrase("take_exit").as_deref(), Some("a tap"));
    // Nothing answers the road: the command list's row names it.
    b.reset_touch();
    b.set_touch_command(Gesture::DoubleTap, TouchCommand::Nothing);
    assert_eq!(
        b.hint_touch_phrase("take_exit"),
        Some(format!(
            "{} from the three-finger tap list",
            Action::TakeExit.label()
        ))
    );
}

#[test]
fn a_moved_engine_turn_names_its_new_gesture() {
    let mut b = KeyBindings::default();
    b.set_touch_command(Gesture::RotateRight, TouchCommand::Nothing);
    b.set_touch_command(Gesture::ThreeFingerSwipeDown, TouchCommand::StartEngine);
    assert_eq!(
        b.hint_touch_phrase("engine").as_deref(),
        Some("a three-finger flick down")
    );
    assert_eq!(
        b.touch_instruction(Action::Engine).as_deref(),
        Some("Flick down with three fingers")
    );
}

#[test]
fn the_fixed_hints_follow_the_table() {
    let mut b = KeyBindings::default();
    for (hint, noun) in [
        ("stop_event_voice", "a two-finger tap"),
        ("pause", "a two-finger flick down"),
        ("help", "a two-finger flick up"),
        ("status_menu", "a three-finger tap then a double tap"),
    ] {
        assert_eq!(b.hint_touch_phrase(hint).as_deref(), Some(noun), "{hint}");
    }
    b.set_touch_command(Gesture::TwoFingerTap, TouchCommand::Nothing);
    b.set_touch_command(Gesture::ThreeFingerSwipeUp, TouchCommand::StopSpeech);
    b.set_touch_command(Gesture::TwoFingerSwipeUp, TouchCommand::Nothing);
    b.set_touch_command(Gesture::ThreeFingerTap, TouchCommand::Nothing);
    b.set_touch_command(Gesture::MagicTap, TouchCommand::CommandList);
    assert_eq!(
        b.hint_touch_phrase("stop_event_voice").as_deref(),
        Some("a three-finger flick up")
    );
    // The list moved to the two-finger double tap, and its name follows.
    assert_eq!(
        b.hint_touch_phrase("help").as_deref(),
        Some("Driving help from the two-finger double tap list")
    );
    assert_eq!(
        b.hint_touch_phrase("status_menu").as_deref(),
        Some("a two-finger double tap then a double tap")
    );
    assert_eq!(
        b.touch_instruction(Action::Status).as_deref(),
        Some("Double tap with two fingers, then double tap")
    );
}

/// With cruise off, the plain gesture on Raise the cruise target turns it
/// on, so it names cruise on wherever it sits.
#[test]
fn cruise_on_follows_raise_the_cruise_target() {
    let mut b = KeyBindings::default();
    b.set_touch_command(Gesture::SwipeUp, run(Action::Fuel));
    b.set_touch_command(Gesture::TwoFingerSwipeLeft, run(Action::CruiseUp));
    assert_eq!(
        b.touch_instruction(Action::Cruise).as_deref(),
        Some("Flick left with two fingers")
    );
    assert_eq!(
        b.hint_touch_phrase("cruise_set").as_deref(),
        Some("a two-finger flick left")
    );
}

#[test]
fn every_row_has_its_words() {
    for row in touch_rows() {
        assert!(!row.name.is_empty() && !row.short.is_empty());
        assert!(row.noun.starts_with("a "), "{:?}", row.gesture);
        assert!(
            row.instruction
                .chars()
                .next()
                .is_some_and(char::is_uppercase),
            "{:?}",
            row.gesture
        );
        assert_eq!(touch_gesture_name(row.gesture), Some(row.name));
        assert_eq!(touch_gesture_noun(row.gesture).as_deref(), Some(row.noun));
    }
}

/// The hold rows' saved ids, names and phrases are final wording.
#[test]
fn the_hold_rows_read_as_the_gestures_always_did() {
    let rows: Vec<(&str, &str, &str, &str)> = touch_rows()
        .filter(|row| row.carry.holds())
        .map(|row| (row.id, row.name, row.instruction, row.noun))
        .collect();
    assert_eq!(
        rows,
        vec![
            (
                "swipe_up_hold",
                "Swipe up and hold",
                "Swipe up and hold",
                "a swipe up and hold"
            ),
            (
                "swipe_down_hold",
                "Swipe down and hold",
                "Swipe down and hold",
                "a swipe down and hold"
            ),
            (
                "swipe_left_hold",
                "Swipe left and hold",
                "Swipe left and hold",
                "a swipe left and hold"
            ),
            (
                "swipe_right_hold",
                "Swipe right and hold",
                "Swipe right and hold",
                "a swipe right and hold"
            ),
            (
                "deep_swipe_down",
                "Deep swipe down",
                "Swipe down deep and hold",
                "a deep swipe down"
            ),
            (
                "still_hold",
                "Hold still",
                "Hold one finger still for half a second",
                "a still hold for half a second"
            ),
            (
                "two_finger_hold",
                "Two-finger hold",
                "Hold two fingers",
                "a two-finger hold"
            ),
        ]
    );
    let b = KeyBindings::default();
    assert_eq!(
        b.touch_instruction(Action::Accelerate).as_deref(),
        Some("Swipe up and hold")
    );
    assert_eq!(
        b.touch_gesture_for(Action::Brake).as_deref(),
        Some("a swipe down and hold")
    );
    assert_eq!(
        b.touch_gesture_for(Action::EmergencyBrake).as_deref(),
        Some("a deep swipe down")
    );
    assert_eq!(
        b.touch_gesture_for(Action::Horn).as_deref(),
        Some("a two-finger hold")
    );
    // Steering's flicks still come before its holds.
    assert_eq!(
        b.touch_gesture_for(Action::SteerLeft).as_deref(),
        Some("a flick left")
    );
}

#[test]
fn a_held_control_goes_only_on_a_hold_that_lifts() {
    let mut b = KeyBindings::default();
    for gesture in [
        Gesture::Tap,
        Gesture::ThreeFingerHoldBegan,
        Gesture::UpperHoldTap,
    ] {
        assert_eq!(
            b.set_touch_command(gesture, run(Action::Horn)),
            TouchSet::Refused {
                stranded: run(Action::Horn)
            },
            "{gesture:?}"
        );
    }
    assert!(b.is_default());
    assert_eq!(
        b.set_touch_command(Gesture::StillHoldBegan, run(Action::Brake)),
        TouchSet::Set
    );
    // A step still runs steering, one lane at a time.
    assert_eq!(
        b.set_touch_command(Gesture::Tap, run(Action::SteerLeft)),
        TouchSet::Set
    );
}

#[test]
fn gas_and_brake_swap_rather_than_lose_their_hold() {
    let mut b = KeyBindings::default();
    assert_eq!(
        b.set_touch_command(Gesture::HoldLowerBegan, run(Action::Accelerate)),
        TouchSet::Swapped {
            other: Gesture::HoldUpperBegan,
            stranded: run(Action::Brake),
        }
    );
    assert_eq!(
        b.touch_command(Gesture::HoldLowerBegan),
        Some(run(Action::Accelerate))
    );
    assert_eq!(
        b.touch_command(Gesture::HoldUpperBegan),
        Some(run(Action::Brake))
    );
    assert_eq!(
        b.touch_instruction(Action::Accelerate).as_deref(),
        Some("Swipe down and hold")
    );
    assert_eq!(
        b.touch_instruction(Action::Brake).as_deref(),
        Some("Swipe up and hold")
    );
    // Fuel has no hold to swap with, so Brake keeps its only hold.
    let before = b.clone();
    assert_eq!(
        b.set_touch_command(Gesture::HoldUpperBegan, run(Action::Fuel)),
        TouchSet::Refused {
            stranded: run(Action::Brake)
        }
    );
    assert_eq!(b, before);
    // With a second hold on Brake, either can move freely.
    assert_eq!(
        b.set_touch_command(Gesture::StillHoldBegan, run(Action::Brake)),
        TouchSet::Set
    );
    assert_eq!(
        b.set_touch_command(Gesture::HoldUpperBegan, run(Action::Fuel)),
        TouchSet::Set
    );
    // The swap takes the first hold, in screen order, that ran the command.
    let mut b = KeyBindings::default();
    b.set_touch_command(Gesture::StillHoldBegan, run(Action::Radio));
    b.set_touch_command(Gesture::HornHoldBegan, run(Action::Radio));
    assert_eq!(
        b.set_touch_command(Gesture::HoldUpperBegan, run(Action::Radio)),
        TouchSet::Swapped {
            other: Gesture::StillHoldBegan,
            stranded: run(Action::Accelerate),
        }
    );
    assert_eq!(
        b.touch_command(Gesture::HornHoldBegan),
        Some(run(Action::Radio))
    );
}

#[test]
fn a_saved_layout_without_gas_or_brake_gets_its_default_row_back() {
    let load = |saved: &str| {
        let settings = Settings {
            touch_bindings: saved.to_string(),
            ..Settings::default()
        };
        KeyBindings::from_settings(&settings)
    };
    let b = load("swipe_down_hold=fuel;tap=fuel");
    assert_eq!(
        b.touch_command(Gesture::HoldLowerBegan),
        Some(run(Action::Brake))
    );
    assert_eq!(b.touch_command(Gesture::Tap), Some(run(Action::Fuel)));
    // Restoring one can strand the other: both come back.
    let b = load("swipe_up_hold=fuel;swipe_down_hold=accelerate");
    assert!(b.is_default());
    // A swapped layout keeps both, and saves as it loaded.
    let b = load("swipe_up_hold=brake;swipe_down_hold=accelerate");
    assert_eq!(
        b.touch_command(Gesture::HoldUpperBegan),
        Some(run(Action::Brake))
    );
    let mut settings = Settings::default();
    b.store(&mut settings);
    assert_eq!(
        settings.touch_bindings,
        "swipe_up_hold=brake;swipe_down_hold=accelerate"
    );
    // A held control saved on a step, or on the three-finger hold, is dropped.
    let b = load("tap=horn;three_finger_hold=brake;two_finger_hold=radio");
    assert_eq!(b.touch_command(Gesture::Tap), Some(run(Action::Speed)));
    assert_eq!(
        b.touch_command(Gesture::ThreeFingerHoldBegan),
        Some(run(Action::Radio))
    );
    assert_eq!(
        b.touch_command(Gesture::HornHoldBegan),
        Some(run(Action::Radio))
    );
}

#[test]
fn the_hold_rows_round_trip_through_settings() {
    let mut b = KeyBindings::default();
    b.set_touch_command(Gesture::HoldLeftBegan, run(Action::Horn));
    b.set_touch_command(Gesture::DeepSwipeDownBegan, TouchCommand::Nothing);
    b.set_touch_command(Gesture::StillHoldBegan, run(Action::Fuel));
    b.set_touch_command(Gesture::HornHoldBegan, run(Action::Radio));
    b.set_touch_command(Gesture::HoldRightBegan, run(Action::EmergencyBrake));
    let mut settings = Settings::default();
    b.store(&mut settings);
    assert_eq!(
        settings.touch_bindings,
        "swipe_left_hold=horn;swipe_right_hold=emergency_brake;deep_swipe_down=none;\
         still_hold=fuel;two_finger_hold=radio"
    );
    assert_eq!(KeyBindings::from_settings(&settings), b);
    assert!(!b.touch_runs(run(Action::Straighten)));
}

#[test]
fn a_second_finger_follows_the_one_finger_hold() {
    assert_eq!(
        touch_follows(Gesture::SecondSteerLeftBegan),
        Gesture::HoldLeftBegan
    );
    assert_eq!(
        touch_follows(Gesture::SecondSteerRightBegan),
        Gesture::HoldRightBegan
    );
    assert_eq!(touch_follows(Gesture::Tap), Gesture::Tap);
}

#[test]
fn nothing_never_swaps_accelerate_or_brake() {
    for gesture in [Gesture::HoldUpperBegan, Gesture::HoldLowerBegan] {
        let mut b = KeyBindings::default();
        // A hold that runs Nothing is there to swap with, and still is not.
        assert_eq!(
            b.set_touch_command(Gesture::StillHoldBegan, TouchCommand::Nothing),
            TouchSet::Set
        );
        let stranded = b.touch_command(gesture).unwrap();
        let before = b.clone();
        assert_eq!(
            b.set_touch_command(gesture, TouchCommand::Nothing),
            TouchSet::Refused { stranded }
        );
        assert_eq!(b, before);
    }
}
