//! Touch gestures: the iOS game's input surface.
//!
//! The iPhone and iPad game is the desktop game, spoken through Prism and
//! driven by the same states. The gestures come from `ios/ff_touch.m`'s
//! native recognizers (with VoiceOver on, through a direct-interaction
//! element), or, with New gesture reading on and always on Android, from
//! [`ff_core::touch::recognizer`] over raw fingers ([`fingers`]);
//! [`TouchInput`] turns them into [`InputEvent`]s. A flick is one
//! step, a swipe and hold is continuous. Every gesture arrives as
//! [`InputEvent::Gesture`], and [`route`] says what the app does with it on
//! the kind of screen on top ([`TouchMode`]): at the wheel the drive runs
//! the command the player's touch bindings give it
//! ([`crate::bindings::KeyBindings::resolve`]), and a hold keeps a held
//! control (gas, brake, steering) pressed until it lifts
//! ([`ff_core::touch_holds`]); menus move the way VoiceOver does, and every
//! other screen, or a gesture with no binding, gets the key a keyboard
//! player would press. Nothing here touches UIKit, so the whole mapping is
//! tested on every platform.

pub mod fingers;

/// The recognizer moved to `ff_core::touch`; this path keeps working.
pub mod recognizer {
    pub use ff_core::touch::recognizer::*;
}

use crate::states::base::{InputEvent, Key, Mods};
pub use ff_core::touch::{
    FingerEvent, FingerKind, Gesture, Haptic, MAX_TRAVEL_POINTS, TRAVEL_CODE_BASE,
};
pub use ff_core::touch_mode::{RoadOffer, TouchMode};

/// What a gesture means as keys: the game's side of [`Gesture`], which
/// lives in `ff-core` with the recognizer and knows nothing of keys.
pub trait GestureKeys: Copy {
    fn key(self) -> Option<Key>;
    fn held_key(self) -> Option<Key>;
    fn key_events(self) -> Vec<InputEvent>;
}

impl GestureKeys for Gesture {
    /// The key a single press of this gesture stands for, if it is a press.
    /// A second finger during a hold is a driving command and nothing else.
    /// [`route`] has the keys that differ by screen: menus move on the other
    /// axis, the way VoiceOver does.
    fn key(self) -> Option<Key> {
        Some(match self {
            Gesture::Tap => Key::Comma,
            Gesture::DoubleTap | Gesture::Activate => Key::Return,
            Gesture::SwipeUp | Gesture::Increment => Key::Up,
            // A deep swipe off the road is just a long flick down.
            Gesture::SwipeDown | Gesture::Decrement | Gesture::DeepSwipeDownBegan => Key::Down,
            Gesture::SwipeLeft => Key::Left,
            Gesture::SwipeRight => Key::Right,
            // Stop speech, the way VoiceOver's two-finger tap does.
            Gesture::TwoFingerTap => Key::LCtrl,
            Gesture::MagicTap => Key::Space,
            Gesture::TwoFingerSwipeUp => Key::F1,
            Gesture::TwoFingerSwipeDown | Gesture::Escape => Key::Escape,
            Gesture::TwoFingerSwipeLeft => Key::Comma,
            Gesture::TwoFingerSwipeRight => Key::Period,
            Gesture::ThreeFingerSwipeUp => Key::Home,
            Gesture::ThreeFingerSwipeDown => Key::End,
            Gesture::ThreeFingerSwipeLeft => Key::PageUp,
            Gesture::ThreeFingerSwipeRight => Key::PageDown,
            // What this screen can tell you: Tab on the job board and the
            // download screen.
            Gesture::ThreeFingerTap => Key::Tab,
            Gesture::HoldUpperBegan
            | Gesture::HoldLowerBegan
            | Gesture::HoldEnded
            | Gesture::EmergencyBrakeHoldBegan
            | Gesture::HornHoldBegan
            | Gesture::ThreeFingerHoldBegan
            | Gesture::HoldLeftBegan
            | Gesture::HoldRightBegan
            | Gesture::StillHoldBegan
            | Gesture::SecondSteerLeftBegan
            | Gesture::SecondSteerRightBegan
            | Gesture::SecondSteerEnded
            | Gesture::RotateRight
            | Gesture::RotateLeft
            | Gesture::KeyboardConnected
            | Gesture::KeyboardDisconnected
            | Gesture::Travel(_)
            | Gesture::UpperHoldTap
            | Gesture::UpperHoldDoubleTap
            | Gesture::UpperHoldSwipeUp
            | Gesture::UpperHoldSwipeDown
            | Gesture::UpperHoldSwipeLeft
            | Gesture::UpperHoldSwipeRight
            | Gesture::LowerHoldTap
            | Gesture::LowerHoldDoubleTap
            | Gesture::LowerHoldSwipeUp
            | Gesture::LowerHoldSwipeDown
            | Gesture::LowerHoldSwipeLeft
            | Gesture::LowerHoldSwipeRight => return None,
        })
    }

    /// The arrow a swipe and hold stands for off the wheel, where a text
    /// field gets it as one press.
    fn held_key(self) -> Option<Key> {
        match self {
            Gesture::HoldUpperBegan => Some(Key::Up),
            Gesture::HoldLowerBegan => Some(Key::Down),
            Gesture::HoldLeftBegan | Gesture::SecondSteerLeftBegan => Some(Key::Left),
            Gesture::HoldRightBegan | Gesture::SecondSteerRightBegan => Some(Key::Right),
            _ => None,
        }
    }

    /// The press and release of [`Self::key`], for a screen that did not
    /// take the gesture itself.
    fn key_events(self) -> Vec<InputEvent> {
        self.key().map(key_press).unwrap_or_default()
    }
}

/// What the app does with one gesture on one kind of screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// The hardware keyboard came or went; hints follow it.
    Keyboard,
    /// Practice gestures names it, and nothing moves.
    Practice,
    /// Nothing happens and nothing is said.
    Nothing,
    /// Stop speech, whatever the screen.
    StopSpeech,
    /// Press and release this key; the screen is not asked first.
    Key(Key),
    /// The screen answers the gesture if it wants to; otherwise press this
    /// key, or do nothing.
    Screen(Option<Key>),
    /// Every finger lifted and no hold had anything pressed: tell the
    /// screen. (A lift that let go of a held control ends there.)
    Lift,
}

/// The one place a gesture's meaning is chosen, by the screen's mode.
pub fn route(mode: TouchMode, gesture: Gesture) -> Route {
    use Gesture as G;
    let wheel = mode == TouchMode::Wheel;
    match gesture {
        G::KeyboardConnected | G::KeyboardDisconnected => Route::Keyboard,
        _ if mode == TouchMode::Practice => Route::Practice,
        // Only practice reads a swipe's length.
        G::Travel(_) => Route::Nothing,
        G::HoldEnded => Route::Lift,
        // A second finger's lift only ever lets go of a hold.
        G::SecondSteerEnded => Route::Nothing,
        _ if mode == TouchMode::Menu => menu_route(gesture),
        G::Increment | G::Decrement if mode == TouchMode::Field => Route::Nothing,
        // A tap and a magic tap would type a comma or a space into the name.
        G::Tap | G::MagicTap if mode == TouchMode::Field => Route::Nothing,
        // So would the message flicks; the field takes them to review the
        // letters while the talking keyboard has the one-finger flicks.
        G::TwoFingerSwipeLeft | G::TwoFingerSwipeRight if mode == TouchMode::Field => {
            Route::Screen(None)
        }
        // At the wheel a gesture with a driving row goes to the drive, which
        // runs the command the player has on it, and so does a hold that
        // follows a row (a second finger's swipe and hold) or stands for
        // one (the old emergency brake hold).
        g if wheel && crate::bindings::touch_row(g).is_some() => Route::Screen(None),
        G::SecondSteerLeftBegan | G::SecondSteerRightBegan | G::EmergencyBrakeHoldBegan
            if wheel =>
        {
            Route::Screen(None)
        }
        G::TwoFingerTap => Route::StopSpeech,
        G::StillHoldBegan | G::HornHoldBegan | G::EmergencyBrakeHoldBegan => Route::Nothing,
        G::ThreeFingerTap if mode != TouchMode::Menu => Route::Screen(Some(Key::F2)),
        // In a text field a swipe and hold is its arrow, pressed once.
        held => match held.held_key() {
            Some(key) => Route::Key(key),
            None => Route::Screen(held.key()),
        },
    }
}

/// A menu, the way VoiceOver moves: flick right and left step through the
/// rows, flick up and down change the value on the row. A swipe and hold,
/// and the deep swipe, are the flick in their direction, pressed once.
/// VoiceOver's own swipes on the adjustable element (with direct touch off)
/// stay on Up and Down, since they are then the only way through a list.
/// Tap reads the focused row again and the two-finger double tap pauses, so
/// both go to the screen and press nothing it does not take.
fn menu_route(gesture: Gesture) -> Route {
    use Gesture as G;
    match gesture {
        G::SwipeRight | G::HoldRightBegan | G::SecondSteerRightBegan => {
            Route::Screen(Some(Key::Down))
        }
        G::SwipeLeft | G::HoldLeftBegan | G::SecondSteerLeftBegan => Route::Screen(Some(Key::Up)),
        G::SwipeUp | G::HoldUpperBegan => Route::Screen(Some(Key::Right)),
        G::SwipeDown | G::HoldLowerBegan | G::DeepSwipeDownBegan => Route::Screen(Some(Key::Left)),
        G::Tap | G::MagicTap => Route::Screen(None),
        G::TwoFingerTap => Route::StopSpeech,
        G::StillHoldBegan | G::HornHoldBegan | G::EmergencyBrakeHoldBegan => Route::Nothing,
        other => Route::Screen(other.key()),
    }
}

/// What one gesture asks of the shell.
#[derive(Debug, Default, PartialEq)]
pub struct TouchOutput {
    pub events: Vec<InputEvent>,
}

/// The gesture translator. Every gesture goes out as itself; what a hold
/// presses is the app's ([`ff_core::touch_holds`]), since only the app
/// knows the player's bindings. The translator remembers only whether a
/// hold is down, so the touches being taken away can end it.
#[derive(Debug, Default)]
pub struct TouchInput {
    down: bool,
}

impl TouchInput {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether a hold began and has not lifted.
    pub fn down(&self) -> bool {
        self.down
    }

    pub fn handle(&mut self, gesture: Gesture) -> TouchOutput {
        match gesture {
            Gesture::HoldEnded => self.down = false,
            g if lifts(g) => self.down = true,
            _ => {}
        }
        TouchOutput {
            events: vec![InputEvent::Gesture(gesture)],
        }
    }

    /// End a hold that is down, as when the app leaves the foreground: the
    /// app hears every finger lift.
    pub fn release_into(&mut self, events: &mut Vec<InputEvent>) {
        if std::mem::take(&mut self.down) {
            events.push(InputEvent::Gesture(Gesture::HoldEnded));
        }
    }
}

/// Whether the touch surface ends `gesture` with a lift.
pub fn lifts(gesture: Gesture) -> bool {
    matches!(
        gesture,
        Gesture::HoldUpperBegan
            | Gesture::HoldLowerBegan
            | Gesture::HoldLeftBegan
            | Gesture::HoldRightBegan
            | Gesture::DeepSwipeDownBegan
            | Gesture::StillHoldBegan
            | Gesture::HornHoldBegan
            | Gesture::EmergencyBrakeHoldBegan
            | Gesture::SecondSteerLeftBegan
            | Gesture::SecondSteerRightBegan
    )
}

/// A key pressed and let go, as a gesture that stands for one.
pub fn key_press(key: Key) -> Vec<InputEvent> {
    vec![
        key_down(key),
        InputEvent::KeyUp {
            key,
            mods: Mods::NONE,
        },
    ]
}

fn key_down(key: Key) -> InputEvent {
    let text = match key {
        Key::Space => Some(' '),
        Key::Comma => Some(','),
        Key::Period => Some('.'),
        _ => None,
    };
    InputEvent::KeyDown {
        key,
        mods: Mods::NONE,
        text,
        repeat: false,
    }
}

#[cfg(test)]
mod tests;
