//! Settings, Gameplay, Controls, Touch gestures (iPhone and iPad): tilt
//! steering, the Driving gestures row that opens every driving gesture by
//! the fingers it takes ([`super::touch_gesture_groups`]), the Menu
//! gestures row that does the same for menus
//! ([`super::touch_menu_gestures`]), the deep swipe's length, practice,
//! haptics and the reset of both.

use crate::app::GameContext;
use crate::impl_state_for_menu;
use crate::states::base::{Key, Label, Menu, MenuCore, MenuItem};

use super::settings::save_settings;
use super::touch_gesture_groups::DrivingGesturesState;
use super::touch_menu_gestures::MenuGesturesState;
use super::InputPracticeState;

/// The deep swipe row's help, in each input's own words.
fn deep_swipe_help(ctx: &GameContext) -> &'static str {
    match ctx.controller.device() {
        ff_core::input_hints::TOUCH => {
            "How far a swipe down travels before it becomes the emergency brake, or the \
             parking brake when stopped. Practice gestures reads the length of each swipe \
             down. Flick up or down to change it."
        }
        ff_core::input_hints::CONTROLLER => {
            "How far a swipe down travels before it becomes the emergency \
             brake, or the parking brake when stopped. Practice gestures reads the length \
             of each swipe down. D-pad Right or Left changes it."
        }
        _ => {
            "How far a swipe down travels before it becomes the emergency \
             brake, or the parking brake when stopped. Practice gestures reads the length \
             of each swipe down. Right or Left arrow changes it."
        }
    }
}

/// The tilt steering row's help, in each input's own words.
fn tilt_help(ctx: &GameContext) -> &'static str {
    match ctx.controller.device() {
        ff_core::input_hints::TOUCH => {
            "On, tilting the phone left or right steers, and the screen stops turning with \
             the phone while you drive. With lane keeping on full, a tilt changes one lane. \
             Swipes and flicks still steer. Flick up or down to change it."
        }
        ff_core::input_hints::CONTROLLER => {
            "On, tilting the phone left or right steers, and the screen stops turning with \
             the phone while you drive. With lane keeping on full, a tilt changes one lane. \
             Swipes and flicks still steer. D-pad Right or Left changes it."
        }
        _ => {
            "On, tilting the phone left or right steers, and the screen stops turning with \
             the phone while you drive. With lane keeping on full, a tilt changes one lane. \
             Swipes and flicks still steer. Right or Left arrow changes it."
        }
    }
}

/// The tilt dead zone row's help, in each input's own words.
fn tilt_dead_help(ctx: &GameContext) -> &'static str {
    match ctx.controller.device() {
        ff_core::input_hints::TOUCH => {
            "How far the phone tilts from level before it steers at all. A bigger number \
             lets the phone shake or drift more without steering. Flick up or down to \
             change it."
        }
        ff_core::input_hints::CONTROLLER => {
            "How far the phone tilts from level before it steers at all. A bigger number \
             lets the phone shake or drift more without steering. D-pad Right or Left \
             changes it."
        }
        _ => {
            "How far the phone tilts from level before it steers at all. A bigger number \
             lets the phone shake or drift more without steering. Right or Left arrow \
             changes it."
        }
    }
}

/// The tilt for full steering row's help, in each input's own words.
fn tilt_full_help(ctx: &GameContext) -> &'static str {
    match ctx.controller.device() {
        ff_core::input_hints::TOUCH => {
            "How far the phone tilts for full steering. A smaller number steers harder. \
             Flick up or down to change it."
        }
        ff_core::input_hints::CONTROLLER => {
            "How far the phone tilts for full steering. A smaller number steers harder. \
             D-pad Right or Left changes it."
        }
        _ => {
            "How far the phone tilts for full steering. A smaller number steers harder. \
             Right or Left arrow changes it."
        }
    }
}

/// Whether tilt steering is steering: on, on a device with a motion sensor.
fn tilt_on(ctx: &GameContext) -> bool {
    crate::app::tilt::wanted(&ctx.settings)
        && ctx.tilt.state() != ff_core::sim::tilt_steering::TiltSteering::NoSensor
}

pub struct TouchGesturesState {
    menu: MenuCore<Self>,
    /// Where the deep swipe row sits, one of the rows Left and Right change.
    deep_swipe_row: usize,
    /// Where the tilt steering rows sit; the angle rows only while it is on.
    tilt_row: usize,
    tilt_full_row: usize,
    tilt_dead_row: usize,
}

impl TouchGesturesState {
    pub fn new() -> Self {
        Self {
            menu: MenuCore::new("Touch gestures"),
            deep_swipe_row: usize::MAX,
            tilt_row: usize::MAX,
            tilt_full_row: usize::MAX,
            tilt_dead_row: usize::MAX,
        }
    }

    /// Turn tilt steering on or off, save, and read the row again. A
    /// device with no motion sensor keeps it off and says so.
    fn toggle_tilt(&mut self, ctx: &mut GameContext) {
        let turning_on = !tilt_on(ctx);
        if turning_on && ctx.tilt.sensor_present == Some(false) {
            ctx.settings.touch_tilt_steering = false;
            save_settings(&ctx.settings);
            ctx.say(ff_core::sim::tilt_steering::TiltLine::NoSensor.text());
            return;
        }
        ctx.settings.touch_tilt_steering = turning_on;
        save_settings(&ctx.settings);
        ctx.audio.play("ui/menu_select");
        self.refresh(ctx, true);
        self.speak_current(ctx);
    }

    /// Move the tilt for full steering one step, save, and read the row.
    fn step_tilt_full(&mut self, ctx: &mut GameContext, direction: i64) {
        ctx.settings.step_touch_tilt_full(direction.signum());
        save_settings(&ctx.settings);
        ctx.audio.play("ui/menu_select");
        self.speak_current(ctx);
    }

    /// Move the tilt dead zone one step, save, and read the row.
    fn step_tilt_dead(&mut self, ctx: &mut GameContext, direction: i64) {
        ctx.settings.step_touch_tilt_dead(direction.signum());
        save_settings(&ctx.settings);
        ctx.audio.play("ui/menu_select");
        self.speak_current(ctx);
    }

    /// Left and Right, or a flick up and down, on a row that changes.
    fn step_row(&mut self, ctx: &mut GameContext, direction: i64) -> bool {
        let index = self.menu.index;
        if index == self.deep_swipe_row {
            self.step_deep_swipe(ctx, direction);
        } else if index == self.tilt_row {
            self.toggle_tilt(ctx);
        } else if index == self.tilt_full_row {
            self.step_tilt_full(ctx, direction);
        } else if index == self.tilt_dead_row {
            self.step_tilt_dead(ctx, direction);
        } else {
            return false;
        }
        true
    }

    /// Move where the deep swipe starts one step, hand it to the touch
    /// surface, save, and read the row again.
    fn step_deep_swipe(&mut self, ctx: &mut GameContext, direction: i64) {
        ctx.settings.step_touch_deep_swipe(direction.signum());
        crate::app::sdl_shell::set_touch_tuning(&ctx.settings);
        save_settings(&ctx.settings);
        ctx.audio.play("ui/menu_select");
        self.speak_current(ctx);
    }

    fn reset_all(&mut self, ctx: &mut GameContext) {
        ctx.bindings.reset_touch();
        ctx.bindings.store(&mut ctx.settings);
        save_settings(&ctx.settings);
        ctx.say("Every touch gesture is back to its default.");
    }

    /// Switch between the native and the shared gesture recognizer, save,
    /// and read the row again. The touch surface lets go of any held
    /// pedal as it switches.
    fn toggle_shared_recogniser(&mut self, ctx: &mut GameContext) {
        ctx.settings.touch_shared_recogniser = !ctx.settings.touch_shared_recogniser;
        save_settings(&ctx.settings);
        self.speak_current(ctx);
    }

    fn toggle_haptics(&mut self, ctx: &mut GameContext) {
        ctx.settings.touch_haptics = !ctx.settings.touch_haptics;
        crate::app::sdl_shell::set_touch_haptics(ctx.settings.touch_haptics);
        save_settings(&ctx.settings);
        ctx.say(if ctx.settings.touch_haptics {
            "Touch haptics enabled."
        } else {
            "Touch haptics disabled."
        });
    }
}

impl Default for TouchGesturesState {
    fn default() -> Self {
        Self::new()
    }
}

impl Menu for TouchGesturesState {
    fn update(&mut self, ctx: &mut GameContext, dt: f64) {
        ctx.update_music_rotation(dt);
        // The switch can go off without a press: a phone with no motion
        // sensor, found once it was on. The angle row goes with it.
        if (self.tilt_full_row != usize::MAX) != tilt_on(ctx) {
            if self.menu.index == self.tilt_full_row || self.menu.index == self.tilt_dead_row {
                self.menu.index = self.tilt_row;
            }
            self.refresh(ctx, true);
        }
    }

    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let mut items: Vec<MenuItem<Self>> = Vec::new();
        self.tilt_row = items.len();
        items.push(
            MenuItem::new(
                Label::dynamic(|_s: &Self, ctx| {
                    if tilt_on(ctx) {
                        "Tilt steering: On".to_string()
                    } else {
                        "Tilt steering: Off".to_string()
                    }
                }),
                |s: &mut Self, ctx| s.toggle_tilt(ctx),
            )
            .help(Label::dynamic(|_s: &Self, ctx| tilt_help(ctx).to_string())),
        );
        self.tilt_full_row = usize::MAX;
        self.tilt_dead_row = usize::MAX;
        if tilt_on(ctx) {
            self.tilt_full_row = items.len();
            items.push(
                MenuItem::new(
                    Label::dynamic(|_s: &Self, ctx| {
                        format!(
                            "Tilt for full steering: {} degrees",
                            ctx.settings.touch_tilt_full()
                        )
                    }),
                    |s: &mut Self, ctx| s.step_tilt_full(ctx, 1),
                )
                .help(Label::dynamic(|_s: &Self, ctx| {
                    tilt_full_help(ctx).to_string()
                })),
            );
            self.tilt_dead_row = items.len();
            items.push(
                MenuItem::new(
                    Label::dynamic(|_s: &Self, ctx| {
                        format!("Tilt dead zone: {} degrees", ctx.settings.touch_tilt_dead())
                    }),
                    |s: &mut Self, ctx| s.step_tilt_dead(ctx, 1),
                )
                .help(Label::dynamic(|_s: &Self, ctx| {
                    tilt_dead_help(ctx).to_string()
                })),
            );
        }
        items.push(
            MenuItem::new(
                "Driving gestures",
                |_s: &mut Self, ctx: &mut GameContext| {
                    ctx.push_state(DrivingGesturesState::new());
                },
            )
            .help(
                "Choose the command each gesture runs while driving. The two-finger scrub \
                 always pauses, and cannot be moved.",
            ),
        );
        items.push(
            MenuItem::new("Menu gestures", |_s: &mut Self, ctx: &mut GameContext| {
                ctx.push_state(MenuGesturesState::new());
            })
            .help(
                "Choose the command each gesture runs in menus. The two-finger scrub always \
                 goes back, and cannot be moved.",
            ),
        );
        self.deep_swipe_row = items.len();
        items.push(
            MenuItem::new(
                Label::dynamic(|_s: &Self, ctx| {
                    format!(
                        "Deep swipe starts at: {}",
                        ctx.settings.touch_deep_swipe_points()
                    )
                }),
                |s: &mut Self, ctx| s.step_deep_swipe(ctx, 1),
            )
            .help(Label::dynamic(|_s: &Self, ctx| {
                deep_swipe_help(ctx).to_string()
            })),
        );
        items.push(
            MenuItem::new("Practice gestures", |_s: &mut Self, ctx| {
                ctx.push_state(InputPracticeState::gestures());
            })
            .help("Names each gesture and its current command without controlling the truck."),
        );
        items.push(
            MenuItem::new(
                Label::dynamic(|_s: &Self, ctx| {
                    format!(
                        "Touch haptics: {}",
                        if ctx.settings.touch_haptics {
                            "enabled"
                        } else {
                            "disabled"
                        }
                    )
                }),
                |s: &mut Self, ctx| s.toggle_haptics(ctx),
            )
            .help("Light feedback confirms pedals and commands. Emergency braking warns."),
        );
        items.push(
            MenuItem::new(
                "Reset every touch gesture to its default",
                |s: &mut Self, ctx| s.reset_all(ctx),
            )
            .help("Puts every gesture on this screen back where it started."),
        );
        // iPhone and iPad only: Android has only the shared recognizer.
        if crate::device::iphone() {
            items.push(
                MenuItem::new(
                    Label::dynamic(|_s: &Self, ctx| {
                        if ctx.settings.touch_shared_recogniser {
                            "New gesture reading: On".to_string()
                        } else {
                            "New gesture reading: Off".to_string()
                        }
                    }),
                    |s: &mut Self, ctx| s.toggle_shared_recogniser(ctx),
                )
                .help("A trial. Every gesture should work as before. Turn it off if one does not."),
            );
        }
        items.push(MenuItem::new("Back", |s: &mut Self, ctx| s.go_back(ctx)));
        items
    }

    fn current_help(&self, ctx: &GameContext) -> String {
        let Some(item) = self.menu.items.get(self.menu.index) else {
            return self.menu.intro(ctx);
        };
        let help = item.help_text(self, ctx);
        if help.is_empty() {
            format!("{}.", item.text(self, ctx))
        } else {
            help
        }
    }

    /// Right and Left change the deep swipe and tilt rows; a flick up or
    /// down on touch arrives as the same keys.
    fn handle_extra_key(&mut self, ctx: &mut GameContext, key: Key) -> bool {
        match key {
            Key::Right => self.step_row(ctx, 1),
            Key::Left => self.step_row(ctx, -1),
            _ => false,
        }
    }

    fn adjust(&mut self, ctx: &mut GameContext, direction: i64) {
        self.step_row(ctx, direction);
    }

    fn go_back(&mut self, ctx: &mut GameContext) {
        save_settings(&ctx.settings);
        ctx.audio.play("ui/menu_back");
        ctx.pop_state();
    }
}

impl_state_for_menu!(TouchGesturesState);
