//! Discrete commands from the iOS accessibility element, not remappable gestures.

use crate::bindings::MenuCommand;
use crate::touch::TouchMode;
use ff_core::app_lifecycle::AppPlace;

use super::App;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum CustomAction {
    NextOption = 60,
    PreviousOption = 61,
    NextValue = 62,
    PreviousValue = 63,
    Choose = 64,
    Back = 65,
    SteerLeft = 66,
    SteerRight = 67,
    Horn = 68,
    Pause = 69,
    DrivingCommands = 70,
    ToggleGas = 71,
    ToggleBrake = 72,
}

use CustomAction::*;

const MENU: &[CustomAction] = &[
    NextOption,
    PreviousOption,
    NextValue,
    PreviousValue,
    Choose,
    Back,
];
const WHEEL: &[CustomAction] = &[
    SteerLeft,
    SteerRight,
    Horn,
    Pause,
    DrivingCommands,
    ToggleGas,
    ToggleBrake,
];

impl CustomAction {
    #[cfg(any(target_os = "ios", test))]
    pub(crate) fn from_code(code: i32) -> Option<Self> {
        MENU.iter()
            .chain(WHEEL)
            .copied()
            .find(|a| *a as i32 == code)
    }

    pub(crate) fn from_id(id: &str) -> Option<Self> {
        MENU.iter().chain(WHEEL).copied().find(|a| a.id() == id)
    }

    fn id(self) -> &'static str {
        match self {
            NextOption => "next_option",
            PreviousOption => "previous_option",
            NextValue => "next_value",
            PreviousValue => "previous_value",
            Choose => "choose",
            Back => "back",
            SteerLeft => "steer_left",
            SteerRight => "steer_right",
            Horn => "horn",
            Pause => "pause",
            DrivingCommands => "driving_commands",
            ToggleGas => "toggle_gas",
            ToggleBrake => "toggle_brake",
        }
    }

    #[cfg(target_os = "ios")]
    pub(super) fn label(self, ctx: &super::GameContext) -> String {
        if let Some(command) = self.menu_command() {
            return ctx.tr(command.label());
        }
        match self {
            SteerLeft => ctx.tr("Steer left"),
            SteerRight => ctx.tr("Steer right"),
            Horn => ctx.tr("Horn"),
            Pause => ctx.tr("Pause"),
            DrivingCommands => ctx.tr("Driving commands"),
            ToggleGas => ctx.tr("Toggle gas"),
            ToggleBrake => ctx.tr("Toggle brake"),
            _ => unreachable!(),
        }
    }

    fn menu_command(self) -> Option<MenuCommand> {
        Some(match self {
            NextOption => MenuCommand::NextOption,
            PreviousOption => MenuCommand::PreviousOption,
            NextValue => MenuCommand::NextValue,
            PreviousValue => MenuCommand::PreviousValue,
            Choose => MenuCommand::Choose,
            Back => MenuCommand::Back,
            _ => return None,
        })
    }
}

impl App {
    pub(crate) fn ios_custom_actions(&self) -> &'static [CustomAction] {
        if !crate::device::iphone() || self.app_place() != AppPlace::Active || self.ctx.sound_held()
        {
            return &[];
        }
        let Some(state) = self.ctx.state() else {
            return &[];
        };
        let state = state.borrow();
        if state.captures_text_input() {
            return &[];
        }
        match state.touch_mode() {
            TouchMode::Menu => MENU,
            TouchMode::Wheel if self.ctx.co_driver_away => &[Pause, DrivingCommands],
            TouchMode::Wheel if self.ctx.settings.toggle_pedals => WHEEL,
            TouchMode::Wheel => &WHEEL[..WHEEL.len() - 2],
            TouchMode::Field | TouchMode::Practice => &[],
        }
    }

    pub(super) fn dispatch_ios_custom_action(&mut self, action: CustomAction) {
        if !self.ios_custom_actions().contains(&action) {
            return;
        }
        self.ctx.controller.note_touch();
        if let Some(command) = action.menu_command() {
            self.run_menu_command(command);
        } else if let Some(state) = self.ctx.state() {
            state
                .borrow_mut()
                .handle_ios_custom_action(&mut self.ctx, action);
            self.ctx.run_deferred();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ios_custom_action_codes_do_not_alias_gestures() {
        for &action in MENU.iter().chain(WHEEL) {
            let code = action as i32;
            assert_eq!(CustomAction::from_code(code), Some(action));
            assert_eq!(CustomAction::from_id(action.id()), Some(action));
            assert_eq!(crate::touch::Gesture::from_code(code), None);
        }
        assert_eq!(CustomAction::from_code(59), None);
        assert_eq!(CustomAction::from_code(73), None);
    }
}
