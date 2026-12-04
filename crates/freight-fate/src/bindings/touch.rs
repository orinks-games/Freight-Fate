//! Touch gestures at the wheel: which command each driving gesture runs.
//!
//! A gesture here is a row of [`table::ROWS`] holding one command, the way a
//! pad button holds one action, so a direct gesture replaces the trip
//! through the command list. [`KeyBindings::resolve`] is the one place a
//! gesture becomes a command. A hold row can also keep a held control
//! pressed (gas, brake, steering, the emergency brake, straighten, the
//! horn) until the fingers lift; [`ff_core::touch_holds`] keeps track of
//! what is pressed. The gestures that have no row keep their meaning at the
//! wheel: the scrub, and a second finger's swipe and hold, which runs what
//! the same swipe and hold runs alone (the table's `FIXED` and `FOLLOWS`
//! lists). The settings file stores only the rows the player changed
//! (`tap=fuel;magic_tap=none`); an entry for a gesture that has no row is
//! ignored on load.
//!
//! Accelerate and Brake always keep a hold: a change that would leave one
//! on no hold swaps with the hold that ran the chosen command, or is
//! refused ([`TouchSet`]), and a saved layout without one gets its default
//! row back on load.

use std::collections::HashMap;

use super::{entries, Action, KeyBindings};
use crate::touch::Gesture;
use ff_core::touch_holds::HeldControl;

mod menu;
mod menu_lines;
mod table;
mod words;

pub use menu::{
    menu_follows, menu_row, MenuCommand, MenuRow, MenuSet, MENU_GROUPS, MENU_ROWS, MUST_KEEP,
};
pub(super) use menu::{parse_menu, saved_menu};
pub use table::{Carry, Practice, TouchGroup, TouchLayer, TouchRow};
pub use words::{PairWords, TouchForm};

/// What a driving gesture does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchCommand {
    Action(Action),
    /// The pause menu, which is Escape rather than an [`Action`].
    Pause,
    /// The grouped driving command list the three-finger tap opens, for a
    /// player whose three-finger tap lands as one finger.
    CommandList,
    /// Whatever the road is asking for: an exit or a stop in reach, a
    /// trooper's pull-over, the gate's arrival question, the stop the truck
    /// is waiting at ([`crate::touch::RoadOffer`]).
    AnswerRoad,
    /// Stop the driving voice, as Control does.
    StopSpeech,
    /// The driving help, as F1 does.
    Help,
    PreviousMessage,
    NextMessage,
    /// Start the engine; says so if it already runs.
    StartEngine,
    /// Stop the engine, only with the truck stopped.
    StopEngine,
    /// Tilt steering takes level again from the pose the phone is in.
    SetTiltLevel,
    Nothing,
}

impl TouchCommand {
    pub fn label(self) -> &'static str {
        match self {
            TouchCommand::Action(action) => action.label(),
            TouchCommand::Pause => "Pause",
            TouchCommand::CommandList => "Driving command list",
            TouchCommand::AnswerRoad => "Take an exit, pull over or confirm arrival",
            TouchCommand::StopSpeech => "Stop speech",
            TouchCommand::Help => "Driving help",
            TouchCommand::PreviousMessage => "Previous message",
            TouchCommand::NextMessage => "Next message",
            TouchCommand::StartEngine => "Start the engine",
            TouchCommand::StopEngine => "Stop the engine",
            TouchCommand::SetTiltLevel => "Set tilt level",
            TouchCommand::Nothing => "Nothing",
        }
    }

    /// The commands that are not an [`Action`], with their saved ids.
    const OWN: &'static [(TouchCommand, &'static str)] = &[
        (TouchCommand::Nothing, "none"),
        (TouchCommand::Pause, "pause"),
        (TouchCommand::CommandList, "command_list"),
        (TouchCommand::AnswerRoad, "answer_road"),
        (TouchCommand::StopSpeech, "stop_speech"),
        (TouchCommand::Help, "help"),
        (TouchCommand::PreviousMessage, "previous_message"),
        (TouchCommand::NextMessage, "next_message"),
        (TouchCommand::StartEngine, "start_engine"),
        (TouchCommand::StopEngine, "stop_engine"),
        (TouchCommand::SetTiltLevel, "set_tilt_level"),
    ];

    /// The command a How to play placeholder or a saved id names: one of
    /// the commands that are not an [`Action`], else an action.
    pub fn from_id(id: &str) -> Option<TouchCommand> {
        Self::OWN
            .iter()
            .find(|(_, own)| *own == id)
            .map(|(command, _)| *command)
            .or_else(|| Action::from_id(id).map(TouchCommand::Action))
    }

    fn saved(self) -> &'static str {
        match self {
            TouchCommand::Action(action) => action.id(),
            own => Self::OWN
                .iter()
                .find(|(command, _)| *command == own)
                .map_or("none", |(_, id)| *id),
        }
    }

    /// The command a saved id names, if a gesture that carries `carry`
    /// can run it.
    fn parse(text: &str, carry: Carry) -> Option<TouchCommand> {
        if let Some((command, _)) = Self::OWN.iter().find(|(_, id)| *id == text) {
            return Some(*command);
        }
        Action::from_id(text)
            .map(TouchCommand::Action)
            .filter(|command| command.runs_on(carry))
    }

    /// Whether a gesture that carries `carry` can run this command: a held
    /// control only on a hold that lifts, everything else anywhere.
    pub fn runs_on(self, carry: Carry) -> bool {
        match self {
            TouchCommand::Action(action) => step_runs(action) || (carry.holds() && action.held()),
            _ => true,
        }
    }

    /// The held control this command keeps pressed on a hold.
    pub fn held_control(self) -> Option<HeldControl> {
        match self {
            TouchCommand::Action(action) => held_control(action),
            _ => None,
        }
    }

    /// Every command a gesture can run, in the order the picker reads them.
    /// The held controls are left out: a tap cannot hold a pedal.
    pub fn all() -> impl Iterator<Item = TouchCommand> {
        Self::OWN.iter().map(|(command, _)| *command).chain(
            Action::all()
                .filter(|action| step_runs(*action))
                .map(TouchCommand::Action),
        )
    }
}

/// Whether a step gesture can run `action`: one-time actions, and steering,
/// which on a step is one lane.
fn step_runs(action: Action) -> bool {
    !action.held() || matches!(action, Action::SteerLeft | Action::SteerRight)
}

/// The held control `action` is, if it is one.
pub fn held_control(action: Action) -> Option<HeldControl> {
    Some(match action {
        Action::Accelerate => HeldControl::Accelerate,
        Action::Brake => HeldControl::Brake,
        Action::SteerLeft => HeldControl::SteerLeft,
        Action::SteerRight => HeldControl::SteerRight,
        Action::EmergencyBrake => HeldControl::EmergencyBrake,
        Action::Straighten => HeldControl::Straighten,
        Action::Horn => HeldControl::Horn,
        _ => return None,
    })
}

/// The action a held control is.
pub fn control_action(control: HeldControl) -> Action {
    match control {
        HeldControl::Accelerate => Action::Accelerate,
        HeldControl::Brake => Action::Brake,
        HeldControl::SteerLeft => Action::SteerLeft,
        HeldControl::SteerRight => Action::SteerRight,
        HeldControl::EmergencyBrake => Action::EmergencyBrake,
        HeldControl::Straighten => Action::Straighten,
        HeldControl::Horn => Action::Horn,
    }
}

/// The commands that must always keep a hold.
const MUST_HOLD: [TouchCommand; 2] = [
    TouchCommand::Action(Action::Accelerate),
    TouchCommand::Action(Action::Brake),
];

/// What [`KeyBindings::set_touch_command`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchSet {
    /// The command went on the gesture.
    Set,
    /// The command went on the gesture, and `other`, which ran it, took
    /// `stranded`, the command the gesture ran before, so that one keeps a
    /// hold.
    Swapped {
        other: Gesture,
        stranded: TouchCommand,
    },
    /// Nothing changed: `stranded` would have been left on no hold, and no
    /// hold that ran the chosen command could take it.
    Refused { stranded: TouchCommand },
}

/// The gesture whose row a gesture with no row of its own follows: a second
/// finger's swipe and hold runs what the same swipe and hold runs alone.
pub fn touch_follows(gesture: Gesture) -> Gesture {
    table::FOLLOWS
        .iter()
        .find(|(follower, _)| *follower == gesture)
        .map_or(gesture, |(_, row)| *row)
}

/// The driving rows, in screen order.
pub fn touch_rows() -> impl Iterator<Item = &'static TouchRow> {
    table::ROWS
        .iter()
        .filter(|row| row.layer == TouchLayer::Driving)
}

/// The driving row for `gesture`; `None` for a fixed one.
pub fn touch_row(gesture: Gesture) -> Option<&'static TouchRow> {
    touch_rows().find(|row| row.gesture == gesture)
}

/// Every gesture a driving command can go on, in screen order.
pub fn touch_slots() -> impl Iterator<Item = Gesture> {
    touch_rows().map(|row| row.gesture)
}

/// What the screen reader calls a row's gesture; `None` for a fixed one.
pub fn touch_gesture_name(gesture: Gesture) -> Option<&'static str> {
    touch_row(gesture).map(|row| row.name)
}

/// The moved rows a saved `touch_bindings` string describes; unreadable
/// entries are ignored.
/// A layout that leaves Accelerate or Brake on no hold gets that control's
/// default row back.
pub(super) fn parse_touch(text: &str) -> HashMap<Gesture, TouchCommand> {
    let mut out = HashMap::new();
    for (id, value) in entries(text) {
        let Some(row) = touch_rows().find(|row| row.id == id) else {
            continue;
        };
        if let Some(command) = TouchCommand::parse(value, row.carry) {
            out.insert(row.gesture, command);
        }
    }
    repair_must_hold(&mut out);
    out
}

/// Give a command that must keep a hold its default row back, for each one
/// a layout leaves on none. Restoring one row can strand the other, so it
/// runs until nothing changes.
fn repair_must_hold(moved: &mut HashMap<Gesture, TouchCommand>) {
    let runs = |moved: &HashMap<Gesture, TouchCommand>, command: TouchCommand| {
        touch_rows()
            .filter(|row| row.carry.holds())
            .any(|row| moved.get(&row.gesture).copied().unwrap_or(row.default) == command)
    };
    loop {
        let Some(command) = MUST_HOLD.into_iter().find(|c| !runs(moved, *c)) else {
            return;
        };
        let Some(row) = touch_rows().find(|row| row.default == command) else {
            return;
        };
        if moved.remove(&row.gesture).is_none() {
            return;
        }
        log::warn!(
            "touch bindings: {} had no hold, so {} runs it again",
            command.label(),
            row.name
        );
    }
}

pub(super) fn saved_touch(moved: &HashMap<Gesture, TouchCommand>) -> String {
    touch_rows()
        .filter_map(|row| {
            moved
                .get(&row.gesture)
                .map(|command| format!("{}={}", row.id, command.saved()))
        })
        .collect::<Vec<_>>()
        .join(";")
}

/// A row's gesture as a noun, to follow a verb in a spoken prompt ("press a
/// two-finger tap"); `None` for a fixed one.
pub fn touch_gesture_noun(gesture: Gesture) -> Option<String> {
    touch_row(gesture).map(|row| words_default().row_noun(row))
}

/// The default layout, for words that do not depend on the player's.
fn words_default() -> KeyBindings {
    KeyBindings::default()
}

/// The driving row for `gesture`, for the words module.
fn row_for_gesture(gesture: Gesture) -> Option<&'static TouchRow> {
    touch_row(gesture)
}

/// Whether a row's gesture needs a pedal held.
pub fn touch_second_finger(gesture: Gesture) -> bool {
    touch_row(gesture).is_some_and(|row| row.group.second_finger())
}

/// Where a touch name looks for a command first.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// The plain gesture first: a held control's fixed gesture, then a
    /// one-finger or multi-finger row (its default row first), then a
    /// second-finger row.
    Plain,
    /// A pedal is held, so a second-finger row comes before the rest.
    PedalHeld,
}

/// How a touch player reaches a command: a row's gesture, or a row then a
/// double tap on the command list's first row (the Status menu).
#[derive(Clone, Copy)]
enum Way {
    Row(&'static TouchRow),
    ListFirst(&'static TouchRow),
}

impl Way {
    fn instruction(self, b: &KeyBindings) -> String {
        // Choose always has a gesture in menus.
        let choose = || {
            b.menu_words(MenuCommand::Choose, TouchForm::Mid)
                .unwrap_or_default()
        };
        match self {
            Way::Row(row) => b.row_instruction(row).into_owned(),
            // The default keeps its own words, so its translations match.
            Way::ListFirst(row)
                if row.gesture == Gesture::ThreeFingerTap
                    && b.menu_at_default(MenuCommand::Choose) =>
            {
                "Tap with three fingers, then double tap".to_string()
            }
            Way::ListFirst(row) if b.menu_at_default(MenuCommand::Choose) => {
                let instruction = b.row_instruction(row);
                format!("{instruction}, then double tap")
            }
            Way::ListFirst(row) => {
                let instruction = b.row_instruction(row);
                format!("{instruction}, then {}", choose())
            }
        }
    }

    fn noun(self, b: &KeyBindings) -> String {
        let choose = || {
            b.menu_words(MenuCommand::Choose, TouchForm::Noun)
                .unwrap_or_default()
        };
        match self {
            Way::Row(row) => b.row_noun(row),
            Way::ListFirst(row)
                if row.gesture == Gesture::ThreeFingerTap
                    && b.menu_at_default(MenuCommand::Choose) =>
            {
                "a three-finger tap then a double tap".to_string()
            }
            Way::ListFirst(row) if b.menu_at_default(MenuCommand::Choose) => {
                format!("{} then a double tap", b.row_noun(row))
            }
            Way::ListFirst(row) => format!("{} then {}", b.row_noun(row), choose()),
        }
    }
}

impl KeyBindings {
    /// The command `gesture` runs in `layer` today; `None` for a gesture
    /// with no row there. The one place a gesture becomes a command.
    pub fn resolve(&self, layer: TouchLayer, gesture: Gesture) -> Option<TouchCommand> {
        let row = table::ROWS
            .iter()
            .find(|row| row.layer == layer && row.gesture == gesture)?;
        Some(self.touch.get(&gesture).copied().unwrap_or(row.default))
    }

    /// The command a driving gesture runs today; `None` for a fixed one.
    pub fn touch_command(&self, gesture: Gesture) -> Option<TouchCommand> {
        self.resolve(TouchLayer::Driving, gesture)
    }

    fn runs(&self, row: &TouchRow, command: TouchCommand) -> bool {
        self.touch_command(row.gesture) == Some(command)
    }

    /// The plain row that names `command`: its default row while that still
    /// runs it (a row that was fixed before the others), else the first
    /// plain row in screen order that runs it.
    fn plain_row(&self, command: TouchCommand) -> Option<&'static TouchRow> {
        let plain = || touch_rows().filter(|row| !row.group.second_finger());
        plain()
            .filter(|row| row.default == command && row.was_fixed)
            .chain(plain().filter(|row| row.default == command))
            .chain(plain())
            .find(|row| self.runs(row, command))
    }

    fn second_finger_row(&self, command: TouchCommand) -> Option<&'static TouchRow> {
        touch_rows().find(|row| row.group.second_finger() && self.runs(row, command))
    }

    /// The row for the first of `commands` a plain row runs, else the first
    /// a second-finger row runs (the other way round with a pedal held).
    fn row_for(&self, commands: &[TouchCommand], reach: Reach) -> Option<&'static TouchRow> {
        let plain = || commands.iter().find_map(|c| self.plain_row(*c));
        let held = || commands.iter().find_map(|c| self.second_finger_row(*c));
        match reach {
            Reach::Plain => plain().or_else(held),
            Reach::PedalHeld => held().or_else(plain),
        }
    }

    /// How a touch player reaches `action`. Some actions have a touch
    /// command that stands for them: the road's answer for Take exit, the
    /// engine turn for Engine, cruise's flick for cruise on, and the
    /// command list's first row for the Status menu.
    fn way_to(&self, action: Action, reach: Reach) -> Option<Way> {
        let own = TouchCommand::Action(action);
        let stand_in = match action {
            Action::TakeExit => Some(TouchCommand::AnswerRoad),
            Action::Engine => Some(TouchCommand::StartEngine),
            _ => None,
        };
        // With cruise off, a plain gesture on Raise the cruise target turns
        // it on, so that gesture names cruise on first.
        if matches!(action, Action::Cruise | Action::CruiseResume) && reach == Reach::Plain {
            if let Some(row) = self.plain_row(TouchCommand::Action(Action::CruiseUp)) {
                return Some(Way::Row(row));
            }
        }
        let commands: Vec<TouchCommand> = std::iter::once(own).chain(stand_in).collect();
        if let Some(row) = self.row_for(&commands, reach) {
            return Some(Way::Row(row));
        }
        if action == Action::Status {
            return self
                .row_for(&[TouchCommand::CommandList], reach)
                .map(Way::ListFirst);
        }
        None
    }

    /// The hold row that keeps held `action` pressed: its default row while
    /// that still runs it, else the first in screen order. Steering is left
    /// to the rows' own order, where its flicks come first.
    pub(super) fn hold_row(&self, action: Action) -> Option<&'static TouchRow> {
        if !action.held() || matches!(action, Action::SteerLeft | Action::SteerRight) {
            return None;
        }
        let command = TouchCommand::Action(action);
        let holds = || touch_rows().filter(|row| row.carry.holds());
        holds()
            .filter(|row| row.default == command)
            .chain(holds())
            .find(|row| self.runs(row, command))
    }

    fn instruction_in(&self, action: Action, reach: Reach) -> Option<String> {
        let fixed = self
            .hold_row(action)
            .map(|row| self.row_instruction(row).into_owned());
        let row = || self.way_to(action, reach).map(|way| way.instruction(self));
        match reach {
            Reach::Plain => fixed.or_else(row),
            Reach::PedalHeld => row().or(fixed),
        }
    }

    fn noun_in(&self, action: Action, reach: Reach) -> Option<String> {
        let fixed = self.hold_row(action).map(|row| self.row_noun(row));
        let row = || self.way_to(action, reach).map(|way| way.noun(self));
        match reach {
            Reach::Plain => fixed.or_else(row),
            Reach::PedalHeld => row().or(fixed),
        }
    }

    /// How a touch player runs `action`, as an instruction that opens a
    /// sentence. The plain gesture comes first: a held control's fixed
    /// gesture, then a one-finger or multi-finger row, then a second-finger
    /// row. `None` when only the driving command list has it.
    pub fn touch_instruction(&self, action: Action) -> Option<String> {
        self.instruction_in(action, Reach::Plain)
    }

    /// [`Self::touch_instruction`] for a sentence about a held pedal: a
    /// second-finger row comes first ("Cruise paused. Hold gas and tap
    /// with a second finger to cancel it.").
    pub fn touch_instruction_while_pedal(&self, action: Action) -> Option<String> {
        self.instruction_in(action, Reach::PedalHeld)
    }

    /// How a touch player runs `action`, as a noun for a spoken prompt:
    /// the gesture [`Self::touch_gesture_for`] names, else its row on the
    /// driving command list.
    pub fn touch_noun(&self, action: Action) -> String {
        self.touch_words(TouchCommand::Action(action), TouchForm::Noun)
            .unwrap_or_else(|| action.label().to_string())
    }

    /// The gesture that runs `action` at the wheel, as a noun, in the same
    /// order as [`Self::touch_instruction`]; `None` when only the driving
    /// command list has it.
    pub fn touch_gesture_for(&self, action: Action) -> Option<String> {
        self.noun_in(action, Reach::Plain)
    }

    /// The gesture that runs a touch command at the wheel, as a noun;
    /// `None` when no gesture runs it.
    pub fn touch_command_noun(&self, command: TouchCommand) -> Option<String> {
        if let TouchCommand::Action(action) = command {
            return self.touch_gesture_for(action);
        }
        self.row_for_command(command).map(|row| self.row_noun(row))
    }

    /// The row that names a touch command that is not an [`Action`].
    fn row_for_command(&self, command: TouchCommand) -> Option<&'static TouchRow> {
        self.row_for(&[command], Reach::Plain)
    }

    /// The touch phrase for a `control_hint` action id; `None` leaves the
    /// fixed table's wording (the pedal holds and the menu's double tap).
    pub fn hint_touch_phrase(&self, hint: &str) -> Option<String> {
        Some(match hint {
            "gears" => format!(
                "{} and {}",
                self.touch_noun(Action::ShiftUp),
                self.touch_noun(Action::ShiftDown)
            ),
            "gear_first" => self.touch_noun(Action::ShiftUp),
            // A menu's choice: the table's "a double tap" while Choose is
            // there, else the gesture that runs it.
            "confirm" => return self.menu_moved(MenuCommand::Choose, TouchForm::Noun),
            // The scrub always pauses, whatever the rows hold.
            "pause" => self
                .touch_command_noun(TouchCommand::Pause)
                .unwrap_or_else(|| "a two-finger scrub".to_string()),
            "help" => self
                .touch_words(TouchCommand::Help, TouchForm::Noun)
                .unwrap_or_default(),
            // With no gesture on it, a hint about stopping speech is left
            // out rather than naming a gesture that does something else.
            "stop_event_voice" => self
                .touch_command_noun(TouchCommand::StopSpeech)
                .unwrap_or_default(),
            // "Hold {} to accelerate": the default keeps the table's "a
            // swipe up".
            "accelerate" => {
                if self.hold_row(Action::Accelerate) == touch_row(Gesture::HoldUpperBegan) {
                    return None;
                }
                self.held_noun(Action::Accelerate).unwrap_or_default()
            }
            other => {
                let action = super::hint_action(other)?;
                if action.held() {
                    // A held control at its default hold keeps the table's
                    // words; a moved one names its hold.
                    return match self.hold_row(action) {
                        Some(row) if row.default == TouchCommand::Action(action) => None,
                        Some(row) => Some(self.row_noun(row)),
                        None => Some(self.touch_noun(action)),
                    };
                }
                self.touch_noun(action)
            }
        })
    }

    /// Put `command` on `gesture`. Several gestures may run one command.
    /// Accelerate and Brake always keep a hold: a change that would leave
    /// the gesture's command on none hands it to the first hold, in screen
    /// order, that ran `command` (a swap), or is refused. Nothing never
    /// swaps.
    pub fn set_touch_command(&mut self, gesture: Gesture, command: TouchCommand) -> TouchSet {
        let Some(row) = touch_row(gesture) else {
            return TouchSet::Refused { stranded: command };
        };
        if !command.runs_on(row.carry) {
            return TouchSet::Refused { stranded: command };
        }
        let old = self.touch_command(gesture).unwrap_or(TouchCommand::Nothing);
        self.put_touch(row, command);
        let stranded = MUST_HOLD
            .into_iter()
            .find(|c| *c == old && !self.hold_runs(*c));
        let Some(stranded) = stranded else {
            return TouchSet::Set;
        };
        // Nothing never swaps: the player asked for no command, not for
        // the stranded one on some hold that ran nothing.
        let other = touch_rows().find(|other| {
            command != TouchCommand::Nothing
                && other.gesture != gesture
                && other.carry.holds()
                && self.runs(other, command)
        });
        match other {
            Some(other) => {
                self.put_touch(other, stranded);
                TouchSet::Swapped {
                    other: other.gesture,
                    stranded,
                }
            }
            None => {
                self.put_touch(row, old);
                TouchSet::Refused { stranded }
            }
        }
    }

    fn put_touch(&mut self, row: &TouchRow, command: TouchCommand) {
        if row.default == command {
            self.touch.remove(&row.gesture);
        } else {
            self.touch.insert(row.gesture, command);
        }
    }

    /// Whether a hold runs `command`.
    fn hold_runs(&self, command: TouchCommand) -> bool {
        touch_rows().any(|row| row.carry.holds() && self.runs(row, command))
    }

    /// Whether any driving gesture runs `command`.
    pub fn touch_runs(&self, command: TouchCommand) -> bool {
        touch_rows().any(|row| self.runs(row, command))
    }

    /// Every row back to its default, at the wheel and in menus: the whole
    /// saved layout is cleared.
    pub fn reset_touch(&mut self) {
        self.touch.clear();
        self.touch_menu.clear();
    }

    /// The moved rows as the settings file stores them, for the agent
    /// play tester's `status`.
    pub fn touch_saved(&self) -> String {
        saved_touch(&self.touch)
    }

    /// The first gesture that runs `action`, as the screen reader says it.
    pub fn touch_spoken(&self, action: Action) -> Option<&'static str> {
        touch_rows()
            .find(|row| self.runs(row, TouchCommand::Action(action)))
            .map(|row| row.name)
    }
}

#[cfg(test)]
mod tests;
