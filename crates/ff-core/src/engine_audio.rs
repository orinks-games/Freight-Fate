//! Engine-audio state: maps the truck's physical state to what the engine
//! should SOUND like, independent of any audio backend or sample set.
//!
//! The playback layer selects cab recordings by RPM and tracks within each
//! recording's bounded range. This module separately names the truck's
//! operating situation:
//!
//! ```text
//!   off         engine not running
//!   park_idle   parked, air still building -- the "neutral park" character
//!   ready_idle  parked, air up, drive-ready -- the FLIP target (Josh's cue)
//!   launch      pulling away from a stop
//!   cruise      rolling in gear
//!   reverse     backing up (the parking/backing mechanic keys off this)
//! ```
//!
//! The park_idle -> ready_idle FLIP fires exactly when the air system reaches the
//! governor release (`air_ready`): start cold, it fast-idles while it builds air,
//! then flips to the settled drive-ready idle -- the sound Josh liked in 896. A
//! separate `pressurizing` overlay flag (engine on, air not yet ready) drives the
//! air-fill loop regardless of which idle is playing.
//!
//! Pure logic: [`classify`] takes primitives so it is trivially testable, and
//! [`reading_from_truck`] adapts a live truck through the [`EngineTruck`]
//! trait. The playback layer consumes the result; this module owns the
//! gameplay contract that the engine voice and the parking feature both read.
//!
//! Port of `freight_fate/engine_audio.py`.

/// The named engine situations (also the contract the parking/backing
/// feature reads). [`EngineState::as_str`] gives the Python spelling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EngineState {
    Off,
    ParkIdle,
    ReadyIdle,
    Launch,
    Cruise,
    Reverse,
}

impl EngineState {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Off => OFF,
            Self::ParkIdle => PARK_IDLE,
            Self::ReadyIdle => READY_IDLE,
            Self::Launch => LAUNCH,
            Self::Cruise => CRUISE,
            Self::Reverse => REVERSE,
        }
    }
}

// State names (also the contract the parking/backing feature reads).
pub const OFF: &str = "off";
pub const PARK_IDLE: &str = "park_idle";
pub const READY_IDLE: &str = "ready_idle";
pub const LAUNCH: &str = "launch";
pub const CRUISE: &str = "cruise";
pub const REVERSE: &str = "reverse";

// A truck slower than this is "stopped"; below LAUNCH_MPS but moving in gear it
// is still pulling away rather than cruising. LAUNCH_THROTTLE matches the
// throttle floor the vehicle uses to tell a real launch from a coasting creep.
pub const STOP_MPS: f64 = 0.3;
pub const LAUNCH_MPS: f64 = 2.5;
pub const LAUNCH_THROTTLE: f64 = 0.15;

// The Mack start settles near 700 RPM. Give the running sound a moment
// there before blending up to the simulated fast idle.
const CAB_START_SETTLE_RPM: f64 = 700.0;
const CAB_IDLE_HOLD_S: f64 = 0.30;
const CAB_IDLE_RISE_S: f64 = 0.65;
const CAB_IDLE_RISE_END_S: f64 = CAB_IDLE_HOLD_S + CAB_IDLE_RISE_S;
const CAB_IDLE_MAX_RPM: f64 = 1100.0;
const CAB_IDLE_MAX_LOAD: f64 = 0.02;

/// Ignition playback phases. The backend supplies the starter handle and
/// reports its completion. Prepared cab loops already have their own
/// playback position when that cue ends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum IgnitionPlayback<H> {
    Inactive,
    OneShot(H),
    CabStarter(H),
    CabIdleRise { elapsed_s: f64 },
}

#[derive(Debug, Clone, Copy)]
pub enum IgnitionEvent<H> {
    PlayOneShot(H),
    PlayCabStarter(H),
    StarterFinished,
    Update { dt: f64, rpm: f64, load: f64 },
    Stop,
}

impl<H: Copy> IgnitionPlayback<H> {
    pub fn next(self, event: IgnitionEvent<H>) -> Self {
        use IgnitionEvent as Event;
        match (self, event) {
            (_, Event::Stop) | (Self::OneShot(_), Event::StarterFinished) => Self::Inactive,
            (Self::Inactive, Event::PlayOneShot(handle)) => Self::OneShot(handle),
            (Self::Inactive, Event::PlayCabStarter(handle)) => Self::CabStarter(handle),
            (Self::CabStarter(_), Event::StarterFinished) => Self::CabIdleRise { elapsed_s: 0.0 },
            (Self::CabIdleRise { elapsed_s }, Event::Update { dt, rpm, load }) => {
                let elapsed_s = elapsed_s + dt.max(0.0);
                if elapsed_s >= CAB_IDLE_RISE_END_S
                    || rpm > CAB_IDLE_MAX_RPM
                    || load > CAB_IDLE_MAX_LOAD
                {
                    Self::Inactive
                } else {
                    Self::CabIdleRise { elapsed_s }
                }
            }
            _ => self,
        }
    }

    pub fn starter(self) -> Option<H> {
        match self {
            Self::OneShot(sound) | Self::CabStarter(sound) => Some(sound),
            Self::Inactive | Self::CabIdleRise { .. } => None,
        }
    }

    /// Pitch and band selection for the brief transition out of the cab
    /// startup recording. The caller also retains the unmodified live RPM.
    pub fn audible_rpm(self, rpm: f64, load: f64) -> f64 {
        if rpm > CAB_IDLE_MAX_RPM || load > CAB_IDLE_MAX_LOAD {
            return rpm;
        }
        let elapsed_s = match self {
            Self::CabStarter(_) => 0.0,
            Self::CabIdleRise { elapsed_s } => elapsed_s,
            Self::Inactive | Self::OneShot(_) => return rpm,
        };
        let parked = rpm.min(CAB_START_SETTLE_RPM);
        let t = ((elapsed_s - CAB_IDLE_HOLD_S) / CAB_IDLE_RISE_S).clamp(0.0, 1.0);
        parked + (rpm - parked) * t * t * (3.0 - 2.0 * t)
    }
}

pub const DECEL_THROTTLE_OFF: f64 = 0.05;
pub const DECEL_MIN_SPEED_MPS: f64 = 0.5;
pub const DECEL_ENTER_ACCEL_MPS2: f64 = -0.02;
pub const DECEL_EXIT_ACCEL_MPS2: f64 = 0.08;
pub const DECEL_SPEEDUP_EXIT_MPS: f64 = 0.25;
pub const DECEL_OVERREV_MARGIN_RPM: f64 = 200.0;
pub const DECEL_RECOVER_TAU_S: f64 = 0.14;
pub const DECEL_RECOVER_SNAP_RPM: f64 = 5.0;

/// Per-frame physical snapshot read by [`DecelVoice::next`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DecelVoiceInput {
    pub engine_on: bool,
    pub automatic: bool,
    pub gear: i32,
    pub rpm: f64,
    pub idle_rpm: f64,
    pub max_rpm: f64,
    pub throttle: f64,
    pub engine_braking: bool,
    pub shifting: bool,
    pub speed_mps: f64,
    pub net_accel_mps2: f64,
    pub dt: f64,
}

/// Audible engine-RPM voice during automatic deceleration without the engine
/// brake. Suppresses unloaded automatic downshift rev-match blips so the engine
/// settles monotonically with road speed rather than pitching up and down
/// between gears, then smoothly rejoins live RPM once power or retarding resumes.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum DecelVoice {
    #[default]
    Tracking,
    Coasting {
        audible_rpm: f64,
        entry_gear: i32,
        rpm_per_mps: f64,
        min_speed_mps: f64,
    },
    Recovering {
        audible_rpm: f64,
    },
}

impl DecelVoice {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Tracking => "tracking",
            Self::Coasting { .. } => "coasting",
            Self::Recovering { .. } => "recovering",
        }
    }

    pub const fn is_coasting(self) -> bool {
        matches!(self, Self::Coasting { .. })
    }

    pub fn audible_rpm(self, live_rpm: f64) -> f64 {
        match self {
            Self::Tracking => live_rpm,
            Self::Coasting { audible_rpm, .. } | Self::Recovering { audible_rpm } => audible_rpm,
        }
    }

    pub fn next(self, input: DecelVoiceInput) -> Self {
        if !input.engine_on || !input.automatic || input.gear <= 0 {
            return Self::Tracking;
        }
        if input.dt <= 0.0 {
            return self;
        }
        let off_throttle_safe = input.throttle <= DECEL_THROTTLE_OFF
            && !input.engine_braking
            && input.rpm < input.max_rpm - DECEL_OVERREV_MARGIN_RPM;
        let can_enter_coast = off_throttle_safe
            && input.speed_mps > DECEL_MIN_SPEED_MPS
            && input.net_accel_mps2 <= DECEL_ENTER_ACCEL_MPS2;

        let recover = |audible_rpm: f64| -> Self {
            let alpha = 1.0 - (-input.dt / DECEL_RECOVER_TAU_S).exp();
            let next_rpm = audible_rpm + (input.rpm - audible_rpm) * alpha;
            if (next_rpm - input.rpm).abs() <= DECEL_RECOVER_SNAP_RPM {
                Self::Tracking
            } else {
                Self::Recovering {
                    audible_rpm: next_rpm,
                }
            }
        };

        match self {
            Self::Tracking => {
                if can_enter_coast {
                    let audible_rpm = input.rpm.max(input.idle_rpm);
                    Self::Coasting {
                        audible_rpm,
                        entry_gear: input.gear,
                        rpm_per_mps: audible_rpm / input.speed_mps,
                        min_speed_mps: input.speed_mps,
                    }
                } else {
                    Self::Tracking
                }
            }
            Self::Coasting {
                audible_rpm,
                mut entry_gear,
                mut rpm_per_mps,
                mut min_speed_mps,
            } => {
                if !off_throttle_safe
                    || input.net_accel_mps2 > DECEL_EXIT_ACCEL_MPS2
                    || input.speed_mps > min_speed_mps + DECEL_SPEEDUP_EXIT_MPS
                {
                    return recover(audible_rpm);
                }
                min_speed_mps = min_speed_mps.min(input.speed_mps);
                if input.speed_mps <= DECEL_MIN_SPEED_MPS {
                    let projected = (input.speed_mps * rpm_per_mps).max(input.idle_rpm);
                    let next_rpm = audible_rpm
                        .min(projected)
                        .min(input.rpm.max(input.idle_rpm))
                        .max(input.idle_rpm);
                    if input.shifting {
                        return Self::Coasting {
                            audible_rpm: next_rpm,
                            entry_gear,
                            rpm_per_mps,
                            min_speed_mps,
                        };
                    }
                    return if (next_rpm - input.rpm).abs() <= DECEL_RECOVER_SNAP_RPM {
                        Self::Tracking
                    } else {
                        recover(next_rpm)
                    };
                }
                if input.gear > entry_gear {
                    entry_gear = input.gear;
                    rpm_per_mps = rpm_per_mps.min(input.rpm.max(input.idle_rpm) / input.speed_mps);
                }
                let projected = (input.speed_mps * rpm_per_mps).max(input.idle_rpm);
                let next_rpm = audible_rpm
                    .min(projected)
                    .min(input.rpm.max(input.idle_rpm))
                    .max(input.idle_rpm);
                if next_rpm < projected {
                    rpm_per_mps = next_rpm / input.speed_mps;
                }
                Self::Coasting {
                    audible_rpm: next_rpm,
                    entry_gear,
                    rpm_per_mps,
                    min_speed_mps,
                }
            }
            Self::Recovering { audible_rpm } => {
                if can_enter_coast {
                    let held = audible_rpm.max(input.idle_rpm);
                    Self::Coasting {
                        audible_rpm: held,
                        entry_gear: input.gear,
                        rpm_per_mps: held / input.speed_mps,
                        min_speed_mps: input.speed_mps,
                    }
                } else {
                    recover(audible_rpm)
                }
            }
        }
    }
}

/// The physical signals the engine sound depends on, as plain values.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EngineReading {
    pub engine_on: bool,
    pub stalled: bool,
    pub rpm: f64,
    pub throttle: f64,
    pub speed_mps: f64,
    pub in_reverse: bool,
    pub in_neutral: bool,
    /// parking brake or spring brakes are set
    pub parked_brakes_holding: bool,
    /// air pressure at/above the governor release
    pub air_ready: bool,
}

/// What to play: the named state plus the air-fill overlay flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineVoice {
    pub state: EngineState,
    pub pressurizing: bool,
}

/// Name the engine situation. See the module docs for the states.
pub fn classify(r: &EngineReading) -> EngineVoice {
    if !r.engine_on || r.stalled {
        return EngineVoice {
            state: EngineState::Off,
            pressurizing: false,
        };
    }

    // The air-fill loop plays whenever the engine is running below governor
    // release, regardless of which engine state is playing over it.
    let building = !r.air_ready;

    if r.in_reverse {
        return EngineVoice {
            state: EngineState::Reverse,
            pressurizing: building,
        };
    }

    let stationary = r.speed_mps < STOP_MPS;
    let parked = r.in_neutral || r.parked_brakes_holding;

    if stationary && parked {
        // The flip: fast park idle while air builds, drive-ready idle once up.
        let state = if building {
            EngineState::ParkIdle
        } else {
            EngineState::ReadyIdle
        };
        return EngineVoice {
            state,
            pressurizing: building,
        };
    }

    if stationary {
        // In gear, stopped, brakes off: on the throttle it is a launch; off it,
        // it is holding a ready idle (foot on the brake at a light).
        let state = if r.throttle > LAUNCH_THROTTLE {
            EngineState::Launch
        } else {
            EngineState::ReadyIdle
        };
        return EngineVoice {
            state,
            pressurizing: building,
        };
    }

    // Rolling: still launching until up to speed, then cruising.
    if r.speed_mps < LAUNCH_MPS && !r.in_neutral {
        return EngineVoice {
            state: EngineState::Launch,
            pressurizing: building,
        };
    }
    EngineVoice {
        state: EngineState::Cruise,
        pressurizing: building,
    }
}

/// The slice of a live truck the engine voice reads. The Python adapter was
/// duck-typed over `TruckState` and its transmission; `sim::TruckState`
/// implements this so [`reading_from_truck`] works on the real thing.
pub trait EngineTruck {
    fn engine_on(&self) -> bool;
    fn stalled(&self) -> bool;
    fn rpm(&self) -> f64;
    fn throttle(&self) -> f64;
    fn velocity_mps(&self) -> f64;
    fn in_reverse(&self) -> bool;
    fn in_neutral(&self) -> bool;
    fn parking_brake(&self) -> bool;
    fn spring_brakes_active(&self) -> bool;
    fn air_ready(&self) -> bool;
}

/// Adapt a live truck to an [`EngineReading`].
pub fn reading_from_truck<T: EngineTruck + ?Sized>(truck: &T) -> EngineReading {
    EngineReading {
        engine_on: truck.engine_on(),
        stalled: truck.stalled(),
        rpm: truck.rpm(),
        throttle: truck.throttle(),
        speed_mps: truck.velocity_mps().abs(),
        in_reverse: truck.in_reverse(),
        in_neutral: truck.in_neutral(),
        parked_brakes_holding: truck.parking_brake() || truck.spring_brakes_active(),
        air_ready: truck.air_ready(),
    }
}

#[cfg(test)]
mod tests {
    //! Engine-audio state classifier: the contract the engine voice and the
    //! parking/backing feature both read.
    use super::*;

    #[test]
    fn ignition_playback_transitions() {
        use IgnitionEvent as Event;
        use IgnitionPlayback::{CabIdleRise, CabStarter, Inactive, OneShot};

        let update = |dt, rpm, load| Event::Update { dt, rpm, load };
        let initial_rise = CabIdleRise { elapsed_s: 0.0 };
        for (phase, event, expected) in [
            (Inactive, Event::PlayOneShot(1), OneShot(1)),
            (OneShot(1), Event::PlayOneShot(2), OneShot(1)),
            (OneShot(1), Event::StarterFinished, Inactive),
            (Inactive, Event::PlayCabStarter(1), CabStarter(1)),
            (CabStarter(1), Event::PlayCabStarter(2), CabStarter(1)),
            (CabStarter(1), Event::StarterFinished, initial_rise),
            (CabStarter(1), Event::Stop, Inactive),
            (
                initial_rise,
                update(0.3, 900.0, 0.0),
                CabIdleRise { elapsed_s: 0.3 },
            ),
            (initial_rise, update(1.0, 900.0, 0.0), Inactive),
            (initial_rise, update(0.0, 900.0, 0.5), Inactive),
            (initial_rise, Event::Stop, Inactive),
        ] {
            assert_eq!(phase.next(event), expected, "{phase:?} and {event:?}");
        }
    }

    #[test]
    fn cab_start_holds_then_rises_toward_fast_idle_without_delaying_throttle() {
        let crank = IgnitionPlayback::CabStarter(1);
        assert_eq!(crank.audible_rpm(900.0, 0.0), 700.0);
        let rise = crank.next(IgnitionEvent::StarterFinished);
        assert_eq!(rise.audible_rpm(600.0, 0.0), 600.0);
        assert_eq!(rise.audible_rpm(900.0, 0.5), 900.0);
        let midpoint = rise.next(IgnitionEvent::Update {
            dt: CAB_IDLE_HOLD_S + CAB_IDLE_RISE_S / 2.0,
            rpm: 900.0,
            load: 0.0,
        });
        assert!((midpoint.audible_rpm(900.0, 0.0) - 800.0).abs() < 1e-6);
    }

    fn reading() -> EngineReading {
        EngineReading {
            engine_on: true,
            stalled: false,
            rpm: 600.0,
            throttle: 0.0,
            speed_mps: 0.0,
            in_reverse: false,
            in_neutral: true,
            parked_brakes_holding: true,
            air_ready: true,
        }
    }

    #[test]
    fn test_engine_off_is_off() {
        let r = EngineReading {
            engine_on: false,
            ..reading()
        };
        assert_eq!(classify(&r).state, EngineState::Off);
        assert_eq!(classify(&r).state.as_str(), OFF);
    }

    #[test]
    fn test_stalled_is_off() {
        let r = EngineReading {
            stalled: true,
            ..reading()
        };
        assert_eq!(classify(&r).state, EngineState::Off);
    }

    #[test]
    fn test_parked_while_air_builds_is_park_idle_with_pressurizing() {
        let v = classify(&EngineReading {
            air_ready: false,
            ..reading()
        });
        assert_eq!(v.state, EngineState::ParkIdle);
        assert_eq!(v.state.as_str(), PARK_IDLE);
        assert!(v.pressurizing);
    }

    #[test]
    fn test_park_idle_flips_to_ready_idle_when_air_is_up() {
        // The Josh flip: same parked truck, air now at governor release.
        let v = classify(&EngineReading {
            air_ready: true,
            ..reading()
        });
        assert_eq!(v.state, EngineState::ReadyIdle);
        assert_eq!(v.state.as_str(), READY_IDLE);
        assert!(!v.pressurizing);
    }

    #[test]
    fn test_reverse_wins_over_idle_and_still_shows_air_fill() {
        let v = classify(&EngineReading {
            in_reverse: true,
            air_ready: false,
            ..reading()
        });
        assert_eq!(v.state, EngineState::Reverse);
        assert_eq!(v.state.as_str(), REVERSE);
        assert!(v.pressurizing);
    }

    #[test]
    fn test_in_gear_stopped_on_throttle_is_launch() {
        let v = classify(&EngineReading {
            in_neutral: false,
            parked_brakes_holding: false,
            throttle: 0.5,
            ..reading()
        });
        assert_eq!(v.state, EngineState::Launch);
        assert_eq!(v.state.as_str(), LAUNCH);
    }

    #[test]
    fn test_in_gear_stopped_off_throttle_holds_ready_idle() {
        let v = classify(&EngineReading {
            in_neutral: false,
            parked_brakes_holding: false,
            throttle: 0.0,
            ..reading()
        });
        assert_eq!(v.state, EngineState::ReadyIdle);
    }

    #[test]
    fn test_rolling_slow_in_gear_is_launch() {
        let v = classify(&EngineReading {
            in_neutral: false,
            parked_brakes_holding: false,
            speed_mps: 1.5,
            ..reading()
        });
        assert_eq!(v.state, EngineState::Launch);
    }

    #[test]
    fn test_rolling_up_to_speed_is_cruise() {
        let v = classify(&EngineReading {
            in_neutral: false,
            parked_brakes_holding: false,
            speed_mps: 15.0,
            ..reading()
        });
        assert_eq!(v.state, EngineState::Cruise);
        assert_eq!(v.state.as_str(), CRUISE);
    }

    /// A parked truck as the adapter sees it: engine started, air up, parking
    /// brake set. The Python test drove a real `TruckState` through
    /// `start_engine()` / `set_air_ready(parking_brake=True)`; that end-to-end
    /// check belongs with the `sim` port, which implements [`EngineTruck`].
    struct ParkedTruck;

    impl EngineTruck for ParkedTruck {
        fn engine_on(&self) -> bool {
            true
        }
        fn stalled(&self) -> bool {
            false
        }
        fn rpm(&self) -> f64 {
            600.0
        }
        fn throttle(&self) -> f64 {
            0.0
        }
        fn velocity_mps(&self) -> f64 {
            -0.0
        }
        fn in_reverse(&self) -> bool {
            false
        }
        fn in_neutral(&self) -> bool {
            true
        }
        fn parking_brake(&self) -> bool {
            true
        }
        fn spring_brakes_active(&self) -> bool {
            false
        }
        fn air_ready(&self) -> bool {
            true
        }
    }

    #[test]
    fn test_reading_from_a_parked_truck_classifies_and_flips() {
        // A freshly parked truck starts below governor release, then reaches it.
        let v = classify(&reading_from_truck(&ParkedTruck));
        assert_eq!(v.state, EngineState::ReadyIdle);
        assert!(!v.pressurizing);
    }

    fn base_decel_input() -> DecelVoiceInput {
        DecelVoiceInput {
            engine_on: true,
            automatic: true,
            gear: 10,
            rpm: 1400.0,
            idle_rpm: 600.0,
            max_rpm: 2200.0,
            throttle: 0.0,
            engine_braking: false,
            shifting: false,
            speed_mps: 25.0,
            net_accel_mps2: -0.5,
            dt: 1.0 / 60.0,
        }
    }

    #[test]
    fn decel_voice_transition_table() {
        let base = base_decel_input();

        // Immediate reset cases -> Tracking.
        let sample_coast = DecelVoice::Coasting {
            audible_rpm: 1200.0,
            entry_gear: 9,
            rpm_per_mps: 50.0,
            min_speed_mps: 24.0,
        };
        for bad in [
            DecelVoiceInput {
                engine_on: false,
                ..base
            },
            DecelVoiceInput {
                automatic: false,
                ..base
            },
            DecelVoiceInput { gear: 0, ..base },
            DecelVoiceInput { gear: -1, ..base },
        ] {
            assert_eq!(sample_coast.next(bad), DecelVoice::Tracking);
        }

        // Zero-dt (held/lockstep/sync) frames preserve Coasting unless invalid.
        assert_eq!(
            sample_coast.next(DecelVoiceInput { dt: 0.0, ..base }),
            sample_coast
        );
        assert_eq!(
            sample_coast.next(DecelVoiceInput {
                engine_on: false,
                dt: 0.0,
                ..base
            }),
            DecelVoice::Tracking
        );

        // Tracking stays Tracking unless off-throttle, no jake, rolling, well under redline, and decelerating.
        assert_eq!(
            DecelVoice::Tracking.next(DecelVoiceInput {
                throttle: 0.3,
                ..base
            }),
            DecelVoice::Tracking
        );
        assert_eq!(
            DecelVoice::Tracking.next(DecelVoiceInput {
                engine_braking: true,
                ..base
            }),
            DecelVoice::Tracking
        );
        assert_eq!(
            DecelVoice::Tracking.next(DecelVoiceInput {
                speed_mps: 0.4,
                ..base
            }),
            DecelVoice::Tracking
        );
        assert_eq!(
            DecelVoice::Tracking.next(DecelVoiceInput {
                rpm: 2050.0,
                ..base
            }),
            DecelVoice::Tracking
        );
        assert_eq!(
            DecelVoice::Tracking.next(DecelVoiceInput {
                net_accel_mps2: 0.0,
                ..base
            }),
            DecelVoice::Tracking
        );

        // Tracking -> Coasting on deceleration.
        let coasting = DecelVoice::Tracking.next(base);
        assert!(coasting.is_coasting());
        assert_eq!(coasting.key(), "coasting");
        assert_eq!(coasting.audible_rpm(base.rpm), 1400.0);

        // Coasting ignores a downshift rev-match spike upward and follows road speed downward.
        let downshift_spike = coasting.next(DecelVoiceInput {
            gear: 9,
            rpm: 1650.0,
            speed_mps: 22.0,
            ..base
        });
        assert!(downshift_spike.is_coasting());
        let expected_proj = 22.0 * (1400.0 / 25.0);
        assert!((downshift_spike.audible_rpm(1650.0) - expected_proj).abs() < 1e-9);

        // Coasting clamps down to a lower upshift RPM if the box upshifted, without rising afterward.
        let upshifted = downshift_spike.next(DecelVoiceInput {
            gear: 10,
            rpm: 1000.0,
            speed_mps: 21.5,
            ..base
        });
        assert!(upshifted.is_coasting());
        assert!((upshifted.audible_rpm(1000.0) - 1000.0).abs() < 1e-9);

        // Coasting -> Recovering on throttle, jake, downgrade speedup, speed gain, near-redline, or stop.
        for exit in [
            DecelVoiceInput {
                throttle: 0.4,
                rpm: 1500.0,
                ..base
            },
            DecelVoiceInput {
                engine_braking: true,
                rpm: 1500.0,
                ..base
            },
            DecelVoiceInput {
                net_accel_mps2: 0.2,
                rpm: 1500.0,
                ..base
            },
            DecelVoiceInput {
                speed_mps: 26.0,
                rpm: 1500.0,
                ..base
            },
            DecelVoiceInput {
                rpm: 2050.0,
                ..base
            },
            DecelVoiceInput {
                speed_mps: 0.4,
                shifting: false,
                rpm: 650.0,
                ..base
            },
        ] {
            let next = coasting.next(exit);
            assert_eq!(next.key(), "recovering", "expected recovering for {exit:?}");
        }

        // Crossing DECEL_MIN_SPEED_MPS while finishing a late downshift holds idle rather than blipping upward.
        let idle_coast = DecelVoice::Coasting {
            audible_rpm: 600.0,
            entry_gear: 3,
            rpm_per_mps: 50.0,
            min_speed_mps: 1.0,
        };
        let late_shift = idle_coast.next(DecelVoiceInput {
            speed_mps: 0.3,
            shifting: true,
            rpm: 950.0,
            ..base
        });
        assert!(late_shift.is_coasting());
        assert_eq!(late_shift.audible_rpm(950.0), 600.0);
        let settling_shift = idle_coast.next(DecelVoiceInput {
            speed_mps: 0.3,
            shifting: true,
            rpm: 600.0,
            ..base
        });
        assert!(settling_shift.is_coasting());
        assert_eq!(
            settling_shift.next(DecelVoiceInput {
                speed_mps: 0.0,
                shifting: false,
                rpm: 600.0,
                ..base
            }),
            DecelVoice::Tracking
        );

        // Recovering -> Tracking once within DECEL_RECOVER_SNAP_RPM.
        let near = DecelVoice::Recovering {
            audible_rpm: 1396.0,
        };
        assert_eq!(
            near.next(DecelVoiceInput {
                throttle: 0.3,
                ..base
            }),
            DecelVoice::Tracking
        );

        // Recovering -> Coasting immediately if braking resumes mid-recovery.
        let mid_recover = DecelVoice::Recovering {
            audible_rpm: 1000.0,
        };
        let re_coasted = mid_recover.next(base);
        assert!(re_coasted.is_coasting());
        assert_eq!(re_coasted.audible_rpm(base.rpm), 1000.0);
    }

    #[test]
    fn decel_voice_silences_automatic_braking_sawtooth_and_keeps_jake_and_runaways_live() {
        use crate::sim::vehicle::{TruckSpecs, TruckState, MPS_TO_MPH, REFERENCE_CARGO_KG};

        let dt = 1.0 / 60.0;
        let decel_input = |t: &TruckState| DecelVoiceInput {
            engine_on: t.engine_on,
            automatic: t.transmission.automatic,
            gear: t.transmission.gear,
            rpm: t.rpm,
            idle_rpm: t.specs.idle_rpm,
            max_rpm: t.specs.max_rpm,
            throttle: t.throttle,
            engine_braking: t.engine_brake() && t.engine_on,
            shifting: t.transmission.shifting(),
            speed_mps: t.velocity_mps.max(0.0),
            net_accel_mps2: t.net_accel_mph_per_s() / MPS_TO_MPH,
            dt,
        };
        let run_stop = |cargo_kg: f64, brake: f64, emergency: bool| {
            let mut truck = TruckState::new(TruckSpecs::default());
            truck.transmission.automatic = true;
            truck.transmission.gear = 10;
            truck.cargo_kg = cargo_kg;
            truck.set_air_ready(false);
            truck.start_engine();
            truck.velocity_mps = 65.0 / MPS_TO_MPH;
            truck.rpm = truck.coupled_rpm(None);
            truck.brake = brake;
            truck.emergency_brake = emergency;
            let mut voice = DecelVoice::Tracking;
            let mut prev_aud = voice.audible_rpm(truck.rpm);
            let mut max_up = 0.0f64;
            let mut min_gear = truck.transmission.gear;
            let mut phys_up_frames = 0u32;
            for _ in 0..(40 * 60) {
                let prev_phys = truck.rpm;
                truck.auto_shift();
                truck.update(dt);
                if truck.rpm > prev_phys + 1.0 {
                    phys_up_frames += 1;
                }
                min_gear = min_gear.min(truck.transmission.gear);
                voice = voice.next(decel_input(&truck));
                let aud = voice.audible_rpm(truck.rpm);
                max_up = max_up.max(aud - prev_aud);
                assert!(
                    aud <= prev_aud + 1e-9,
                    "audible RPM rose during braking: {prev_aud:.2} -> {aud:.2} (gear {}, phys {:.1})",
                    truck.transmission.gear,
                    truck.rpm
                );
                prev_aud = aud;
                if truck.velocity_mps <= 0.0 {
                    break;
                }
            }
            (min_gear, phys_up_frames, max_up, prev_aud)
        };

        for (cargo, brake, emergency) in [
            (REFERENCE_CARGO_KG, 0.45, false),
            (REFERENCE_CARGO_KG, 0.90, false),
            (REFERENCE_CARGO_KG, 1.0, true),
            (0.0, 0.45, false),
        ] {
            let (min_gear, phys_up, max_up, end_rpm) = run_stop(cargo, brake, emergency);
            assert!(min_gear <= 4, "expected downshifts, stopped at G{min_gear}");
            assert!(
                phys_up > 10,
                "expected physics rev-match spikes, got {phys_up}"
            );
            assert!(max_up <= 1e-9, "audible RPM ticked up by {max_up}");
            assert!(
                (end_rpm - 600.0).abs() <= 5.0,
                "expected idle settle, got {end_rpm}"
            );
        }

        // Jake stage 3 deceleration stays Tracking and keeps upward rev-match blips.
        let mut jake_truck = TruckState::new(TruckSpecs::default());
        jake_truck.transmission.automatic = true;
        jake_truck.transmission.gear = 9;
        jake_truck.set_air_ready(false);
        jake_truck.start_engine();
        jake_truck.velocity_mps = 50.0 / MPS_TO_MPH;
        jake_truck.rpm = jake_truck.coupled_rpm(None);
        jake_truck.engine_brake_stage = 3;
        let mut jake_voice = DecelVoice::Tracking;
        let mut saw_jake_up = false;
        let mut prev = jake_truck.rpm;
        for _ in 0..(10 * 60) {
            jake_truck.auto_shift();
            jake_truck.update(dt);
            jake_voice = jake_voice.next(decel_input(&jake_truck));
            assert_eq!(jake_voice, DecelVoice::Tracking);
            let aud = jake_voice.audible_rpm(jake_truck.rpm);
            if aud > prev + 10.0 {
                saw_jake_up = true;
            }
            prev = aud;
        }
        assert!(saw_jake_up, "jake downshift blip must remain audible");

        // Steep downgrade coast (grade -0.06, no brake, no jake) stays Tracking as speed climbs.
        let mut grade_truck = TruckState::new(TruckSpecs::default());
        grade_truck.transmission.automatic = true;
        grade_truck.transmission.gear = 10;
        grade_truck.grade = -0.06;
        grade_truck.set_air_ready(false);
        grade_truck.start_engine();
        grade_truck.velocity_mps = 55.0 / MPS_TO_MPH;
        grade_truck.rpm = grade_truck.coupled_rpm(None);
        let mut grade_voice = DecelVoice::Tracking;
        for _ in 0..(5 * 60) {
            grade_truck.auto_shift();
            grade_truck.update(dt);
            grade_voice = grade_voice.next(decel_input(&grade_truck));
            assert_eq!(grade_voice, DecelVoice::Tracking);
        }

        // Braking from 65 -> ~30 mph then applying throttle recovers smoothly without snapping.
        let mut resume_truck = TruckState::new(TruckSpecs::default());
        resume_truck.transmission.automatic = true;
        resume_truck.transmission.gear = 10;
        resume_truck.set_air_ready(false);
        resume_truck.start_engine();
        resume_truck.velocity_mps = 65.0 / MPS_TO_MPH;
        resume_truck.rpm = resume_truck.coupled_rpm(None);
        resume_truck.brake = 0.45;
        let mut resume_voice = DecelVoice::Tracking;
        for _ in 0..(10 * 60) {
            resume_truck.auto_shift();
            resume_truck.update(dt);
            resume_voice = resume_voice.next(decel_input(&resume_truck));
        }
        assert!(resume_voice.is_coasting());
        let before_resume = resume_voice.audible_rpm(resume_truck.rpm);
        assert!(before_resume < resume_truck.rpm - 200.0);
        resume_truck.brake = 0.0;
        resume_truck.throttle = 0.6;
        let mut prev_rec = before_resume;
        let mut max_step = 0.0f64;
        for _ in 0..(2 * 60) {
            resume_truck.auto_shift();
            resume_truck.update(dt);
            resume_voice = resume_voice.next(decel_input(&resume_truck));
            let cur = resume_voice.audible_rpm(resume_truck.rpm);
            max_step = max_step.max((cur - prev_rec).abs());
            prev_rec = cur;
        }
        assert!(
            max_step < 100.0,
            "recovery jumped {max_step:.1} RPM in one frame"
        );
        assert_eq!(resume_voice, DecelVoice::Tracking);
    }
}
