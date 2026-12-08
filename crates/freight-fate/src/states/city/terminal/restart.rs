//! The terminal's cycle restart rows: free at home or the carrier's home
//! terminal, and either a paid motel room or a free lot rest when away on
//! the road.

use ff_core::models::home_base;
use ff_core::pyfmt::fmt_grouped;
use ff_core::sim::hos::{RestartOffer, RestartPlace};

use super::*;

/// Parked at the carrier's home terminal (or own-authority home), where a
/// terminal sleep earns its home badge.
pub(super) fn at_home_terminal(ctx: &GameContext) -> bool {
    let p = profile(ctx);
    !p.is_unassigned_company_driver()
        && home_base::is_at_home_terminal(
            ctx.world,
            &p.current_city,
            &p.home_terminal_city,
            &p.home_city,
            &p.business_status,
        )
}

fn at_home_for_restart(ctx: &GameContext) -> bool {
    let p = profile(ctx);
    p.carrier_home_time() != CarrierHomeTime::Working
        || home_base::is_at_home_for_restart(
            ctx.world,
            &p.current_city,
            &p.home_city,
            &p.home_terminal_city,
        )
}

impl CityMenuState {
    /// The restart rows while one is on offer (`HosClock::restart_offer`):
    /// a free terminal restart when at home or the home terminal, or a paid
    /// motel restart plus a free lot fallback when away on the road.
    pub(super) fn restart_items(ctx: &GameContext) -> Vec<MenuItem<Self>> {
        let offer = profile(ctx).hos.restart_offer(&ctx.settings.hos_mode);
        if offer == RestartOffer::None {
            return Vec::new();
        }
        let places: &[RestartPlace] = if at_home_for_restart(ctx) {
            &[RestartPlace::Terminal]
        } else {
            &[RestartPlace::Motel, RestartPlace::Lot]
        };
        places
            .iter()
            .filter_map(|&place| {
                let label = offer.menu_label(place)?;
                let help = offer.help(place)?;
                Some(
                    MenuItem::new(label, move |s: &mut Self, ctx| {
                        s.take_restart_at(ctx, place)
                    })
                    .help(help),
                )
            })
            .collect()
    }

    /// Rest until the restart is complete using the default restart place
    /// for the current city (terminal at home, motel away from home).
    pub fn take_restart(&mut self, ctx: &mut GameContext) {
        let place = if at_home_for_restart(ctx) {
            RestartPlace::Terminal
        } else {
            RestartPlace::Motel
        };
        self.take_restart_at(ctx, place);
    }

    /// Rest until the restart is complete at `place`: no confirmation, since
    /// there is no load and no deadline, and the label says what happens.
    pub fn take_restart_at(&mut self, ctx: &mut GameContext, place: RestartPlace) {
        let offer = profile(ctx).hos.restart_offer(&ctx.settings.hos_mode);
        if offer == RestartOffer::None {
            return;
        }
        let motel_cost = offer.motel_cost();
        if place == RestartPlace::Motel && profile(ctx).money() < motel_cost {
            ctx.audio.play("ui/error");
            ctx.say("Not enough money for a motel room.");
            return;
        }
        let was_blocked = profile(ctx).hos.personal_travel.blocks_dispatch();
        self.confirm_sleep_rested = false;
        let row = self.restart_row_index(ctx, offer, place);
        let (before_fatigue, start, end) = {
            let p = profile_mut(ctx);
            if place == RestartPlace::Motel {
                p.spend(motel_cost);
            }
            let before_fatigue = p.fatigue;
            let start = p.game_hours;
            p.game_hours += offer.minutes() / 60.0;
            (before_fatigue, start, p.game_hours)
        };
        let at_home = profile(ctx).carrier_home_time() != CarrierHomeTime::Working;
        let duty_status = if at_home {
            "off_duty"
        } else {
            place.duty_status()
        };
        record_city_duty(ctx, duty_status, start, end, "cycle restart");
        {
            let p = profile_mut(ctx);
            let minutes = p.hos.finish_restart(duty_status);
            p.fatigue = if place == RestartPlace::Lot {
                hos::rest_poor_sleep(p.fatigue, minutes)
            } else {
                hos::rest_sleep(p.fatigue, minutes)
            };
            let day = p.market_day();
            p.market.advance_to(day);
        }
        ctx.save_profile();
        ctx.audio.play("ui/notify");
        let zone = local_zone(ctx);
        let hour = to_local(profile(ctx).game_hours, zone).rem_euclid(24.0);
        let rested_line = offer.rested_line(&clock_text(hour), time_of_day(hour));
        let board_note = if was_blocked && !at_home {
            " Dispatch board open."
        } else {
            ""
        };
        match place {
            RestartPlace::Motel => {
                ctx.say(&format!(
                    "Motel, {} dollars. {rested_line}{board_note}",
                    fmt_grouped(motel_cost, 0),
                ));
            }
            RestartPlace::Terminal | RestartPlace::Lot | RestartPlace::Sleeper => {
                ctx.say(&format!("{rested_line}{board_note}"));
            }
        }
        if Alertness::from_fatigue(before_fatigue) < Alertness::Severe {
            ctx.award_achievement("sleep_before_exhaustion");
        }
        ctx.award_restart_badges(place == RestartPlace::Terminal && at_home_for_restart(ctx));
        self.refresh(ctx, true);
        // The restart rows are gone, and the row that slid under the focus is
        // one the driver never chose. Focus the sleep row above them, which
        // asks before it sleeps a rested driver.
        if let Some(sleep_row) = self
            .menu
            .items
            .iter()
            .position(|item| item.text(self, ctx) == "Sleep 10 hours")
        {
            self.menu.index = sleep_row;
        } else if let Some(row) = row {
            self.menu.index = row.saturating_sub(1);
        }
    }

    /// Where the restart row sits in the menu as it stands.
    fn restart_row_index(
        &self,
        ctx: &GameContext,
        offer: RestartOffer,
        place: RestartPlace,
    ) -> Option<usize> {
        let label = offer.menu_label(place)?;
        self.menu
            .items
            .iter()
            .position(|item| item.text(self, ctx) == label)
    }
}
