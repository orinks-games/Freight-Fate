//! The hub screen while parked at a company terminal or yard
//! (`CityMenuState`).

use ff_core::ambient_bed::BedClaim;
use ff_core::models::business::{display_rank_for, is_owner_operator, COMPANY_DRIVER};
use ff_core::models::career_objectives::career_objective;
use ff_core::models::career_training::{
    is_company_training_profile, training_guidance, TrainingStage,
};
use ff_core::models::carrier_fleet::fleet_assignment_text;
use ff_core::models::carrier_home_time::CarrierHomeTime;
use ff_core::models::economy::{
    cad_per_litre, canada_diesel_usd_per_gal, pay_advance_grant, pay_advance_unavailable_reason,
};
use ff_core::models::enforcement;
use ff_core::models::solvency;
use ff_core::music::{select_menu_music_sequence, MenuMusicProfile};
use ff_core::pyfmt::{fmt_f, fmt_grouped, round_py_n};
use ff_core::sim::alertness::Alertness;
use ff_core::sim::hos::{self, clock_text, time_of_day};
use ff_core::sim::roadside_inspection::walk_around;
use ff_core::sim::timezones::{city_zone, to_local, TimeZone, EASTERN};

use crate::app::{GameContext, Say};
use crate::discord_presence::PresenceState;
use crate::impl_state_for_menu;
use crate::meaningful_play::MeaningfulPlayReason;
use crate::states::base::{Label, Menu, MenuCore, MenuItem, SimpleMenuState};
use crate::states::career_setback::CareerSetbackNoticeState;
use crate::states::career_stats::{fully_rested, CareerStatsState};
use crate::states::city::weather::time_and_weather_lines;
use crate::states::city::{
    base_menu_enter, first_day_guidance_active, first_day_orientation_lines, open_freight_market,
    parked_at, profile, profile_mut, record_city_duty, warm_dispatch_board, ApplyToCarrierState,
    BobtailDestState, BusinessStatusState, EndorsementCourseState, GarageState, PayDebtState,
    TruckShopState, BACKUP_RESULT_WAIT_S, BOBTAIL_RANGE_MI, DRIVING_SCHOOL_ENABLED,
};
use crate::states::driving_core::{town_hand_work_min, WALK_AROUND_MIN};
use crate::states::driving_school::DrivingSchoolState;
use crate::states::logbook::LogbookState;
use crate::states::main_menu::{
    open_career_achievements, MainMenuState, SettingsState, CAREER_ACHIEVEMENTS_HELP,
};

use super::close_out::CloseOutCareerState;
use super::truck_status::TruckStatusState;

mod backup;
mod home_time;
mod restart;

pub(crate) use restart::at_home_terminal;

const BRIEFING_BACK_CUE: &str = "Choose Back or use a two-finger scrub to return to the terminal.";
const TERMINAL_QUIT_CUE: &str =
    "Quit to main menu saves your career and returns you to the title screen.";

/// The hub screen while parked at a company terminal or yard.
pub struct CityMenuState {
    menu: MenuCore<Self>,
    confirm_sleep_rested: bool,
    /// One-shot, set by the paths that speak a line the player must hear in
    /// full just before this state is pushed -- the welcome at career
    /// creation, the line answering "Not now" on the orinks.net offer. Those
    /// lines are spoken first and this state's own announcement queues behind
    /// them instead of cutting them off mid-word. Later re-entries into the
    /// same instance (coming back from the dispatch board, say) interrupt as
    /// usual, so stale speech never delays where-you-are.
    queue_entry_announcement: bool,
    /// A manual save watching for its cloud backup result:
    /// (slot name, attempt token, seconds left to wait), or None.
    backup_watch: Option<(String, i64, f64)>,
    /// One-shot, set when the first-day briefing was spoken just before this
    /// state: the briefing already said where the truck is parked (and, for
    /// an owner-operator, the cash), so the first entry line does not repeat it.
    after_briefing: bool,
    briefing_navigation: BriefingNavigation,
    /// This screen's hold on the gate bed, while it is the holder's.
    ambience: Option<BedClaim>,
    /// The garage has said its home terminal discount on this stay: the
    /// line plays on the first garage visit after arriving, not every one.
    garage_discount_said: bool,
}

/// Where a driver with no carrier is: the city, with no truck parked
/// anywhere.
pub fn no_truck_location_line(city_name: &str, city_state: &str) -> String {
    if city_state.is_empty() {
        format!("You are in {city_name}.")
    } else {
        format!("You are in {city_name}, {city_state}.")
    }
}

#[derive(Default, PartialEq, Eq)]
enum BriefingNavigation {
    #[default]
    Unseen,
    Returning,
    Complete,
}

/// The wall-clock zone of the city the driver is standing in.
pub(crate) fn local_zone(ctx: &GameContext) -> TimeZone {
    ctx.world
        .city(profile(ctx).driver_city())
        .map(|city| city_zone(city))
        .unwrap_or(EASTERN)
}

impl CityMenuState {
    /// `CityMenuState(ctx, queue_entry_announcement=...)`.
    pub fn new(ctx: &GameContext, queue_entry_announcement: bool) -> Self {
        CityMenuState {
            menu: MenuCore::new(&Self::title_for(ctx)),
            confirm_sleep_rested: false,
            queue_entry_announcement,
            backup_watch: None,
            after_briefing: false,
            briefing_navigation: BriefingNavigation::default(),
            ambience: None,
            garage_discount_said: false,
        }
    }

    /// The terminal pushed straight after the new-career briefing.
    pub fn after_briefing(ctx: &GameContext) -> Self {
        CityMenuState {
            after_briefing: true,
            ..Self::new(ctx, true)
        }
    }

    /// The Python `title` property: the terminal's name, or "Terminal"
    /// with no career loaded.
    pub fn title_for(ctx: &GameContext) -> String {
        let Some(p) = ctx.profile.as_ref() else {
            return "Terminal".to_string();
        };
        if p.carrier_home_time() != CarrierHomeTime::Working {
            return format!("Home in {}", ctx.world.spoken_city(p.driver_city(), None));
        }
        if p.is_unassigned_company_driver() {
            // No truck to be parked anywhere: the title is just the city.
            return ctx.world.spoken_city(&p.current_city, None);
        }
        parked_at(ctx).name
    }

    pub fn title(&self) -> &str {
        &self.menu.title
    }

    fn show_first_day_briefing(ctx: &GameContext) -> bool {
        let p = profile(ctx);
        if !first_day_guidance_active(p) {
            return false;
        }
        if !is_company_training_profile(p) {
            return true;
        }
        training_guidance(p).stage == TrainingStage::FirstDispatch
    }

    fn first_day_briefing(&mut self, ctx: &mut GameContext) {
        let lines = first_day_orientation_lines(ctx, "");
        if !crate::device::phone() {
            ctx.push_state(SimpleMenuState::readout("First-day briefing", lines));
            return;
        }
        ctx.push_state(SimpleMenuState::readout_with_back_help(
            "First-day briefing",
            lines,
            BRIEFING_BACK_CUE,
        ));
        if self.briefing_navigation == BriefingNavigation::Unseen {
            self.briefing_navigation = BriefingNavigation::Returning;
            ctx.say_with(BRIEFING_BACK_CUE, Say::queued());
        }
    }

    fn career_plan(&mut self, ctx: &mut GameContext) {
        let lines = career_objective(profile(ctx)).spoken_lines();
        ctx.push_state(SimpleMenuState::readout("Career plan", lines));
    }

    fn truck_dealer(&mut self, ctx: &mut GameContext) {
        ctx.push_state(TruckShopState::new(true));
    }

    /// `_job_board`: open the dispatch board.
    pub fn job_board(&mut self, ctx: &mut GameContext) {
        open_freight_market(ctx);
    }

    /// A carried 1.9 career whose carrier changed shape, with no load in
    /// hand: the terminal offers the one-time carrier choice.
    pub fn carrier_choice_open(ctx: &GameContext) -> bool {
        let p = profile(ctx);
        p.carrier_choice_due()
            && p.active_trip.is_none()
            && super::held_load::held_load(p, ctx.world).is_none()
    }

    fn choose_carrier(&mut self, ctx: &mut GameContext) {
        let state = super::ChooseCarrierState::new(ctx);
        ctx.push_state(state);
    }

    fn choose_carrier_help(ctx: &GameContext) -> String {
        let p = profile(ctx);
        let carrier = p
            .hiring_carrier()
            .map(|c| c.name.clone())
            .unwrap_or_default();
        if p.carrier_still_serves_home() {
            format!("{carrier} changed where it runs. Stay, or pick who you drive for next.")
        } else {
            format!(
                "{carrier} no longer dispatches from {}. Pick who you drive for next.",
                ctx.world.spoken_city(&p.carryover_home(), None)
            )
        }
    }

    /// A company driver with no carrier looks for a seat.
    fn apply_to_carrier(&mut self, ctx: &mut GameContext) {
        let state = ApplyToCarrierState::new(ctx);
        ctx.push_state(state);
    }

    fn bobtail(&mut self, ctx: &mut GameContext) {
        // Driving empty is still driving: the same pulled CDL that stops the
        // board stops a bobtail (ported from 2.0, PR #259).
        if let Some(line) = crate::states::city::cdl_drive_refusal(ctx) {
            ctx.audio.play("ui/error");
            ctx.say(&line);
            return;
        }
        let p = profile(ctx);
        let mut cands = ff_core::models::jobs::reachable_cities_with(
            ctx.world,
            &p.current_city,
            p.lane_authority(),
        );
        cands.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        let mut nearby: Vec<String> = cands
            .iter()
            .filter(|c| c.1 <= BOBTAIL_RANGE_MI)
            .take(8)
            .map(|c| c.0.clone())
            .collect();
        if nearby.is_empty() {
            // never strand a remote start: offer the nearest few
            nearby = cands.iter().take(3).map(|c| c.0.clone()).collect();
        }
        if nearby.is_empty() {
            ctx.audio.play("ui/error");
            ctx.say("No nearby cities are reachable from here.");
            return;
        }
        ctx.push_state(BobtailDestState::new(nearby));
    }

    fn garage_label(ctx: &GameContext) -> String {
        let (region, state_code) = ctx
            .world
            .city(&profile(ctx).current_city)
            .map(|c| (c.region.clone(), c.state_code.clone()))
            .unwrap_or_default();
        let price = ctx.economy.fuel_price_at(&region, &state_code);
        // Each shape is a whole line, so it translates as one: a trailing
        // "{live}" hole beside the price split the line in other languages.
        let live = ctx.economy.live_national_price().is_some();
        let canadian = canada_diesel_usd_per_gal(&state_code).is_some();
        if !ctx.settings.imperial() {
            // The same words as `Settings::diesel_price_text`, spelled out so
            // the currency is part of the line and not of a hole.
            let per_litre = ctx.settings.per_volume(price);
            if canadian {
                let cad = fmt_f(per_litre * enforcement::CAD_PER_USD, 2);
                return if live {
                    format!("Garage: fuel {cad} Canadian dollars a liter, this week's price")
                } else {
                    format!("Garage: fuel {cad} Canadian dollars a liter")
                };
            }
            let usd = fmt_f(per_litre, 2);
            return if live {
                format!("Garage: fuel {usd} dollars a liter, this week's price")
            } else {
                format!("Garage: fuel {usd} dollars a liter")
            };
        }
        let per_gallon = fmt_f(price, 2);
        if canadian {
            let per_litre = fmt_f(cad_per_litre(price), 2);
            return if live {
                format!(
                    "Garage: fuel {per_gallon} per gallon, {per_litre} Canadian dollars a liter, \
                     this week's price"
                )
            } else {
                format!(
                    "Garage: fuel {per_gallon} per gallon, {per_litre} Canadian dollars a liter"
                )
            };
        }
        if live {
            format!("Garage: fuel {per_gallon} per gallon, this week's price")
        } else {
            format!("Garage: fuel {per_gallon} per gallon")
        }
    }

    fn garage(&mut self, ctx: &mut GameContext) {
        let said = self.garage_discount_said;
        self.garage_discount_said |= GarageState::home_discount_applies(ctx);
        ctx.push_state(GarageState::new().with_discount_said(said));
    }

    fn business_status(&mut self, ctx: &mut GameContext) {
        ctx.push_state(BusinessStatusState::new());
    }

    fn pay_debt_label(ctx: &GameContext) -> String {
        let owed = solvency::money_text(solvency::debt_owed(profile(ctx)));
        format!("Pay down what you owe: {owed} owed")
    }

    fn pay_debt(&mut self, ctx: &mut GameContext) {
        ctx.push_state(PayDebtState::new());
    }

    fn driving_school(&mut self, ctx: &mut GameContext) {
        ctx.push_state(DrivingSchoolState::new());
    }

    fn endorsement_courses(&mut self, ctx: &mut GameContext) {
        let words = profile(ctx).home_words();
        ctx.push_state(EndorsementCourseState::new_in(words));
    }

    fn pay_advance_label(ctx: &GameContext) -> String {
        let p = profile(ctx);
        let grant = pay_advance_grant(p.money(), p.pay_advance, p.pay_advance_used_for_load);
        if grant > 0.0 {
            return format!("Request pay advance: {} dollars", fmt_grouped(grant, 0));
        }
        "Request pay advance".to_string()
    }

    /// `_pay_advance_available`.
    pub fn pay_advance_available(ctx: &GameContext) -> bool {
        let p = profile(ctx);
        if p.is_unassigned_company_driver() {
            return false; // an advance comes from a dispatcher, and there is none
        }
        // An advance is only ever offered below ten dollars of cash, so a
        // driver already having a balance collected would be offered one after
        // every single run, forever, borrowing against money that is already
        // spoken for. Dispatch stops offering instead.
        if !solvency::advance_refused_reason(p).is_empty() {
            return false;
        }
        pay_advance_grant(p.money(), p.pay_advance, p.pay_advance_used_for_load) > 0.0
    }

    /// `_request_pay_advance`.
    pub fn request_pay_advance(&mut self, ctx: &mut GameContext) {
        let refused = solvency::advance_refused_reason(profile(ctx));
        if !refused.is_empty() {
            ctx.audio.play("ui/error");
            ctx.say(&refused);
            return;
        }
        let (grant, reason) = {
            let p = profile(ctx);
            (
                pay_advance_grant(p.money(), p.pay_advance, p.pay_advance_used_for_load),
                pay_advance_unavailable_reason(
                    p.money(),
                    p.pay_advance,
                    p.pay_advance_used_for_load,
                ),
            )
        };
        if grant <= 0.0 {
            ctx.audio.play("ui/error");
            ctx.say(&reason);
            return;
        }
        let (money, advance) = {
            let p = profile_mut(ctx);
            p.earn(grant);
            p.pay_advance = round_py_n(p.pay_advance + grant, 2);
            p.pay_advance_used_for_load = true;
            (p.money(), p.pay_advance)
        };
        ctx.save_profile();
        ctx.audio.play("ui/notify");
        ctx.say(&format!(
            "Advance {} dollars on the next load, due at delivery. You have {}, owe {}.",
            fmt_grouped(grant, 0),
            fmt_grouped(money, 0),
            fmt_grouped(advance, 0)
        ));
        self.refresh(ctx, true);
    }

    fn stats(&mut self, ctx: &mut GameContext) {
        ctx.push_state(CareerStatsState::new());
    }

    /// Open the active tractor's reviewable status screen.
    pub fn truck_status(&mut self, ctx: &mut GameContext) {
        ctx.push_state(TruckStatusState::new());
    }

    fn time_weather(&mut self, ctx: &mut GameContext) {
        let lines = time_and_weather_lines(ctx);
        ctx.push_state(SimpleMenuState::readout("Time and weather", lines));
    }

    /// The driver's own pre-trip on the tractor, before a load is hooked:
    /// the same items a Level 1 inspector reads, fifteen minutes on duty.
    fn walk_around(&mut self, ctx: &mut GameContext) {
        let (start, lines) = {
            let p = profile(ctx);
            (
                p.game_hours,
                walk_around(
                    p.tire_wear_pct(),
                    p.brake_wear_pct(),
                    p.truck_damage_pct(),
                    None,
                ),
            )
        };
        let minutes = town_hand_work_min(ctx, WALK_AROUND_MIN);
        let end = {
            let p = profile_mut(ctx);
            p.game_hours += minutes / 60.0;
            p.hos.on_duty(minutes);
            p.game_hours
        };
        record_city_duty(
            ctx,
            "on_duty_not_driving",
            start,
            end,
            "pre-trip walk-around",
        );
        ctx.save_profile();
        let line = if lines.is_empty() {
            "Walk-around clean.".to_string()
        } else {
            format!(
                "Walk-around done, {} minutes. {}",
                ff_core::pyfmt::fmt_f(minutes, 0),
                lines.join(" ")
            )
        };
        ctx.audio.play("ui/notify");
        ctx.say(&line);
    }

    /// `_sleep`: a full night in the terminal bunk room.
    pub fn sleep(&mut self, ctx: &mut GameContext) {
        let at_home = profile(ctx).carrier_home_time() != CarrierHomeTime::Working;
        let was_blocked = profile(ctx).hos.personal_travel.blocks_dispatch();
        if !was_blocked && fully_rested(profile(ctx)) && !self.confirm_sleep_rested {
            self.confirm_sleep_rested = true;
            ctx.audio.play("ui/warning");
            if ctx.touch_hints() {
                let line = "Already rested. Double tap again to sleep anyway.";
                ctx.say(&ctx.bindings.menu_line(line));
            } else {
                ctx.say("Already rested. Enter again to sleep anyway.");
            }
            return;
        }
        self.confirm_sleep_rested = false;
        let (before_fatigue, start, end) = {
            let p = profile_mut(ctx);
            let before_fatigue = p.fatigue;
            let start = p.game_hours;
            p.game_hours += 10.0;
            (before_fatigue, start, p.game_hours)
        };
        if at_home {
            record_city_duty(ctx, "off_duty", start, end, "sleep at home");
        } else {
            record_city_duty(ctx, "sleeper_berth", start, end, "terminal sleep");
        }
        let mode = ctx.settings.hos_mode.clone();
        let (cycle_restarted, used_up) = {
            let p = profile_mut(ctx);
            let cycle_before = p.hos.cycle_used_min();
            if at_home {
                p.hos.off_duty(hos::SLEEP_MIN);
            } else {
                p.hos.sleep();
            }
            p.fatigue = hos::rest_sleep(p.fatigue, hos::SLEEP_MIN);
            let day = p.market_day();
            p.market.advance_to(day);
            (
                p.hos.cycle_restarted_since(cycle_before),
                p.hos.cycle_still_used_up_text(&mode),
            )
        };
        ctx.save_profile();
        ctx.audio.play("ui/notify");
        let zone = local_zone(ctx);
        let hour = to_local(profile(ctx).game_hours, zone).rem_euclid(24.0);
        // The week starting over is news; every other night is not.
        let cycle = if cycle_restarted && hos::cycle_limit(&ctx.settings.hos_mode).is_some() {
            " Weekly hours reset."
        } else {
            ""
        };
        let board_note = if was_blocked && !at_home {
            " Dispatch board open."
        } else {
            ""
        };
        // A night that leaves the cycle used up says how much more rest
        // restarts it, so the restart row is not the only place to learn it.
        let slept = format!(
            "Slept 10 hours. It is {}, {}.{cycle}{board_note}",
            clock_text(hour),
            time_of_day(hour)
        );
        match used_up {
            Some(used_up) => ctx.say(&format!("{slept} {used_up}")),
            None => ctx.say(&slept),
        }
        // The same judgement as a rest stop's: asleep before the band
        // where the nods begin.
        if Alertness::from_fatigue(before_fatigue) < Alertness::Severe {
            ctx.award_achievement("sleep_before_exhaustion");
        }
        ctx.award_restart_badges(at_home || at_home_terminal(ctx));
        // The restart row reads the rest so far, or goes once it is done.
        self.refresh(ctx, true);
    }

    /// Sit out the rest of a CDL suspension in one go.
    ///
    /// Serving a 60-day suspension ten hours at a time would be an
    /// accessibility problem dressed up as realism, so the terminal lets the
    /// driver wait it out and says exactly what that costs in game time.
    pub fn wait_out_suspension(&mut self, ctx: &mut GameContext) {
        let (hours, noun) = {
            let p = profile(ctx);
            let record = &p.driving_record;
            (
                record.hours_left(p.game_hours),
                enforcement::status_noun(record),
            )
        };
        let licence = profile(ctx).home_words().licence();
        if hours <= 0.0 {
            match licence {
                Some(licence) => ctx.say(&format!("Your {licence} is clear. Nothing to wait out.")),
                None => ctx.say("Your CDL is clear. Nothing to wait out."),
            }
            return;
        }
        let (start, end) = {
            let p = profile_mut(ctx);
            let start = p.game_hours;
            p.game_hours += hours;
            (start, p.game_hours)
        };
        record_city_duty(ctx, "off_duty", start, end, &format!("CDL {noun}"));
        {
            let p = profile_mut(ctx);
            let now = p.game_hours;
            p.driving_record.serve_until(now);
            // The whole wait is off duty on the hours clock, so a long
            // suspension ages the cycle out and restarts it.
            if hours * 60.0 >= hos::SLEEP_MIN {
                p.hos.off_duty(hours * 60.0);
            } else {
                p.hos.sleep();
            }
            p.fatigue = hos::rest_sleep(p.fatigue, hours * 60.0);
            let day = p.market_day();
            p.market.advance_to(day);
        }
        ctx.save_profile();
        ctx.audio.play("ui/notify");
        let zone = local_zone(ctx);
        let hour = to_local(profile(ctx).game_hours, zone).rem_euclid(24.0);
        let py_capitalize = crate::states::city::py_capitalize(noun);
        let clock_text = clock_text(hour);
        let time_of_day = time_of_day(hour);
        ctx.say(&match licence {
            Some(licence) => format!(
                "{py_capitalize} served, {licence} clear. It is {clock_text}, {time_of_day}."
            ),
            None => {
                format!("{py_capitalize} served, CDL clear. It is {clock_text}, {time_of_day}.")
            }
        });
        self.refresh(ctx, true);
    }

    /// The "Take time off here" row, at the terminal or on the home menu.
    /// At home the screen names the home city and goes back to home.
    fn time_off_item(ctx: &GameContext) -> MenuItem<Self> {
        MenuItem::new("Take time off here", |_s: &mut Self, ctx| {
            let state = if profile(ctx).carrier_home_time() != CarrierHomeTime::Working {
                crate::states::city::TimeOffState::at_home()
            } else {
                crate::states::city::TimeOffState::new()
            };
            ctx.push_state(state);
        })
        .help(if hos::cycle_limit(&ctx.settings.hos_mode).is_some() {
            "Take one to three days off. Two or more days reset your weekly hours."
        } else {
            "Take one to three days off."
        })
    }

    fn wait_out_suspension_item(ctx: &GameContext) -> Option<MenuItem<Self>> {
        let p = profile(ctx);
        let record = &p.driving_record;
        (record.suspended(p.game_hours) && !record.lifetime_disqualified).then(|| {
            MenuItem::new(
                enforcement::wait_out_label(record, p.home_words()),
                |s: &mut Self, ctx| s.wait_out_suspension(ctx),
            )
            .help(format!(
                "Waits out the {} in one go. The clock jumps to the day it ends. Your \
                 money, truck and record stay as they are.",
                enforcement::status_noun(record)
            ))
        })
    }

    /// Background checks that cleared, and grants worth hearing twice.
    ///
    /// A grant announced inside the delivery-summary chatter is easy to
    /// miss (the owner once declined a reefer load he was cleared for), so
    /// each is repeated once here, somewhere quiet. A hazmat or TWIC check
    /// that came due activates here too -- the terminal is where paperwork
    /// catches up with the driver.
    fn check_credentials(&mut self, ctx: &mut GameContext) {
        let (activated, reminders) = {
            let p = profile_mut(ctx);
            let now = p.game_hours;
            let words = p.home_words();
            let mut activated = p.career.activate_pending_in(now, false, words);
            activated.extend(p.approve_border_authority_if_due(false));
            let reminders = p.career.take_unacknowledged_grants_in(words);
            if !activated.is_empty() {
                p.dispatch_board_cache = None;
            }
            (activated, reminders)
        };
        if !activated.is_empty() {
            ctx.save_profile();
            ctx.audio.play("ui/notify");
        } else if !reminders.is_empty() {
            ctx.save_profile();
        }
        for line in activated.into_iter().chain(reminders) {
            ctx.say_with(line, Say::queued());
        }
    }

    /// The one-time line for experience earned past level 30 before the
    /// ladder went to 40. Said here and never at the wheel, saved at once so
    /// it is never said twice, and left owed by a quit before a terminal.
    fn check_banked_levels(&mut self, ctx: &mut GameContext) {
        let line = {
            let p = profile_mut(ctx);
            let title = display_rank_for(&*p).title;
            p.career.take_banked_levels_line(title)
        };
        if let Some(line) = line {
            ctx.save_profile();
            ctx.say_with(line, Say::queued());
        }
    }

    /// Speak a trust-band change, once, when it changes -- never on a timer.
    ///
    /// The band now answers to the license and to what the driver owes as
    /// well as to their service, so the line names whichever of the three is
    /// actually holding it, what the yard is doing about the equipment, and
    /// whether the career has slowed. All of it is available on demand from
    /// Career stats; none of it is ever repeated on a timer.
    fn check_standing(&mut self, ctx: &mut GameContext) {
        if profile(ctx).is_unassigned_company_driver() {
            return; // no carrier, so no dispatcher and no trust band to speak
        }
        let score_display = ctx.settings.score_display;
        let line = {
            let p = profile_mut(ctx);
            let band = enforcement::standing_band(p);
            let heard = p.driving_record.trust_band_heard.clone();
            if band == heard {
                return;
            }
            let first_time = heard.is_empty();
            let improved = !first_time && enforcement::worst_band(&[band, &heard]) == heard;
            p.driving_record.trust_band_heard = band.to_string();
            if first_time && band == enforcement::TRUST_FULL {
                return; // a clean driver is never told they are fine
            }
            let mut line = enforcement::dispatch_trust_line_with_display(p, score_display);
            if improved && band == enforcement::TRUST_FULL && !p.owns_equipment() {
                line = format!("{line} {}", fleet_assignment_text(p));
            }
            line
        };
        ctx.say_with(line, Say::queued());
    }

    /// Take the seat or the truck when a balance has passed the ceiling.
    ///
    /// Only ever here, at the terminal, and never out on the road: both of
    /// these remove the tractor the driver is sitting in, and doing that
    /// mid-run would take the truck out from under them. Returns True when a
    /// notice is now owed, so the caller can stop talking about the terminal
    /// and put the notice on screen instead.
    fn check_career_setback(&mut self, ctx: &mut GameContext) -> bool {
        let applied = {
            let p = profile_mut(ctx);
            if solvency::setback_pending(p) {
                false
            } else if solvency::company_termination_due(p) {
                solvency::apply_company_termination(p);
                true
            } else if solvency::repossession_due(p) {
                solvency::apply_repossession(p);
                true
            } else {
                return false;
            }
        };
        if applied {
            ctx.mark_meaningful_play(MeaningfulPlayReason::BusinessChanged);
            ctx.save_profile();
        }
        let notice = CareerSetbackNoticeState::new(ctx);
        ctx.push_state(notice);
        true
    }

    /// A company driver the carrier will no longer keep on the insurance.
    /// The fallback rule (plan section 5) picks who takes them on from their
    /// home city (derived on saves without one); when nobody hires there
    /// they have no carrier.
    pub fn check_carrier_termination(&mut self, ctx: &mut GameContext) {
        if let Some(line) = self.take_carrier_termination(ctx) {
            ctx.audio.play("ui/error");
            ctx.say(&line);
        }
    }

    /// Apply a due carrier termination and return what to say about it, or
    /// `None` when none is due. The rows and title are rebuilt for the new
    /// state (a driver left with no carrier has no truck rows), so the hub
    /// line spoken after it describes the terminal as it now is.
    fn take_carrier_termination(&mut self, ctx: &mut GameContext) -> Option<String> {
        if !enforcement::carrier_termination_due(profile(ctx)) {
            return None;
        }
        let (former, taken_on, near) = {
            let p = profile_mut(ctx);
            let former = p.carrier_name.clone();
            let firing_key = p.carrier_key.clone();
            let near = p.let_go_near_phrase();
            p.driving_record.carrier_terminations += 1;
            let taken_on = p
                .take_fallback_after_let_go(&firing_key)
                .map(|c| c.name.clone());
            (former, taken_on, near)
        };
        ctx.mark_meaningful_play(MeaningfulPlayReason::BusinessChanged);
        ctx.save_profile();
        // A driver left with no carrier trades the dispatch board for
        // "Apply to a carrier", so the rows are rebuilt.
        self.menu.title = Self::title_for(ctx);
        self.refresh(ctx, true);
        let opening = format!("{former} ended your employment over your safety record.");
        let kept = "Your money, levels and belongings stay.";
        let line = match taken_on {
            Some(name) if name == enforcement::LAST_CHANCE_CARRIER_NAME => {
                format!("{opening} You now drive for {name}: lower pay, shorter freight. {kept}")
            }
            Some(name) => format!(
                "{opening} {name}, which hires near {near}, took you on knowing your record. \
                 {kept}"
            ),
            None => format!(
                "{opening} No carrier that hires near {near} can take you on right now. \
                 {kept} Choose Apply to a carrier when you are ready."
            ),
        };
        Some(line)
    }

    fn logbook(&mut self, ctx: &mut GameContext) {
        ctx.push_state(LogbookState::new(None));
    }

    fn settings(&mut self, ctx: &mut GameContext) {
        ctx.push_state(SettingsState::new());
    }

    fn close_out(&mut self, ctx: &mut GameContext) {
        let state = CloseOutCareerState::new(ctx);
        ctx.push_state(state);
    }

    fn quit_to_main_menu(&mut self, ctx: &mut GameContext) {
        ctx.save_profile();
        ctx.say("Progress saved.");
        MainMenuState::arm_update_check(&ctx.settings);
        ctx.reset_to(MainMenuState::new());
    }
}

impl Menu for CityMenuState {
    /// Escape at the terminal quits to the main menu, which has its own row.
    fn touch_back_row(&self) -> bool {
        false
    }

    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn enter(&mut self, ctx: &mut GameContext) {
        self.confirm_sleep_rested = false;
        // Every screen in town speaks in the city's own units (Automatic).
        let country = ctx
            .world
            .city(profile(ctx).driver_city())
            .map(|city| city.country.clone())
            .unwrap_or_default();
        ctx.settings
            .move_units(ff_core::units::UnitsEvent::ScreenAt(country));
        // Entering -- first arrival or coming back from a submenu -- drops any
        // backup announcement still owed to an earlier save: spoken text is
        // the interface, and a stale "Backed up to the cloud" landing minutes
        // later would describe a save the player has moved past.
        self.backup_watch = None;
        self.menu.title = Self::title_for(ctx);
        let sequence =
            select_menu_music_sequence(ctx.profile.as_ref().map(|p| p as &dyn MenuMusicProfile));
        let refs: Vec<&str> = sequence.iter().map(String::as_str).collect();
        ctx.play_music_sequence("menu", &refs);
        if profile(ctx).carrier_home_time() != CarrierHomeTime::Working {
            base_menu_enter(self, ctx);
            return;
        }
        self.ambience = Some(ctx.claim_ambient("poi/facility_gate"));
        // Parked at the terminal the truck's location is known: warm the live
        // weather now so the next drive starts on real conditions, not
        // "loading" (the provider shares observations per station).
        let city = profile(ctx).current_city.clone();
        ctx.warm_real_weather(&city);
        warm_dispatch_board(ctx.world, &city);
        base_menu_enter(self, ctx);
    }

    // Moving off the Sleep item withdraws its pending double-press
    // confirmation, so a stale "press Enter again" can never sleep you
    // silently later.
    fn move_by(&mut self, ctx: &mut GameContext, delta: i64) {
        self.confirm_sleep_rested = false;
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
        self.confirm_sleep_rested = false;
        let core = self.menu_mut();
        if core.items.is_empty() {
            return;
        }
        core.index = index.min(core.items.len() - 1);
        ctx.audio.play("ui/menu_move");
        self.speak_current(ctx);
    }

    fn exit(&mut self, ctx: &mut GameContext) {
        self.backup_watch = None;
        if let Some(claim) = self.ambience.take() {
            ctx.release_ambient(claim);
        }
    }

    fn presence(&self, ctx: &GameContext) -> Option<PresenceState> {
        let city = match ctx.profile.as_ref() {
            Some(p) if !p.current_city.is_empty() => ctx.world.spoken_city(&p.current_city, None),
            _ => String::new(),
        };
        let detail = if city.is_empty() {
            String::new()
        } else {
            format!("{city} service area")
        };
        Some(PresenceState::new("At the terminal", &detail))
    }

    /// Between loads the driver stays on the drivers list as at the
    /// terminal, once they have driven this session; quitting to the main
    /// menu or half an hour here takes them off (`ff_core::online_duty`).
    fn online_presence(&self, ctx: &GameContext) -> Option<crate::online_presence::OnlineReport> {
        self.presence(ctx)
            .map(crate::online_presence::OnlineReport::terminal)
    }

    fn announce_entry(&mut self, ctx: &mut GameContext) {
        let interrupt = !self.queue_entry_announcement;
        self.queue_entry_announcement = false;
        let after_briefing = std::mem::take(&mut self.after_briefing);
        if profile(ctx).carrier_home_time() != CarrierHomeTime::Working {
            self.announce_home_time(ctx, interrupt);
            return;
        }
        // A career-changing setback goes first and takes the screen: nothing
        // else the terminal has to say survives being read over the top of
        // it, and the hub line and the current row would describe the seat
        // or the truck that just went. The notice speaks alone; leaving it
        // re-enters this menu, which then speaks the rebuilt hub.
        if self.check_career_setback(ctx) {
            return;
        }
        // A carrier letting the driver go is applied and said first, so the
        // hub line and the current row that follow describe the terminal as
        // it now is, not the seat that just ended. A money setback owed at
        // the same visit has already taken the screen (above), so the
        // record review waits for the next visit then, as before.
        let fired = if solvency::career_setback_owed(profile(ctx)) {
            None
        } else {
            self.take_carrier_termination(ctx)
        };
        // A choice whose carrier is already gone (a termination just now,
        // or own authority) is settled and never said.
        if profile_mut(ctx).settle_stale_carrier_choice() {
            ctx.save_profile();
            self.refresh(ctx, true);
        }
        let interrupt = match fired {
            Some(firing) => {
                ctx.audio.play("ui/error");
                ctx.say_with(firing, Say::new().interrupt(interrupt));
                false
            }
            None => interrupt,
        };
        let line = {
            let p = profile(ctx);
            let world = ctx.world;
            let (city_name, city_state) = world
                .city(&p.current_city)
                .map(|c| (c.name.clone(), c.state.clone()))
                .unwrap_or_else(|_| (p.current_city.clone(), String::new()));
            let parked = parked_at(ctx);
            // Level, title and business status live in Career stats, and the
            // objective in Career plan (or the first-day briefing): the entry
            // line is where you are and what you have.
            // A license that is not clear is said here, every time, because it
            // decides what the rest of this screen can do. A career that is
            // over says so in full: what stopped, what stays, and the one
            // way to remove it.
            let cdl = if enforcement::career_ended(p) {
                format!(" {}", enforcement::career_ended_text(p.home_words()))
            } else if p.driving_record.suspended(p.game_hours) {
                format!(" {}.", enforcement::career_menu_status(p))
            } else {
                String::new()
            };
            // What the record is costing right now -- the carrier's review
            // hold or the insurer's surcharge -- said here because the
            // terminal is where both are decided, and nothing else said it
            // outside the stats screen (owner, 2026-09-12).
            let record = enforcement::record_consequence_text(p);
            let record = if record.is_empty() {
                String::new()
            } else {
                format!(" {record}")
            };
            if after_briefing {
                // An owner-operator's briefing names the cash too; a company
                // driver's does not.
                if ff_core::models::start_options::option_for_profile(p).is_owner_operator() {
                    String::new()
                } else {
                    format!("{} dollars.", fmt_grouped(p.money(), 0))
                }
            } else if p.is_unassigned_company_driver() {
                // With no carrier there is no truck to be parked: say where the
                // driver is and that the seat and truck are gone. That wins
                // over an impound lot too -- a company driver fired after a
                // felony tow has no truck in the lot to be parked with.
                format!(
                    "{} No carrier and no truck until a carrier assigns you one. \
                     {} dollars.{cdl}{record}",
                    no_truck_location_line(&city_name, &city_state),
                    fmt_grouped(p.money(), 0)
                )
            } else {
                // One sentence per shape rather than a place clause pasted
                // into a shared one, so each reads whole to the translator.
                match parked.kind {
                    // An impound lot is in the city, not a "service area"
                    // (which reads as a turnpike travel plaza).
                    ff_core::models::home_base::ParkedKind::Impound => format!(
                        "{}. {} dollars.{cdl}{record}",
                        crate::states::city::upper_first(
                            &ff_core::models::home_base::impound_lot_text(world, &p.current_city),
                        ),
                        fmt_grouped(p.money(), 0)
                    ),
                    // Nothing honest names a place: the city is where the
                    // truck is.
                    ff_core::models::home_base::ParkedKind::City => format!(
                        "{city_name}. {} dollars.{cdl}{record}",
                        fmt_grouped(p.money(), 0)
                    ),
                    _ => {
                        // "Sheboygan Company Yard in Sheboygan" says the city twice.
                        let short_city = city_name.split(',').next().unwrap_or(&city_name).trim();
                        let place = if parked.name.contains(short_city) {
                            parked.name.clone()
                        } else {
                            format!("{} in {city_name}", parked.name)
                        };
                        format!(
                            "{place}. {} dollars.{cdl}{record}",
                            fmt_grouped(p.money(), 0)
                        )
                    }
                }
            }
        };
        if !line.is_empty() {
            ctx.say_with(line, Say::new().interrupt(interrupt));
        }
        if Self::carrier_choice_open(ctx) {
            if let Some(notice) = profile(ctx).carrier_choice_notice() {
                ctx.audio.play("ui/notify");
                ctx.say_with(notice, Say::queued());
            }
        }
        let current = self.current_text(ctx);
        ctx.say_with(current, Say::queued().review(false));
        self.check_standing(ctx);
        self.check_credentials(ctx);
        self.check_banked_levels(ctx);
        // After a let-go line, or on a career that was let go and taken on
        // before the badge existed.
        ctx.award_rehire_badge();
        if self.briefing_navigation == BriefingNavigation::Returning {
            self.briefing_navigation = BriefingNavigation::Complete;
            ctx.say_with(TERMINAL_QUIT_CUE, Say::queued());
        }
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let p = profile(ctx);
        let canadian = p.home_words().is_canadian();
        if p.carrier_home_time() != CarrierHomeTime::Working {
            return Self::home_time_items(ctx);
        }
        let status = if p.business_status.is_empty() {
            COMPANY_DRIVER
        } else {
            p.business_status.as_str()
        };
        // No carrier means no assigned truck: it went back to the yard (or,
        // after a repossession, to the lender), so the truck rows go too.
        let no_carrier = p.is_unassigned_company_driver();
        let mut items: Vec<MenuItem<Self>> = if no_carrier {
            // No carrier, so no dispatch: the one way back to freight is a
            // seat, and it sits where the dispatch board would.
            vec![MenuItem::new("Apply to a carrier", |s: &mut Self, ctx| {
                s.apply_to_carrier(ctx)
            })
            .help(
                "Carriers that would take you on from your home. There is no dispatch \
                 board until one does.",
            )]
        } else if Self::carrier_choice_open(ctx) {
            // The carried career's one choice sits where the board would;
            // the board opens again once it is made.
            vec![MenuItem::new("Choose a carrier", |s: &mut Self, ctx| {
                s.choose_carrier(ctx)
            })
            .help(Self::choose_carrier_help(ctx))]
        } else {
            vec![
                MenuItem::new("Dispatch board", |s: &mut Self, ctx| s.job_board(ctx)).help(
                    "Loads from local freight facilities. New company hires get an assigned \
                     load, load choice opens with seniority.",
                ),
            ]
        };
        // Owner-operator business stays off a company driver's menus (owner,
        // 2026-09-28): the carrier assigns the tractor, and the buy-in lives
        // under Business status.
        if is_owner_operator(status) {
            items.push(
                MenuItem::new("Truck dealer", |s: &mut Self, ctx| s.truck_dealer(ctx))
                    .help("Tractors at the local dealer. Buy a truck or switch between yours."),
            );
        }
        // Owner-operators only (owner ruling, 2026-08-20): a company
        // driver's tractor goes where dispatch sends it -- repositioning
        // on a whim is the owner's privilege because it is the owner's
        // fuel. Company drivers will get ASSIGNED repositions from
        // dispatch instead (ROADMAP).
        if is_owner_operator(status) {
            // In Alaska the help also names the ferry, where an
            // owner-operator who wants out without a load already looks
            // (director, 2026-11-30). Whole lines, so each is translated.
            let bobtail_help = if crate::states::city::in_alaska(ctx) {
                "Drive empty to a nearby city for its dispatch board. Costs fuel and hours of \
                 service, no load, no pay. The ferry to Bellingham sails from Haines and Skagway."
            } else {
                "Drive empty to a nearby city for its dispatch board. Costs fuel and hours of \
                 service, no load, no pay."
            };
            // No road leaves a town only the ferry reaches, so the row
            // would lead nowhere there.
            if !crate::states::city::ferry::no_road_here(ctx) {
                items.push(
                    MenuItem::new(
                        "Drive to a nearby city without a trailer",
                        |s: &mut Self, ctx| s.bobtail(ctx),
                    )
                    .help(bobtail_help),
                );
            }
            // The same owner-operator test as the bobtail (the director's
            // decision of 2026-11-30, following the owner's 2026-08-20
            // bobtail ruling): the truck is the driver's to put on a ship.
            if crate::states::city::has_sailings(ctx) {
                items.push(
                    MenuItem::new("Ferry sailings", |_s: &mut Self, ctx| {
                        let state = crate::states::city::FerrySailingsState::new(ctx);
                        ctx.push_state(state);
                    })
                    .help(crate::states::city::ferry_row_help(ctx)),
                );
            }
        }
        if !no_carrier {
            let here_key = ctx.world.resolve_city_key(&p.current_city);
            // An owner-operator has no home menu, so a truck parked at home
            // offers the days off here (owner, 2026-12-12).
            let owner_at_home = is_owner_operator(status)
                && ff_core::models::home_base::is_at_home_for_restart(
                    ctx.world,
                    &p.current_city,
                    &p.home_city,
                    &p.home_terminal_city,
                );
            if p.hos.destination_goal.arrived_city() == Some(here_key.as_str())
                || p.hos.personal_travel.blocks_dispatch()
                || owner_at_home
            {
                items.push(Self::time_off_item(ctx));
            }
            let goal_label = match &p.hos.destination_goal {
                ff_core::models::destination_goal::DestinationGoalState::None => {
                    "Destination request: none".to_string()
                }
                ff_core::models::destination_goal::DestinationGoalState::WorkingToward { city } => {
                    let name = ctx.world.spoken_city(city, None);
                    match ctx.world.supported_route(&p.current_city, city, None) {
                        Ok(Some(route)) => {
                            let distance = ctx.settings.distance_text(route.miles(), false);
                            format!("Destination request: {name} ({distance} away)")
                        }
                        _ => format!("Destination request: {name}"),
                    }
                }
                ff_core::models::destination_goal::DestinationGoalState::Arrived { city } => {
                    format!(
                        "Destination request: arrived in {}",
                        ctx.world.spoken_city(city, None)
                    )
                }
            };
            let has_goal = !matches!(
                p.hos.destination_goal,
                ff_core::models::destination_goal::DestinationGoalState::None
            );
            items.push(
                MenuItem::new(goal_label, move |_s: &mut Self, ctx| {
                    if has_goal {
                        ctx.push_state(crate::states::city::DestinationGoalMenuState::new());
                    } else {
                        ctx.push_state(crate::states::city::DestinationRegionPickerState::new(1));
                    }
                })
                .help(
                    "Ask dispatch to favor paid loads heading toward any city on the map, or \
                     clear your current request.",
                ),
            );
        }
        if !no_carrier {
            items.push(
                MenuItem::new(
                    Label::dynamic(|_s: &Self, ctx| Self::garage_label(ctx)),
                    |s: &mut Self, ctx| s.garage(ctx),
                )
                .help(
                    "Fuel and repairs. Company drivers bill the carrier account, \
                     owner-operators pay their own.",
                ),
            );
        }
        items.push(
            MenuItem::new("Business status", |s: &mut Self, ctx| {
                s.business_status(ctx)
            })
            .help(
                "Carrier, rank, next business unlock, owner-operator buy-in, and moving to \
                 another carrier.",
            ),
        );
        items.push(
            MenuItem::new("Career stats", |s: &mut Self, ctx| s.stats(ctx)).help(if canadian {
                "Level, reputation, dispatch trust, driving record and licence, balance and debt, \
                 training and certificates, lifetime numbers, and rest."
            } else {
                "Level, reputation, dispatch trust, driving record and CDL, balance and debt, \
                 endorsements, lifetime numbers, and rest."
            }),
        );
        items.push(
            MenuItem::new("Achievements", |_s: &mut Self, ctx| {
                open_career_achievements(ctx)
            })
            .help(CAREER_ACHIEVEMENTS_HELP),
        );
        items.push(
            MenuItem::new("Licenses and training", |s: &mut Self, ctx| {
                s.endorsement_courses(ctx)
            })
            .help(if canadian {
                "Carrier certificates, licence training, the dangerous goods certificate and the \
                 port pass. Courses cost money and game time, and some add a wait."
            } else {
                "Carrier certificates, CDL endorsements, the TWIC port card and the LCV \
                 certificate. Courses cost money and game time, some add a background check \
                 wait."
            }),
        );
        if DRIVING_SCHOOL_ENABLED {
            items.push(
                MenuItem::new("Driving school", |s: &mut Self, ctx| s.driving_school(ctx)).help(
                    "Spoken lessons on a practice road where nothing counts: no money, no \
                     wear, no hours.",
                ),
            );
        }
        if !no_carrier {
            items.push(
                MenuItem::new("Truck status", |s: &mut Self, ctx| s.truck_status(ctx)).help(
                    "Assignment, eligibility, fuel, condition, wear, grime, and snow chains.",
                ),
            );
            items.push(
                MenuItem::new("Walk around the truck", |s: &mut Self, ctx| {
                    s.walk_around(ctx)
                })
                .help(format!(
                    "A pre-trip walk-around: what a roadside inspector would find on the \
                     tractor. {}",
                    hos::work_minutes_sentence(
                        &ctx.settings.hos_mode,
                        town_hand_work_min(ctx, WALK_AROUND_MIN)
                    )
                )),
            );
        }
        items.push(
            MenuItem::new("Time and weather", |s: &mut Self, ctx| s.time_weather(ctx))
                .help("Clock, career day, and the conditions outside."),
        );
        items.push(
            MenuItem::new("Logbook", |s: &mut Self, ctx| s.logbook(ctx))
                .help("Your hours left to drive, then recent logbook entries."),
        );
        items.push(
            MenuItem::new("Sleep 10 hours", |s: &mut Self, ctx| s.sleep(ctx)).help(
                "Fresh hours of service. Sleep takes off 8 points of fatigue an hour. Clock \
                 advances 10 hours.",
            ),
        );
        items.extend(Self::restart_items(ctx));
        items.extend(Self::park_for_home_time_items(ctx));
        items.push(
            MenuItem::new("Save game", |s: &mut Self, ctx| s.save(ctx)).help("Saves the career."),
        );
        items.push(
            MenuItem::new("Settings", |s: &mut Self, ctx| s.settings(ctx))
                .help(crate::states::main_menu::settings_help()),
        );
        items.push(
            MenuItem::new("Quit to main menu", |s: &mut Self, ctx| {
                s.quit_to_main_menu(ctx)
            })
            .help(if crate::device::phone() {
                TERMINAL_QUIT_CUE
            } else {
                "Save your career and return to the title menu."
            }),
        );
        if Self::show_first_day_briefing(ctx) {
            items.insert(
                1,
                MenuItem::new("First-day briefing", |s: &mut Self, ctx| {
                    s.first_day_briefing(ctx)
                })
                .help("Repeats the carrier, terminal, business costs, and first objective."),
            );
        } else {
            items.insert(
                1,
                MenuItem::new("Career plan", |s: &mut Self, ctx| s.career_plan(ctx))
                    .help("The next career objective and the dispatch it suggests."),
            );
        }
        if let Some(item) = Self::wait_out_suspension_item(ctx) {
            items.insert(1, item);
        }
        if p.driving_record.lifetime_disqualified {
            // Last on the list, after Quit: the one destructive act on this
            // screen, never where a driver arrowing for the board lands on it.
            items.push(
                MenuItem::new("Close out this career", |s: &mut Self, ctx| {
                    s.close_out(ctx)
                })
                .help(
                    "Removes this career's save from this computer and its cloud backups from \
                     your account, for good. A confirmation follows.",
                ),
            );
        }
        if Self::pay_advance_available(ctx) {
            items.insert(
                3,
                MenuItem::new(
                    Label::dynamic(|_s: &Self, ctx| Self::pay_advance_label(ctx)),
                    |s: &mut Self, ctx| s.request_pay_advance(ctx),
                )
                .help("Cash against your next load, repaid from the next delivery settlement."),
            );
        }
        if !solvency::out_of_pocket_options(p).is_empty() {
            // right behind the garage: the money cluster
            let at = items
                .iter()
                .position(|item| matches!(&item.label, Label::Text(t) if t == "Business status"))
                .unwrap_or(items.len());
            items.insert(
                at,
                MenuItem::new(
                    Label::dynamic(|_s: &Self, ctx| Self::pay_debt_label(ctx)),
                    |s: &mut Self, ctx| s.pay_debt(ctx),
                )
                .help("Your own cash toward the balance you owe. Cash never goes below zero."),
            );
        }
        items
    }

    fn update(&mut self, ctx: &mut GameContext, dt: f64) {
        ctx.update_music_rotation(dt);
        let Some((name, token, remaining)) = self.backup_watch.clone() else {
            return;
        };
        let outcome = match ctx.cloud_saves_service().outcome_for(&name, token) {
            Some(outcome) => outcome,
            None => {
                let remaining = remaining - dt;
                if remaining > 0.0 {
                    self.backup_watch = Some((name, token, remaining));
                    return;
                }
                // Still in flight after the bounded wait: the worker keeps
                // retrying on its own, and the player is told so once.
                "network".to_string()
            }
        };
        self.backup_watch = None;
        ctx.audio.play("ui/notify");
        ctx.say_with(Self::backup_outcome_text(&name, &outcome), Say::queued());
    }

    fn go_back(&mut self, ctx: &mut GameContext) {
        ctx.audio.play("ui/menu_back");
        self.quit_to_main_menu(ctx);
    }
}

impl_state_for_menu!(CityMenuState);
