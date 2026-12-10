//! Ferry sailings from the terminal: an owner-operator with no load boards
//! with the truck and the career resumes at the far port after the crossing.
//! The passage itself is `ff_core::sim::ferry`.

use ff_core::data::ferries::{ferries, Currency, FerryData, FerryRoute};
use ff_core::models::business::is_owner_operator;
use ff_core::models::jobs::Job;
use ff_core::models::solvency::money_text;
use ff_core::pyfmt::fmt_grouped;
use ff_core::sim::ferry::{
    apply_passage, apply_passage_paid_by, day_and_time_text, fare_for, next_sailing, port_zone,
    sailing_duty, span_text, truck_length_ft, FarePayer, FerryClock, FerryEvent, FerryMenuEvent,
    FerryMenuPage, FerryPassage, PassageDuty, PassageOutcome, Sailing,
};
use ff_core::sim::hos::{self, clock_text};
use ff_core::sim::timezones::to_local;

use crate::app::GameContext;
use crate::impl_state_for_menu;
use crate::states::base::{default_announce_entry, Menu, MenuCore, MenuItem};
use crate::states::city::{
    dispatch_board_jobs, dispatch_calendar_hours, profile, profile_mut, relay_seed, CityMenuState,
};
use crate::states::driving_updates::fatigue::hours_rules_line;
use ff_core::models::business::INDEPENDENT_AUTHORITY;
use ff_core::models::jobs::relay::{may_board_on_debt, RelayRequest};

/// The terminal row's help.
pub fn ferry_row_help(ctx: &GameContext) -> String {
    let town = ctx.world.spoken_city(&profile(ctx).current_city, None);
    format!("Sailings from {town} and the fare for your truck.")
}

/// Ruling 3: an owner-operator whose board holds no load they can take and
/// whose bobtail row has no town may board for `to_code` on what they owe,
/// when the far town's board has a load for them.
fn boards_on_debt(ctx: &mut GameContext, to_code: &str) -> bool {
    let Some(data) = ferries() else {
        return false;
    };
    let (jobs, _) = dispatch_board_jobs(ctx);
    let world = ctx.world;
    let p = profile(ctx);
    let towns =
        ff_core::models::jobs::reachable_cities_with(world, &p.current_city, p.lane_authority())
            .len();
    let endorsements: Vec<&str> = p.career.endorsements().into_iter().collect();
    let request = RelayRequest {
        here: &p.current_city,
        endorsements: &endorsements,
        level: p.career.level(),
        market: Some(&p.market),
        carrier_key: Some(&p.carrier_key),
        direct_freight: p.business_status == INDEPENDENT_AUTHORITY,
        seed: relay_seed(p),
        lane_authority: Some(p.lane_authority()),
    };
    may_board_on_debt(world, &request, data, &jobs, towns, to_code)
}

/// Whether the driver's city is in Alaska.
pub fn in_alaska(ctx: &GameContext) -> bool {
    ctx.world
        .city(&profile(ctx).current_city)
        .is_ok_and(|city| hos::HosRules::for_jurisdiction(&city.state) == hos::HosRules::Alaska)
}

/// Whether no road reaches the town the driver is in (Juneau, Ketchikan):
/// rows that drive out of town have nothing behind them there.
pub fn no_road_here(ctx: &GameContext) -> bool {
    ferries().is_some_and(|data| data.ferry_only(ctx.world, &profile(ctx).current_city))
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
    /// What the career pays, US dollars.
    fare: f64,
    /// The operator's own price, whole dollars, when it is in Canadian
    /// dollars: the terminal speaks it, as a Canadian toll booth does.
    fare_cad: Option<f64>,
    /// The operator, as spoken.
    operator: String,
}

pub struct FerrySailingsState {
    menu: MenuCore<Self>,
    page: FerryMenuPage,
    offers: Vec<Offer>,
}

/// The calendar the player hears, as the timetable reads it: the dispatch
/// calendar, and the real date when live weather drives it.
pub(crate) fn ferry_clock(ctx: &mut GameContext) -> FerryClock {
    let game = profile(ctx).game_hours;
    let live = ctx.real_weather_provider().is_some() && ctx.settings.live_weather_controls_calendar;
    FerryClock {
        shift_h: dispatch_calendar_hours(ctx) - game,
        live_now: live.then(|| chrono::Local::now().naive_local()),
    }
}

fn route_offer(
    ctx: &GameContext,
    data: &FerryData,
    route: &FerryRoute,
    clock: FerryClock,
) -> Option<Offer> {
    let p = profile(ctx);
    let zone = port_zone(ctx.world, data, &route.from);
    let length = truck_length_ft(data, &p.active_truck_key(), false);
    let sailing = next_sailing(route, zone, p.game_hours, clock, length)?;
    let fare = fare_for(route, length)?;
    let fare_cad = (route.currency == Currency::Cad)
        .then(|| route.fare_local(length).map(f64::round))
        .flatten();
    Some(Offer {
        to_code: route.to.clone(),
        to_city: data.port(&route.to)?.city.clone(),
        sailing,
        fare,
        fare_cad,
        operator: data.operator_of(route).operator.clone(),
    })
}

/// Every route from the city the driver is in, nearest sailing first.
fn offers(ctx: &mut GameContext) -> Vec<Offer> {
    let Some(data) = ferries() else {
        return Vec::new();
    };
    let clock = ferry_clock(ctx);
    let here = profile(ctx).current_city.clone();
    let mut out: Vec<Offer> = data
        .routes_from(&here)
        .into_iter()
        .filter_map(|route| route_offer(ctx, data, route, clock))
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
    let now = profile(ctx).game_hours;
    sail_and_arrive_at(ctx, sailing, now)
}

/// [`sail_and_arrive`] from a career hour other than the parked clock: a
/// drive's own moment, the career clock plus the drive so far.
pub(crate) fn sail_and_arrive_at(
    ctx: &mut GameContext,
    sailing: &Sailing,
    now_h: f64,
) -> (String, String) {
    let Some(data) = ferries() else {
        return (String::new(), String::new());
    };
    let clock = ferry_clock(ctx);
    let now = now_h + clock.shift_h;
    let from_zone = port_zone(ctx.world, data, &sailing.from);
    let to_zone = port_zone(ctx.world, data, &sailing.to);
    (
        day_and_time_text(clock, sailing.departs_h + clock.shift_h, now, from_zone),
        day_and_time_text(clock, sailing.arrives_h + clock.shift_h, now, to_zone),
    )
}

impl FerrySailingsState {
    pub fn new(ctx: &mut GameContext) -> Self {
        let town = ctx.world.spoken_city(&profile(ctx).current_city, None);
        FerrySailingsState {
            menu: MenuCore::new(&format!("Ferry sailings from {town}")),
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
        if cash < offer.fare && !boards_on_debt(ctx, &offer.to_code) {
            ctx.audio.play("ui/error");
            let line = match offer.fare_cad {
                Some(cad) => format!(
                    "The fare is {} Canadian dollars, or {}. You have {}.",
                    fmt_grouped(cad, 0),
                    money_text(offer.fare),
                    money_text(cash)
                ),
                None => format!(
                    "The fare is {}. You have {}.",
                    money_text(offer.fare),
                    money_text(cash)
                ),
            };
            ctx.say(&line);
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
        let clock = ferry_clock(ctx);
        let docked_cal = sailing.arrives_h + clock.shift_h;
        let world = ctx.world;
        let Some(outcome) = apply_passage(profile_mut(ctx), world, data, &sailing, offer.fare)
        else {
            return;
        };
        // No meaningful-play reason names a passage, and none is marked
        // here: the save that follows records the changed career as
        // `ChangedSave`, as every changed save does.
        ctx.save_profile();
        ctx.audio.play("ui/notify");
        let line = arrival_line(ctx, &outcome, clock, docked_cal, &mode);
        ctx.pop_state_with(true, false);
        ctx.say(&line);
        ctx.replace_state(CityMenuState::new(ctx, true));
    }
}

/// `Docked in {city}, {state}. {day}, {time}. {span} off duty.`, then the
/// cycle line, the time zone and the hours rules when they changed.
pub(crate) fn arrival_line(
    ctx: &mut GameContext,
    outcome: &PassageOutcome,
    clock: FerryClock,
    docked_cal: f64,
    mode: &str,
) -> String {
    let world = ctx.world;
    let city = world.spoken_city(&outcome.to_city, Some(true));
    // The far port's zone: under a load the career is still on the road,
    // so the city it is parked in is not where the ship docked.
    let zone = world
        .city(&outcome.to_city)
        .map(|city| ff_core::sim::timezones::city_zone(city))
        .unwrap_or_else(|_| crate::states::city::city_local_zone(ctx));
    // The day as the rest of the game names it: the same clock the
    // sailing was read on, so it agrees with the confirm page.
    let weekday = ff_core::sim::ferry::day_text(clock, docked_cal, docked_cal, zone);
    let time = clock_text(to_local(docked_cal, zone));
    let full_rules = hos::says_on_duty(&ctx.settings.hos_mode);
    let mut line = match outcome.duty {
        PassageDuty::OffDuty if full_rules => format!(
            "Docked in {city}. {weekday}, {time}. {} off duty.",
            span_text(outcome.span_min)
        ),
        PassageDuty::OffDuty => format!(
            "Docked in {city}. {weekday}, {time}. {} of rest.",
            span_text(outcome.span_min)
        ),
        PassageDuty::SleeperBerth => format!(
            "Docked in {city}. {weekday}, {time}. {} in the sleeper berth.",
            span_text(outcome.span_min)
        ),
    };
    if outcome.cycle_restarted && full_rules {
        line.push_str(" Weekly hours reset.");
    }
    if let Some(zone) = outcome.zone_changed {
        line.push_str(&format!(" {}.", zone.name));
    }
    if let Some(rules) = outcome.rules_changed {
        if !hos::HOS_NON_ENFORCED_MODES.contains(&mode) {
            line.push(' ');
            line.push_str(hours_rules_line(rules, &ctx.settings.hos_mode));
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
            // Now to docking: the span the docking line then says.
            let span = (offer.sailing.arrives_h - profile(ctx).game_hours) * 60.0;
            let cash = profile(ctx).money();
            let owed = if cash < offer.fare && boards_on_debt(ctx, &offer.to_code) {
                if cash > 0.0 {
                    format!(
                        " You have {} dollars. The rest of the fare goes on what you owe.",
                        fmt_grouped(cash.floor(), 0)
                    )
                } else {
                    " The fare goes on what you owe.".to_string()
                }
            } else {
                String::new()
            };
            let board_label = match offer.fare_cad {
                Some(cad) => format!("Board for {} Canadian dollars", fmt_grouped(cad, 0)),
                None => format!("Board for {} dollars", fmt_grouped(offer.fare, 0)),
            };
            return vec![
                MenuItem::new(board_label, |s: &mut Self, ctx| s.board(ctx)).help(
                    match duty_of(ctx, &offer.sailing) {
                        PassageDuty::OffDuty if hos::says_on_duty(&ctx.settings.hos_mode) => {
                            format!(
                                "Sails {sails}. You arrive {arrives}. {} off duty.{owed}",
                                span_text(span)
                            )
                        }
                        PassageDuty::OffDuty => format!(
                            "Sails {sails}. You arrive {arrives}. {} of rest.{owed}",
                            span_text(span)
                        ),
                        PassageDuty::SleeperBerth => format!(
                            "Sails {sails}. You arrive {arrives}. {} in the sleeper berth.{owed}",
                            span_text(span)
                        ),
                    },
                ),
                MenuItem::new("Back", |s: &mut Self, ctx| s.go_back(ctx)),
            ];
        }
        let mut items: Vec<MenuItem<Self>> = Vec::new();
        for offer in self.offers.clone() {
            let (sails, arrives) = sail_and_arrive(ctx, &offer.sailing);
            let city = ctx.world.spoken_city(&offer.to_city, Some(true));
            let label = match offer.fare_cad {
                Some(cad) => format!(
                    "{city}: sails {sails}, arrives {arrives}, {} Canadian dollars",
                    fmt_grouped(cad, 0)
                ),
                None => format!(
                    "{city}: sails {sails}, arrives {arrives}, {} dollars",
                    fmt_grouped(offer.fare, 0)
                ),
            };
            let help = format!(
                "{}. {} aboard.",
                offer.operator,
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

// -- a load that rides the ferry -----------------------------------------------------

/// The port town a ferry load sails from, as the board line names it.
pub(crate) fn load_port_town(ctx: &GameContext, job: &Job) -> Option<String> {
    let ferry = job.ferry.as_ref().filter(|_| job.ferry_ahead())?;
    Some(ctx.world.spoken_city(&ferry.depart_city, None))
}

/// The job detail's booking line, with the fare for a driver who pays it.
pub(crate) fn load_booking_line(ctx: &mut GameContext, job: &Job) -> Option<String> {
    let ferry = job.ferry.as_ref().filter(|_| job.ferry_ahead())?;
    let sailing = ferry.sailing()?.clone();
    let data = ferries()?;
    let clock = ferry_clock(ctx);
    let now = profile(ctx).game_hours + clock.shift_h;
    let zone = port_zone(ctx.world, data, &sailing.from);
    let sails = day_and_time_text(clock, sailing.departs_h + clock.shift_h, now, zone);
    let check_in = clock_text(to_local(sailing.check_in_by_h + clock.shift_h, zone));
    let town = ctx.world.spoken_city(&ferry.depart_city, None);
    let mut line =
        format!("Booked on the ferry from {town}: sails {sails}, check in by {check_in}.");
    if is_owner_operator(&profile(ctx).business_status) {
        line.push_str(&format!(
            " The fare, {} dollars, comes out of this load's pay.",
            fmt_grouped(ferry.fare_usd, 0)
        ));
    }
    Some(line)
}

/// Where dispatch sends a ferry load, said where the route is said:
/// `Dispatch routed you to {city} by the ferry from {port town}.`
pub(crate) fn ferry_route_lead(ctx: &GameContext, job: &Job) -> Option<String> {
    let ferry = job.ferry.as_ref()?;
    let receiver = ctx.world.spoken_city(job.receiver_city(), Some(true));
    let town = ctx.world.spoken_city(&ferry.depart_city, None);
    Some(format!(
        "Dispatch routed you to {receiver} by the ferry from {town}. "
    ))
}

/// How a sailing's passage is logged, by the rules where it boards.
pub(crate) fn duty_of(ctx: &GameContext, sailing: &Sailing) -> PassageDuty {
    ferries()
        .map(|data| sailing_duty(ctx.world, data, sailing))
        .unwrap_or(PassageDuty::OffDuty)
}

/// The help on a reposition by ferry: who pays, the sailing, the arrival
/// and the time off duty.
pub(crate) fn reposition_help(ctx: &mut GameContext, job: &Job) -> Option<String> {
    let sailing = job.ferry.as_ref()?.sailing()?.clone();
    let now = profile(ctx).game_hours;
    let (sails, arrives) = sail_and_arrive_at(ctx, &sailing, now);
    let span = (sailing.arrives_h - now) * 60.0;
    let full_rules = hos::says_on_duty(&ctx.settings.hos_mode);
    Some(match duty_of(ctx, &sailing) {
        PassageDuty::OffDuty if full_rules => format!(
            "Dispatch has no load for you here. The carrier pays your ferry to {}. Sails \
                 {sails}. You arrive {arrives}. {} off duty.",
            job.spoken_destination(),
            span_text(span)
        ),
        PassageDuty::OffDuty => format!(
            "Dispatch has no load for you here. The carrier pays your ferry to {}. Sails \
                 {sails}. You arrive {arrives}. {} of rest.",
            job.spoken_destination(),
            span_text(span)
        ),
        PassageDuty::SleeperBerth => format!(
            "Dispatch has no load for you here. The carrier pays your ferry to {}. Sails \
                 {sails}. You arrive {arrives}. {} in the sleeper berth.",
            job.spoken_destination(),
            span_text(span)
        ),
    })
}

/// Accept a reposition by ferry: board the booked sailing, the carrier
/// paying, and speak the docking line. A sailing gone by since the board
/// was drawn is rebooked on the next one, and the new sailing is said.
/// Returns false when the job stays on the board.
pub(crate) fn board_reposition(ctx: &mut GameContext, job: &mut Job) -> bool {
    let Some(data) = ferries() else {
        return false;
    };
    let clock = ferry_clock(ctx);
    let now = profile(ctx).game_hours;
    let world = ctx.world;
    let Some(ferry) = job.ferry.as_mut() else {
        return false;
    };
    let Some(sailing) = ferry.sailing().cloned() else {
        return false;
    };
    if now > sailing.check_in_by_h + 1e-9 {
        if ferry.rebook_from(world, data, now, clock).is_none() {
            return false;
        }
        let Some(next) = ferry.sailing().cloned() else {
            return false;
        };
        let (sails, _) = sail_and_arrive_at(ctx, &next, now);
        ctx.say(&format!("Sails {sails}."));
        return false;
    }
    let landed = FerryPassage::Booked(sailing.clone())
        .next(FerryEvent::ReachDock(now))
        .and_then(|s| s.next(FerryEvent::Sail))
        .and_then(|s| s.next(FerryEvent::Dock));
    let Some(FerryPassage::Landed(sailing)) = landed else {
        return false;
    };
    ferry.passage = FerryPassage::Landed(sailing.clone());
    let fare = ferry.fare_usd;
    let mode = ctx.settings.hos_mode.clone();
    let docked_cal = sailing.arrives_h + clock.shift_h;
    let Some(outcome) = apply_passage_paid_by(
        profile_mut(ctx),
        world,
        data,
        &sailing,
        fare,
        FarePayer::NotFromCash,
    ) else {
        return false;
    };
    ctx.save_profile();
    ctx.audio.play("ui/notify");
    let line = arrival_line(ctx, &outcome, clock, docked_cal, &mode);
    ctx.say(&line);
    true
}
