//! Touch gestures in menus: which menu command each gesture runs.
//!
//! The menu layer has its own rows and its own commands ([`MenuCommand`]),
//! because a menu command is a key a menu already answers (Down, Enter,
//! Escape) or something a screen does for itself (reading the row again,
//! resuming from pause), never a driving command. A row borrows its
//! gesture's words and saved id from the driving table, so a gesture has
//! one name in the game. The settings file stores only the rows the player
//! changed, in `touch_menu_bindings` (`tap=choose;double_tap=read_again`).
//!
//! Next option, Previous option and Choose always keep a gesture: a change
//! that would leave one on no row swaps with the first row that ran the
//! chosen command, or is refused, and a saved layout without one gets its
//! default row back on load.
//!
//! What has no row stays fixed: the two-finger scrub goes back, VoiceOver's
//! own actions choose and move, a swipe and hold (the deep swipe and a
//! second finger's too) is the flick in its direction, and hold still and
//! the two-finger hold do nothing.

use std::collections::HashMap;

use super::{entries, touch_row, KeyBindings, TouchGroup, TouchRow};
use crate::states::base::Key;
use crate::touch::Gesture;

/// What a gesture does in a menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MenuCommand {
    NextOption,
    PreviousOption,
    NextValue,
    PreviousValue,
    Choose,
    /// The screen reads the focused row or line again.
    ReadAgain,
    StopSpeech,
    /// Resume the drive from the pause menu; nothing on another screen.
    Resume,
    Help,
    Back,
    PreviousMessage,
    NextMessage,
    FirstOption,
    LastOption,
    TenBack,
    TenForward,
    ScreenSummary,
    Nothing,
}

impl MenuCommand {
    /// Every command, in the order the picker reads them.
    pub const ALL: [MenuCommand; 18] = [
        MenuCommand::Nothing,
        MenuCommand::NextOption,
        MenuCommand::PreviousOption,
        MenuCommand::NextValue,
        MenuCommand::PreviousValue,
        MenuCommand::Choose,
        MenuCommand::ReadAgain,
        MenuCommand::StopSpeech,
        MenuCommand::Resume,
        MenuCommand::Help,
        MenuCommand::Back,
        MenuCommand::PreviousMessage,
        MenuCommand::NextMessage,
        MenuCommand::FirstOption,
        MenuCommand::LastOption,
        MenuCommand::TenBack,
        MenuCommand::TenForward,
        MenuCommand::ScreenSummary,
    ];

    pub fn label(self) -> &'static str {
        match self {
            MenuCommand::NextOption => "Next option",
            MenuCommand::PreviousOption => "Previous option",
            MenuCommand::NextValue => "Next value",
            MenuCommand::PreviousValue => "Previous value",
            MenuCommand::Choose => "Choose",
            MenuCommand::ReadAgain => "Read it again",
            MenuCommand::StopSpeech => "Stop speech",
            MenuCommand::Resume => "Resume from pause",
            MenuCommand::Help => "Help",
            MenuCommand::Back => "Go back",
            MenuCommand::PreviousMessage => "Previous message",
            MenuCommand::NextMessage => "Next message",
            MenuCommand::FirstOption => "First option",
            MenuCommand::LastOption => "Last option",
            MenuCommand::TenBack => "Ten options back",
            MenuCommand::TenForward => "Ten options forward",
            MenuCommand::ScreenSummary => "Screen summary",
            MenuCommand::Nothing => "Nothing",
        }
    }

    /// The settings file's id.
    pub fn id(self) -> &'static str {
        match self {
            MenuCommand::NextOption => "next_option",
            MenuCommand::PreviousOption => "previous_option",
            MenuCommand::NextValue => "next_value",
            MenuCommand::PreviousValue => "previous_value",
            MenuCommand::Choose => "choose",
            MenuCommand::ReadAgain => "read_again",
            MenuCommand::StopSpeech => "stop_speech",
            MenuCommand::Resume => "resume",
            MenuCommand::Help => "help",
            MenuCommand::Back => "back",
            MenuCommand::PreviousMessage => "previous_message",
            MenuCommand::NextMessage => "next_message",
            MenuCommand::FirstOption => "first_option",
            MenuCommand::LastOption => "last_option",
            MenuCommand::TenBack => "ten_back",
            MenuCommand::TenForward => "ten_forward",
            MenuCommand::ScreenSummary => "screen_summary",
            MenuCommand::Nothing => "none",
        }
    }

    pub fn from_id(id: &str) -> Option<MenuCommand> {
        Self::ALL.into_iter().find(|command| command.id() == id)
    }

    /// The key the command presses, for a command a menu answers as a key.
    pub fn key(self) -> Option<Key> {
        Some(match self {
            MenuCommand::NextOption => Key::Down,
            MenuCommand::PreviousOption => Key::Up,
            MenuCommand::NextValue => Key::Right,
            MenuCommand::PreviousValue => Key::Left,
            MenuCommand::Choose => Key::Return,
            MenuCommand::Help => Key::F1,
            MenuCommand::Back => Key::Escape,
            MenuCommand::PreviousMessage => Key::Comma,
            MenuCommand::NextMessage => Key::Period,
            MenuCommand::FirstOption => Key::Home,
            MenuCommand::LastOption => Key::End,
            MenuCommand::TenBack => Key::PageUp,
            MenuCommand::TenForward => Key::PageDown,
            MenuCommand::ScreenSummary => Key::Tab,
            MenuCommand::ReadAgain
            | MenuCommand::StopSpeech
            | MenuCommand::Resume
            | MenuCommand::Nothing => return None,
        })
    }

    /// Whether leaving the command on no gesture goes without saying:
    /// Nothing is never missed, and the scrub always goes back.
    pub fn never_missed(self) -> bool {
        matches!(self, MenuCommand::Nothing | MenuCommand::Back)
    }
}

/// The commands that must always keep a gesture in menus.
pub const MUST_KEEP: [MenuCommand; 3] = [
    MenuCommand::NextOption,
    MenuCommand::PreviousOption,
    MenuCommand::Choose,
];

/// One gesture a menu command can go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuRow {
    pub gesture: Gesture,
    pub default: MenuCommand,
}

impl MenuRow {
    const fn new(gesture: Gesture, default: MenuCommand) -> Self {
        Self { gesture, default }
    }

    /// The driving row with the gesture's words and saved id.
    pub fn words(&self) -> &'static TouchRow {
        touch_row(self.gesture).expect("every menu row's gesture has a driving row")
    }

    pub fn id(&self) -> &'static str {
        self.words().id
    }

    pub fn name(&self) -> &'static str {
        self.words().name
    }

    pub fn group(&self) -> TouchGroup {
        self.words().group
    }
}

use MenuCommand as M;

/// Every menu row, in screen order (the driving table's order).
pub const MENU_ROWS: &[MenuRow] = &[
    MenuRow::new(Gesture::Tap, M::ReadAgain),
    MenuRow::new(Gesture::DoubleTap, M::Choose),
    MenuRow::new(Gesture::SwipeUp, M::NextValue),
    MenuRow::new(Gesture::SwipeDown, M::PreviousValue),
    MenuRow::new(Gesture::SwipeLeft, M::PreviousOption),
    MenuRow::new(Gesture::SwipeRight, M::NextOption),
    MenuRow::new(Gesture::TwoFingerTap, M::StopSpeech),
    MenuRow::new(Gesture::MagicTap, M::Resume),
    MenuRow::new(Gesture::TwoFingerSwipeUp, M::Help),
    MenuRow::new(Gesture::TwoFingerSwipeDown, M::Back),
    MenuRow::new(Gesture::TwoFingerSwipeLeft, M::PreviousMessage),
    MenuRow::new(Gesture::TwoFingerSwipeRight, M::NextMessage),
    MenuRow::new(Gesture::RotateRight, M::Nothing),
    MenuRow::new(Gesture::RotateLeft, M::Nothing),
    MenuRow::new(Gesture::ThreeFingerTap, M::ScreenSummary),
    MenuRow::new(Gesture::ThreeFingerSwipeUp, M::FirstOption),
    MenuRow::new(Gesture::ThreeFingerSwipeDown, M::LastOption),
    MenuRow::new(Gesture::ThreeFingerSwipeLeft, M::TenBack),
    MenuRow::new(Gesture::ThreeFingerSwipeRight, M::TenForward),
    MenuRow::new(Gesture::ThreeFingerHoldBegan, M::Nothing),
];

/// The groups of the Menu gestures screen.
pub const MENU_GROUPS: [TouchGroup; 3] = [
    TouchGroup::OneFinger,
    TouchGroup::TwoFingers,
    TouchGroup::ThreeFingers,
];

/// The menu row for `gesture`; `None` for a gesture with no row there.
pub fn menu_row(gesture: Gesture) -> Option<&'static MenuRow> {
    MENU_ROWS.iter().find(|row| row.gesture == gesture)
}

/// The gesture whose menu row a gesture with no row of its own follows: a
/// swipe and hold (the deep swipe, a second finger's too) runs what the
/// flick in its direction runs. Every other gesture is its own.
pub fn menu_follows(gesture: Gesture) -> Gesture {
    match gesture {
        Gesture::HoldUpperBegan => Gesture::SwipeUp,
        Gesture::HoldLowerBegan | Gesture::DeepSwipeDownBegan => Gesture::SwipeDown,
        Gesture::HoldLeftBegan | Gesture::SecondSteerLeftBegan => Gesture::SwipeLeft,
        Gesture::HoldRightBegan | Gesture::SecondSteerRightBegan => Gesture::SwipeRight,
        other => other,
    }
}

/// What [`KeyBindings::set_menu_command`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuSet {
    /// The command went on the gesture.
    Set,
    /// The command went on the gesture, and `other`, which ran it, took
    /// `stranded`, the command the gesture ran before, so that one keeps a
    /// gesture.
    Swapped {
        other: Gesture,
        stranded: MenuCommand,
    },
    /// Nothing changed: `stranded` would have been left on no gesture, and
    /// no other row ran the chosen command to take it.
    Refused { stranded: MenuCommand },
}

/// The moved menu rows a saved `touch_menu_bindings` string describes;
/// unreadable entries are ignored. A layout that leaves Next option,
/// Previous option or Choose on no row gets that command's default row
/// back.
pub(in crate::bindings) fn parse_menu(text: &str) -> HashMap<Gesture, MenuCommand> {
    let mut out = HashMap::new();
    for (id, value) in entries(text) {
        let Some(row) = MENU_ROWS.iter().find(|row| row.id() == id) else {
            continue;
        };
        if let Some(command) = MenuCommand::from_id(value) {
            out.insert(row.gesture, command);
        }
    }
    repair_must_keep(&mut out);
    out
}

/// Give each command that must keep a gesture its default row back, for
/// each one a layout leaves on none. Restoring one row can strand another,
/// so it runs until nothing changes.
fn repair_must_keep(moved: &mut HashMap<Gesture, MenuCommand>) {
    let runs = |moved: &HashMap<Gesture, MenuCommand>, command: MenuCommand| {
        MENU_ROWS
            .iter()
            .any(|row| moved.get(&row.gesture).copied().unwrap_or(row.default) == command)
    };
    loop {
        let Some(command) = MUST_KEEP.into_iter().find(|c| !runs(moved, *c)) else {
            return;
        };
        let Some(row) = MENU_ROWS.iter().find(|row| row.default == command) else {
            return;
        };
        if moved.remove(&row.gesture).is_none() {
            return;
        }
        log::warn!(
            "touch menu bindings: {} had no gesture, so {} runs it again",
            command.label(),
            row.name()
        );
    }
}

pub(in crate::bindings) fn saved_menu(moved: &HashMap<Gesture, MenuCommand>) -> String {
    MENU_ROWS
        .iter()
        .filter_map(|row| {
            moved
                .get(&row.gesture)
                .map(|command| format!("{}={}", row.id(), command.id()))
        })
        .collect::<Vec<_>>()
        .join(";")
}

impl KeyBindings {
    /// The command `gesture` runs in a menu today; `None` for a gesture
    /// with no menu row. The one place a menu gesture becomes a command.
    pub fn menu_command(&self, gesture: Gesture) -> Option<MenuCommand> {
        let row = menu_row(gesture)?;
        Some(
            self.touch_menu
                .get(&gesture)
                .copied()
                .unwrap_or(row.default),
        )
    }

    fn menu_row_runs(&self, row: &MenuRow, command: MenuCommand) -> bool {
        self.menu_command(row.gesture) == Some(command)
    }

    /// Whether any menu gesture runs `command`.
    pub fn menu_runs(&self, command: MenuCommand) -> bool {
        MENU_ROWS.iter().any(|row| self.menu_row_runs(row, command))
    }

    /// The row that names `command`: its default row while that still runs
    /// it, else the first in screen order that does.
    pub fn menu_row_for(&self, command: MenuCommand) -> Option<&'static MenuRow> {
        MENU_ROWS
            .iter()
            .filter(|row| row.default == command)
            .chain(MENU_ROWS.iter())
            .find(|row| self.menu_row_runs(row, command))
    }

    /// Put `command` on `gesture`'s menu row. Next option, Previous option
    /// and Choose always keep a gesture: a change that would leave the
    /// gesture's command on none hands it to the first row, in screen
    /// order, that ran `command` (a swap), or is refused.
    pub fn set_menu_command(&mut self, gesture: Gesture, command: MenuCommand) -> MenuSet {
        let Some(row) = menu_row(gesture) else {
            return MenuSet::Refused { stranded: command };
        };
        let old = self.menu_command(gesture).unwrap_or(MenuCommand::Nothing);
        self.put_menu(row, command);
        let Some(stranded) = MUST_KEEP
            .into_iter()
            .find(|c| *c == old && !self.menu_runs(*c))
        else {
            return MenuSet::Set;
        };
        // Nothing never swaps: the player asked for no command, not for
        // the stranded one on some gesture that ran nothing.
        let other = (command != MenuCommand::Nothing)
            .then(|| {
                MENU_ROWS
                    .iter()
                    .find(|other| other.gesture != gesture && self.menu_row_runs(other, command))
            })
            .flatten();
        match other {
            Some(other) => {
                self.put_menu(other, stranded);
                MenuSet::Swapped {
                    other: other.gesture,
                    stranded,
                }
            }
            None => {
                self.put_menu(row, old);
                MenuSet::Refused { stranded }
            }
        }
    }

    fn put_menu(&mut self, row: &MenuRow, command: MenuCommand) {
        if row.default == command {
            self.touch_menu.remove(&row.gesture);
        } else {
            self.touch_menu.insert(row.gesture, command);
        }
    }

    /// The moved menu rows as the settings file stores them, for the agent
    /// play tester's `status`.
    pub fn menu_saved(&self) -> String {
        saved_menu(&self.touch_menu)
    }
}

#[cfg(test)]
mod tests;
