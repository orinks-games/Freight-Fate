//! Touch gestures, Driving gestures: every gesture a driving command can go
//! on, by the fingers it takes. The first menu lists the groups; a group
//! lists its gestures, each naming the command it runs today. Choosing a
//! gesture opens the command picker; choosing a command puts it on the
//! gesture and saves at once. Both menus are built from the touch binding
//! table, so a gesture with a row is listed and one without is not.

use crate::app::GameContext;
use crate::bindings::{
    control_action, touch_gesture_name, touch_row, touch_rows, Carry, TouchCommand, TouchGroup,
    TouchSet,
};
use crate::impl_state_for_menu;
use crate::states::base::{
    default_announce_entry, default_go_back, Label, Menu, MenuCore, MenuItem,
};
use crate::states::driving_menu_states::{command_list_rows, CommandListRow};
use crate::touch::Gesture;
use ff_core::touch_holds::HeldControl;

use super::settings::save_settings;

const GESTURES_HELP: &str = "Move up and down to pick a gesture, then confirm it to choose the \
                             command it runs while driving. Go back to leave.";
/// The help on a touch screen, which every gesture row reads too.
const GESTURES_TOUCH_HELP: &str =
    "Double tap a gesture to choose the command it runs while driving.";

fn command_name(ctx: &GameContext, gesture: Gesture) -> &'static str {
    ctx.bindings
        .touch_command(gesture)
        .unwrap_or(TouchCommand::Nothing)
        .label()
}

/// A gesture's name as the player's layout reads it: a second finger's
/// follows what the first finger's hold runs.
fn gesture_name(ctx: &GameContext, gesture: Gesture) -> String {
    match touch_row(gesture) {
        Some(row) => ctx.bindings.row_name(row).into_owned(),
        None => touch_gesture_name(gesture).unwrap_or("Gesture").to_string(),
    }
}

/// The groups of driving gestures.
pub struct DrivingGesturesState {
    menu: MenuCore<Self>,
}

impl DrivingGesturesState {
    pub fn new() -> Self {
        Self {
            menu: MenuCore::new("Driving gestures"),
        }
    }
}

impl Default for DrivingGesturesState {
    fn default() -> Self {
        Self::new()
    }
}

impl Menu for DrivingGesturesState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn build_items(&mut self, _ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let mut items: Vec<MenuItem<Self>> = TouchGroup::ALL
            .into_iter()
            .filter(|group| touch_rows().any(|row| row.group == *group))
            .map(|group| {
                MenuItem::new(
                    Label::dynamic(move |_s: &Self, ctx| {
                        ctx.bindings.group_label(group).into_owned()
                    }),
                    move |_s: &mut Self, ctx: &mut GameContext| {
                        ctx.push_state(GestureGroupState::new(group));
                    },
                )
            })
            .collect();
        items.push(MenuItem::new("Back", |s: &mut Self, ctx| s.go_back(ctx)));
        items
    }
}

impl_state_for_menu!(DrivingGesturesState);

/// One group's gestures, each as "Name: Command".
pub struct GestureGroupState {
    menu: MenuCore<Self>,
    group: TouchGroup,
}

impl GestureGroupState {
    pub fn new(group: TouchGroup) -> Self {
        Self {
            menu: MenuCore::new(group.label())
                .with_intro_help(GESTURES_HELP)
                .with_touch_help(GESTURES_TOUCH_HELP),
            group,
        }
    }
}

impl Menu for GestureGroupState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        // A second finger's group is named by what the first finger holds.
        self.menu.title = ctx.bindings.group_label(self.group).into_owned();
        let mut items: Vec<MenuItem<Self>> = touch_rows()
            .filter(|row| row.group == self.group)
            .map(|row| {
                let (gesture, short) = (row.gesture, row.short);
                MenuItem::new(
                    Label::dynamic(move |_s: &Self, ctx| {
                        format!("{short}: {}", command_name(ctx, gesture))
                    }),
                    move |_s: &mut Self, ctx: &mut GameContext| {
                        let picker = TouchCommandPickerState::new(ctx, gesture);
                        ctx.push_state(picker);
                    },
                )
            })
            .collect();
        items.push(MenuItem::new("Back", |s: &mut Self, ctx| s.go_back(ctx)));
        items
    }

    /// A gesture row has no help of its own: every row would say the same
    /// thing, so each reads the group's help.
    fn current_help(&self, ctx: &GameContext) -> String {
        let back = self.menu.items.len().saturating_sub(1);
        if self.menu.index < back {
            return self.menu.intro(ctx);
        }
        "Back.".to_string()
    }

    fn go_back(&mut self, ctx: &mut GameContext) {
        save_settings(&ctx.settings);
        ctx.audio.play("ui/menu_back");
        ctx.pop_state();
    }
}

impl_state_for_menu!(GestureGroupState);

/// One row of the command picker's top list.
#[derive(Clone, Debug, PartialEq, Eq)]
enum PickerRow {
    Command(TouchCommand),
    /// A group of the driving command list, by its name, with the commands
    /// of it a gesture can run.
    Group(&'static str, Vec<TouchCommand>),
}

/// The picker's top list: Nothing, then on a hold the seven held controls,
/// then the driving command list's own commands and groups in its order,
/// then the commands it does not list (pause, the list itself, steering),
/// in [`TouchCommand::all`] order.
fn picker_rows(carry: Carry) -> Vec<PickerRow> {
    let runnable: Vec<TouchCommand> = TouchCommand::all().collect();
    let mut placed: Vec<TouchCommand> = vec![TouchCommand::Nothing];
    let mut rows = vec![PickerRow::Command(TouchCommand::Nothing)];
    if carry.holds() {
        for control in HeldControl::ALL {
            let command = TouchCommand::Action(control_action(control));
            placed.push(command);
            rows.push(PickerRow::Command(command));
        }
    }
    for row in command_list_rows() {
        match row {
            CommandListRow::Command(command) => {
                if runnable.contains(&command) && !placed.contains(&command) {
                    placed.push(command);
                    rows.push(PickerRow::Command(command));
                }
            }
            CommandListRow::Group(label, commands) => {
                let commands: Vec<TouchCommand> = commands
                    .into_iter()
                    .filter(|command| runnable.contains(command) && !placed.contains(command))
                    .collect();
                if !commands.is_empty() {
                    placed.extend(commands.iter().copied());
                    rows.push(PickerRow::Group(label, commands));
                }
            }
        }
    }
    rows.extend(
        runnable
            .into_iter()
            .filter(|command| !placed.contains(command))
            .map(PickerRow::Command),
    );
    rows
}

const PICKER_HELP: &str = "Up and Down pick a command or a group, and Enter opens a group. \
     Enter on a command puts it on the gesture. Escape keeps the one it has.";
const PICKER_TOUCH_HELP: &str = "Double tap a command to put it on the gesture, or a group to \
     open it. Flick down with two fingers to keep the one it has.";

/// The commands one gesture can run, in the groups of the driving command
/// list, opened on the row that holds the command it runs now.
pub struct TouchCommandPickerState {
    menu: MenuCore<Self>,
    gesture: Gesture,
    /// The group open in place of the top list, by its row in the top list.
    group: Option<usize>,
}

impl TouchCommandPickerState {
    pub fn new(ctx: &GameContext, gesture: Gesture) -> Self {
        let menu = MenuCore::new(&gesture_name(ctx, gesture))
            .with_intro_help(PICKER_HELP)
            .with_touch_help(PICKER_TOUCH_HELP);
        let current = ctx
            .bindings
            .touch_command(gesture)
            .unwrap_or(TouchCommand::Nothing);
        let mut state = Self {
            menu,
            gesture,
            group: None,
        };
        state.menu.index = picker_rows(state.carry())
            .iter()
            .position(|row| match row {
                PickerRow::Command(command) => *command == current,
                PickerRow::Group(_, commands) => commands.contains(&current),
            })
            .unwrap_or(0);
        state
    }

    /// What the gesture's row can carry.
    fn carry(&self) -> Carry {
        touch_row(self.gesture).map_or(Carry::Step, |row| row.carry)
    }

    fn choose(&mut self, ctx: &mut GameContext, command: TouchCommand) {
        let old = ctx
            .bindings
            .touch_command(self.gesture)
            .unwrap_or(TouchCommand::Nothing);
        let outcome = ctx.bindings.set_touch_command(self.gesture, command);
        // A refusal leaves everything as it was, the picker open on the row.
        if let TouchSet::Refused { stranded } = outcome {
            ctx.say(&format!(
                "{} needs a gesture. Put it on another gesture first.",
                stranded.label()
            ));
            return;
        }
        ctx.bindings.store(&mut ctx.settings);
        save_settings(&ctx.settings);
        ctx.audio.play("ui/menu_select");
        ctx.pop_state();
        let mut line = format!(
            "{} now runs {}.",
            gesture_name(ctx, self.gesture),
            command.label()
        );
        if let TouchSet::Swapped { other, stranded } = outcome {
            line.push_str(&format!(
                " {} now runs {}.",
                gesture_name(ctx, other),
                stranded.label()
            ));
        } else if displaced(ctx, old, command) {
            line.push_str(&format!(" {} has no gesture now.", old.label()));
        }
        ctx.say(&line);
    }

    /// Show the group on top-list row `group`, or the top list for `None`,
    /// on the row `index`.
    fn show(&mut self, ctx: &mut GameContext, group: Option<usize>, index: usize) {
        self.group = group;
        self.menu.title = match group.and_then(|row| picker_rows(self.carry()).into_iter().nth(row))
        {
            Some(PickerRow::Group(label, _)) => label.to_string(),
            _ => gesture_name(ctx, self.gesture),
        };
        self.refresh(ctx, false);
        self.menu.index = index.min(self.menu.items.len().saturating_sub(1));
        default_announce_entry(self, ctx);
    }

    fn command_item(command: TouchCommand) -> MenuItem<Self> {
        MenuItem::new(command.label(), move |s: &mut Self, ctx| {
            s.choose(ctx, command)
        })
    }
}

impl Menu for TouchCommandPickerState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let rows = picker_rows(self.carry());
        let gesture = self.gesture;
        if let Some(PickerRow::Group(_, commands)) = self.group.and_then(|row| rows.get(row)) {
            return commands.iter().copied().map(Self::command_item).collect();
        }
        rows.into_iter()
            .enumerate()
            .map(|(index, row)| match row {
                PickerRow::Command(command) => Self::command_item(command),
                PickerRow::Group(label, commands) => {
                    let current = commands
                        .iter()
                        .position(|command| Some(*command) == ctx.bindings.touch_command(gesture));
                    MenuItem::new(label, move |s: &mut Self, ctx| {
                        s.show(ctx, Some(index), current.unwrap_or(0))
                    })
                }
            })
            .collect()
    }

    /// Every row reads the screen's help: a command's name is all a row
    /// would say about itself.
    fn current_help(&self, ctx: &GameContext) -> String {
        self.menu.intro(ctx)
    }

    /// Back from a group returns to its row in the top list.
    fn go_back(&mut self, ctx: &mut GameContext) {
        match self.group {
            Some(row) => {
                ctx.audio.play("ui/menu_back");
                self.show(ctx, None, row);
            }
            None => default_go_back(self, ctx),
        }
    }
}

impl_state_for_menu!(TouchCommandPickerState);

/// Whether putting `new` on a gesture left `old`, the command it ran, on no
/// driving gesture at all. Nothing is never missed, and Pause always has the
/// two-finger scrub.
fn displaced(ctx: &GameContext, old: TouchCommand, new: TouchCommand) -> bool {
    old != new
        && !matches!(old, TouchCommand::Nothing | TouchCommand::Pause)
        && !ctx.bindings.touch_runs(old)
}
