use super::*;
use crate::bindings::{touch_row, touch_rows};

fn run(action: Action) -> TouchCommand {
    TouchCommand::Action(action)
}

/// A line naming the road's answer: today's literal, the new gesture once
/// it moves, nothing once no gesture answers.
fn exit_line(b: &KeyBindings) -> Option<String> {
    b.touch_line(
        run(Action::TakeExit),
        TouchForm::Opening,
        "Double tap to signal for the exit.",
        |gesture| format!("{gesture} to signal for the exit."),
    )
}

#[test]
fn the_default_layout_keeps_the_literal() {
    let b = KeyBindings::default();
    assert_eq!(
        exit_line(&b).as_deref(),
        Some("Double tap to signal for the exit.")
    );
    let line = b.touch_line(
        TouchCommand::AnswerRoad,
        TouchForm::Mid,
        "Stop at the scale, then double tap to check in.",
        |gesture| format!("Stop at the scale, then {gesture} to check in."),
    );
    assert_eq!(
        line.as_deref(),
        Some("Stop at the scale, then double tap to check in.")
    );
}

#[test]
fn a_moved_gesture_fills_the_template() {
    let mut b = KeyBindings::default();
    b.set_touch_command(Gesture::DoubleTap, TouchCommand::Nothing);
    b.set_touch_command(Gesture::ThreeFingerSwipeUp, TouchCommand::AnswerRoad);
    assert_eq!(
        exit_line(&b).as_deref(),
        Some("Flick up with three fingers to signal for the exit.")
    );
    let line = b.touch_line(
        TouchCommand::AnswerRoad,
        TouchForm::Mid,
        "Stop at the scale, then double tap to check in.",
        |gesture| format!("Stop at the scale, then {gesture} to check in."),
    );
    assert_eq!(
        line.as_deref(),
        Some("Stop at the scale, then flick up with three fingers to check in.")
    );
    assert_eq!(
        b.touch_words(TouchCommand::AnswerRoad, TouchForm::Noun)
            .as_deref(),
        Some("a three-finger flick up")
    );
}

/// Rule 4: no gesture, so the command list's row; no list either, so
/// nothing.
#[test]
fn a_command_with_no_gesture_names_the_list_or_nothing() {
    let mut b = KeyBindings::default();
    let label = Action::Rest.label();
    let group = crate::states::driving_menu_states::command_group_label(Action::Rest)
        .expect("Rest stop is on the list");
    assert_eq!(
        b.touch_words(run(Action::Rest), TouchForm::Opening),
        Some(format!(
            "Tap with three fingers and open {group} for {label}"
        ))
    );
    b.set_touch_command(Gesture::ThreeFingerTap, TouchCommand::Nothing);
    b.set_touch_command(Gesture::MagicTap, TouchCommand::CommandList);
    assert_eq!(
        b.touch_words(run(Action::Rest), TouchForm::Opening),
        Some(format!(
            "Double tap with two fingers and open {group} for {label}"
        ))
    );
    assert_eq!(
        b.touch_noun(Action::Rest),
        "Rest stop from the two-finger double tap list"
    );
    b.set_touch_command(Gesture::MagicTap, TouchCommand::Nothing);
    assert_eq!(b.touch_words(run(Action::Rest), TouchForm::Opening), None);
    b.set_touch_command(Gesture::TwoFingerSwipeUp, TouchCommand::Nothing);
    assert_eq!(b.touch_words(TouchCommand::Help, TouchForm::Noun), None);
}

/// The road's answer on no gesture: a prompt drops its instruction rather
/// than naming the list, while the noun (How to play) still says where it
/// is.
#[test]
fn the_road_answer_on_no_gesture_drops_the_prompt_but_keeps_the_noun() {
    let mut b = KeyBindings::default();
    b.set_touch_command(Gesture::DoubleTap, TouchCommand::Nothing);
    assert_eq!(exit_line(&b), None);
    for command in [TouchCommand::AnswerRoad, run(Action::TakeExit)] {
        assert_eq!(b.touch_words(command, TouchForm::Opening), None);
        assert_eq!(b.touch_words(command, TouchForm::Mid), None);
        assert!(b
            .touch_words_anywhere(command, TouchForm::Opening)
            .is_some());
    }
    let label = Action::TakeExit.label();
    assert_eq!(
        b.touch_words(run(Action::TakeExit), TouchForm::Noun),
        Some(format!("{label} from the three-finger tap list"))
    );
}

/// Stop speech on no gesture: its hint is left out, never "a two-finger
/// tap".
#[test]
fn stop_speech_on_no_gesture_leaves_its_hint_out() {
    let mut b = KeyBindings::default();
    b.set_touch_command(Gesture::TwoFingerTap, TouchCommand::Nothing);
    assert_eq!(b.hint_touch_phrase("stop_event_voice").as_deref(), Some(""));
}

#[test]
fn gas_and_brake_swapped_rename_the_second_finger_groups() {
    let mut b = KeyBindings::default();
    assert_eq!(
        b.group_label(TouchGroup::SecondFingerGas),
        "Second finger while holding gas"
    );
    b.set_touch_command(Gesture::HoldUpperBegan, run(Action::Brake));
    assert_eq!(
        b.touch_command(Gesture::HoldLowerBegan),
        Some(run(Action::Accelerate)),
        "the swap kept gas on a hold"
    );
    assert_eq!(
        b.group_label(TouchGroup::SecondFingerGas),
        "Second finger while holding brake"
    );
    assert_eq!(
        b.group_label(TouchGroup::SecondFingerBrake),
        "Second finger while holding gas"
    );
    let tap = touch_row(Gesture::UpperHoldTap).expect("a row");
    assert_eq!(b.row_name(tap), "Brake hold, tap with a second finger");
    assert_eq!(
        b.row_instruction(tap),
        "Hold the brake and tap with a second finger"
    );
    assert_eq!(b.row_noun(tap), "a second-finger tap while holding brake");
    // The lines that name gas and brake follow them.
    assert_eq!(
        b.touch_instruction(Action::Accelerate).as_deref(),
        Some("Swipe down and hold")
    );
    assert_eq!(
        b.touch_instruction(Action::Brake).as_deref(),
        Some("Swipe up and hold")
    );
    let line = b.touch_line(
        run(Action::Accelerate),
        TouchForm::Mid,
        "At air ready, swipe up and hold to release the parking brake and drive.",
        |gas| format!("At air ready, {gas} to release the parking brake and drive."),
    );
    assert_eq!(
        line.as_deref(),
        Some("At air ready, swipe down and hold to release the parking brake and drive.")
    );
}

#[test]
fn a_hold_running_something_else_names_the_group_by_its_swipe() {
    let mut b = KeyBindings::default();
    // Gas goes on the still hold, so the swipe up runs Straighten.
    b.set_touch_command(Gesture::StillHoldBegan, run(Action::Accelerate));
    b.set_touch_command(Gesture::HoldUpperBegan, run(Action::Straighten));
    assert_eq!(
        b.group_label(TouchGroup::SecondFingerGas),
        "Second finger during a swipe up and hold"
    );
    let flick = touch_row(Gesture::UpperHoldSwipeUp).expect("a row");
    assert_eq!(
        b.row_name(flick),
        "Swipe up and hold, flick up with a second finger"
    );
    assert_eq!(
        b.row_instruction(flick),
        "Swipe up and hold, then flick up with a second finger"
    );
    assert_eq!(
        b.group_label(TouchGroup::SecondFingerBrake),
        "Second finger while holding brake"
    );
    // Gas on the still hold reads after "hold".
    assert_eq!(
        b.hint_touch_phrase("accelerate").as_deref(),
        Some("one finger still")
    );
}

#[test]
fn moved_lane_flicks_are_named_one_by_one() {
    let mut b = KeyBindings::default();
    assert_eq!(b.lane_change_words(TouchForm::Opening), PairWords::Default);
    b.set_touch_command(Gesture::SwipeLeft, TouchCommand::Nothing);
    b.set_touch_command(Gesture::SwipeRight, TouchCommand::Nothing);
    b.set_touch_command(Gesture::TwoFingerTap, run(Action::SteerLeft));
    b.set_touch_command(Gesture::MagicTap, run(Action::SteerRight));
    assert_eq!(
        b.lane_change_words(TouchForm::Opening),
        PairWords::Moved(
            "Tap with two fingers to change lanes left, or double tap with two fingers to \
             change lanes right"
                .to_string()
        )
    );
    // With the double tap back on Pause, a second finger's flick right
    // while holding gas still changes lanes right.
    b.set_touch_command(Gesture::MagicTap, TouchCommand::Pause);
    assert_eq!(
        b.lane_change_words(TouchForm::Mid),
        PairWords::Moved(
            "tap with two fingers to change lanes left, or hold gas and flick right with a \
             second finger to change lanes right"
                .to_string()
        )
    );
}

#[test]
fn moved_steering_holds_are_named_one_by_one() {
    let mut b = KeyBindings::default();
    assert_eq!(b.steer_hold_words(TouchForm::Mid), PairWords::Default);
    b.set_touch_command(Gesture::HoldUpperBegan, run(Action::SteerLeft));
    b.set_touch_command(Gesture::HoldLeftBegan, run(Action::Accelerate));
    b.set_touch_command(Gesture::HoldLowerBegan, run(Action::SteerRight));
    b.set_touch_command(Gesture::HoldRightBegan, run(Action::Brake));
    assert_eq!(
        b.steer_hold_words(TouchForm::Mid),
        PairWords::Moved(
            "swipe up and hold to steer left, or swipe down and hold to steer right".to_string()
        )
    );
}

/// A held control on a moved hold names that hold, and "hold" is never
/// said twice.
#[test]
fn a_moved_hold_never_says_hold_twice() {
    let mut b = KeyBindings::default();
    assert_eq!(b.hint_touch_phrase("accelerate"), None);
    assert_eq!(b.hint_touch_phrase("brake"), None);
    b.set_touch_command(Gesture::HoldUpperBegan, run(Action::Brake));
    assert_eq!(
        b.hint_touch_phrase("accelerate").as_deref(),
        Some("a swipe down")
    );
    assert_eq!(
        b.hint_touch_phrase("brake").as_deref(),
        Some("a swipe up and hold")
    );
    b.set_touch_command(Gesture::HornHoldBegan, run(Action::EmergencyBrake));
    assert_eq!(
        b.hint_touch_phrase("emergency_brake"),
        None,
        "its default hold still runs it, so the table's words stand"
    );
    b.set_touch_command(Gesture::DeepSwipeDownBegan, TouchCommand::Nothing);
    assert_eq!(
        b.hint_touch_phrase("emergency_brake").as_deref(),
        Some("a two-finger hold")
    );
}

/// The guard: with every movable row on another command, no line the
/// helpers build names a default gesture for a command that gesture no
/// longer runs.
#[test]
fn no_helper_names_a_gesture_for_a_command_it_no_longer_runs() {
    let mut b = KeyBindings::default();
    let rows: Vec<&TouchRow> = touch_rows().collect();
    // Rotate the commands one row along within each carry, so every row
    // runs a command another row ran.
    for carry_holds in [false, true] {
        let same: Vec<&&TouchRow> = rows
            .iter()
            .filter(|row| row.carry.holds() == carry_holds)
            .filter(|row| !row.group.second_finger())
            .collect();
        let defaults: Vec<TouchCommand> = same.iter().map(|row| row.default).collect();
        for (i, row) in same.iter().enumerate() {
            let next = defaults[(i + 1) % defaults.len()];
            b.set_touch_command(row.gesture, next);
        }
    }
    let runs = |row: &TouchRow, command: TouchCommand| {
        let now = b.touch_command(row.gesture);
        now == Some(command)
            || now == Some(TouchCommand::CommandList)
            || matches!(
                (command, now),
                (
                    TouchCommand::Action(Action::TakeExit),
                    Some(TouchCommand::AnswerRoad)
                ) | (
                    TouchCommand::Action(Action::Engine),
                    Some(TouchCommand::StartEngine)
                ) | (
                    TouchCommand::Action(Action::Cruise),
                    Some(TouchCommand::Action(Action::CruiseUp))
                )
            )
    };
    for command in rows.iter().map(|row| row.default) {
        if command == TouchCommand::Nothing {
            continue;
        }
        let Some(words) = b.touch_words(command, TouchForm::Opening) else {
            continue;
        };
        // The longest instruction the words open with is the gesture named.
        let named = rows
            .iter()
            .filter(|row| words.starts_with(b.row_instruction(row).as_ref()))
            .max_by_key(|row| b.row_instruction(row).len())
            .unwrap_or_else(|| panic!("{command:?}: {words:?} names no gesture"));
        assert!(
            runs(named, command),
            "{command:?}: {words:?} names {}, which runs {:?}",
            named.name,
            b.touch_command(named.gesture)
        );
    }
}
