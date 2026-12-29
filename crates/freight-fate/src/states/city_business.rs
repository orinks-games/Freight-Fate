//! Business-status, truck, upgrade, and trailer program menus (port of
//! `freight_fate/states/city_business.py`).

use ff_core::models::business::{
    authority_activation_eligibility, authority_readiness_eligibility, business_path_label,
    business_status_summary, has_authority_readiness, has_weigh_station_transponder,
    is_owner_operator, next_business_unlock, owner_operator_eligibility, status_label,
    weigh_station_transponder_eligibility, AUTHORITY_ACTIVATION_COST, AUTHORITY_READY_RESERVE,
    INDEPENDENT_AUTHORITY, WEIGH_STATION_TRANSPONDER_SIGNUP_FEE,
};
use ff_core::models::business_stage::{BusinessEvent, BusinessStage};
use ff_core::models::career::PendingCredential;
use ff_core::models::credentials::{
    course_eligibility, course_help_text, course_offer_text, course_offered_to,
    course_touch_help_text, credential, Credential, CREDENTIALS,
};
use ff_core::models::enforcement::HOURS_PER_DAY;
use ff_core::models::solvency::{apply_return_to_company_driving, company_return_buy_back};
use ff_core::models::trailers::{TrailerType, DEFAULT_TRAILER_PROGRAMS, TRAILER_CATALOG};
use ff_core::pyfmt::fmt_grouped;
use ff_core::sim::alertness::Alertness;
use ff_core::sim::driving_modes::tuning_for_time_scale;
use ff_core::sim::hos;
use ff_core::sim::timezones::to_local;

use crate::app::GameContext;
use crate::bindings::{MenuCommand, TouchForm};
use crate::impl_state_for_menu;
use crate::meaningful_play::MeaningfulPlayReason;
use crate::states::base::{default_enter, Label, Menu, MenuCore, MenuItem};
use crate::states::city::{city_local_zone, profile, profile_mut, py_capitalize};

mod border_authority;
mod buy_in;
mod carrier_move;
mod equipment;

pub use buy_in::BuyInState;
pub use carrier_move::CarrierMoveState;
pub use equipment::{TruckShopState, UpgradeShopState, TRUCK_SHOP_NO_CARRIER};

pub(super) fn save_business_change(ctx: &mut GameContext) {
    ctx.mark_meaningful_play(MeaningfulPlayReason::BusinessChanged);
    ctx.save_profile();
}

pub(super) fn save_equipment_change(ctx: &mut GameContext) {
    ctx.mark_meaningful_play(MeaningfulPlayReason::EquipmentChanged);
    ctx.save_profile();
}

// -- Business status -----------------------------------------------------------------------

pub struct BusinessStatusState {
    menu: MenuCore<Self>,
    /// "Go back to company driving" was pressed once; the next press on it
    /// does it. Hands back every tractor, so it is never a single Enter.
    return_armed: bool,
    /// "Move home base" was pressed once; the next press spends the fee and relocates.
    relocate_armed: bool,
    /// The ownership stage this screen was last opened on. Coming back to it
    /// on another stage (the buy-in bought a tractor) rebuilds every row, so
    /// focus goes to the top rather than onto whatever row now sits there.
    entered_stage: Option<BusinessStage>,
}

impl Default for BusinessStatusState {
    fn default() -> Self {
        Self::new()
    }
}

impl BusinessStatusState {
    pub fn new() -> Self {
        BusinessStatusState {
            menu: MenuCore::new("Business status").with_intro_help(
                "Enter repeats a line, or opens the buy-in when qualified. Escape returns to the \
                 terminal.",
            ),
            return_armed: false,
            relocate_armed: false,
            entered_stage: None,
        }
    }

    fn summary_label(ctx: &GameContext) -> String {
        format!(
            "Current status: {}",
            status_label(&profile(ctx).business_status)
        )
    }

    fn summary(&mut self, ctx: &mut GameContext) {
        self.return_armed = false;
        self.relocate_armed = false;
        let text = business_status_summary(profile(ctx));
        ctx.say(&text);
    }

    fn rank_status(&mut self, ctx: &mut GameContext) {
        self.return_armed = false;
        self.relocate_armed = false;
        let text = business_path_label(profile(ctx));
        ctx.say(&text);
    }

    fn next_unlock(&mut self, ctx: &mut GameContext) {
        self.return_armed = false;
        self.relocate_armed = false;
        let text = next_business_unlock(profile(ctx));
        ctx.say(&text);
    }

    fn relocate_home_base(&mut self, ctx: &mut GameContext) {
        self.return_armed = false;
        if !self.relocate_armed {
            self.relocate_armed = true;
            let here = ctx.world.spoken_city(&profile(ctx).current_city, None);
            ctx.audio.play("ui/warning");
            if ctx.touch_hints() {
                ctx.say(&format!(
                    "Move your home base to {here} for {} dollars? Double tap again to confirm.",
                    fmt_grouped(ff_core::models::home_base::DOMICILE_RELOCATION_FEE, 0)
                ));
            } else {
                ctx.say(&format!(
                    "Move your home base to {here} for {} dollars? Press Enter again to confirm.",
                    fmt_grouped(ff_core::models::home_base::DOMICILE_RELOCATION_FEE, 0)
                ));
            }
            return;
        }
        self.relocate_armed = false;
        match crate::states::city::relocate_home_base_here(ctx) {
            Ok(msg) => {
                ctx.audio.play("ui/notify");
                self.refresh(ctx, true);
                ctx.say(&msg);
            }
            Err(err) => {
                ctx.audio.play("ui/error");
                ctx.say(&err);
            }
        }
    }

    /// The driver says no to the buy-in and means it: the row stays, the
    /// three reminders that repeat the offer -- next unlock, the summary,
    /// the career plan -- stop, and the plan reads on down the company
    /// ladder. Reversible from the same screen.
    fn stay_company_driver(&mut self, ctx: &mut GameContext) {
        {
            let p = profile_mut(ctx);
            p.apply_business_event(BusinessEvent::DeclineBuyIn);
            crate::states::city::held_load::refresh_offers(p);
        }
        save_business_change(ctx);
        // With no carrier there is no seat to stay in: what stays is the
        // path, not the job.
        if ff_core::models::career::carrier_name_of(profile(ctx)).is_empty() {
            ctx.say("Staying on the company-driver path.");
        } else {
            ctx.say("Staying a company driver.");
        }
        self.refresh(ctx, true);
    }

    fn reopen_owner_operator_plan(&mut self, ctx: &mut GameContext) {
        {
            let p = profile_mut(ctx);
            p.apply_business_event(BusinessEvent::ReopenBuyIn);
            crate::states::city::held_load::refresh_offers(p);
        }
        save_business_change(ctx);
        ctx.say(&format!(
            "Owner-operator plan reopened. {}",
            next_business_unlock(profile(ctx))
        ));
        self.refresh(ctx, true);
    }

    /// Hands every tractor and trailer back and takes a company seat again.
    /// Two presses: the first says what goes and for how much, the second
    /// does it.
    fn return_to_company_driving(&mut self, ctx: &mut GameContext) {
        if !self.return_armed {
            self.return_armed = true;
            let carrier = ff_core::models::career::carrier_name_of(profile(ctx));
            let buy_back = company_return_buy_back(profile(ctx));
            let grouped = fmt_grouped(buy_back, 0);
            // Whole lines, so each is translated.
            let line = match border_authority::ends_on_return(profile(ctx)) {
                None => format!(
                    "Going back to company driving hands every tractor and trailer you own back \
                     to {carrier} for {grouped} dollars, and puts you in a carrier tractor on \
                     company wages. Press Enter again to do it."
                ),
                Some(true) => format!(
                    "Going back to company driving hands every tractor and trailer you own back \
                     to {carrier} for {grouped} dollars, and puts you in a carrier tractor on \
                     company wages. Your US authority ends with it. Press Enter again to do it."
                ),
                Some(false) => format!(
                    "Going back to company driving hands every tractor and trailer you own back \
                     to {carrier} for {grouped} dollars, and puts you in a carrier tractor on \
                     company wages. Your Canadian authority ends with it. Press Enter again to \
                     do it."
                ),
            };
            ctx.say(&line);
            self.refresh(ctx, true);
            return;
        }
        self.return_armed = false;
        let lines = apply_return_to_company_driving(profile_mut(ctx));
        save_business_change(ctx);
        ctx.audio.play("ui/cash");
        ctx.say(&lines.join(" "));
        self.refresh(ctx, true);
    }

    /// What the transponder subscription is still waiting on.
    ///
    /// Its own reader rather than `next_unlock`: that speaks the next
    /// BUSINESS unlock, which is a different question from why this one
    /// item is greyed, and answering the wrong question is how a locked
    /// row teaches a player nothing.
    fn locked_transponder(&mut self, ctx: &mut GameContext, reasons: &[String]) {
        let joined = reasons.join(" ");
        let body = if joined.is_empty() {
            "Not available yet.".to_string()
        } else {
            joined
        };
        ctx.say(&format!("Weigh station transponder. {body}"));
    }

    fn open_buy_in(&mut self, ctx: &mut GameContext) {
        self.return_armed = false;
        let (ok, reasons) = owner_operator_eligibility(profile(ctx));
        if !ok {
            ctx.audio.play("ui/error");
            ctx.say(&format!(
                "Owner-operator path locked. {}",
                reasons.join(" ")
            ));
            self.refresh(ctx, true);
            return;
        }
        ctx.push_state(BuyInState::new());
    }

    fn set_authority_readiness(&mut self, ctx: &mut GameContext) {
        let (ok, reasons) = authority_readiness_eligibility(profile(ctx));
        if !ok {
            ctx.audio.play("ui/error");
            ctx.say(&format!("Authority prep locked. {}", reasons.join(" ")));
            self.refresh(ctx, true);
            return;
        }
        let money = {
            let p = profile_mut(ctx);
            p.spend(AUTHORITY_READY_RESERVE);
            p.apply_business_event(BusinessEvent::SetAuthorityReserve);
            crate::states::city::held_load::refresh_offers(p);
            p.money()
        };
        save_business_change(ctx);
        ctx.audio.play("ui/cash");
        ctx.say(&format!(
            "Authority prep reserve set aside: {} dollars. You have {} dollars left. Own \
             authority unlocks after you meet the delivery, reputation, trailer program and \
             cash requirements.",
            fmt_grouped(AUTHORITY_READY_RESERVE, 0),
            fmt_grouped(money, 0)
        ));
        self.refresh(ctx, true);
    }

    fn subscribe_transponder(&mut self, ctx: &mut GameContext) {
        let (ok, reasons) = weigh_station_transponder_eligibility(profile(ctx));
        if !ok {
            ctx.audio.play("ui/error");
            ctx.say(&format!(
                "Transponder subscription locked. {}",
                reasons.join(" ")
            ));
            self.refresh(ctx, true);
            return;
        }
        let money = {
            let p = profile_mut(ctx);
            p.spend(WEIGH_STATION_TRANSPONDER_SIGNUP_FEE);
            p.weigh_station_transponder = true;
            p.money()
        };
        save_business_change(ctx);
        ctx.audio.play("ui/cash");
        ctx.say(&format!(
            "Weigh station transponder active. Paid {} dollars, {} dollars left.",
            fmt_grouped(WEIGH_STATION_TRANSPONDER_SIGNUP_FEE, 0),
            fmt_grouped(money, 0)
        ));
        self.refresh(ctx, true);
    }

    fn activate_authority(&mut self, ctx: &mut GameContext) {
        let (ok, reasons) = authority_activation_eligibility(profile(ctx));
        if !ok {
            ctx.audio.play("ui/error");
            ctx.say(&format!("Own authority locked. {}", reasons.join(" ")));
            self.refresh(ctx, true);
            return;
        }
        let money = {
            let p = profile_mut(ctx);
            p.spend(AUTHORITY_ACTIVATION_COST);
            p.apply_business_event(BusinessEvent::ActivateAuthority);
            crate::states::city::held_load::refresh_offers(p);
            p.money()
        };
        save_business_change(ctx);
        ctx.audio.play("ui/cash");
        let (cost, left) = (
            fmt_grouped(AUTHORITY_ACTIVATION_COST, 0),
            fmt_grouped(money, 0),
        );
        // Whole lines, so each is translated.
        let line = if border_authority::canadian(profile(ctx)) {
            format!(
                "Own authority active. Startup cost {cost} dollars. You have {left} dollars \
                 left. Dispatch now lists direct freight. Settlement includes insurance, \
                 compliance, trailer, truck and billing fees. US authority is a separate \
                 application on this screen."
            )
        } else {
            format!(
                "Own authority active. Startup cost {cost} dollars. You have {left} dollars \
                 left. Dispatch now lists direct freight. Settlement includes insurance, \
                 compliance, trailer, truck and billing fees. Canadian authority is a separate \
                 application on this screen."
            )
        };
        ctx.say(&line);
        ctx.award_achievement("authority_active");
        self.refresh(ctx, true);
    }
}

impl Menu for BusinessStatusState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn enter(&mut self, ctx: &mut GameContext) {
        let stage = profile(ctx).business_stage();
        if self.entered_stage.is_some_and(|was| was != stage) {
            self.menu.index = 0;
            self.return_armed = false;
            self.relocate_armed = false;
        }
        self.entered_stage = Some(stage);
        default_enter(self, ctx);
    }

    fn move_by(&mut self, ctx: &mut GameContext, delta: i64) {
        self.return_armed = false;
        self.relocate_armed = false;
        let core = self.menu_mut();
        if core.items.is_empty() {
            return;
        }
        let n = core.items.len() as i64;
        core.index = ((core.index as i64 + delta).rem_euclid(n)) as usize;
        ctx.audio.play("ui/menu_move");
        self.speak_current(ctx);
    }

    fn jump(&mut self, ctx: &mut GameContext, index: usize) {
        self.return_armed = false;
        self.relocate_armed = false;
        let core = self.menu_mut();
        if core.items.is_empty() {
            return;
        }
        core.index = index.min(core.items.len() - 1);
        ctx.audio.play("ui/menu_move");
        self.speak_current(ctx);
    }

    fn announce_entry(&mut self, ctx: &mut GameContext) {
        let summary = business_status_summary(profile(ctx));
        let current = self.current_text(ctx);
        ctx.say(&format!("Business status. {summary} {current}"));
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let p = profile(ctx);
        let mut items = vec![
            MenuItem::new(
                Label::dynamic(|_s: &Self, ctx| Self::summary_label(ctx)),
                |s: &mut Self, ctx| s.summary(ctx),
            )
            .help("Current business status and tradeoffs."),
            MenuItem::new("Carrier and rank", |s: &mut Self, ctx| s.rank_status(ctx))
                .help("Carrier, rank, and career stage."),
            MenuItem::new("Next business unlock", |s: &mut Self, ctx| {
                s.next_unlock(ctx)
            })
            .help("The next career or business unlock."),
        ];
        if !is_owner_operator(&p.business_status) {
            let (ok, _reasons) = owner_operator_eligibility(p);
            if ok {
                items.push(
                    MenuItem::new(
                        "Owner-operator buy-in: choose a tractor",
                        |s: &mut Self, ctx| s.open_buy_in(ctx),
                    )
                    .help(
                        "You buy a tractor of your own. Loads pay more, and your business pays \
                         the operating costs.",
                    ),
                );
                if p.owner_operator_declined {
                    items.push(
                        MenuItem::new("Reopen the owner-operator plan", |s: &mut Self, ctx| {
                            s.reopen_owner_operator_plan(ctx)
                        })
                        .help("The career plan points at the buy-in again."),
                    );
                } else {
                    items.push(
                        MenuItem::new("Stay a company driver", |s: &mut Self, ctx| {
                            s.stay_company_driver(ctx)
                        })
                        .help(
                            "Keep the carrier's tractor and wages. The reminders about the \
                             buy-in stop. The buy-in itself stays open here.",
                        ),
                    );
                }
            } else {
                items.push(
                    MenuItem::new("Owner-operator path locked", |s: &mut Self, ctx| {
                        s.summary(ctx)
                    })
                    .help("The remaining requirements."),
                );
            }
            items.extend(self.carrier_move_items(ctx));
        } else {
            items.push(
                MenuItem::new(
                    Label::dynamic(|s: &Self, ctx| {
                        if s.return_armed && ctx.touch_hints() {
                            match ctx.bindings.menu_moved(MenuCommand::Choose, TouchForm::Mid) {
                                None => "Go back to company driving: double tap again to confirm"
                                    .to_string(),
                                Some(choose) => {
                                    format!("Go back to company driving: {choose} again to confirm")
                                }
                            }
                        } else if s.return_armed {
                            "Go back to company driving: press Enter again to confirm".to_string()
                        } else {
                            "Go back to company driving".to_string()
                        }
                    }),
                    |s: &mut Self, ctx| s.return_to_company_driving(ctx),
                )
                .help(
                    "The carrier takes your tractors and trailers back and pays you for them. \
                     Company wages again, in a carrier tractor. Asks twice.",
                ),
            );
            if p.business_status == INDEPENDENT_AUTHORITY {
                items.push(
                    MenuItem::new("Own authority active", |s: &mut Self, ctx| s.summary(ctx)).help(
                        "Direct freight is available. Settlement includes \
                             insurance, compliance and billing fees.",
                    ),
                );
                items.push(Self::border_authority_item(p));
                if ff_core::models::home_base::can_relocate_home_base(
                    ctx.world,
                    &p.business_status,
                    p.base_country(),
                    &p.current_city,
                    &p.home_city,
                    &p.home_terminal_city,
                ) {
                    let here_name = ctx.world.spoken_city(&p.current_city, None);
                    let fee = fmt_grouped(ff_core::models::home_base::DOMICILE_RELOCATION_FEE, 0);
                    items.push(
                        MenuItem::new(
                            Label::dynamic(move |s: &Self, ctx| {
                                if s.relocate_armed && ctx.touch_hints() {
                                    format!(
                                        "Move home base to {here_name}: double tap again to confirm"
                                    )
                                } else if s.relocate_armed {
                                    format!(
                                        "Move home base to {here_name}: press Enter again to confirm"
                                    )
                                } else {
                                    format!("Move home base to {here_name}: {fee} dollars")
                                }
                            }),
                            |s: &mut Self, ctx| s.relocate_home_base(ctx),
                        )
                        .help(
                            "Relocate your own-authority home base and terminal to this city.",
                        ),
                    );
                }
            } else if has_authority_readiness(p) {
                items.push(
                    MenuItem::new("Authority prep reserve: set", |s: &mut Self, ctx| {
                        s.summary(ctx)
                    })
                    .help("The prep reserve for own-authority startup is set aside."),
                );
                let (ok, _reasons) = authority_activation_eligibility(p);
                if ok {
                    items.push(
                        MenuItem::new(
                            format!(
                                "Activate own authority: {} dollars",
                                fmt_grouped(AUTHORITY_ACTIVATION_COST, 0)
                            ),
                            |s: &mut Self, ctx| s.activate_authority(ctx),
                        )
                        .help("Direct freight, more pay per load, more business costs."),
                    );
                } else {
                    items.push(
                        MenuItem::new("Own authority locked", |s: &mut Self, ctx| {
                            s.next_unlock(ctx)
                        })
                        .help("The remaining own-authority requirements."),
                    );
                }
            } else {
                let (ok, _reasons) = authority_readiness_eligibility(p);
                if ok {
                    items.push(
                        MenuItem::new(
                            format!(
                                "Commit {} dollars to authority prep",
                                fmt_grouped(AUTHORITY_READY_RESERVE, 0)
                            ),
                            |s: &mut Self, ctx| s.set_authority_readiness(ctx),
                        )
                        .help("Money set aside for the own-authority activation gate."),
                    );
                } else {
                    items.push(
                        MenuItem::new("Authority prep locked", |s: &mut Self, ctx| {
                            s.next_unlock(ctx)
                        })
                        .help("The remaining authority prep requirements."),
                    );
                }
            }
            if has_weigh_station_transponder(p) {
                items.push(
                    MenuItem::new(
                        "Weigh station transponder: subscribed",
                        |s: &mut Self, ctx| s.summary(ctx),
                    )
                    .help(
                        "Open weigh stations check this truck as it rolls \
                         past, so it often does not have to pull in.",
                    ),
                );
            } else {
                let (ok, reasons) = weigh_station_transponder_eligibility(p);
                if ok {
                    items.push(
                        MenuItem::new(
                            format!(
                                "Subscribe to weigh station transponder: \
                                 {} dollars",
                                fmt_grouped(WEIGH_STATION_TRANSPONDER_SIGNUP_FEE, 0)
                            ),
                            |s: &mut Self, ctx| s.subscribe_transponder(ctx),
                        )
                        .help(
                            "A clean truck can be waved past most open scales \
                             instead of pulling in. Once active, a small \
                             amount per mile comes out of each settlement.",
                        ),
                    );
                } else {
                    // Locked, but SHOWN -- the same shape as the authority
                    // items above. Without this the subscription appeared
                    // only once the driver could already afford it, so the
                    // owner-operator with most to gain from knowing the
                    // transponder exists was the one told nothing about it,
                    // and the eligibility reasons were computed here and
                    // thrown away (owner, 2026-08-21).
                    let locked = reasons.clone();
                    items.push(
                        MenuItem::new(
                            "Weigh station transponder locked",
                            move |s: &mut Self, ctx: &mut GameContext| {
                                s.locked_transponder(ctx, &locked)
                            },
                        )
                        .help("What the transponder still needs."),
                    );
                }
            }
        }
        items.push(MenuItem::new("Back", |s: &mut Self, ctx| s.go_back(ctx)));
        items
    }
}

impl_state_for_menu!(BusinessStatusState);

// -- Trailers --------------------------------------------------------------------------------

pub struct TrailerProgramState {
    menu: MenuCore<Self>,
}

impl Default for TrailerProgramState {
    fn default() -> Self {
        Self::new()
    }
}

impl TrailerProgramState {
    pub fn new() -> Self {
        TrailerProgramState {
            menu: MenuCore::new("Trailers").with_intro_help("Escape returns to the garage."),
        }
    }

    fn locked(&mut self, ctx: &mut GameContext) {
        ctx.audio.play("ui/error");
        ctx.say(
            "Trailer programs unlock with the owner-operator buy-in, from level 18 under \
             Business status. The carrier provides trailers.",
        );
    }

    fn label(ctx: &GameContext, trailer: &TrailerType) -> String {
        let p = profile(ctx);
        let owned = p.visible_owned_trailers();
        if p.business_status == INDEPENDENT_AUTHORITY {
            if owned.iter().any(|k| k == trailer.key) {
                return format!("{}: owned trailer", trailer.label);
            }
            if p.active_trailer_programs().iter().any(|k| k == trailer.key) {
                return format!(
                    "{}: program active. Optional: buy trailer outright for {} dollars",
                    trailer.label,
                    fmt_grouped(trailer.purchase_price, 0)
                );
            }
            return format!(
                "{}: buy trailer for {} dollars",
                trailer.label,
                fmt_grouped(trailer.purchase_price, 0)
            );
        }
        let programs = p.active_trailer_programs();
        if programs.iter().any(|k| k == trailer.key) {
            if DEFAULT_TRAILER_PROGRAMS.contains(&trailer.key) {
                return format!("{}: included carrier trailer program", trailer.label);
            }
            return format!("{}: leased program active", trailer.label);
        }
        format!(
            "{}: lease program for {} dollars",
            trailer.label,
            fmt_grouped(trailer.lease_deposit, 0)
        )
    }

    fn select(&mut self, ctx: &mut GameContext, trailer: &'static TrailerType) {
        if profile(ctx).business_status == INDEPENDENT_AUTHORITY {
            self.buy_trailer(ctx, trailer);
            return;
        }
        self.lease(ctx, trailer);
    }

    fn lease(&mut self, ctx: &mut GameContext, trailer: &TrailerType) {
        if !is_owner_operator(&profile(ctx).business_status) {
            ctx.audio.play("ui/error");
            ctx.say("Trailer programs unlock with the owner-operator buy-in, from level 18 under Business status.");
            return;
        }
        if profile(ctx)
            .active_trailer_programs()
            .iter()
            .any(|k| k == trailer.key)
        {
            ctx.say(&format!(
                "{} trailer program is already active.",
                trailer.label
            ));
            return;
        }
        if profile(ctx).money() < trailer.lease_deposit {
            ctx.audio.play("ui/error");
            ctx.say(&format!(
                "Not enough money. {} trailer program costs \
                 {} dollars and you have \
                 {}.",
                trailer.label,
                fmt_grouped(trailer.lease_deposit, 0),
                fmt_grouped(profile(ctx).money(), 0)
            ));
            return;
        }
        let money = {
            let p = profile_mut(ctx);
            p.spend(trailer.lease_deposit);
            let mut programs = p.active_trailer_programs();
            programs.push(trailer.key.to_string());
            p.trailer_programs = programs;
            crate::states::city::held_load::refresh_offers(p);
            p.money()
        };
        save_equipment_change(ctx);
        ctx.audio.play("ui/cash");
        ctx.say(&format!(
            "{} trailer program active for {} dollars. You have {} dollars left.",
            trailer.label,
            fmt_grouped(trailer.lease_deposit, 0),
            fmt_grouped(money, 0)
        ));
        self.refresh(ctx, true);
    }

    fn buy_trailer(&mut self, ctx: &mut GameContext, trailer: &TrailerType) {
        if profile(ctx).business_status != INDEPENDENT_AUTHORITY {
            ctx.audio.play("ui/error");
            ctx.say("Trailer purchases unlock after own authority.");
            return;
        }
        if profile(ctx)
            .visible_owned_trailers()
            .iter()
            .any(|k| k == trailer.key)
        {
            ctx.say(&format!("You already own a {} trailer.", trailer.label));
            return;
        }
        if profile(ctx).money() < trailer.purchase_price {
            ctx.audio.play("ui/error");
            ctx.say(&format!(
                "Not enough money. The {} trailer costs \
                 {} dollars and you have \
                 {}.",
                trailer.label,
                fmt_grouped(trailer.purchase_price, 0),
                fmt_grouped(profile(ctx).money(), 0)
            ));
            return;
        }
        let money = {
            let p = profile_mut(ctx);
            p.spend(trailer.purchase_price);
            let mut owned = p.visible_owned_trailers();
            owned.push(trailer.key.to_string());
            p.owned_trailers = owned;
            crate::states::city::held_load::refresh_offers(p);
            p.money()
        };
        save_equipment_change(ctx);
        ctx.audio.play("ui/cash");
        ctx.say(&format!(
            "{} trailer purchased for \
             {} dollars. You have \
             {} dollars left. Direct loads for this trailer now \
             set aside money for its upkeep at settlement.",
            trailer.label,
            fmt_grouped(trailer.purchase_price, 0),
            fmt_grouped(money, 0)
        ));
        self.refresh(ctx, true);
    }
}

impl Menu for TrailerProgramState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn announce_entry(&mut self, ctx: &mut GameContext) {
        let money = profile(ctx).money();
        let current = self.current_text(ctx);
        ctx.say(&format!(
            "Trailers. You have {} dollars. {current}",
            fmt_grouped(money, 0)
        ));
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        if !is_owner_operator(&profile(ctx).business_status) {
            return vec![
                MenuItem::new(
                    "Trailer programs locked: carrier-provided trailers",
                    |s: &mut Self, ctx| s.locked(ctx),
                )
                .help("The carrier supplies the trailer for every load."),
                MenuItem::new("Back", |s: &mut Self, ctx| s.go_back(ctx)),
            ];
        }
        // A leased owner-operator hears how own authority differs; under
        // own authority each row's label already says "buy trailer"
        // (director, 2026-12-11: the menu's intro is heard only when empty).
        let leased = profile(ctx).business_status != INDEPENDENT_AUTHORITY;
        let mut items: Vec<MenuItem<Self>> = TRAILER_CATALOG
            .iter()
            .map(|t| {
                let p = profile(ctx);
                let active = p.active_trailer_programs().iter().any(|key| key == t.key);
                let owned = p.visible_owned_trailers().iter().any(|key| key == t.key);
                if (leased && active) || (!leased && owned) {
                    return MenuItem::new(
                        Label::dynamic(move |_s: &Self, ctx| Self::label(ctx, t)),
                        move |_s: &mut Self, ctx| ctx.say(&Self::label(ctx, t)),
                    )
                    .select_sound(None)
                    .help(t.description);
                }
                let help = if leased {
                    format!("{} {OWN_AUTHORITY_TRAILERS_HELP}", t.description)
                } else {
                    t.description.to_string()
                };
                MenuItem::new(
                    Label::dynamic(move |_s: &Self, ctx| Self::label(ctx, t)),
                    move |s: &mut Self, ctx| s.select(ctx, t),
                )
                .help(help)
            })
            .collect();
        items.push(MenuItem::new("Back", |s: &mut Self, ctx| s.go_back(ctx)));
        items
    }
}

/// After each trailer program's description, for a leased owner-operator.
const OWN_AUTHORITY_TRAILERS_HELP: &str = "With your own authority you buy trailers outright.";

impl_state_for_menu!(TrailerProgramState);

// -- Licenses and training (the credential ladder) ---------------------------------------------

pub struct EndorsementCourseState {
    menu: MenuCore<Self>,
}

impl Default for EndorsementCourseState {
    fn default() -> Self {
        Self::new()
    }
}

impl EndorsementCourseState {
    pub fn new() -> Self {
        Self::new_in(ff_core::models::country_words::CountryWords::Us)
    }

    /// The courses menu. Its intro no longer differs by country: what a
    /// course takes is on each course's own help.
    pub fn new_in(_words: ff_core::models::country_words::CountryWords) -> Self {
        let help = "Enter books a course. Escape returns to the terminal.";
        EndorsementCourseState {
            menu: MenuCore::new("Licenses and training").with_intro_help(help),
        }
    }

    /// No live suspension and nothing serious on the recent record: the
    /// 49 CFR 380.203 shape, judged from the record the game already keeps.
    fn clean_record(ctx: &GameContext) -> bool {
        let p = profile(ctx);
        !p.driving_record.suspended(p.game_hours)
            && p.driving_record.serious_in_window(p.game_hours) == 0
    }

    fn eligibility(ctx: &GameContext, cred: &Credential) -> (bool, Vec<String>) {
        let p = profile(ctx);
        let held = p.career.endorsements();
        let pending: Vec<String> = p
            .career
            .pending_credentials
            .iter()
            .map(|pc| pc.key.clone())
            .collect();
        course_eligibility(
            cred,
            p.career.level(),
            &held,
            &pending,
            Self::clean_record(ctx),
            p.home_words(),
        )
    }

    fn buy(&mut self, ctx: &mut GameContext, key: &'static str) {
        let cred = credential(key).expect("a ladder credential key");
        let (ok, reasons) = Self::eligibility(ctx, cred);
        if !ok {
            ctx.audio.play("ui/error");
            ctx.say(&reasons.join(" "));
            return;
        }
        if profile(ctx).money() < cred.course_cost {
            let label = cred.label_in(profile(ctx).home_words());
            ctx.audio.play("ui/error");
            ctx.say(&format!(
                "The {label} course costs {} dollars and you have {}.",
                fmt_grouped(cred.course_cost, 0),
                fmt_grouped(profile(ctx).money(), 0)
            ));
            return;
        }
        // The course takes real game time, off duty at the school -- the
        // terminal-sleep shape: clock, duty log, market day, then speech.
        let (start, end) = {
            let p = profile_mut(ctx);
            p.spend(cred.course_cost);
            let start = p.game_hours;
            p.game_hours += cred.course_hours;
            (start, p.game_hours)
        };
        crate::states::city::record_city_duty(ctx, "off_duty", start, end, "credential course");
        let mut announcements: Vec<String> = Vec::new();
        // Day and night follow the school's own clock, the one the city
        // menu reads out, not the Eastern reference clock.
        let start_local = to_local(start, city_local_zone(ctx));
        let fatigue_mode_rate = tuning_for_time_scale(ctx.settings.time_scale).fatigue_rate;
        let words = profile(ctx).home_words();
        let money = {
            let p = profile_mut(ctx);
            // Off duty on the hours clock: a stretch of 10+ hours still resets
            // HOS the way consecutive off duty does. Fatigue accrues at the
            // classroom rate -- sitting in class is not sleep (GitHub #314) --
            // and a multi-day course counts only its last class day, scored
            // 8 AM to 4 PM local. Training a carrier requires is on duty (49
            // CFR 395.2), and the clock still advances a flat course_hours:
            // both ROADMAP debt.
            p.hos.off_duty(cred.course_hours * 60.0);
            let fatigue = {
                let p = &*p;
                hos::course_fatigue(p.fatigue, start_local, cred.course_hours * 60.0, |h| {
                    fatigue_mode_rate * p.fatigue_buff_rate(start + h)
                })
            };
            p.fatigue = fatigue;
            let day = p.market_day();
            p.market.advance_to(day);
            if cred.wait_days > 0.0 {
                let ready_at_h = p.game_hours + cred.wait_days * HOURS_PER_DAY;
                p.career.pending_credentials.push(PendingCredential {
                    key: cred.key.to_string(),
                    ready_at_h,
                });
            } else {
                let before = p.career.endorsements();
                p.career.purchased_endorsements.push(cred.key.to_string());
                announcements.push(cred.announcement_in(words).to_string());
                let after = p.career.endorsements();
                if after.contains("tank")
                    && after.contains("hazmat")
                    && !(before.contains("tank") && before.contains("hazmat"))
                {
                    announcements.push(
                        ff_core::models::career::x_combination_announcement(words).to_string(),
                    );
                }
            }
            crate::states::city::held_load::refresh_offers(p);
            p.money()
        };
        ctx.save_profile();
        let free = cred.course_cost <= 0.0;
        let gate_label = cred.gate_label_in(words);
        ctx.audio.play(if free { "ui/notify" } else { "ui/cash" });
        let mut complete = if free {
            format!(
                "Course complete, and you earned the {gate_label}. Matching freight is unlocked."
            )
        } else if cred.wait_days > 0.0 {
            cred.booked_with_wait_in(words, money)
        } else {
            cred.course_complete_line(words, money)
        };
        if let Some(cue) = course_fatigue_cue(profile(ctx).fatigue) {
            complete.push(' ');
            complete.push_str(cue);
        }
        ctx.say(&complete);
        for line in announcements {
            ctx.say_with(line, crate::app::Say::queued());
        }
        ctx.award_achievement("self_paid_course");
        self.refresh(ctx, true);
    }
}

/// The warning a course ends with when it leaves the driver drowsy or worse,
/// on the same thresholds the road's yawn and rumble-strip cues use. It has
/// no speech category of its own: it is appended to the course completion
/// line, so it is heard wherever that line is.
pub fn course_fatigue_cue(fatigue: f64) -> Option<&'static str> {
    match Alertness::from_fatigue(fatigue) {
        Alertness::Severe => {
            Some("You're dangerously drowsy after the course. Sleep before you drive.")
        }
        Alertness::Drowsy => Some("You're drowsy after the course. Sleep before you drive."),
        Alertness::Rested | Alertness::Worn => None,
    }
}

impl Menu for EndorsementCourseState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn announce_entry(&mut self, ctx: &mut GameContext) {
        let money = profile(ctx).money();
        let current = self.current_text(ctx);
        ctx.say(&format!(
            "Licenses and training. You have {} dollars. {current}",
            fmt_grouped(money, 0)
        ));
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let p = profile(ctx);
        let career = &p.career;
        let earned = career.endorsements();
        let now_h = p.game_hours;
        let words = p.home_words();
        let mut items: Vec<MenuItem<Self>> = Vec::new();
        for cred in CREDENTIALS {
            let key: &'static str = cred.key;
            if earned.contains(key) {
                let unlocks = cred.unlocks_in(words);
                let how = if career.purchased_endorsements.iter().any(|k| k == key) {
                    "self-paid course"
                } else {
                    "carrier-sponsored"
                };
                items.push(
                    MenuItem::new(
                        format!(
                            "{}: earned, {how}",
                            py_capitalize(cred.gate_label_in(words))
                        ),
                        move |_s: &mut Self, ctx| {
                            let cred = credential(key).expect("a ladder credential key");
                            let words = profile(ctx).home_words();
                            ctx.say(&cred.already_held_line(words))
                        },
                    )
                    .help(format!("Already on your license. It unlocks {unlocks}.")),
                );
                continue;
            }
            if let Some(pending) = career.pending_credentials.iter().find(|pc| pc.key == key) {
                let days = ((pending.ready_at_h - now_h) / HOURS_PER_DAY)
                    .ceil()
                    .max(0.0) as i64;
                let help = if words.is_canadian() {
                    let unlocks = cred.unlocks_in(words);
                    format!(
                        "Course done, paperwork filed. The credential activates when it comes \
                         through, and unlocks {unlocks}."
                    )
                } else {
                    format!(
                        "Course done, paperwork filed. The credential activates when the \
                         check clears, and unlocks {}.",
                        cred.unlocks
                    )
                };
                items.push(
                    MenuItem::new(
                        cred.pending_row_in(words, days),
                        move |_s: &mut Self, ctx| {
                            let cred = credential(key).expect("a ladder credential key");
                            let words = profile(ctx).home_words();
                            ctx.say(&cred.pending_select_in(words))
                        },
                    )
                    .help(help),
                );
                continue;
            }
            if !course_offered_to(cred, p.base_country()) {
                continue;
            }
            items.push(
                MenuItem::new(
                    format!(
                        "{} course: {}",
                        py_capitalize(cred.gate_label_in(words)),
                        course_offer_text(cred, words)
                    ),
                    move |s: &mut Self, ctx| s.buy(ctx, key),
                )
                .help(course_help_text(cred, words))
                .touch_help(Label::dynamic(move |_s: &Self, ctx| {
                    course_touch_line(ctx, course_touch_help_text(cred, words))
                })),
            );
        }
        items.push(
            MenuItem::new("Back", |s: &mut Self, ctx| s.go_back(ctx))
                .help("Return to the terminal menu."),
        );
        items
    }
}

impl_state_for_menu!(EndorsementCourseState);

/// A course's touch help, its booking gesture following the menu layout.
fn course_touch_line(ctx: &GameContext, text: String) -> String {
    let Some(choose) = ctx
        .bindings
        .menu_moved(MenuCommand::Choose, TouchForm::Opening)
    else {
        return text;
    };
    match text.strip_suffix(" Double tap books it.") {
        Some(rest) => format!("{rest} {choose} books it."),
        None => text,
    }
}
