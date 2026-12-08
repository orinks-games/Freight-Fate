//! The windshield wiper arm: where the blades are on the glass.
//!
//! The arm is a state machine with one way to move, [`WiperArm::next`]. Each
//! frame hands it a [`ArmTick`]: the time step, the wiper switch, the road
//! speed and whether the engine runs. It answers with its new state and the
//! edges the sound needs: the turn at the far end of the glass, the arrival
//! at park, and the relay click that starts each intermittent sweep.
//!
//! One sweep is up and back: phase 0 is park, 0.5 the far end, 1 park again.
//!
//! | From | Event | To |
//! |---|---|---|
//! | `Parked` | switch off, or engine off | `Parked` |
//! | `Parked` | switch on, engine running | `Sweeping { 0 }` (intermittent: relay click) |
//! | `Sweeping` | engine off | `Stalled` at the same phase, silent |
//! | `Sweeping` | phase reaches 1, switch off | `Parked` |
//! | `Sweeping` | phase reaches 1, intermittent | `Waiting` for the rest of the spacing |
//! | `Sweeping` | phase reaches 1, low or high | `Sweeping { 0 }` again |
//! | `Sweeping` | switch changed mid-sweep | same phase, new speed (off finishes at low speed) |
//! | `Waiting` | time runs out | `Sweeping { 0 }`, relay click |
//! | `Waiting` | switch to low or high | `Sweeping { 0 }` at once |
//! | `Waiting` | switch off, or engine off | `Parked` |
//! | `Stalled` | engine on | `Sweeping` from the same phase |

use super::weather::WeatherKind;
use super::windshield::{wetting_rate_per_s, Wipers, CLARITY_SPEED_REF_MPS};

/// ASSUMED: seconds for one low-speed sweep, up and back (about 43 cycles a
/// minute). FMVSS 104 (49 CFR 571.104 S4.1.1) sets the floor this meets: a
/// lower speed of at least 20 cycles a minute, at least 15 below the higher.
pub const WIPER_LOW_SWEEP_S: f64 = 1.4;
/// ASSUMED: seconds for one high-speed sweep (about 67 cycles a minute).
/// FMVSS 104 (49 CFR 571.104 S4.1.1) asks for one speed of at least 45 cycles
/// a minute whatever the engine is doing.
pub const WIPER_HIGH_SWEEP_S: f64 = 0.9;
/// ASSUMED: seconds from the start of one intermittent sweep to the start of
/// the next with the truck parked (`0 m/s`).
pub const WIPER_INT_PARKED_S: f64 = 4.5;
/// ASSUMED: intermittent start-to-start spacing at highway speed; it shortens
/// linearly from [`WIPER_INT_PARKED_S`] up to [`CLARITY_SPEED_REF_MPS`].
pub const WIPER_INT_HIGHWAY_S: f64 = 2.6;

/// Most transitions one tick may make; a tick longer than a few sweeps (a
/// stalled frame) still ends, with the arm where the edges left it.
const MAX_TRANSITIONS_PER_TICK: usize = 64;

/// Where the wiper arm is.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum WiperArm {
    /// At rest at the bottom of the glass.
    #[default]
    Parked,
    /// Moving: `phase` 0 at park, 0.5 at the far end, 1 back at park.
    Sweeping { phase: f64 },
    /// Parked between intermittent sweeps; `left_s` until the next one.
    Waiting { left_s: f64 },
    /// The engine stopped mid-sweep: the arm stands where it was, silent.
    Stalled { phase: f64 },
}

/// One frame's worth of input to the arm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArmTick {
    pub dt_s: f64,
    pub wipers: Wipers,
    pub speed_mps: f64,
    pub engine_on: bool,
}

/// The edges one tick crossed, counted so a long tick loses none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct ArmEdges {
    /// Turns at the far end of the glass.
    pub turns: u32,
    /// Arrivals at park.
    pub parks: u32,
    /// Intermittent sweeps started (each with its relay click).
    pub relays: u32,
}

impl ArmEdges {
    pub fn any(self) -> bool {
        self.turns + self.parks + self.relays > 0
    }
}

/// Seconds one sweep takes at this switch position. Off finishes the sweep
/// in hand at the low speed, and intermittent sweeps at the low speed.
pub fn sweep_s(wipers: Wipers) -> f64 {
    match wipers {
        Wipers::High => WIPER_HIGH_SWEEP_S,
        Wipers::Off | Wipers::Intermittent | Wipers::Low => WIPER_LOW_SWEEP_S,
    }
}

/// Sweeps per second at this switch position.
pub fn sweep_rate(wipers: Wipers) -> f64 {
    1.0 / sweep_s(wipers)
}

/// Intermittent start-to-start spacing at `speed_mps` (`ASSUMED`).
pub fn intermittent_spacing_s(speed_mps: f64) -> f64 {
    let speed_frac = (speed_mps.max(0.0) / CLARITY_SPEED_REF_MPS).min(1.0);
    WIPER_INT_PARKED_S - (WIPER_INT_PARKED_S - WIPER_INT_HIGHWAY_S) * speed_frac
}

/// The pause after an intermittent sweep parks, keeping the start-to-start
/// spacing of [`intermittent_spacing_s`].
pub fn intermittent_wait_s(speed_mps: f64) -> f64 {
    (intermittent_spacing_s(speed_mps) - WIPER_LOW_SWEEP_S).max(0.0)
}

/// ASSUMED: how fast the blade's dryness may move while the arm sweeps, per
/// second: a full swing takes four seconds, so it cannot jump within a sweep.
pub const DRYNESS_SLEW_PER_S: f64 = 0.25;
/// ASSUMED: wet clarity at and below which glass with nothing falling still
/// wipes wet (what used to pick the wet swipe over the dry squeak).
pub const DRY_GLASS_FROM: f64 = 0.97;
/// ASSUMED: wet clarity at and above which glass with nothing falling wipes
/// dry (the old dry-squeak rule's `0.99`).
pub const DRY_GLASS_AT: f64 = 0.99;

/// What the blade meets on the glass, `0.0` wet to `1.0` dry (`ASSUMED`).
///
/// Dry when nothing is falling and the glass is wiped clean, and when high
/// wipers drag over clear glass in light snow (the snow is too thin to wet
/// it at that speed).
pub fn dryness_target(
    wipers: Wipers,
    weather: WeatherKind,
    speed_mps: f64,
    wet_clarity: f64,
) -> f64 {
    let clean = wet_clarity >= DRY_GLASS_AT;
    if wipers == Wipers::High && weather == WeatherKind::Snow && clean {
        return 1.0;
    }
    if wetting_rate_per_s(weather, speed_mps) > 0.0 {
        return 0.0;
    }
    ((wet_clarity - DRY_GLASS_FROM) / (DRY_GLASS_AT - DRY_GLASS_FROM)).clamp(0.0, 1.0)
}

impl WiperArm {
    /// The one place the arm moves.
    pub fn next(self, tick: ArmTick) -> (WiperArm, ArmEdges) {
        let mut edges = ArmEdges::default();
        if tick.dt_s <= 0.0 || !tick.dt_s.is_finite() {
            return (self, edges);
        }
        if !tick.engine_on {
            let arm = match self {
                WiperArm::Sweeping { phase } | WiperArm::Stalled { phase } => {
                    WiperArm::Stalled { phase }
                }
                WiperArm::Parked | WiperArm::Waiting { .. } => WiperArm::Parked,
            };
            return (arm, edges);
        }
        let mut arm = match self {
            WiperArm::Stalled { phase } => WiperArm::Sweeping { phase },
            other => other,
        };
        let mut left = tick.dt_s;
        for _ in 0..MAX_TRANSITIONS_PER_TICK {
            match arm {
                WiperArm::Parked => {
                    if tick.wipers == Wipers::Off {
                        break;
                    }
                    arm = Self::start(tick.wipers, &mut edges);
                }
                WiperArm::Waiting { left_s } => match tick.wipers {
                    Wipers::Off => {
                        arm = WiperArm::Parked;
                        break;
                    }
                    Wipers::Low | Wipers::High => arm = Self::start(tick.wipers, &mut edges),
                    Wipers::Intermittent => {
                        if left < left_s {
                            arm = WiperArm::Waiting {
                                left_s: left_s - left,
                            };
                            break;
                        }
                        left -= left_s;
                        arm = Self::start(tick.wipers, &mut edges);
                    }
                },
                WiperArm::Sweeping { phase } => {
                    let rate = sweep_rate(tick.wipers);
                    let mark = if phase < 0.5 { 0.5 } else { 1.0 };
                    let to_mark = (mark - phase) / rate;
                    if left < to_mark {
                        arm = WiperArm::Sweeping {
                            phase: phase + left * rate,
                        };
                        break;
                    }
                    left -= to_mark;
                    if mark < 1.0 {
                        edges.turns += 1;
                        arm = WiperArm::Sweeping { phase: 0.5 };
                        continue;
                    }
                    edges.parks += 1;
                    arm = match tick.wipers {
                        Wipers::Off => WiperArm::Parked,
                        Wipers::Intermittent => WiperArm::Waiting {
                            left_s: intermittent_wait_s(tick.speed_mps),
                        },
                        Wipers::Low | Wipers::High => WiperArm::Sweeping { phase: 0.0 },
                    };
                    if arm == WiperArm::Parked {
                        break;
                    }
                }
                WiperArm::Stalled { .. } => break,
            }
        }
        (arm, edges)
    }

    fn start(wipers: Wipers, edges: &mut ArmEdges) -> WiperArm {
        if wipers == Wipers::Intermittent {
            edges.relays += 1;
        }
        WiperArm::Sweeping { phase: 0.0 }
    }

    /// The arm's place on the glass: 0 at park, 0.5 at the far end.
    pub fn phase(self) -> f64 {
        match self {
            WiperArm::Sweeping { phase } | WiperArm::Stalled { phase } => phase,
            WiperArm::Parked | WiperArm::Waiting { .. } => 0.0,
        }
    }

    pub fn is_sweeping(self) -> bool {
        matches!(self, WiperArm::Sweeping { .. })
    }

    /// The tag the agent server reports.
    pub fn name(self) -> &'static str {
        match self {
            WiperArm::Parked => "parked",
            WiperArm::Sweeping { .. } => "sweeping",
            WiperArm::Waiting { .. } => "waiting",
            WiperArm::Stalled { .. } => "stalled",
        }
    }

    /// The agent server's readout: the tag, with the phase or the wait.
    pub fn describe(self) -> String {
        match self {
            WiperArm::Parked => "parked".to_string(),
            WiperArm::Sweeping { phase } => format!("sweeping {phase:.2}"),
            WiperArm::Waiting { left_s } => format!("waiting {left_s:.1} s"),
            WiperArm::Stalled { phase } => format!("stalled {phase:.2}"),
        }
    }
}

#[cfg(test)]
#[path = "wiper_arm_tests.rs"]
mod tests;
