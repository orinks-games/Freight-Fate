//! The windshield wipers' sound, computed while it plays.
//!
//! The game publishes a [`WiperDrive`] every frame: where the arm is
//! ([`crate::sim::wiper_arm`]), how fast it sweeps, what the blades meet, and
//! whether the arm is moving. The audio thread owns a [`WiperSynth`] and asks
//! it for samples with [`WiperSynth::render`]. Between frames the synth runs
//! its own copy of the arm's phase at the published rate and eases toward
//! each newly published phase, never backward within a sweep, so a knock at
//! either end of travel fires once.
//!
//! What it plays:
//!
//! 1. **The motor**, which carries most of the sound: a hum with its second
//!    harmonic, and a gear tone 2.6 times higher with its own. Its pitch
//!    follows the sweep rate in direct proportion, and it swells with the
//!    blades' speed, more on Low than on High. It runs only while the arm
//!    moves.
//! 2. **Blade rub**, one noise stream per blade: a quiet, bright hiss from
//!    about 1.2 to 8 kHz, as loud as the blade is fast, so it swells
//!    mid-glass. Dry glass rubs rougher, with a stick-slip flutter.
//! 3. **End stops** at the far-end turn and at park: a strike burst into a
//!    small resonator bank, a soft low thud, the turn softer than the park.
//! 4. **The relay click** that starts each intermittent sweep.
//! 5. **Squeak**: each blade has a drifting stickiness; above a threshold
//!    that dry glass lowers, a squeal fades in, its pitch following it.
//! 6. **Stereo**, as wide as the glass: the two blades together span the
//!    windshield out to [`BLADE_PAN_EDGE`] either side. The left blade
//!    sweeps the left half and the right blade the right half, moving the
//!    same way at once, and each blade's rub and squeak travel with it. The
//!    knocks sound at the end of the glass where the blades are; the motor
//!    sits near centre.
//!
//! If no frame is published for [`STALE_AFTER_S`] (a menu over the drive,
//! lockstep holding the world), the synth fades to silence over
//! [`STALE_FADE_S`] and holds its place; the next published frame resumes it.
//!
//! [`WiperSynth::set_cab`] adds a short cab echo ([`CabEcho`]); the game
//! leaves it off.
//!
//! Every tuning number below is ASSUMED: chosen for the sound, not measured
//! from a truck.

use std::f32::consts::TAU;

use crate::live_sound::{
    pan_gains, soft_clip, Biquad, CabEcho, Drift, Mode, ResonatorBank, Rng, StrikeBurst,
};
use crate::sim::windshield::Wipers;
use crate::sim::wiper_arm::{
    sweep_rate, ArmEdges, WiperArm, WIPER_HIGH_SWEEP_S, WIPER_LOW_SWEEP_S,
};

/// ASSUMED: the volume the game plays the wiper feed at on the effects bus,
/// the level the old swipe clip played at.
pub const WIPER_FEED_VOLUME: f64 = 0.55;

/// ASSUMED: seconds without a published frame before the synth fades out.
pub const STALE_AFTER_S: f32 = 0.100;
/// ASSUMED: seconds the stale fade takes; the synth is silent after
/// `STALE_AFTER_S + STALE_FADE_S`.
pub const STALE_FADE_S: f32 = 0.030;

/// ASSUMED: how far out the blades reach in the stereo image: the edges of
/// the windshield (Orinks, 2026-12-07: a wide image, as the glass is).
pub const BLADE_PAN_EDGE: f32 = 0.9;
/// ASSUMED: the gap each blade keeps from centre, where the two halves meet.
const BLADE_PAN_INNER: f32 = 0.05;

/// ASSUMED: overall gain, set so one low sweep on wet glass played at
/// [`WIPER_FEED_VOLUME`] lands near -33 dBFS RMS.
const MASTER_GAIN: f32 = 0.6;

/// ASSUMED: how hard the synth's phase leans toward the published one
/// (rate change per unit of phase error), and the most it may lean.
const PHASE_PULL: f32 = 4.0;
const PHASE_PULL_MAX: f32 = 0.5;
/// ASSUMED: a phase error past this after a stale pause snaps instead.
const RESYNC_SNAP: f32 = 0.25;

/// ASSUMED: wet rub centre and Q: a quiet, bright hiss from about 1.2 to
/// 8 kHz, with as much above 3 kHz as below.
const RUB_WET_HZ: f32 = 2_000.0;
const RUB_WET_Q: f32 = 0.7;
/// ASSUMED: dry rub centre and Q (a little lower and narrower: rubber
/// dragging on glass).
const RUB_DRY_HZ: f32 = 2_200.0;
const RUB_DRY_Q: f32 = 0.9;
/// ASSUMED: rub gain on wet and on dry glass at low-speed mid-stroke.
const RUB_WET_GAIN: f32 = 0.22;
const RUB_DRY_GAIN: f32 = 0.19;
/// ASSUMED: the passenger blade is a little further from the driver.
const FAR_BLADE_GAIN: f32 = 0.75;
/// ASSUMED: stick-slip flutter on dry glass: base rate, rise with blade
/// speed, and depth.
const FLUTTER_HZ: f32 = 20.0;
const FLUTTER_SPEED_HZ: f32 = 26.0;
const FLUTTER_DEPTH: f32 = 0.65;

/// ASSUMED: the motor leads the sound. Its hum at the low speed, the second
/// harmonic, and a gear tone 2.6 times higher with its own second harmonic.
/// Pitch follows the sweep rate in direct proportion.
const MOTOR_HZ: f32 = 115.0;
const MOTOR_GAIN: f32 = 0.10;
const MOTOR_SECOND: f32 = 0.55;
const GEAR_RATIO: f32 = 2.6;
const GEAR_GAIN: f32 = 0.5;
const GEAR_SECOND: f32 = 0.9;
/// ASSUMED: the motor swells with the stroke: its level at the ends of
/// travel against mid-stroke, on Low (about 5 dB under) and on High
/// (about 2 dB under).
const MOTOR_END_LOW: f32 = 0.56;
const MOTOR_END_HIGH: f32 = 0.79;
/// ASSUMED: motor fade in and out, seconds.
const MOTOR_FADE_S: f32 = 0.04;
/// ASSUMED: the motor sits just left of centre, under the dash.
const MOTOR_PAN: f32 = -0.08;

/// ASSUMED: the linkage modes the end stops ring: a soft, low thud, mostly
/// under 400 Hz.
const KNOCK_MODES: [Mode; 3] = [
    Mode {
        freq_hz: 95.0,
        decay_s: 0.050,
        gain: 1.0,
    },
    Mode {
        freq_hz: 180.0,
        decay_s: 0.035,
        gain: 0.6,
    },
    Mode {
        freq_hz: 330.0,
        decay_s: 0.020,
        gain: 0.25,
    },
];
/// ASSUMED: strike lengths and levels; the turn is softer than the park.
const KNOCK_LEN_S: f32 = 0.004;
const PARK_KNOCK: f32 = 1.0;
const TURN_KNOCK: f32 = 0.7;
/// ASSUMED: knock gain once rung. A narrow resonator passes little of a
/// short noise burst, so this is large for a soft thud.
const KNOCK_GAIN: f32 = 3.0;

/// ASSUMED: the relay: one short bright mode, quiet, under the dash.
const RELAY_MODE: Mode = Mode {
    freq_hz: 3_200.0,
    decay_s: 0.004,
    gain: 1.0,
};
const RELAY_LEN_S: f32 = 0.0015;
const RELAY_STRIKE: f32 = 0.375;
const RELAY_PAN: f32 = -0.15;
const RELAY_GAIN: f32 = 4.2;

/// ASSUMED: stickiness drift (range, hold and ease), the squeak threshold on
/// wet and on dry glass, and the squeal itself.
const STICK_LO: f32 = 0.0;
const STICK_HI: f32 = 1.0;
const STICK_HOLD_S: f32 = 0.35;
const STICK_TAU_S: f32 = 0.18;
const SQUEAK_WET_THRESHOLD: f32 = 0.96;
const SQUEAK_DRY_THRESHOLD: f32 = 0.55;
const SQUEAK_RAMP: f32 = 0.12;
const SQUEAK_LO_HZ: f32 = 2_100.0;
const SQUEAK_HI_HZ: f32 = 2_600.0;
const SQUEAK_GAIN: f32 = 0.10;
const SQUEAK_FADE_S: f32 = 0.025;

/// ASSUMED: dryness eases on the audio thread too, so a new frame's value
/// never steps.
const DRYNESS_EASE_S: f32 = 0.15;

/// Samples between filter retunes; the rub's colour moves slowly.
const RETUNE_EVERY: u32 = 32;

/// What the game publishes each frame.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct WiperDrive {
    /// The arm's phase: 0 at park, 0.5 at the far end, 1 back at park.
    pub phase: f64,
    /// Sweeps per second; 0 when the arm is not moving.
    pub rate: f64,
    /// What the blades meet, 0 wet to 1 dry.
    pub dryness: f64,
    /// The arm is sweeping.
    pub running: bool,
    /// The arm stopped mid-sweep with the engine.
    pub stalled: bool,
    /// The switch sends the arm straight into another sweep at park.
    pub continues: bool,
    /// How many intermittent sweeps have started, wrapping; each new one is
    /// a relay click.
    pub relays: u32,
    /// How many of those started in this frame, so a synth that hears its
    /// first drive still clicks for them.
    pub fresh_relays: u32,
}

impl WiperDrive {
    /// The drive for an arm at this switch position, after a step that
    /// crossed `edges`; `relays` counts every intermittent start so far,
    /// this step's included.
    pub fn new(arm: WiperArm, wipers: Wipers, dryness: f64, edges: ArmEdges, relays: u32) -> Self {
        let running = arm.is_sweeping();
        Self {
            phase: arm.phase(),
            rate: if running { sweep_rate(wipers) } else { 0.0 },
            dryness: dryness.clamp(0.0, 1.0),
            running,
            stalled: matches!(arm, WiperArm::Stalled { .. }),
            continues: matches!(wipers, Wipers::Low | Wipers::High),
            relays,
            fresh_relays: edges.relays,
        }
    }
}

/// Which parts of the wipers sound (for weighing them in tests).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Parts {
    pub rub: bool,
    pub motor: bool,
    pub knocks: bool,
    pub squeak: bool,
}

impl Parts {
    pub const ALL: Parts = Parts {
        rub: true,
        motor: true,
        knocks: true,
        squeak: true,
    };
}

/// One blade's sound: its rub filter, flutter, stickiness and squeal.
struct Blade {
    rng: Rng,
    rub: Biquad,
    flutter_phase: f32,
    stick: Drift,
    squeal_phase: f32,
    squeal_env: f32,
    gain: f32,
    /// Pan at park, and at the far end of travel.
    pan_park: f32,
    pan_far: f32,
}

impl Blade {
    fn new(seed: u64, gain: f32, pan_park: f32, pan_far: f32, sr: f32) -> Self {
        Self {
            rng: Rng::new(seed),
            rub: Biquad::band_pass(RUB_WET_HZ, RUB_WET_Q, sr),
            flutter_phase: 0.0,
            stick: Drift::new(
                seed ^ 0x5717,
                STICK_LO,
                STICK_HI,
                STICK_HOLD_S,
                STICK_TAU_S,
                sr,
            ),
            squeal_phase: 0.0,
            squeal_env: 0.0,
            gain,
            pan_park,
            pan_far,
        }
    }
}

/// The live wiper generator. Build it on the game thread, then hand it to
/// the audio thread, which alone calls [`render`](Self::render).
pub struct WiperSynth {
    sr: f32,
    rng: Rng,
    drive: Option<WiperDrive>,
    /// Samples rendered since the last [`set`](Self::set).
    since_set: u32,
    /// The drive went stale and must resync on the next one.
    resync: bool,
    /// The synth's own phase, and whether its arm is moving.
    phase: f32,
    moving: bool,
    /// The synth parked on its own ahead of the arm: wait for the arm to
    /// start a new sweep rather than replay the end of this one.
    await_new_sweep: bool,
    /// The rate it last moved at, for finishing a sweep after the arm parks.
    last_rate: f32,
    relays_heard: Option<u32>,
    knocks_struck: u32,
    dryness: f32,
    live_gain: f32,
    motor_env: f32,
    motor_phase: f32,
    /// The short cab echo, when it is on (off in the game for now).
    cab: Option<CabEcho>,
    gear_phase: f32,
    blades: [Blade; 2],
    knocks: ResonatorBank,
    knock_strike: StrikeBurst,
    relay: ResonatorBank,
    relay_strike: StrikeBurst,
    retune_in: u32,
    /// Which parts sound: rub, motor, knocks and relay, squeak. All on in
    /// the game; a test turns parts off to weigh the others.
    pub(crate) parts: Parts,
    // Per-sample coefficients, worked out once.
    motor_coef: f32,
    squeal_coef: f32,
    dry_coef: f32,
}

impl WiperSynth {
    pub fn new(sample_rate: u32, seed: u64) -> Self {
        let sr = sample_rate.max(8_000) as f32;
        let ease = |s: f32| 1.0 - (-1.0 / (s * sr)).exp();
        Self {
            sr,
            rng: Rng::new(seed),
            drive: None,
            since_set: 0,
            resync: false,
            phase: 0.0,
            moving: false,
            await_new_sweep: false,
            last_rate: 0.0,
            relays_heard: None,
            knocks_struck: 0,
            dryness: 0.0,
            live_gain: 0.0,
            motor_env: 0.0,
            motor_phase: 0.0,
            cab: None,
            gear_phase: 0.0,
            blades: [
                Blade::new(
                    seed.wrapping_add(11),
                    1.0,
                    -BLADE_PAN_EDGE,
                    -BLADE_PAN_INNER,
                    sr,
                ),
                Blade::new(
                    seed.wrapping_add(23),
                    FAR_BLADE_GAIN,
                    BLADE_PAN_INNER,
                    BLADE_PAN_EDGE,
                    sr,
                ),
            ],
            knocks: ResonatorBank::new(&KNOCK_MODES, sr),
            knock_strike: StrikeBurst::default(),
            relay: ResonatorBank::new(&[RELAY_MODE], sr),
            relay_strike: StrikeBurst::default(),
            retune_in: 0,
            parts: Parts::ALL,
            motor_coef: ease(MOTOR_FADE_S),
            squeal_coef: ease(SQUEAK_FADE_S),
            dry_coef: ease(DRYNESS_EASE_S),
        }
    }

    /// Knocks struck so far, turns and parks together.
    /// Plays the wipers through a short cab echo, or dry.
    pub fn set_cab(&mut self, on: bool) {
        self.cab = on.then(|| CabEcho::new(self.sr));
    }

    pub fn knocks_struck(&self) -> u32 {
        self.knocks_struck
    }

    pub fn sample_rate(&self) -> u32 {
        self.sr as u32
    }

    /// Take this frame's drive.
    pub fn set(&mut self, drive: WiperDrive) {
        if self.drive.is_none() {
            self.dryness = drive.dryness as f32;
        }
        let heard = self
            .relays_heard
            .unwrap_or_else(|| drive.relays.wrapping_sub(drive.fresh_relays));
        if heard != drive.relays {
            self.relay_strike
                .trigger(RELAY_STRIKE, RELAY_LEN_S, self.sr);
        }
        self.relays_heard = Some(drive.relays);
        if self.since_set as f32 >= STALE_AFTER_S * self.sr {
            self.resync = true;
        }
        self.drive = Some(drive);
        self.since_set = 0;
    }

    /// Whether anything is sounding or about to: the feed may stop once this
    /// has been false for a moment.
    pub fn audible(&self) -> bool {
        self.live_gain > 1e-4
            && (self.moving
                || self.motor_env > 1e-4
                || self.knock_strike.active()
                || self.relay_strike.active())
    }

    /// Fill `out` with stereo frames at [`sample_rate`](Self::sample_rate).
    pub fn render(&mut self, out: &mut [[f32; 2]]) {
        for frame in out.iter_mut() {
            *frame = self.next_frame();
        }
    }

    fn stale_gain(&self) -> f32 {
        let t = self.since_set as f32 / self.sr;
        if self.drive.is_none() || t >= STALE_AFTER_S + STALE_FADE_S {
            0.0
        } else if t <= STALE_AFTER_S {
            1.0
        } else {
            1.0 - (t - STALE_AFTER_S) / STALE_FADE_S
        }
    }

    fn next_frame(&mut self) -> [f32; 2] {
        self.live_gain = self.stale_gain();
        let Some(drive) = self.drive else {
            return [0.0, 0.0];
        };
        if self.live_gain <= 0.0 {
            // Stale: hold the place, ring nothing, and wait for a frame.
            self.since_set = self.since_set.saturating_add(1);
            return [0.0, 0.0];
        }
        let dt = 1.0 / self.sr;
        let elapsed = self.since_set as f32 * dt;
        self.since_set = self.since_set.saturating_add(1);
        self.dryness += (drive.dryness as f32 - self.dryness) * self.dry_coef;

        let rate = self.advance(&drive, elapsed, dt);

        // How fast the blades cross the glass: |sin| of the sweep, scaled
        // so low speed mid-stroke is 1.
        let low_rate = 1.0 / WIPER_LOW_SWEEP_S as f32;
        let stroke = (TAU * self.phase).sin().abs();
        let speed = if self.moving {
            stroke * rate / low_rate
        } else {
            0.0
        };
        let reach = 0.5 - 0.5 * (TAU * self.phase).cos();

        let retune = self.retune_in == 0;
        self.retune_in = if retune {
            RETUNE_EVERY
        } else {
            self.retune_in - 1
        };

        let (mut left, mut right) = (0.0f32, 0.0f32);
        let (mut knock_l, mut knock_r) = (0.0f32, 0.0f32);
        let dry = self.dryness;
        let threshold = SQUEAK_WET_THRESHOLD + (SQUEAK_DRY_THRESHOLD - SQUEAK_WET_THRESHOLD) * dry;
        for blade in &mut self.blades {
            if retune {
                let hz = RUB_WET_HZ + (RUB_DRY_HZ - RUB_WET_HZ) * dry;
                let q = RUB_WET_Q + (RUB_DRY_Q - RUB_WET_Q) * dry;
                blade
                    .rub
                    .set_band_pass(hz * (0.9 + 0.2 * speed.min(1.5)), q, self.sr);
            }
            let noise = blade.rng.bipolar();
            let rub = blade.rub.process(noise);
            blade.flutter_phase =
                (blade.flutter_phase + (FLUTTER_HZ + FLUTTER_SPEED_HZ * speed) * dt).fract();
            let flutter =
                1.0 - dry * FLUTTER_DEPTH * (0.5 + 0.5 * (TAU * blade.flutter_phase).sin());
            let rub_gain = RUB_WET_GAIN + (RUB_DRY_GAIN - RUB_WET_GAIN) * dry;
            let rub = rub * rub_gain * speed.powf(0.8) * flutter;

            let stick = blade.stick.tick();
            let over = ((stick - threshold) / SQUEAK_RAMP).clamp(0.0, 1.0);
            let want = if speed > 0.25 { over } else { 0.0 };
            blade.squeal_env += (want - blade.squeal_env) * self.squeal_coef;
            let span = (1.0 - threshold).max(1e-3);
            let pitch = SQUEAK_LO_HZ
                + (SQUEAK_HI_HZ - SQUEAK_LO_HZ) * ((stick - threshold) / span).clamp(0.0, 1.0);
            blade.squeal_phase = (blade.squeal_phase + pitch * dt).fract();
            let squeal = blade.squeal_env
                * SQUEAK_GAIN
                * ((TAU * blade.squeal_phase).sin() + 0.3 * (2.0 * TAU * blade.squeal_phase).sin())
                * flutter;

            let pan = blade.pan_park + (blade.pan_far - blade.pan_park) * reach;
            let (gl, gr) = pan_gains(pan);
            knock_l += 0.5 * gl;
            knock_r += 0.5 * gr;
            let rub = if self.parts.rub { rub } else { 0.0 };
            let squeal = if self.parts.squeak { squeal } else { 0.0 };
            let s = (rub + squeal) * blade.gain;
            left += s * gl;
            right += s * gr;
        }

        // The motor hums while the arm moves.
        let motor_on = if self.moving && rate > 0.0 { 1.0 } else { 0.0 };
        self.motor_env += (motor_on - self.motor_env) * self.motor_coef;
        if self.motor_env > 1e-5 {
            let speed_ratio = rate.max(low_rate) / low_rate;
            let hz = MOTOR_HZ * speed_ratio;
            self.motor_phase = (self.motor_phase + hz * dt).fract();
            self.gear_phase = (self.gear_phase + GEAR_RATIO * hz * dt).fract();
            let p = TAU * self.motor_phase;
            let g = TAU * self.gear_phase;
            let hum = p.sin()
                + MOTOR_SECOND * (2.0 * p).sin()
                + GEAR_GAIN * (g.sin() + GEAR_SECOND * (2.0 * g).sin());
            // The load on the motor follows the blades' speed across the glass.
            let high_ratio = (WIPER_LOW_SWEEP_S / WIPER_HIGH_SWEEP_S) as f32;
            let k = ((speed_ratio - 1.0) / (high_ratio - 1.0)).clamp(0.0, 1.0);
            let end = MOTOR_END_LOW + (MOTOR_END_HIGH - MOTOR_END_LOW) * k;
            let swell = end + (1.0 - end) * stroke;
            let on = if self.parts.motor { 1.0 } else { 0.0 };
            let m = hum * MOTOR_GAIN * swell * self.motor_env * on;
            let (gl, gr) = pan_gains(MOTOR_PAN);
            left += m * gl;
            right += m * gr;
        }

        // Knocks and the relay ring on after the strike.
        let on = if self.parts.knocks { 1.0 } else { 0.0 };
        let k = self.knocks.process(self.knock_strike.next(&mut self.rng)) * KNOCK_GAIN * on;
        let r = self.relay.process(self.relay_strike.next(&mut self.rng)) * RELAY_GAIN * on;
        let (rl, rr) = pan_gains(RELAY_PAN);
        left += k * knock_l + r * rl;
        right += k * knock_r + r * rr;

        let g = MASTER_GAIN * self.live_gain;
        let [left, right] = match &mut self.cab {
            Some(cab) => cab.process([left * g, right * g]),
            None => [left * g, right * g],
        };
        [soft_clip(left), soft_clip(right)]
    }

    /// Move the synth's own arm one sample and strike the knocks it
    /// crosses; returns the rate it moved at.
    fn advance(&mut self, drive: &WiperDrive, elapsed: f32, dt: f32) -> f32 {
        let published = drive.phase as f32;
        let rate_pub = drive.rate as f32;
        if self.resync && drive.running {
            let est = published + rate_pub * elapsed;
            if !self.moving || wrap_half(est - self.phase).abs() > RESYNC_SNAP {
                self.phase = est.min(0.999);
            }
            self.moving = true;
        }
        self.resync = false;

        if self.await_new_sweep && (!drive.running || published < 0.5) {
            self.await_new_sweep = false;
        }
        if !self.moving {
            if drive.running && !self.await_new_sweep {
                self.moving = true;
                self.phase = published;
            } else {
                return 0.0;
            }
        }

        let rate = if drive.running {
            let mut est = published + rate_pub * elapsed;
            if !drive.continues {
                est = est.min(1.0);
            }
            let err = wrap_half(est - self.phase);
            let lean = (err * PHASE_PULL).clamp(-PHASE_PULL_MAX, PHASE_PULL_MAX);
            self.last_rate = rate_pub;
            rate_pub * (1.0 + lean)
        } else if drive.stalled {
            0.0
        } else if self.phase < 0.1 {
            // The arm parked before this sweep had really begun: drop it.
            self.moving = false;
            self.phase = 0.0;
            return 0.0;
        } else {
            // The arm has parked; finish this sweep at the last speed.
            self.last_rate.max(1.0 / WIPER_LOW_SWEEP_S as f32)
        };

        let before = self.phase;
        let mut after = before + rate * dt;
        if before < 0.5 && after >= 0.5 {
            self.knock_strike.trigger(TURN_KNOCK, KNOCK_LEN_S, self.sr);
            self.knocks_struck += 1;
        }
        if after >= 1.0 {
            self.knock_strike.trigger(PARK_KNOCK, KNOCK_LEN_S, self.sr);
            self.knocks_struck += 1;
            if drive.running && drive.continues {
                after -= 1.0;
            } else {
                after = 0.0;
                self.moving = false;
                self.await_new_sweep = drive.running;
            }
        }
        self.phase = after;
        rate
    }
}

/// `x` wrapped into `-0.5..0.5`: the short way round a sweep.
fn wrap_half(x: f32) -> f32 {
    x - x.round()
}

#[cfg(test)]
#[path = "wiper_synth_tests.rs"]
mod tests;
