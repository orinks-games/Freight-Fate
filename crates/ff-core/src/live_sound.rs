//! Small building blocks for sound computed while it plays.
//!
//! The live wipers ([`crate::wiper_synth`]) are built from these, and rain
//! as single drops is meant to reuse them: a [`ResonatorBank`] that rings
//! when struck, a [`StrikeBurst`] that strikes it, and a [`Drift`], a slowly
//! wandering random value. Everything is plain arithmetic on `f32` with its
//! own seeded noise, so the same seed and the same calls give the same
//! samples on every machine, and nothing allocates once built.

use std::f32::consts::{PI, TAU};

/// A small deterministic noise source (xorshift64*).
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        // A zero state would stay zero forever.
        Self((seed ^ 0x9e37_79b9_7f4a_7c15) | 1)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    /// Uniform in `0.0..1.0`.
    pub fn unit(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Uniform in `-1.0..1.0`: white noise.
    pub fn bipolar(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
}

/// A second-order filter (the audio cookbook's forms), transposed direct
/// form II.
#[derive(Clone, Copy, Debug, Default)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    /// A band-pass with 0 dB at `freq_hz` and bandwidth set by `q`.
    pub fn band_pass(freq_hz: f32, q: f32, sample_rate: f32) -> Self {
        let mut f = Self::default();
        f.set_band_pass(freq_hz, q, sample_rate);
        f
    }

    /// Retune as a band-pass, keeping the filter's memory so a sweep in
    /// frequency does not click.
    pub fn set_band_pass(&mut self, freq_hz: f32, q: f32, sample_rate: f32) {
        let nyquist = sample_rate * 0.5;
        let w = 2.0 * PI * freq_hz.clamp(10.0, nyquist * 0.95) / sample_rate;
        let alpha = w.sin() / (2.0 * q.max(0.05));
        let a0 = 1.0 + alpha;
        self.b0 = alpha / a0;
        self.b1 = 0.0;
        self.b2 = -alpha / a0;
        self.a1 = -2.0 * w.cos() / a0;
        self.a2 = (1.0 - alpha) / a0;
    }

    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }

    /// Forget the memory: the filter is silent until fed again.
    pub fn clear(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}

/// One ringing mode of a struck part: its pitch, how long it rings, how loud.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mode {
    pub freq_hz: f32,
    /// Seconds for the ring to fall to about a third (`1/e`).
    pub decay_s: f32,
    pub gain: f32,
}

/// Most modes a bank holds; a fixed array, so the bank never allocates.
pub const MAX_MODES: usize = 6;

/// A few tuned resonators side by side: strike it and it rings like a part.
#[derive(Clone, Debug)]
pub struct ResonatorBank {
    filters: [Biquad; MAX_MODES],
    gains: [f32; MAX_MODES],
    len: usize,
}

impl ResonatorBank {
    /// One resonator per mode (the first [`MAX_MODES`] of them). A band-pass
    /// rings for about `decay_s` when its Q is `pi * f * decay`.
    pub fn new(modes: &[Mode], sample_rate: f32) -> Self {
        let mut filters = [Biquad::default(); MAX_MODES];
        let mut gains = [0.0; MAX_MODES];
        let len = modes.len().min(MAX_MODES);
        for (i, m) in modes.iter().take(len).enumerate() {
            let q = PI * m.freq_hz * m.decay_s;
            filters[i] = Biquad::band_pass(m.freq_hz, q, sample_rate);
            // A narrow band-pass passes little of a broad strike; scale by
            // the square root of Q so a long ring is not also a quiet one.
            gains[i] = m.gain * q.sqrt();
        }
        Self {
            filters,
            gains,
            len,
        }
    }

    pub fn process(&mut self, x: f32) -> f32 {
        let mut y = 0.0;
        for i in 0..self.len {
            y += self.gains[i] * self.filters[i].process(x);
        }
        y
    }

    pub fn clear(&mut self) {
        for f in &mut self.filters {
            f.clear();
        }
    }
}

/// A few milliseconds of noise with a falling edge: what strikes a bank.
#[derive(Clone, Copy, Debug, Default)]
pub struct StrikeBurst {
    left: u32,
    len: u32,
    amp: f32,
}

impl StrikeBurst {
    /// Strike now at `amp` for `len_s`. A strike over one still sounding
    /// keeps the louder of the two.
    pub fn trigger(&mut self, amp: f32, len_s: f32, sample_rate: f32) {
        let len = ((len_s * sample_rate) as u32).max(1);
        let now = self.amp * self.envelope();
        if amp >= now {
            self.left = len;
            self.len = len;
            self.amp = amp;
        }
    }

    fn envelope(&self) -> f32 {
        if self.left == 0 {
            return 0.0;
        }
        let k = self.left as f32 / self.len as f32;
        k * k
    }

    pub fn active(&self) -> bool {
        self.left > 0
    }

    /// The next sample of the burst, from `rng`'s noise.
    pub fn next(&mut self, rng: &mut Rng) -> f32 {
        if self.left == 0 {
            return 0.0;
        }
        let y = self.amp * self.envelope() * rng.bipolar();
        self.left -= 1;
        y
    }
}

/// A slowly wandering random value between `lo` and `hi`: every so often a
/// new random goal, approached smoothly.
#[derive(Clone, Debug)]
pub struct Drift {
    rng: Rng,
    value: f32,
    goal: f32,
    lo: f32,
    hi: f32,
    hold: u32,
    left: u32,
    coef: f32,
}

impl Drift {
    /// Wander within `lo..hi`, picking a new goal about every `hold_s` and
    /// easing toward it with time constant `tau_s`.
    pub fn new(seed: u64, lo: f32, hi: f32, hold_s: f32, tau_s: f32, sample_rate: f32) -> Self {
        let mut rng = Rng::new(seed);
        let start = lo + (hi - lo) * rng.unit();
        Self {
            rng,
            value: start,
            goal: start,
            lo,
            hi,
            hold: ((hold_s * sample_rate) as u32).max(1),
            left: 0,
            coef: 1.0 - (-1.0 / (tau_s.max(1e-4) * sample_rate)).exp(),
        }
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn tick(&mut self) -> f32 {
        if self.left == 0 {
            self.goal = self.lo + (self.hi - self.lo) * self.rng.unit();
            // Half to one and a half holds, so the goals do not tick.
            self.left = (self.hold as f32 * (0.5 + self.rng.unit())) as u32 + 1;
        }
        self.left -= 1;
        self.value += (self.goal - self.value) * self.coef;
        self.value
    }
}

/// Equal-power stereo gains for `pan` from -1 (left) to 1 (right).
pub fn pan_gains(pan: f32) -> (f32, f32) {
    let angle = (pan.clamp(-1.0, 1.0) + 1.0) * PI * 0.25;
    (angle.cos(), angle.sin())
}

/// Leaves a sample alone below 0.8 and bends anything louder smoothly
/// toward 0.98, so the output never reaches full scale.
pub fn soft_clip(x: f32) -> f32 {
    const KNEE: f32 = 0.8;
    const CEILING: f32 = 0.98;
    let a = x.abs();
    if a <= KNEE {
        x
    } else {
        let over = (a - KNEE) / (CEILING - KNEE);
        x.signum() * (KNEE + (CEILING - KNEE) * over.tanh())
    }
}

/// One early reflection: its delay, its level, and how dull it is (a
/// one-pole low-pass coefficient; higher is duller).
#[derive(Clone, Copy, Debug)]
struct Reflection {
    delay_s: f32,
    gain: f32,
    cutoff_hz: f32,
}

/// ASSUMED: a truck cab's first reflections off the glass, the roof and
/// the doors, all inside about 15 ms. Each is quieter and duller than the
/// last, and they land at different times on the left and the right.
const CAB_REFLECTIONS: [[Reflection; 5]; 2] = [
    [
        Reflection {
            delay_s: 0.0023,
            gain: 0.42,
            cutoff_hz: 7_000.0,
        },
        Reflection {
            delay_s: 0.0049,
            gain: 0.31,
            cutoff_hz: 5_000.0,
        },
        Reflection {
            delay_s: 0.0081,
            gain: 0.23,
            cutoff_hz: 3_600.0,
        },
        Reflection {
            delay_s: 0.0117,
            gain: 0.16,
            cutoff_hz: 2_600.0,
        },
        Reflection {
            delay_s: 0.0146,
            gain: 0.11,
            cutoff_hz: 1_900.0,
        },
    ],
    [
        Reflection {
            delay_s: 0.0031,
            gain: 0.40,
            cutoff_hz: 6_500.0,
        },
        Reflection {
            delay_s: 0.0062,
            gain: 0.29,
            cutoff_hz: 4_600.0,
        },
        Reflection {
            delay_s: 0.0094,
            gain: 0.21,
            cutoff_hz: 3_300.0,
        },
        Reflection {
            delay_s: 0.0128,
            gain: 0.15,
            cutoff_hz: 2_400.0,
        },
        Reflection {
            delay_s: 0.0149,
            gain: 0.10,
            cutoff_hz: 1_800.0,
        },
    ],
];
/// ASSUMED: how much of the other side reaches each side's reflections.
const CAB_CROSS: f32 = 0.35;

/// A short cab echo: a handful of early reflections and no tail. It adds to
/// the dry sound rather than replacing it.
#[derive(Clone, Debug)]
pub struct CabEcho {
    history: Vec<[f32; 2]>,
    at: usize,
    delays: [[usize; 5]; 2],
    gains: [[f32; 5]; 2],
    coefs: [[f32; 5]; 2],
    lows: [[f32; 5]; 2],
}

impl CabEcho {
    pub fn new(sample_rate: f32) -> Self {
        let mut delays = [[0; 5]; 2];
        let mut gains = [[0.0; 5]; 2];
        let mut coefs = [[0.0; 5]; 2];
        for (side, refs) in CAB_REFLECTIONS.iter().enumerate() {
            for (i, r) in refs.iter().enumerate() {
                delays[side][i] = ((r.delay_s * sample_rate) as usize).max(1);
                gains[side][i] = r.gain;
                coefs[side][i] = 1.0 - (-TAU * r.cutoff_hz / sample_rate).exp();
            }
        }
        let longest = delays.iter().flatten().copied().max().unwrap_or(1);
        Self {
            history: vec![[0.0; 2]; longest + 1],
            at: 0,
            delays,
            gains,
            coefs,
            lows: [[0.0; 5]; 2],
        }
    }

    /// The frame with its reflections added.
    pub fn process(&mut self, frame: [f32; 2]) -> [f32; 2] {
        let len = self.history.len();
        self.history[self.at] = frame;
        let mut out = frame;
        for side in 0..2 {
            for i in 0..5 {
                let [l, r] = self.history[(self.at + len - self.delays[side][i]) % len];
                let (own, other) = if side == 0 { (l, r) } else { (r, l) };
                let x = (own + CAB_CROSS * other) / (1.0 + CAB_CROSS);
                let low = &mut self.lows[side][i];
                *low += (x - *low) * self.coefs[side][i];
                out[side] += *low * self.gains[side][i];
            }
        }
        self.at = (self.at + 1) % len;
        out
    }

    pub fn clear(&mut self) {
        self.history.fill([0.0; 2]);
        self.lows = [[0.0; 5]; 2];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    #[test]
    fn noise_is_repeatable_and_in_range() {
        let mut a = Rng::new(7);
        let mut b = Rng::new(7);
        for _ in 0..10_000 {
            let x = a.bipolar();
            assert_eq!(x, b.bipolar());
            assert!((-1.0..1.0).contains(&x));
        }
    }

    #[test]
    fn a_struck_bank_rings_then_dies_away() {
        let mut bank = ResonatorBank::new(
            &[Mode {
                freq_hz: 440.0,
                decay_s: 0.05,
                gain: 1.0,
            }],
            SR,
        );
        let mut burst = StrikeBurst::default();
        let mut rng = Rng::new(1);
        burst.trigger(1.0, 0.003, SR);
        let out: Vec<f32> = (0..(SR as usize / 2))
            .map(|_| bank.process(burst.next(&mut rng)))
            .collect();
        let peak = |a: usize, b: usize| out[a..b].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        let early = peak(0, 2_400);
        let late = peak(19_200, 24_000);
        assert!(early > 0.01, "rings: {early}");
        assert!(late < early * 0.01, "dies: {late} vs {early}");
    }

    #[test]
    fn the_cab_echo_rings_briefly_and_stops() {
        let mut cab = CabEcho::new(SR);
        let mut out = vec![cab.process([1.0, 0.0])];
        out.extend((0..2_400).map(|_| cab.process([0.0, 0.0])));
        assert_eq!(out[0], [1.0, 0.0]);
        let after = |a: usize, b: usize, side: usize| {
            out[a..b].iter().fold(0.0f32, |m, f| m.max(f[side].abs()))
        };
        // Reflections within 15 ms, on both sides, each under the click.
        assert!(after(1, 720, 0) > 0.05 && after(1, 720, 0) < 1.0);
        assert!(after(1, 720, 1) > 0.01);
        // No tail past 20 ms.
        assert!(after(960, 2_400, 0) < 1e-3 && after(960, 2_400, 1) < 1e-3);
    }

    #[test]
    fn drift_wanders_inside_its_range() {
        let mut d = Drift::new(3, 0.2, 0.8, 0.5, 0.2, SR);
        let mut lo = 1.0f32;
        let mut hi = 0.0f32;
        for _ in 0..(SR as usize * 10) {
            let v = d.tick();
            lo = lo.min(v);
            hi = hi.max(v);
        }
        assert!(lo >= 0.2 && hi <= 0.8);
        assert!(hi - lo > 0.2, "it moves: {lo}..{hi}");
    }

    #[test]
    fn soft_clip_never_reaches_full_scale() {
        for x in [0.5f32, 0.8, 0.9, 1.5, 10.0, -10.0] {
            let y = soft_clip(x);
            assert!(y.abs() < 0.99, "{x} -> {y}");
        }
        assert_eq!(soft_clip(0.5), 0.5);
    }

    #[test]
    fn equal_power_pan() {
        let (l, r) = pan_gains(0.0);
        assert!((l - r).abs() < 1e-6);
        assert!((l * l + r * r - 1.0).abs() < 1e-5);
        let (l, r) = pan_gains(-1.0);
        assert!(l > 0.99 && r < 1e-6);
    }
}
