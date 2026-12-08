use super::*;
use crate::sim::wiper_arm::ArmTick;

const SR: u32 = 48_000;
const FPS: f64 = 60.0;

/// The old swipe clip's level over one low-speed cycle as the game played
/// it: the shipped recording (-21.1 dBFS RMS over 0.54 s) at volume 0.55,
/// once every 1.4 s, measured before it was retired: -30.41 dBFS.
/// The level brief 2 sets for one Low cycle on wet glass at game volume: a
/// steady motor reads louder than a short clip at the same RMS.
const LOW_WET_CYCLE_DBFS: f64 = -33.0;

/// A drive the way the game runs it: the arm stepped at 60 frames a second,
/// each frame's drive published, then a frame's worth of audio rendered.
struct Rig {
    synth: WiperSynth,
    arm: WiperArm,
    relays: u32,
    out: Vec<[f32; 2]>,
    phases: Vec<f32>,
}

impl Rig {
    fn new(seed: u64) -> Self {
        Self {
            synth: WiperSynth::new(SR, seed),
            arm: WiperArm::Parked,
            relays: 0,
            out: Vec::new(),
            phases: Vec::new(),
        }
    }

    fn run(&mut self, secs: f64, wipers: Wipers, dryness: f64, engine_on: bool) {
        let frames = (secs * FPS).round() as usize;
        let per = (SR as f64 / FPS) as usize;
        let mut buf = vec![[0.0f32; 2]; per];
        for _ in 0..frames {
            let (arm, edges) = self.arm.next(ArmTick {
                dt_s: 1.0 / FPS,
                wipers,
                speed_mps: 0.0,
                engine_on,
            });
            self.arm = arm;
            let drive = WiperDrive::new(
                arm,
                wipers,
                dryness,
                edges,
                self.relays.wrapping_add(edges.relays),
            );
            self.relays = drive.relays;
            self.synth.set(drive);
            self.synth.render(&mut buf);
            self.out.extend_from_slice(&buf);
            self.phases
                .extend(std::iter::repeat_n(self.synth.phase, per));
        }
    }
}

fn power(frames: &[[f32; 2]]) -> f64 {
    let sum: f64 = frames
        .iter()
        .map(|[l, r]| (*l as f64).powi(2) + (*r as f64).powi(2))
        .sum();
    sum / (2.0 * frames.len().max(1) as f64)
}

fn dbfs(p: f64) -> f64 {
    10.0 * p.max(1e-20).log10()
}

#[test]
fn silent_when_parked() {
    let mut rig = Rig::new(1);
    rig.run(2.0, Wipers::Off, 0.0, true);
    assert!(rig.out.iter().all(|f| *f == [0.0, 0.0]));
    let mut rig = Rig::new(1);
    rig.run(2.0, Wipers::Low, 0.0, false);
    assert!(rig.out.iter().all(|f| *f == [0.0, 0.0]), "engine off");
}

#[test]
fn same_seed_same_sound() {
    let mut a = Rig::new(9);
    let mut b = Rig::new(9);
    for rig in [&mut a, &mut b] {
        rig.run(3.0, Wipers::Low, 0.3, true);
        rig.run(2.0, Wipers::High, 1.0, true);
    }
    assert_eq!(a.out, b.out);
    let mut c = Rig::new(10);
    c.run(3.0, Wipers::Low, 0.3, true);
    assert_ne!(a.out[..c.out.len()], c.out[..]);
}

#[test]
fn a_low_wet_sweep_lands_on_its_level() {
    let mut rig = Rig::new(2);
    rig.run(1.4 * 11.0, Wipers::Low, 0.0, true);
    // Skip the first sweep's start-up; measure ten whole sweeps.
    let start = (1.4 * SR as f64) as usize;
    let len = (14.0 * SR as f64) as usize;
    let p = power(&rig.out[start..start + len]) * WIPER_FEED_VOLUME.powi(2);
    let level = dbfs(p);
    assert!(
        (level - LOW_WET_CYCLE_DBFS).abs() <= 1.0,
        "low wet sweep {level:.2} dBFS against {LOW_WET_CYCLE_DBFS}"
    );
}

#[test]
fn never_over_full_scale() {
    let mut rig = Rig::new(3);
    rig.run(6.0, Wipers::High, 1.0, true);
    rig.run(6.0, Wipers::Low, 1.0, true);
    rig.run(6.0, Wipers::Intermittent, 1.0, true);
    let peak = rig
        .out
        .iter()
        .fold(0.0f32, |m, [l, r]| m.max(l.abs()).max(r.abs()));
    assert!(peak < 1.0, "peak {peak}");
    assert!(peak > 0.01, "something plays: {peak}");
}

#[test]
fn a_low_sweep_is_loudest_mid_stroke() {
    let mut rig = Rig::new(4);
    rig.run(1.4 * 8.0, Wipers::Low, 0.0, true);
    let skip = (1.4 * SR as f64) as usize;
    let in_window = |lo: f32, hi: f32| -> Vec<[f32; 2]> {
        rig.out[skip..]
            .iter()
            .zip(&rig.phases[skip..])
            .filter(|(_, p)| **p >= lo && **p < hi)
            .map(|(f, _)| *f)
            .collect()
    };
    let mid = power(&in_window(0.22, 0.28));
    // Just before the turn, before its knock rings.
    let end = power(&in_window(0.45, 0.49));
    assert!(
        // The motor swells about 5 dB with the stroke; the hiss far more.
        dbfs(mid) > dbfs(end) + 4.0,
        "mid {:.1} dB, end {:.1} dB",
        dbfs(mid),
        dbfs(end)
    );
}

#[test]
fn two_sweeps_never_sound_the_same() {
    let mut rig = Rig::new(5);
    rig.run(1.4 * 4.0, Wipers::Low, 0.5, true);
    let sweep = (1.4 * SR as f64) as usize;
    let a = &rig.out[sweep..2 * sweep];
    let b = &rig.out[2 * sweep..3 * sweep];
    let diff: f64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| ((x[0] - y[0]) as f64).powi(2))
        .sum();
    assert!(diff > power(a) * sweep as f64 * 0.1, "sweeps differ");
}

#[test]
fn ten_low_sweeps_knock_twenty_times() {
    let mut rig = Rig::new(6);
    rig.run(1.4 * 10.0 + 0.2, Wipers::Low, 0.0, true);
    rig.run(1.5, Wipers::Off, 0.0, true);
    // Ten sweeps, then the eleventh started inside the extra 0.2 s and was
    // finished after the switch went off: eleven turns and eleven parks.
    assert_eq!(rig.synth.knocks_struck(), 22);
    let mut rig = Rig::new(6);
    // Exactly ten: start, then switch off just before the tenth park, so
    // the tenth finishes and parks and nothing else starts.
    rig.run(1.4 * 9.5, Wipers::Low, 0.0, true);
    rig.run(2.0, Wipers::Off, 0.0, true);
    assert_eq!(rig.synth.knocks_struck(), 20);
}

#[test]
fn off_mid_sweep_finishes_and_parks() {
    let mut rig = Rig::new(7);
    rig.run(0.3, Wipers::Low, 0.0, true);
    rig.run(2.0, Wipers::Off, 0.0, true);
    assert_eq!(rig.arm, WiperArm::Parked);
    assert_eq!(rig.synth.knocks_struck(), 2, "the turn and the park");
    let tail = &rig.out[rig.out.len() - (SR as usize / 4)..];
    assert!(power(tail) < 1e-9, "silent once parked");
}

#[test]
fn engine_off_mid_sweep_is_silent_and_resumes() {
    let mut rig = Rig::new(8);
    rig.run(0.3, Wipers::Low, 0.0, true);
    rig.run(1.0, Wipers::Low, 0.0, false);
    assert!(matches!(rig.arm, WiperArm::Stalled { .. }));
    let tail = &rig.out[rig.out.len() - (SR as usize / 2)..];
    assert!(power(tail) < 1e-9, "stalled arm is silent");
    let at = rig.synth.phase;
    rig.run(0.3, Wipers::Low, 0.0, true);
    assert!(rig.synth.phase > at, "carries on from where it stopped");
}

#[test]
fn intermittent_clicks_the_relay_once_per_sweep() {
    let mut rig = Rig::new(9);
    rig.run(10.0, Wipers::Intermittent, 0.0, true);
    // Sweeps start at 0, 4.5 and 9.0 s.
    assert_eq!(rig.relays, 3);
}

#[test]
fn silent_within_150_ms_of_the_last_frame() {
    let mut rig = Rig::new(11);
    rig.run(0.6, Wipers::High, 1.0, true);
    let mut buf = vec![[0.0f32; 2]; (0.150 * SR as f64) as usize];
    rig.synth.render(&mut buf);
    let last = (0.005 * SR as f64) as usize;
    assert!(
        buf[buf.len() - last..].iter().all(|f| *f == [0.0, 0.0]),
        "silent by 150 ms"
    );
    // The next frame brings it back.
    rig.run(0.5, Wipers::High, 1.0, true);
    let tail = &rig.out[rig.out.len() - (SR as usize / 4)..];
    assert!(power(tail) > 1e-8, "resumes");
}

#[test]
fn the_phase_never_runs_backward_within_a_sweep() {
    let mut rig = Rig::new(12);
    rig.run(1.4 * 3.0, Wipers::Low, 0.0, true);
    rig.run(0.9 * 3.0, Wipers::High, 0.0, true);
    for w in rig.phases.windows(2) {
        let step = w[1] - w[0];
        assert!(step >= 0.0 || w[1] < 0.1, "backward: {} -> {}", w[0], w[1]);
    }
}

#[test]
fn the_blades_cross_the_whole_glass() {
    const { assert!(BLADE_PAN_EDGE >= 0.85, "the image is as wide as the glass") };
    // Near park both blades sit toward the left; near the far end, toward
    // the right. Two blades heard at once smear the balance, so a shift of
    // a few decibels is the whole glass crossed. The motor stays near
    // centre, so listen to the blades alone.
    let mut rig = Rig::new(13);
    rig.synth.parts = Parts {
        rub: true,
        motor: false,
        knocks: false,
        squeak: true,
    };
    rig.run(1.4 * 6.0, Wipers::Low, 0.0, true);
    let skip = (1.4 * SR as f64) as usize;
    let balance = |lo: f32, hi: f32| -> f64 {
        let (l, r) = rig.out[skip..]
            .iter()
            .zip(&rig.phases[skip..])
            .filter(|(_, p)| **p >= lo && **p < hi)
            .fold((0.0, 0.0), |(a, b), ([x, y], _)| {
                (a + (*x as f64).powi(2), b + (*y as f64).powi(2))
            });
        dbfs(r) - dbfs(l)
    };
    let near_park = balance(0.10, 0.17);
    let near_far_end = balance(0.33, 0.40);
    assert!(
        near_far_end - near_park > 3.0,
        "park {near_park:.1} dB, far end {near_far_end:.1} dB"
    );
}

/// 10 ms frames of the mono sum at game volume, in dBFS, with the sample
/// each frame starts at.
fn frames_10ms(out: &[[f32; 2]], from: usize, to: usize) -> Vec<(usize, f64)> {
    let n = (0.010 * SR as f64) as usize;
    let vol = WIPER_FEED_VOLUME;
    (from..to.saturating_sub(n))
        .step_by(n)
        .map(|i| {
            let p: f64 = out[i..i + n]
                .iter()
                .map(|[l, r]| ((*l as f64 + *r as f64) * 0.5 * vol).powi(2))
                .sum::<f64>()
                / n as f64;
            (i, dbfs(p))
        })
        .collect()
}

/// The level (mono sum, game volume) of the 10 ms starting at `at`.
fn level_at(out: &[[f32; 2]], at: usize) -> f64 {
    frames_10ms(out, at, at + (0.011 * SR as f64) as usize)[0].1
}

/// Where the synth's phase crossed the turn and wrapped at park.
fn knock_samples(phases: &[f32]) -> (Vec<usize>, Vec<usize>) {
    let mut turns = Vec::new();
    let mut parks = Vec::new();
    for (i, w) in phases.windows(2).enumerate() {
        if w[0] < 0.5 && w[1] >= 0.5 {
            turns.push(i + 1);
        }
        if w[1] + 0.5 < w[0] {
            parks.push(i + 1);
        }
    }
    (turns, parks)
}

/// Phase as rendered, one entry per sample (the rig's per-frame record is
/// too coarse to find a knock).
struct Fine {
    out: Vec<[f32; 2]>,
    phases: Vec<f32>,
}

fn fine_low_wet(seed: u64, sweeps: f64, parts: Parts) -> Fine {
    let mut synth = WiperSynth::new(SR, seed);
    synth.parts = parts;
    let mut arm = WiperArm::Parked;
    let mut relays = 0;
    let mut out = Vec::new();
    let mut phases = Vec::new();
    let per = (SR as f64 / FPS) as usize;
    let mut one = [[0.0f32; 2]; 1];
    for _ in 0..(sweeps * WIPER_LOW_SWEEP_S * FPS).round() as usize {
        let (next, edges) = arm.next(ArmTick {
            dt_s: 1.0 / FPS,
            wipers: Wipers::Low,
            speed_mps: 0.0,
            engine_on: true,
        });
        arm = next;
        relays += edges.relays;
        synth.set(WiperDrive::new(arm, Wipers::Low, 0.0, edges, relays));
        for _ in 0..per {
            synth.render(&mut one);
            out.push(one[0]);
            phases.push(synth.phase);
        }
    }
    Fine { out, phases }
}

/// Mono sum at game volume, in 20 ms frames, as the comparison script reads it.
fn power_20ms(x: &[f64]) -> Vec<f64> {
    let k = (0.02 * SR as f64) as usize;
    x.chunks_exact(k)
        .map(|c| c.iter().map(|v| v * v).sum::<f64>() / k as f64)
        .collect()
}

fn mono(out: &[[f32; 2]]) -> Vec<f64> {
    out.iter()
        .map(|[l, r]| (f64::from(*l) + f64::from(*r)) * 0.5 * WIPER_FEED_VOLUME)
        .collect()
}

/// The loudest 20 ms frame over the median of the loudest fifth, in dB.
fn loudest_over_stroke(x: &[f64]) -> f64 {
    let mut e = power_20ms(x);
    e.sort_by(f64::total_cmp);
    let fifth = (e.len() / 5).max(1);
    let top = &e[e.len() - fifth..];
    dbfs(e[e.len() - 1]) - dbfs(top[top.len() / 2])
}

#[test]
fn the_end_stops_stay_soft_and_the_park_is_firmer() {
    let all = fine_low_wet(21, 6.0, Parts::ALL);
    let skip = (WIPER_LOW_SWEEP_S * SR as f64) as usize;
    let over = loudest_over_stroke(&mono(&all.out[skip..]));
    assert!(
        over <= 2.0,
        "an end stop stands {over:.1} dB over the stroke"
    );
    let (turns, parks) = knock_samples(&all.phases);
    assert!(turns.len() >= 5 && parks.len() >= 5);
    let knocks = fine_low_wet(
        21,
        6.0,
        Parts {
            rub: false,
            motor: false,
            knocks: true,
            squeak: false,
        },
    );
    let mean =
        |v: &[usize]| v.iter().map(|&i| level_at(&knocks.out, i)).sum::<f64>() / v.len() as f64;
    assert!(
        mean(&parks) > mean(&turns),
        "park {:.1}, turn {:.1}",
        mean(&parks),
        mean(&turns)
    );
}

#[test]
fn the_motor_leads() {
    let sweeps = 6.0;
    let all = fine_low_wet(22, sweeps, Parts::ALL);
    let motor_only = fine_low_wet(
        22,
        sweeps,
        Parts {
            rub: false,
            motor: true,
            knocks: false,
            squeak: false,
        },
    );
    let skip = (WIPER_LOW_SWEEP_S * SR as f64) as usize;
    let share = power(&motor_only.out[skip..]) / power(&all.out[skip..]);
    assert!(
        share > 0.5,
        "the motor carries {:.0}% of a low sweep",
        share * 100.0
    );
}

/// Power spectrum of the first 2^16 samples of `x` (Hann window), by a
/// plain radix-2 FFT; bin `i` is `i * SR / 2^16` Hz.
fn spectrum(x: &[f64]) -> Vec<f64> {
    let n = 1 << 16;
    assert!(x.len() >= n);
    let mut re: Vec<f64> = (0..n)
        .map(|i| x[i] * (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos()))
        .collect();
    let mut im = vec![0.0; n];
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -std::f64::consts::TAU / len as f64;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (ang * k as f64).sin_cos();
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * c - im[b] * s;
                let ti = re[b] * s + im[b] * c;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
    (0..n / 2).map(|i| re[i] * re[i] + im[i] * im[i]).collect()
}

fn hz_bin(hz: f64) -> usize {
    (hz * (1 << 16) as f64 / SR as f64).round() as usize
}

/// Each band's share of the energy, in dB under the total.
fn band_share(spec: &[f64], lo: f64, hi: f64) -> f64 {
    let total: f64 = spec.iter().sum();
    dbfs(spec[hz_bin(lo)..hz_bin(hi)].iter().sum::<f64>() / total)
}

/// Whether a strong steady tone sits within 3 percent of `hz`: the peak
/// there stands well over the median of 40 Hz to 1.5 kHz.
fn has_tone(spec: &[f64], hz: f64) -> bool {
    let mut floor: Vec<f64> = spec[hz_bin(40.0)..hz_bin(1_500.0)].to_vec();
    floor.sort_by(f64::total_cmp);
    let median = floor[floor.len() / 2];
    let peak = spec[hz_bin(hz * 0.97)..=hz_bin(hz * 1.03)]
        .iter()
        .fold(0.0f64, |m, v| m.max(*v));
    peak > median * 1_000.0
}

fn steady(wipers: Wipers, seed: u64) -> Vec<f64> {
    let mut rig = Rig::new(seed);
    rig.run(1.4 * 4.0, wipers, 0.0, true);
    mono(&rig.out[(1.4 * SR as f64) as usize..])
}

#[test]
fn a_low_sweep_has_the_motor_body_and_a_bright_quiet_hiss() {
    let spec = spectrum(&steady(Wipers::Low, 31));
    for (lo, hi, min, max) in [
        (60.0, 400.0, -4.0, -1.0),
        (400.0, 1_200.0, -12.0, -7.0),
        (1_200.0, 3_000.0, -13.0, -6.0),
        (3_000.0, 8_000.0, -16.0, -9.0),
    ] {
        let share = band_share(&spec, lo, hi);
        assert!(
            (min..=max).contains(&share),
            "{lo} to {hi} Hz: {share:.1} dB"
        );
    }
    for hz in [115.0, 230.0, 300.0] {
        assert!(has_tone(&spec, hz), "no steady tone near {hz} Hz on Low");
    }
}

#[test]
fn the_motor_pitch_follows_the_sweep_rate() {
    let spec = spectrum(&steady(Wipers::High, 32));
    for hz in [177.0, 355.0, 460.0] {
        assert!(has_tone(&spec, hz), "no steady tone near {hz} Hz on High");
    }
    assert!(!has_tone(&spec, 115.0), "High still hums at the Low pitch");
}

#[test]
#[ignore = "prints the levels used to tune the wipers"]
fn print_levels() {
    let fine = fine_low_wet(21, 6.0, Parts::ALL);
    let (turns, parks) = knock_samples(&fine.phases);
    let t: Vec<String> = turns
        .iter()
        .map(|&i| format!("{:.1}", level_at(&fine.out, i)))
        .collect();
    let p: Vec<String> = parks
        .iter()
        .map(|&i| format!("{:.1}", level_at(&fine.out, i)))
        .collect();
    println!("turn knocks {t:?}");
    println!("park knocks {p:?}");
    let ko = fine_low_wet(
        21,
        6.0,
        Parts {
            rub: false,
            motor: false,
            knocks: true,
            squeak: false,
        },
    );
    let kt: Vec<String> = turns
        .iter()
        .map(|&i| format!("{:.1}", level_at(&ko.out, i)))
        .collect();
    let kp: Vec<String> = parks
        .iter()
        .map(|&i| format!("{:.1}", level_at(&ko.out, i)))
        .collect();
    println!("knock only: turns {kt:?} parks {kp:?}");
    let skip = (WIPER_LOW_SWEEP_S * SR as f64) as usize;
    let mid: f64 = frames_10ms(&fine.out, skip, fine.out.len())
        .into_iter()
        .filter(|(i, _)| {
            (0.2..0.3).contains(&fine.phases[*i]) || (0.7..0.8).contains(&fine.phases[*i])
        })
        .map(|(_, l)| l)
        .fold(-200.0, f64::max);
    println!("rub mid-stroke peak {mid:.1}");
    let cyc = dbfs(power(&fine.out[skip..]) * WIPER_FEED_VOLUME.powi(2));
    println!("low wet cycle {cyc:.2} (stereo power)");
    for (name, parts) in [
        (
            "motor",
            Parts {
                rub: false,
                motor: true,
                knocks: false,
                squeak: false,
            },
        ),
        (
            "rub",
            Parts {
                rub: true,
                motor: false,
                knocks: false,
                squeak: false,
            },
        ),
    ] {
        let f = fine_low_wet(21, 6.0, parts);
        println!(
            "{name} only {:.2}",
            dbfs(power(&f.out[skip..]) * WIPER_FEED_VOLUME.powi(2))
        );
    }
    let mut rig = Rig::new(30);
    rig.synth.parts = Parts {
        rub: false,
        motor: false,
        knocks: true,
        squeak: false,
    };
    rig.run(10.0, Wipers::Intermittent, 0.0, true);
    let n5 = (0.005 * SR as f64) as usize;
    let relay = (0..n5 * 6)
        .step_by(n5)
        .map(|i| {
            let p: f64 = rig.out[i..i + n5]
                .iter()
                .map(|[l, r]| ((*l as f64 + *r as f64) * 0.5 * WIPER_FEED_VOLUME).powi(2))
                .sum::<f64>()
                / n5 as f64;
            dbfs(p)
        })
        .fold(-200.0, f64::max);
    println!("relay peak (first 30 ms, 5 ms frames) {relay:.1}");
}
