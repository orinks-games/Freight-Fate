//! The talking keyboard: the game's own on-screen keyboard for a text field
//! on a phone whose screen reader is suspended.
//!
//! With TalkBack suspended the system keyboard says nothing, and the game
//! cannot hear which of its keys a finger is on: that keyboard is another
//! app. So the game lays out its own, in the system keyboard's QWERTY rows,
//! across the bottom of the screen where that keyboard sits, with the text
//! field above it. A finger down names the key under it, sliding names each
//! key it moves onto, and lifting types the last one, the way TalkBack
//! types; lifting on the field types nothing. A second finger landing types
//! nothing, so the two-finger gestures (help, cancel) still work over the
//! keys.
//!
//! [`Gate`] decides what the keyboard hears of the raw fingers (nothing of a
//! flick), [`Explore`] is the finger's state machine and [`TalkingKeyboard`]
//! the keyboard around it: which layer is up and whether Shift is on. Neither
//! speaks; the text field says what each [`Action`] means. Positions are
//! fractions of the screen, `0.0` to `1.0` from the top left, so the layout
//! is the same on every screen and either way up.

use super::recognizer::Stroke;
use super::{FingerEvent, FingerKind};

/// One key on the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cap {
    /// A key that types its character (letters are kept lower case; Shift
    /// raises the next one).
    Char(char),
    Space,
    /// Raises the next letter typed.
    Shift,
    /// Swaps the letters for the numbers and symbols.
    Symbols,
    /// Swaps the numbers and symbols back for the letters.
    Letters,
    Delete,
    /// Confirms the field, as Enter does.
    Done,
    /// Not a key: the text field above the keyboard. Touching it reads what
    /// is typed.
    Field,
}

/// Which set of keys is up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Layer {
    #[default]
    Letters,
    Symbols,
}

/// A row: each key with its width, the widths of a row adding up to
/// [`ROW_UNITS`].
type Row = &'static [(Cap, f32)];

/// Every row is this many key widths across.
const ROW_UNITS: f32 = 10.0;

/// Where the keyboard's top edge is, as a fraction of the screen from the
/// top: it takes the bottom 35%, about what the phone's own keyboard takes
/// with its number row. Above it is the text field.
pub const KEYBOARD_TOP: f32 = 0.65;

use Cap::{Char as C, Delete, Done, Letters, Shift, Space, Symbols};

/// The letters, as the system keyboard sets them out, under a row of
/// numbers. The third row is half a key in at each end on that keyboard;
/// here its end keys take the gap, so the edge of the screen is always a
/// key.
const LETTERS: [Row; 5] = [
    &[
        (C('1'), 1.0),
        (C('2'), 1.0),
        (C('3'), 1.0),
        (C('4'), 1.0),
        (C('5'), 1.0),
        (C('6'), 1.0),
        (C('7'), 1.0),
        (C('8'), 1.0),
        (C('9'), 1.0),
        (C('0'), 1.0),
    ],
    &[
        (C('q'), 1.0),
        (C('w'), 1.0),
        (C('e'), 1.0),
        (C('r'), 1.0),
        (C('t'), 1.0),
        (C('y'), 1.0),
        (C('u'), 1.0),
        (C('i'), 1.0),
        (C('o'), 1.0),
        (C('p'), 1.0),
    ],
    &[
        (C('a'), 1.5),
        (C('s'), 1.0),
        (C('d'), 1.0),
        (C('f'), 1.0),
        (C('g'), 1.0),
        (C('h'), 1.0),
        (C('j'), 1.0),
        (C('k'), 1.0),
        (C('l'), 1.5),
    ],
    &[
        (Shift, 1.5),
        (C('z'), 1.0),
        (C('x'), 1.0),
        (C('c'), 1.0),
        (C('v'), 1.0),
        (C('b'), 1.0),
        (C('n'), 1.0),
        (C('m'), 1.0),
        (Delete, 1.5),
    ],
    &[
        (Symbols, 1.5),
        (C(','), 1.0),
        (Space, 5.0),
        (C('.'), 1.0),
        (Done, 1.5),
    ],
];

/// The symbols, in the same rows: the top row has what Shift gives each
/// number on a computer keyboard, and Delete and Done are where they are on
/// the letters.
const SYMBOLS: [Row; 5] = [
    &[
        (C('!'), 1.0),
        (C('@'), 1.0),
        (C('#'), 1.0),
        (C('$'), 1.0),
        (C('%'), 1.0),
        (C('^'), 1.0),
        (C('&'), 1.0),
        (C('*'), 1.0),
        (C('('), 1.0),
        (C(')'), 1.0),
    ],
    &[
        (C('-'), 1.0),
        (C('_'), 1.0),
        (C('='), 1.0),
        (C('+'), 1.0),
        (C('['), 1.0),
        (C(']'), 1.0),
        (C('{'), 1.0),
        (C('}'), 1.0),
        (C('\\'), 1.0),
        (C('|'), 1.0),
    ],
    &[
        (C('\''), 1.5),
        (C('"'), 1.0),
        (C(':'), 1.0),
        (C(';'), 1.0),
        (C('<'), 1.0),
        (C('>'), 1.0),
        (C('/'), 1.0),
        (C('?'), 1.0),
        (C('`'), 1.5),
    ],
    &[
        (C('~'), 1.5),
        (C('€'), 1.0),
        (C('£'), 1.0),
        (C('¥'), 1.0),
        (C('¢'), 1.0),
        (C('°'), 1.0),
        (C('•'), 1.0),
        (C('×'), 1.0),
        (Delete, 1.5),
    ],
    &[
        (Letters, 1.5),
        (C(','), 1.0),
        (Space, 5.0),
        (C('.'), 1.0),
        (Done, 1.5),
    ],
];

fn rows(layer: Layer) -> &'static [Row; 5] {
    match layer {
        Layer::Letters => &LETTERS,
        Layer::Symbols => &SYMBOLS,
    }
}

/// The key at `x`, `y` (fractions of the screen from the top left), or
/// [`Cap::Field`] above the keyboard. A point off the screen counts as the
/// nearest edge.
pub fn key_at(layer: Layer, x: f32, y: f32) -> Cap {
    let y = y.clamp(0.0, 1.0);
    if y < KEYBOARD_TOP {
        return Cap::Field;
    }
    let rows = rows(layer);
    let down = (y - KEYBOARD_TOP) / (1.0 - KEYBOARD_TOP);
    let row_index = ((down * rows.len() as f32) as usize).min(rows.len() - 1);
    let row = rows[row_index];
    let across = x.clamp(0.0, 1.0) * ROW_UNITS;
    let mut edge = 0.0;
    for &(cap, width) in row {
        edge += width;
        if across < edge {
            return cap;
        }
    }
    row[row.len() - 1].0
}

/// One finger's exploration of the keys.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Explore {
    /// No finger is down.
    #[default]
    Idle,
    /// One finger is down on `cap`; lifting it types `cap`.
    Touching { finger: i64, cap: Cap },
    /// A second finger landed: a gesture, not typing. Nothing is typed
    /// until every one of the `down` fingers has lifted.
    Gesture { down: u8 },
}

/// What a finger event does to [`Explore`], given the key under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The finger is on a key it was not on a moment ago: name it.
    Touched(Cap),
    /// The finger lifted on this key: type it.
    Lifted(Cap),
    /// A second finger landed on a touching finger: nothing is typed.
    Abandoned,
}

impl Explore {
    /// The next state after `kind` from `finger`, whose position is over
    /// `cap`, and what the player should hear of it.
    pub fn next(self, finger: i64, kind: FingerKind, cap: Cap) -> (Explore, Option<Step>) {
        use Explore::{Gesture, Idle, Touching};
        match (self, kind) {
            (Idle, FingerKind::Down) => (Touching { finger, cap }, Some(Step::Touched(cap))),
            // A finger the machine never saw land (it was down before the
            // field opened) is ignored until it lifts.
            (Idle, _) => (Idle, None),
            (
                Touching {
                    finger: f,
                    cap: was,
                },
                FingerKind::Move,
            ) if f == finger => {
                let step = (cap != was).then_some(Step::Touched(cap));
                (Touching { finger, cap }, step)
            }
            (Touching { finger: f, .. }, FingerKind::Up) if f == finger => {
                (Idle, Some(Step::Lifted(cap)))
            }
            (Touching { finger: f, .. }, FingerKind::Cancel) if f == finger => (Idle, None),
            (Touching { .. }, FingerKind::Down) => (Gesture { down: 2 }, Some(Step::Abandoned)),
            (state @ Touching { .. }, _) => (state, None),
            (Gesture { down }, FingerKind::Down) => (
                Gesture {
                    down: down.saturating_add(1),
                },
                None,
            ),
            (Gesture { down }, FingerKind::Up | FingerKind::Cancel) => match down {
                0 | 1 => (Idle, None),
                down => (Gesture { down: down - 1 }, None),
            },
            (state @ Gesture { .. }, FingerKind::Move) => (state, None),
        }
    }
}

/// What the keyboard hears of the raw fingers: the shell's filter between
/// the screen and [`TalkingKeyboard`], the way TalkBack waits to see whether
/// a touch is a gesture before it reads what is under the finger.
///
/// A finger is held back while the recognizer's [`Stroke`] says it may be
/// a flick up or down, then handed over where it is once it is plainly
/// finding a key (resting, sliding sideways, or slow). A flick up or down
/// that lifts is never heard, so it names no key, buzzes nothing and types
/// nothing; a quick tap is heard whole as it lifts and types its key. A
/// second finger shuts the keyboard out until every finger is up, so the
/// gestures of two and more fingers do not name keys either.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Gate {
    /// No finger is down.
    #[default]
    Idle,
    /// One finger is down. `heard`: the keyboard has had its Down. `held`:
    /// its latest event the keyboard has not had yet.
    One {
        finger: i64,
        heard: bool,
        held: Option<FingerEvent>,
    },
    /// A second finger landed: the keyboard hears nothing until all `down`
    /// fingers have lifted.
    Shut { down: u8 },
}

impl Gate {
    /// The next state after `event`, whose finger the recognizer now calls
    /// `stroke` (for a lift: [`Stroke::Flicking`] if it ended a flick up or
    /// down), and the events the keyboard hears of it.
    pub fn next(self, event: FingerEvent, stroke: Stroke) -> (Gate, Vec<FingerEvent>) {
        let as_kind = |kind| FingerEvent { kind, ..event };
        match (self, event.kind) {
            (Gate::Idle, FingerKind::Down) => Gate::One {
                finger: event.finger,
                heard: false,
                held: Some(event),
            }
            .settle(stroke),
            (Gate::Idle, _) => (Gate::Idle, Vec::new()),
            (Gate::One { finger, heard, .. }, FingerKind::Down) => {
                let cancel = FingerEvent {
                    finger,
                    ..as_kind(FingerKind::Cancel)
                };
                (
                    Gate::Shut { down: 2 },
                    heard.then_some(cancel).into_iter().collect(),
                )
            }
            (Gate::One { finger, heard, .. }, FingerKind::Move) if finger == event.finger => {
                Gate::One {
                    finger,
                    heard,
                    held: Some(event),
                }
                .settle(stroke)
            }
            (Gate::One { finger, heard, .. }, FingerKind::Up) if finger == event.finger => {
                let heard_now = match (heard, stroke) {
                    (false, Stroke::Flicking) => Vec::new(),
                    (true, Stroke::Flicking) => vec![as_kind(FingerKind::Cancel)],
                    (true, _) => vec![event],
                    (false, _) => vec![as_kind(FingerKind::Down), event],
                };
                (Gate::Idle, heard_now)
            }
            (Gate::One { finger, heard, .. }, FingerKind::Cancel) if finger == event.finger => {
                (Gate::Idle, heard.then_some(event).into_iter().collect())
            }
            (state @ Gate::One { .. }, _) => (state, Vec::new()),
            (Gate::Shut { down }, FingerKind::Down) => (
                Gate::Shut {
                    down: down.saturating_add(1),
                },
                Vec::new(),
            ),
            (Gate::Shut { down }, FingerKind::Up | FingerKind::Cancel) => match down {
                0 | 1 => (Gate::Idle, Vec::new()),
                down => (Gate::Shut { down: down - 1 }, Vec::new()),
            },
            (state @ Gate::Shut { .. }, FingerKind::Move) => (state, Vec::new()),
        }
    }

    /// Let time pass with the finger where it is: once the recognizer calls
    /// it [`Stroke::Exploring`], the keyboard hears it, landing where it is
    /// now if the keyboard has not heard it land.
    pub fn settle(self, stroke: Stroke) -> (Gate, Vec<FingerEvent>) {
        match self {
            Gate::One {
                finger,
                heard,
                held: Some(event),
            } if stroke == Stroke::Exploring => {
                let kind = if heard {
                    FingerKind::Move
                } else {
                    FingerKind::Down
                };
                (
                    Gate::One {
                        finger,
                        heard: true,
                        held: None,
                    },
                    vec![FingerEvent { kind, ..event }],
                )
            }
            state => (state, Vec::new()),
        }
    }

    /// The finger the gate is waiting on, if one is down alone.
    pub fn finger(self) -> Option<i64> {
        match self {
            Gate::One { finger, .. } => Some(finger),
            _ => None,
        }
    }
}

/// What the keyboard asks of its text field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// A finger is on this key: name it. A letter comes raised while Shift
    /// is on.
    Name(Cap),
    /// Type this character at the cursor.
    Type(char),
    /// Delete the character before the cursor.
    Delete,
    /// Confirm the field.
    Done,
    /// Shift turned on or off.
    Shift(bool),
    /// The other set of keys is up.
    Layer(Layer),
}

/// Which way a flick moves the cursor while the talking keyboard is up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldFlick {
    /// A flick up: back one character, as TalkBack moves.
    Back,
    /// A flick down: on one character.
    On,
}

impl FieldFlick {
    /// The cursor step `gesture` makes, wherever on the screen it starts:
    /// one finger flicked up or down, or two flicked left or right.
    pub fn of(gesture: super::Gesture) -> Option<Self> {
        use super::Gesture as G;
        match gesture {
            G::SwipeUp | G::TwoFingerSwipeLeft => Some(Self::Back),
            G::SwipeDown | G::TwoFingerSwipeRight => Some(Self::On),
            _ => None,
        }
    }
}

/// Whether `gesture` is a one-finger flick that passes over the keys: the
/// finger that made it was flicking, not finding a key, so lifting it types
/// nothing.
pub fn takes_the_finger(gesture: super::Gesture) -> bool {
    matches!(gesture, super::Gesture::SwipeUp | super::Gesture::SwipeDown)
}

/// The keyboard: the finger, the layer that is up, and Shift.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TalkingKeyboard {
    explore: Explore,
    layer: Layer,
    shift: bool,
}

impl TalkingKeyboard {
    pub fn layer(&self) -> Layer {
        self.layer
    }

    pub fn shift(&self) -> bool {
        self.shift
    }

    pub fn explore(&self) -> Explore {
        self.explore
    }

    /// Forget a finger that will never lift here (the game left the
    /// screen with it down); nothing is typed.
    pub fn lift_all(&mut self) {
        self.explore = Explore::Idle;
    }

    /// One finger event, its position in fractions of the screen.
    pub fn touch(&mut self, event: FingerEvent) -> Option<Action> {
        let cap = key_at(self.layer, event.x, event.y);
        let (explore, step) = self.explore.next(event.finger, event.kind, cap);
        self.explore = explore;
        match step? {
            Step::Touched(cap) => Some(Action::Name(self.raised(cap))),
            Step::Abandoned | Step::Lifted(Cap::Field) => None,
            Step::Lifted(cap) => Some(self.press(cap)),
        }
    }

    /// `cap` as it would type now: a letter raised while Shift is on.
    fn raised(&self, cap: Cap) -> Cap {
        match cap {
            Cap::Char(ch) if self.shift => Cap::Char(ch.to_uppercase().next().unwrap_or(ch)),
            cap => cap,
        }
    }

    fn press(&mut self, cap: Cap) -> Action {
        match self.raised(cap) {
            Cap::Char(ch) => {
                if ch.is_alphabetic() {
                    self.shift = false;
                }
                Action::Type(ch)
            }
            Cap::Space => Action::Type(' '),
            Cap::Shift => {
                self.shift = !self.shift;
                Action::Shift(self.shift)
            }
            Cap::Symbols => {
                self.layer = Layer::Symbols;
                Action::Layer(Layer::Symbols)
            }
            Cap::Letters => {
                self.layer = Layer::Letters;
                Action::Layer(Layer::Letters)
            }
            Cap::Delete => Action::Delete,
            Cap::Done => Action::Done,
            // [`Self::touch`] never presses the field.
            Cap::Field => Action::Name(Cap::Field),
        }
    }
}

/// Whether `gesture` still reaches the field while the talking keyboard is
/// up. One finger is typing, so only the flicks up and down (which move the
/// cursor anywhere, see [`FieldFlick::of`] and [`takes_the_finger`]), the
/// gestures of two or more fingers (help, cancel, review, reading the field
/// back, stopping speech) and a keyboard arriving or leaving get through.
pub fn passes_over_keys(gesture: super::Gesture) -> bool {
    use super::Gesture as G;
    matches!(
        gesture,
        G::SwipeUp
            | G::SwipeDown
            | G::TwoFingerTap
            | G::MagicTap
            | G::TwoFingerSwipeUp
            | G::TwoFingerSwipeDown
            | G::TwoFingerSwipeLeft
            | G::TwoFingerSwipeRight
            | G::ThreeFingerTap
            | G::ThreeFingerSwipeUp
            | G::ThreeFingerSwipeDown
            | G::ThreeFingerSwipeLeft
            | G::ThreeFingerSwipeRight
            | G::Escape
            | G::KeyboardConnected
            | G::KeyboardDisconnected
    )
}

#[cfg(test)]
#[path = "keyboard_tests.rs"]
mod tests;
