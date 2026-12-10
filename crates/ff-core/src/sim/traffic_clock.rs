//! How far the clock may be compressed while the truck closes on a slower
//! vehicle in its own lane.
//!
//! The truck brakes on the real clock, and so does every other vehicle
//! (`TrafficManager::update` changes speeds by real seconds); only the road
//! is compressed. So at twenty times a gap to a slower vehicle closes twenty
//! times faster than the brakes can take the closing speed off, and the
//! distance adaptive cruise plans its slowdown over is one twentieth of what
//! it needs. An agent drive at pacing 20 met a semi doing 26 on the climb
//! past Silverthorne at 55, heard "Slow semi, 0.5 miles" three real seconds
//! before the brake call, and collided (2026-12-09).
//!
//! The rule: the road the truck still has before its following gap must
//! cover the slowdown at the clock it runs on. Shedding a closing speed at
//! a steady real deceleration takes a fixed stretch of road at real time,
//! and that stretch times the compression at any other. So the compression
//! is capped at the road left over the road needed, and the cap falls as the
//! gap does: the clock slides toward real time on the approach, the truck
//! settles in behind at real time, and the clock comes back up once the
//! truck is no longer gaining.
//!
//! [`TrafficClock`] is the one place the cap moves; `Trip` reads it in
//! `effective_time_scale`, and the driving state feeds it each frame.

use serde::{Deserialize, Serialize};

const MPS_PER_MPH: f64 = 0.447_04;
const METERS_PER_MILE: f64 = 1_609.344;

/// Below this closing speed the truck is not gaining on the vehicle, and the
/// clock is not held for it.
pub const TRAFFIC_CLOCK_CLOSING_MPH: f64 = 1.0;

/// Real seconds of closing the cap keeps in hand on top of the slowdown
/// itself: the time a driver takes to hear the call and act on it, and the
/// time cruise's own control takes to come off the throttle.
pub const TRAFFIC_CLOCK_REACT_S: f64 = 4.0;

/// Real seconds the clock takes to come back to full pace once the truck
/// stops gaining, so the road does not leap forward under the driver.
pub const TRAFFIC_CLOCK_RELEASE_S: f64 = 3.0;

/// The highest compression at which `approach_mi` of road still covers
/// shedding `closing_mph` at `decel_mps2` of real deceleration, plus
/// [`TRAFFIC_CLOCK_REACT_S`] of closing. None when the truck is not gaining.
/// Never under real time: when the road is already short, real time is all
/// the clock can give.
pub fn closing_cap(approach_mi: f64, closing_mph: f64, decel_mps2: f64) -> Option<f64> {
    if closing_mph <= TRAFFIC_CLOCK_CLOSING_MPH || decel_mps2 <= 0.0 {
        return None;
    }
    let closing_mps = closing_mph * MPS_PER_MPH;
    let stop_mi = closing_mps * closing_mps / (2.0 * decel_mps2) / METERS_PER_MILE;
    let react_mi = closing_mph * TRAFFIC_CLOCK_REACT_S / 3600.0;
    Some((approach_mi.max(0.0) / (stop_mi + react_mi)).max(1.0))
}

/// Whether the clock is held for traffic, and how hard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum TrafficClock {
    /// No slower vehicle to close on: the ordinary paced clock.
    #[default]
    Free,
    /// Closing on a slower vehicle in the lane: compression no higher than
    /// `cap`.
    Closing { cap: f64 },
    /// No longer gaining: the cap rises from `from` back to full pace over
    /// `left_s` more real seconds.
    Releasing { from: f64, left_s: f64 },
}

/// What the driving state saw this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrafficClockEvent {
    /// Gaining on a slower vehicle in the lane, with this cap.
    Closing { cap: f64 },
    /// Not gaining on anything, or a lane change will take the truck round
    /// it; `dt` real seconds passed.
    Clear { dt: f64 },
}

impl TrafficClock {
    pub fn next(self, event: TrafficClockEvent) -> Self {
        match (self, event) {
            (_, TrafficClockEvent::Closing { cap }) => TrafficClock::Closing { cap: cap.max(1.0) },
            (TrafficClock::Free, TrafficClockEvent::Clear { .. }) => TrafficClock::Free,
            (TrafficClock::Closing { cap }, TrafficClockEvent::Clear { .. }) => {
                TrafficClock::Releasing {
                    from: cap,
                    left_s: TRAFFIC_CLOCK_RELEASE_S,
                }
            }
            (TrafficClock::Releasing { from, left_s }, TrafficClockEvent::Clear { dt }) => {
                let left_s = left_s - dt.max(0.0);
                if left_s <= 0.0 {
                    TrafficClock::Free
                } else {
                    TrafficClock::Releasing { from, left_s }
                }
            }
        }
    }

    /// The highest compression allowed this frame for a trip paced at
    /// `full`, or None when traffic sets no limit.
    pub fn cap(self, full: f64) -> Option<f64> {
        match self {
            TrafficClock::Free => None,
            TrafficClock::Closing { cap } => Some(cap),
            TrafficClock::Releasing { from, left_s } => {
                let done = 1.0 - (left_s / TRAFFIC_CLOCK_RELEASE_S).clamp(0.0, 1.0);
                Some(from + (full.max(from) - from) * done)
            }
        }
    }

    /// The name the session log and the agent server give the state.
    pub fn label(self) -> &'static str {
        match self {
            TrafficClock::Free => "free",
            TrafficClock::Closing { .. } => "closing on traffic",
            TrafficClock::Releasing { .. } => "back up to pace after traffic",
        }
    }

    /// The state named by `label`, for a scenario to set. A held state
    /// starts at real time.
    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag {
            "free" => Some(TrafficClock::Free),
            "closing" | "closing on traffic" => Some(TrafficClock::Closing { cap: 1.0 }),
            "releasing" | "back up to pace after traffic" => Some(TrafficClock::Releasing {
                from: 1.0,
                left_s: TRAFFIC_CLOCK_RELEASE_S,
            }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transition_table() {
        use TrafficClock as S;
        use TrafficClockEvent as E;
        let rows = [
            (S::Free, E::Clear { dt: 0.1 }, S::Free),
            (S::Free, E::Closing { cap: 5.0 }, S::Closing { cap: 5.0 }),
            (S::Free, E::Closing { cap: 0.2 }, S::Closing { cap: 1.0 }),
            (
                S::Closing { cap: 5.0 },
                E::Closing { cap: 2.0 },
                S::Closing { cap: 2.0 },
            ),
            (
                S::Closing { cap: 2.0 },
                E::Clear { dt: 0.1 },
                S::Releasing {
                    from: 2.0,
                    left_s: TRAFFIC_CLOCK_RELEASE_S,
                },
            ),
            (
                S::Releasing {
                    from: 2.0,
                    left_s: 1.0,
                },
                E::Clear { dt: 0.25 },
                S::Releasing {
                    from: 2.0,
                    left_s: 0.75,
                },
            ),
            (
                S::Releasing {
                    from: 2.0,
                    left_s: 0.1,
                },
                E::Clear { dt: 0.25 },
                S::Free,
            ),
            (
                S::Releasing {
                    from: 2.0,
                    left_s: 1.0,
                },
                E::Closing { cap: 3.0 },
                S::Closing { cap: 3.0 },
            ),
        ];
        for (from, event, to) in rows {
            assert_eq!(from.next(event), to, "{from:?} on {event:?}");
        }
    }

    #[test]
    fn the_cap_eases_back_to_full_pace() {
        let start = TrafficClock::Releasing {
            from: 1.0,
            left_s: TRAFFIC_CLOCK_RELEASE_S,
        };
        assert_eq!(start.cap(20.0), Some(1.0));
        let half = TrafficClock::Releasing {
            from: 1.0,
            left_s: TRAFFIC_CLOCK_RELEASE_S / 2.0,
        };
        assert!((half.cap(20.0).unwrap() - 10.5).abs() < 1e-9);
        assert_eq!(TrafficClock::Free.cap(20.0), None);
    }

    #[test]
    fn the_cap_prices_the_slowdown_on_the_real_clock() {
        // Not gaining: no cap.
        assert_eq!(closing_cap(1.0, 0.5, 0.35), None);
        // 29 mph of closing at 0.35 m/s² takes about 0.15 mile at real time
        // plus four seconds of closing, about 0.03 mile.
        let cap = closing_cap(1.8, 29.0, 0.35).unwrap();
        assert!((9.0..11.0).contains(&cap), "{cap}");
        // With the road already short, real time is the floor.
        assert_eq!(closing_cap(0.05, 29.0, 0.35), Some(1.0));
        // Twice the road, twice the compression.
        let half = closing_cap(0.9, 29.0, 0.35).unwrap();
        assert!((cap / half - 2.0).abs() < 1e-9);
    }
}
