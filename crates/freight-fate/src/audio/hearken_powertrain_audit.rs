use super::*;

#[test]
fn render_audition_wavs_when_requested() {
    use crate::audio::backend::AudioBackend;
    use ff_core::cab_sounds::{
        register_cab_sounds, SWITCH_CRUISE_KEY, SWITCH_DETENT_KEY, SWITCH_RADIO_KEY,
        SWITCH_ROCKER_KEY,
    };
    use ff_core::sim::turbo::{TurboInput, TurboState, TURBO_FADE_MS, TURBO_SPOOL_KEY};

    let Ok(out_dir) = std::env::var("FREIGHT_FATE_AUDIT_DIR") else {
        return;
    };
    let out_dir = std::path::PathBuf::from(out_dir);
    std::fs::create_dir_all(&out_dir).expect("create audit dir");
    register_cab_sounds();

    let sr = 48_000usize;
    // Kira's offline backend returns this block size exactly; using 2400 here
    // leaves a small timing drift in long listening sweeps.
    let step_frames = 2432;
    let dt = step_frames as f64 / sr as f64;

    let write_wav_at = |dir: &std::path::Path, name: &str, frames: &[[f32; 2]]| {
        let mut pcm = Vec::with_capacity(frames.len() * 2);
        for s in frames {
            pcm.push((s[0].clamp(-1.0, 1.0) * 32767.0) as i16);
            pcm.push((s[1].clamp(-1.0, 1.0) * 32767.0) as i16);
        }
        let wav = ff_core::wav::pcm16_wav(&pcm, 2, sr as u32);
        std::fs::write(dir.join(name), wav).expect("write audition wav");
    };
    let write_wav = |name: &str, frames: &[[f32; 2]]| write_wav_at(&out_dir, name, frames);

    let make_truck = |window: f64, model: &str, crank: bool| {
        let mut engine =
            HearkenBackend::with_backend(Box::new(KiraBackend::offline(sr as u32).unwrap()));
        engine.set_radio_voicing(Some(RadioVoicing {
            window,
            cab_speakers: false,
        }));
        engine.select_truck_engine(model);
        engine.engine_start(crank);
        engine.engine_intro_gain.set(1.0);
        engine
    };
    let make_engine = |window| make_truck(window, "rig", false);

    let step_turbo = |engine: &mut HearkenBackend,
                      turbo: &mut TurboState,
                      rpm: f64,
                      throttle: f64,
                      clutch_out: bool,
                      window: f64| {
        let out = turbo.step(TurboInput {
            engine_on: true,
            rpm,
            idle_rpm: 650.0,
            max_rpm: 2100.0,
            throttle,
            hold_throttle: 0.25,
            shifting: false,
            clutch_out,
            turbo_level: 0.85,
            window_open: window,
            dt,
        });
        if out.spool_level > 0.0 {
            engine.start_loop(CH_TURBO, TURBO_SPOOL_KEY, out.spool_level, TURBO_FADE_MS);
            engine.set_loop_rate(CH_TURBO, out.spool_rate);
        } else {
            engine.stop_loop(CH_TURBO, TURBO_FADE_MS);
        }
        if let Some(vol) = out.blowoff_volume {
            engine.play(TURBO_BLOWOFF_KEY, vol, 0.0);
        }
    };

    // 01: idle 1s -> parked free-rev 3s -> loaded pull 3.5s -> lift/blowoff 2.5s (window closed)
    {
        let mut engine = make_engine(0.0);
        let mut turbo = TurboState::default();
        let mut out = Vec::new();
        for tick in 0..200 {
            let t = tick as f64 * dt;
            let (rpm, load, throttle, clutch_out) = if t < 1.0 {
                (650.0, 0.0, 0.0, true)
            } else if t < 4.0 {
                let frac = (t - 1.0) / 3.0;
                (650.0 + 1300.0 * frac, 0.58, 1.0, true)
            } else if t < 7.5 {
                let frac = (t - 4.0) / 3.5;
                (1050.0 + 800.0 * frac, 1.0, 1.0, false)
            } else {
                let frac = ((t - 7.5) / 2.5).min(1.0);
                (1850.0 - 550.0 * frac, 0.0, 0.0, false)
            };
            engine.update(dt);
            engine.set_engine_rpm(rpm, load);
            step_turbo(&mut engine, &mut turbo, rpm, throttle, clutch_out, 0.0);
            out.extend_from_slice(&engine.audio.render(step_frames).unwrap());
        }
        write_wav("01_parked_rev_and_pull_closed.wav", &out);
    }

    // 02: loaded pull 3.5s -> shift blowoff + coast 2.5s (window open)
    {
        let mut engine = make_engine(1.0);
        let mut turbo = TurboState::default();
        let mut out = Vec::new();
        for tick in 0..120 {
            let t = tick as f64 * dt;
            let (rpm, load, throttle) = if t < 3.5 {
                let frac = t / 3.5;
                (1050.0 + 800.0 * frac, 1.0, 1.0)
            } else {
                let frac = ((t - 3.5) / 2.5).min(1.0);
                (1850.0 - 550.0 * frac, 0.0, 0.0)
            };
            engine.update(dt);
            engine.set_engine_rpm(rpm, load);
            step_turbo(&mut engine, &mut turbo, rpm, throttle, false, 1.0);
            out.extend_from_slice(&engine.audio.render(step_frames).unwrap());
        }
        write_wav("02_pull_window_open.wav", &out);
    }

    // 03: engine cruise 1350 RPM with the 4 cab switches one second apart
    {
        let mut engine = make_engine(0.0);
        let mut out = Vec::new();
        for tick in 0..100 {
            match tick {
                15 => engine.play(SWITCH_ROCKER_KEY, 0.52, 0.0),
                35 => engine.play(SWITCH_DETENT_KEY, 0.50, 0.0),
                55 => engine.play(SWITCH_CRUISE_KEY, 0.50, 0.0),
                75 => engine.play(SWITCH_RADIO_KEY, 0.48, 0.0),
                _ => {}
            }
            engine.update(dt);
            engine.set_engine_rpm(1350.0, 0.35);
            out.extend_from_slice(&engine.audio.render(step_frames).unwrap());
        }
        write_wav("03_cab_switches_over_engine.wav", &out);
    }

    // 03b: a steady selected rig, so the truck-specific bus can be heard
    // closed -> open -> closed without an RPM or load change masking it.
    {
        let mut engine = make_truck(0.0, "rig", false);
        let mut out = Vec::new();
        for tick in 0..120 {
            let window = if tick < 40 {
                0.0
            } else if tick < 80 {
                1.0
            } else {
                0.0
            };
            engine.set_radio_voicing(Some(RadioVoicing {
                window,
                cab_speakers: false,
            }));
            engine.update(dt);
            engine.set_engine_rpm(1_350.0, 0.35);
            out.extend_from_slice(&engine.audio.render(step_frames).unwrap());
        }
        write_wav("03b_rig_diesel_window_closed_open_closed.wav", &out);
    }

    // Physics-driven listening pass, isolated from road noise and speech.
    for (label, model) in [
        ("fleet", "rig"),
        ("classic", "old_longnose"),
        ("city", "trainer_day_cab"),
        ("yard", "yard_mule"),
        ("mountain", "mountain_spec_hauler"),
        ("aero", "aero_cruiser"),
        ("heavy", "heavy_hauler"),
    ] {
        use ff_core::models::trucks::{build_truck_specs, NO_UPGRADES};
        use ff_core::sim::vehicle::TruckState;
        let mut truck = TruckState::new(build_truck_specs(model, &NO_UPGRADES));
        truck.transmission.automatic = true;
        truck.start_engine();
        truck.set_air_ready(false);
        let mut engine = make_truck(0.0, model, true);
        assert!(engine.running_bank.is_some());
        assert!(engine.engine_ignition.starter().is_some());
        let mut turbo = TurboState::default();
        let mut out = Vec::new();
        for _ in 0..100 {
            engine.update(dt);
            engine.set_engine_rpm(truck.specs.idle_rpm, 0.0);
            out.extend_from_slice(&engine.audio.render(step_frames).unwrap());
        }
        assert!(engine.engine_ignition.starter().is_none());
        let mut load = 0.0;
        let mut recovery: f64 = 1.0;
        for tick in 0..440 {
            use crate::states::driving_updates::{
                shift_recovery_curve, ENGINE_LOAD_SMOOTH_S, SHIFT_DISENGAGE_DUCK, SHIFT_LOAD_CAP,
                SHIFT_LOAD_RECOVERY_S,
            };
            truck.throttle = if (40..370).contains(&tick) { 0.95 } else { 0.0 };
            truck.auto_shift();
            truck.update(dt);
            let torque = truck.transmitted_load();
            let shifting = truck.transmission.shifting();
            let demand = if shifting { truck.throttle } else { torque };
            load += (demand - load) * dt / ENGINE_LOAD_SMOOTH_S;
            recovery = if shifting {
                0.0
            } else {
                (recovery + dt / SHIFT_LOAD_RECOVERY_S).min(1.0)
            };
            let recovered = shift_recovery_curve(recovery);
            let cap = SHIFT_LOAD_CAP + (1.0 - SHIFT_LOAD_CAP) * recovered;
            engine.update(dt);
            engine.set_engine_duck(SHIFT_DISENGAGE_DUCK + (1.0 - SHIFT_DISENGAGE_DUCK) * recovered);
            engine.set_engine_rpm(truck.rpm, load.min(cap));
            let boost = turbo.step(TurboInput {
                engine_on: truck.engine_on,
                rpm: truck.rpm,
                idle_rpm: truck.specs.idle_rpm,
                max_rpm: truck.specs.max_rpm,
                throttle: torque,
                hold_throttle: truck.holding_load(),
                shifting,
                clutch_out: truck.transmission.in_neutral(),
                turbo_level: truck.specs.turbo_level,
                window_open: 0.0,
                dt,
            });
            if boost.spool_level > 0.0 {
                engine.start_loop(CH_TURBO, TURBO_SPOOL_KEY, boost.spool_level, TURBO_FADE_MS);
                engine.set_loop_rate(CH_TURBO, boost.spool_rate);
            } else {
                engine.stop_loop(CH_TURBO, TURBO_FADE_MS);
            }
            if let Some(vol) = boost.blowoff_volume {
                engine.play(TURBO_BLOWOFF_KEY, vol, 0.0);
            }
            out.extend_from_slice(&engine.audio.render(step_frames).unwrap());
        }
        assert!(truck.speed_mph() > 5.0);
        let launch_name = if model == "heavy_hauler" {
            "04_diesel_launch.wav".to_string()
        } else {
            format!("diesel_{label}_physical_launch.wav")
        };
        write_wav(&launch_name, &out);
        let mut idle_stop = Vec::new();
        for _ in 0..20 {
            engine.update(dt);
            engine.set_engine_rpm(truck.specs.idle_rpm, 0.0);
            idle_stop.extend_from_slice(&engine.audio.render(step_frames).unwrap());
        }
        engine.engine_stop(true);
        for _ in 0..60 {
            engine.update(dt);
            idle_stop.extend_from_slice(&engine.audio.render(step_frames).unwrap());
        }
        write_wav(&format!("diesel_{label}_idle_stop.wav"), &idle_stop);
        assert!(engine.running_bank.is_none() && engine.engine_bands.is_empty());

        // Isolate the generated recordings at every crossover. No turbo,
        // release, gear effects or road layer can hide a rough handoff.
        let mut solo = make_truck(0.0, model, false);
        let mut sweep = Vec::new();
        let idle = truck.specs.idle_rpm;
        let governed = truck.specs.max_rpm;
        for tick in 0..400 {
            let t = tick as f64 * dt;
            let rise = ((t - 1.5) / 10.0).clamp(0.0, 1.0);
            let fall = ((t - 12.5) / 6.0).clamp(0.0, 1.0);
            let rpm = idle + (governed - idle) * (rise - fall);
            let load = ((t - 1.0) / 1.5).clamp(0.0, 1.0) * ((12.5 - t) / 0.5).clamp(0.0, 1.0);
            solo.update(dt);
            solo.set_engine_rpm(rpm, load);
            sweep.extend_from_slice(&solo.audio.render(step_frames).unwrap());
        }
        if model == "heavy_hauler" {
            write_wav("05_engine_only.wav", &sweep);
        }
        write_wav(&format!("diesel_{label}_rpm_sweep.wav"), &sweep);
    }

    if std::env::var("FREIGHT_FATE_ALL_TRUCKS").as_deref() == Ok("1") {
        use ff_core::models::trucks::{build_truck_specs, NO_UPGRADES, TRUCK_CATALOG};
        let all_dir = out_dir.join("all_trucks");
        std::fs::create_dir_all(&all_dir).expect("create all-trucks audit dir");
        for model in TRUCK_CATALOG.keys() {
            let mut engine = make_truck(0.0, model, true);
            assert!(engine.running_bank.is_some() && engine.engine_bands.len() == 5);
            let specs = build_truck_specs(model, &NO_UPGRADES);
            let idle = specs.idle_rpm;
            let governed = specs.max_rpm;
            let mut frames = Vec::new();
            let mut render = |rpm: f64, load: f64| {
                engine.update(dt);
                engine.set_engine_rpm(rpm, load);
                frames.extend_from_slice(&engine.audio.render(step_frames).unwrap());
            };
            for _ in 0..((5.0 / dt).ceil() as usize) {
                render(idle, 0.0);
            }
            for tick in 0..((10.0 / dt).ceil() as usize) {
                let t = tick as f64 / (10.0 / dt).ceil();
                render(idle + (governed - idle) * t, 0.75);
            }
            for _ in 0..((1.0 / dt).ceil() as usize) {
                render(governed, 0.75);
            }
            for tick in 0..((6.0 / dt).ceil() as usize) {
                let t = tick as f64 / (6.0 / dt).ceil();
                render(governed + (idle - governed) * t, 0.0);
            }
            for _ in 0..((2.0 / dt).ceil() as usize) {
                render(idle, 0.0);
            }
            engine.engine_stop(true);
            for _ in 0..((3.0 / dt).ceil() as usize) {
                engine.update(dt);
                frames.extend_from_slice(&engine.audio.render(step_frames).unwrap());
            }
            assert!(frames
                .iter()
                .flatten()
                .all(|sample| sample.is_finite() && sample.abs() <= 1.0));
            write_wav_at(&all_dir, &format!("{model}.wav"), &frames);
        }
    }

    // One offline progression pass for listening to the weather state
    // changes and the one-shot thunder without a road or speech layer.
    {
        let mut engine = make_engine(0.0);
        engine.engine_stop(false);
        let mut out = Vec::new();
        let phases = [
            ("weather/rain_light", 0.25),
            ("weather/rain_heavy", 0.85),
            ("weather/rain_heavy", 1.0),
            ("weather/rain_ice", 0.55),
            ("weather/snow_wind", 0.75),
        ];
        for (index, (key, level)) in phases.into_iter().enumerate() {
            engine.start_loop(CH_WEATHER, key, level, 1200);
            engine.start_loop(CH_WEATHER, key, level * 0.98, 1200);
            engine.start_loop(CH_WEATHER_B, "weather/wind", level * 0.7, 1500);
            if index == 4 {
                engine.stop_loop(CH_RAIN_GLASS, 900);
            } else {
                let glass_key = match index {
                    0 => "cab/rain_glass_light",
                    1 => "cab/rain_glass_medium",
                    2 => "cab/rain_glass_heavy",
                    _ => "cab/rain_glass_ice",
                };
                engine.start_loop(CH_RAIN_GLASS, glass_key, level * 0.65, 900);
            }
            if index == 2 {
                engine.play("weather/thunder", 0.8, 0.0);
            }
            for _ in 0..100 {
                engine.update(dt);
                out.extend_from_slice(&engine.audio.render(step_frames).unwrap());
            }
        }
        engine.stop_loop(CH_WEATHER, 1200);
        engine.stop_loop(CH_WEATHER_B, 1500);
        engine.stop_loop(CH_RAIN_GLASS, 900);
        for _ in 0..40 {
            engine.update(dt);
            out.extend_from_slice(&engine.audio.render(step_frames).unwrap());
        }
        write_wav(
            "weather_progression_dry_light_heavy_ice_thunder_snow.wav",
            &out,
        );
    }

    // Controls are routed through the production AudioEngine facade here,
    // rather than calling HearkenBackend directly. This keeps the
    // per-truck optional recordings audible in the same rain/engine bed.
    {
        use crate::audio::{Audio as _, AudioEngine};
        let backend = make_truck(0.0, "heavy_hauler", false);
        let mut facade = AudioEngine::with_backend(Box::new(backend));
        facade.select_truck_engine("heavy_hauler");
        facade.set_weather_with(Some("weather/rain_heavy"), 0.8);
        facade.start_loop_with(CH_RAIN_GLASS, "cab/rain_glass_medium", 0.52, 900);
        let mut out = Vec::new();
        for tick in 0..180 {
            if tick == 60 {
                facade.play_with(SWITCH_ROCKER_KEY, 0.52, 0.0);
            } else if tick == 80 {
                facade.play_with(SWITCH_DETENT_KEY, 0.50, 0.0);
            } else if tick == 100 {
                facade.play_with(SWITCH_CRUISE_KEY, 0.50, 0.0);
            } else if tick == 120 {
                facade.play_with(SWITCH_RADIO_KEY, 0.48, 0.0);
            }
            facade.set_engine_rpm_with(1350.0, 0.35);
            facade.update(dt);
            let frames = facade
                .hearken_mut()
                .expect("offline audition backend")
                .audio
                .render(step_frames)
                .unwrap();
            out.extend_from_slice(&frames);
        }
        facade.set_weather_with(None, 0.0);
        write_wav("controls_heavy_in_rain_routed.wav", &out);
    }

    // A/B the short cab response around the bright engine, turbo and rain
    // bed: closed glass, open window, then closed again.
    {
        let mut engine = make_truck(0.0, "heavy_hauler", false);
        let mut turbo = TurboState::default();
        engine.start_loop(CH_WEATHER, "weather/rain_heavy", 0.8, 1200);
        engine.start_loop(CH_RAIN_GLASS, "cab/rain_glass_heavy", 0.55, 900);
        let mut out = Vec::new();
        for tick in 0..240 {
            let window = if tick < 40 {
                0.0
            } else if tick < 80 {
                f64::from(tick - 40) / 40.0
            } else if tick < 160 {
                1.0
            } else if tick < 200 {
                1.0 - f64::from(tick - 160) / 40.0
            } else {
                0.0
            };
            engine.set_radio_voicing(Some(RadioVoicing {
                window,
                cab_speakers: false,
            }));
            engine.update(dt);
            engine.set_engine_rpm(1350.0, 0.35);
            step_turbo(&mut engine, &mut turbo, 1350.0, 0.55, false, window);
            out.extend_from_slice(&engine.audio.render(step_frames).unwrap());
        }
        engine.stop_loop(CH_WEATHER, 1200);
        engine.stop_loop(CH_RAIN_GLASS, 900);
        write_wav("cab_window_ab_closed_open_closed.wav", &out);
    }
}

#[test]
fn render_cab_recording_auditions_when_requested() {
    use std::fmt::Write as _;

    use crate::audio::hearken_clips::FfClips;
    use crate::audio::{
        Audio as _, AudioEngine, VolumeUpdate, CH_APU, CH_APU_TRANSITION, CH_REEFER_ENGAGE,
    };
    use crate::states::driving_updates::cab::equipment::CabEquipmentAudio;
    use crate::states::driving_updates::cab::sync_windshield_sound;
    use ff_core::sim::cab::{CabState, FanSpeed, Wipers};
    use ff_core::sim::vehicle::TruckState;
    use ff_core::sim::weather::WeatherKind;
    use hearken::audio::{GainCurve, PanLaw};

    let Ok(out_dir) = std::env::var("FREIGHT_FATE_AUDIT_DIR") else {
        return;
    };
    let out_dir = std::path::PathBuf::from(out_dir);
    std::fs::create_dir_all(&out_dir).expect("create audit dir");
    ff_core::cab_sounds::register_cab_sounds();

    const SAMPLE_RATE: u32 = 48_000;
    const BLOCK: usize = 2432;
    let dt = BLOCK as f64 / f64::from(SAMPLE_RATE);
    let new_audio = || {
        AudioEngine::with_backend(Box::new(HearkenBackend::with_backend(Box::new(
            KiraBackend::offline(SAMPLE_RATE)
                .expect("open offline Kira")
                .with_gain_curve(GainCurve::Linear)
                .with_pan_law(PanLaw::Balance),
        ))))
    };
    let render = |audio: &mut AudioEngine, out: &mut Vec<[f32; 2]>| {
        audio.update(dt);
        let frames = audio
            .hearken_mut()
            .expect("offline audition backend")
            .audio
            .render(BLOCK)
            .expect("render audition block");
        out.extend_from_slice(&frames);
    };
    let write_wav = |name: &str, frames: &[[f32; 2]]| {
        let pcm = frames
            .iter()
            .flatten()
            .map(|sample| (sample.clamp(-1.0, 1.0) * 32767.0) as i16)
            .collect::<Vec<_>>();
        let wav = ff_core::wav::pcm16_wav(&pcm, 2, SAMPLE_RATE);
        std::fs::write(out_dir.join(name), wav).expect("write audition wav");
    };
    let add_interval = |map: &mut String, start: usize, end: usize, label: &str| {
        let seconds = |frames: usize| frames as f64 / f64::from(SAMPLE_RATE);
        writeln!(
            map,
            "{:.2} to {:.2} s  {label}",
            seconds(start),
            seconds(end)
        )
        .unwrap();
    };
    for key in [
        "cab/blower",
        "cab/blade_wet_low_a",
        "cab/blade_wet_low_b",
        "cab/blade_wet_high_a",
        "cab/blade_wet_high_b",
        "cab/blade_dry_low_a",
        "cab/blade_dry_low_b",
        "cab/blade_dry_high_a",
        "cab/blade_dry_high_b",
        "vehicle/apu_diesel",
        "vehicle/apu_start",
        "vehicle/apu_stop",
        "vehicle/reefer_unit",
        "vehicle/reefer_compressor",
        "vehicle/reefer_engage",
    ] {
        assert!(
            FfClips::sfx(key).is_some(),
            "missing audition recording {key}"
        );
    }

    let mut audio = new_audio();
    let mut truck = TruckState {
        fuel_gal: 100.0,
        trailer_attached: true,
        cargo_kg: 10_000.0,
        ambient_temp_c: 30.0,
        ..TruckState::default()
    };
    audio.hearken_mut().unwrap().record_requested_keys(true);
    let mut equipment = CabEquipmentAudio::default();
    let mut time_map = String::from("cab_parked_power.wav (tractor off)\n");
    let mut frames = Vec::new();
    for (blocks, apu, fan, reefer, thermal, sfx, label) in [
        (20, false, FanSpeed::Off, false, 0.0, 0.8, "Silent"),
        (
            60,
            true,
            FanSpeed::Off,
            false,
            0.0,
            0.8,
            "APU cranks, then steady idle enters about 1.05 s later",
        ),
        (
            40,
            true,
            FanSpeed::Low,
            false,
            0.0,
            0.8,
            "Blower low over APU",
        ),
        (
            40,
            true,
            FanSpeed::Medium,
            false,
            0.0,
            0.8,
            "Blower medium over APU",
        ),
        (
            40,
            true,
            FanSpeed::High,
            false,
            0.0,
            0.8,
            "Blower high over APU",
        ),
        (
            40,
            true,
            FanSpeed::Off,
            false,
            0.0,
            0.8,
            "Blower off, APU alone",
        ),
        (30, false, FanSpeed::Off, false, 0.0, 0.8, "APU winds down"),
        (
            60,
            false,
            FanSpeed::Off,
            true,
            0.0,
            0.8,
            "Reefer holding at setpoint",
        ),
        (
            70,
            false,
            FanSpeed::Off,
            true,
            4000.0,
            0.8,
            "Reefer contactor engages, then compressor runs",
        ),
        (
            40,
            false,
            FanSpeed::Off,
            true,
            0.0,
            0.0,
            "Sound effects muted during cooling",
        ),
        (
            40,
            false,
            FanSpeed::Off,
            true,
            0.0,
            0.8,
            "Sound effects restored during cooling",
        ),
        (
            50,
            false,
            FanSpeed::Off,
            true,
            2000.0,
            0.8,
            "Compressor fades out at setpoint, reefer holding",
        ),
        (
            50,
            false,
            FanSpeed::Off,
            false,
            0.0,
            0.8,
            "Reefer fades out",
        ),
    ] {
        if apu != truck.apu_on {
            if apu {
                assert!(truck.start_apu());
            } else {
                truck.stop_apu();
            }
            equipment.apu_switched(&mut audio, apu);
        }
        truck.set_cargo_needs_reefer(reefer);
        truck.advance_hotel_power(0.0, thermal);
        if audio.sfx_volume() != sfx {
            audio.set_volumes(&VolumeUpdate {
                sfx: Some(sfx),
                ..VolumeUpdate::default()
            });
        }
        let start = frames.len();
        for block in 0..blocks {
            equipment.sync(&mut audio, &truck, fan, dt);
            if label.starts_with("APU cranks") {
                let apu_idle = audio.hearken().unwrap().loop_sound(CH_APU);
                if block == 10 {
                    assert!(
                        apu_idle.is_none(),
                        "steady APU leaked under the initial crank"
                    );
                }
                if block == 24 {
                    assert!(apu_idle.is_some(), "steady APU missed the crank handoff");
                }
            }
            render(&mut audio, &mut frames);
        }
        if sfx == 0.0 {
            assert!(frames[frames.len() - BLOCK..]
                .iter()
                .flatten()
                .all(|sample| sample.abs() < 1e-6));
        }
        add_interval(&mut time_map, start, frames.len(), label);
    }
    let requests = |audio: &AudioEngine, key: &str| {
        audio
            .hearken()
            .unwrap()
            .requested_keys()
            .iter()
            .filter(|played| played.as_str() == key)
            .count()
    };
    assert_eq!(requests(&audio, "vehicle/apu_start"), 1);
    assert_eq!(requests(&audio, "vehicle/apu_stop"), 1);
    assert_eq!(requests(&audio, "vehicle/reefer_engage"), 1);
    assert!(audio
        .hearken()
        .unwrap()
        .loop_sound(CH_REEFER_ENGAGE)
        .is_none());

    let start = frames.len();
    assert!(truck.start_apu());
    equipment.apu_switched(&mut audio, true);
    for _ in 0..5 {
        equipment.sync(&mut audio, &truck, FanSpeed::Off, dt);
        render(&mut audio, &mut frames);
    }
    let crank = audio
        .hearken()
        .unwrap()
        .loop_sound(CH_APU_TRANSITION)
        .unwrap();
    truck.stop_apu();
    equipment.apu_switched(&mut audio, false);
    assert!(!audio.hearken().unwrap().pool().is_playing(crank));
    assert_eq!(requests(&audio, "vehicle/apu_stop"), 1);
    for _ in 0..20 {
        equipment.sync(&mut audio, &truck, FanSpeed::Off, dt);
        render(&mut audio, &mut frames);
    }
    assert!(audio.hearken().unwrap().loop_sound(CH_APU).is_none());
    add_interval(
        &mut time_map,
        start,
        frames.len(),
        "Abort before the APU catches",
    );

    let start = frames.len();
    assert!(truck.start_apu());
    equipment.apu_switched(&mut audio, true);
    for _ in 0..5 {
        equipment.sync(&mut audio, &truck, FanSpeed::Off, dt);
        render(&mut audio, &mut frames);
    }
    // A menu silences world audio. Rejoining the powered cab starts its
    // steady loop, even though the listening position left during the crank.
    audio.stop_world();
    equipment.suspend(&mut audio);
    for _ in 0..10 {
        render(&mut audio, &mut frames);
    }
    for _ in 0..30 {
        equipment.sync(&mut audio, &truck, FanSpeed::Off, dt);
        render(&mut audio, &mut frames);
    }
    assert_eq!(requests(&audio, "vehicle/apu_start"), 3);
    assert!(audio.hearken().unwrap().loop_sound(CH_APU).is_some());
    assert!(audio
        .hearken()
        .unwrap()
        .loop_sound(CH_APU_TRANSITION)
        .is_none());
    add_interval(
        &mut time_map,
        start,
        frames.len(),
        "Interrupt the crank and rejoin the powered cab with no replay",
    );
    write_wav("cab_parked_power.wav", &frames);

    let mut audio = new_audio();
    audio.select_truck_engine("rig");
    audio.set_radio_voicing(Some(RadioVoicing {
        window: 0.0,
        cab_speakers: false,
    }));
    audio.engine_start_with(false);
    audio.set_engine_rpm_with(1350.0, 0.35);
    let mut cab = CabState::for_outside(Some(18.0), true);
    audio.set_outside_lift(cab.outside_lift());
    frames.clear();
    time_map.push_str("\ncab_wipers_over_rain_and_engine.wav\n");
    for (blocks, weather, wipers, label) in [
        (
            55,
            WeatherKind::HeavyRain,
            Wipers::Off,
            "Rain and running engine before wipers",
        ),
        (120, WeatherKind::HeavyRain, Wipers::Low, "Wet low wipers"),
        (90, WeatherKind::HeavyRain, Wipers::High, "Wet high wipers"),
        (
            45,
            WeatherKind::Clear,
            Wipers::Off,
            "Rain fades, engine alone",
        ),
        (90, WeatherKind::Clear, Wipers::Low, "Dry low wipers"),
        (90, WeatherKind::Clear, Wipers::High, "Dry high wipers"),
        (
            35,
            WeatherKind::Clear,
            Wipers::Off,
            "Last pass completes, engine alone",
        ),
    ] {
        let start = frames.len();
        cab.set_wipers(wipers);
        if weather == WeatherKind::Clear {
            cab.set_windshield_clarity(1.0);
        }
        for _ in 0..blocks {
            audio.set_weather((weather == WeatherKind::HeavyRain).then_some("weather/rain_heavy"));
            let step = cab.step_windshield(weather, 23.0, Some(18.0), true, true, dt);
            sync_windshield_sound(&mut audio, &cab, weather, step);
            render(&mut audio, &mut frames);
        }
        add_interval(&mut time_map, start, frames.len(), label);
    }
    write_wav("cab_wipers_over_rain_and_engine.wav", &frames);
    std::fs::write(out_dir.join("cab_audition_times.txt"), time_map).expect("write cab audit map");
}

#[test]
fn render_highway_background_audition_when_requested() {
    use std::fmt::Write as _;

    use crate::audio::hearken_clips::FfClips;
    use crate::audio::tire_bed::TireBed;
    use crate::audio::{Audio as _, AudioEngine};
    use crate::states::driving_traffic_sounds::{freeway_bed_target, sync_freeway_bed};
    use ff_core::sim::cab::CabState;
    use ff_core::sim::weather::{effects, WeatherKind};

    let Ok(out_dir) = std::env::var("FREIGHT_FATE_AUDIT_DIR") else {
        return;
    };
    let out_dir = std::path::PathBuf::from(out_dir);
    std::fs::create_dir_all(&out_dir).expect("create audit dir");
    for key in [
        "vehicle/asphalt",
        "vehicle/tread_hum",
        "vehicle/tire_spray",
        "traffic/distant_freeway",
    ] {
        assert!(
            FfClips::sfx(key).is_some(),
            "missing audition recording {key}"
        );
    }
    const SAMPLE_RATE: u32 = 48_000;
    const BLOCK: usize = 2432;
    let dt = BLOCK as f64 / f64::from(SAMPLE_RATE);
    let backend = HearkenBackend::with_backend(Box::new(
        KiraBackend::offline(SAMPLE_RATE).expect("open offline Kira"),
    ));
    let mut audio = AudioEngine::with_backend(Box::new(backend));
    audio.select_truck_engine("rig");
    audio.engine_start_with(false);

    let mut tire_bed = TireBed::default();
    let mut traffic_gain = 0.0;
    let mut cab = CabState::for_outside(Some(18.0), true);
    let mut frames = Vec::new();
    let mut timeline = String::new();
    let mut seconds = 0.0;
    let mut previous_speed = 0.0;
    for (blocks, speed, rpm, weather, presence, window_up, pan, label) in [
        (
            50,
            0.0,
            1450.0,
            WeatherKind::Clear,
            0.0,
            true,
            0.0,
            "Parked engine rev, no rolling tires",
        ),
        (
            90,
            29.0576,
            1250.0,
            WeatherKind::Clear,
            0.2,
            true,
            0.0,
            "Pull away to 65 mph, sparse distant traffic",
        ),
        (
            70,
            29.0576,
            1400.0,
            WeatherKind::Clear,
            0.2,
            true,
            -0.35,
            "Hold road speed, change RPM and move left in lane",
        ),
        (
            100,
            29.0576,
            1400.0,
            WeatherKind::HeavyRain,
            0.2,
            true,
            0.35,
            "Rain and tire spray build, shift right in lane",
        ),
        (
            100,
            29.0576,
            1400.0,
            WeatherKind::HeavyRain,
            0.85,
            false,
            0.0,
            "Window opens and distant traffic thickens",
        ),
        (
            165,
            29.0576,
            1400.0,
            WeatherKind::Clear,
            0.85,
            false,
            0.0,
            "Rain ends and the road gradually dries",
        ),
        (
            90,
            0.0,
            650.0,
            WeatherKind::Clear,
            0.85,
            true,
            0.0,
            "Come to a stop, only engine and distant traffic continue",
        ),
    ] {
        if cab.window_open() == window_up {
            cab.toggle_window();
        }
        let start = seconds;
        for block in 0..blocks {
            let amount = (f64::from(block + 1) / 50.0).min(1.0);
            let actual = previous_speed + (speed - previous_speed) * amount;
            audio.set_engine_rpm_with(rpm, 0.30);
            cab.step(dt);
            let lift = cab.outside_lift();
            audio.set_outside_lift(lift);
            audio.set_radio_voicing(Some(RadioVoicing {
                window: cab.glass(),
                cab_speakers: false,
            }));
            let weather = effects(weather);
            audio.set_weather(weather.sound);
            tire_bed.sync(&mut audio, actual, weather, 1.0, lift, dt);
            audio.set_loop_pan(CH_ROAD, pan);
            sync_freeway_bed(
                &mut audio,
                &mut traffic_gain,
                freeway_bed_target(presence, None),
                dt,
            );
            audio.update(dt);
            let block = audio
                .hearken_mut()
                .expect("offline backend")
                .audio
                .render(BLOCK)
                .unwrap();
            frames.extend_from_slice(&block);
            seconds = frames.len() as f64 / f64::from(SAMPLE_RATE);
        }
        previous_speed = speed;
        writeln!(timeline, "{start:.2} to {seconds:.2} s  {label}").unwrap();
    }
    let pcm = frames
        .iter()
        .flatten()
        .map(|sample| (sample.clamp(-1.0, 1.0) * 32767.0) as i16)
        .collect::<Vec<_>>();
    let wav = ff_core::wav::pcm16_wav(&pcm, 2, SAMPLE_RATE);
    std::fs::write(out_dir.join("highway_background.wav"), wav).expect("write highway audition");
    std::fs::write(out_dir.join("highway_background_times.txt"), timeline)
        .expect("write highway audit map");
}
