//! The touch holds as the game sees them: a held control is down when its
//! key is, or when a touch hold keeps it pressed
//! ([`ff_core::touch_holds`]).
//!
//! The drive feeds the machine a hold beginning, since only the drive knows
//! the rules a control brings with it (gas releases the parking brake, the
//! emergency brake is the parking brake when stopped). The app feeds it the
//! lifts, which can arrive over any screen, and the app leaving. Either way
//! the screen on top hears what was let go, so the drive can stop the horn.

use super::{App, GameContext, SayEvent};
use crate::bindings::{held_control, Action};
use crate::speech::EventPriority;
use crate::touch::Gesture;
use ff_core::sim::pedal_latch::{TogglePedal, TogglePedalEvent};
use ff_core::speech_pacing::SpeechCategory;
use ff_core::touch_holds::{HoldEvent, HoldStep};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TogglePedalSource {
    Keyboard,
    Touch,
    Controller,
}

impl GameContext {
    pub(crate) fn release_toggle_pedal(&mut self) {
        self.update_toggle_pedal(TogglePedalEvent::Release, None);
    }

    pub(super) fn release_toggle_pedal_from(&mut self, source: TogglePedalSource) {
        if self.toggle_pedal_source == Some(source) {
            self.release_toggle_pedal();
        }
    }

    pub(crate) fn toggle_pedal_event(
        &mut self,
        event: TogglePedalEvent,
        source: TogglePedalSource,
    ) {
        self.update_toggle_pedal(event, Some(source));
    }

    fn update_toggle_pedal(&mut self, event: TogglePedalEvent, source: Option<TogglePedalSource>) {
        let previous = self.toggle_pedal;
        let next = previous.next(event);
        if previous == next {
            return;
        }
        self.toggle_pedal = next;
        self.toggle_pedal_source = source.filter(|_| next != TogglePedal::Released);
        let line = match (previous, next) {
            (TogglePedal::Gas, TogglePedal::Released) => "Gas released.",
            (TogglePedal::Brake, TogglePedal::Released) => "Brake released.",
            (_, TogglePedal::Gas) => "Gas latched.",
            (_, TogglePedal::Brake) => "Brake latched.",
            (TogglePedal::Released, TogglePedal::Released) => return,
        };
        self.say_event_with(
            line,
            SayEvent::queued()
                .priority(EventPriority::Important)
                .category(SpeechCategory::Confirmation)
                .force(true),
        );
    }

    /// Whether held `action` is down: its key, or a touch hold.
    ///
    /// Nothing is held for a drive running under the status screens: the
    /// keys there move the menu, not the truck.
    pub fn control_held(&self, action: Action) -> bool {
        if self.covered_drive.is_some() {
            return false;
        }
        self.bindings.pressed(&self.input, action)
            || held_control(action).is_some_and(|control| self.touch_holds.holds(control))
    }

    /// Move the touch holds, and log a change.
    pub fn touch_hold(&mut self, event: HoldEvent) -> HoldStep {
        let step = self.touch_holds.next(event);
        if step.holds != self.touch_holds {
            log::info!(
                "touch holds: {} -> {} ({event:?})",
                self.touch_holds.describe(),
                step.holds.describe()
            );
        }
        self.touch_holds = step.holds;
        step
    }
}

impl App {
    /// A lift, or the app leaving: let go of what the holds pressed and tell
    /// the screen on top. `true` when something was let go.
    pub(super) fn release_touch_holds(&mut self, event: HoldEvent) -> bool {
        let step = self.ctx.touch_hold(event);
        if step.released.is_empty() {
            return false;
        }
        if let Some(state) = self.ctx.state() {
            state
                .borrow_mut()
                .touch_controls_released(&mut self.ctx, &step.released);
            self.ctx.run_deferred();
        }
        true
    }

    /// A lift gesture's event for the holds, if it is one.
    pub(super) fn lift_event(gesture: Gesture) -> Option<HoldEvent> {
        match gesture {
            Gesture::HoldEnded => Some(HoldEvent::Lifted),
            Gesture::SecondSteerEnded => Some(HoldEvent::SecondLifted),
            _ => None,
        }
    }
}
