//! Rear axle whine: the drive pinion meshing with the ring gear.
//!
//! Its pitch follows the driveshaft, so road speed sets it whatever the
//! gear; how hard the gears are loaded sets its level. The phase is one
//! explicit machine, stepped once a frame from the truck. Pure ambience:
//! nothing here is spoken.

use crate::sim::transmission::FINAL_DRIVE;

/// The synthesized whine loop (`sound-test/synth_driveline_whine.py`).
pub const DRIVELINE_WHINE_KEY: &str = "vehicle/driveline_whine";
/// The loop's fundamental, in hertz, at playback rate 1.
pub const WHINE_LOOP_HZ: f64 = 400.0;
/// Teeth on the drive pinion. Derived: the whine in the Mack 427 coast
/// recording (`SemiTruck_S08IN.859`, 1:35 to 1:40) runs at 16.38 crank
/// orders, and in the game's 0.74 top gear that is 12.1 per driveshaft turn.
pub const PINION_TEETH: f64 = 12.0;
/// Below this road speed the whine is gone (about 12 mph): the mesh is too
/// slow and too low to hear over the engine.
const SILENT_BELOW_MPS: f64 = 5.4;
/// The machine leaves `Still` only above this speed, so a truck creeping
/// at the threshold does not flutter in and out.
const WAKE_ABOVE_MPS: f64 = 6.0;
/// The whine reaches its full level here (65 mph) and holds above it.
const FULL_LEVEL_MPS: f64 = 29.06;
/// Fraction of rated torque above which the gears carry drive load.
const DRIVE_THROTTLE: f64 = 0.08;
/// Peak loop level, well under the engine: in the source recording the
/// whine carries 16 dB less energy than the whole cab sound, and the engine
/// loops already hold some of their own, so this sits about 22 dB under the
/// engine bed at highway speed.
const MAX_WHINE_LEVEL: f64 = 0.08;
/// Level by phase: loaded on drive, a little under on coast (more under an
/// engine brake), and faint with no torque through the gears.
const DRIVE_FLOOR: f64 = 0.55;
const COAST_LEVEL: f64 = 0.80;
const ENGINE_BRAKE_LEVEL: f64 = 0.95;
const FLOAT_LEVEL: f64 = 0.30;
/// Level smoothing, so a shift or a lift glides instead of stepping.
const LEVEL_TAU_S: f64 = 0.20;
/// Loop fade when the whine starts or stops, in milliseconds.
pub const DRIVELINE_FADE_MS: u32 = 250;

/// How the drive axle is loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrivelinePhase {
    /// Parked or too slow to hear.
    Still,
    /// In gear, on the throttle: the drive side of the teeth.
    Drive,
    /// In gear, off the throttle: the coast side.
    Coast,
    /// Rolling with no torque through the gears: neutral, clutch out, a shift.
    Float,
}

impl DrivelinePhase {
    pub fn key(self) -> &'static str {
        match self {
            DrivelinePhase::Still => "still",
            DrivelinePhase::Drive => "drive",
            DrivelinePhase::Coast => "coast",
            DrivelinePhase::Float => "float",
        }
    }

    /// The one place the phase moves.
    pub fn next(self, input: &DrivelineInput) -> DrivelinePhase {
        let speed = input.speed_mps.abs();
        let rolling = if self == DrivelinePhase::Still {
            speed > WAKE_ABOVE_MPS
        } else {
            speed >= SILENT_BELOW_MPS
        };
        if !rolling {
            DrivelinePhase::Still
        } else if !input.in_gear {
            DrivelinePhase::Float
        } else if input.throttle > DRIVE_THROTTLE {
            DrivelinePhase::Drive
        } else {
            DrivelinePhase::Coast
        }
    }
}

/// Per-frame inputs to [`DrivelineWhine::step`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrivelineInput {
    pub speed_mps: f64,
    pub wheel_radius_m: f64,
    /// A gear is selected, the clutch is in and no shift is under way.
    pub in_gear: bool,
    /// Delivered torque as a fraction of rated torque, after grip and gearing.
    pub throttle: f64,
    /// The engine brake is retarding through the drive axle.
    pub engine_brake: bool,
    pub dt: f64,
}

/// What the audio layer should play this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrivelineOutput {
    /// Loop level; `0.0` means stop the loop.
    pub level: f64,
    /// Playback rate for the loop.
    pub rate: f64,
}

/// The whine's phase and its smoothed level.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrivelineWhine {
    pub phase: DrivelinePhase,
    pub level: f64,
}

impl Default for DrivelineWhine {
    fn default() -> Self {
        Self {
            phase: DrivelinePhase::Still,
            level: 0.0,
        }
    }
}

/// The pinion's mesh frequency at a road speed: wheel turns, times the axle
/// ratio, times the pinion's teeth.
pub fn mesh_hz(speed_mps: f64, wheel_radius_m: f64) -> f64 {
    let wheel_rps = speed_mps.abs() / (2.0 * std::f64::consts::PI * wheel_radius_m.max(0.1));
    wheel_rps * FINAL_DRIVE * PINION_TEETH
}

impl DrivelineWhine {
    pub fn step(&mut self, input: DrivelineInput) -> DrivelineOutput {
        self.phase = self.phase.next(&input);
        let speed = input.speed_mps.abs();
        let by_speed = ((speed - SILENT_BELOW_MPS) / (FULL_LEVEL_MPS - SILENT_BELOW_MPS))
            .clamp(0.0, 1.0)
            .powf(1.5);
        let load = input.throttle.clamp(0.0, 1.0);
        let drive = DRIVE_FLOOR + (1.0 - DRIVE_FLOOR) * load;
        let by_load = match self.phase {
            DrivelinePhase::Still => 0.0,
            DrivelinePhase::Drive => drive,
            DrivelinePhase::Coast => {
                // Ease the teeth off their coast face as power returns. A
                // small cruise correction across the boundary must not pulse.
                let coast = if input.engine_brake {
                    ENGINE_BRAKE_LEVEL
                } else {
                    COAST_LEVEL
                };
                let t = load / DRIVE_THROTTLE;
                coast + (drive - coast) * t * t * (3.0 - 2.0 * t)
            }
            DrivelinePhase::Float => FLOAT_LEVEL,
        };
        let target = MAX_WHINE_LEVEL * by_speed * by_load;
        if input.dt <= 0.0 || self.phase == DrivelinePhase::Still {
            self.level = target;
        } else {
            let alpha = 1.0 - (-input.dt / LEVEL_TAU_S).exp();
            self.level += (target - self.level) * alpha;
        }
        if self.level < 1e-4 {
            self.level = 0.0;
        }
        DrivelineOutput {
            level: self.level,
            rate: mesh_hz(speed, input.wheel_radius_m) / WHINE_LOOP_HZ,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(speed_mph: f64, in_gear: bool, throttle: f64) -> DrivelineInput {
        DrivelineInput {
            speed_mps: speed_mph * 0.44704,
            wheel_radius_m: 0.5,
            in_gear,
            throttle,
            engine_brake: false,
            dt: 1.0 / 60.0,
        }
    }

    #[test]
    fn transition_table() {
        use DrivelinePhase::*;
        // (from, speed mph, in gear, throttle, to)
        let table = [
            (Still, 0.0, true, 0.5, Still),
            (Still, 12.5, true, 0.5, Still), // under the wake speed
            (Still, 14.0, true, 0.5, Drive),
            (Still, 14.0, true, 0.0, Coast),
            (Still, 14.0, false, 0.5, Float),
            (Drive, 12.5, true, 0.5, Drive), // inside the hysteresis
            (Drive, 11.0, true, 0.5, Still),
            (Drive, 60.0, true, 0.05, Coast),
            (Drive, 60.0, false, 0.6, Float),
            (Coast, 60.0, true, 0.3, Drive),
            (Coast, 60.0, false, 0.0, Float),
            (Coast, 5.0, true, 0.0, Still),
            (Float, 60.0, true, 0.0, Coast),
            (Float, 60.0, true, 0.9, Drive),
            (Float, 3.0, false, 0.0, Still),
        ];
        for (from, mph, gear, throttle, to) in table {
            assert_eq!(
                from.next(&input(mph, gear, throttle)),
                to,
                "{from:?} at {mph} mph, gear {gear}, throttle {throttle}"
            );
        }
    }

    #[test]
    fn silent_when_parked() {
        let mut whine = DrivelineWhine::default();
        let out = whine.step(DrivelineInput {
            dt: 0.0,
            ..input(0.0, true, 0.8)
        });
        assert_eq!(out.level, 0.0);
        assert_eq!(whine.phase, DrivelinePhase::Still);
    }

    #[test]
    fn pitch_follows_road_speed_not_the_engine() {
        // 65 mph on 0.5 m wheels: 9.25 wheel turns a second, 32.8 at the
        // driveshaft, a 394 Hz mesh -- the 400 Hz loop played just under 1.
        let hz = mesh_hz(65.0 * 0.44704, 0.5);
        assert!((hz - 394.0).abs() < 1.0, "{hz}");
        let mut whine = DrivelineWhine::default();
        let a = whine.step(input(65.0, true, 0.6)).rate;
        let b = whine.step(input(65.0, false, 0.0)).rate;
        assert_eq!(a, b);
        assert!((whine.step(input(32.5, true, 0.6)).rate * 2.0 - a).abs() < 1e-9);
    }

    #[test]
    fn taking_up_power_cannot_step_the_axle_level_at_constant_speed() {
        for engine_brake in [false, true] {
            let mut whine = DrivelineWhine::default();
            let mut previous: Option<f64> = None;
            for step in (0..=150).chain((0..150).rev()) {
                let out = whine.step(DrivelineInput {
                    dt: 0.0, // observe the target, before the time smoother
                    engine_brake,
                    ..input(65.0, true, f64::from(step) / 1000.0)
                });
                if let Some(prev) = previous {
                    assert!((out.level - prev).abs() < 0.001);
                }
                previous = Some(out.level);
            }
        }
    }

    #[test]
    fn level_orders_drive_over_coast_over_float_and_stays_under_the_engine() {
        let settle = |gear, throttle| {
            let mut whine = DrivelineWhine::default();
            let mut out = whine.step(input(65.0, gear, throttle));
            for _ in 0..600 {
                out = whine.step(input(65.0, gear, throttle));
            }
            out.level
        };
        let drive = settle(true, 1.0);
        let coast = settle(true, 0.0);
        let float = settle(false, 0.0);
        assert!(drive > coast && coast > float && float > 0.0);
        assert!(drive <= MAX_WHINE_LEVEL + 1e-9);
        // Quieter at town speed than on the highway.
        let mut whine = DrivelineWhine::default();
        let mut town = 0.0;
        for _ in 0..600 {
            town = whine.step(input(25.0, true, 1.0)).level;
        }
        assert!(town < drive * 0.4);
    }
}
