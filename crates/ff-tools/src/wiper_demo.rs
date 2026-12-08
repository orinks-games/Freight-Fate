//! `cargo tools wiper-demo --out <file.wav>`: a listening file of the live
//! wipers.
//!
//! It runs the game's own wiper arm and sound generator, frame by frame at
//! 60 frames a second the way a drive does, through six sections with a
//! second of silence between them, and writes 48 kHz 16-bit stereo at the
//! level the game plays the wipers. It prints each section's level.
//! `--cab` plays them through the short cab echo, which the game leaves off.

use ff_core::sim::windshield::Wipers;
use ff_core::sim::wiper_arm::{ArmTick, WiperArm};
use ff_core::wav::pcm16_wav;
use ff_core::wiper_synth::{WiperDrive, WiperSynth, WIPER_FEED_VOLUME};

use crate::util::Result;

const USAGE: &str = "usage: wiper-demo --out <file.wav> [--seed N] [--cab]";
const SAMPLE_RATE: u32 = 48_000;
const FPS: f64 = 60.0;

/// One stretch of a section: the switch, the glass, and how long.
struct Part {
    wipers: Wipers,
    dryness: f64,
    secs: f64,
}

const fn part(wipers: Wipers, dryness: f64, secs: f64) -> Part {
    Part {
        wipers,
        dryness,
        secs,
    }
}

fn sections() -> Vec<(&'static str, Vec<Part>)> {
    vec![
        (
            "Intermittent on wet glass",
            vec![part(Wipers::Intermittent, 0.0, 15.0)],
        ),
        ("Low on wet glass", vec![part(Wipers::Low, 0.0, 12.0)]),
        ("High on wet glass", vec![part(Wipers::High, 0.0, 12.0)]),
        ("Low on dry glass", vec![part(Wipers::Low, 1.0, 12.0)]),
        (
            "Low, switched off mid-sweep",
            // Two sweeps and a quarter, then off: it finishes and parks.
            vec![part(Wipers::Low, 0.0, 1.4 * 2.25)],
        ),
        (
            "Low to high and back, mid-sweep",
            vec![
                part(Wipers::Low, 0.0, 1.4 * 1.25),
                part(Wipers::High, 0.0, 0.9 * 3.0),
                part(Wipers::Low, 0.0, 1.4 * 2.0),
            ],
        ),
    ]
}

struct Render {
    synth: WiperSynth,
    arm: WiperArm,
    relays: u32,
    out: Vec<[f32; 2]>,
}

impl Render {
    fn frame(&mut self, wipers: Wipers, dryness: f64) {
        let (arm, edges) = self.arm.next(ArmTick {
            dt_s: 1.0 / FPS,
            wipers,
            speed_mps: 0.0,
            engine_on: true,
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
        let mut buf = vec![[0.0f32; 2]; (f64::from(SAMPLE_RATE) / FPS) as usize];
        self.synth.render(&mut buf);
        self.out.extend_from_slice(&buf);
    }

    /// Switch off and run until the arm has parked and the knock has rung.
    fn park(&mut self) {
        while self.arm != WiperArm::Parked {
            self.frame(Wipers::Off, 0.0);
        }
        for _ in 0..(0.3 * FPS) as usize {
            self.frame(Wipers::Off, 0.0);
        }
    }

    fn silence(&mut self, secs: f64) {
        let n = (secs * f64::from(SAMPLE_RATE)) as usize;
        self.out.extend(std::iter::repeat_n([0.0f32; 2], n));
    }
}

fn level_dbfs(frames: &[[f32; 2]]) -> f64 {
    let sum: f64 = frames
        .iter()
        .map(|[l, r]| f64::from(*l).powi(2) + f64::from(*r).powi(2))
        .sum();
    let power = sum / (2.0 * frames.len().max(1) as f64);
    10.0 * power.max(1e-20).log10()
}

pub fn main(args: &[String]) -> Result<i32> {
    let mut out_path = None;
    let mut seed = 1u64;
    let mut cab = false;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--out" => out_path = it.next().cloned(),
            "--cab" => cab = true,
            "--seed" => {
                seed = it
                    .next()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| USAGE.to_string())?;
            }
            _ => return Err(USAGE.to_string()),
        }
    }
    let out_path = out_path.ok_or_else(|| USAGE.to_string())?;

    let mut r = Render {
        synth: WiperSynth::new(SAMPLE_RATE, seed),
        arm: WiperArm::Parked,
        relays: 0,
        out: Vec::new(),
    };
    r.synth.set_cab(cab);
    r.silence(0.5);
    let volume = WIPER_FEED_VOLUME as f32;
    for (i, (name, parts)) in sections().into_iter().enumerate() {
        let start = r.out.len();
        let start_s = start as f64 / f64::from(SAMPLE_RATE);
        for p in &parts {
            for _ in 0..(p.secs * FPS).round() as usize {
                r.frame(p.wipers, p.dryness);
            }
        }
        r.park();
        for f in &mut r.out[start..] {
            f[0] *= volume;
            f[1] *= volume;
        }
        println!(
            "{}. {name}: from {start_s:.1} s, {:.1} dBFS RMS",
            i + 1,
            level_dbfs(&r.out[start..])
        );
        r.silence(1.0);
    }
    let samples: Vec<i16> = r
        .out
        .iter()
        .flat_map(|[l, rr]| [*l, *rr])
        .map(|x| (x.clamp(-1.0, 1.0) * 32767.0).round() as i16)
        .collect();
    let peak = r
        .out
        .iter()
        .fold(0.0f32, |m, [l, rr]| m.max(l.abs()).max(rr.abs()));
    std::fs::write(&out_path, pcm16_wav(&samples, 2, SAMPLE_RATE))
        .map_err(|e| format!("{out_path}: {e}"))?;
    println!(
        "Wrote {out_path}: {:.1} s, peak {:.1} dBFS",
        r.out.len() as f64 / f64::from(SAMPLE_RATE),
        20.0 * f64::from(peak).max(1e-9).log10()
    );
    write_mp3_copy(&out_path);
    Ok(0)
}

/// Writes an MP3 next to the WAV when ffmpeg is on the PATH; without it the
/// WAV alone is the demo.
fn write_mp3_copy(wav_path: &str) {
    let mp3 = std::path::Path::new(wav_path).with_extension("mp3");
    let status = std::process::Command::new("ffmpeg")
        .args(["-y", "-loglevel", "error", "-i", wav_path, "-b:a", "192k"])
        .arg(&mp3)
        .status();
    match status {
        Ok(s) if s.success() => println!("Wrote {}", mp3.display()),
        Ok(s) => println!("ffmpeg failed ({s}); no MP3 copy"),
        Err(_) => println!("ffmpeg is not on the PATH; no MP3 copy"),
    }
}
