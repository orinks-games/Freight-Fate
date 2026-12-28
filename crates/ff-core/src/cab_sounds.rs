//! The cab's own sounds: the window motor, the wind through the open window,
//! the blower, and the air-conditioning compressor clutch.
//!
//! Synthesized the way the lane guide tone is: pure arithmetic, identical
//! bytes from the same build, nothing to add to LFS. They are placeholders
//! the owner's ear can replace with recordings under the same keys; until
//! then they keep the controls audible. Keyed under "cab/" rather than
//! "vehicle/" because the asset-scan test walks the shipped folders for a
//! file on disk, and a synthesized cue has none.
//!
//! The two loops are seamless by construction: the noise is filtered as a
//! circle (the filters run over the buffer once to settle, then again for
//! the samples kept), so the last sample runs into the first with no step,
//! and the blower's hum holds a whole number of cycles.

use std::f64::consts::PI;

use crate::assets_pack::register_generated_sound;
use crate::cab_filter::wav::write_wav_pcm16;

pub const WINDOW_MOTOR_KEY: &str = "cab/window_motor";
pub const WIND_RUSH_KEY: &str = "cab/wind";
pub const FAN_KEY: &str = "cab/fan";
pub const AC_CLUTCH_KEY: &str = "cab/ac_clutch";
pub const WIPER_SWIPE_KEY: &str = "cab/wiper_swipe";
pub const WIPER_SQUEAK_KEY: &str = "cab/wiper_squeak";
pub const RAIN_GLASS_LIGHT_KEY: &str = "cab/rain_glass_light";
pub const RAIN_GLASS_MEDIUM_KEY: &str = "cab/rain_glass_medium";
pub const RAIN_GLASS_HEAVY_KEY: &str = "cab/rain_glass_heavy";
pub const FROST_CUE_KEY: &str = "cab/frost_cue";
pub const FOG_CUE_KEY: &str = "cab/fog_cue";
pub const GLASS_CLEAR_KEY: &str = "cab/glass_clear";
pub const SPLITTER_CLICK_KEY: &str = "cab/splitter_click";
pub const SWITCH_ROCKER_KEY: &str = "cab/switch_rocker";
pub const SWITCH_DETENT_KEY: &str = "cab/switch_detent";
pub const SWITCH_CRUISE_KEY: &str = "cab/switch_cruise";
pub const SWITCH_RADIO_KEY: &str = "cab/switch_radio";

const RATE: u32 = 44100;

/// A small deterministic noise source (xorshift64*), so the bytes never
/// change between builds.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let v = self.0.wrapping_mul(0x2545_f491_4f6c_dd1d);
        (v >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }
}

fn one_pole(cutoff_hz: f64) -> f64 {
    1.0 - (-2.0 * PI * cutoff_hz / RATE as f64).exp()
}

/// Band-limited deterministic noise around `low_hz..high_hz`; `passes = 2`
/// settles the filter around the boundary so loops wrap seamlessly.
fn band_noise(frames: usize, seed: u64, low_hz: f64, high_hz: f64, passes: usize) -> Vec<f64> {
    let mut noise = Noise(seed);
    let white: Vec<f64> = (0..frames).map(|_| noise.next()).collect();
    let (a_lo, a_hi) = (one_pole(high_hz), one_pole(low_hz));
    let (mut lp1, mut lp2, mut floor) = (0.0, 0.0, 0.0);
    let mut out = vec![0.0; frames];
    let keep_pass = passes.saturating_sub(1);
    for pass in 0..passes {
        for (i, x) in white.iter().enumerate() {
            lp1 += a_lo * (x - lp1);
            lp2 += a_lo * (lp1 - lp2);
            floor += a_hi * (lp2 - floor);
            if pass == keep_pass {
                out[i] = lp2 - floor;
            }
        }
    }
    out
}

/// Band-limited noise around `low_hz..high_hz`, filtered as a circle so
/// the buffer loops with no seam.
fn looped_noise(frames: usize, seed: u64, low_hz: f64, high_hz: f64) -> Vec<f64> {
    band_noise(frames, seed, low_hz, high_hz, 2)
}

/// Scale to an RMS level in dBFS and write a centred stereo WAV.
fn to_wav(mono: &[f64], rms_dbfs: f64) -> Vec<u8> {
    let rms = (mono.iter().map(|x| x * x).sum::<f64>() / mono.len().max(1) as f64).sqrt();
    let target = 10f64.powf(rms_dbfs / 20.0) * 32767.0;
    let gain = if rms > 0.0 { target / rms } else { 0.0 };
    let mut samples = Vec::with_capacity(mono.len() * 2);
    for x in mono {
        let v = (x * gain).round().clamp(-32768.0, 32767.0) as i16;
        samples.push(v);
        samples.push(v);
    }
    write_wav_pcm16(RATE, 2, &samples)
}

/// Air rushing past an open window: a broad, low roar. Three seconds, so
/// the loop is not itself a rhythm.
pub fn wind_rush_wav() -> Vec<u8> {
    let frames = RATE as usize * 3;
    let roar = looped_noise(frames, 0x5eed_0001, 60.0, 900.0);
    let hiss = looped_noise(frames, 0x5eed_0002, 1500.0, 4000.0);
    let mono: Vec<f64> = roar.iter().zip(&hiss).map(|(r, h)| r + 0.15 * h).collect();
    to_wav(&mono, -22.0)
}

/// The blower: soft mid-band air with a faint motor hum at 110 Hz. Two
/// seconds holds exactly 220 cycles of the hum.
pub fn fan_wav() -> Vec<u8> {
    let frames = RATE as usize * 2;
    let air = looped_noise(frames, 0x5eed_0003, 200.0, 2200.0);
    let cycles = 220.0;
    let mono: Vec<f64> = air
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let t = i as f64 / frames as f64;
            a + 0.02 * (2.0 * PI * cycles * t).sin() + 0.01 * (4.0 * PI * cycles * t).sin()
        })
        .collect();
    to_wav(&mono, -24.0)
}

/// The window motor: a smooth DC-motor commutator hum with glass-channel
/// friction during travel, ending in a soft rubber-seal stop.
pub fn window_motor_wav() -> Vec<u8> {
    let run = (crate::sim::cab::GLASS_TRAVEL_S * RATE as f64) as usize;
    let stop = RATE as usize / 8;
    let slide = band_noise(run, 0x5eed_0004, 350.0, 1800.0, 1);
    let seat_noise = band_noise(stop, 0x5eed_0006, 20.0, 320.0, 1);
    let mut mono = Vec::with_capacity(run + stop);
    let mut phase = 0.0;
    for (i, &slide_sample) in slide.iter().enumerate() {
        let t = i as f64 / RATE as f64;
        let fade_in = (t / 0.06).min(1.0);
        let fade_out = ((run - i) as f64 / (0.09 * RATE as f64)).min(1.0);
        // The motor slows slightly as the glass loads it near the end.
        let hz = 215.0 - 18.0 * t / crate::sim::cab::GLASS_TRAVEL_S;
        phase += 2.0 * PI * hz / RATE as f64;
        let motor = (0.45 * phase.sin() + 0.22 * (2.0 * phase).sin() + 0.14 * (4.5 * phase).sin())
            * (0.92 + 0.08 * (2.0 * PI * 7.5 * t).sin());
        mono.push((motor + 1.5 * slide_sample) * fade_in * fade_out);
    }
    for (i, &thump_noise) in seat_noise.iter().enumerate() {
        let t = i as f64 / RATE as f64;
        let thump = 0.75 * (2.0 * PI * 72.0 * t).sin() * (-t / 0.022).exp();
        mono.push(thump + 1.6 * thump_noise * (-t / 0.018).exp());
    }
    to_wav(&mono, -24.0)
}

/// The compressor clutch engaging: a crisp damped electromagnetic clack.
pub fn ac_clutch_wav() -> Vec<u8> {
    let frames = RATE as usize / 12;
    let impulse = band_noise(frames, 0x5eed_0005, 80.0, 2800.0, 1);
    let mono: Vec<f64> = impulse
        .iter()
        .enumerate()
        .map(|(i, &noise_sample)| {
            let t = i as f64 / RATE as f64;
            let attack = (t / 0.001).min(1.0);
            let click = 1.4 * noise_sample * (-t / 0.005).exp();
            let clack = 0.5 * (2.0 * PI * 135.0 * t).sin() * (-t / 0.018).exp()
                + 0.7 * (2.0 * PI * 360.0 * t).sin() * (-t / 0.009).exp()
                + 0.4 * (2.0 * PI * 820.0 * t).sin() * (-t / 0.007).exp();
            (click + clack) * attack
        })
        .collect();
    to_wav(&mono, -24.0)
}

/// A single wet wiper swipe across glass: soft rubber friction sweep bookended
/// by subtle end-of-travel thunks.
pub fn wiper_swipe_wav() -> Vec<u8> {
    let dur_s = 0.48;
    let frames = (dur_s * RATE as f64) as usize;
    let sweep = band_noise(frames, 0x5eed_0101, 220.0, 2400.0, 1);
    let thunk = band_noise(frames, 0x5eed_0102, 45.0, 260.0, 1);
    let mono: Vec<f64> = (0..frames)
        .map(|i| {
            let t = i as f64 / RATE as f64;
            let u = (t / dur_s).clamp(0.0, 1.0);
            let arc = (PI * u).sin().powf(0.85);
            let edge_in = 0.65 * (-t / 0.016).exp();
            let tail = (dur_s - t).max(0.0);
            let edge_out = 0.55 * (-tail / 0.018).exp();
            let thump = 0.45 * (2.0 * PI * 92.0 * t).sin() * (-t / 0.022).exp()
                + 0.40 * (2.0 * PI * 84.0 * tail).sin() * (-tail / 0.024).exp();
            sweep[i] * arc + thunk[i] * (edge_in + edge_out) + thump
        })
        .collect();
    to_wav(&mono, -23.0)
}

/// Dry wiper blade chattering across dry glass: higher rubber friction plus a
/// modulated stick-slip squeak chirp.
pub fn wiper_squeak_wav() -> Vec<u8> {
    let dur_s = 0.44;
    let frames = (dur_s * RATE as f64) as usize;
    let drag = band_noise(frames, 0x5eed_0201, 400.0, 3200.0, 1);
    let mut phase = 0.0;
    let mono: Vec<f64> = (0..frames)
        .map(|i| {
            let t = i as f64 / RATE as f64;
            let u = (t / dur_s).clamp(0.0, 1.0);
            let arc = (PI * u).sin().powf(0.8);
            // Stick-slip chatter pulses along the middle of the stroke.
            let chatter = (0.55 + 0.45 * (2.0 * PI * 28.0 * t).sin()).max(0.0);
            let squeak_hz = 1950.0 + 380.0 * (PI * u).sin() + 120.0 * (2.0 * PI * 19.0 * t).sin();
            phase += 2.0 * PI * squeak_hz / RATE as f64;
            let squeak = (0.75 * phase.sin() + 0.35 * (2.0 * phase).sin())
                * chatter
                * (PI * u).sin().powi(2);
            drag[i] * arc * 0.9 + squeak * 0.65
        })
        .collect();
    to_wav(&mono, -22.5)
}

/// Seamless 3-second rain-on-windshield loop: broad glass wash plus circularly
/// wrapped deterministic droplet impacts.
fn rain_glass_wav(seed: u64, drops: usize, rms_dbfs: f64) -> Vec<u8> {
    let frames = RATE as usize * 3;
    let spray = looped_noise(frames, seed, 450.0, 4800.0);
    let thrum = looped_noise(frames, seed.wrapping_add(1), 90.0, 520.0);
    let mut mono: Vec<f64> = spray
        .iter()
        .zip(&thrum)
        .map(|(s, t)| 0.85 * s + 0.45 * t)
        .collect();
    let mut rng = Noise(seed.wrapping_add(7));
    let drop_len = RATE as usize / 20;
    for _ in 0..drops {
        let start = ((rng.next() * 0.5 + 0.5) * frames as f64) as usize % frames;
        let hz = 950.0 + (rng.next() * 0.5 + 0.5) * 1900.0;
        let amp = 0.08 + (rng.next() * 0.5 + 0.5) * 0.16;
        let decay = 0.004 + (rng.next() * 0.5 + 0.5) * 0.006;
        for k in 0..drop_len {
            let t = k as f64 / RATE as f64;
            let ping = amp * (2.0 * PI * hz * t).sin() * (-t / decay).exp();
            let idx = (start + k) % frames;
            mono[idx] += ping;
        }
    }
    to_wav(&mono, rms_dbfs)
}

pub fn rain_glass_light_wav() -> Vec<u8> {
    rain_glass_wav(0x5eed_0301, 80, -26.0)
}

pub fn rain_glass_medium_wav() -> Vec<u8> {
    rain_glass_wav(0x5eed_0303, 180, -23.5)
}

pub fn rain_glass_heavy_wav() -> Vec<u8> {
    rain_glass_wav(0x5eed_0305, 320, -21.5)
}

/// Crisp icy frost onset cue: high-band crackle plus staggered crystalline pings.
pub fn frost_cue_wav() -> Vec<u8> {
    let dur_s = 0.45;
    let frames = (dur_s * RATE as f64) as usize;
    let crackle = band_noise(frames, 0x5eed_0401, 2200.0, 6500.0, 1);
    let mut mono: Vec<f64> = (0..frames)
        .map(|i| {
            let t = i as f64 / RATE as f64;
            let env = (t / 0.025).min(1.0) * (-t / 0.19).exp();
            crackle[i] * env
        })
        .collect();
    let pings: [(f64, f64, f64); 5] = [
        (0.015, 3150.0, 0.45),
        (0.070, 3820.0, 0.55),
        (0.145, 2940.0, 0.50),
        (0.220, 4280.0, 0.40),
        (0.300, 3510.0, 0.35),
    ];
    for (start_s, hz, amp) in pings {
        let start = (start_s * RATE as f64) as usize;
        for (k, sample) in mono[start..].iter_mut().enumerate() {
            let t = k as f64 / RATE as f64;
            let ping = amp * (2.0 * PI * hz * t).sin() * (-t / 0.035).exp();
            *sample += ping;
        }
    }
    to_wav(&mono, -23.0)
}

/// Soft breathy interior fog onset cue: smooth mist swell under a gentle arch.
pub fn fog_cue_wav() -> Vec<u8> {
    let dur_s = 0.50;
    let frames = (dur_s * RATE as f64) as usize;
    let mist = band_noise(frames, 0x5eed_0501, 600.0, 2600.0, 1);
    let wash = band_noise(frames, 0x5eed_0502, 240.0, 520.0, 1);
    let mono: Vec<f64> = (0..frames)
        .map(|i| {
            let u = i as f64 / frames as f64;
            let env = (PI * u).sin().powf(1.3);
            (0.75 * mist[i] + 0.55 * wash[i]) * env
        })
        .collect();
    to_wav(&mono, -24.0)
}

/// Glass clear cue: soft defroster air sweep with a gentle rising two-note resolution.
pub fn glass_clear_wav() -> Vec<u8> {
    let dur_s = 0.40;
    let frames = (dur_s * RATE as f64) as usize;
    let sweep = band_noise(frames, 0x5eed_0601, 350.0, 1800.0, 1);
    let split = frames / 3;
    let mono: Vec<f64> = (0..frames)
        .map(|i| {
            let t = i as f64 / RATE as f64;
            let u = i as f64 / frames as f64;
            let air_env = (PI * u).sin().powf(0.9);
            let tone = if i < split {
                let env = (t / 0.012).min(1.0) * (-t / 0.08).exp();
                0.35 * (2.0 * PI * 523.25 * t).sin() * env
            } else {
                let dt = (i - split) as f64 / RATE as f64;
                let env = (dt / 0.015).min(1.0) * (-dt / 0.12).exp();
                0.42 * (2.0 * PI * 659.25 * dt).sin() * env
            };
            0.35 * sweep[i] * air_env + tone
        })
        .collect();
    to_wav(&mono, -23.5)
}

static REGISTERED: std::sync::Once = std::sync::Once::new();

type CabSoundEntry = (&'static str, fn() -> Vec<u8>);

const CAB_SOUND_ENTRIES: &[CabSoundEntry] = &[
    (WINDOW_MOTOR_KEY, window_motor_wav),
    (WIND_RUSH_KEY, wind_rush_wav),
    (FAN_KEY, fan_wav),
    (AC_CLUTCH_KEY, ac_clutch_wav),
    (WIPER_SWIPE_KEY, wiper_swipe_wav),
    (WIPER_SQUEAK_KEY, wiper_squeak_wav),
    (RAIN_GLASS_LIGHT_KEY, rain_glass_light_wav),
    (RAIN_GLASS_MEDIUM_KEY, rain_glass_medium_wav),
    (RAIN_GLASS_HEAVY_KEY, rain_glass_heavy_wav),
    (FROST_CUE_KEY, frost_cue_wav),
    (FOG_CUE_KEY, fog_cue_wav),
    (GLASS_CLEAR_KEY, glass_clear_wav),
    (SPLITTER_CLICK_KEY, splitter_click_wav),
    (SWITCH_ROCKER_KEY, switch_rocker_wav),
    (SWITCH_DETENT_KEY, switch_detent_wav),
    (SWITCH_CRUISE_KEY, switch_cruise_wav),
    (SWITCH_RADIO_KEY, switch_radio_wav),
];

fn unit_rms(mut buf: Vec<f64>) -> Vec<f64> {
    let rms = (buf.iter().map(|v| v * v).sum::<f64>() / buf.len().max(1) as f64).sqrt();
    if rms > 0.0 {
        for v in &mut buf {
            *v /= rms;
        }
    }
    buf
}

fn finalize_switch_wav(mono: &[f64], peak_target: f64) -> Vec<u8> {
    let peak = mono.iter().map(|v| v.abs()).fold(0.0_f64, f64::max);
    let gain = if peak > 0.0 {
        peak_target * 32767.0 / peak
    } else {
        0.0
    };
    let mut samples = Vec::with_capacity(mono.len() * 2);
    for x in mono {
        let v = (x * gain).round().clamp(-32768.0, 32767.0) as i16;
        samples.push(v);
        samples.push(v);
    }
    write_wav_pcm16(RATE, 2, &samples)
}

/// Chunky dash rocker switch toggle (~55 ms): low plastic housing thump plus
/// a crisp latch snap and brief contact seat.
pub fn switch_rocker_wav() -> Vec<u8> {
    let frames = (RATE as f64 * 0.055) as usize;
    let body_n = unit_rms(band_noise(frames, 0x5eed_6001, 350.0, 1800.0, 1));
    let snap_n = unit_rms(band_noise(frames, 0x5eed_6002, 2000.0, 4500.0, 1));
    let mut mono = vec![0.0; frames];
    for i in 0..frames {
        let t = i as f64 / RATE as f64;
        if (0.002..0.032).contains(&t) {
            let ta = t - 0.002;
            let e_body = (1.0 - (-ta / 0.0008).exp()) * (-ta / 0.0065).exp();
            let e_snap = (1.0 - (-ta / 0.0004).exp()) * (-ta / 0.0028).exp();
            let thump = (std::f64::consts::TAU * 620.0 * ta).sin() * 0.45;
            mono[i] += 0.80 * e_body * body_n[i] + 0.70 * e_snap * snap_n[i] + e_body * thump;
        }
        if t >= 0.018 {
            let tb = t - 0.018;
            let e_seat = (1.0 - (-tb / 0.0006).exp()) * (-tb / 0.0042).exp();
            let click = (std::f64::consts::TAU * 1350.0 * tb).sin() * 0.35;
            mono[i] += 0.55 * e_seat * body_n[i] + 0.45 * e_seat * click;
        }
        mono[i] = (mono[i] * 1.25).tanh();
    }
    finalize_switch_wav(&mono, 0.68)
}

/// Stalk or rotary selector detent (~40 ms): firm mid-band pawl click with a
/// short spring tick.
pub fn switch_detent_wav() -> Vec<u8> {
    let frames = (RATE as f64 * 0.040) as usize;
    let body_n = unit_rms(band_noise(frames, 0x5eed_6011, 600.0, 3200.0, 1));
    let edge_n = unit_rms(band_noise(frames, 0x5eed_6012, 2400.0, 5600.0, 1));
    let mut mono = vec![0.0; frames];
    for i in 0..frames {
        let t = i as f64 / RATE as f64;
        if (0.002..0.024).contains(&t) {
            let ta = t - 0.002;
            let e_body = (1.0 - (-ta / 0.0005).exp()) * (-ta / 0.0040).exp();
            let e_edge = (1.0 - (-ta / 0.0003).exp()) * (-ta / 0.0020).exp();
            let pawl = (std::f64::consts::TAU * 1680.0 * ta).sin() * 0.40;
            mono[i] += 0.75 * e_body * body_n[i] + 0.65 * e_edge * edge_n[i] + e_edge * pawl;
        }
        if t >= 0.014 {
            let tb = t - 0.014;
            let e_tick = (1.0 - (-tb / 0.0003).exp()) * (-tb / 0.0022).exp();
            let spring = (std::f64::consts::TAU * 2800.0 * tb).sin() * 0.30;
            mono[i] += 0.45 * e_tick * edge_n[i] + e_tick * spring;
        }
        mono[i] = (mono[i] * 1.25).tanh();
    }
    finalize_switch_wav(&mono, 0.66)
}

/// Steering-wheel cruise thumb switch / dial tick (~30 ms): compact, clean
/// micro-switch click.
pub fn switch_cruise_wav() -> Vec<u8> {
    let frames = (RATE as f64 * 0.030) as usize;
    let body_n = unit_rms(band_noise(frames, 0x5eed_6021, 900.0, 4200.0, 1));
    let mut mono = vec![0.0; frames];
    for i in 0..frames {
        let t = i as f64 / RATE as f64;
        if t >= 0.002 {
            let ta = t - 0.002;
            let e = (1.0 - (-ta / 0.0003).exp()) * (-ta / 0.0032).exp();
            let chime = (std::f64::consts::TAU * 2150.0 * ta).sin() * 0.38
                + (std::f64::consts::TAU * 3400.0 * ta).sin() * 0.18;
            mono[i] += 0.85 * e * body_n[i] + e * chime;
        }
        mono[i] = (mono[i] * 1.20).tanh();
    }
    finalize_switch_wav(&mono, 0.62)
}

/// Dash-stereo button press / rotary encoder notch (~28 ms): light, crisp
/// high-mid click distinct from the cruise thumb switch.
pub fn switch_radio_wav() -> Vec<u8> {
    let frames = (RATE as f64 * 0.028) as usize;
    let body_n = unit_rms(band_noise(frames, 0x5eed_6031, 1100.0, 4800.0, 1));
    let mut mono = vec![0.0; frames];
    for i in 0..frames {
        let t = i as f64 / RATE as f64;
        if t >= 0.0015 {
            let ta = t - 0.0015;
            let e = (1.0 - (-ta / 0.00025).exp()) * (-ta / 0.0024).exp();
            let notch = (std::f64::consts::TAU * 2950.0 * ta).sin() * 0.36
                + (std::f64::consts::TAU * 4350.0 * ta).sin() * 0.22;
            mono[i] += 0.78 * e * body_n[i] + e * notch;
        }
        mono[i] = (mono[i] * 1.20).tanh();
    }
    finalize_switch_wav(&mono, 0.58)
}

/// Eaton-style pneumatic range/splitter switch: crisp thumb-toggle detent
/// followed by an unmistakable air-valve puff and range-piston seat clack.
/// Soft-limited before peak normalization so the air hiss and seat click cut
/// cleanly past `vehicle/shift_manual` and the diesel engine bed.
pub fn splitter_click_wav() -> Vec<u8> {
    let frames = (RATE as f64 * 0.340) as usize;
    let unit_rms = |mut buf: Vec<f64>| {
        let rms = (buf.iter().map(|v| v * v).sum::<f64>() / buf.len().max(1) as f64).sqrt();
        if rms > 0.0 {
            for v in &mut buf {
                *v /= rms;
            }
        }
        buf
    };
    let body_n = unit_rms(band_noise(frames, 0x5eed_5017, 500.0, 1900.0, 1));
    let edge_n = unit_rms(band_noise(frames, 0x5eed_5018, 2400.0, 6200.0, 1));
    let air_n = unit_rms(band_noise(frames, 0x5eed_5019, 2000.0, 7500.0, 1));
    let seat_n = unit_rms(band_noise(frames, 0x5eed_501a, 400.0, 1500.0, 1));

    let mut mono = vec![0.0; frames];
    for i in 0..frames {
        let t = i as f64 / RATE as f64;
        // 1. Crisp thumb-toggle switch detent snap (18-50 ms).
        if (0.018..0.052).contains(&t) {
            let tc = t - 0.018;
            let e_body = (1.0 - (-tc / 0.0010).exp()) * (-tc / 0.0060).exp();
            let e_edge = (1.0 - (-tc / 0.0006).exp()) * (-tc / 0.0045).exp();
            let detent = (std::f64::consts::TAU * 2450.0 * tc).sin() * 0.55
                + (std::f64::consts::TAU * 3900.0 * tc).sin() * 0.35;
            mono[i] +=
                0.75 * e_body * body_n[i] + 0.80 * e_edge * edge_n[i] + 0.85 * e_edge * detent;
        }
        // 2. Pneumatic range-valve air burst ("psshht", 40-260 ms).
        if t >= 0.040 {
            let ta = t - 0.040;
            let e_air = (1.0 - (-ta / 0.004).exp()) * (-ta / 0.072).exp();
            mono[i] += 1.05 * e_air * air_n[i];
        }
        // 3. Range-piston seat click (165-240 ms, clearly past the lever clunk).
        if (0.165..0.245).contains(&t) {
            let ts = t - 0.165;
            let e_seat = (1.0 - (-ts / 0.0009).exp()) * (-ts / 0.011).exp();
            let e_ring = (1.0 - (-ts / 0.0006).exp()) * (-ts / 0.0055).exp();
            let clack = (std::f64::consts::TAU * 980.0 * ts).sin() * 0.50
                + (std::f64::consts::TAU * 2850.0 * ts).sin() * 0.45;
            mono[i] +=
                0.75 * e_seat * seat_n[i] + 0.70 * e_ring * edge_n[i] + 0.85 * e_ring * clack;
        }
        // Gentle soft-saturation controls random-noise crest factor so the air
        // puff and piston click stay punchy after peak normalization.
        mono[i] = (mono[i] * 1.5).tanh();
    }
    // Tame the sharp edges left by saturation before setting the peak.
    // Adjacent full-scale samples can overshoot when the mixer resamples
    // this 44.1 kHz backup cue for a 48 kHz device.
    let mut previous = 0.0;
    for i in 0..mono.len() {
        let current = mono[i];
        let next = mono.get(i + 1).copied().unwrap_or(0.0);
        mono[i] = (previous + 3.0 * current + next) / 5.0;
        previous = current;
    }
    let peak = mono.iter().map(|v| v.abs()).fold(0.0_f64, f64::max);
    let gain = if peak > 0.0 {
        0.82 * 32767.0 / peak
    } else {
        0.0
    };
    let mut samples = Vec::with_capacity(frames * 2);
    for x in &mono {
        let v = (x * gain).round().clamp(-32768.0, 32767.0) as i16;
        samples.push(v);
        samples.push(v);
    }
    write_wav_pcm16(RATE, 2, &samples)
}

/// Publish synthesized cab placeholders only for keys where no shipped asset
/// exists (`!is_shipped(key)`), leaving shipped `.ogg`/`.wav` assets unshadowed.
pub fn register_missing_cab_sounds(mut is_shipped: impl FnMut(&str) -> bool) {
    for &(key, make_wav) in CAB_SOUND_ENTRIES {
        if !is_shipped(key) && crate::assets_pack::generated_sound(key).is_none() {
            register_generated_sound(key, make_wav(), "wav");
        }
    }
}

/// Publish the cab sounds under their ordinary keys. Idempotent.
pub fn register_cab_sounds() {
    REGISTERED.call_once(|| {
        register_missing_cab_sounds(|_| false);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cab_filter::wav::WavPcm16;

    fn mono(data: &[u8]) -> Vec<f64> {
        let wav = WavPcm16::parse(data).unwrap();
        assert_eq!(wav.channels, 2);
        assert_eq!(wav.sample_rate, RATE);
        wav.samples.iter().step_by(2).map(|s| *s as f64).collect()
    }

    fn rms_dbfs(x: &[f64]) -> f64 {
        let rms = (x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64).sqrt();
        20.0 * (rms / 32767.0).log10()
    }

    #[test]
    fn the_loops_wrap_with_no_step() {
        for data in [
            wind_rush_wav(),
            fan_wav(),
            rain_glass_light_wav(),
            rain_glass_medium_wav(),
            rain_glass_heavy_wav(),
        ] {
            let x = mono(&data);
            let n = x.len();
            // The step across the seam is no bigger than a typical step
            // inside the loop.
            let seam = (x[0] - x[n - 1]).abs();
            let typical = x.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>() / n as f64;
            assert!(seam < typical * 6.0, "seam {seam} against {typical}");
        }
    }

    #[test]
    fn the_levels_sit_under_the_engine() {
        // The engine loops sit at -18.7 dBFS RMS; nothing in the cab should
        // be louder than the truck at full gain.
        assert!((rms_dbfs(&mono(&wind_rush_wav())) + 22.0).abs() < 0.3);
        assert!((rms_dbfs(&mono(&fan_wav())) + 24.0).abs() < 0.3);
        assert!(rms_dbfs(&mono(&window_motor_wav())) < -20.0);
        assert!(rms_dbfs(&mono(&wiper_swipe_wav())) < -20.0);
        assert!(rms_dbfs(&mono(&wiper_squeak_wav())) < -20.0);
        assert!(rms_dbfs(&mono(&frost_cue_wav())) < -20.0);
        assert!(rms_dbfs(&mono(&fog_cue_wav())) < -20.0);
        assert!(rms_dbfs(&mono(&glass_clear_wav())) < -20.0);
        let light = rms_dbfs(&mono(&rain_glass_light_wav()));
        let med = rms_dbfs(&mono(&rain_glass_medium_wav()));
        let heavy = rms_dbfs(&mono(&rain_glass_heavy_wav()));
        assert!(
            light < med && med < heavy && heavy < -20.0,
            "{light} {med} {heavy}"
        );
    }

    #[test]
    fn the_motor_runs_as_long_as_the_glass_travels() {
        let secs = mono(&window_motor_wav()).len() as f64 / RATE as f64;
        assert!((secs - crate::sim::cab::GLASS_TRAVEL_S - 0.125).abs() < 0.01);
    }

    #[test]
    fn the_bytes_never_change_between_calls() {
        assert_eq!(wind_rush_wav(), wind_rush_wav());
        assert_eq!(ac_clutch_wav(), ac_clutch_wav());
        assert_eq!(wiper_swipe_wav(), wiper_swipe_wav());
        assert_eq!(wiper_squeak_wav(), wiper_squeak_wav());
        assert_eq!(rain_glass_medium_wav(), rain_glass_medium_wav());
        assert_eq!(frost_cue_wav(), frost_cue_wav());
        assert_eq!(fog_cue_wav(), fog_cue_wav());
        assert_eq!(glass_clear_wav(), glass_clear_wav());
        assert_eq!(splitter_click_wav(), splitter_click_wav());
        assert_eq!(switch_rocker_wav(), switch_rocker_wav());
        assert_eq!(switch_detent_wav(), switch_detent_wav());
        assert_eq!(switch_cruise_wav(), switch_cruise_wav());
        assert_eq!(switch_radio_wav(), switch_radio_wav());
    }

    #[test]
    fn cab_switch_families_are_distinct_valid_and_unclipped() {
        let cues = [
            (switch_rocker_wav(), 0.055),
            (switch_detent_wav(), 0.040),
            (switch_cruise_wav(), 0.030),
            (switch_radio_wav(), 0.028),
        ];
        for (bytes, expected_s) in &cues {
            let pcm = mono(bytes);
            let secs = pcm.len() as f64 / RATE as f64;
            assert!((secs - expected_s).abs() < 0.002, "duration {secs}");
            let peak = pcm.iter().map(|&v| v.abs()).fold(0.0_f64, f64::max) / 32767.0;
            assert!(
                (0.50..=0.75).contains(&peak),
                "switch peak should be crisp without clipping, got {peak:.3}"
            );
            assert!(rms_dbfs(&pcm) > -35.0, "switch cue should not be silent");
        }
        assert_ne!(cues[0].0, cues[1].0);
        assert_ne!(cues[1].0, cues[2].0);
        assert_ne!(cues[2].0, cues[3].0);
    }

    #[test]
    fn splitter_click_does_not_clip() {
        let pcm = mono(&splitter_click_wav());
        let peak = pcm.iter().map(|&v| v.abs()).fold(0.0_f64, f64::max) / 32767.0;
        assert!(
            (0.75..=0.90).contains(&peak),
            "splitter cue peak should be punchy without clipping, got {peak:.3}"
        );
        let clipped = pcm.iter().filter(|&&v| v.abs() >= 32766.5).count();
        assert_eq!(clipped, 0, "splitter cue should have zero clipped frames");
    }

    #[test]
    fn register_is_idempotent() {
        register_cab_sounds();
        register_cab_sounds();
        for key in [
            WINDOW_MOTOR_KEY,
            WIND_RUSH_KEY,
            FAN_KEY,
            AC_CLUTCH_KEY,
            WIPER_SWIPE_KEY,
            WIPER_SQUEAK_KEY,
            RAIN_GLASS_LIGHT_KEY,
            RAIN_GLASS_MEDIUM_KEY,
            RAIN_GLASS_HEAVY_KEY,
            FROST_CUE_KEY,
            FOG_CUE_KEY,
            GLASS_CLEAR_KEY,
            SPLITTER_CLICK_KEY,
        ] {
            let (_, ext) = crate::assets_pack::generated_sound(key).unwrap();
            assert_eq!(ext, "wav");
        }
    }
}
