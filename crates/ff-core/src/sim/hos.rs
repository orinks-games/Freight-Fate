//! Hours of service, ELD duty status, fatigue, and the day/night clock.
//!
//! Hours-of-service rules running entirely on the in-game clock (the trip's
//! `game_minutes`, never wall time), selected by the jurisdiction under the
//! truck.
//!
//! The lower-48 rules retain their 7/3 and 8/2 sleeper split credits and
//! 70-hour/8-day on-duty cycle. Alaska and Canadian rule sets use the same
//! duty-status history with their jurisdiction-specific limits.
//!
//! Everything here is deterministic and platform-free so the headless tests
//! can exercise the rules directly.
//!
//! Port of `freight_fate/sim/hos.py`. The shift ledger lives in `clock`,
//! the logbook in `duty_log`; the constants, fatigue model, day/night clock
//! and overnight parking rolls stay here.

mod clock;
mod counted_under;
mod duty_log;
mod hours_state;
mod parked_rest;
mod personal_travel;
mod pyjson;
mod readouts;
mod restart;
mod safe_parking;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_relaxed_words;
#[cfg(test)]
mod tests_rest;
#[cfg(test)]
mod tests_restart;
mod warnings;
pub use warnings::HoursNotice;

pub use clock::{CycleEntry, HosClock, HosEvent, HosLimit};
pub use counted_under::{CountedUnder, CountedUnderEvent};
pub use duty_log::{DutyLog, DutySegment, DutyTotals};
pub use hours_state::{hours_text, HoursLeft, HoursLimit, HoursOwed, HoursState};
pub use parked_rest::{ParkedRest, ParkedRestEvent, RejoinedRest};
pub use personal_travel::{PersonalTravelEvent, PersonalTravelState, CANADA_PERSONAL_USE_KM};
pub use readouts::{GRACE_LINE, HOURS_OFF};
pub use restart::{RestartOffer, RestartPlace};
pub use safe_parking::{SafeParkingEvent, SafeParkingGrace, SafeParkingNotice};

use crate::pyfmt::{fmt_f, pct02, py_int, round_py_int};
use crate::pyrandom::PyRandom;

pub const HOS_MODES: [&str; 3] = ["realistic", "relaxed", "debug_off"];
pub const HOS_NON_ENFORCED_MODES: [&str; 2] = ["off", "debug_off"];
pub const DUTY_STATUSES: [&str; 4] = [
    "driving",
    "on_duty_not_driving",
    "off_duty",
    "sleeper_berth",
];
pub const RODS_WINDOW_HOURS: f64 = 8.0 * 24.0;
pub const SPLIT_SHORT_MIN: f64 = 120.0;
pub const SPLIT_SHORT_ALT_MIN: f64 = 180.0;
pub const SPLIT_LONG_MIN: f64 = 420.0;
pub const SPLIT_LONG_ALT_MIN: f64 = 480.0;
pub const HOS_HISTORY_MAX: usize = 96;
pub const HOS_SPLIT_REST_HISTORY_MAX: usize = 16;

/// Jurisdiction-specific hours-of-service rule set for a driver's current
/// location.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HosRules {
    #[default]
    Us,
    Alaska,
    CanadaSouth60,
    CanadaNorth60,
}

impl HosRules {
    /// Select the rule set for a state, province, or territory name.
    pub fn for_jurisdiction(state: &str) -> Self {
        match state.trim().to_ascii_lowercase().as_str() {
            "alaska" | "ak" => Self::Alaska,
            "yukon" | "yt" | "northwest territories" | "nt" | "nwt" | "nunavut" | "nu" => {
                Self::CanadaNorth60
            }
            "british columbia"
            | "bc"
            | "alberta"
            | "ab"
            | "saskatchewan"
            | "sk"
            | "manitoba"
            | "mb"
            | "ontario"
            | "on"
            | "quebec"
            | "qc"
            | "new brunswick"
            | "nb"
            | "nova scotia"
            | "ns"
            | "prince edward island"
            | "pe"
            | "pei"
            | "newfoundland and labrador"
            | "nl" => Self::CanadaSouth60,
            _ => Self::Us,
        }
    }

    /// Stable save-file key for this rule set.
    pub fn key(self) -> &'static str {
        match self {
            Self::Us => "us",
            Self::Alaska => "alaska",
            Self::CanadaSouth60 => "canada_south_60",
            Self::CanadaNorth60 => "canada_north_60",
        }
    }

    /// Whether these are the federal Canadian rules, south or north of 60.
    pub fn is_canadian(self) -> bool {
        matches!(self, Self::CanadaSouth60 | Self::CanadaNorth60)
    }

    /// Parse a saved rule key, defaulting unknown values to US rules.
    pub fn from_key(key: &str) -> Self {
        match key.trim().to_ascii_lowercase().as_str() {
            "alaska" => Self::Alaska,
            "canada_south_60" => Self::CanadaSouth60,
            "canada_north_60" => Self::CanadaNorth60,
            _ => Self::Us,
        }
    }
}

/// The full night a rest offers, chosen in one place for the rest menu, the
/// preview, the lot, the motel and their lines (director's review of brief
/// 2, 2026-11-25).
///
/// Eight consecutive hours off end the Canadian counts (SOR/2005-313 s.12
/// and s.13; north of 60, s.39) but not the US ones, which want 10 (49 CFR
/// 395.3(a)(1)). So the night is 8 hours only under Canadian rules on a road
/// that stays in Canada; a road ahead that enters the United States, or no
/// trip at all, gets the 10-hour night that clears both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FullNight {
    TenHours,
    EightHours,
}

impl FullNight {
    /// The night on offer under `rules`, with the road still ahead staying
    /// in Canada or not.
    pub fn choose(rules: HosRules, road_ahead_stays_in_canada: bool) -> Self {
        if rules.is_canadian() && road_ahead_stays_in_canada {
            Self::EightHours
        } else {
            Self::TenHours
        }
    }

    /// Minutes of consecutive rest the night takes.
    pub fn minutes(self) -> f64 {
        match self {
            Self::TenHours => SLEEP_MIN,
            Self::EightHours => CANADA_RESET_MIN,
        }
    }

    /// Whole hours, for the lines.
    pub fn hours(self) -> i64 {
        match self {
            Self::TenHours => 10,
            Self::EightHours => 8,
        }
    }

    /// The agent server's name for it.
    pub fn key(self) -> &'static str {
        match self {
            Self::TenHours => "ten_hours",
            Self::EightHours => "eight_hours",
        }
    }
}

/// minimum break that resets the 8-hour rule
pub const BREAK_MIN: f64 = 30.0;
/// a full 10-hour off-duty reset
pub const SLEEP_MIN: f64 = 600.0;

/// 49 CFR 395.3(b)(2): 70 on-duty hours in any 8 consecutive days.
pub const CYCLE_LIMIT_MIN: f64 = 70.0 * 60.0;
pub const CYCLE_WINDOW_MIN: f64 = 8.0 * 24.0 * 60.0;
/// 49 CFR 395.3(c): 34 consecutive off-duty hours restart the cycle.
pub const RESTART_MIN: f64 = 34.0 * 60.0;
/// READ: Alaska permits 15 hours of driving after 10 consecutive hours off
/// under 49 CFR 395.1(h)(1)(i).
/// <https://www.ecfr.gov/current/title-49/subtitle-B/chapter-III/subchapter-B/part-395/subpart-A/section-395.1>
pub const ALASKA_DRIVE_LIMIT_MIN: f64 = 15.0 * 60.0;
/// READ: Alaska permits 20 hours on duty after 10 consecutive hours off
/// under 49 CFR 395.1(h)(1)(i).
/// <https://www.ecfr.gov/current/title-49/subtitle-B/chapter-III/subchapter-B/part-395/subpart-A/section-395.1>
pub const ALASKA_ON_DUTY_LIMIT_MIN: f64 = 20.0 * 60.0;
/// DERIVED: 80 hours over the existing 8-day ledger for a carrier operating
/// every day under 49 CFR 395.1(h)(1)(i).
/// <https://www.ecfr.gov/current/title-49/subtitle-B/chapter-III/subchapter-B/part-395/subpart-A/section-395.1>
pub const ALASKA_CYCLE_LIMIT_MIN: f64 = 80.0 * 60.0;
/// ASSUMED: Alaska keeps the existing 34-hour restart; 49 CFR 395.1(h)(1)
/// does not specify a cycle restart.
/// <https://www.ecfr.gov/current/title-49/subtitle-B/chapter-III/subchapter-B/part-395/subpart-A/section-395.1>
pub const ALASKA_RESTART_MIN: f64 = RESTART_MIN;
/// READ: Canada south of 60 permits 13 hours driving and 14 hours on duty
/// in a day under SOR/2005-313 s.12, then 8 hours off under s.13.
/// <https://laws-lois.justice.gc.ca/eng/Regulations/SOR-2005-313/FullText.html>
pub const CANADA_SOUTH_DRIVE_LIMIT_MIN: f64 = 13.0 * 60.0;
/// READ: Canada south of 60 permits 14 hours on duty under SOR/2005-313 s.12.
/// <https://laws-lois.justice.gc.ca/eng/Regulations/SOR-2005-313/FullText.html>
pub const CANADA_SOUTH_ON_DUTY_LIMIT_MIN: f64 = 14.0 * 60.0;
/// READ: Canada south of 60 permits 16 elapsed hours after the last 8-hour
/// off-duty period under SOR/2005-313 s.13.
/// <https://laws-lois.justice.gc.ca/eng/Regulations/SOR-2005-313/FullText.html>
pub const CANADA_SOUTH_SHIFT_LIMIT_MIN: f64 = 16.0 * 60.0;
/// READ: Canada south of 60 permits 70 hours in 7 days under
/// SOR/2005-313 s.26.
/// <https://laws-lois.justice.gc.ca/eng/Regulations/SOR-2005-313/FullText.html>
pub const CANADA_SOUTH_CYCLE_LIMIT_MIN: f64 = 70.0 * 60.0;
/// READ: Canada north of 60 permits 15 hours driving and 18 hours on duty
/// under SOR/2005-313 s.39.
/// <https://laws-lois.justice.gc.ca/eng/Regulations/SOR-2005-313/FullText.html>
pub const CANADA_NORTH_DRIVE_LIMIT_MIN: f64 = 15.0 * 60.0;
/// READ: Canada north of 60 permits 18 hours on duty under SOR/2005-313 s.39.
/// <https://laws-lois.justice.gc.ca/eng/Regulations/SOR-2005-313/FullText.html>
pub const CANADA_NORTH_ON_DUTY_LIMIT_MIN: f64 = 18.0 * 60.0;
/// READ: Canada north of 60 permits 20 elapsed hours after the last 8-hour
/// off-duty period under SOR/2005-313 s.39.
/// <https://laws-lois.justice.gc.ca/eng/Regulations/SOR-2005-313/FullText.html>
pub const CANADA_NORTH_SHIFT_LIMIT_MIN: f64 = 20.0 * 60.0;
/// READ: Canada north of 60 permits 80 hours in 7 days under
/// SOR/2005-313 s.51.
/// <https://laws-lois.justice.gc.ca/eng/Regulations/SOR-2005-313/FullText.html>
pub const CANADA_NORTH_CYCLE_LIMIT_MIN: f64 = 80.0 * 60.0;
/// READ: 8 consecutive hours off reset the Canadian daily counts, south of
/// 60 under SOR/2005-313 s.13 and north of 60 under s.39.
/// <https://laws-lois.justice.gc.ca/eng/Regulations/SOR-2005-313/FullText.html>
pub const CANADA_RESET_MIN: f64 = 8.0 * 60.0;
/// READ: both Canadian cycle variants restart after 36 consecutive hours off
/// under SOR/2005-313 ss.28 and 53.
/// <https://laws-lois.justice.gc.ca/eng/Regulations/SOR-2005-313/FullText.html>
pub const CANADA_RESTART_MIN: f64 = 36.0 * 60.0;
/// READ: Canadian cycle 1 uses a rolling 7-day window under
/// SOR/2005-313 ss.26 and 39.
/// <https://laws-lois.justice.gc.ca/eng/Regulations/SOR-2005-313/FullText.html>
pub const CANADA_CYCLE_WINDOW_MIN: f64 = 7.0 * 24.0 * 60.0;
/// The ELD status line mentions the cycle once this little is left on it.
pub const CYCLE_SPEAK_MIN: f64 = 24.0 * 60.0;

/// Whether this mode enforces the elapsed shift window (14h US / 20h AK /
/// 14h & 16h CA). Only realistic does; relaxed enforces driving hours and
/// the 30-minute break without a shift window or weekly cycle cap.
pub fn enforces_shift_window(mode: &str) -> bool {
    mode == "realistic"
}

/// The cycle limit of a mode; `Some(CYCLE_LIMIT_MIN)` only in realistic mode
/// and `None` in relaxed, warnings_only, off, or debug_off.
pub fn cycle_limit(mode: &str) -> Option<f64> {
    (mode == "realistic").then_some(CYCLE_LIMIT_MIN)
}

/// (drive limit, duty window, driving allowed before a 30-minute break),
/// all in game minutes.
pub const REALISTIC_LIMITS: (f64, f64, f64) = (11.0 * 60.0, 14.0 * 60.0, 8.0 * 60.0);
/// Relaxed shares the same 11-hour drive and 8-hour-before-break limits
/// as realistic (while skipping the 14-hour shift window and weekly cycle).
pub const RELAXED_LIMITS: (f64, f64, f64) = REALISTIC_LIMITS;

/// `LIMITS[mode]`: the enforced limits of a mode, None for the modes that
/// enforce nothing.
pub fn limits(mode: &str) -> Option<(f64, f64, f64)> {
    match mode {
        "realistic" => Some(REALISTIC_LIMITS),
        "relaxed" => Some(RELAXED_LIMITS),
        _ => None,
    }
}

/// `mode in HOS_NON_ENFORCED_MODES`.
/// Whether lines name on-duty time: only under the full rules, where the
/// work day counts it. Under Relaxed on-duty time limits nothing, so no
/// spoken line names it outside the logbook (Orinks, 2026-12-09).
pub fn says_on_duty(mode: &str) -> bool {
    enforces_shift_window(mode)
}

/// "5 minutes on duty." under the full rules, "5 minutes." otherwise: the
/// time a piece of work takes, as its own sentence.
pub fn work_minutes_sentence(mode: &str, minutes: f64) -> String {
    let minutes = fmt_f(minutes, 0);
    if says_on_duty(mode) {
        format!("{minutes} minutes on duty.")
    } else {
        format!("{minutes} minutes.")
    }
}

/// The result line after a full night: "Driving hours reset." under
/// Relaxed; the work day, and weekly hours when a restart finished, under
/// the full rules.
pub fn hours_reset_text(mode: &str, weekly: bool) -> &'static str {
    match (says_on_duty(mode), weekly) {
        (false, _) => "Driving hours reset.",
        (true, false) => "Driving hours and work day reset.",
        (true, true) => "Driving hours, work day and weekly hours reset.",
    }
}

pub fn is_non_enforced(mode: &str) -> bool {
    HOS_NON_ENFORCED_MODES.contains(&mode)
}

/// `status in DUTY_STATUSES`.
pub fn is_duty_status(status: &str) -> bool {
    DUTY_STATUSES.contains(&status)
}

/// The spoken name of a duty status.
pub fn duty_status_label(status: &str) -> String {
    match status {
        "driving" => "driving".to_string(),
        "on_duty_not_driving" => "on duty, not driving".to_string(),
        "off_duty" => "off duty".to_string(),
        "sleeper_berth" => "sleeper berth".to_string(),
        other => other.replace('_', " "),
    }
}

// Rare road hazards reduces random road hazards to 20% so players who prefer
// fewer sudden obstacles can separate that choice from HOS enforcement.
pub const RELAXED_HAZARD_SCALE: f64 = 0.2;

/// Random road-hazard frequency multiplier for the `road_hazards` setting
/// ("normal" vs "rare").
pub fn road_hazard_scale(road_hazards: &str) -> f64 {
    if road_hazards == "rare" {
        RELAXED_HAZARD_SCALE
    } else {
        1.0
    }
}

/// Legacy HOS-keyed random road-hazard frequency multiplier.
pub fn hazard_scale(mode: &str) -> f64 {
    if mode == "relaxed" {
        RELAXED_HAZARD_SCALE
    } else {
        1.0
    }
}

pub const WARNING_THRESHOLDS_MIN: [f64; 3] = [120.0, 60.0, 30.0];

/// The Python raised `ValueError` here; the ledger methods panic with the
/// same message, since a negative or non-finite increment is a programming
/// error upstream, never player input.
fn positive_minutes(minutes: f64) -> f64 {
    if !minutes.is_finite() || minutes < 0.0 {
        panic!("HOS time increments must be finite positive minutes");
    }
    minutes
}

/// A span of time as it is spoken: minutes under an hour, whole hours as a
/// whole number ("3 hours", never "three point zero"), the rest to a tenth.
pub fn duration_text(hours: f64) -> String {
    let minutes = pyjson::py_max(0.0, hours * 60.0);
    if minutes < 60.0 {
        let text = fmt_f(minutes, 0);
        return if text == "1" {
            "1 minute".to_string()
        } else {
            format!("{text} minutes")
        };
    }
    let text = fmt_f(minutes / 60.0, 1);
    match text.strip_suffix(".0") {
        Some("1") => "1 hour".to_string(),
        Some(whole) => format!("{whole} hours"),
        None => format!("{text} hours"),
    }
}

// ---------------------------------------------------------------------------
// Fatigue
// ---------------------------------------------------------------------------

/// one quiet yawn, the first sign of the day wearing on the driver
pub const FATIGUE_WORN: f64 = 40.0;
/// yawns and a spoken warning
pub const FATIGUE_DROWSY: f64 = 60.0;
/// rumble strip drift, urgent warning
pub const FATIGUE_SEVERE: f64 = 80.0;

/// Escalating fines for failed roadside inspections while over hours.
pub const HOS_FINES: [f64; 4] = [200.0, 500.0, 1000.0, 2000.0];
/// Relaxed mode keeps the 11/14/30 clock and halves the ticket.
pub const RELAXED_FINE_SCALE: f64 = 0.5;
/// Relaxed mode also thins scale-house inspection-lane odds.
pub const RELAXED_INSPECTION_SCALE: f64 = 0.5;

/// Fine for this inspection, scaled down in relaxed mode.
pub fn hos_fine(mode: &str, prior_count: i64) -> f64 {
    let base = HOS_FINES[(prior_count as usize).min(HOS_FINES.len() - 1)];
    if mode == "relaxed" {
        base * RELAXED_FINE_SCALE
    } else {
        base
    }
}

pub const HOS_REPUTATION_HIT: f64 = 3.0;
pub const FATIGUE_COFFEE_RELIEF: f64 = 8.0;
pub const FATIGUE_BREAK_RELIEF: f64 = 35.0;
pub const FATIGUE_SHOULDER_FLOOR: f64 = 30.0;
/// How long before a sleep/duty limit the shoulder-sleep option opens up, paired
/// with a reachability check (no stop you can legally reach before the limit).
/// A real driver starts hunting for parking a couple of hours out, not in the
/// last half hour -- 30 min left you stranded with no action available.
pub const SHOULDER_SLEEP_LIMIT_BUFFER_MIN: f64 = 120.0;
pub const SHOULDER_FINE_CHANCE: f64 = 0.15;
/// Base only: models/enforcement.citation_fine scales it for priors and zone.
pub const SHOULDER_FINE: f64 = 400.0;
pub const SHOULDER_DAMAGE_CHANCE: f64 = 0.10;
pub const SHOULDER_DAMAGE_PCT: f64 = 3.0;

/// Fatigue points per game minute of continuous driving.
///
/// About 8 daytime hours to the drowsy threshold; night driving gets
/// there in under 6.
pub fn fatigue_rate_per_min(night: bool) -> f64 {
    if night {
        0.17
    } else {
        0.115
    }
}

/// Fatigue points gained while awake for `minutes` of game time starting at
/// `start_game_hours`. Uses [`fatigue_rate_per_min`] with the same day/night
/// clock as driving, so sitting awake off duty matches the road model.
///
/// Pass a local wall-clock hour (`timezones::to_local`) so day and night
/// follow the sun where the driver actually is.
pub fn awake_fatigue_gain(start_game_hours: f64, minutes: f64) -> f64 {
    awake_fatigue_gain_scaled(start_game_hours, minutes, |_| 1.0)
}

/// [`awake_fatigue_gain`] with each minute's rate multiplied by
/// `scale(hours_since_start)`, for factors that change part way through the
/// stretch (a coffee buff wearing off, say).
pub fn awake_fatigue_gain_scaled(
    start_game_hours: f64,
    minutes: f64,
    scale: impl Fn(f64) -> f64,
) -> f64 {
    let minutes = finite_minutes(minutes);
    if minutes <= 0.0 {
        return 0.0;
    }
    let whole = minutes.floor() as i64;
    let mut gain = 0.0;
    for i in 0..whole {
        let offset = (i as f64) / 60.0;
        gain += fatigue_rate_per_min(is_night(start_game_hours + offset)) * scale(offset);
    }
    let frac = minutes - whole as f64;
    if frac > 0.0 {
        let offset = (whole as f64) / 60.0;
        gain += fatigue_rate_per_min(is_night(start_game_hours + offset)) * scale(offset) * frac;
    }
    gain
}

fn finite_minutes(minutes: f64) -> f64 {
    if minutes.is_finite() {
        minutes.max(0.0)
    } else {
        0.0
    }
}

/// Share of the continuous-driving fatigue rate that on-duty time spent not
/// driving costs: fueling, the walk-around, dock time, inspections, repairs
/// waited out at the truck, and sitting stopped at the wheel.
///
/// ASSUMED tuning, not a measured figure: the August realism audit's
/// suggestion (item A4), carried into `docs/fatigue-design.md` part 2. Work
/// at the truck carries less of the vigilance load the road does; a third
/// of the rate makes a four-hour daytime dock wait cost about 9 points.
pub const ON_DUTY_FATIGUE_FACTOR: f64 = 1.0 / 3.0;

/// Fatigue gained over `minutes` on duty not driving from local hour
/// `start_local_hours`, by day and night like driving.
/// `scale(hours_since_start)` carries the driving mode's fatigue setting
/// and any food or drink buff, as it does for driving.
pub fn on_duty_fatigue_gain(
    start_local_hours: f64,
    minutes: f64,
    scale: impl Fn(f64) -> f64,
) -> f64 {
    awake_fatigue_gain_scaled(start_local_hours, minutes, |h| {
        ON_DUTY_FATIGUE_FACTOR * scale(h)
    })
}

/// Share of the continuous-driving fatigue rate a classroom day costs.
///
/// ASSUMED tuning, not a measured figure. [`fatigue_rate_per_min`] is the
/// rate for driving, which carries a vigilance load a seat in a classroom
/// does not; half that rate puts an 8-hour day class taken at 10 near 38.
pub const CLASSROOM_FATIGUE_FACTOR: f64 = 0.5;

/// Longest single class day, in minutes. Schools teach in day-length blocks.
pub const COURSE_CLASS_DAY_MAX_MIN: f64 = 8.0 * 60.0;

/// Local hour a multi-day course's class day starts: 8 AM to 4 PM. Schools
/// teach in the daytime and students sleep at night.
pub const COURSE_CLASS_DAY_START_LOCAL_H: f64 = 8.0;

/// A course this long or longer (minutes) runs as several class days with a
/// night's sleep between them, not one unbroken stretch awake.
///
/// This is a cliff: walking in at 50 at 8 AM, a 599-minute course ends near
/// 84.4 and a 600-minute one at 27.6, the fixed daytime class day. No course
/// sits near it -- the single-day courses run 4 to 8 hours, the multi-day
/// one 24.
pub const COURSE_MULTI_DAY_MIN: f64 = 10.0 * 60.0;

/// Fatigue when a course of `minutes` starting at local hour
/// `start_local_hours` ends, given `arrival` fatigue.
///
/// A short course adds classroom-rate awake fatigue to what the driver
/// walked in with, on the real clock: a short course can run into the
/// evening. A course of [`COURSE_MULTI_DAY_MIN`] or more is several class
/// days with sleep between, so only the last class day counts, scored as a
/// fixed 8 AM to 4 PM local block whatever hour the course started, and it
/// replaces the arrival fatigue rather than adding to it.
///
/// `scale(hours_since_course_start)` multiplies each minute's rate on top
/// of the classroom factor: food and drink buffs, the driving mode's
/// fatigue setting.
pub fn course_fatigue(
    arrival: f64,
    start_local_hours: f64,
    minutes: f64,
    scale: impl Fn(f64) -> f64,
) -> f64 {
    let minutes = finite_minutes(minutes);
    let classroom = |h: f64| CLASSROOM_FATIGUE_FACTOR * scale(h);
    if minutes >= COURSE_MULTI_DAY_MIN {
        let class_start = last_class_day_start(start_local_hours, minutes);
        let offset_h = class_start - start_local_hours;
        let gain = awake_fatigue_gain_scaled(class_start, COURSE_CLASS_DAY_MAX_MIN, |h| {
            classroom(offset_h + h)
        });
        gain.clamp(0.0, 100.0)
    } else {
        (arrival + awake_fatigue_gain_scaled(start_local_hours, minutes, classroom)).min(100.0)
    }
}

/// Local hours at which a multi-day course's last class day starts: the
/// latest 8 AM whose class day ends by the end of the course, or, if none
/// fits after the start, the first 8 AM after it. Only buff timing reads
/// where the block falls; the class day itself is always daytime.
fn last_class_day_start(start_local_hours: f64, minutes: f64) -> f64 {
    let day_h = COURSE_CLASS_DAY_MAX_MIN / 60.0;
    let latest_start = start_local_hours + minutes / 60.0 - day_h;
    let latest = latest_start - (latest_start - COURSE_CLASS_DAY_START_LOCAL_H).rem_euclid(24.0);
    if latest >= start_local_hours {
        latest
    } else {
        start_local_hours + (COURSE_CLASS_DAY_START_LOCAL_H - start_local_hours).rem_euclid(24.0)
    }
}

/// Scale factor for hazard reaction windows: 1.0 fresh, 0.6 exhausted.
pub fn reaction_window_mult(fatigue: f64) -> f64 {
    if fatigue <= FATIGUE_DROWSY {
        return 1.0;
    }
    let t = pyjson::py_min(1.0, (fatigue - FATIGUE_DROWSY) / (100.0 - FATIGUE_DROWSY));
    1.0 - 0.4 * t
}

/// Fatigue after a 30-minute break.
pub fn rest_break(fatigue: f64) -> f64 {
    pyjson::py_max(0.0, fatigue - FATIGUE_BREAK_RELIEF)
}

/// Fatigue after a short food and coffee stop.
pub fn rest_coffee_break(fatigue: f64) -> f64 {
    pyjson::py_max(0.0, fatigue - FATIGUE_COFFEE_RELIEF)
}

/// Fatigue points a proper sleep takes off per hour: sleeper parking, a
/// motel, the terminal bunk room, an out-of-service rest, and the bunk while
/// a co-driver drives.
///
/// ASSUMED tuning, not a measured figure (`docs/fatigue-design.md` part 5):
/// ten hours clears 80, so a driver who beds down past 80 wakes with some
/// left.
pub const SLEEP_RELIEF_PER_HOUR: f64 = 8.0;

/// Fatigue points poor sleep takes off per hour: the lot, the shoulder, a
/// chain control. ASSUMED tuning, like [`SLEEP_RELIEF_PER_HOUR`]; poor sleep
/// also never goes below [`FATIGUE_SHOULDER_FLOOR`].
pub const POOR_SLEEP_RELIEF_PER_HOUR: f64 = 5.0;

/// Fatigue after `minutes` of proper sleep.
pub fn rest_sleep(fatigue: f64, minutes: f64) -> f64 {
    let relief = SLEEP_RELIEF_PER_HOUR * finite_minutes(minutes) / 60.0;
    pyjson::py_max(0.0, fatigue - relief)
}

/// Fatigue after `minutes` of poor sleep: never below 30, and never more
/// than the driver lay down with.
pub fn rest_poor_sleep(fatigue: f64, minutes: f64) -> f64 {
    if fatigue <= FATIGUE_SHOULDER_FLOOR {
        return fatigue;
    }
    let relief = POOR_SLEEP_RELIEF_PER_HOUR * finite_minutes(minutes) / 60.0;
    pyjson::py_max(FATIGUE_SHOULDER_FLOOR, fatigue - relief)
}

pub fn rest_sleeper_split(fatigue: f64, minutes: f64, completed: bool) -> f64 {
    let relief = if minutes <= 180.0 { 18.0 } else { 55.0 };
    let floor = if completed { 10.0 } else { 20.0 };
    pyjson::py_min(
        fatigue,
        pyjson::py_max(floor, pyjson::py_max(0.0, fatigue - relief)),
    )
}

// ---------------------------------------------------------------------------
// Day/night clock
// ---------------------------------------------------------------------------

pub const DAWN_START: f64 = 5.0;
pub const DAY_START: f64 = 7.0;
pub const DUSK_START: f64 = 19.0;
pub const NIGHT_START: f64 = 21.0;

/// Python `game_hours % 24.0`: the result carries the divisor's sign.
pub fn clock_hour(game_hours: f64) -> f64 {
    game_hours.rem_euclid(24.0)
}

pub fn time_of_day(game_hours: f64) -> &'static str {
    let h = clock_hour(game_hours);
    if (DAWN_START..DAY_START).contains(&h) {
        return "dawn";
    }
    if (DAY_START..DUSK_START).contains(&h) {
        return "day";
    }
    if (DUSK_START..NIGHT_START).contains(&h) {
        return "dusk";
    }
    "night"
}

pub fn is_night(game_hours: f64) -> bool {
    time_of_day(game_hours) == "night"
}

/// Hours of a continuous drive of `drive_h` hours, leaving at local hour
/// `start_local_hours`, that fall at night by [`is_night`] (9 PM to 5 AM).
///
/// Pass a local hour (`timezones::to_local`), as the clock the driver
/// leaves by; the zone is held for the whole drive.
pub fn night_driving_hours(start_local_hours: f64, drive_h: f64) -> f64 {
    if !start_local_hours.is_finite() || !drive_h.is_finite() || drive_h <= 0.0 {
        return 0.0;
    }
    let end = start_local_hours + drive_h;
    // Night k runs from 9 PM on day k to 5 AM the next morning.
    let night_len = 24.0 - NIGHT_START + DAWN_START;
    let first = ((start_local_hours - NIGHT_START - night_len) / 24.0).floor() as i64;
    let last = ((end - NIGHT_START) / 24.0).ceil() as i64;
    (first..=last)
        .map(|day| {
            let from = day as f64 * 24.0 + NIGHT_START;
            let to = from + night_len;
            (to.min(end) - from.max(start_local_hours)).max(0.0)
        })
        .sum()
}

/// "About 4 hours of night driving." for a drive of `drive_h` hours leaving
/// at local hour `start_local_hours`; `None` when it rounds to no hours.
pub fn night_driving_line(start_local_hours: f64, drive_h: f64) -> Option<String> {
    match night_driving_hours(start_local_hours, drive_h).round() as i64 {
        n if n <= 0 => None,
        1 => Some("About 1 hour of night driving.".to_string()),
        n => Some(format!("About {n} hours of night driving.")),
    }
}

/// Spoken 12-hour clock: '6 AM', '11:24 PM'.
pub fn clock_text(game_hours: f64) -> String {
    let h = clock_hour(game_hours);
    let mut hour = py_int(h);
    let mut minute = round_py_int((h - py_int(h) as f64) * 60.0);
    if minute == 60 {
        hour = (hour + 1) % 24;
        minute = 0;
    }
    let ampm = if hour < 12 { "AM" } else { "PM" };
    let h12 = match hour % 12 {
        0 => 12,
        rest => rest,
    };
    if minute == 0 {
        return format!("{h12} {ampm}");
    }
    format!("{h12}:{} {ampm}", pct02(minute))
}

// ---------------------------------------------------------------------------
// Overnight truck parking
// ---------------------------------------------------------------------------

/// 8 PM .. 4 AM
pub const PARKING_CRUNCH_START: f64 = 20.0;
pub const PARKING_CRUNCH_END: f64 = 4.0;

/// Chance the lot is full, rising through the evening; 0 outside 8 PM-4 AM.
///
/// `spaces` is the surveyed truck-parking capacity (FHWA Jason's Law via BTS
/// NTAD) when known: a handful of spots fills earlier than a big travel-center
/// lot. 0 (unsurveyed) keeps the flat baseline.
pub fn parking_full_probability(game_hours: f64, spaces: i64) -> f64 {
    let h = clock_hour(game_hours);
    if (PARKING_CRUNCH_END..PARKING_CRUNCH_START).contains(&h) {
        return 0.0;
    }
    let hours_past_8pm = (h - PARKING_CRUNCH_START).rem_euclid(24.0);
    let p = pyjson::py_min(0.8, 0.2 + 0.1 * hours_past_8pm);
    if spaces <= 0 {
        return p;
    }
    if spaces <= 15 {
        return pyjson::py_min(0.9, p + 0.15);
    }
    if spaces >= 100 {
        return p * 0.6;
    }
    if spaces >= 40 {
        return p * 0.85;
    }
    p
}

/// Deterministic per trip seed and stop, so saves and tests reproduce it.
pub fn parking_is_full(trip_seed: i64, stop_mi: f64, game_hours: f64, spaces: i64) -> bool {
    let p = parking_full_probability(game_hours, spaces);
    if p <= 0.0 {
        return false;
    }
    let mut rng = PyRandom::new_from_str(&format!(
        "parking:{trip_seed}:{}",
        round_py_int(stop_mi * 10.0)
    ));
    rng.random() < p
}

/// Deterministic 15 percent chance of a fine for shoulder parking.
pub fn shoulder_fine_due(trip_seed: i64, stop_mi: f64) -> bool {
    let mut rng = PyRandom::new_from_str(&format!(
        "shoulder:{trip_seed}:{}",
        round_py_int(stop_mi * 10.0)
    ));
    rng.random() < SHOULDER_FINE_CHANCE
}

/// Deterministic small chance of minor damage while sleeping on the shoulder.
pub fn shoulder_damage_due(trip_seed: i64, stop_mi: f64) -> bool {
    let mut rng = PyRandom::new_from_str(&format!(
        "shoulder-damage:{trip_seed}:{}",
        round_py_int(stop_mi * 10.0)
    ));
    rng.random() < SHOULDER_DAMAGE_CHANCE
}
