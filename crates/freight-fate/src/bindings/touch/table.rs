//! The touch binding table: one row per gesture a player can put a command
//! on, with everything the game says about the gesture.
//!
//! A row names its gesture four ways (the Settings name, the shorter name a
//! second-finger group uses, an instruction that opens a sentence, a noun
//! for the middle of one), says which group of the Driving gestures screen
//! lists it, and holds the command it runs until the player moves it. Rows
//! are in screen order, group by group.
//!
//! The saved ids are the settings file's (`touch_bindings`). An id is never
//! reused for another gesture: `two_finger_tap` was the two-finger tap's
//! slot until 2026-11-16, when it went back to stopping speech and a stale
//! `two_finger_tap=fuel` started being dropped on load. The two-finger tap
//! is a row again, under the fresh id `two_finger_single_tap`, so an entry
//! from that time still stays dropped. No other id was ever a slot.

use super::TouchCommand;
use crate::bindings::Action;
use crate::touch::Gesture;

/// Where a gesture is read: at the wheel, or in a menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TouchLayer {
    Driving,
    /// Menus have rows and commands of their own ([`super::MenuRow`],
    /// [`super::MenuCommand`]), so no row of this table is in this layer.
    Menus,
}

/// What a gesture can carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Carry {
    /// A tap, a flick or a turn: it runs a command once.
    Step,
    /// The fingers stay down: it runs a held control until they lift, or a
    /// command once as it begins.
    Hold,
    /// The fingers stay down, but the touch surface sends no lift for it
    /// (the three-finger hold), so it runs a command once and never holds a
    /// control.
    HoldWithoutLift,
}

impl Carry {
    /// Whether the gesture can keep a held control pressed.
    pub fn holds(self) -> bool {
        self == Carry::Hold
    }
}

/// A group of the Driving gestures screen, by the fingers involved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TouchGroup {
    OneFinger,
    TwoFingers,
    ThreeFingers,
    SecondFingerGas,
    SecondFingerBrake,
}

impl TouchGroup {
    pub const ALL: [TouchGroup; 5] = [
        TouchGroup::OneFinger,
        TouchGroup::TwoFingers,
        TouchGroup::ThreeFingers,
        TouchGroup::SecondFingerGas,
        TouchGroup::SecondFingerBrake,
    ];

    pub fn label(self) -> &'static str {
        match self {
            TouchGroup::OneFinger => "One finger",
            TouchGroup::TwoFingers => "Two fingers",
            TouchGroup::ThreeFingers => "Three fingers",
            TouchGroup::SecondFingerGas => "Second finger while holding gas",
            TouchGroup::SecondFingerBrake => "Second finger while holding brake",
        }
    }

    /// A second finger's gesture needs a first finger on a pedal.
    pub fn second_finger(self) -> bool {
        matches!(
            self,
            TouchGroup::SecondFingerGas | TouchGroup::SecondFingerBrake
        )
    }
}

/// One gesture a command can go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TouchRow {
    pub layer: TouchLayer,
    pub gesture: Gesture,
    /// The settings file's id.
    pub id: &'static str,
    /// What Settings and the confirmation line call it.
    pub name: &'static str,
    /// Its name inside its group: a second-finger row drops the hold.
    pub short: &'static str,
    /// The gesture as an instruction that opens a sentence.
    pub instruction: &'static str,
    /// The gesture as a noun, to follow a verb in a spoken prompt.
    pub noun: &'static str,
    pub carry: Carry,
    pub group: TouchGroup,
    pub default: TouchCommand,
    /// A gesture that was fixed until 2026-12. At its default it names its
    /// command before the older slots do, and the driving help describes
    /// it in its own sentences rather than listing it.
    pub was_fixed: bool,
    /// What Practice gestures says for the row at its default, where that
    /// is worded its own way rather than "Name: Command.".
    pub practice: Option<Practice>,
}

impl TouchRow {
    const fn step(
        gesture: Gesture,
        id: &'static str,
        name: &'static str,
        instruction: &'static str,
        noun: &'static str,
        group: TouchGroup,
        default: TouchCommand,
    ) -> Self {
        Self {
            layer: TouchLayer::Driving,
            gesture,
            id,
            name,
            short: name,
            instruction,
            noun,
            carry: Carry::Step,
            group,
            default,
            was_fixed: false,
            practice: None,
        }
    }

    const fn hold(mut self) -> Self {
        self.carry = Carry::Hold;
        self
    }

    const fn hold_without_lift(mut self) -> Self {
        self.carry = Carry::HoldWithoutLift;
        self
    }

    const fn short(mut self, short: &'static str) -> Self {
        self.short = short;
        self
    }

    const fn was_fixed(mut self) -> Self {
        self.was_fixed = true;
        self
    }

    const fn practice(mut self, words: Practice) -> Self {
        self.practice = Some(words);
        self
    }
}

/// Practice's own words for a row at its default. The words are kept as
/// they were while the gesture was fixed, so their translations still match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Practice {
    /// The whole line.
    Line(&'static str),
    /// The command, read as "Name: Command.".
    Does(&'static str),
}

const fn run(action: Action) -> TouchCommand {
    TouchCommand::Action(action)
}

use TouchGroup::{OneFinger, SecondFingerBrake, SecondFingerGas, ThreeFingers, TwoFingers};

/// Every row, in screen order.
pub const ROWS: &[TouchRow] = &[
    // One finger.
    TouchRow::step(
        Gesture::Tap,
        "tap",
        "Tap",
        "Tap",
        "a tap",
        OneFinger,
        run(Action::Speed),
    ),
    TouchRow::step(
        Gesture::DoubleTap,
        "double_tap",
        "Double tap",
        "Double tap",
        "a double tap",
        OneFinger,
        TouchCommand::AnswerRoad,
    )
    .was_fixed(),
    TouchRow::step(
        Gesture::SwipeUp,
        "swipe_up",
        "Flick up",
        "Flick up",
        "a flick up",
        OneFinger,
        run(Action::CruiseUp),
    ),
    TouchRow::step(
        Gesture::SwipeDown,
        "swipe_down",
        "Flick down",
        "Flick down",
        "a flick down",
        OneFinger,
        run(Action::CruiseDown),
    ),
    TouchRow::step(
        Gesture::SwipeLeft,
        "swipe_left",
        "Flick left",
        "Flick left",
        "a flick left",
        OneFinger,
        run(Action::SteerLeft),
    )
    .was_fixed()
    .practice(Practice::Does("Change lanes left")),
    TouchRow::step(
        Gesture::SwipeRight,
        "swipe_right",
        "Flick right",
        "Flick right",
        "a flick right",
        OneFinger,
        run(Action::SteerRight),
    )
    .was_fixed()
    .practice(Practice::Does("Change lanes right")),
    TouchRow::step(
        Gesture::HoldUpperBegan,
        "swipe_up_hold",
        "Swipe up and hold",
        "Swipe up and hold",
        "a swipe up and hold",
        OneFinger,
        run(Action::Accelerate),
    )
    .hold()
    .was_fixed()
    .practice(Practice::Line("Swipe up and hold: gas. Lift to coast.")),
    TouchRow::step(
        Gesture::HoldLowerBegan,
        "swipe_down_hold",
        "Swipe down and hold",
        "Swipe down and hold",
        "a swipe down and hold",
        OneFinger,
        run(Action::Brake),
    )
    .hold()
    .was_fixed()
    .practice(Practice::Line("Swipe down and hold: brake.")),
    TouchRow::step(
        Gesture::HoldLeftBegan,
        "swipe_left_hold",
        "Swipe left and hold",
        "Swipe left and hold",
        "a swipe left and hold",
        OneFinger,
        run(Action::SteerLeft),
    )
    .hold()
    .was_fixed()
    .practice(Practice::Line("Swipe left and hold: steer left.")),
    TouchRow::step(
        Gesture::HoldRightBegan,
        "swipe_right_hold",
        "Swipe right and hold",
        "Swipe right and hold",
        "a swipe right and hold",
        OneFinger,
        run(Action::SteerRight),
    )
    .hold()
    .was_fixed()
    .practice(Practice::Line("Swipe right and hold: steer right.")),
    TouchRow::step(
        Gesture::DeepSwipeDownBegan,
        "deep_swipe_down",
        "Deep swipe down",
        "Swipe down deep and hold",
        "a deep swipe down",
        OneFinger,
        run(Action::EmergencyBrake),
    )
    .hold()
    .was_fixed()
    .practice(Practice::Line(
        "Deep swipe down: emergency brake, or the parking brake when stopped.",
    )),
    TouchRow::step(
        Gesture::StillHoldBegan,
        "still_hold",
        "Hold still",
        "Hold one finger still for half a second",
        "a still hold for half a second",
        OneFinger,
        run(Action::Straighten),
    )
    .hold()
    .was_fixed()
    .practice(Practice::Line("Hold still: straighten the wheel.")),
    // Two fingers.
    TouchRow::step(
        Gesture::TwoFingerTap,
        "two_finger_single_tap",
        "Two-finger tap",
        "Tap with two fingers",
        "a two-finger tap",
        TwoFingers,
        TouchCommand::StopSpeech,
    )
    .was_fixed(),
    TouchRow::step(
        Gesture::MagicTap,
        "magic_tap",
        "Two-finger double tap",
        "Double tap with two fingers",
        "a two-finger double tap",
        TwoFingers,
        TouchCommand::Pause,
    ),
    TouchRow::step(
        Gesture::TwoFingerSwipeUp,
        "two_finger_swipe_up",
        "Two-finger flick up",
        "Flick up with two fingers",
        "a two-finger flick up",
        TwoFingers,
        TouchCommand::Help,
    )
    .was_fixed()
    .practice(Practice::Does("Help")),
    TouchRow::step(
        Gesture::TwoFingerSwipeDown,
        "two_finger_swipe_down",
        "Two-finger flick down",
        "Flick down with two fingers",
        "a two-finger flick down",
        TwoFingers,
        TouchCommand::Pause,
    )
    .was_fixed(),
    TouchRow::step(
        Gesture::TwoFingerSwipeLeft,
        "two_finger_swipe_left",
        "Two-finger flick left",
        "Flick left with two fingers",
        "a two-finger flick left",
        TwoFingers,
        TouchCommand::PreviousMessage,
    )
    .was_fixed(),
    TouchRow::step(
        Gesture::TwoFingerSwipeRight,
        "two_finger_swipe_right",
        "Two-finger flick right",
        "Flick right with two fingers",
        "a two-finger flick right",
        TwoFingers,
        TouchCommand::NextMessage,
    )
    .was_fixed(),
    TouchRow::step(
        Gesture::HornHoldBegan,
        "two_finger_hold",
        "Two-finger hold",
        "Hold two fingers",
        "a two-finger hold",
        TwoFingers,
        run(Action::Horn),
    )
    .hold()
    .was_fixed()
    .practice(Practice::Line("Two-finger hold: horn.")),
    TouchRow::step(
        Gesture::RotateRight,
        "two_finger_turn_right",
        "Two-finger turn right",
        "Turn two fingers right",
        "a two-finger turn to the right",
        TwoFingers,
        TouchCommand::StartEngine,
    )
    .was_fixed()
    .practice(Practice::Line("Two-finger turn right: start the engine.")),
    TouchRow::step(
        Gesture::RotateLeft,
        "two_finger_turn_left",
        "Two-finger turn left",
        "Turn two fingers left",
        "a two-finger turn to the left",
        TwoFingers,
        TouchCommand::StopEngine,
    )
    .was_fixed()
    .practice(Practice::Line(
        "Two-finger turn left: stop the engine when the truck is stopped.",
    )),
    // Three fingers.
    TouchRow::step(
        Gesture::ThreeFingerTap,
        "three_finger_tap",
        "Three-finger tap",
        "Tap with three fingers",
        "a three-finger tap",
        ThreeFingers,
        TouchCommand::CommandList,
    )
    .was_fixed(),
    TouchRow::step(
        Gesture::ThreeFingerSwipeUp,
        "three_finger_swipe_up",
        "Three-finger flick up",
        "Flick up with three fingers",
        "a three-finger flick up",
        ThreeFingers,
        run(Action::Route),
    ),
    TouchRow::step(
        Gesture::ThreeFingerSwipeDown,
        "three_finger_swipe_down",
        "Three-finger flick down",
        "Flick down with three fingers",
        "a three-finger flick down",
        ThreeFingers,
        run(Action::Upcoming),
    ),
    TouchRow::step(
        Gesture::ThreeFingerSwipeLeft,
        "three_finger_swipe_left",
        "Three-finger flick left",
        "Flick left with three fingers",
        "a three-finger flick left",
        ThreeFingers,
        run(Action::RadioTunePrev),
    )
    .was_fixed()
    .practice(Practice::Does("Previous radio station")),
    TouchRow::step(
        Gesture::ThreeFingerSwipeRight,
        "three_finger_swipe_right",
        "Three-finger flick right",
        "Flick right with three fingers",
        "a three-finger flick right",
        ThreeFingers,
        run(Action::RadioTuneNext),
    )
    .was_fixed()
    .practice(Practice::Does("Next radio station")),
    TouchRow::step(
        Gesture::ThreeFingerHoldBegan,
        "three_finger_hold",
        "Three-finger hold",
        "Hold three fingers on the screen",
        "a three-finger hold",
        ThreeFingers,
        run(Action::Radio),
    )
    .hold_without_lift(),
    // A second finger while the first holds gas.
    TouchRow::step(
        Gesture::UpperHoldTap,
        "top_hold_tap",
        "Gas hold, tap with a second finger",
        "Hold gas and tap with a second finger",
        "a second-finger tap while holding gas",
        SecondFingerGas,
        run(Action::Cruise),
    )
    .short("Tap"),
    TouchRow::step(
        Gesture::UpperHoldDoubleTap,
        "top_hold_double_tap",
        "Gas hold, double tap with a second finger",
        "Hold gas and double tap with a second finger",
        "a second-finger double tap while holding gas",
        SecondFingerGas,
        TouchCommand::Nothing,
    )
    .short("Double tap"),
    TouchRow::step(
        Gesture::UpperHoldSwipeUp,
        "top_hold_swipe_up",
        "Gas hold, flick up with a second finger",
        "Hold gas and flick up with a second finger",
        "a second-finger flick up while holding gas",
        SecondFingerGas,
        run(Action::ShiftUp),
    )
    .short("Flick up"),
    TouchRow::step(
        Gesture::UpperHoldSwipeDown,
        "top_hold_swipe_down",
        "Gas hold, flick down with a second finger",
        "Hold gas and flick down with a second finger",
        "a second-finger flick down while holding gas",
        SecondFingerGas,
        run(Action::ShiftDown),
    )
    .short("Flick down"),
    TouchRow::step(
        Gesture::UpperHoldSwipeLeft,
        "top_hold_swipe_left",
        "Gas hold, flick left with a second finger",
        "Hold gas and flick left with a second finger",
        "a second-finger flick left while holding gas",
        SecondFingerGas,
        run(Action::SteerLeft),
    )
    .short("Flick left"),
    TouchRow::step(
        Gesture::UpperHoldSwipeRight,
        "top_hold_swipe_right",
        "Gas hold, flick right with a second finger",
        "Hold gas and flick right with a second finger",
        "a second-finger flick right while holding gas",
        SecondFingerGas,
        run(Action::SteerRight),
    )
    .short("Flick right"),
    // A second finger while the first holds the brake.
    TouchRow::step(
        Gesture::LowerHoldTap,
        "bottom_hold_tap",
        "Brake hold, tap with a second finger",
        "Hold the brake and tap with a second finger",
        "a second-finger tap while holding brake",
        SecondFingerBrake,
        run(Action::EngineBrake),
    )
    .short("Tap"),
    TouchRow::step(
        Gesture::LowerHoldDoubleTap,
        "bottom_hold_double_tap",
        "Brake hold, double tap with a second finger",
        "Hold the brake and double tap with a second finger",
        "a second-finger double tap while holding brake",
        SecondFingerBrake,
        TouchCommand::Nothing,
    )
    .short("Double tap"),
    TouchRow::step(
        Gesture::LowerHoldSwipeUp,
        "bottom_hold_swipe_up",
        "Brake hold, flick up with a second finger",
        "Hold the brake and flick up with a second finger",
        "a second-finger flick up while holding brake",
        SecondFingerBrake,
        run(Action::ShiftUp),
    )
    .short("Flick up"),
    TouchRow::step(
        Gesture::LowerHoldSwipeDown,
        "bottom_hold_swipe_down",
        "Brake hold, flick down with a second finger",
        "Hold the brake and flick down with a second finger",
        "a second-finger flick down while holding brake",
        SecondFingerBrake,
        run(Action::ShiftDown),
    )
    .short("Flick down"),
    TouchRow::step(
        Gesture::LowerHoldSwipeLeft,
        "bottom_hold_swipe_left",
        "Brake hold, flick left with a second finger",
        "Hold the brake and flick left with a second finger",
        "a second-finger flick left while holding brake",
        SecondFingerBrake,
        run(Action::SteerLeft),
    )
    .short("Flick left"),
    TouchRow::step(
        Gesture::LowerHoldSwipeRight,
        "bottom_hold_swipe_right",
        "Brake hold, flick right with a second finger",
        "Hold the brake and flick right with a second finger",
        "a second-finger flick right while holding brake",
        SecondFingerBrake,
        run(Action::SteerRight),
    )
    .short("Flick right"),
];

/// Gestures that never get a row, each for a reason a player can be told.
/// The table test holds every gesture to a row, this list or the next.
#[cfg(test)]
pub const FIXED: &[(Gesture, &str)] = &[
    (
        Gesture::Escape,
        "the two-finger scrub always goes back, and pauses a drive",
    ),
    (Gesture::Activate, "VoiceOver's own double tap"),
    (Gesture::Increment, "VoiceOver's own swipe up"),
    (Gesture::Decrement, "VoiceOver's own swipe down"),
    (Gesture::KeyboardConnected, "a notice, not a gesture"),
    (Gesture::KeyboardDisconnected, "a notice, not a gesture"),
    (Gesture::HoldEnded, "the lift that ends a hold"),
    (Gesture::SecondSteerEnded, "the lift that ends a hold"),
    (
        Gesture::EmergencyBrakeHoldBegan,
        "the old emergency brake hold, kept for an old touch surface",
    ),
];

/// Gestures that run what another row runs, so they get no row of their
/// own: a second finger's swipe and hold does what the same swipe and hold
/// does alone.
pub const FOLLOWS: &[(Gesture, Gesture)] = &[
    (Gesture::SecondSteerLeftBegan, Gesture::HoldLeftBegan),
    (Gesture::SecondSteerRightBegan, Gesture::HoldRightBegan),
];
