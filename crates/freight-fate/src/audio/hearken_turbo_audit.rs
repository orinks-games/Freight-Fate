use ff_core::models::trucks::{build_truck_specs, NO_UPGRADES};
use ff_core::sim::turbo::{TurboInput, TurboState};
use ff_core::sim::vehicle::TruckState;
use hearken::audio::{GainCurve, KiraBackend, PanLaw};

use super::*;
use crate::audio::diesel::AUDITION_BANKS;
use crate::audio::{Audio as _, AudioEngine, AudioView, RadioVoicing};

#[test]
fn render_turbo_family_pulls_when_requested() {
    let Some(out_dir) = std::env::var_os("FREIGHT_FATE_AUDIT_DIR") else {
        return;
    };
    let out_dir = std::path::PathBuf::from(out_dir).join("turbo_family_pulls");
    std::fs::create_dir_all(&out_dir).expect("create turbo audit directory");
    const TRAINER: (&str, &str, Bank) = ("trainer_no_turbo", "trainer_day_cab", Bank::City);
    for (family, truck, bank) in AUDITION_BANKS.into_iter().chain([TRAINER]) {
        let truck = if family == "city" {
            "dock_hopper"
        } else {
            truck
        };
        let frames = capture_pull(truck, bank);
        let pcm = frames
            .into_iter()
            .flatten()
            .map(|sample| {
                assert!(sample.is_finite(), "{family}");
                (sample.clamp(-1.0, 1.0) * 32_767.0) as i16
            })
            .collect::<Vec<_>>();
        std::fs::write(
            out_dir.join(format!("{family}.wav")),
            ff_core::wav::pcm16_wav(&pcm, 2, RATE),
        )
        .expect("write turbo audit WAV");
    }
}

const RATE: u32 = 48_000;
// A 40 ms step and a whole number of Kira's offline render blocks.
const BLOCK: usize = 1_920;

fn capture_pull(model: &str, bank: Bank) -> Vec<[f32; 2]> {
    let mut audio = AudioEngine::with_backend(Box::new(HearkenBackend::with_backend(Box::new(
        KiraBackend::offline(RATE)
            .unwrap()
            .with_gain_curve(GainCurve::Linear)
            .with_pan_law(PanLaw::Balance),
    ))));
    audio.select_truck_engine(model);
    audio.set_radio_voicing(Some(RadioVoicing {
        window: 0.0,
        cab_speakers: false,
    }));
    audio.set_audio_view(AudioView::Hood);
    audio.engine_start_with(false);
    assert_eq!(audio.hearken().unwrap().running_bank, Some(bank), "{model}");

    let mut truck = TruckState::new(build_truck_specs(model, &NO_UPGRADES));
    truck.start_engine();
    truck.set_air_ready(false);
    truck.transmission.gear = 9;
    truck.grade = 0.005;
    let rpm = truck.specs.idle_rpm + 0.68 * (truck.specs.max_rpm - truck.specs.idle_rpm);
    truck.rpm = rpm;
    truck.velocity_mps = rpm * std::f64::consts::TAU * truck.specs.wheel_radius_m
        / (60.0 * truck.transmission.drive_ratio());

    let mut turbo = TurboState::default();
    let dt = BLOCK as f64 / f64::from(RATE);
    let exposure = AudioView::Hood.world_mix().turbo_exposure(0.0);
    let mut frames = Vec::with_capacity(12 * RATE as usize);
    let mut releases = 0;
    let mut peak_spool: f64 = 0.0;
    let mut recovery_spool: f64 = 0.0;
    for frame in 0..300 {
        truck.throttle = match frame {
            0..25 => truck.hold_throttle(),
            25..150 => 1.0,
            150..200 => 0.0,
            _ => 1.0,
        };
        truck.update(dt);
        let load = truck.transmitted_load();
        let boost = turbo.step(TurboInput {
            engine_on: truck.engine_on,
            rpm: truck.rpm,
            idle_rpm: truck.specs.idle_rpm,
            max_rpm: truck.specs.max_rpm,
            throttle: load,
            hold_throttle: truck.level_cruise_load(),
            shifting: false,
            clutch_out: false,
            turbo_level: truck.specs.turbo_level,
            window_open: exposure,
            dt,
        });
        audio.update(dt);
        audio.set_engine_rpm_with(truck.rpm, load);
        peak_spool = peak_spool.max(boost.spool_level);
        if frame >= 200 {
            recovery_spool = recovery_spool.max(boost.spool_level);
        }
        if boost.spool_level > 0.0 {
            audio.start_loop_with(CH_TURBO, TURBO_SPOOL_KEY, boost.spool_level, TURBO_FADE_MS);
            audio.set_loop_rate(CH_TURBO, boost.spool_rate);
        } else {
            audio.stop_loop_with(CH_TURBO, TURBO_FADE_MS);
        }
        if let Some(volume) = boost.blowoff_volume {
            releases += 1;
            audio.play_with(TURBO_BLOWOFF_KEY, volume, 0.0);
        }
        frames.extend(audio.hearken_mut().unwrap().audio.render(BLOCK).unwrap());
    }
    let has_turbo = truck.specs.turbo_level > 0.0;
    assert_eq!(
        releases,
        usize::from(has_turbo),
        "{model}: release count, peak spool {peak_spool}"
    );
    assert_eq!(peak_spool > 0.0, has_turbo, "{model}: first pull");
    assert_eq!(recovery_spool > 0.0, has_turbo, "{model}: recovery pull");
    assert_eq!(frames.len(), 12 * RATE as usize);
    frames
}
