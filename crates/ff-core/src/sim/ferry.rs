//! A ferry passage: the truck boards at one port and the career resumes at
//! the far one after a time jump (owner ruling, 2026-11-30: "All the ferries
//! may need a time jump. It's a truck sim.").
//!
//! The timetable and fares are data (`data::ferries`). This module holds the
//! passage's state machine, the pure lookups the menu and the agent server
//! read (the next sailing, its arrival, the fare for the truck as it stands)
//! and [`apply_passage`], the one function that moves a career across.
//! Nothing here assumes the truck is empty or that the driver owns it, so a
//! load that rides a ferry can use the same passage.
//!
//! # Calendar
//!
//! The timetable is read, and spoken, on the calendar the player hears
//! ([`FerryClock`]): a pattern's weekday is met on the weekday the game names
//! the day (`weekday_name`, or the real one when the calendar is live), and
//! each week of that calendar is read as the operator's week its Monday
//! falls in, by month and day, so seasons, breaks and alternate weeks move a
//! whole week at a time.
//!
//! # Hours of service
//!
//! The wait at the terminal and the crossing are logged off duty, as one
//! span.
//!
//! - United States, FMCSA guidance on 49 CFR 395.2, question 12: "Time
//!   spent on a ferry by drivers may be recorded as off-duty time if they
//!   are completely relieved from work and all responsibility and obligation
//!   to the motor carriers for which they drive." The Alaska Marine Highway
//!   takes the truck on the car deck and the driver rides as a passenger, so
//!   the whole span is off duty. It is never sleeper berth (395.1 question
//!   24 rules out sleeping quarters carried as cargo, and nothing lets a
//!   cabin count), so it cannot be half of a split rest.
//! - Canada, SOR/2005-313 section 17: on a crossing over 5 hours the 8
//!   consecutive hours off may be made up of sleeper berth rest at the
//!   terminal, in rest accommodations aboard and at a stop within 25 km of
//!   the landing, logged as sleeper berth. Under Canadian rules at boarding
//!   such a passage is logged as sleeper berth ([`passage_duty_status`]);
//!   the game assumes the driver books the berth the rule asks for.
//!
//! The exact wording of both rules, with links, is in `docs/ferry-design.md`.

use chrono::{Datelike, NaiveDateTime, Weekday};
use serde::{Deserialize, Serialize};

use crate::data::ferries::{CalendarDay, FerryData, FerryRoute};
use crate::data::world::World;
use crate::models::profile::Profile;
use crate::models::trucks::{truck_model, CAB_DAY};
use crate::sim::hos::{self, clock_text, HosRules};
use crate::sim::season::{calendar_date, day_of_week, real_date, WEEKDAY_NAMES};
use crate::sim::timezones::{city_zone, to_local, TimeZone, EASTERN};
use crate::sim::tunnel::wait_text;

/// The logbook label for the span.
pub const FERRY_DUTY_NOTE: &str = "ferry crossing";

/// One sailing a driver can board, on the career clock (`game_hours`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sailing {
    /// Port codes, as `ferries.json` names them.
    pub from: String,
    pub to: String,
    /// The last moment to check in, departure and docking, in career hours.
    pub check_in_by_h: f64,
    pub departs_h: f64,
    pub arrives_h: f64,
}

impl Sailing {
    pub fn crossing_minutes(&self) -> f64 {
        (self.arrives_h - self.departs_h) * 60.0
    }
}

/// Where a ferry passage stands. `None` is the usual state; a passage from
/// the terminal walks Booked, Waiting, Aboard and Landed inside one confirm.
/// A load that rides a ferry carries it in its save: Booked on the road to
/// the port, Waiting at the terminal, Landed on the road from the far port.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "state", content = "sailing", rename_all = "snake_case")]
pub enum FerryPassage {
    /// No ferry in play.
    #[default]
    None,
    /// A sailing is chosen; the truck is not at the dock yet.
    Booked(Sailing),
    /// Checked in at the terminal.
    Waiting(Sailing),
    /// The sailing has left: the time jump.
    Aboard(Sailing),
    /// Off the ship at the far terminal.
    Landed(Sailing),
    /// Reached the dock after the check-in cutoff.
    Missed(Sailing),
}

#[derive(Debug, Clone, PartialEq)]
pub enum FerryEvent {
    /// A sailing is chosen.
    Book(Sailing),
    /// The truck reaches the dock at this career hour.
    ReachDock(f64),
    /// The ship leaves.
    Sail,
    /// The ship docks at the far port.
    Dock,
    /// The truck leaves the far terminal.
    LeaveTerminal,
    /// Rebooked on another sailing after missing one.
    Rebook(Sailing),
    /// The booking is dropped before check-in.
    Cancel,
}

impl FerryPassage {
    /// The state after `event`, or `None` when the event does not apply.
    pub fn next(&self, event: FerryEvent) -> Option<FerryPassage> {
        use FerryEvent as E;
        use FerryPassage as S;
        match (self, event) {
            (S::None, E::Book(sailing)) => Some(S::Booked(sailing)),
            (S::Booked(sailing), E::ReachDock(at)) => {
                if at <= sailing.check_in_by_h + 1e-9 {
                    Some(S::Waiting(sailing.clone()))
                } else {
                    Some(S::Missed(sailing.clone()))
                }
            }
            (S::Waiting(sailing), E::Sail) => Some(S::Aboard(sailing.clone())),
            (S::Aboard(sailing), E::Dock) => Some(S::Landed(sailing.clone())),
            (S::Landed(_), E::LeaveTerminal) => Some(S::None),
            (S::Missed(_), E::Rebook(sailing)) => Some(S::Booked(sailing)),
            (S::Booked(_) | S::Missed(_), E::Cancel) => Some(S::None),
            _ => None,
        }
    }

    /// The agent server's name for the state.
    pub fn key(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Booked(_) => "booked",
            Self::Waiting(_) => "waiting",
            Self::Aboard(_) => "aboard",
            Self::Landed(_) => "landed",
            Self::Missed(_) => "missed",
        }
    }

    pub fn sailing(&self) -> Option<&Sailing> {
        match self {
            Self::None => None,
            Self::Booked(s) | Self::Waiting(s) | Self::Aboard(s) | Self::Landed(s) => Some(s),
            Self::Missed(s) => Some(s),
        }
    }
}

/// The terminal's ferry menu: the sailings, or one sailing's confirm page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FerryMenuPage {
    Sailings,
    /// The confirm page for the route to this port code.
    Confirm(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FerryMenuEvent {
    Review(String),
    Back,
}

impl FerryMenuPage {
    pub fn next(&self, event: FerryMenuEvent) -> Option<Self> {
        match (self, event) {
            (Self::Sailings, FerryMenuEvent::Review(code)) => Some(Self::Confirm(code)),
            (Self::Confirm(_), FerryMenuEvent::Back) => Some(Self::Sailings),
            _ => None,
        }
    }
}

/// The calendar the player hears, as the timetable reads it: how far it runs
/// from the career clock, and whether it is the real date.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FerryClock {
    /// The player's calendar hours less `game_hours`.
    pub shift_h: f64,
    /// The real moment, when live weather drives the calendar. Its weekday
    /// is the real one, as `real_weekday_name` says it.
    pub live_now: Option<NaiveDateTime>,
}

impl FerryClock {
    /// The career calendar with no shift: the clock the tests stage.
    pub const CAREER: FerryClock = FerryClock {
        shift_h: 0.0,
        live_now: None,
    };

    /// The day on `zone`'s wall clock at a point on the calendar clock: its
    /// month and day on 2026, and the weekday the game names it
    /// (`weekday_name`, or the real weekday when the calendar is live).
    pub fn day(&self, calendar_h: f64, zone: TimeZone) -> CalendarDay {
        let local = to_local(calendar_h, zone);
        let date = calendar_date(local);
        let date = date.with_year(2026).unwrap_or(date);
        let weekday = match self.live_now {
            Some(now) => real_date(local, Some(now)).weekday(),
            None => Weekday::try_from(day_of_week(local) as u8).unwrap_or(Weekday::Mon),
        };
        CalendarDay { date, weekday }
    }
}

/// The next sailing of `route` that a truck `length_ft` long, at the port at
/// career hour `now_h`, can still check in for, read on the calendar the
/// player hears. A sailing whose ship takes nothing that long is passed by.
pub fn next_sailing(
    route: &FerryRoute,
    from_zone: TimeZone,
    now_h: f64,
    clock: FerryClock,
    length_ft: f64,
) -> Option<Sailing> {
    let now_cal = now_h + clock.shift_h;
    let local_now = to_local(now_cal, from_zone);
    let day_start = (local_now / 24.0).floor() * 24.0;
    let check_in_h = f64::from(route.check_in_minutes) / 60.0;
    // A year and a little: the calendar wraps, and the sparsest route
    // (Whittier in winter) still sails within it.
    for day in 0..=372 {
        let day_local = day_start + f64::from(day) * 24.0;
        let day_cal = day_local - from_zone.offset_h;
        for departure in route.departures_on(clock.day(day_cal + 12.0, from_zone)) {
            if departure.vehicle_limit.max_length_ft + 1e-9 < length_ft {
                continue;
            }
            let departs_cal = day_cal + f64::from(departure.departs_minute) / 60.0;
            if departs_cal - check_in_h + 1e-9 < now_cal {
                continue;
            }
            let departs_h = departs_cal - clock.shift_h;
            return Some(Sailing {
                from: route.from.clone(),
                to: route.to.clone(),
                check_in_by_h: departs_h - check_in_h,
                departs_h,
                arrives_h: departs_h + f64::from(departure.crossing_minutes) / 60.0,
            });
        }
    }
    None
}

/// The zone of a port's city, Eastern when the city is not on the map.
pub fn port_zone(world: &World, data: &FerryData, code: &str) -> TimeZone {
    data.port(code)
        .and_then(|port| world.city(&port.city).ok())
        .map(|city| city_zone(city))
        .unwrap_or(EASTERN)
}

/// The overall length the fare is charged on and the ship must take: the
/// tractor by its cab when it runs alone, and a published tractor with a
/// 48-foot semitrailer when it is under a load (`FerryData::loaded_length_ft`).
/// Tractor and trailer lengths are never added end to end: they overlap over
/// the fifth wheel.
pub fn truck_length_ft(data: &FerryData, truck_key: &str, loaded: bool) -> f64 {
    if loaded {
        return data.loaded_length_ft();
    }
    let lengths = &data.tractor_length_ft;
    match truck_model(truck_key) {
        Some(model) if model.cab == CAB_DAY => lengths.day_cab,
        _ => lengths.sleeper,
    }
}

/// The fare for the truck as it stands, whole dollars.
pub fn fare_for(route: &FerryRoute, length_ft: f64) -> Option<f64> {
    route.fare_usd(length_ft).map(f64::round)
}

/// A spoken day: the weekday, and the month and day after it when the
/// moment is a week or more after `now_cal_h` ("Friday December 4").
pub fn day_text(clock: FerryClock, at_cal_h: f64, now_cal_h: f64, zone: TimeZone) -> String {
    let day = clock.day(at_cal_h, zone);
    let weekday = WEEKDAY_NAMES[day.weekday.num_days_from_monday() as usize];
    if at_cal_h - now_cal_h >= 7.0 * 24.0 {
        format!(
            "{weekday} {} {}",
            MONTHS[day.date.month0() as usize],
            day.date.day()
        )
    } else {
        weekday.to_string()
    }
}

/// A spoken day and clock: "Friday 6 PM".
pub fn day_and_time_text(
    clock: FerryClock,
    at_cal_h: f64,
    now_cal_h: f64,
    zone: TimeZone,
) -> String {
    format!(
        "{} {}",
        day_text(clock, at_cal_h, now_cal_h, zone),
        clock_text(to_local(at_cal_h, zone))
    )
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// A span spoken in days and hours past a day, hours and minutes below one.
pub fn span_text(minutes: f64) -> String {
    let minutes = minutes.max(0.0).round() as i64;
    if minutes < 24 * 60 {
        return wait_text(minutes);
    }
    let hours = (minutes + 30) / 60;
    let (days, hours) = (hours / 24, hours % 24);
    let days_text = if days == 1 {
        "1 day".to_string()
    } else {
        format!("{days} days")
    };
    match hours {
        0 => days_text,
        1 => format!("{days_text} 1 hour"),
        h => format!("{days_text} {h} hours"),
    }
}

/// What a passage did, for the arrival lines.
#[derive(Debug, Clone, PartialEq)]
pub struct PassageOutcome {
    pub span_min: f64,
    /// How the logbook recorded the span.
    pub duty: PassageDuty,
    pub fare_usd: f64,
    pub cycle_restarted: bool,
    /// The far port's hours rules, when they differ from the ones before.
    pub rules_changed: Option<HosRules>,
    /// The far port's zone, when the clock changed with it.
    pub zone_changed: Option<TimeZone>,
    pub from_city: String,
    pub to_city: String,
}

/// How the logbook records a passage: the wait at the terminal and the
/// crossing, as one span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassageDuty {
    OffDuty,
    SleeperBerth,
}

impl PassageDuty {
    /// The logbook status key.
    pub fn key(self) -> &'static str {
        match self {
            PassageDuty::OffDuty => "off_duty",
            PassageDuty::SleeperBerth => "sleeper_berth",
        }
    }
}

/// The longest crossing Canada's rule leaves off duty: past it, SOR/2005-313
/// section 17 lets the rest be recorded as sleeper berth.
pub const CANADA_FERRY_SLEEPER_OVER_MIN: f64 = 5.0 * 60.0;

/// How a passage is logged under the rules in force when the truck boards.
/// Under Canadian rules, a crossing of more than 5 hours is sleeper berth
/// (SOR/2005-313 s. 17: the 8 consecutive hours off may be made up of
/// sleeper berth rest at the terminal, aboard and near the landing, logged
/// as sleeper berth). Every other passage is off duty (FMCSA guidance on 49
/// CFR 395.2, question 12, never sleeper berth).
pub fn passage_duty_status(rules: HosRules, crossing_min: f64) -> PassageDuty {
    if rules.is_canadian() && crossing_min > CANADA_FERRY_SLEEPER_OVER_MIN {
        PassageDuty::SleeperBerth
    } else {
        PassageDuty::OffDuty
    }
}

/// The hours rules in force where a sailing boards: those of the boarding
/// port's province or state, whatever the logbook last ran under, so a
/// career staged at a port or parked there since a rule change is logged
/// as the port's law says.
pub fn boarding_rules(world: &World, data: &FerryData, sailing: &Sailing) -> HosRules {
    let state = data
        .port(&sailing.from)
        .and_then(|port| world.city(&port.city).ok())
        .map(|city| city.state.clone())
        .unwrap_or_default();
    HosRules::for_jurisdiction(&state)
}

/// How this sailing's passage is logged: [`passage_duty_status`] under the
/// rules where it boards.
pub fn sailing_duty(world: &World, data: &FerryData, sailing: &Sailing) -> PassageDuty {
    passage_duty_status(
        boarding_rules(world, data, sailing),
        sailing.crossing_minutes(),
    )
}

/// Who pays a fare when the ship sails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FarePayer {
    /// Taken from the driver's cash now: an owner-operator at the terminal.
    Driver,
    /// Not the driver's cash: a company driver's carrier pays it, or it is
    /// settled with the load (an owner-operator short of cash under a load,
    /// as a toll is). The caller books it where it belongs.
    NotFromCash,
}

/// The work every passage shares, whatever the truck carries: the fare when
/// the driver pays it, the clock to the docking time, the wait and the
/// crossing off duty on the logbook, fatigue rested as a sleep of that
/// length, the market and calendar advanced, and the far port's hours rules.
/// Where the career is parked, and the board, are the callers' business.
fn cross(
    profile: &mut Profile,
    world: &World,
    data: &FerryData,
    sailing: &Sailing,
    fare_usd: f64,
    payer: FarePayer,
    place: &str,
) -> Option<PassageOutcome> {
    let from = data.port(&sailing.from)?;
    let to = data.port(&sailing.to)?;
    let from_zone = port_zone(world, data, &sailing.from);
    let to_zone = port_zone(world, data, &sailing.to);
    let start = profile.game_hours;
    let end = sailing.arrives_h.max(start);
    let span_min = (end - start) * 60.0;
    if payer == FarePayer::Driver {
        profile.spend(fare_usd);
    }
    let status = sailing_duty(world, data, sailing);
    profile
        .duty_log
        .record(status.key(), start, end, place, FERRY_DUTY_NOTE);
    profile.game_hours = end;
    let cycle_before = profile.hos.cycle_used_min();
    match status {
        PassageDuty::OffDuty => profile.hos.off_duty(span_min),
        PassageDuty::SleeperBerth => profile.hos.sleeper(span_min),
    }
    let cycle_restarted = profile.hos.cycle_restarted_since(cycle_before);
    profile.fatigue = hos::rest_sleep(profile.fatigue, span_min);
    profile.repay_stimulant_loan(end);
    let day = profile.market_day();
    profile.market.advance_to(day);
    let state = world
        .city(&to.city)
        .map(|c| c.state.clone())
        .unwrap_or_default();
    let rules = HosRules::for_jurisdiction(&state);
    let rules_changed = profile.hos.set_rules(rules).then_some(rules);
    Some(PassageOutcome {
        span_min,
        duty: status,
        fare_usd,
        cycle_restarted,
        rules_changed,
        zone_changed: (from_zone.offset_h != to_zone.offset_h).then_some(to_zone),
        from_city: from.city.clone(),
        to_city: to.city.clone(),
    })
}

/// Move a career across on `sailing` from the terminal, with no load: the
/// passage ([`cross`], the driver paying), then the career parked at the far
/// terminal and the board cache cleared. `None` when the sailing names a
/// port the data lacks.
pub fn apply_passage(
    profile: &mut Profile,
    world: &World,
    data: &FerryData,
    sailing: &Sailing,
    fare_usd: f64,
) -> Option<PassageOutcome> {
    apply_passage_paid_by(profile, world, data, sailing, fare_usd, FarePayer::Driver)
}

/// [`apply_passage`] with `payer` saying whose cash the fare comes from: the
/// carrier's, for a company driver dispatch sends home on the ship from a
/// port town with no road out for that carrier.
pub fn apply_passage_paid_by(
    profile: &mut Profile,
    world: &World,
    data: &FerryData,
    sailing: &Sailing,
    fare_usd: f64,
    payer: FarePayer,
) -> Option<PassageOutcome> {
    let place = profile.parked_at(world).name;
    let outcome = cross(profile, world, data, sailing, fare_usd, payer, &place)?;
    let to = data.port(&sailing.to)?;
    profile.current_city = to.city.clone();
    profile.parked_facility = to.terminal.clone();
    profile.dispatch_board_cache = None;
    let arrived_city = world.resolve_city_key(&to.city);
    profile.hos.apply_destination_goal_event(
        crate::models::destination_goal::DestinationGoalEvent::ArrivedInCity { city: arrived_city },
    );
    Some(outcome)
}

/// Move a career across on `sailing` under a load: the same passage, with
/// `payer` saying whose cash the fare comes from. The drive, the job and the
/// board are left alone; the game starts the drive from the far terminal.
pub fn apply_load_passage(
    profile: &mut Profile,
    world: &World,
    data: &FerryData,
    sailing: &Sailing,
    fare_usd: f64,
    payer: FarePayer,
) -> Option<PassageOutcome> {
    let place = data.port(&sailing.from)?.terminal.clone();
    cross(profile, world, data, sailing, fare_usd, payer, &place)
}

#[cfg(test)]
#[path = "ferry_tests.rs"]
mod tests;
