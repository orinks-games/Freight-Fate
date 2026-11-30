//! Ferry sailings from the terminal: an owner-operator with no load boards
//! with the truck and the career resumes at the far port after the crossing.
//! The passage itself is `ff_core::sim::ferry`.

use ff_core::data::ferries::{ferries, FerryData, FerryRoute};
use ff_core::models::solvency::money_text;
use ff_core::pyfmt::fmt_grouped;
use ff_core::sim::ferry::{
    apply_passage, day_and_time_text, fare_for, next_sailing, port_zone, span_text,
    truck_length_ft, FerryEvent, FerryMenuEvent, FerryMenuPage, FerryPassage, PassageOutcome,
    Sailing,
};
use ff_core::sim::hos::{self, clock_text};
use ff_core::sim::timezones::to_local;

use crate::app::GameContext;
use crate::impl_state_for_menu;
use crate::meaningful_play::MeaningfulPlayReason;
use crate::states::base::{default_announce_entry, Menu, MenuCore, MenuItem};
use crate::states::city::{dispatch_calendar_hours, profile, profile_mut, CityMenuState};
use crate::states::driving_updates::fatigue::hours_rules_line;

/// The terminal row's help.
pub fn ferry_row_help(ctx: &GameContext) -> String {
    let town = ctx.world.spoken_city(&profile(ctx).current_city, None);
    format!("Sailings from {town} and the fare for your truck.")
}

/// Whether the terminal shows the row: the city has a ferry port that
/// sails somewhere. The caller decides who may board.
pub fn has_sailings(ctx: &GameContext) -> bool {
    ferries().is_some_and(|data| !data.routes_from(&profile(ctx).current_city).is_empty())
}

/// One route as the menu shows it.
#[derive(Clone)]
struct Offer {
    to_code: String,
    to_city: String,
    sailing: Sailing,
    fare: f64,
}

pub struct FerrySailingsState {
    menu: MenuCore<Self>,
    page: FerryMenuPage,
    offers: Vec<Offer>,
}

fn calendar_shift(ctx: &mut GameContext) -> f64 {
    let game = profile(ctx).game_hours;
    dispatch_calendar_hours(ctx) - game
}

fn route_offer(
    ctx: &GameContext,
    data: &FerryData,
    route: &FerryRoute,
    shift: f64,
) -> Option<Offer> {
    let p = profile(ctx);
    let zone = port_zone(ctx.world, data, &route.from);
    let sailing = next_sailing(route, zone, p.game_hours, shift)?;
    let length = truck_length_ft(data, &p.active_truck_key(), None);
    let fare = fare_for(route, length)?;
    Some(Offer {
        to_code: route.to.clone(),
        to_city: data.port(&route.to)?.city.clone(),
        sailing,
        fare,
    })
}

/// Every route from the city the driver is in, nearest sailing first.
fn offers(ctx: &mut GameContext) -> Vec<Offer> {
    let Some(data) = ferries() else {
        return Vec::new();
    };
    let shift = calendar_shift(ctx);
    let here = profile(ctx).current_city.clone();
    let mut out: Vec<Offer> = data
        .routes_from(&here)
        .into_iter()
        .filter_map(|route| route_offer(ctx, data, route, shift))
        .collect();
    out.sort_by(|a, b| {
        a.sailing
            .departs_h
            .partial_cmp(&b.sailing.departs_h)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out
}

/// The spoken sail and arrive moments for a sailing.
fn sail_and_arrive(ctx: &mut GameContext, sailing: &Sailing) -> (String, String) {
    let Some(data) = ferries() else {
        return (String::new(), String::new());
    };
    let shift = calendar_shift(ctx);
    let now = profile(ctx).game_hours + shift;
    let from_zone = port_zone(ctx.world, data, &sailing.from);
    let to_zone = port_zone(ctx.world, data, &sailing.to);
    (
        day_and_time_text(sailing.departs_h + shift, now, from_zone),
        day_and_time_text(sailing.arrives_h + shift, now, to_zone),
    )
}

impl FerrySailingsState {
    pub fn new(ctx: &mut GameContext) -> Self {
        let town = ctx.world.spoken_city(&profile(ctx).current_city, None);
        FerrySailingsState {
            menu: MenuCore::new(&format!("Ferry sailings from {town}")).with_intro_help(
                "You and the truck ride the ferry and arrive at the far port. The wait and the \
                 crossing are off duty. Escape returns to the terminal.",
            ),
            page: FerryMenuPage::Sailings,
            offers: offers(ctx),
        }
    }

    fn offer(&self, code: &str) -> Option<&Offer> {
        self.offers.iter().find(|o| o.to_code == code)
    }

    fn transition(&mut self, ctx: &mut GameContext, event: FerryMenuEvent) {
        let Some(page) = self.page.next(event) else {
            return;
        };
        self.menu.title = match &page {
            FerryMenuPage::Sailings => {
                let town = ctx.world.spoken_city(&profile(ctx).current_city, None);
                format!("Ferry sailings from {town}")
            }
            FerryMenuPage::Confirm(code) => {
                let city = self
                    .offer(code)
                    .map(|o| ctx.world.spoken_city(&o.to_city, Some(true)))
                    .unwrap_or_default();
                format!("Ferry to {city}")
            }
        };
        self.page = page;
        self.refresh(ctx, false);
        self.announce_entry(ctx);
    }

    fn board(&mut self, ctx: &mut GameContext) {
        let FerryMenuPage::Confirm(code) = &self.page else {
            return;
        };
        let Some(offer) = self.offer(code).cloned() else {
            return;
        };
        if let Some(line) = crate::states::city::cdl_drive_refusal(ctx) {
            ctx.audio.play("ui/error");
            ctx.say(&line);
            return;
        }
        let cash = profile(ctx).money();
        if cash < offer.fare {
            ctx.audio.play("ui/error");
            ctx.say(&format!(
                "The fare is {}. You have {}.",
                money_text(offer.fare),
                money_text(cash)
            ));
            return;
        }
        let Some(data) = ferries() else {
            return;
        };
        // The whole passage in one confirm: booked, checked in now, sails,
        // docks. Nothing is saved until the career is across.
        let now = profile(ctx).game_hours;
        let landed = FerryPassage::None
            .next(FerryEvent::Book(offer.sailing.clone()))
            .and_then(|s| s.next(FerryEvent::ReachDock(now)))
            .and_then(|s| s.next(FerryEvent::Sail))
            .and_then(|s| s.next(FerryEvent::Dock));
        let Some(FerryPassage::Landed(sailing)) = landed else {
            // The sailing's check-in closed while the menu was open.
            self.offers = offers(ctx);
            self.transition(ctx, FerryMenuEvent::Back);
            return;
        };
        let mode = ctx.settings.hos_mode.clone();
        // The docking time on the calendar the sailing was read on: a
        // calendar that follows the real date does not move with the jump.
        let docked_cal = sailing.arrives_h + calendar_shift(ctx);
        let world = ctx.world;
        let Some(outcome) = apply_passage(profile_mut(ctx), world, data, &sailing, offer.fare)
        else {
            return;
        };
        ctx.mark_meaningful_play(MeaningfulPlayReason::DriveStarted);
        ctx.save_profile();
        ctx.audio.play("ui/notify");
        let line = arrival_line(ctx, &outcome, docked_cal, &mode);
        ctx.pop_state_with(true, false);
        ctx.say(&line);
        ctx.replace_state(CityMenuState::new(ctx, true));
    }
}

/// `Docked in {city}, {state}. {day}, {time}. {span} off duty.`, then the
/// cycle line, the time zone and the hours rules when they changed.
fn arrival_line(
    ctx: &mut GameContext,
    outcome: &PassageOutcome,
    docked_cal: f64,
    mode: &str,
) -> String {
    let world = ctx.world;
    let city = world.spoken_city(&outcome.to_city, Some(true));
    let zone = crate::states::city::city_local_zone(ctx);
    let date = ff_core::sim::ferry::local_date_2026(docked_cal, zone);
    let weekday = ff_core::sim::season::WEEKDAY_NAMES
        [chrono::Datelike::weekday(&date).num_days_from_monday() as usize];
    let time = clock_text(to_local(docked_cal, zone));
    let mut line = format!(
        "Docked in {city}. {weekday}, {time}. {} off duty.",
        span_text(outcome.span_min)
    );
    if outcome.cycle_restarted {
        line.push_str(" Cycle clock reset.");
    }
    if let Some(zone) = outcome.zone_changed {
        line.push_str(&format!(" {}.", zone.name));
    }
    if let Some(rules) = outcome.rules_changed {
        if !hos::HOS_NON_ENFORCED_MODES.contains(&mode) {
            line.push(' ');
            line.push_str(hours_rules_line(rules));
        }
    }
    line
}

impl Menu for FerrySailingsState {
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
        default_announce_entry(self, ctx);
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        if let FerryMenuPage::Confirm(code) = &self.page {
            let Some(offer) = self.offer(code).cloned() else {
                return vec![MenuItem::new("Back", |s: &mut Self, ctx| s.go_back(ctx))];
            };
            let (sails, arrives) = sail_and_arrive(ctx, &offer.sailing);
            return vec![
                MenuItem::new(
                    format!("Board for {} dollars", fmt_grouped(offer.fare, 0)),
                    |s: &mut Self, ctx| s.board(ctx),
                )
                .help(format!("Sails {sails}. You arrive {arrives}.")),
                MenuItem::new("Back", |s: &mut Self, ctx| s.go_back(ctx)),
            ];
        }
        let operator = ferries().map(|d| d.operator.clone()).unwrap_or_default();
        let mut items: Vec<MenuItem<Self>> = Vec::new();
        for offer in self.offers.clone() {
            let (sails, arrives) = sail_and_arrive(ctx, &offer.sailing);
            let city = ctx.world.spoken_city(&offer.to_city, Some(true));
            let label = format!(
                "{city}: sails {sails}, arrives {arrives}, {} dollars",
                fmt_grouped(offer.fare, 0)
            );
            let help = format!(
                "{operator}. {} aboard.",
                span_text(offer.sailing.crossing_minutes())
            );
            let code = offer.to_code.clone();
            items.push(
                MenuItem::new(label, move |s: &mut Self, ctx| {
                    s.transition(ctx, FerryMenuEvent::Review(code.clone()));
                })
                .help(help),
            );
        }
        items.push(MenuItem::new("Back to terminal", |s: &mut Self, ctx| {
            s.go_back(ctx)
        }));
        items
    }

    fn go_back(&mut self, ctx: &mut GameContext) {
        ctx.audio.play("ui/menu_back");
        if matches!(self.page, FerryMenuPage::Sailings) {
            ctx.pop_state();
        } else {
            self.transition(ctx, FerryMenuEvent::Back);
        }
    }
}

impl_state_for_menu!(FerrySailingsState);
