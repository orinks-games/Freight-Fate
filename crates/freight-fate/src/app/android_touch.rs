//! Android's touch surface: SDL's finger events through the gesture
//! recognizer, into the same [`TouchInput`] the iOS gestures feed.
//!
//! Android has no UIKit, so SDL hands over each finger's raw events and
//! [`Recognizer`](ff_core::touch::recognizer::Recognizer), the one the
//! iPhone uses with New gesture reading on, applies the iOS rules to them. Positions are converted from pixels to points with the
//! screen's density (a point is 1/160 of an inch, the size of an Android
//! dp), so the settings' thresholds mean the same distance on both phones.
//! Each gesture gets the iOS haptic: a tick for a step, a bump for a hold
//! starting or ending, a heavy click for the deep swipe, a double click for
//! the engine key.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use sdl2::event::Event;
use sdl2::keyboard::Keycode;

use crate::states::base::InputEvent;
use crate::touch::recognizer::{Recognizer, Tuning};
use crate::touch::{fingers, Gesture, TouchInput};
use crate::touch::{FingerEvent, FingerKind};
use ff_core::touch::keyboard::{passes_over_keys, takes_the_finger, Gate};
use ff_core::touch::recognizer::Stroke;

/// Haptics on or off, from the Touch gestures settings.
static HAPTICS: AtomicBool = AtomicBool::new(true);
/// The thresholds from the settings, applied before the next event.
static TUNING: Mutex<Option<Tuning>> = Mutex::new(None);

pub(crate) fn set_haptics(enabled: bool) {
    HAPTICS.store(enabled, Ordering::Relaxed);
}

pub(crate) fn set_tuning(settings: &ff_core::settings::Settings) {
    let tuning = fingers::tuning(settings);
    *TUNING.lock().unwrap_or_else(|e| e.into_inner()) = Some(tuning);
}

/// How often the hardware keyboard is looked for, in frames' worth of ms.
const KEYBOARD_CHECK_MS: u32 = 1000;

pub(crate) struct AndroidTouch {
    recognizer: Recognizer,
    /// Pixels per point: the screen's density.
    density: f32,
    keyboard: Option<bool>,
    keyboard_checked_ms: Option<u32>,
    /// A text field has the talking keyboard up: one finger types, and its
    /// events go to the field as they are.
    talking_keyboard: bool,
    /// What the talking keyboard hears of the fingers: nothing of a flick.
    gate: Gate,
}

impl AndroidTouch {
    pub(crate) fn new() -> Self {
        let density = crate::android::display_density();
        log::info!("touch: {density} pixels to the point");
        Self {
            recognizer: Recognizer::default(),
            density: if density > 0.0 { density } else { 1.0 },
            keyboard: None,
            keyboard_checked_ms: None,
            talking_keyboard: false,
            gate: Gate::Idle,
        }
    }

    /// Follow the active screen: a text field with the talking keyboard up
    /// gets the raw fingers, and only the gestures that pass over the keys.
    pub(crate) fn set_talking_keyboard(&mut self, on: bool) {
        if on != self.talking_keyboard {
            log::info!("touch: talking keyboard {}", if on { "up" } else { "down" });
            self.talking_keyboard = on;
            self.gate = Gate::Idle;
        }
    }

    /// Practice gestures is open: report each hold's length as it lifts.
    pub(crate) fn set_report_travel(&mut self, on: bool) {
        self.recognizer.set_report_travel(on);
    }

    /// Recognize this batch's finger events and return the game events the
    /// gestures make, after `events` (the batch's keys and window events).
    /// `window` is the window's size in pixels; `now_ms` is SDL's clock.
    pub(crate) fn feed(
        &mut self,
        raw: &[Event],
        window: (u32, u32),
        now_ms: u32,
        touch: &mut TouchInput,
        mut events: Vec<InputEvent>,
    ) -> Vec<InputEvent> {
        if let Some(tuning) = TUNING.lock().unwrap_or_else(|e| e.into_inner()).take() {
            self.recognizer.set_tuning(tuning);
        }
        if events
            .iter()
            .any(|event| matches!(event, InputEvent::WindowFocusLost))
        {
            self.recognizer.cancel();
            self.gate = Gate::Idle;
            touch.release_into(&mut events);
        }
        let mut gestures: Vec<Gesture> = Vec::new();
        self.check_keyboard(now_ms, &mut gestures);
        let (width, height) = (window.0 as f32, window.1 as f32);
        for event in raw {
            match *event {
                Event::FingerDown {
                    timestamp,
                    finger_id,
                    x,
                    y,
                    ..
                } => {
                    let (px, py) = self.points(x * width, y * height);
                    self.recognizer.down(finger_id, px, py, seconds(timestamp));
                    let stroke = self.recognizer.stroke(finger_id, seconds(timestamp));
                    let finger = finger_event(finger_id, FingerKind::Down, x, y, timestamp);
                    self.keys(&mut events, finger, stroke);
                }
                Event::FingerMotion {
                    timestamp,
                    finger_id,
                    x,
                    y,
                    ..
                } => {
                    let (px, py) = self.points(x * width, y * height);
                    self.recognizer.moved(finger_id, px, py, seconds(timestamp));
                    let stroke = self.recognizer.stroke(finger_id, seconds(timestamp));
                    let finger = finger_event(finger_id, FingerKind::Move, x, y, timestamp);
                    self.keys(&mut events, finger, stroke);
                }
                Event::FingerUp {
                    timestamp,
                    finger_id,
                    x,
                    y,
                    ..
                } => {
                    let (px, py) = self.points(x * width, y * height);
                    self.recognizer.up(finger_id, px, py, seconds(timestamp));
                    // A finger that lifts at the end of a flick up or down
                    // was moving the cursor, not choosing a key.
                    let lifted = gestures.len();
                    gestures.extend(self.recognizer.drain());
                    let stroke = if gestures[lifted..].iter().any(|&g| takes_the_finger(g)) {
                        Stroke::Flicking
                    } else {
                        Stroke::Exploring
                    };
                    let finger = finger_event(finger_id, FingerKind::Up, x, y, timestamp);
                    self.keys(&mut events, finger, stroke);
                }
                // Android's back (the back gesture or button), trapped so it
                // does not close the game: it goes back, as the two-finger
                // scrub does.
                Event::KeyDown {
                    keycode: Some(Keycode::AC_BACK),
                    repeat: false,
                    ..
                } => gestures.push(Gesture::Escape),
                _ => {}
            }
        }
        self.recognizer.tick(seconds(now_ms));
        if let Some(finger) = self.gate.finger() {
            let (gate, heard) = self
                .gate
                .settle(self.recognizer.stroke(finger, seconds(now_ms)));
            self.gate = gate;
            self.hand_over(&mut events, heard);
        }
        gestures.extend(self.recognizer.drain());
        if self.talking_keyboard {
            gestures.retain(|&gesture| passes_over_keys(gesture));
        }
        for gesture in gestures {
            if HAPTICS.load(Ordering::Relaxed) {
                if let Some(haptic) = gesture.haptic() {
                    crate::android::haptic(haptic.code());
                }
            }
            events.extend(touch.handle(gesture).events);
        }
        events
    }

    /// Hand a finger to the talking keyboard, if it is up, through the gate
    /// that keeps flicks from it.
    fn keys(&mut self, events: &mut Vec<InputEvent>, finger: FingerEvent, stroke: Stroke) {
        if self.talking_keyboard {
            let (gate, heard) = self.gate.next(finger, stroke);
            self.gate = gate;
            self.hand_over(events, heard);
        }
    }

    fn hand_over(&self, events: &mut Vec<InputEvent>, heard: Vec<FingerEvent>) {
        if self.talking_keyboard {
            events.extend(heard.into_iter().map(InputEvent::Finger));
        }
    }

    fn points(&self, x: f32, y: f32) -> (f32, f32) {
        (x / self.density, y / self.density)
    }

    /// Report a hardware keyboard arriving or leaving, as iOS does.
    fn check_keyboard(&mut self, now_ms: u32, gestures: &mut Vec<Gesture>) {
        if self
            .keyboard_checked_ms
            .is_some_and(|at| now_ms.wrapping_sub(at) < KEYBOARD_CHECK_MS)
        {
            return;
        }
        self.keyboard_checked_ms = Some(now_ms);
        let connected = crate::android::hardware_keyboard_connected();
        if self.keyboard != Some(connected) {
            self.keyboard = Some(connected);
            gestures.push(if connected {
                Gesture::KeyboardConnected
            } else {
                Gesture::KeyboardDisconnected
            });
        }
    }
}

/// A finger for the talking keyboard: `x` and `y` are SDL's, already
/// fractions of the window.
fn finger_event(finger: i64, kind: FingerKind, x: f32, y: f32, timestamp: u32) -> FingerEvent {
    FingerEvent {
        finger,
        kind,
        x,
        y,
        t: seconds(timestamp),
    }
}

fn seconds(ms: u32) -> f64 {
    f64::from(ms) / 1000.0
}
