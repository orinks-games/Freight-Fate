//! A town the route only passes, under a compressed driving mode: the truck
//! holds the highway's limit through it (Towns on the highway, Hold highway
//! speed).
//!
//! The owner, 2026-12-09: "I want time compression but also would like it
//! to where I'm crusing at 70/80, highway speed, for a long time unless
//! absolutely necessary to slow down." Under compression the road passes
//! faster than the truck's speed changes do, so a short town costs far more
//! real time slowing for it and climbing back than it costs at its own
//! limit (brief 12, measured below at [`TOWN_PASS_MAX_REAL_S`]).
//!
//! ## The rule
//!
//! A town run is a run of limits at or under the town speed
//! ([`LIMIT_PLACE_TOWN_MPH`]; under [`CANADA_STREET_KMH`] in Canada) with a
//! highway limit on both sides (50 mph or more; 70 km/h or more in Canada),
//! inside one leg. It is held at the lower of the two neighbours when:
//!
//! - the trip's state is [`TownPass::Held`]: the setting is Hold highway
//!   speed and the driving mode is compressed;
//! - the truck would spend under [`TOWN_PASS_MAX_REAL_S`] real seconds
//!   inside it at its posted limits ([`real_seconds_inside`]);
//! - no limit in it is a truck posting, and it is not on a customs booth's
//!   approach ([`TOWN_PASS_BOOTH_APPROACH_MI`]).
//!
//! A bend that costs the truck at the held limit splits the run exactly as
//! it splits a stray posting (`stray_posting::split_run`): the bend and the
//! road to shed for it keep the posting, the rest is held. Bends and lanes
//! inside a held run stay the town's own: the truck is on the town's road.
//!
//! Runs that touch a leg end are the through-town windows' business, and
//! the trip's start and end towns are never held.

use crate::data::world_constants::LIMIT_PLACE_TOWN_MPH;
use crate::sim::limit_ease::paced_time_scale;
use crate::sim::stray_posting::{LowRun, Reading};
use crate::sim::through_town::{CANADA_STREET_KMH, THROUGH_TOWN_STEP_MI};
use crate::units::MILES_TO_KM;

/// The longest a town may hold the truck, in real seconds at its posted
/// limits, and still be held.
///
/// MEASURED, brief 12 (2026-12-10, 12 towns at each driving mode on the
/// eight brief 12 roads): the real time a town posted 35 or less costs the
/// truck outside its own limits, slowing for it and climbing back to
/// highway speed, is a median 56 seconds at Standard (72 from first slowing
/// to back at speed, less 16 inside the town) and 62 at Relaxed (90 less
/// 28). A town the truck is inside for longer than that costs less to
/// slow for than it lasts: it is road to drive, not a town to pass. 60 is
/// the round number between the two medians. Not tuned against the map.
pub const TOWN_PASS_MAX_REAL_S: f64 = 60.0;

/// The road before a customs booth that a town run must stay clear of:
/// All assists starts taking the stop this far out
/// (`states::driving_border::BOOTH_ASSIST_LOOKAHEAD_MI` in the game).
pub const TOWN_PASS_BOOTH_APPROACH_MI: f64 = 1.5;

/// A neighbour at or over this, in the United States, is the highway.
pub const TOWN_PASS_HIGHWAY_MPH: f64 = 50.0;

/// The setting: Towns on the highway.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TownsOnHighway {
    /// Hold highway speed: a passed town's limit is not played under a
    /// compressed driving mode. The player's default.
    #[default]
    Hold,
    /// Slow for towns: every posted limit plays.
    Slow,
}

/// The settings tags, in menu order.
pub const TOWNS_ON_HIGHWAY_MODES: [&str; 2] = ["hold", "slow"];

impl TownsOnHighway {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hold => "hold",
            Self::Slow => "slow",
        }
    }

    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag {
            "hold" => Some(Self::Hold),
            "slow" => Some(Self::Slow),
            _ => None,
        }
    }

    /// The other value: the row has two.
    pub const fn next(self) -> Self {
        match self {
            Self::Hold => Self::Slow,
            Self::Slow => Self::Hold,
        }
    }
}

/// Whether this trip holds passed towns: the one place that state moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TownPass {
    /// Slow for towns, or a trip built without the setting: every posted
    /// limit plays. `TripOptions`' default, so a test reads postings unless
    /// it asks.
    #[default]
    Posted,
    /// Hold highway speed at a compressed driving mode.
    Held,
    /// Hold highway speed at real time: every posted limit plays until the
    /// driving mode is compressed again.
    RealTime,
}

/// What moves the state during a trip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TownPassEvent {
    /// The driving mode in force changed (at a stop), to this time scale.
    DrivingMode(f64),
}

impl TownPass {
    /// The state a trip starts in.
    pub fn new(setting: TownsOnHighway, time_scale: f64) -> Self {
        match setting {
            TownsOnHighway::Slow => Self::Posted,
            TownsOnHighway::Hold if compressed(time_scale) => Self::Held,
            TownsOnHighway::Hold => Self::RealTime,
        }
    }

    pub fn next(self, event: TownPassEvent) -> Self {
        match (self, event) {
            (Self::Posted, _) => Self::Posted,
            (_, TownPassEvent::DrivingMode(scale)) if compressed(scale) => Self::Held,
            (_, TownPassEvent::DrivingMode(_)) => Self::RealTime,
        }
    }

    /// Whether town runs are held.
    pub fn holds(self) -> bool {
        self == Self::Held
    }

    /// The agent server's word for it.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Posted => "posted",
            Self::Held => "held",
            Self::RealTime => "real_time",
        }
    }
}

fn compressed(time_scale: f64) -> bool {
    time_scale > 1.0 + 1e-9
}

/// The town line in mph at a mile: 45, or a hair under 70 km/h in Canada.
fn is_town(mph: f64, canada: bool) -> bool {
    if canada {
        mph < CANADA_STREET_KMH / MILES_TO_KM - 1e-6
    } else {
        mph <= LIMIT_PLACE_TOWN_MPH + 1e-9
    }
}

fn is_highway(mph: f64, canada: bool) -> bool {
    if canada {
        mph >= CANADA_STREET_KMH / MILES_TO_KM - 1e-6
    } else {
        mph >= TOWN_PASS_HIGHWAY_MPH - 1e-9
    }
}

/// The town runs strictly inside `from_mi..to_mi` (one leg). `read(m)` is
/// the road at a mile and whether it is in Canada. A run's `held` is the
/// lower neighbour and the mile it was read at, or None where a neighbour is
/// not highway. Runs that touch either end are left out. Edges are found to
/// a thousandth of a mile, on the outer side.
pub fn town_runs(from_mi: f64, to_mi: f64, read: &dyn Fn(f64) -> (Reading, bool)) -> Vec<LowRun> {
    if to_mi <= from_mi {
        return Vec::new();
    }
    let steps = ((to_mi - from_mi) / THROUGH_TOWN_STEP_MI).ceil() as usize;
    let miles: Vec<f64> = (0..=steps)
        .map(|k| (from_mi + k as f64 * THROUGH_TOWN_STEP_MI).min(to_mi))
        .collect();
    let reads: Vec<(Reading, bool)> = miles.iter().map(|m| read(*m)).collect();
    let town = |r: (Reading, bool)| matches!(r.0, Reading::Road(mph) if is_town(mph, r.1));
    let mut out = Vec::new();
    let mut k = 0;
    while k < reads.len() {
        if !town(reads[k]) {
            k += 1;
            continue;
        }
        let a = k;
        while k + 1 < reads.len() && town(reads[k + 1]) {
            k += 1;
        }
        let b = k;
        k += 1;
        if a == 0 || b + 1 >= reads.len() {
            continue;
        }
        let lowest = reads[a..=b]
            .iter()
            .filter_map(|r| match r.0 {
                Reading::Road(mph) => Some(mph),
                _ => None,
            })
            .fold(f64::INFINITY, f64::min);
        let side = |r: (Reading, bool)| match r.0 {
            Reading::Road(mph) | Reading::Held(mph) if is_highway(mph, r.1) => Some(mph),
            _ => None,
        };
        let held = match (side(reads[a - 1]), side(reads[b + 1])) {
            (Some(x), Some(y)) if y < x => Some((y, miles[b + 1])),
            (Some(x), Some(_)) => Some((x, miles[a - 1])),
            _ => None,
        };
        let low_at = |m: f64| town(read(m));
        out.push(LowRun {
            from_mi: edge(miles[a - 1], miles[a], &low_at),
            to_mi: edge(miles[b + 1], miles[b], &low_at),
            lowest_mph: lowest,
            held,
        });
    }
    out
}

/// The point between `out` (not town) and `inside` (town), on the outer
/// side, to a thousandth of a mile.
fn edge(mut out: f64, mut inside: f64, low_at: &dyn Fn(f64) -> bool) -> f64 {
    while (inside - out).abs() > 0.001 {
        let mid = (out + inside) / 2.0;
        if low_at(mid) {
            inside = mid;
        } else {
            out = mid;
        }
    }
    out
}

/// Real seconds the truck spends between `from_mi` and `to_mi` at the
/// posting `posting(m)`, under the clock a trip paced at `time_scale` runs
/// at that speed (`paced_time_scale`).
pub fn real_seconds_inside(
    from_mi: f64,
    to_mi: f64,
    time_scale: f64,
    posting: &dyn Fn(f64) -> f64,
) -> f64 {
    let mut seconds = 0.0;
    let mut a = from_mi;
    while a < to_mi - 1e-9 {
        let b = (a + THROUGH_TOWN_STEP_MI).min(to_mi);
        let mph = posting((a + b) / 2.0).max(1.0);
        seconds += (b - a) / mph * 3600.0 / paced_time_scale(time_scale, mph);
        a = b;
    }
    seconds
}

/// Whether a run is short enough to pass: under [`TOWN_PASS_MAX_REAL_S`].
pub fn short_enough(seconds: f64) -> bool {
    seconds < TOWN_PASS_MAX_REAL_S
}

#[cfg(test)]
mod tests;
