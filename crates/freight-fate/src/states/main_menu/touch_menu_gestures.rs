//! Touch gestures, Menu gestures: every gesture a menu command can go on,
//! by the fingers it takes. The first menu lists the groups; a group lists
//! its gestures, each naming the menu command it runs today. Choosing a
//! gesture opens the picker; choosing a command puts it on the gesture and
//! saves at once, so the player leaves this screen with the new layout.

use crate::app::GameContext;
use crate::bindings::{menu_row, MenuCommand, MenuSet, TouchGroup, MENU_GROUPS, MENU_ROWS};
use crate::impl_state_for_menu;
use crate::states::base::{default_go_back, Label, Menu, MenuCore, MenuItem};
use crate::touch::Gesture;

use super::settings::save_settings;

const GESTURES_HELP: &str = "Move up and down to pick a gesture, then confirm it to choose the \
                             command it runs in menus. Go back to leave.";
/// The help on a touch screen, which every gesture row reads too.
const GESTURES_TOUCH_HELP: &str = "Double tap a gesture to choose the command it runs in menus.";

fn command_name(ctx: &GameContext, gesture: Gesture) -> &'static str {
    ctx.bindings
        .menu_command(gesture)
        .unwrap_or(MenuCommand::Nothing)
        .label()
}

fn gesture_name(gesture: Gesture) -> &'static str {
    menu_row(gesture).map_or("Gesture", |row| row.name())
}

/// The groups of menu gestures.
pub struct MenuGesturesState {
    menu: MenuCore<Self>,
}

impl MenuGesturesState {
    pub fn new() -> Self {
        Self {
            menu: MenuCore::new("Menu gestures"),
        }
    }
}

impl Default for MenuGesturesState {
    fn default() -> Self {
        Self::new()
    }
}

impl Menu for MenuGesturesState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn build_items(&mut self, _ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let mut items: Vec<MenuItem<Self>> = MENU_GROUPS
            .into_iter()
            .map(|group| {
                MenuItem::new(
                    group.label(),
                    move |_s: &mut Self, ctx: &mut GameContext| {
                        ctx.push_state(MenuGestureGroupState::new(group));
                    },
                )
            })
            .collect();
        items.push(MenuItem::new("Back", |s: &mut Self, ctx| s.go_back(ctx)));
        items
    }
}

impl_state_for_menu!(MenuGesturesState);

/// One group's menu gestures, each as "Name: Command".
pub struct MenuGestureGroupState {
    menu: MenuCore<Self>,
    group: TouchGroup,
}

impl MenuGestureGroupState {
    pub fn new(group: TouchGroup) -> Self {
        Self {
            menu: MenuCore::new(group.label())
                .with_intro_help(GESTURES_HELP)
                .with_touch_help(GESTURES_TOUCH_HELP),
            group,
        }
    }
}

impl Menu for MenuGestureGroupState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn build_items(&mut self, _ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let mut items: Vec<MenuItem<Self>> = MENU_ROWS
            .iter()
            .filter(|row| row.group() == self.group)
            .map(|row| {
                let (gesture, name) = (row.gesture, row.name());
                MenuItem::new(
                    Label::dynamic(move |_s: &Self, ctx| {
                        format!("{name}: {}", command_name(ctx, gesture))
                    }),
                    move |_s: &mut Self, ctx: &mut GameContext| {
                        let picker = MenuCommandPickerState::new(ctx, gesture);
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

impl_state_for_menu!(MenuGestureGroupState);

const PICKER_HELP: &str = "Up and Down pick a command, and Enter puts it on the gesture. Escape \
                           keeps the one it has.";
const PICKER_TOUCH_HELP: &str = "Double tap a command to put it on the gesture. Flick down with \
                                 two fingers to keep the one it has.";

/// The menu commands one gesture can run: Nothing, then every command in
/// the order of the menu table, opened on the one it runs now.
pub struct MenuCommandPickerState {
    menu: MenuCore<Self>,
    gesture: Gesture,
}

impl MenuCommandPickerState {
    pub fn new(ctx: &GameContext, gesture: Gesture) -> Self {
        let mut menu = MenuCore::new(gesture_name(gesture))
            .with_intro_help(PICKER_HELP)
            .with_touch_help(PICKER_TOUCH_HELP);
        let current = ctx
            .bindings
            .menu_command(gesture)
            .unwrap_or(MenuCommand::Nothing);
        menu.index = MenuCommand::ALL
            .iter()
            .position(|command| *command == current)
            .unwrap_or(0);
        Self { menu, gesture }
    }

    fn choose(&mut self, ctx: &mut GameContext, command: MenuCommand) {
        let old = ctx
            .bindings
            .menu_command(self.gesture)
            .unwrap_or(MenuCommand::Nothing);
        let outcome = ctx.bindings.set_menu_command(self.gesture, command);
        // A refusal leaves everything as it was, the picker open on the row.
        if let MenuSet::Refused { stranded } = outcome {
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
        ctx.say(&change_line(ctx, self.gesture, old, command, outcome));
    }
}

/// What the picker says after `command` went on `gesture` in place of
/// `old`: the change, then the swap, or the command left with no gesture.
fn change_line(
    ctx: &GameContext,
    gesture: Gesture,
    old: MenuCommand,
    command: MenuCommand,
    outcome: MenuSet,
) -> String {
    let mut line = format!("{} now runs {}.", gesture_name(gesture), command.label());
    if let MenuSet::Swapped { other, stranded } = outcome {
        line.push_str(&format!(
            " {} now runs {}.",
            gesture_name(other),
            stranded.label()
        ));
    } else if old != command && !old.never_missed() && !ctx.bindings.menu_runs(old) {
        line.push_str(&format!(" {} has no gesture now.", old.label()));
    }
    line
}

impl Menu for MenuCommandPickerState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn build_items(&mut self, _ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        MenuCommand::ALL
            .into_iter()
            .map(|command| {
                MenuItem::new(command.label(), move |s: &mut Self, ctx| {
                    s.choose(ctx, command)
                })
            })
            .collect()
    }

    /// Every row reads the screen's help: a command's name is all a row
    /// would say about itself.
    fn current_help(&self, ctx: &GameContext) -> String {
        self.menu.intro(ctx)
    }

    fn go_back(&mut self, ctx: &mut GameContext) {
        default_go_back(self, ctx)
    }
}

impl_state_for_menu!(MenuCommandPickerState);
