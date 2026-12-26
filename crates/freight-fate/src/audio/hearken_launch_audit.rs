struct LaunchShift {
    frame: usize,
    gear: i32,
    key: String,
}

#[cfg(test)]
fn capture_automatic_launch(
    audio: &mut crate::audio::AudioEngine,
    model: &str,
    step_frames: usize,
    dt: f64,
    road_bed: bool,
) -> (Vec<[f32; 2]>, Vec<LaunchShift>) {
    use crate::audio::Audio as _;
    use crate::states::driving_updates::{
        shift_recovery_curve, AUTO_BRAKE_DOWNSHIFT_VOLUME, ENGINE_LOAD_SMOOTH_S,
        SHIFT_DISENGAGE_DUCK, SHIFT_END_CLUNK_VOLUME, SHIFT_LOAD_CAP, SHIFT_LOAD_RECOVERY_S,
    };
    use ff_core::models::trucks::{build_truck_specs, NO_UPGRADES};
    use ff_core::sim::turbo::{TurboInput, TurboState, TURBO_FADE_MS, TURBO_SPOOL_KEY};
    use ff_core::sim::vehicle::TruckState;

    let mut truck = TruckState::new(build_truck_specs(model, &NO_UPGRADES));
    let world_mix = audio.hearken().unwrap().powertrain.view().world_mix();
    audio.set_outside_lift(world_mix.road_weather_lift(0.0));
    truck.transmission.automatic = true;
    truck.start_engine();
    truck.set_air_ready(false);
    audio.seed_audition_rng(21);
    let mut turbo = TurboState::default();
    let mut frames = Vec::new();
    let mut shifts = Vec::new();
    let mut render = |audio: &mut crate::audio::AudioEngine| {
        frames.extend(
            audio
                .hearken_mut()
                .unwrap()
                .audio
                .render(step_frames)
                .unwrap(),
        );
    };
    for _ in 0..100 {
        audio.update(dt);
        audio.set_engine_rpm_with(truck.specs.idle_rpm, 0.0);
        render(audio);
    }
    assert!(!audio.engine_starting());
    let mut load = 0.0;
    let mut recovery: f64 = 1.0;
    let mut shifting_before = false;
    let mut braking_downshift = false;
    for tick in 0..440 {
        truck.throttle = if (40..370).contains(&tick) { 0.95 } else { 0.0 };
        truck.brake = if road_bed && tick >= 400 { 0.35 } else { 0.0 };
        let old_gear = truck.transmission.gear;
        if let Some(next_gear) = truck.auto_shift() {
            braking_downshift = old_gear > 0
                && next_gear < old_gear
                && (truck.brake > 0.01 || truck.air_brakes_holding() || truck.velocity_mps <= 0.5);
        }
        truck.update(dt);
        let torque = truck.transmitted_load();
        let shifting = truck.transmission.shifting();
        if shifting_before && !shifting {
            // A single engagement per completed physics shift. Use the
            // gameplay facade so bank preference, shuffle and jitter run.
            let braking = braking_downshift || truck.brake > 0.01 || truck.air_brakes_holding();
            let gain = if braking {
                AUTO_BRAKE_DOWNSHIFT_VOLUME
            } else {
                SHIFT_END_CLUNK_VOLUME
            };
            audio.hearken_mut().unwrap().record_requested_keys(true);
            audio.play_bank_with("vehicle/shift_auto", "vehicle/gear_shift", gain, 0.0);
            let keys = audio.hearken().unwrap().requested_keys();
            audio.hearken_mut().unwrap().record_requested_keys(false);
            assert_eq!(keys.len(), 1, "{model}: expected one shift engagement");
            shifts.push(LaunchShift {
                frame: (100 + tick) * step_frames,
                gear: truck.transmission.gear,
                key: keys[0].clone(),
            });
        }
        shifting_before = shifting;
        let demand = if shifting { truck.throttle } else { torque };
        load += (demand - load) * dt / ENGINE_LOAD_SMOOTH_S;
        recovery = if shifting {
            0.0
        } else {
            (recovery + dt / SHIFT_LOAD_RECOVERY_S).min(1.0)
        };
        let recovered = shift_recovery_curve(recovery);
        let cap = SHIFT_LOAD_CAP + (1.0 - SHIFT_LOAD_CAP) * recovered;
        audio.update(dt);
        audio.set_engine_duck(SHIFT_DISENGAGE_DUCK + (1.0 - SHIFT_DISENGAGE_DUCK) * recovered);
        audio.set_engine_rpm_with(truck.rpm, load.min(cap));
        if road_bed {
            audio.set_road_noise(truck.velocity_mps);
        }
        let boost = turbo.step(TurboInput {
            engine_on: truck.engine_on,
            rpm: truck.rpm,
            idle_rpm: truck.specs.idle_rpm,
            max_rpm: truck.specs.max_rpm,
            throttle: torque,
            hold_throttle: truck.level_cruise_load(),
            shifting,
            clutch_out: truck.transmission.in_neutral(),
            turbo_level: truck.specs.turbo_level,
            window_open: world_mix.turbo_exposure(0.0),
            dt,
        });
        if boost.spool_level > 0.0 {
            audio.start_loop_with(CH_TURBO, TURBO_SPOOL_KEY, boost.spool_level, TURBO_FADE_MS);
            audio.set_loop_rate(CH_TURBO, boost.spool_rate);
        } else {
            audio.stop_loop_with(CH_TURBO, TURBO_FADE_MS);
        }
        if let Some(vol) = boost.blowoff_volume {
            audio.play_with(TURBO_BLOWOFF_KEY, vol, 0.0);
        }
        render(audio);
    }
    assert!(!shifts.is_empty(), "{model}: no completed automatic shift");
    assert!(
        truck.speed_mph() > 5.0 || road_bed,
        "{model}: truck did not launch"
    );
    (frames, shifts)
}

#[test]
fn render_automatic_launch_viewpoints_when_requested() {
    use crate::audio::{Audio as _, AudioEngine};
    use hearken::audio::{GainCurve, PanLaw};
    use std::fmt::Write as _;

    let Some(out_dir) = std::env::var_os("FREIGHT_FATE_AUDIT_DIR") else {
        return;
    };
    let out_dir = std::path::PathBuf::from(out_dir).join("automatic_launch_viewpoints");
    std::fs::create_dir_all(&out_dir).unwrap();

    const RATE: u32 = 48_000;
    const BLOCK: usize = 2_432;
    let dt = BLOCK as f64 / f64::from(RATE);
    let mut expected_shifts = Vec::new();
    let mut map = String::from(
        "Interstate Condo, identical automatic launch and closed cab glass in each mix.\n",
    );
    for (name, view) in [
        ("driver", AudioView::Driver),
        ("hood", AudioView::Hood),
        ("chase", AudioView::Chase),
    ] {
        let mut audio =
            AudioEngine::with_backend(Box::new(HearkenBackend::with_backend(Box::new(
                KiraBackend::offline(RATE)
                    .unwrap()
                    .with_gain_curve(GainCurve::Linear)
                    .with_pan_law(PanLaw::Balance),
            ))));
        audio.select_truck_engine("interstate_condo");
        audio.set_radio_voicing(Some(RadioVoicing {
            window: 0.0,
            cab_speakers: false,
        }));
        audio.set_audio_view(view);
        audio.engine_start_with(true);
        assert_eq!(
            audio.hearken().unwrap().running_bank,
            Some(crate::audio::diesel::Bank::Touring)
        );
        let (frames, shifts) =
            capture_automatic_launch(&mut audio, "interstate_condo", BLOCK, dt, true);
        assert!(frames.iter().flatten().all(|sample| sample.is_finite()));
        let pcm: Vec<_> = frames
            .iter()
            .flatten()
            .map(|sample| (sample.clamp(-1.0, 1.0) * 32767.0) as i16)
            .collect();
        std::fs::write(
            out_dir.join(format!("{name}.wav")),
            ff_core::wav::pcm16_wav(&pcm, 2, RATE),
        )
        .unwrap();
        if view == AudioView::Driver {
            for shift in shifts {
                let t = shift.frame as f64 / f64::from(RATE);
                writeln!(map, "{t:6.3} s  Gear {}  {}", shift.gear, shift.key).unwrap();
                expected_shifts.push((shift.frame, shift.gear, shift.key));
            }
        } else {
            let actual: Vec<_> = shifts
                .into_iter()
                .map(|shift| (shift.frame, shift.gear, shift.key))
                .collect();
            assert_eq!(actual, expected_shifts, "{name}: mismatched shifts");
        }
    }
    std::fs::write(out_dir.join("listening_map.txt"), map).unwrap();
}
