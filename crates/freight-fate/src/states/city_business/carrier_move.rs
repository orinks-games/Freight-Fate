//! Business status: review and accept another company's driving seat.

use ff_core::models::carrier_move::{
    apply_carrier_move, carrier_move_openings, carrier_move_status, CarrierMoveEvent,
    CarrierMovePage, CarrierMoveStatus, OpeningScope,
};
use ff_core::models::enforcement::LAST_CHANCE_CARRIER_KEY;
use ff_core::models::jobs::cross_border::CarrierBase;

use super::{save_business_change, BusinessStatusState};
use crate::app::GameContext;
use crate::impl_state_for_menu;
use crate::states::base::{default_announce_entry, Menu, MenuCore, MenuItem};
use crate::states::city::{profile, profile_mut, ApplyToCarrierState, CityMenuState};

impl BusinessStatusState {
    pub(super) fn carrier_move_items(&self, ctx: &GameContext) -> Option<MenuItem<Self>> {
        match carrier_move_status(profile(ctx)) {
            CarrierMoveStatus::Unavailable => None,
            CarrierMoveStatus::Blocked(reasons) => Some(
                MenuItem::new(
                    "Move to another carrier: locked",
                    move |_s: &mut Self, ctx| {
                        ctx.say(&format!("Move to another carrier. {}", reasons.join(" ")));
                    },
                )
                .help("What you need before another carrier can hire you."),
            ),
            CarrierMoveStatus::Available => Some(
                MenuItem::new("Move to another carrier", |_s: &mut Self, ctx| {
                    ctx.push_state(CarrierMoveState::new());
                })
                .help("Review another company's driving seat, with or without moving your home."),
            ),
        }
    }
}

pub struct CarrierMoveState {
    menu: MenuCore<Self>,
    page: CarrierMovePage,
}

impl CarrierMoveState {
    fn new() -> Self {
        Self {
            menu: MenuCore::new("Move to another carrier").with_intro_help(
                "Choose a carrier to review its offer. No change is made until you accept.",
            ),
            page: CarrierMovePage::Browse(OpeningScope::KeepHome),
        }
    }

    fn transition(&mut self, ctx: &mut GameContext, event: CarrierMoveEvent) {
        let Some(page) = self.page.next(event) else {
            return;
        };
        self.menu.title = match &page {
            CarrierMovePage::Browse(OpeningScope::KeepHome) => "Move to another carrier",
            CarrierMovePage::Browse(OpeningScope::Relocate) => "Carrier openings with relocation",
            CarrierMovePage::Confirm(..) => "Confirm carrier change",
        }
        .to_string();
        self.page = page;
        self.refresh(ctx, false);
        self.announce_entry(ctx);
    }

    fn confirm(&mut self, ctx: &mut GameContext) {
        let CarrierMovePage::Confirm(_, opening) = &self.page else {
            return;
        };
        let was_at_training = profile(ctx)
            .hiring_carrier()
            .is_some_and(|carrier| carrier.key == LAST_CHANCE_CARRIER_KEY);
        let world = ctx.world;
        let Some(line) = apply_carrier_move(profile_mut(ctx), world, opening) else {
            self.transition(ctx, CarrierMoveEvent::Back);
            ctx.say("That carrier offer is no longer available.");
            return;
        };
        save_business_change(ctx);
        ctx.audio.play("ui/notify");
        if was_at_training {
            ctx.award_achievement("carrier_step_up");
        }
        ctx.award_rehire_badge();
        ctx.pop_state_with(true, false);
        ctx.pop_state_with(true, false);
        ctx.say(&line);
        ctx.replace_state(CityMenuState::new(ctx, true));
    }
}

impl Menu for CarrierMoveState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn touch_back_row(&self) -> bool {
        false
    }

    fn announce_entry(&mut self, ctx: &mut GameContext) {
        let CarrierMovePage::Confirm(_, opening) = &self.page else {
            default_announce_entry(self, ctx);
            return;
        };
        let offer = ApplyToCarrierState::opening_label(ctx.world, opening);
        let current = self.current_text(ctx);
        ctx.say(&format!(
            "{offer}. You leave your current company truck and start in the new carrier's truck. \
             Your level and record carry over. {current}"
        ));
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let CarrierMovePage::Browse(scope) = &self.page else {
            return vec![
                MenuItem::new("Keep my current carrier", |s: &mut Self, ctx| {
                    s.go_back(ctx)
                }),
                MenuItem::new("Accept offer and move", |s: &mut Self, ctx| s.confirm(ctx)),
            ];
        };
        let scope = *scope;
        let relocating = matches!(scope, OpeningScope::Relocate);
        let mut items = Vec::new();
        if !relocating {
            items.push(
                MenuItem::new("Look for work with relocation", |s: &mut Self, ctx| {
                    s.transition(ctx, CarrierMoveEvent::Relocate);
                })
                .help("Browse carriers hiring in other regions, including across the border."),
            );
        }
        for opening in carrier_move_openings(profile(ctx), ctx.world)
            .into_iter()
            .filter(|opening| opening.moves_home == relocating)
        {
            let offer = ApplyToCarrierState::opening_label(ctx.world, &opening);
            let label = if relocating {
                let country = match opening.carrier.base {
                    CarrierBase::Us => "United States",
                    CarrierBase::Ca => "Canada",
                };
                format!("Move to {offer}, {country}")
            } else {
                format!("Move to {offer}")
            };
            items.push(
                MenuItem::new(label, move |s: &mut Self, ctx| {
                    s.transition(ctx, CarrierMoveEvent::Review(opening.clone()));
                })
                .help("Review the offer and where the company truck is waiting."),
            );
        }
        items.push(MenuItem::new(
            "Back to previous menu",
            |s: &mut Self, ctx| {
                s.go_back(ctx);
            },
        ));
        items
    }

    fn go_back(&mut self, ctx: &mut GameContext) {
        ctx.audio.play("ui/menu_back");
        if matches!(self.page, CarrierMovePage::Browse(OpeningScope::KeepHome)) {
            ctx.pop_state();
        } else {
            self.transition(ctx, CarrierMoveEvent::Back);
        }
    }
}

impl_state_for_menu!(CarrierMoveState);
