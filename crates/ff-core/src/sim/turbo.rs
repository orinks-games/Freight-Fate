//! Diesel turbocharger boost and release state machine.
//!
//! Tracks turbine spool from engine RPM and load, with realistic spool-up
//! lag and faster spool-down on throttle lift or gear shifts. Trucks with
//! `turbo_level == 0.0` (quiet trainers and light city day cabs) stay
//! [`TurboPhase::Off`]. Pure ambience: nothing here is spoken.

/// Sound key for the continuous in-cab turbocharger spool loop.
pub const TURBO_SPOOL_KEY: &str = "vehicle/turbo_spool";
/// Sound key for the turbocharger lift-off / shift pressure release cue.
pub const TURBO_BLOWOFF_KEY: &str = "vehicle/turbo_blowoff";

/// Time constant (seconds) for boost building under load.
const SPOOL_UP_TAU_S: f64 = 0.65;
/// Time constant (seconds) for boost falling off throttle or during a shift.
const SPOOL_DOWN_TAU_S: f64 = 0.30;
/// Minimum boost before throttle lift or a shift triggers a release cue.
const BLOWOFF_MIN_BOOST: f64 = 0.42;
/// Minimum seconds between consecutive blow-off cues.
const BLOWOFF_COOLDOWN_S: f64 = 1.2;
/// Throttle threshold below which a lift-off releases boost.
const LIFT_THROTTLE: f64 = 0.12;
/// Boost threshold below which the spool loop fades completely out.
const AUDIBLE_BOOST: f64 = 0.12;
/// Excess throttle above `hold_throttle` ignored so minor cruise-control
/// speed-hold nudges do not re-trigger the turbo whistle at steady speed.
const CRUISE_EXCESS_DEADBAND: f64 = 0.10;
/// `hold_throttle` above which continuous grade-pulling load keeps the turbo
/// audibly spooled even without net acceleration (steep uphill climbs).
const CLIMB_HOLD_THRESHOLD: f64 = 0.85;
/// Peak loop level at full boost and `turbo_level = 1.0`.
const MAX_SPOOL_LEVEL: f64 = 0.34;
/// Peak one-shot level for the release cue at full boost and `turbo_level = 1.0`.
/// 0.40 rather than the 0.34 the earlier cue used: the Mack release peaks
/// 1.5 dB under it at the same level (A-weighted, over 50 ms).
const MAX_BLOWOFF_LEVEL: f64 = 0.40;
/// How much louder the spool and release are with the driver window all the
/// way down, in decibels, scaled by how far down it is. The audio backend
/// separately filters the compressor and release through the glass.
const WINDOW_OPEN_GAIN_DB: f64 = 6.0;
/// Loop fade time in milliseconds.
pub const TURBO_FADE_MS: u32 = 160;

/// Explicit phase of the turbocharger voice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurboPhase {
    Off,
    Idle,
    Spooling,
    Boosted,
    Release,
}

impl TurboPhase {
    pub fn name(self) -> &'static str {
        match self {
            TurboPhase::Off => "off",
            TurboPhase::Idle => "idle",
            TurboPhase::Spooling => "spooling",
            TurboPhase::Boosted => "boosted",
            TurboPhase::Release => "release",
        }
    }
}

/// Per-frame inputs to [`TurboState::step`].
#[derive(Clone, Copy, Debug)]
pub struct TurboInput {
    pub engine_on: bool,
    pub rpm: f64,
    pub idle_rpm: f64,
    pub max_rpm: f64,
    pub throttle: f64,
    /// Steady-state throttle required to hold the current speed against grade,
    /// drag, and rolling resistance (`TruckState::hold_throttle`).
    pub hold_throttle: f64,
    pub shifting: bool,
    pub clutch_out: bool,
    /// Per-truck turbo prominence in `0.0..=1.0` (`0.0` = no audible turbo).
    pub turbo_level: f64,
    /// How far the driver window is down, `0.0` up to `1.0` down, as it
    /// glides: the turbo is heard louder through the open window.
    pub window_open: f64,
    pub dt: f64,
}

/// What the runtime audio layer should play for this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TurboOutput {
    /// Loop level (`0.0` means stop the loop).
    pub spool_level: f64,
    /// Playback rate for the spool loop.
    pub spool_rate: f64,
    /// One-shot volume if a lift-off or shift release occurred this frame.
    pub blowoff_volume: Option<f64>,
}

/// The turbo's lift through the driver window: 1 with it up, up to
/// [`WINDOW_OPEN_GAIN_DB`] louder all the way down.
pub fn window_gain(window_open: f64) -> f64 {
    10f64.powf(WINDOW_OPEN_GAIN_DB * window_open.clamp(0.0, 1.0) / 20.0)
}

/// Persistent turbocharger boost state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TurboState {
    pub boost: f64,
    pub phase: TurboPhase,
    pub blowoff_cooldown_s: f64,
}

impl Default for TurboState {
    fn default() -> Self {
        Self {
            boost: 0.0,
            phase: TurboPhase::Off,
            blowoff_cooldown_s: 0.0,
        }
    }
}

impl TurboState {
    /// Advance the turbocharger state by one frame and return audio parameters.
    pub fn step(&mut self, input: TurboInput) -> TurboOutput {
        let dt = input.dt.max(0.0);
        let level = input.turbo_level.clamp(0.0, 1.0);
        self.blowoff_cooldown_s = (self.blowoff_cooldown_s - dt).max(0.0);

        if !input.engine_on || level <= 0.0 {
            self.boost = 0.0;
            self.phase = TurboPhase::Off;
            return TurboOutput {
                spool_level: 0.0,
                spool_rate: 1.0,
                blowoff_volume: None,
            };
        }

        let rpm_span = (input.max_rpm - input.idle_rpm).max(100.0);
        let rpm_frac = ((input.rpm - input.idle_rpm) / rpm_span).clamp(0.0, 1.0);
        let throttle = input.throttle.clamp(0.0, 1.0);
        let hold_throttle = input.hold_throttle.clamp(0.0, 1.0);
        let unloaded = input.shifting || input.clutch_out;

        // Turbo boost follows power demanded above steady-state cruise
        // (accelerating) plus continuous heavy climb load on steep grades.
        // At steady flat-ground cruise (`throttle ≈ hold_throttle`), excess
        // demand is near zero so the whistle fades completely out.
        // Keep full pedal at full demand as the grade steepens. Clamping
        // only the denominator used to drain boost around 88% holding
        // throttle, before the sustained climb term could take over.
        let onset = (hold_throttle + CRUISE_EXCESS_DEADBAND).min(CLIMB_HOLD_THRESHOLD);
        let accel_load = ((throttle - onset) / (1.0 - onset)).clamp(0.0, 1.0);
        let climb_load = ((hold_throttle - CLIMB_HOLD_THRESHOLD) / (1.0 - CLIMB_HOLD_THRESHOLD))
            .clamp(0.0, 1.0)
            * throttle;
        let load = accel_load.max(climb_load);

        let target = if unloaded {
            0.0
        } else {
            rpm_frac.powf(0.85) * load
        };

        let window = window_gain(input.window_open);
        let lifted = (unloaded || throttle < LIFT_THROTTLE) && self.boost >= BLOWOFF_MIN_BOOST;
        let blowoff_volume = if lifted && self.blowoff_cooldown_s <= 0.0 {
            self.blowoff_cooldown_s = BLOWOFF_COOLDOWN_S;
            Some((self.boost * level * MAX_BLOWOFF_LEVEL).clamp(0.0, MAX_BLOWOFF_LEVEL) * window)
        } else {
            None
        };

        if dt <= 0.0 {
            self.boost = target;
        } else {
            let tau = if target >= self.boost {
                SPOOL_UP_TAU_S
            } else {
                SPOOL_DOWN_TAU_S
            };
            let alpha = 1.0 - (-dt / tau).exp();
            self.boost += (target - self.boost) * alpha;
        }
        self.boost = self.boost.clamp(0.0, 1.0);

        self.phase = if blowoff_volume.is_some() {
            TurboPhase::Release
        } else if self.boost <= AUDIBLE_BOOST {
            TurboPhase::Idle
        } else if target > self.boost + 0.05 {
            TurboPhase::Spooling
        } else {
            TurboPhase::Boosted
        };

        let spool_level = if self.boost <= AUDIBLE_BOOST {
            0.0
        } else {
            let audible = (self.boost - AUDIBLE_BOOST) / (1.0 - AUDIBLE_BOOST);
            // Gear changes usually come well before full boost. Bring the
            // whistle forward through the working range, then ease into
            // the same full-boost ceiling, even with the window open.
            let presence = audible * (2.0 - audible);
            presence * level * MAX_SPOOL_LEVEL * window
        };
        // Let the pitch follow the turbine through a pull and its run-down.
        let spool_rate = 0.62 + 0.76 * self.boost;

        TurboOutput {
            spool_level,
            spool_rate,
            blowoff_volume,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_input() -> TurboInput {
        TurboInput {
            engine_on: true,
            rpm: 1_500.0,
            idle_rpm: 600.0,
            max_rpm: 2_200.0,
            throttle: 0.9,
            hold_throttle: 0.0,
            shifting: false,
            clutch_out: false,
            turbo_level: 0.85,
            window_open: 0.0,
            dt: 0.1,
        }
    }

    #[test]
    fn the_open_window_lifts_the_turbo_and_the_closed_one_leaves_it_be() {
        let run = |window_open: f64| {
            let mut s = TurboState::default();
            let mut spool = 0.0;
            for _ in 0..40 {
                spool = s
                    .step(TurboInput {
                        window_open,
                        ..base_input()
                    })
                    .spool_level;
            }
            let release = s
                .step(TurboInput {
                    throttle: 0.0,
                    window_open,
                    ..base_input()
                })
                .blowoff_volume
                .unwrap();
            (spool, release)
        };
        let (shut_spool, shut_release) = run(0.0);
        let (half_spool, _) = run(0.5);
        let (open_spool, open_release) = run(1.0);
        assert!(shut_spool > 0.0);
        let db = |a: f64, b: f64| 20.0 * (a / b).log10();
        assert!((db(open_spool, shut_spool) - WINDOW_OPEN_GAIN_DB).abs() < 1e-9);
        assert!((db(open_release, shut_release) - WINDOW_OPEN_GAIN_DB).abs() < 1e-9);
        assert!((db(half_spool, shut_spool) - WINDOW_OPEN_GAIN_DB / 2.0).abs() < 1e-9);
        assert_eq!(window_gain(0.0), 1.0);
        assert_eq!(window_gain(-1.0), 1.0);
    }

    #[test]
    fn off_when_engine_stopped_or_truck_has_no_turbo() {
        let mut s = TurboState::default();
        let out = s.step(TurboInput {
            engine_on: false,
            ..base_input()
        });
        assert_eq!(s.phase, TurboPhase::Off);
        assert_eq!(out.spool_level, 0.0);
        assert_eq!(out.blowoff_volume, None);

        let out_quiet = s.step(TurboInput {
            turbo_level: 0.0,
            ..base_input()
        });
        assert_eq!(s.phase, TurboPhase::Off);
        assert_eq!(out_quiet.spool_level, 0.0);
    }

    #[test]
    fn spools_up_under_load_and_blows_off_on_shift() {
        let mut s = TurboState::default();
        for _ in 0..20 {
            s.step(base_input());
        }
        assert!(s.boost > 0.5, "expected boost > 0.5, got {}", s.boost);
        assert_eq!(s.phase, TurboPhase::Boosted);

        let out = s.step(TurboInput {
            shifting: true,
            ..base_input()
        });
        assert_eq!(s.phase, TurboPhase::Release);
        assert!(out.blowoff_volume.is_some());

        // Cooldown prevents double blow-off on the very next frame.
        let out2 = s.step(TurboInput {
            shifting: true,
            ..base_input()
        });
        assert_eq!(out2.blowoff_volume, None);
    }

    #[test]
    fn idle_stays_silent() {
        let mut s = TurboState::default();
        let out = s.step(TurboInput {
            rpm: 600.0,
            throttle: 0.0,
            ..base_input()
        });
        assert_eq!(s.phase, TurboPhase::Idle);
        assert_eq!(out.spool_level, 0.0);
    }

    #[test]
    fn spool_rate_sweeps_across_boost_range() {
        let mut s = TurboState::default();
        let low = s.step(TurboInput {
            rpm: 900.0,
            throttle: 0.3,
            ..base_input()
        });
        for _ in 0..30 {
            s.step(TurboInput {
                rpm: 2_100.0,
                throttle: 1.0,
                ..base_input()
            });
        }
        let high = s.step(TurboInput {
            rpm: 2_100.0,
            throttle: 1.0,
            ..base_input()
        });
        assert!(low.spool_rate < 0.80, "low rate {}", low.spool_rate);
        assert!(high.spool_rate > 1.10, "high rate {}", high.spool_rate);
        assert!(high.spool_level > low.spool_level);
    }

    #[test]
    fn a_normal_pull_carries_the_whistle_before_the_next_shift() {
        let pull = |rpm, turbo_level| {
            let mut state = TurboState::default();
            let input = TurboInput {
                rpm,
                turbo_level,
                throttle: 1.0,
                hold_throttle: 0.4,
                ..base_input()
            };
            for _ in 0..15 {
                state.step(input);
            }
            state.step(input)
        };
        let early = pull(1_100.0, 0.50);
        let working = pull(1_400.0, 0.50);
        let heavy = pull(1_400.0, 0.95);
        assert!(early.spool_level > 0.05);
        assert!(working.spool_level > 0.10);
        assert!(working.spool_rate > early.spool_rate + 0.1);
        assert!(heavy.spool_level > working.spool_level);
        assert!(heavy.spool_level <= MAX_SPOOL_LEVEL);
        assert_eq!(pull(1_400.0, 0.0).spool_level, 0.0);
    }

    #[test]
    fn full_pedal_keeps_boost_across_the_transition_to_a_steep_climb() {
        let mut state = TurboState::default();
        let mut level = None;
        for percent in 0..=100 {
            let out = state.step(TurboInput {
                throttle: 1.0,
                hold_throttle: f64::from(percent) / 100.0,
                dt: 0.0,
                ..base_input()
            });
            assert!(out.spool_level > 0.0);
            assert_eq!(out.spool_level, *level.get_or_insert(out.spool_level));
            assert!(out.blowoff_volume.is_none());
        }
    }

    #[test]
    fn steady_highway_cruise_fades_spool_to_silence() {
        let mut s = TurboState::default();
        // Accelerate hard to build boost.
        for _ in 0..25 {
            s.step(TurboInput {
                rpm: 1_850.0,
                throttle: 1.0,
                ..base_input()
            });
        }
        assert!(s.boost > 0.6);

        // Settle into steady flat-ground 75 mph cruise (including a fully
        // loaded rig holding ~0.72 throttle against ~0.70 hold_throttle).
        let mut last = TurboOutput {
            spool_level: 1.0,
            spool_rate: 1.0,
            blowoff_volume: None,
        };
        for _ in 0..30 {
            last = s.step(TurboInput {
                rpm: 1_550.0,
                throttle: 0.72,
                hold_throttle: 0.70,
                ..base_input()
            });
        }
        assert_eq!(s.phase, TurboPhase::Idle);
        assert_eq!(last.spool_level, 0.0);

        // Pulling up a steep grade (hold_throttle near 1.0) spools again.
        for _ in 0..25 {
            last = s.step(TurboInput {
                rpm: 1_550.0,
                throttle: 1.0,
                hold_throttle: 0.96,
                ..base_input()
            });
        }
        assert!(last.spool_level > 0.0);
    }
}
