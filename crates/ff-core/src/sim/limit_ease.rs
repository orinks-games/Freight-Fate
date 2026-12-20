//! How much road a slowdown for a lower posted limit takes, under the clock
//! the game actually runs.
//!
//! The truck's physics steps in real seconds and only the road it covers is
//! compressed (`Trip::update`), and the compression itself falls with speed
//! below `FULL_COMPRESSION_MPH` (`Trip::effective_time_scale`). So a
//! slowdown from 70 to 40 at standard pacing covers its first miles at the
//! full pace and its last ones at less. Pricing the whole of it at the
//! compression the truck starts at charged road the truck never covers, and
//! cruise reached a lower limit a half a minute before its sign (agent drive
//! through La Crosse on US-183, 2026-12-09).
//!
//! Everything here is a pure function of speeds, a deceleration and the
//! clock, so the distance law can be pinned by a table and shared by
//! whoever needs it.

use crate::sim::trip_models::{FULL_COMPRESSION_MPH, LOW_SPEED_TIME_SCALE};

/// The clock compression at `speed_mph` for a trip paced at `full`: the low
/// speed floor while stopped or crawling, ramping to the full pace at
/// `FULL_COMPRESSION_MPH`. The one definition of that ramp;
/// `Trip::effective_time_scale` reads it.
pub fn paced_time_scale(full: f64, speed_mph: f64) -> f64 {
    let floor = LOW_SPEED_TIME_SCALE.min(full);
    let ramp = (speed_mph.max(0.0) / FULL_COMPRESSION_MPH).min(1.0);
    floor + (full - floor) * ramp
}

/// Which clock a slowdown runs on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EaseClock {
    /// The ordinary paced clock at `full`: compression follows the speed.
    Paced(f64),
    /// A clock pinned at one compression whatever the speed: real time for
    /// an exit approach or a police stop.
    Fixed(f64),
}

impl EaseClock {
    /// Compression at `speed_mph`.
    pub fn scale_at(self, speed_mph: f64) -> f64 {
        match self {
            EaseClock::Paced(full) => paced_time_scale(full.max(1.0), speed_mph),
            EaseClock::Fixed(scale) => scale.max(0.0),
        }
    }

    /// `∫ v · scale(v) dv` from 0 to `v` (mph² times the compression).
    fn antiderivative(self, v: f64) -> f64 {
        match self {
            EaseClock::Fixed(scale) => scale.max(0.0) * v * v / 2.0,
            EaseClock::Paced(full) => {
                let full = full.max(1.0);
                let floor = LOW_SPEED_TIME_SCALE.min(full);
                let knee = FULL_COMPRESSION_MPH;
                let ramped =
                    |u: f64| floor * u * u / 2.0 + (full - floor) * u * u * u / (3.0 * knee);
                if v <= knee {
                    ramped(v)
                } else {
                    ramped(knee) + full * (v * v - knee * knee) / 2.0
                }
            }
        }
    }
}

/// Map miles covered slowing from `from_mph` to `to_mph` at a steady
/// `decel_mph_per_s` of real deceleration, the compression following the
/// speed the whole way down. Zero when there is nothing to shed.
pub fn slowdown_mi(from_mph: f64, to_mph: f64, decel_mph_per_s: f64, clock: EaseClock) -> f64 {
    let from = from_mph.max(0.0);
    let to = to_mph.max(0.0);
    if to >= from || decel_mph_per_s <= 0.0 {
        return 0.0;
    }
    // ds = v · scale(v) / 3600 · dt, and dt = dv / decel.
    (clock.antiderivative(from) - clock.antiderivative(to)) / (3600.0 * decel_mph_per_s)
}

/// Map miles `seconds` real seconds take at a steady `mph`.
pub fn real_seconds_mi(seconds: f64, mph: f64, clock: EaseClock) -> f64 {
    seconds.max(0.0) * mph.max(0.0) * clock.scale_at(mph) / 3600.0
}

/// How a closing brake slows the truck onto a lower number: in proportion
/// to the overspeed (`gain_per_s` mph per second for each mph over), never
/// harder than `max_mph_per_s`, and counted as arrived once the truck is
/// within `settle_over_mph` of the number, where the trim feathers off.
///
/// A steady deceleration is the case `gain_per_s` = infinity; the taper is
/// what it misses. Braking in proportion, a 5 mph drop takes several
/// seconds to settle that a steady rate prices at two, and a law that
/// planned only the steady rate arrived over the number on small drops
/// unless its margin was padded for every drop (cruise ease bench,
/// 2026-12-09).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClosingTrim {
    pub gain_per_s: f64,
    pub max_mph_per_s: f64,
    pub settle_over_mph: f64,
}

impl ClosingTrim {
    /// The deceleration at `over_mph` over the number, mph per second.
    pub fn decel_at(&self, over_mph: f64) -> f64 {
        (self.gain_per_s * over_mph.max(0.0)).min(self.max_mph_per_s)
    }
}

/// Map miles covered slowing from `from_mph` onto `hold_mph` under `trim`,
/// until within its settle band, the compression following the speed.
pub fn trimmed_slowdown_mi(
    from_mph: f64,
    hold_mph: f64,
    trim: ClosingTrim,
    clock: EaseClock,
) -> f64 {
    let settled = hold_mph.max(0.0) + trim.settle_over_mph.max(0.0);
    let mut v = from_mph.max(0.0);
    if v <= settled || trim.max_mph_per_s <= 0.0 || trim.gain_per_s <= 0.0 {
        return 0.0;
    }
    // The steady stretch at the ceiling, in closed form.
    let knee = hold_mph.max(0.0) + trim.max_mph_per_s / trim.gain_per_s;
    let mut miles = 0.0;
    if v > knee.max(settled) {
        let to = knee.max(settled);
        miles += slowdown_mi(v, to, trim.max_mph_per_s, clock);
        v = to;
    }
    // The taper, stepped a twentieth of a mile an hour at a time: each step
    // takes dv / decel real seconds at the step's mean speed.
    const STEP_MPH: f64 = 0.05;
    while v > settled + 1e-9 {
        let next = (v - STEP_MPH).max(settled);
        let mean = (v + next) / 2.0;
        let seconds = (v - next) / trim.decel_at(mean - hold_mph);
        miles += seconds * mean * clock.scale_at(mean) / 3600.0;
        v = next;
    }
    miles
}

/// The whole window: the slowdown under `trim`, then `margin_s` real
/// seconds at the new number, so the truck is on it a few seconds before
/// the sign rather than at it.
pub fn limit_ease_mi(
    from_mph: f64,
    hold_mph: f64,
    trim: ClosingTrim,
    margin_s: f64,
    clock: EaseClock,
) -> f64 {
    trimmed_slowdown_mi(from_mph, hold_mph, trim, clock)
        + real_seconds_mi(margin_s, hold_mph.min(from_mph).max(0.0), clock)
}

/// The speed the truck may still be doing `ahead_mi` of trip road short of a
/// street corner and come down to `advise_mph` there, on the profile the
/// speed keeper's corner window is planned on.
///
/// Derivation. The truck sheds at `decel_mps2` and reaches the corner's
/// number `settle_s` real seconds of road before the corner, so the road
/// left to shed in is the road to the corner less `settle_s * advise`.
/// Trip road is real road times the clock's compression, so on a clock at
/// `scale` the truck has `ahead / scale` of real road. From v^2 = u^2 + 2as,
/// the speed that lands on the number is
///
/// ```text
/// v = sqrt(advise^2 + 2 * decel * (ahead / scale - settle_s * advise))
/// ```
///
/// never under the advise speed itself. Planned on the same rate, settle
/// and clock as the window that opened the ease, so the keeper arrives where
/// that window assumed instead of stepping down to the number at once and
/// crawling the rest of the road to the corner on the real clock.
pub fn corner_profile_mph(
    advise_mph: f64,
    ahead_mi: f64,
    scale: f64,
    decel_mps2: f64,
    settle_s: f64,
) -> f64 {
    const MPH_PER_MPS: f64 = 2.236_936_292_054_402;
    const METERS_PER_MILE: f64 = 1609.344;
    let advise = advise_mph.max(0.0) / MPH_PER_MPS;
    let real_m = ahead_mi.max(0.0) * METERS_PER_MILE / scale.max(1e-6);
    let shed_m = real_m - settle_s.max(0.0) * advise;
    if shed_m <= 0.0 {
        return advise_mph;
    }
    let v = (advise * advise + 2.0 * decel_mps2.max(0.0) * shed_m).sqrt();
    (v * MPH_PER_MPS).max(advise_mph)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numerical integration of the same law, step by step in real time.
    fn stepped(from: f64, to: f64, decel: f64, clock: EaseClock) -> f64 {
        let dt = 1e-4;
        let (mut v, mut miles) = (from, 0.0);
        while v > to {
            let next = (v - decel * dt).max(to);
            let mean = (v + next) / 2.0;
            miles += mean * clock.scale_at(mean) * dt / 3600.0;
            v = next;
        }
        miles
    }

    #[test]
    fn the_ramp_is_the_floor_at_a_stop_and_the_full_pace_at_the_knee() {
        assert_eq!(paced_time_scale(20.0, 0.0), LOW_SPEED_TIME_SCALE);
        assert_eq!(paced_time_scale(20.0, FULL_COMPRESSION_MPH), 20.0);
        assert_eq!(paced_time_scale(20.0, 70.0), 20.0);
        assert_eq!(paced_time_scale(20.0, 25.0), 12.0);
        // Real time has no floor above it.
        assert_eq!(paced_time_scale(1.0, 0.0), 1.0);
        assert_eq!(paced_time_scale(1.0, 70.0), 1.0);
    }

    #[test]
    fn the_closed_form_matches_stepping_the_slowdown() {
        // (from, to, decel mph/s, clock)
        let table = [
            (70.0, 35.0, 2.237, EaseClock::Paced(20.0)),
            (70.0, 35.0, 2.237, EaseClock::Paced(10.0)),
            (70.0, 35.0, 2.237, EaseClock::Paced(1.0)),
            (75.0, 60.0, 2.237, EaseClock::Paced(20.0)),
            (45.0, 25.0, 1.5, EaseClock::Paced(20.0)),
            (60.0, 40.0, 2.237, EaseClock::Fixed(1.0)),
            (60.0, 40.0, 2.237, EaseClock::Fixed(20.0)),
        ];
        for (from, to, decel, clock) in table {
            let law = slowdown_mi(from, to, decel, clock);
            let steps = stepped(from, to, decel, clock);
            assert!(
                (law - steps).abs() < 1e-4,
                "{from}->{to} at {clock:?}: {law} against {steps}"
            );
        }
    }

    /// A dry loaded truck's closing trim, roughly: 6.5 mph/s at the ceiling.
    const TRIM: ClosingTrim = ClosingTrim {
        gain_per_s: 0.33,
        max_mph_per_s: 2.237,
        settle_over_mph: 2.0,
    };

    /// The taper stepped in real time, for comparison.
    fn stepped_trim(from: f64, hold: f64, trim: ClosingTrim, clock: EaseClock) -> f64 {
        let dt = 1e-4;
        let (mut v, mut miles) = (from, 0.0);
        while v > hold + trim.settle_over_mph {
            let next = v - trim.decel_at(v - hold) * dt;
            let mean = (v + next) / 2.0;
            miles += mean * clock.scale_at(mean) * dt / 3600.0;
            v = next;
        }
        miles
    }

    #[test]
    fn the_trimmed_slowdown_matches_stepping_it() {
        let table = [
            (70.0, 40.0, EaseClock::Paced(20.0)),
            (70.0, 40.0, EaseClock::Paced(10.0)),
            (70.0, 40.0, EaseClock::Paced(1.0)),
            (40.0, 30.0, EaseClock::Paced(10.0)),
            (20.0, 15.0, EaseClock::Paced(20.0)),
            (60.0, 50.0, EaseClock::Fixed(1.0)),
        ];
        for (from, hold, clock) in table {
            let law = trimmed_slowdown_mi(from, hold, TRIM, clock);
            let steps = stepped_trim(from, hold, TRIM, clock);
            assert!(
                (law - steps).abs() < 2e-4 + steps * 1e-3,
                "{from}->{hold} at {clock:?}: {law} against {steps}"
            );
        }
    }

    #[test]
    fn a_steep_trim_is_the_steady_rate() {
        let steep = ClosingTrim {
            gain_per_s: 1e6,
            max_mph_per_s: 2.237,
            settle_over_mph: 0.0,
        };
        for clock in [
            EaseClock::Paced(20.0),
            EaseClock::Paced(1.0),
            EaseClock::Fixed(10.0),
        ] {
            let law = trimmed_slowdown_mi(70.0, 35.0, steep, clock);
            let steady = slowdown_mi(70.0, 35.0, 2.237, clock);
            assert!(
                (law - steady).abs() < 1e-4,
                "{clock:?}: {law} against {steady}"
            );
        }
    }

    #[test]
    fn known_distances() {
        // (from, hold, margin s, clock, miles). Paced, the slowdown below 50
        // costs less road than a flat ten times would charge.
        let table = [
            (70.0, 40.0, 4.0, EaseClock::Paced(1.0), 0.2579),
            (70.0, 40.0, 4.0, EaseClock::Paced(10.0), 2.4895),
            (70.0, 40.0, 4.0, EaseClock::Paced(20.0), 4.9193),
            (40.0, 30.0, 4.0, EaseClock::Paced(10.0), 0.6670),
            (70.0, 40.0, 4.0, EaseClock::Fixed(10.0), 2.5793),
            // Nothing to shed: the margin alone, at the speed the truck is
            // already doing.
            (30.0, 45.0, 4.0, EaseClock::Paced(10.0), 0.2533),
        ];
        for (from, hold, margin, clock, miles) in table {
            let law = limit_ease_mi(from, hold, TRIM, margin, clock);
            assert!(
                (law - miles).abs() < 1e-3,
                "{from}->{hold} at {clock:?}: {law:.4} against {miles}"
            );
        }
    }

    #[test]
    fn a_small_drop_costs_more_than_the_steady_rate_says() {
        // The taper is what a steady rate misses: 5 mph over settles at a
        // third of the ceiling's rate or less.
        let clock = EaseClock::Paced(10.0);
        assert!(
            trimmed_slowdown_mi(40.0, 30.0, TRIM, clock)
                > slowdown_mi(40.0, 32.0, TRIM.max_mph_per_s, clock)
        );
    }

    #[test]
    fn slower_compression_at_the_bottom_always_costs_less_road() {
        for full in [5.0, 10.0, 20.0, 40.0] {
            for (from, to) in [(70.0, 35.0), (55.0, 25.0), (65.0, 45.0)] {
                let paced = slowdown_mi(from, to, 2.237, EaseClock::Paced(full));
                let flat = slowdown_mi(from, to, 2.237, EaseClock::Fixed(full));
                assert!(paced < flat, "{from}->{to} at {full}");
            }
        }
    }

    #[test]
    fn nothing_to_shed_is_no_slowdown() {
        assert_eq!(slowdown_mi(30.0, 45.0, 2.237, EaseClock::Paced(10.0)), 0.0);
        assert_eq!(slowdown_mi(45.0, 45.0, 2.237, EaseClock::Paced(10.0)), 0.0);
        assert_eq!(slowdown_mi(60.0, 45.0, 0.0, EaseClock::Paced(10.0)), 0.0);
    }

    #[test]
    fn corner_profile_table() {
        // (advise, ahead mi, scale, decel, settle) -> mph
        let rows: [(f64, f64, f64, f64, f64, f64); 6] = [
            // Inside the settle road: the number itself.
            (9.0, 0.002, 1.0, 0.4, 2.0, 9.0),
            (9.0, 0.0, 1.0, 0.4, 2.0, 9.0),
            // 0.02 mi real: 32.19 m less 8.05 m settle = 24.14 m to shed in;
            // sqrt(4.023^2 + 2 * 0.4 * 24.14) = 5.958 m/s = 13.33 mph.
            (9.0, 0.02, 1.0, 0.4, 2.0, 13.33),
            // The same trip road on a clock at 2 is half the real road.
            (9.0, 0.04, 2.0, 0.4, 2.0, 13.33),
            // A tanker's surge leaves less rate: lower, so it starts earlier.
            (9.0, 0.02, 1.0, 0.25, 2.0, 11.89),
            // A long way out it is far over the street's number; the caller
            // takes the lower.
            (15.0, 0.25, 1.0, 0.4, 2.0, 42.21),
        ];
        for (advise, ahead, scale, decel, settle, want) in rows {
            let got = corner_profile_mph(advise, ahead, scale, decel, settle);
            assert!(
                (got - want).abs() < 0.02,
                "{advise} {ahead} {scale} {decel}: {got} != {want}"
            );
        }
        // Never under the number, and never rising as the corner comes up.
        let mut last = f64::INFINITY;
        for i in (0..=100).rev() {
            let v = corner_profile_mph(12.0, i as f64 * 0.001, 1.0, 0.4, 2.0);
            assert!(v >= 12.0 && v <= last + 1e-9);
            last = v;
        }
    }
}
