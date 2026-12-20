//! Confirmation screens for sleeping outside a highway rest stop: emergency
//! shoulder sleep, sleeping while held at a chain checkpoint, and taking a
//! full rest in the departure yard before moving.

use ff_core::sim::alertness::Alertness;
use ff_core::sim::hos::{self, FullNight};

use crate::app::{GameContext, Say};
use crate::impl_state_for_menu;
use crate::states::base::{Menu, MenuCore, MenuItem};
use crate::states::driving_core::{
    hos_of, perform_shoulder_sleep, perform_yard_sleep, profile_of, secure_truck_for_stopped_menu,
};
use crate::states::driving_menu_states::DriveRef;

const SHOULDER_INTRO_HELP: &str = "Enter selects, Escape cancels.";

/// Where an off-stop rest is being taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoadsideSleepKind {
    Shoulder,
    ChainCheckpoint,
    DepartureYard,
}

/// Menu row label and help text for taking a full rest in the departure yard.
pub fn yard_sleep_row_text(
    ctx: &GameContext,
    night: FullNight,
    deadline_running: bool,
) -> (String, &'static str) {
    let canadian_reset = night == FullNight::EightHours;
    match (hos_of(ctx).reset_minutes_left(night), canadian_reset) {
        (Some(left), false) => (
            format!(
                "Sleep {} more in the yard to finish a 10-hour reset",
                hos::duration_text(left / 60.0)
            ),
            "Your rest since you parked counts. Full reset and fresh hours of service in the \
             yard. Sleep takes off 8 points of fatigue an hour.",
        ),
        (Some(left), true) => (
            format!(
                "Sleep {} more in the yard to finish an 8-hour reset",
                hos::duration_text(left / 60.0)
            ),
            "Your rest since you parked counts. Full reset and fresh hours of service in the \
             yard. Sleep takes off 8 points of fatigue an hour.",
        ),
        (None, false) => (
            "Sleep 10 hours in the yard".to_string(),
            if deadline_running {
                "Full 10-hour rest in the yard before departing. Resets hours of service. Sleep \
                 takes off 8 points of fatigue an hour. Clock and deadline advance 10 hours."
            } else {
                "Full 10-hour rest in the yard before departing. Resets hours of service. Sleep \
                 takes off 8 points of fatigue an hour. Clock advances 10 hours."
            },
        ),
        (None, true) => (
            "Sleep 8 hours in the yard".to_string(),
            if deadline_running {
                "Full 8-hour rest in the yard before departing. Resets hours of service. Sleep \
                 takes off 8 points of fatigue an hour. Clock and deadline advance 8 hours."
            } else {
                "Full 8-hour rest in the yard before departing. Resets hours of service. Sleep \
                 takes off 8 points of fatigue an hour. Clock advances 8 hours."
            },
        ),
    }
}

pub struct ShoulderSleepConfirmationState {
    menu: MenuCore<Self>,
    driving: DriveRef,
    pub reason: String,
    pub anchor_mi: Option<f64>,
    /// `ctx._app.state is driving`: whether the drive itself opened this, so
    /// cancelling goes back to the road rather than to a covering menu.
    direct_from_driving: bool,
    pub kind: RoadsideSleepKind,
    night: FullNight,
    deadline_running: bool,
}

impl ShoulderSleepConfirmationState {
    pub fn new(
        driving: DriveRef,
        reason: &str,
        anchor_mi: Option<f64>,
        direct_from_driving: bool,
    ) -> Self {
        ShoulderSleepConfirmationState {
            menu: MenuCore::new("Emergency shoulder sleep").with_intro_help(SHOULDER_INTRO_HELP),
            driving,
            reason: reason.to_string(),
            anchor_mi,
            direct_from_driving,
            kind: RoadsideSleepKind::Shoulder,
            night: FullNight::TenHours,
            deadline_running: true,
        }
    }

    pub fn with_deadline_running(mut self, deadline_running: bool) -> Self {
        self.deadline_running = deadline_running;
        self
    }

    /// Sleep while held at a chain checkpoint, from the pause menu. The
    /// officer keeps the truck there, so there is no stop to find first.
    pub fn at_chain_checkpoint(driving: DriveRef, anchor_mi: f64) -> Self {
        let mut state = Self::new(
            driving,
            "Held at the chain control.",
            Some(anchor_mi),
            false,
        );
        state.menu =
            MenuCore::new("Sleep at the chain control").with_intro_help(SHOULDER_INTRO_HELP);
        state.kind = RoadsideSleepKind::ChainCheckpoint;
        state
    }

    /// Full rest in the departure yard before moving the truck.
    pub fn in_yard(
        driving: DriveRef,
        night: FullNight,
        deadline_running: bool,
        direct_from_driving: bool,
    ) -> Self {
        let mut state = Self::new(
            driving,
            "You are still parked in the yard.",
            Some(0.0),
            direct_from_driving,
        );
        state.menu = MenuCore::new("Sleep in the yard").with_intro_help(SHOULDER_INTRO_HELP);
        state.kind = RoadsideSleepKind::DepartureYard;
        state.night = night;
        state.deadline_running = deadline_running;
        state
    }

    /// The screen as a covering menu opens it: the drive is not the active
    /// state, so cancelling returns to that menu.
    pub fn from_menu(driving: DriveRef, reason: &str, anchor_mi: Option<f64>) -> Self {
        Self::new(driving, reason, anchor_mi, false)
    }

    fn sleep(&mut self, ctx: &mut GameContext) {
        let secured = self
            .driving
            .with(ctx, secure_truck_for_stopped_menu)
            .unwrap_or(false);
        if !secured {
            ctx.say("Come to a complete stop first.");
            return;
        }
        if self.kind == RoadsideSleepKind::DepartureYard {
            let in_yard = self
                .driving
                .read(|d| d.in_departure_yard())
                .unwrap_or(false);
            if !in_yard {
                ctx.say("You have already left the yard.");
                self.go_back(ctx);
                return;
            }
            let before_fatigue = profile_of(ctx).fatigue;
            let text = self
                .driving
                .with(ctx, perform_yard_sleep)
                .unwrap_or_default();
            for _ in 0..16 {
                if self.driving.is_active(ctx) || ctx.stack_len() == 0 {
                    break;
                }
                ctx.pop_state_with(true, false);
            }
            ctx.audio.play("ui/notify");
            ctx.say(&text);
            if Alertness::from_fatigue(before_fatigue) < Alertness::Severe {
                ctx.award_achievement("sleep_before_exhaustion");
            }
            ctx.award_restart_badges(false);
            return;
        }
        let anchor = match self.anchor_mi {
            Some(anchor) => anchor,
            None => self.driving.read(|d| d.trip.position_mi).unwrap_or(0.0),
        };
        let at_checkpoint = self.kind == RoadsideSleepKind::ChainCheckpoint;
        let text = self
            .driving
            .with(ctx, |d, ctx| {
                perform_shoulder_sleep(d, ctx, anchor, at_checkpoint)
            })
            .unwrap_or_default();
        // Unwind every screen back to the drive itself.
        for _ in 0..16 {
            if self.driving.is_active(ctx) || ctx.stack_len() == 0 {
                break;
            }
            ctx.pop_state_with(true, false);
        }
        ctx.say(&text);
        ctx.award_restart_badges(false);
    }
}

impl Menu for ShoulderSleepConfirmationState {
    /// A prompt to answer: Escape answers it, so touch adds no Back row.
    fn touch_back_row(&self) -> bool {
        false
    }

    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        match self.kind {
            RoadsideSleepKind::ChainCheckpoint => vec![
                MenuItem::new("Cancel", |s: &mut Self, ctx| s.go_back(ctx))
                    .help("Back without sleeping."),
                MenuItem::new("Sleep at the chain control", |s: &mut Self, ctx| {
                    s.sleep(ctx)
                })
                .help(if self.deadline_running {
                    "Poor rest at the chain control. Resets hours of service. The deadline \
                     keeps running."
                } else {
                    "Poor rest at the chain control. Resets hours of service."
                }),
            ],
            RoadsideSleepKind::DepartureYard => {
                let (label, help) = yard_sleep_row_text(ctx, self.night, self.deadline_running);
                vec![
                    MenuItem::new("Cancel", |s: &mut Self, ctx| s.go_back(ctx))
                        .help("Back without sleeping."),
                    MenuItem::new(label, |s: &mut Self, ctx| s.sleep(ctx)).help(help),
                ]
            }
            RoadsideSleepKind::Shoulder => vec![
                MenuItem::new(
                    "Cancel and keep looking for a safe stop",
                    |s: &mut Self, ctx| s.go_back(ctx),
                )
                .help("Back without resting here."),
                MenuItem::new("Sleep on the shoulder anyway", |s: &mut Self, ctx| {
                    s.sleep(ctx)
                })
                .help(if self.deadline_running {
                    "Poor rest, possible ticket, possible minor truck damage, and deadline time \
                     lost."
                } else {
                    "Poor rest, possible ticket, and possible minor truck damage."
                }),
            ],
        }
    }

    fn announce_entry(&mut self, ctx: &mut GameContext) {
        let title = self.menu.title.clone();
        let reason = self.reason.clone();
        let current = self.current_text(ctx);
        match self.kind {
            RoadsideSleepKind::ChainCheckpoint => {
                if self.deadline_running {
                    ctx.say(&format!(
                        "{title}. {reason} 10 hours of poor rest, hours of service reset if \
                         enforced. The deadline keeps running. {current}"
                    ));
                } else {
                    ctx.say(&format!(
                        "{title}. {reason} 10 hours of poor rest, hours of service reset if \
                         enforced. {current}"
                    ));
                }
            }
            RoadsideSleepKind::DepartureYard => {
                let hours = if self.night == FullNight::EightHours {
                    8
                } else {
                    10
                };
                let deadline = if self.deadline_running {
                    " The deadline keeps running."
                } else {
                    ""
                };
                ctx.say(&format!(
                    "{title}. {reason} Full {hours}-hour rest, hours of service reset if \
                     enforced. Sleep takes off 8 points of fatigue an hour.{deadline} {current}"
                ));
            }
            RoadsideSleepKind::Shoulder => {
                if self.deadline_running {
                    ctx.say(&format!(
                        "{title}. {reason} Emergency shoulder sleep: 10 hours of poor rest, hours \
                         of service reset if enforced. Ticket and light damage possible. The \
                         deadline keeps running. {current}"
                    ));
                } else {
                    ctx.say(&format!(
                        "{title}. {reason} Emergency shoulder sleep: 10 hours of poor rest, hours \
                         of service reset if enforced. Ticket and light damage possible. {current}"
                    ));
                }
            }
        }
    }

    fn go_back(&mut self, ctx: &mut GameContext) {
        if !self.direct_from_driving {
            ctx.audio.play("ui/menu_back");
            ctx.pop_state();
            return;
        }
        ctx.audio.play("ui/menu_back");
        ctx.pop_state();
        let prefix = if self.kind == RoadsideSleepKind::DepartureYard {
            "Yard sleep canceled."
        } else {
            "Shoulder sleep canceled. Back on the road."
        };
        let message = if ctx.settings.driving_hints && ctx.touch_hints() {
            ctx.touch_action_line(
                crate::bindings::Action::Accelerate,
                crate::bindings::TouchForm::Opening,
                &format!("{prefix} Parking brake set. Swipe up and hold to release it and drive."),
                |gas| format!("{prefix} Parking brake set. {gas} to release it and drive."),
            )
            .unwrap_or_else(|| format!("{prefix} Parking brake set."))
        } else if ctx.settings.driving_hints {
            let hint = ctx.control_hint("parking_brake");
            format!("{prefix} Parking brake set, {hint} releases it.")
        } else {
            format!("{prefix} Parking brake set.")
        };
        ctx.say_with(message, Say::new());
    }
}

impl_state_for_menu!(ShoulderSleepConfirmationState);
