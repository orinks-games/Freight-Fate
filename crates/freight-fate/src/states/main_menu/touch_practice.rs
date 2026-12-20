//! The gesture half of practice: what each iPhone and iPad gesture is
//! named. `InputPracticeState` is the one practice screen; it hands every
//! gesture here.

use crate::app::{GameContext, Say};
use crate::bindings::{touch_row, Action, Practice};
use crate::impl_state_for_menu;
use crate::states::base::{Menu, MenuCore, MenuItem};
use crate::touch::Gesture;

use super::InputPracticeState;

/// Leaving practice by touch: two back gestures in a row, with no clock. A
/// scrub is decided as the fingers lift and can take a second by itself, so
/// a time limit only makes the second one miss.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TouchLeave {
    #[default]
    Idle,
    /// One back gesture, and nothing since.
    Armed,
    Leave,
}

/// What happened since the last back gesture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchLeaveEvent {
    Back,
    /// Any other gesture, key or button.
    Other,
}

impl TouchLeave {
    pub fn next(self, event: TouchLeaveEvent) -> Self {
        match (self, event) {
            (Self::Armed, TouchLeaveEvent::Back) => Self::Leave,
            (_, TouchLeaveEvent::Back) => Self::Armed,
            (_, TouchLeaveEvent::Other) => Self::Idle,
        }
    }
}

#[derive(Default)]
pub(super) struct GesturePractice {
    leave: TouchLeave,
    /// The swipe down being held, so its length can be read as it lifts.
    swipe_down: Option<Gesture>,
    /// A tilt past half of full names itself once per push.
    tilt_push: ff_core::sim::lane_push::LanePush,
}

impl GesturePractice {
    /// Any key or button between two back gestures starts the count over.
    pub(super) fn other_input(&mut self) {
        self.leave = self.leave.next(TouchLeaveEvent::Other);
    }

    pub(super) fn leave_state(&self) -> TouchLeave {
        self.leave
    }

    /// Names one gesture; true once the second back gesture in a row asks
    /// to leave. A back gesture is the scrub, or whichever gesture runs Go
    /// back in menus (a two-finger flick down by default).
    pub(super) fn handle(&mut self, ctx: &mut GameContext, gesture: Gesture) -> bool {
        // The scrub, or the gesture that goes back in menus.
        let back = gesture == Gesture::Escape
            || ctx.bindings.menu_command(gesture) == Some(crate::bindings::MenuCommand::Back);
        if back {
            self.leave = self.leave.next(TouchLeaveEvent::Back);
            if self.leave == TouchLeave::Leave {
                self.leave = TouchLeave::Idle;
                ctx.say("Leaving gesture practice.");
                return true;
            }
            ctx.say("Again to leave practice.");
        } else if let Gesture::Travel(points) = gesture {
            self.say_length(ctx, points);
        } else {
            if !matches!(
                gesture,
                Gesture::KeyboardConnected | Gesture::KeyboardDisconnected
            ) {
                self.leave = self.leave.next(TouchLeaveEvent::Other);
            }
            self.swipe_down = match gesture {
                Gesture::HoldLowerBegan | Gesture::DeepSwipeDownBegan => Some(gesture),
                Gesture::HoldUpperBegan
                | Gesture::HoldLeftBegan
                | Gesture::HoldRightBegan
                | Gesture::StillHoldBegan
                | Gesture::HornHoldBegan => None,
                // A second finger's gesture during the hold keeps it.
                _ => self.swipe_down,
            };
            self.say_gesture(ctx, gesture);
        }
        false
    }

    /// With tilt steering on, a tilt past half of full steering names
    /// itself and its angle once per push, so the sensor's direction can be
    /// checked: the angle is from the screen's edges level. Coming back
    /// says nothing.
    pub(super) fn poll_tilt(&mut self, ctx: &mut GameContext) {
        use ff_core::sim::lane_push::LaneSide;
        use ff_core::sim::tilt_steering::steering_curve;
        let degrees = match ctx.tilt.degrees() {
            Some(degrees) if crate::app::tilt::wanted(&ctx.settings) => degrees,
            _ => {
                self.tilt_push = ff_core::sim::lane_push::LanePush::Centred;
                return;
            }
        };
        let value = steering_curve(
            degrees,
            ctx.settings.touch_tilt_full(),
            ctx.settings.touch_tilt_dead(),
        );
        let (push, side) = self.tilt_push.next(value);
        self.tilt_push = push;
        let whole = degrees.abs().round() as i64;
        let text = match side {
            Some(LaneSide::Left) => format!(
                "Tilt left, {whole} degrees. Steers left, or changes one lane with lane keeping on full."
            ),
            Some(LaneSide::Right) => format!(
                "Tilt right, {whole} degrees. Steers right, or changes one lane with lane keeping on full."
            ),
            None => return,
        };
        ctx.say(&text);
    }

    /// The length of a swipe down as it lifts, and where the deep swipe
    /// starts. Other holds have no length that changes what they do.
    fn say_length(&mut self, ctx: &mut GameContext, points: u16) {
        let text = match self.swipe_down.take() {
            Some(Gesture::DeepSwipeDownBegan) => format!("Deep swipe. Length {points}."),
            Some(_) => format!(
                "Length {points}. The deep swipe starts at {}.",
                ctx.settings.touch_deep_swipe_points()
            ),
            None => return,
        };
        // Queued: a quick hold and lift must not cut off the hold's name.
        ctx.say_with(text, Say::queued());
    }

    fn say_gesture(&self, ctx: &mut GameContext, gesture: Gesture) {
        let text = match gesture {
            Gesture::EmergencyBrakeHoldBegan => "Emergency brake.".to_string(),
            // A second finger's hold runs what the same hold runs alone.
            Gesture::SecondSteerLeftBegan | Gesture::SecondSteerRightBegan => {
                second_finger_line(ctx, gesture)
            }
            Gesture::HoldEnded
            | Gesture::SecondSteerEnded
            | Gesture::KeyboardConnected
            | Gesture::KeyboardDisconnected
            | Gesture::Travel(_) => return,
            other => match (touch_row(other), ctx.bindings.touch_command(other)) {
                // At its default, a row that was fixed keeps its own words.
                (Some(row), Some(command)) => match row.practice {
                    Some(Practice::Line(line)) if command == row.default => line.to_string(),
                    Some(Practice::Does(words)) if command == row.default => {
                        format!("{}: {}.", ctx.bindings.row_name(row), words)
                    }
                    _ => format!("{}: {}.", ctx.bindings.row_name(row), command.label()),
                },
                _ => format!("{}: {}.", fixed_name(other), fixed_binding(ctx, other)),
            },
        };
        ctx.say(&text);
    }
}

pub struct TouchPracticeOfferState {
    menu: MenuCore<Self>,
}

impl TouchPracticeOfferState {
    pub fn new() -> Self {
        Self {
            menu: MenuCore::new("Practice touch gestures?"),
        }
    }
}

impl Default for TouchPracticeOfferState {
    fn default() -> Self {
        Self::new()
    }
}

impl Menu for TouchPracticeOfferState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn announce_entry(&mut self, ctx: &mut GameContext) {
        // Queued, so the departure line spoken just before is not cut off.
        let text = format!(
            "Before your first drive, practice the touch gestures? Practice names each \
             gesture without moving the truck. {}",
            self.current_text(ctx)
        );
        ctx.say_with(text, Say::queued());
    }

    fn build_items(&mut self, _ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        vec![
            MenuItem::new("Practice gestures", |_s: &mut Self, ctx| {
                ctx.pop_state();
                ctx.push_state(InputPracticeState::gestures());
            }),
            MenuItem::new("Skip and start driving", |s: &mut Self, ctx| s.go_back(ctx)).goes_back(),
        ]
    }
}

impl_state_for_menu!(TouchPracticeOfferState);

/// A gesture with no driving row, by name.
fn fixed_name(gesture: Gesture) -> &'static str {
    match gesture {
        Gesture::Activate => "Double tap",
        Gesture::Increment => "Swipe up",
        Gesture::Decrement => "Swipe down",
        _ => "Gesture",
    }
}

fn fixed_binding(ctx: &GameContext, gesture: Gesture) -> String {
    match gesture {
        Gesture::EmergencyBrakeHoldBegan => ctx.control_name(Action::EmergencyBrake),
        other => fixed_command(other).to_string(),
    }
}

/// A second finger's swipe and hold: today's words while the one-finger
/// hold it follows is at its default, else the command that hold runs.
fn second_finger_line(ctx: &GameContext, gesture: Gesture) -> String {
    let left = gesture == Gesture::SecondSteerLeftBegan;
    let follows = crate::bindings::touch_follows(gesture);
    let command = ctx.bindings.touch_command(follows);
    let default = touch_row(follows).map(|row| row.default);
    match (left, command) {
        (true, Some(c)) if Some(c) != default => {
            format!("Second finger, hold left: {}.", c.label())
        }
        (false, Some(c)) if Some(c) != default => {
            format!("Second finger, hold right: {}.", c.label())
        }
        (true, _) => "Second finger, hold left: steer left.".to_string(),
        (false, _) => "Second finger, hold right: steer right.".to_string(),
    }
}

/// What a gesture with no driving row does, in the touch help's words.
/// VoiceOver's own double tap answers the road the way the road's command
/// does by default.
fn fixed_command(gesture: Gesture) -> &'static str {
    match gesture {
        Gesture::Activate => "Take an exit, pull over or confirm arrival",
        Gesture::Increment => "Move up",
        Gesture::Decrement => "Move down",
        _ => "No command",
    }
}

#[cfg(test)]
mod tests {
    use super::{TouchLeave, TouchLeaveEvent};

    #[test]
    fn touch_leave_transitions() {
        use TouchLeave::*;
        use TouchLeaveEvent::*;
        let table = [
            (Idle, Back, Armed),
            (Idle, Other, Idle),
            (Armed, Back, Leave),
            (Armed, Other, Idle),
            (Leave, Back, Armed),
            (Leave, Other, Idle),
        ];
        for (from, event, to) in table {
            assert_eq!(from.next(event), to, "{from:?} + {event:?}");
        }
    }
}
