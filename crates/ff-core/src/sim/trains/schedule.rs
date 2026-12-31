//! Which train, when, and for how long: the numbers behind every draw, and
//! the fairness rules in `docs/train-activity-design.md`.
//!
//! Every draw comes from its own stream, seeded by the trip, the record and
//! the hour ([`stream`]), so no other system's draws move.

use crate::pyrandom::PyRandom;

use super::route::LineFacts;
use super::train::{self, Consist, FPS_PER_MPH, LOCO_FT};

/// Ordinary braking for a loaded truck, ft/s² (assumed: about 0.15 g, well
/// inside what the truck's brakes give).
pub const ORDINARY_DECEL_FPS2: f64 = 4.9;
/// The comfortable rate a committed stop is planned on, ft/s² (assumed:
/// about 0.1 g).
pub const PLANNED_DECEL_FPS2: f64 = 3.3;
/// A driver's reaction to the call, seconds (assumed, AASHTO's 2.5 s
/// perception-reaction time).
pub const REACT_S: f64 = 2.5;
/// The truck stops this far short of the nearest rail (read: 49 CFR 392.10
/// gives 15 to 50 feet; the middle).
pub const STOP_SHORT_FT: f64 = 30.0;
/// The bell starts at least this long before the train (read: 49 CFR
/// 234.225 sets 20 seconds; two more in hand).
pub const WARN_S: f64 = 22.0;
/// Gates rising after the last car (assumed, the length of a gate motor run).
pub const CLEAR_S: f64 = 6.0;
/// A stop for a train lasts this long, real seconds (design rule).
pub const STOP_MIN_S: f64 = 15.0;
pub const STOP_MAX_S: f64 = 45.0;
/// The chance a crossing is active when the truck arrives never passes this
/// (design rule).
pub const MAX_CHANCE: f64 = 0.12;
/// No two stops for a train within this many real seconds (design rule).
pub const STOP_SPACING_S: f64 = 600.0;
/// No stop for a train within this many real seconds of a customs booth,
/// a scale or an inspection (design rule).
pub const ENFORCEMENT_CLEAR_S: f64 = 120.0;
/// A train that waits for the truck reaches the crossing this long after the
/// truck has cleared it, so its warning starts once the truck is past.
pub const BEHIND_S: f64 = WARN_S + 2.0;
/// Daylight hours for `trains_day` (assumed: the FRA inventory's day count
/// is 6 AM to 6 PM; the export proposal keeps that split).
pub const DAY_FROM_H: f64 = 6.0;
pub const DAY_TO_H: f64 = 18.0;

/// The random stream for one record in one hour.
pub fn stream(seed: i64, key: &str, hour: f64) -> PyRandom {
    let hour = hour.rem_euclid(24.0).floor() as i64;
    PyRandom::new_from_str(&format!("trains|{seed}|{key}|{hour}"))
}

/// Through trains an hour on a line at the local `hour` (derived: the day
/// or night count over its hours).
pub fn trains_per_hour(line: &LineFacts, hour: f64) -> f64 {
    let h = hour.rem_euclid(24.0);
    if (DAY_FROM_H..DAY_TO_H).contains(&h) {
        line.trains_day.max(0.0) / (DAY_TO_H - DAY_FROM_H)
    } else {
        line.trains_night.max(0.0) / (24.0 - (DAY_TO_H - DAY_FROM_H))
    }
}

/// The line's speed, or the consist's default where the record has none.
pub fn line_speed(line: &LineFacts, consist: Consist) -> f64 {
    if line.speed_mph > 0.0 {
        line.speed_mph
    } else {
        train::row(consist).default_mph
    }
}

/// Feet the truck needs to stop with ordinary braking from `mph`, the
/// reaction included, to the stop line.
pub fn stop_need_ft(mph: f64) -> f64 {
    let v = mph.max(0.0) * FPS_PER_MPH;
    v * v / (2.0 * ORDINARY_DECEL_FPS2) + REACT_S * v + STOP_SHORT_FT
}

/// Feet from the crossing at which the draw is made: far enough for the
/// call, the reaction and a comfortable stop.
pub fn commit_ft(mph: f64) -> f64 {
    let v = mph.max(0.0) * FPS_PER_MPH;
    (v * v / (2.0 * PLANNED_DECEL_FPS2) + 6.0 * v + STOP_SHORT_FT).max(600.0)
}

/// Seconds until a truck `ahead_ft` short of the crossing at `mph` is
/// stopped at the line, braking at the planned rate after a reaction.
pub fn time_to_halt_s(ahead_ft: f64, mph: f64) -> f64 {
    let v = mph.max(0.0) * FPS_PER_MPH;
    let room = (ahead_ft - STOP_SHORT_FT).max(0.0);
    if v < 1.0 {
        // Creeping: the driver closes at walking pace.
        return room / 5.0;
    }
    let brake_ft = v * v / (2.0 * PLANNED_DECEL_FPS2);
    let cruise_ft = (room - brake_ft).max(0.0);
    cruise_ft / v + v / PLANNED_DECEL_FPS2
}

/// How long one train holds a crossing, seconds: its warning, its pass and
/// the gates rising (derived, for the chance).
pub fn block_s(line: &LineFacts, consist: Consist) -> f64 {
    let row = train::row(consist);
    let cars = f64::from(row.min_cars + row.max_cars) / 2.0;
    let len = cars * row.car_ft + f64::from(row.locos) * LOCO_FT;
    WARN_S + len / (line_speed(line, consist) * FPS_PER_MPH) + CLEAR_S
}

/// The chance the crossing is active when the truck arrives (derived: trains
/// an hour times the hours one blocks it, capped).
pub fn active_chance(line: &LineFacts, hour: f64) -> f64 {
    let rate = trains_per_hour(line, hour);
    (rate * block_s(line, Consist::Mixed) / 3600.0).clamp(0.0, MAX_CHANCE)
}

/// A committed train's plan, in real seconds from the commit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plan {
    pub consist: Consist,
    pub speed_mph: f64,
    pub length_ft: f64,
    /// Seconds until the locomotive reaches the crossing. Zero or less for a
    /// train drawn already part of the way across.
    pub arrive_s: f64,
    /// Seconds from the commit until the last car clears.
    pub clear_s: f64,
    /// The stop the plan aims at, from halt to idle.
    pub wait_s: f64,
}

/// Plan a train that stops a truck `ahead_ft` short at `mph`. `wait_s` is
/// the drawn stop, between [`STOP_MIN_S`] and [`STOP_MAX_S`].
pub fn plan(
    line: &LineFacts,
    consist: Consist,
    ahead_ft: f64,
    mph: f64,
    wait_s: f64,
    cars_share: f64,
) -> Plan {
    let row = train::row(consist);
    let speed = line_speed(line, consist);
    let fps = speed * FPS_PER_MPH;
    let halt = time_to_halt_s(ahead_ft, mph);
    // The signal goes idle `wait_s` after the halt; the last car clears
    // CLEAR_S before that.
    let clear_at = halt + wait_s - CLEAR_S;
    let span = |cars: u32| f64::from(cars) * row.car_ft + f64::from(row.locos) * LOCO_FT;
    let (min_len, max_len) = (span(row.min_cars), span(row.max_cars));
    // The length that arrives with the full warning and clears on time.
    let warned = (clear_at - WARN_S) * fps;
    let (length, arrive) = if warned >= min_len {
        let length = warned.min(max_len);
        (length, clear_at - length / fps)
    } else {
        // Too short a wait for a whole train behind a full warning: the
        // train was already crossing before the truck came near. A drawn
        // length, at least as long as the time left.
        let drawn = min_len + (max_len - min_len) * cars_share.clamp(0.0, 1.0);
        let length = drawn
            .max(clear_at.max(0.0) * fps)
            .min(max_len.max(clear_at * fps));
        (length, clear_at - length / fps)
    };
    Plan {
        consist,
        speed_mph: speed,
        length_ft: length,
        arrive_s: arrive,
        clear_s: clear_at,
        wait_s,
    }
}
