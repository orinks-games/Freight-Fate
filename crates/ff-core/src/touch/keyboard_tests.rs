use super::*;

fn event(finger: i64, kind: FingerKind, x: f32, y: f32) -> FingerEvent {
    FingerEvent {
        finger,
        kind,
        x,
        y,
        t: 0.0,
    }
}

/// How far down the screen the middle of keyboard row `row` is (0 is the
/// number row).
fn row_y(row: usize) -> f32 {
    KEYBOARD_TOP + (row as f32 + 0.5) / 5.0 * (1.0 - KEYBOARD_TOP)
}

/// The middle of the key `column` units in on row `row`.
fn at(row: usize, column: f32) -> (f32, f32) {
    ((column + 0.5) / ROW_UNITS, row_y(row))
}

/// A point on the text field, above the keyboard.
const FIELD: (f32, f32) = (0.5, 0.3);

#[test]
fn every_row_is_ten_keys_wide() {
    for layer in [Layer::Letters, Layer::Symbols] {
        for row in rows(layer) {
            let width: f32 = row.iter().map(|&(_, width)| width).sum();
            assert_eq!(width, ROW_UNITS, "{layer:?} {row:?}");
        }
    }
}

#[test]
fn the_letters_sit_where_the_system_keyboard_has_them() {
    let (x, y) = at(0, 6.0);
    assert_eq!(key_at(Layer::Letters, x, y), Cap::Char('7'));
    let (x, y) = at(1, 0.0);
    assert_eq!(key_at(Layer::Letters, x, y), Cap::Char('q'));
    let (x, y) = at(1, 9.0);
    assert_eq!(key_at(Layer::Letters, x, y), Cap::Char('p'));
    // The third row's end keys reach the screen's edges.
    assert_eq!(key_at(Layer::Letters, 0.0, row_y(2)), Cap::Char('a'));
    assert_eq!(key_at(Layer::Letters, 0.999, row_y(2)), Cap::Char('l'));
    let (x, y) = at(2, 5.5);
    assert_eq!(key_at(Layer::Letters, x, y), Cap::Char('h'));
    assert_eq!(key_at(Layer::Letters, 0.05, row_y(3)), Cap::Shift);
    assert_eq!(key_at(Layer::Letters, 0.95, row_y(3)), Cap::Delete);
    assert_eq!(key_at(Layer::Letters, 0.05, row_y(4)), Cap::Symbols);
    assert_eq!(key_at(Layer::Letters, 0.5, row_y(4)), Cap::Space);
    assert_eq!(key_at(Layer::Letters, 0.95, row_y(4)), Cap::Done);
    assert_eq!(key_at(Layer::Symbols, 0.05, row_y(4)), Cap::Letters);
    assert_eq!(key_at(Layer::Symbols, 0.95, row_y(3)), Cap::Delete);
}

#[test]
fn a_touch_off_the_screen_is_the_nearest_key() {
    assert_eq!(key_at(Layer::Letters, -0.2, -0.2), Cap::Field);
    assert_eq!(key_at(Layer::Letters, 1.2, 1.2), Cap::Done);
    assert_eq!(key_at(Layer::Letters, 1.0, KEYBOARD_TOP), Cap::Char('0'));
}

#[test]
fn the_keyboard_takes_the_bottom_of_the_screen_and_the_field_the_rest() {
    assert_eq!(key_at(Layer::Letters, 0.5, 0.0), Cap::Field);
    assert_eq!(key_at(Layer::Letters, 0.5, KEYBOARD_TOP - 0.01), Cap::Field);
    assert_eq!(key_at(Layer::Letters, 0.05, KEYBOARD_TOP), Cap::Char('1'));
    assert_eq!(key_at(Layer::Symbols, 0.5, 0.3), Cap::Field);
}

#[test]
fn the_field_names_itself_and_lifting_there_types_nothing() {
    let mut keyboard = TalkingKeyboard::default();
    let (x, y) = FIELD;
    assert_eq!(
        keyboard.touch(event(1, FingerKind::Down, x, y)),
        Some(Action::Name(Cap::Field))
    );
    assert_eq!(keyboard.touch(event(1, FingerKind::Up, x, y)), None);
    // Sliding off a key onto the field and lifting there types nothing.
    let (hx, hy) = at(2, 5.5);
    keyboard.touch(event(1, FingerKind::Down, hx, hy));
    keyboard.touch(event(1, FingerKind::Move, x, y));
    assert_eq!(keyboard.touch(event(1, FingerKind::Up, x, y)), None);
}

#[test]
fn flicks_move_the_cursor_and_only_one_finger_flicks_take_the_finger() {
    use crate::touch::Gesture as G;
    let cases = [
        (G::SwipeUp, Some(FieldFlick::Back), true),
        (G::SwipeDown, Some(FieldFlick::On), true),
        (G::TwoFingerSwipeLeft, Some(FieldFlick::Back), false),
        (G::TwoFingerSwipeRight, Some(FieldFlick::On), false),
        (G::SwipeLeft, None, false),
        (G::SwipeRight, None, false),
        (G::TwoFingerSwipeDown, None, false),
        (G::Escape, None, false),
    ];
    for (gesture, flick, takes) in cases {
        assert_eq!(FieldFlick::of(gesture), flick, "{gesture:?}");
        assert_eq!(takes_the_finger(gesture), takes, "{gesture:?}");
    }
}

#[test]
fn a_finger_that_flicked_off_a_key_types_nothing() {
    let mut keyboard = TalkingKeyboard::default();
    let (hx, hy) = at(2, 5.5);
    keyboard.touch(event(1, FingerKind::Down, hx, hy));
    // The shell lifts a flicking finger as a cancel.
    assert_eq!(keyboard.touch(event(1, FingerKind::Cancel, hx, hy)), None);
    assert_eq!(keyboard.explore(), Explore::Idle);
    assert_eq!(tap(&mut keyboard, hx, hy), Some(Action::Type('h')));
}

/// One row of [`explore_transitions`]: from, finger, kind, key under it,
/// to, step.
type ExploreRow = (Explore, i64, FingerKind, Cap, Explore, Option<Step>);

/// The finger's state machine, one row per transition.
#[test]
fn explore_transitions() {
    use Explore::{Gesture, Idle, Touching};
    let h = Cap::Char('h');
    let j = Cap::Char('j');
    let on_h = Touching { finger: 1, cap: h };
    let cases: &[ExploreRow] = &[
        (Idle, 1, FingerKind::Down, h, on_h, Some(Step::Touched(h))),
        (Idle, 1, FingerKind::Move, h, Idle, None),
        (Idle, 1, FingerKind::Up, h, Idle, None),
        (on_h, 1, FingerKind::Move, h, on_h, None),
        (
            on_h,
            1,
            FingerKind::Move,
            j,
            Touching { finger: 1, cap: j },
            Some(Step::Touched(j)),
        ),
        (on_h, 1, FingerKind::Up, j, Idle, Some(Step::Lifted(j))),
        (on_h, 1, FingerKind::Cancel, h, Idle, None),
        (
            on_h,
            2,
            FingerKind::Down,
            j,
            Gesture { down: 2 },
            Some(Step::Abandoned),
        ),
        (on_h, 2, FingerKind::Move, j, on_h, None),
        (on_h, 2, FingerKind::Up, j, on_h, None),
        (
            Gesture { down: 2 },
            3,
            FingerKind::Down,
            h,
            Gesture { down: 3 },
            None,
        ),
        (
            Gesture { down: 2 },
            1,
            FingerKind::Move,
            h,
            Gesture { down: 2 },
            None,
        ),
        (
            Gesture { down: 2 },
            1,
            FingerKind::Up,
            h,
            Gesture { down: 1 },
            None,
        ),
        (Gesture { down: 1 }, 2, FingerKind::Up, h, Idle, None),
        (
            Gesture { down: 2 },
            1,
            FingerKind::Cancel,
            h,
            Gesture { down: 1 },
            None,
        ),
    ];
    for &(from, finger, kind, cap, to, step) in cases {
        assert_eq!(
            from.next(finger, kind, cap),
            (to, step),
            "{from:?} + finger {finger} {kind:?} over {cap:?}"
        );
    }
}

#[test]
fn touch_slide_and_lift_types_the_last_key() {
    let mut keyboard = TalkingKeyboard::default();
    let (gx, gy) = at(2, 5.5 - 1.0);
    let (hx, hy) = at(2, 5.5);
    assert_eq!(
        keyboard.touch(event(1, FingerKind::Down, gx, gy)),
        Some(Action::Name(Cap::Char('g')))
    );
    assert_eq!(
        keyboard.touch(event(1, FingerKind::Move, hx, hy)),
        Some(Action::Name(Cap::Char('h')))
    );
    assert_eq!(keyboard.touch(event(1, FingerKind::Move, hx, hy)), None);
    assert_eq!(
        keyboard.touch(event(1, FingerKind::Up, hx, hy)),
        Some(Action::Type('h'))
    );
}

#[test]
fn a_second_finger_types_nothing() {
    let mut keyboard = TalkingKeyboard::default();
    let (hx, hy) = at(2, 5.5);
    keyboard.touch(event(1, FingerKind::Down, hx, hy));
    assert_eq!(keyboard.touch(event(2, FingerKind::Down, hx, hy)), None);
    assert_eq!(keyboard.touch(event(1, FingerKind::Up, hx, hy)), None);
    assert_eq!(keyboard.touch(event(2, FingerKind::Up, hx, hy)), None);
    assert_eq!(keyboard.explore(), Explore::Idle);
    // The next single finger types again.
    keyboard.touch(event(3, FingerKind::Down, hx, hy));
    assert_eq!(
        keyboard.touch(event(3, FingerKind::Up, hx, hy)),
        Some(Action::Type('h'))
    );
}

fn tap(keyboard: &mut TalkingKeyboard, x: f32, y: f32) -> Option<Action> {
    keyboard.touch(event(1, FingerKind::Down, x, y));
    keyboard.touch(event(1, FingerKind::Up, x, y))
}

#[test]
fn shift_raises_one_letter() {
    let mut keyboard = TalkingKeyboard::default();
    assert_eq!(
        tap(&mut keyboard, 0.05, row_y(3)),
        Some(Action::Shift(true))
    );
    let (hx, hy) = at(2, 5.5);
    assert_eq!(
        keyboard.touch(event(1, FingerKind::Down, hx, hy)),
        Some(Action::Name(Cap::Char('H')))
    );
    assert_eq!(
        keyboard.touch(event(1, FingerKind::Up, hx, hy)),
        Some(Action::Type('H'))
    );
    assert!(!keyboard.shift());
    assert_eq!(tap(&mut keyboard, hx, hy), Some(Action::Type('h')));
    // Shift twice is off again.
    tap(&mut keyboard, 0.05, row_y(3));
    assert_eq!(
        tap(&mut keyboard, 0.05, row_y(3)),
        Some(Action::Shift(false))
    );
}

#[test]
fn symbols_and_back() {
    let mut keyboard = TalkingKeyboard::default();
    assert_eq!(
        tap(&mut keyboard, 0.05, row_y(4)),
        Some(Action::Layer(Layer::Symbols))
    );
    // The numbers become what Shift gives them on a computer keyboard.
    let (x, y) = at(0, 6.0);
    assert_eq!(tap(&mut keyboard, x, y), Some(Action::Type('&')));
    // A symbol leaves the layer alone.
    assert_eq!(keyboard.layer(), Layer::Symbols);
    assert_eq!(
        tap(&mut keyboard, 0.05, row_y(4)),
        Some(Action::Layer(Layer::Letters))
    );
}

#[test]
fn space_delete_and_done() {
    let mut keyboard = TalkingKeyboard::default();
    assert_eq!(tap(&mut keyboard, 0.5, row_y(4)), Some(Action::Type(' ')));
    assert_eq!(tap(&mut keyboard, 0.95, row_y(3)), Some(Action::Delete));
    assert_eq!(tap(&mut keyboard, 0.95, row_y(4)), Some(Action::Done));
}

#[test]
fn only_flicks_up_and_down_and_gestures_of_more_fingers_pass_over_the_keys() {
    use crate::touch::Gesture as G;
    for gesture in [
        G::Tap,
        G::DoubleTap,
        G::SwipeLeft,
        G::SwipeRight,
        G::HoldUpperBegan,
        G::HoldEnded,
        G::StillHoldBegan,
    ] {
        assert!(!passes_over_keys(gesture), "{gesture:?}");
    }
    for gesture in [
        G::SwipeUp,
        G::SwipeDown,
        G::TwoFingerSwipeDown,
        G::TwoFingerSwipeUp,
        G::TwoFingerSwipeLeft,
        G::Escape,
        G::ThreeFingerTap,
        G::KeyboardConnected,
    ] {
        assert!(passes_over_keys(gesture), "{gesture:?}");
    }
}

/// One row of [`gate_transitions`]: from, event, stroke, to, what the
/// keyboard hears.
type GateRow = (Gate, FingerEvent, Stroke, Gate, Vec<FingerEvent>);

/// What the keyboard hears of the raw fingers, one row per transition.
#[test]
fn gate_transitions() {
    use FingerKind::{Cancel, Down, Move, Up};
    use Stroke::{Exploring, Flicking, Undecided};
    let ev = |finger, kind| event(finger, kind, 0.5, 0.8);
    let waiting = Gate::One {
        finger: 1,
        heard: false,
        held: Some(ev(1, Down)),
    };
    let moved = Gate::One {
        finger: 1,
        heard: false,
        held: Some(ev(1, Move)),
    };
    let heard = Gate::One {
        finger: 1,
        heard: true,
        held: None,
    };
    let heard_moving = Gate::One {
        finger: 1,
        heard: true,
        held: Some(ev(1, Move)),
    };
    let shut = Gate::Shut { down: 2 };
    let cases: &[GateRow] = &[
        // A finger landing is held back while it may be a flick...
        (Gate::Idle, ev(1, Down), Undecided, waiting, vec![]),
        (Gate::Idle, ev(1, Move), Exploring, Gate::Idle, vec![]),
        (Gate::Idle, ev(1, Up), Exploring, Gate::Idle, vec![]),
        (waiting, ev(1, Move), Undecided, moved, vec![]),
        (waiting, ev(1, Move), Flicking, moved, vec![]),
        // ...and lands where it is once it is finding a key.
        (waiting, ev(1, Move), Exploring, heard, vec![ev(1, Down)]),
        (heard, ev(1, Move), Exploring, heard, vec![ev(1, Move)]),
        (heard, ev(1, Move), Flicking, heard_moving, vec![]),
        // A flick lifting is never heard; a heard finger is let go of.
        (moved, ev(1, Up), Flicking, Gate::Idle, vec![]),
        (heard, ev(1, Up), Flicking, Gate::Idle, vec![ev(1, Cancel)]),
        // A quick tap is heard whole as it lifts.
        (
            waiting,
            ev(1, Up),
            Exploring,
            Gate::Idle,
            vec![ev(1, Down), ev(1, Up)],
        ),
        (heard, ev(1, Up), Exploring, Gate::Idle, vec![ev(1, Up)]),
        (
            heard,
            ev(1, Cancel),
            Exploring,
            Gate::Idle,
            vec![ev(1, Cancel)],
        ),
        (waiting, ev(1, Cancel), Exploring, Gate::Idle, vec![]),
        // A second finger shuts the keyboard out.
        (waiting, ev(2, Down), Exploring, shut, vec![]),
        (heard, ev(2, Down), Exploring, shut, vec![ev(1, Cancel)]),
        (heard, ev(2, Move), Exploring, heard, vec![]),
        (shut, ev(3, Down), Exploring, Gate::Shut { down: 3 }, vec![]),
        (shut, ev(1, Move), Exploring, shut, vec![]),
        (shut, ev(1, Up), Exploring, Gate::Shut { down: 1 }, vec![]),
        (
            Gate::Shut { down: 1 },
            ev(2, Up),
            Exploring,
            Gate::Idle,
            vec![],
        ),
    ];
    for (from, event, stroke, to, heard_now) in cases {
        assert_eq!(
            from.next(*event, *stroke),
            (*to, heard_now.clone()),
            "{from:?} + {event:?} as {stroke:?}"
        );
    }
}

#[test]
fn a_resting_finger_is_heard_once_it_is_exploring() {
    let held = event(1, FingerKind::Down, 0.5, 0.8);
    let waiting = Gate::One {
        finger: 1,
        heard: false,
        held: Some(held),
    };
    assert_eq!(waiting.settle(Stroke::Undecided), (waiting, vec![]));
    assert_eq!(waiting.settle(Stroke::Flicking), (waiting, vec![]));
    let (gate, heard) = waiting.settle(Stroke::Exploring);
    assert_eq!(heard, vec![held]);
    assert_eq!(gate.settle(Stroke::Exploring), (gate, vec![]));
    assert_eq!(gate.finger(), Some(1));
}
