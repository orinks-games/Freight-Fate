//! The talking keyboard in a text field: the game's own on-screen keyboard
//! for Android with TalkBack suspended. The field takes raw fingers, names
//! each key a finger reaches, and acts on the key it lifts from. The shell
//! only sends fingers on Android, so these hand them over directly.

use std::cell::RefCell;
use std::rc::Rc;

use ff_core::touch::keyboard::KEYBOARD_TOP;
use ff_core::touch::{FingerEvent, FingerKind};
use freight_fate::app::testing::TestApp;
use freight_fate::states::base::InputEvent;
use freight_fate::states::text_entry::{force_talking_keyboard, TextEntryState};
use freight_fate::touch::Gesture;

fn finger(app: &mut TestApp, id: i64, kind: FingerKind, (x, y): (f32, f32)) {
    app.handle_event(&InputEvent::Finger(FingerEvent {
        finger: id,
        kind,
        x,
        y,
        t: 0.0,
    }));
}

/// The middle of the key `column` key widths in on `row` (0 is the top).
/// The third row starts with a key one and a half wide.
fn key(row: usize, column: f32) -> (f32, f32) {
    ((column + 0.5) / 10.0, row_y(row))
}

/// How far down the screen keyboard row `row` is: the keyboard takes the
/// bottom of the screen, under the text field.
fn row_y(row: usize) -> f32 {
    KEYBOARD_TOP + (row as f32 + 0.5) / 5.0 * (1.0 - KEYBOARD_TOP)
}

const G: (usize, f32) = (2, 4.5);
const H: (usize, f32) = (2, 5.5);
const I: (usize, f32) = (1, 7.0);
const SHIFT: (usize, f32) = (3, 0.0);
const DELETE: (usize, f32) = (3, 9.0);
const DONE: (usize, f32) = (4, 9.0);
const FIELD: (f32, f32) = (0.5, 0.3);

fn tap(app: &mut TestApp, at: (f32, f32)) {
    finger(app, 1, FingerKind::Down, at);
    finger(app, 1, FingerKind::Up, at);
}

fn tap_key(app: &mut TestApp, (row, column): (usize, f32)) {
    tap(app, key(row, column));
}

fn field(confirmed: Rc<RefCell<Option<String>>>) -> TextEntryState {
    TextEntryState::new("Name", "Name", move |_, text| {
        *confirmed.borrow_mut() = Some(text.to_string());
    })
}

fn typed(app: &TestApp) -> String {
    let state = app.state().unwrap();
    let state = state.borrow();
    state
        .as_any()
        .downcast_ref::<TextEntryState>()
        .unwrap()
        .name()
}

#[test]
fn sliding_names_each_key_and_lifting_types_the_last() {
    let mut app = TestApp::new();
    app.push_state(field(Rc::default()));
    app.clear_speech();
    finger(&mut app, 1, FingerKind::Down, key(G.0, G.1));
    finger(&mut app, 1, FingerKind::Move, key(H.0, H.1));
    // Still on h: said once.
    finger(&mut app, 1, FingerKind::Move, key(H.0, H.1 + 0.2));
    assert_eq!(app.main_lines(), vec!["g", "h"]);
    assert_eq!(typed(&app), "");
    finger(&mut app, 1, FingerKind::Up, key(H.0, H.1));
    assert_eq!(typed(&app), "h");
    assert_eq!(app.main_lines().last().unwrap(), "h");
    tap_key(&mut app, I);
    assert_eq!(typed(&app), "hi");
    app.shutdown();
}

#[test]
fn a_second_finger_types_nothing() {
    let mut app = TestApp::new();
    app.push_state(field(Rc::default()));
    finger(&mut app, 1, FingerKind::Down, key(H.0, H.1));
    finger(&mut app, 2, FingerKind::Down, key(G.0, G.1));
    finger(&mut app, 2, FingerKind::Up, key(G.0, G.1));
    finger(&mut app, 1, FingerKind::Up, key(H.0, H.1));
    assert_eq!(typed(&app), "");
    tap_key(&mut app, H);
    assert_eq!(typed(&app), "h");
    app.shutdown();
}

#[test]
fn shift_delete_and_done() {
    let confirmed = Rc::new(RefCell::new(None));
    let mut app = TestApp::new();
    app.push_state(field(confirmed.clone()));
    app.clear_speech();
    tap_key(&mut app, SHIFT);
    assert_eq!(app.main_lines(), vec!["Shift", "Shift on"]);
    app.clear_speech();
    finger(&mut app, 1, FingerKind::Down, key(H.0, H.1));
    assert_eq!(app.main_lines(), vec!["cap h"]);
    finger(&mut app, 1, FingerKind::Up, key(H.0, H.1));
    tap_key(&mut app, I);
    tap_key(&mut app, I);
    assert_eq!(typed(&app), "Hii");
    app.clear_speech();
    tap_key(&mut app, DELETE);
    assert_eq!(app.main_lines(), vec!["Delete", "Deleted i. Hi"]);
    assert_eq!(typed(&app), "Hi");
    tap_key(&mut app, DONE);
    assert_eq!(confirmed.borrow().as_deref(), Some("Hi"));
    app.shutdown();
}

#[test]
fn a_finger_left_down_as_the_game_lost_focus_does_not_block_typing() {
    let mut app = TestApp::new();
    app.push_state(field(Rc::default()));
    finger(&mut app, 1, FingerKind::Down, key(H.0, H.1));
    app.handle_event(&InputEvent::WindowFocusLost);
    tap_key(&mut app, G);
    assert_eq!(typed(&app), "g");
    app.shutdown();
}

#[test]
fn the_help_reads_as_one_clean_paragraph() {
    use freight_fate::states::text_entry::TALKING_KEYBOARD_HELP;
    assert!(!TALKING_KEYBOARD_HELP.contains("  "));
    assert!(TALKING_KEYBOARD_HELP.contains("numbers along the top"));
}

#[test]
fn touching_the_field_reads_it_and_flicks_on_it_move_the_cursor() {
    force_talking_keyboard(true);
    let mut app = TestApp::new();
    app.push_state(field(Rc::default()));
    tap(&mut app, FIELD);
    tap_key(&mut app, H);
    tap_key(&mut app, I);
    app.clear_speech();
    // A touch on the field reads it.
    tap(&mut app, FIELD);
    assert_eq!(app.main_lines(), vec!["Name, hi"]);
    app.clear_speech();
    // Flick up: back one character at a time, to the beginning.
    app.dispatch_gesture(Gesture::SwipeUp);
    app.dispatch_gesture(Gesture::SwipeUp);
    app.dispatch_gesture(Gesture::SwipeUp);
    assert_eq!(
        app.main_lines(),
        vec!["i", "h, beginning of field", "Beginning of field"]
    );
    // Typing goes in at the cursor.
    tap_key(&mut app, G);
    assert_eq!(typed(&app), "ghi");
    app.clear_speech();
    tap(&mut app, FIELD);
    app.clear_speech();
    app.dispatch_gesture(Gesture::SwipeDown);
    app.dispatch_gesture(Gesture::SwipeDown);
    app.dispatch_gesture(Gesture::SwipeDown);
    assert_eq!(
        app.main_lines(),
        vec!["h", "i, end of field", "End of field"]
    );
    force_talking_keyboard(false);
    app.shutdown();
}

#[test]
fn a_flick_across_the_keys_moves_the_cursor_and_types_nothing() {
    force_talking_keyboard(true);
    let mut app = TestApp::new();
    app.push_state(field(Rc::default()));
    tap_key(&mut app, H);
    tap_key(&mut app, I);
    app.clear_speech();
    // The shell lifts a flicking finger as a cancel, then sends the flick.
    finger(&mut app, 1, FingerKind::Down, key(G.0, G.1));
    finger(&mut app, 1, FingerKind::Cancel, key(I.0, I.1));
    app.dispatch_gesture(Gesture::SwipeUp);
    assert_eq!(typed(&app), "hi");
    assert_eq!(app.main_lines(), vec!["g", "i"]);
    force_talking_keyboard(false);
    app.shutdown();
}
