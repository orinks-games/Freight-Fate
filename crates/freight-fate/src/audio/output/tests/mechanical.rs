//! Run the real drive update and master renderer through a sustained pull.
use std::fmt::Write as _;

use ff_core::models::trucks::{build_truck_specs, NO_UPGRADES};
use ff_core::settings::ListeningMode;
use ff_core::sim::vehicle::TruckState;
use ff_core::wav::pcm16_wav;

use super::{cab_controls::stage_drive, Offline, OutputWidth, RATE};
use crate::audio::{Audio as _, AudioEngine};

const TRUCK: &str = "interstate_condo";
const HZ: usize = 60;
const DT: f64 = 1.0 / HZ as f64;
const BLOCK: usize = RATE as usize / HZ;

fn rolling_truck() -> TruckState {
    let mut t = TruckState::new(build_truck_specs(TRUCK, &NO_UPGRADES));
    t.start_engine();
    t.set_air_ready(false);
    t.cargo_kg = 18_000.0;
    t.transmission.gear = 9;
    t.transmission.automatic = true;
    t.transmission.clutch = 0.0;
    t.rpm = 1450.0;
    t.velocity_mps = t.rpm * std::f64::consts::TAU * t.specs.wheel_radius_m
        / (60.0 * t.transmission.drive_ratio());
    t
}

#[test]
fn the_turbo_keeps_working_at_constant_speed_on_a_grade() {
    let (mut app, mut drive) = stage_drive();
    let (backend, _) = hearken::audio::RecordingBackend::new();
    app.ctx.audio = Box::new(AudioEngine::with_backend(Box::new(
        crate::audio::HearkenBackend::with_backend(Box::new(backend)),
    )));
    drive.trip.truck = rolling_truck();
    let initial = drive.trip.truck.velocity_mps;
    let mut hold = |grade| {
        for _ in 0..3 * HZ {
            let truck = &mut drive.trip.truck;
            truck.grade = grade;
            truck.throttle = truck.hold_throttle();
            truck.update(DT);
            drive.update_audio(&mut app.ctx, DT);
            app.ctx.audio.update(DT);
        }
        let truck = &drive.trip.truck;
        assert!((truck.velocity_mps - initial).abs() < 0.01);
        assert!((truck.rpm - 1450.0).abs() < 1.0);
        (truck.transmitted_load(), drive.turbo.boost)
    };
    let flat = hold(0.0);
    let climb = hold(0.016);
    let steeper = hold(0.026);
    let level = hold(0.0);
    assert!(flat.1 < 0.01 && level.1 < 0.01);
    assert!(climb.0 > flat.0 + 0.25 && climb.0 < 0.8);
    assert!(
        climb.1 > 0.12 && steeper.1 > climb.1,
        "{flat:?} {climb:?} {steeper:?}"
    );
}

pub(super) fn rolling_mix(
    mode: ListeningMode,
) -> (
    crate::app::testing::TestApp,
    crate::states::driving::DrivingState,
    Offline,
) {
    let (mut app, mut drive) = stage_drive();
    app.ctx.settings.set_listening_mode(mode);
    let output = OutputWidth::default();
    output.set(mode);
    let (offline, backend) = Offline::open(output);
    let mut audio = AudioEngine::with_backend(Box::new(backend));
    audio.set_listening_mode(mode);
    audio.select_truck_engine(TRUCK);
    audio.seed_audition_rng(34);
    app.ctx.audio = Box::new(audio);
    drive.radio.enabled = false;
    drive.trip.truck = rolling_truck();
    (app, drive, offline)
}

#[test]
fn render_grade_and_lift_when_requested() {
    let Some(dir) = std::env::var_os("FREIGHT_FATE_AUDIT_DIR") else {
        return;
    };
    let dir = std::path::Path::new(&dir);
    std::fs::create_dir_all(dir).unwrap();
    let (mut app, mut drive, offline) = rolling_mix(ListeningMode::Headphones);
    let mut samples = Vec::new();
    let mut log = String::from("seconds,grade,mph,gear,rpm,torque,voice,boost,axle\n");
    for tick in 0..18 * HZ {
        let t = tick as f64 * DT;
        let truck = &mut drive.trip.truck;
        // A cruise controller holding the same speed into a grade. Lift
        // over the crest, then apply full power on the flat.
        truck.grade = 0.016 * ((t - 3.0).clamp(0.0, 1.0) - (t - 8.0).clamp(0.0, 1.0));
        truck.throttle = if t < 8.0 {
            truck.hold_throttle()
        } else if (11.0..17.0).contains(&t) {
            1.0
        } else {
            0.0
        };
        if t >= 11.0 {
            truck.auto_shift();
        }
        truck.update(DT);
        drive.update_audio(&mut app.ctx, DT);
        app.ctx.audio.update(DT);
        let truck = &drive.trip.truck;
        if tick % 6 == 0 {
            writeln!(
                log,
                "{t:.2},{:.4},{:.3},{},{:.1},{:.3},{:.3},{:.3},{:.4}",
                truck.grade,
                truck.speed_mph(),
                truck.transmission.gear,
                truck.rpm,
                truck.transmitted_load(),
                drive.engine_audio_throttle,
                drive.turbo.boost,
                drive.driveline.level
            )
            .unwrap();
        }
        for value in offline.render(BLOCK).into_iter().flatten() {
            assert!(value.is_finite() && value.abs() < 1.0, "overload at {t}s");
            samples.push((value * 32767.0).round() as i16);
        }
    }
    assert!(samples.iter().any(|s| s.unsigned_abs() > 256));
    std::fs::write(dir.join("grade.csv"), log).unwrap();
    std::fs::write(dir.join("grade.wav"), pcm16_wav(&samples, 2, RATE)).unwrap();
}

// Keep the bed identical across runs so the difference is the actual warning
// in the master mix. The optional longer recording also covers a manual 9-8.
const WARNINGS: [(&str, f64); 4] = [
    ("events/hazard_warning", 1.0),
    ("events/inspection_warning", 1.0),
    ("events/weigh_station_warning", 0.7),
    ("ui/warning", 1.0),
];

fn climb_with_cues(mode: ListeningMode, warnings: bool, shift: bool) -> Vec<[f32; 2]> {
    let (mut app, mut drive, offline) = rolling_mix(mode);
    drive.trip.truck.transmission.automatic = false;
    drive.trip.truck.grade = 0.026;
    let mut mix = Vec::new();
    const LEVER: usize = 6 * HZ;
    const BLIP: usize = LEVER + HZ / 3;
    const ENGAGE: usize = LEVER + HZ * 9 / 10;
    let seconds = if shift { 9 } else { 5 };
    for tick in 0..seconds * HZ {
        if warnings && tick >= HZ && tick % HZ == 0 {
            if let Some(&(key, volume)) = WARNINGS.get(tick / HZ - 1) {
                app.ctx.audio.play_with(key, volume, 0.0);
            }
        }
        if tick == LEVER {
            drive.trip.truck.transmission.clutch = 1.0;
            drive.manual_shift(&mut app.ctx, 8);
            assert!(drive.manual_engage_clunk_pending);
        }
        let truck = &mut drive.trip.truck;
        truck.throttle = match tick {
            t if t < LEVER => truck.hold_throttle(),
            t if t < BLIP => 0.0,
            t if t < ENGAGE => 1.0,
            _ => {
                truck.transmission.clutch = 0.0;
                truck.hold_throttle()
            }
        };
        truck.update(DT);
        drive.update_audio(&mut app.ctx, DT);
        app.ctx.audio.update(DT);
        mix.extend(offline.render(BLOCK));
    }
    if shift {
        assert_eq!(drive.trip.truck.transmission.gear, 8);
        assert!(!drive.manual_engage_clunk_pending);
    }
    assert!(mix.iter().flatten().all(|s| s.is_finite() && s.abs() < 1.0));
    if mode == ListeningMode::Mono {
        assert!(mix.iter().all(|[l, r]| l == r));
    }
    mix
}

#[test]
fn mono_preserves_each_warning_over_a_loaded_engine() {
    let bed = climb_with_cues(ListeningMode::Mono, false, false);
    let mix = climb_with_cues(ListeningMode::Mono, true, false);
    let rate = RATE as usize;
    let difference = |offset: usize| {
        let start = offset * rate;
        let end = start + rate / 3;
        mix[start..end]
            .iter()
            .zip(&bed[start..end])
            .map(|(a, b)| (a[0] - b[0]).powi(2))
            .sum::<f32>()
            / (end - start) as f32
    };
    // Silence or an accidentally muted engine must not pass this check.
    assert!(bed[rate..].iter().any(|f| f[0].abs() > 0.01));
    assert!(difference(0) < 1e-8);
    for (i, (key, _)) in WARNINGS.iter().enumerate() {
        assert!(difference(i + 1) > 1e-6, "{key} missing from the mono mix");
    }
}

#[test]
fn render_climb_warnings_and_manual_downshift_when_requested() {
    let Some(dir) = std::env::var_os("FREIGHT_FATE_AUDIT_DIR") else {
        return;
    };
    let dir = std::path::Path::new(&dir);
    std::fs::create_dir_all(dir).unwrap();
    for mode in [
        ListeningMode::Headphones,
        ListeningMode::Speakers,
        ListeningMode::Mono,
    ] {
        let samples: Vec<_> = climb_with_cues(mode, true, true)
            .into_iter()
            .flatten()
            .map(|x| (x * 32767.0).round() as i16)
            .collect();
        std::fs::write(
            dir.join(format!("climb-{mode:?}.wav")),
            pcm16_wav(&samples, 2, RATE),
        )
        .unwrap();
    }
}
