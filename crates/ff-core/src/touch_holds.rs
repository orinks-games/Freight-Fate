//! Which touch holds are down, and what each keeps pressed.
//!
//! On a touch screen a hold runs a held control (gas, brake, steering, the
//! emergency brake, straighten, the horn) until the fingers lift. Two holds
//! can be down at once: the first finger's, and a second finger's swipe and
//! hold while the first holds a pedal. Which control each one presses is the
//! player's choice (the touch binding table), so this machine knows controls
//! only, never keys or gestures.
//!
//! One type, one [`TouchHolds::next`]: the drive feeds it a hold beginning
//! (with the control it presses, or nothing), the deep swipe growing out of
//! the swipe down and hold, a second finger beginning or lifting, every
//! finger lifting, and the app taking the touches away. Each step answers
//! with the new state and the controls it pressed and let go, worked out
//! from the state before and after, so a control is never pressed twice or
//! let go while still held.

/// A control a touch hold keeps pressed until the fingers lift.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HeldControl {
    Accelerate,
    Brake,
    SteerLeft,
    SteerRight,
    EmergencyBrake,
    Straighten,
    Horn,
}

impl HeldControl {
    /// Every held control, in the order the command picker lists them.
    pub const ALL: [HeldControl; 7] = [
        HeldControl::Accelerate,
        HeldControl::Brake,
        HeldControl::SteerLeft,
        HeldControl::SteerRight,
        HeldControl::EmergencyBrake,
        HeldControl::Straighten,
        HeldControl::Horn,
    ];

    /// The name the agent server's `status` reports: the control's saved id.
    pub fn id(self) -> &'static str {
        match self {
            HeldControl::Accelerate => "accelerate",
            HeldControl::Brake => "brake",
            HeldControl::SteerLeft => "steer_left",
            HeldControl::SteerRight => "steer_right",
            HeldControl::EmergencyBrake => "emergency_brake",
            HeldControl::Straighten => "straighten",
            HeldControl::Horn => "horn",
        }
    }
}

/// What the deep swipe runs as it grows out of the swipe down and hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deep {
    /// A held control: the swipe down's control lets go, this one presses.
    Control(HeldControl),
    /// A one-time command, or a held control that answered at once (the
    /// parking brake when stopped): the swipe down's control lets go.
    Once,
    /// Nothing: the swipe down's control stays pressed.
    Nothing,
}

/// What moves the touch holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldEvent {
    /// A first-finger hold began, pressing this control, or nothing (it ran
    /// a one-time command, or Nothing). Whatever was held lets go first: a
    /// new hold means every finger lifted before it.
    Began(Option<HeldControl>),
    /// The deep swipe began.
    Deepened(Deep),
    /// A second finger's swipe and hold began, pressing this control, or
    /// nothing. It replaces any second-finger hold before it.
    SecondBegan(Option<HeldControl>),
    /// The second finger lifted. The first finger's hold stays.
    SecondLifted,
    /// Every finger lifted.
    Lifted,
    /// The app took the touches away (it left the foreground).
    TakenAway,
}

/// What each finger's hold keeps pressed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TouchHolds {
    first: Option<HeldControl>,
    second: Option<HeldControl>,
}

/// One step of [`TouchHolds::next`]: the new state, and the controls that
/// stopped and started being held.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoldStep {
    pub holds: TouchHolds,
    pub released: Vec<HeldControl>,
    pub pressed: Vec<HeldControl>,
}

impl TouchHolds {
    /// Holds with these controls pressed, for tests and scenarios.
    pub const fn new(first: Option<HeldControl>, second: Option<HeldControl>) -> Self {
        Self { first, second }
    }

    /// What the first finger's hold presses.
    pub fn first(self) -> Option<HeldControl> {
        self.first
    }

    /// What a second finger's hold presses.
    pub fn second(self) -> Option<HeldControl> {
        self.second
    }

    /// Whether either hold keeps `control` pressed.
    pub fn holds(self, control: HeldControl) -> bool {
        self.first == Some(control) || self.second == Some(control)
    }

    /// The one place the touch holds move.
    pub fn next(self, event: HoldEvent) -> HoldStep {
        let holds = match event {
            HoldEvent::Began(control) => TouchHolds {
                first: control,
                second: None,
            },
            HoldEvent::Deepened(Deep::Control(control)) => TouchHolds {
                first: Some(control),
                ..self
            },
            HoldEvent::Deepened(Deep::Once) => TouchHolds {
                first: None,
                ..self
            },
            HoldEvent::Deepened(Deep::Nothing) => self,
            HoldEvent::SecondBegan(control) => TouchHolds {
                second: control,
                ..self
            },
            HoldEvent::SecondLifted => TouchHolds {
                second: None,
                ..self
            },
            HoldEvent::Lifted | HoldEvent::TakenAway => TouchHolds::default(),
        };
        HoldStep {
            holds,
            released: self.pressed().filter(|c| !holds.holds(*c)).collect(),
            pressed: holds.pressed().filter(|c| !self.holds(*c)).collect(),
        }
    }

    /// The controls held, first finger first, each once.
    fn pressed(self) -> impl Iterator<Item = HeldControl> {
        let second = self.second.filter(|c| self.first != Some(*c));
        self.first.into_iter().chain(second)
    }

    /// The holds as the agent server's `status` reports them:
    /// `first brake, second steer_left`, or `none`.
    pub fn describe(self) -> String {
        let parts: Vec<String> = [("first", self.first), ("second", self.second)]
            .into_iter()
            .filter_map(|(finger, control)| control.map(|c| format!("{finger} {}", c.id())))
            .collect();
        if parts.is_empty() {
            "none".to_string()
        } else {
            parts.join(", ")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use HeldControl::{Accelerate, Brake, EmergencyBrake, Horn, SteerLeft, SteerRight};
    use HoldEvent::{Began, Deepened, Lifted, SecondBegan, SecondLifted, TakenAway};

    const NONE: TouchHolds = TouchHolds::new(None, None);
    const BRAKE: TouchHolds = TouchHolds::new(Some(Brake), None);
    const GAS_LEFT: TouchHolds = TouchHolds::new(Some(Accelerate), Some(SteerLeft));
    const SECOND_ONLY: TouchHolds = TouchHolds::new(None, Some(SteerRight));

    /// Every state with every event: the state after, what let go, what
    /// pressed.
    #[test]
    fn transition_table() {
        type Row = (
            TouchHolds,
            HoldEvent,
            TouchHolds,
            &'static [HeldControl],
            &'static [HeldControl],
        );
        let t = TouchHolds::new;
        let cases: &[Row] = &[
            // Nothing held.
            (NONE, Began(Some(Brake)), BRAKE, &[], &[Brake]),
            (NONE, Began(None), NONE, &[], &[]),
            (
                NONE,
                Deepened(Deep::Control(EmergencyBrake)),
                t(Some(EmergencyBrake), None),
                &[],
                &[EmergencyBrake],
            ),
            (NONE, Deepened(Deep::Once), NONE, &[], &[]),
            (NONE, Deepened(Deep::Nothing), NONE, &[], &[]),
            (
                NONE,
                SecondBegan(Some(SteerLeft)),
                t(None, Some(SteerLeft)),
                &[],
                &[SteerLeft],
            ),
            (NONE, SecondBegan(None), NONE, &[], &[]),
            (NONE, SecondLifted, NONE, &[], &[]),
            (NONE, Lifted, NONE, &[], &[]),
            (NONE, TakenAway, NONE, &[], &[]),
            // The first finger holds the brake.
            (
                BRAKE,
                Began(Some(Accelerate)),
                t(Some(Accelerate), None),
                &[Brake],
                &[Accelerate],
            ),
            (BRAKE, Began(Some(Brake)), BRAKE, &[], &[]),
            (BRAKE, Began(None), NONE, &[Brake], &[]),
            (
                BRAKE,
                Deepened(Deep::Control(EmergencyBrake)),
                t(Some(EmergencyBrake), None),
                &[Brake],
                &[EmergencyBrake],
            ),
            (BRAKE, Deepened(Deep::Once), NONE, &[Brake], &[]),
            (BRAKE, Deepened(Deep::Nothing), BRAKE, &[], &[]),
            (
                BRAKE,
                SecondBegan(Some(SteerLeft)),
                t(Some(Brake), Some(SteerLeft)),
                &[],
                &[SteerLeft],
            ),
            (BRAKE, SecondBegan(None), BRAKE, &[], &[]),
            (BRAKE, SecondLifted, BRAKE, &[], &[]),
            (BRAKE, Lifted, NONE, &[Brake], &[]),
            (BRAKE, TakenAway, NONE, &[Brake], &[]),
            // Gas with a second finger steering left.
            (
                GAS_LEFT,
                Began(Some(Horn)),
                t(Some(Horn), None),
                &[Accelerate, SteerLeft],
                &[Horn],
            ),
            (GAS_LEFT, Began(None), NONE, &[Accelerate, SteerLeft], &[]),
            (
                GAS_LEFT,
                Deepened(Deep::Control(EmergencyBrake)),
                t(Some(EmergencyBrake), Some(SteerLeft)),
                &[Accelerate],
                &[EmergencyBrake],
            ),
            (
                GAS_LEFT,
                Deepened(Deep::Once),
                t(None, Some(SteerLeft)),
                &[Accelerate],
                &[],
            ),
            (GAS_LEFT, Deepened(Deep::Nothing), GAS_LEFT, &[], &[]),
            (
                GAS_LEFT,
                SecondBegan(Some(SteerRight)),
                t(Some(Accelerate), Some(SteerRight)),
                &[SteerLeft],
                &[SteerRight],
            ),
            (
                GAS_LEFT,
                SecondBegan(None),
                t(Some(Accelerate), None),
                &[SteerLeft],
                &[],
            ),
            (
                GAS_LEFT,
                SecondLifted,
                t(Some(Accelerate), None),
                &[SteerLeft],
                &[],
            ),
            (GAS_LEFT, Lifted, NONE, &[Accelerate, SteerLeft], &[]),
            (GAS_LEFT, TakenAway, NONE, &[Accelerate, SteerLeft], &[]),
            // Only a second finger holds (the first ran a one-time command).
            (
                SECOND_ONLY,
                Began(Some(Brake)),
                BRAKE,
                &[SteerRight],
                &[Brake],
            ),
            (SECOND_ONLY, Began(None), NONE, &[SteerRight], &[]),
            (
                SECOND_ONLY,
                Deepened(Deep::Control(EmergencyBrake)),
                t(Some(EmergencyBrake), Some(SteerRight)),
                &[],
                &[EmergencyBrake],
            ),
            (SECOND_ONLY, Deepened(Deep::Once), SECOND_ONLY, &[], &[]),
            (SECOND_ONLY, Deepened(Deep::Nothing), SECOND_ONLY, &[], &[]),
            (
                SECOND_ONLY,
                SecondBegan(Some(SteerLeft)),
                t(None, Some(SteerLeft)),
                &[SteerRight],
                &[SteerLeft],
            ),
            (SECOND_ONLY, SecondBegan(None), NONE, &[SteerRight], &[]),
            (SECOND_ONLY, SecondLifted, NONE, &[SteerRight], &[]),
            (SECOND_ONLY, Lifted, NONE, &[SteerRight], &[]),
            (SECOND_ONLY, TakenAway, NONE, &[SteerRight], &[]),
        ];
        for (before, event, after, released, pressed) in cases {
            let step = before.next(*event);
            assert_eq!(step.holds, *after, "{before:?} + {event:?}");
            assert_eq!(step.released, *released, "{before:?} + {event:?} let go");
            assert_eq!(step.pressed, *pressed, "{before:?} + {event:?} pressed");
        }
    }

    /// A control both fingers hold stays pressed until neither does.
    #[test]
    fn a_control_both_fingers_hold_lets_go_once() {
        let both = TouchHolds::new(Some(SteerLeft), Some(SteerLeft));
        let step = both.next(SecondLifted);
        assert!(step.released.is_empty());
        assert!(step.holds.holds(SteerLeft));
        assert_eq!(step.holds.next(Lifted).released, vec![SteerLeft]);
        assert_eq!(both.next(Lifted).released, vec![SteerLeft]);
    }

    #[test]
    fn status_names_each_finger() {
        assert_eq!(NONE.describe(), "none");
        assert_eq!(BRAKE.describe(), "first brake");
        assert_eq!(GAS_LEFT.describe(), "first accelerate, second steer_left");
        assert_eq!(SECOND_ONLY.describe(), "second steer_right");
    }
}
