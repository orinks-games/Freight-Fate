//! The words a spoken line uses for a touch gesture, from the binding table.
//!
//! Every touch line that names a gesture asks here, by the command it
//! means, never by a gesture. A line comes in one of three shapes
//! ([`TouchForm`]): an instruction that opens a sentence ("Double tap"), the
//! same in the middle of one ("double tap"), or a noun ("a double tap").
//!
//! A command reaches a touch player one of three ways, tried in order: a
//! gesture runs it; the driving command list has it and a gesture opens
//! the list; or nothing reaches it, and the line leaves its instruction out
//! ([`KeyBindings::touch_words`] answers `None`).
//!
//! With the default layout every line keeps the literal it has always had,
//! because the tests and translations pin those strings:
//! [`KeyBindings::touch_line`] returns the caller's literal while the words
//! it would use are the default layout's, and builds the caller's template
//! with the new words only once the player has moved something.
//!
//! A second-finger gesture is named by what the first finger's hold runs
//! ([`Pedal`]): "Gas hold, tap with a second finger" while the swipe up and
//! hold runs gas, "Brake hold, ..." once gas and brake swap.

use std::borrow::Cow;
use std::sync::LazyLock;

use super::{row_for_gesture, KeyBindings, TouchCommand, TouchGroup, TouchRow};
use crate::bindings::Action;
use crate::touch::Gesture;

/// The shape a line needs a gesture's words in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchForm {
    /// An instruction that opens a sentence: "Double tap to signal."
    Opening,
    /// An instruction inside a sentence: "then double tap to check in".
    Mid,
    /// A noun: "a double tap".
    Noun,
}

/// The words for a pair of commands a line names together ("Flick left or
/// right to change lanes").
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairWords {
    /// Both run as the default layout has them: the caller keeps its line.
    Default,
    /// One or both moved: each named on its own, in the caller's form,
    /// such as "Tap with two fingers to change lanes left, or double tap
    /// with two fingers to change lanes right".
    Moved(String),
    /// No gesture runs either: the line leaves the instruction out.
    Missing,
}

/// The default layout, for telling a moved gesture from today's words.
static DEFAULTS: LazyLock<KeyBindings> = LazyLock::new(KeyBindings::default);

/// What the first finger holds under a second-finger group, which names
/// the group's gestures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pedal {
    Gas,
    Brake,
    /// The hold runs something other than a pedal, or both holds run the
    /// same command: the group is named by the swipe itself.
    SwipeUp,
    SwipeDown,
}

/// A sentence-opening instruction for the middle of a sentence.
pub(super) fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

impl KeyBindings {
    /// What the first finger's hold under `group` runs, as the group's
    /// words name it; `None` for a group that is not a second finger's.
    fn pedal(&self, group: TouchGroup) -> Option<Pedal> {
        let upper = self.touch_command(Gesture::HoldUpperBegan);
        let lower = self.touch_command(Gesture::HoldLowerBegan);
        let (mine, swipe) = match group {
            TouchGroup::SecondFingerGas => (upper, Pedal::SwipeUp),
            TouchGroup::SecondFingerBrake => (lower, Pedal::SwipeDown),
            _ => return None,
        };
        if upper == lower {
            return Some(swipe);
        }
        Some(match mine {
            Some(TouchCommand::Action(Action::Accelerate)) => Pedal::Gas,
            Some(TouchCommand::Action(Action::Brake)) => Pedal::Brake,
            _ => swipe,
        })
    }

    /// Whether a second-finger group reads as it does by default: the swipe
    /// up's group while gas holds it, the swipe down's while brake does.
    fn group_at_default(&self, group: TouchGroup) -> bool {
        match self.pedal(group) {
            Some(Pedal::Gas) => group == TouchGroup::SecondFingerGas,
            Some(Pedal::Brake) => group == TouchGroup::SecondFingerBrake,
            Some(_) => false,
            None => true,
        }
    }

    /// A group's name on the Driving gestures screen.
    pub fn group_label(&self, group: TouchGroup) -> Cow<'static, str> {
        if self.group_at_default(group) {
            return Cow::Borrowed(group.label());
        }
        Cow::Borrowed(match self.pedal(group) {
            Some(Pedal::Gas) => "Second finger while holding gas",
            Some(Pedal::Brake) => "Second finger while holding brake",
            Some(Pedal::SwipeUp) => "Second finger during a swipe up and hold",
            Some(Pedal::SwipeDown) => "Second finger during a swipe down and hold",
            None => group.label(),
        })
    }

    /// A row's name, as Settings and Practice gestures say it.
    pub fn row_name(&self, row: &TouchRow) -> Cow<'static, str> {
        if self.group_at_default(row.group) {
            return Cow::Borrowed(row.name);
        }
        let motion = row.short.to_lowercase();
        Cow::Owned(match self.pedal(row.group) {
            Some(Pedal::Gas) => format!("Gas hold, {motion} with a second finger"),
            Some(Pedal::Brake) => format!("Brake hold, {motion} with a second finger"),
            Some(Pedal::SwipeUp) => format!("Swipe up and hold, {motion} with a second finger"),
            Some(Pedal::SwipeDown) => {
                format!("Swipe down and hold, {motion} with a second finger")
            }
            None => row.name.to_string(),
        })
    }

    /// A row's gesture as an instruction that opens a sentence.
    pub fn row_instruction(&self, row: &TouchRow) -> Cow<'static, str> {
        if self.group_at_default(row.group) {
            return Cow::Borrowed(row.instruction);
        }
        let motion = row.short.to_lowercase();
        Cow::Owned(match self.pedal(row.group) {
            Some(Pedal::Gas) => format!("Hold gas and {motion} with a second finger"),
            Some(Pedal::Brake) => format!("Hold the brake and {motion} with a second finger"),
            Some(Pedal::SwipeUp) => {
                format!("Swipe up and hold, then {motion} with a second finger")
            }
            Some(Pedal::SwipeDown) => {
                format!("Swipe down and hold, then {motion} with a second finger")
            }
            None => row.instruction.to_string(),
        })
    }

    /// A row's gesture as a noun. A second-finger row's is built from the
    /// template its translations are made for; at the default it reads the
    /// same as the row's `noun`.
    pub fn row_noun(&self, row: &TouchRow) -> String {
        let motion = row.short.to_lowercase();
        match self.pedal(row.group) {
            None => row.noun.to_string(),
            Some(Pedal::Gas) => {
                let pedal = "gas";
                format!("a second-finger {motion} while holding {pedal}")
            }
            Some(Pedal::Brake) => {
                let pedal = "brake";
                format!("a second-finger {motion} while holding {pedal}")
            }
            Some(Pedal::SwipeUp) => {
                format!("a second-finger {motion} during a swipe up and hold")
            }
            Some(Pedal::SwipeDown) => {
                format!("a second-finger {motion} during a swipe down and hold")
            }
        }
    }

    /// The row whose gesture opens the driving command list.
    fn list_row(&self) -> Option<&'static TouchRow> {
        self.row_for_command(TouchCommand::CommandList)
    }

    /// The driving command list as a noun's tail: "the three-finger tap
    /// list", or the list's gesture by name once it moved.
    fn list_name(&self) -> Option<String> {
        let row = self.list_row()?;
        Some(if row.gesture == Gesture::ThreeFingerTap {
            "the three-finger tap list".to_string()
        } else {
            let gesture = lower_first(&self.row_name(row));
            format!("the {gesture} list")
        })
    }

    /// The driving command list by the gesture that opens it, for How to
    /// play: "the three-finger tap list"; `None` when no gesture opens it.
    pub fn touch_list_name(&self) -> Option<String> {
        self.list_name()
    }

    /// How the driving command list names `command`: the group it sits in
    /// (if any) and its row's label; `None` when the list does not have it.
    fn list_place(command: TouchCommand) -> Option<(Option<&'static str>, &'static str)> {
        use crate::states::driving_menu_states::{command_list_rows, CommandListRow};
        let (command, label) = match command {
            TouchCommand::Help => return Some((None, "Driving help")),
            TouchCommand::AnswerRoad => {
                let own = TouchCommand::Action(Action::TakeExit);
                (own, Action::TakeExit.label())
            }
            TouchCommand::StartEngine | TouchCommand::StopEngine => {
                let own = TouchCommand::Action(Action::Engine);
                (own, Action::Engine.label())
            }
            other => (other, other.label()),
        };
        command_list_rows().into_iter().find_map(|row| match row {
            CommandListRow::Command(listed) if listed == command => Some((None, label)),
            CommandListRow::Group(group, commands) if commands.contains(&command) => {
                Some((Some(group), label))
            }
            _ => None,
        })
    }

    /// How the driving command list reaches `command`, in `form`; `None`
    /// when the list lacks it or no gesture opens the list.
    fn list_words(&self, command: TouchCommand, form: TouchForm) -> Option<String> {
        let (group, label) = Self::list_place(command)?;
        let row = self.list_row()?;
        if form == TouchForm::Noun {
            let list = self.list_name()?;
            return Some(if row.gesture == Gesture::ThreeFingerTap {
                // The default keeps its own words, so its translations match.
                if command == TouchCommand::Help {
                    "Driving help from the three-finger tap list".to_string()
                } else {
                    format!("{label} from the three-finger tap list")
                }
            } else {
                format!("{label} from {list}")
            });
        }
        let text = if row.gesture == Gesture::ThreeFingerTap {
            // The default keeps its own words, so its translations match.
            match group {
                Some(group) => format!("Tap with three fingers and open {group} for {label}"),
                None => format!("Tap with three fingers for {label}"),
            }
        } else {
            let list = self.row_instruction(row);
            match group {
                Some(group) => format!("{list} and open {group} for {label}"),
                None => format!("{list} for {label}"),
            }
        };
        Some(match form {
            TouchForm::Mid => lower_first(&text),
            _ => text,
        })
    }

    /// The gesture that runs `command`, in `form`; `None` when no gesture
    /// does.
    fn gesture_words(&self, command: TouchCommand, form: TouchForm) -> Option<String> {
        let text = match (command, form) {
            (TouchCommand::Action(action), TouchForm::Noun) => self.touch_gesture_for(action)?,
            (TouchCommand::Action(action), _) => self.touch_instruction(action)?,
            (other, TouchForm::Noun) => self.row_noun(self.row_for_command(other)?),
            (other, _) => self
                .row_instruction(self.row_for_command(other)?)
                .into_owned(),
        };
        Some(match form {
            TouchForm::Mid => lower_first(&text),
            _ => text,
        })
    }

    /// How a touch player runs `command` now, in `form`: the gesture that
    /// runs it, else the driving command list ("Tap with three fingers and
    /// open Road and stops for Rest stop"), else `None`, and the line
    /// leaves its instruction out, the way it reads with hints off.
    ///
    /// In a prompt (the Opening and Mid forms), the road's answer never
    /// falls back to the command list: "open Road and stops for Signal for
    /// the exit or a pull-over to signal" says its purpose twice. With no
    /// gesture on it, the line drops its instruction instead.
    pub fn touch_words(&self, command: TouchCommand, form: TouchForm) -> Option<String> {
        let road_answer = matches!(
            command,
            TouchCommand::AnswerRoad | TouchCommand::Action(Action::TakeExit)
        );
        if road_answer && form != TouchForm::Noun {
            return self.gesture_words(command, form);
        }
        self.touch_words_anywhere(command, form)
    }

    /// The gesture for `command`, else the command list's row, in every
    /// form. How to play uses it, so the manual still says where the
    /// road's answer is when no gesture runs it.
    pub fn touch_words_anywhere(&self, command: TouchCommand, form: TouchForm) -> Option<String> {
        self.gesture_words(command, form)
            .or_else(|| self.list_words(command, form))
    }

    /// A line that names the gesture for `command`. `default` while the
    /// words are the default layout's, so its tests and translations still
    /// match; `moved(words)` once the player moved a gesture; `None` when
    /// nothing reaches the command.
    pub fn touch_line(
        &self,
        command: TouchCommand,
        form: TouchForm,
        default: &str,
        moved: impl FnOnce(&str) -> String,
    ) -> Option<String> {
        let now = self.touch_words(command, form)?;
        if DEFAULTS.touch_words(command, form).as_deref() == Some(now.as_str()) {
            return Some(default.to_string());
        }
        Some(moved(&now))
    }

    /// Whether every one of `commands` is named as the default layout
    /// names it.
    pub fn touch_at_default(&self, commands: &[TouchCommand]) -> bool {
        commands.iter().all(|command| {
            [TouchForm::Opening, TouchForm::Noun]
                .into_iter()
                .all(|form| {
                    self.touch_words(*command, form) == DEFAULTS.touch_words(*command, form)
                })
        })
    }

    /// The first row in screen order that runs `command` and carries
    /// `carry`, a plain row before a second finger's.
    fn row_carrying(&self, command: TouchCommand, hold: bool) -> Option<&'static TouchRow> {
        let rows = || {
            super::touch_rows()
                .filter(move |row| row.carry.holds() == hold)
                .filter(move |row| self.touch_command(row.gesture) == Some(command))
        };
        rows()
            .find(|row| !row.group.second_finger())
            .or_else(|| rows().next())
    }

    /// Steer left and Steer right on rows that carry `hold`, each with its
    /// own `what` ("to change lanes left"), the way [`PairWords`] says.
    fn steer_pair(&self, form: TouchForm, hold: bool, what: [&str; 2]) -> PairWords {
        let words = |b: &KeyBindings, action: Action, form: TouchForm| {
            let row = b.row_carrying(TouchCommand::Action(action), hold)?;
            let text = b.row_instruction(row).into_owned();
            Some(match form {
                TouchForm::Opening => text,
                _ => lower_first(&text),
            })
        };
        let pair = |b: &KeyBindings| {
            [
                words(b, Action::SteerLeft, form),
                words(b, Action::SteerRight, TouchForm::Mid),
            ]
        };
        let now = pair(self);
        if now == pair(&DEFAULTS) {
            return PairWords::Default;
        }
        let parts: Vec<String> = now
            .iter()
            .zip(what)
            .filter_map(|(gesture, what)| gesture.as_ref().map(|g| format!("{g} {what}")))
            .collect();
        match parts.as_slice() {
            [] => PairWords::Missing,
            [one] => {
                let one = if form == TouchForm::Opening {
                    ff_core::speech_text::sentence_start(one)
                } else {
                    one.clone()
                };
                PairWords::Moved(one)
            }
            [left, right, ..] => PairWords::Moved(format!("{left}, or {right}")),
        }
    }

    /// The lane flicks: "Flick left or right to change lanes" by default.
    pub fn lane_change_words(&self, form: TouchForm) -> PairWords {
        self.steer_pair(
            form,
            false,
            ["to change lanes left", "to change lanes right"],
        )
    }

    /// The steering holds: "swipe left or right and hold to steer" by
    /// default.
    pub fn steer_hold_words(&self, form: TouchForm) -> PairWords {
        self.steer_pair(form, true, ["to steer left", "to steer right"])
    }

    /// Whether `gesture`'s row runs its default command.
    pub fn touch_row_at_default(&self, gesture: Gesture) -> bool {
        row_for_gesture(gesture).is_none_or(|row| self.touch_command(gesture) == Some(row.default))
    }

    /// A held control's gesture as a noun that follows "hold" ("Hold {} up
    /// to thirty"): the default layout's words while its default hold runs
    /// it, else the hold's own noun without a second "hold". `None` while
    /// no hold runs it.
    pub fn held_noun(&self, action: Action) -> Option<String> {
        let row = self.hold_row(action)?;
        Some(match row.gesture {
            Gesture::StillHoldBegan => "one finger still".to_string(),
            Gesture::HornHoldBegan => "two fingers".to_string(),
            _ => {
                let noun = self.row_noun(row);
                match noun.strip_suffix(" and hold") {
                    Some(swipe) => swipe.to_string(),
                    None => noun,
                }
            }
        })
    }
}

#[cfg(test)]
mod tests;
