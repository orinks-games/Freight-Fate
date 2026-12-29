//! The Hearken backend behind the facade: the backend-generic tests of
//! `audio_backends.rs`, `audio_backend_cues.rs` and `audio_loops.rs`, run
//! over Hearken's recording backend and asserted on the calls it saw.
//!
//! They were written beside BASS versions that skipped on a machine without
//! the library; these run everywhere. Where a BASS test read a channel
//! attribute, this one reads the mix the pool sent; where it read
//! `requested_keys`, the list is the one BASS's code asked for, in the same
//! order, because the swap was meant to be invisible to the game.

use ff_core::lane_guide_tone::{register_lane_guide_tone, LANE_GUIDE_TONE_KEY};
use freight_fate::audio::hearken_clips::clip_sample_rate;
use freight_fate::audio::*;
use hearken::audio::{Call, LoopRegion};

use crate::audio_support::{
    audio_lock, hearken_rig, shipped_sounds, sine_wav, stereo_engine_band_count,
    stereo_engine_loops, stereo_ladder, HearkenRig,
};

/// Every facade call must be safe on this backend too.
fn exercise(a: &mut AudioEngine) {
    a.play("ui/menu_select");
    a.play("nonexistent/sound");
    a.set_engine_pan(0.5);
    a.engine_start();
    a.set_engine_pan(0.0);
    a.set_engine_rpm_with(1500.0, 0.5);
    a.set_engine_rpm_with(2200.0, 1.0);
    a.set_road_noise(20.0);
    a.set_road_noise(0.0);
    a.set_weather_with(Some("weather/rain_light"), 0.8);
    a.set_weather(None);
    a.set_wind(0.5);
    a.set_ambient_with(Some("ambient/truck_stop"), 0.4);
    a.play_music("menu_theme");
    a.play_music("open_road");
    a.play_music("not_a_track");
    a.set_volumes(&VolumeUpdate::default().master(0.5).sfx(0.5).music(0.5));
    a.horn_start();
    a.horn_stop();
    for _ in 0..10 {
        a.update(0.05);
    }
    a.stop_world();
    a.stop_music();
    a.shutdown();
}

fn all_engine_cuts() -> bool {
    let all = freight_fate::audio::stereo_engine_available();
    if !all {
        eprintln!("SKIPPING the ring checks: the stereo engine cuts are not all here");
    }
    all
}

/// The `Play` call that started `channel`.
fn play_call(r: &HearkenRig, channel: u64) -> Call {
    r.rec
        .calls()
        .into_iter()
        .find(|call| matches!(call, Call::Play { channel: c, .. } if *c == channel))
        .expect("a play call")
}

fn play_count(r: &HearkenRig) -> usize {
    r.rec.played().len()
}

#[test]
fn test_hearken_backend_is_the_default_and_safe_everywhere() {
    let _guard = audio_lock();
    // Asked for by name, it comes up (silent here: the run is headless).
    let mut a = AudioEngine::from_preference("hearken");
    assert_eq!(a.backend_name(), "hearken");
    assert!(a.enabled());
    assert!(!a.hearken().unwrap().no_device());
    exercise(&mut a);
    // It is the default too.
    let default = AudioEngine::from_preference("");
    assert_eq!(default.backend_name(), "hearken");
    // And over the recording backend, the whole surface is safe too.
    let mut r = hearken_rig();
    exercise(&mut r.engine);
}

#[test]
fn test_hearken_engine_model_matches_available_cuts() {
    if !shipped_sounds() {
        return;
    }
    let mut r = hearken_rig();
    r.engine.engine_start_with(false);
    assert!(r.engine.engine_running());
    if all_engine_cuts() {
        assert_eq!(r.hearken().engine_bands().len(), stereo_engine_band_count());
        assert!(r.hearken().engine_sound().is_none());
        for key in stereo_engine_loops() {
            let Call::Play { looping, mix, .. } = play_call(&r, r.channel(key)) else {
                unreachable!()
            };
            assert!(looping, "{key} must loop");
            assert_eq!(mix.gain, 0.0, "{key} starts silent");
        }
    } else {
        assert!(r.hearken().engine_bands().is_empty());
        assert!(r.hearken().engine_sound().is_none());
    }
    for rpm in [600.0, 1100.0, 1800.0, 2200.0, 900.0] {
        r.engine.set_engine_rpm_with(rpm, 0.7);
    }
    r.engine.engine_stop();
    assert!(!r.engine.engine_running());
    assert!(r.hearken().engine_sound().is_none());
    assert!(r.hearken().engine_bands().is_empty());
}

#[test]
fn test_hearken_engine_tracks_rpm_within_a_recording() {
    if !shipped_sounds() || !all_engine_cuts() {
        return;
    }
    let mut r = hearken_rig();
    r.engine.engine_start_with(false);
    let ladder = stereo_ladder();
    if ladder.is_empty() {
        let (key, native) = STEREO_ENGINE_BANDS[1];
        let channel = r.channel(key);
        r.engine.set_engine_rpm_with(native * 1.02, 0.0);
        let band = r.hearken().engine_bands()[1];
        assert!((band.last_rate - 1.02).abs() < 1e-9);
        assert!((r.rec.last_mix(channel).unwrap().pitch - 1.02).abs() < 1e-6);
        return;
    }
    r.engine.update(1.0);
    // A pull loop in the middle of the ladder, two percent above its speed.
    let index = ladder
        .iter()
        .position(|(_, rpm, role)| role == "pull" && *rpm > 1200.0)
        .expect("a pull loop above 1200 RPM");
    let (key, native, _) = &ladder[index];
    r.engine.set_engine_rpm_with(native * 1.02, 1.0);
    let band = r.hearken().engine_bands()[index];
    assert!((band.last_rate - 1.02).abs() < 1e-9);
    assert!(band.last_volume > 0.0);
    let channel = r.channel(key);
    assert!((r.rec.last_mix(channel).unwrap().pitch - 1.02).abs() < 1e-6);
    // From idle to the governor (2,200), every loop heard stays near its speed,
    // except where no recording exists between thinned anchors.
    let stretched: [(&str, &[(i32, i32)]); 2] = [
        ("pull", &[(660, 960)]),
        ("coast", &[(764, 1043), (1915, 2200)]),
    ];
    for (load, side) in [(1.0, "pull"), (0.0, "coast")] {
        let ranges = stretched.iter().find(|(s, _)| *s == side).unwrap().1;
        for rpm in (600..=2200).step_by(5) {
            r.engine.set_engine_rpm_with(f64::from(rpm), load);
            if ranges
                .iter()
                .any(|&(lo, hi)| (lo - 1..=hi + 1).contains(&rpm))
            {
                continue;
            }
            for band in r.hearken().engine_bands() {
                if band.last_volume > 0.0 {
                    assert!(
                        (band.last_rate - 1.0).abs() <= LADDER_PITCH_WINDOW + 1e-9,
                        "{rpm} RPM at load {load}: the {} loop plays at {}",
                        band.native,
                        band.last_rate
                    );
                }
            }
        }
    }
}

#[test]
fn test_hearken_engine_voice_setting_switches_models_live() {
    if !shipped_sounds() {
        return;
    }
    let mut r = hearken_rig();
    r.engine.set_engine_voice(true);
    r.engine.engine_start_with(false);
    assert!(r.hearken().engine_bands().is_empty());
    assert!(r.hearken().engine_sound().is_some());
    if all_engine_cuts() {
        r.engine.set_engine_voice(false);
        assert!(r.engine.engine_running());
        assert_eq!(r.hearken().engine_bands().len(), stereo_engine_band_count());
        assert!(r.hearken().engine_sound().is_none());
    }
    r.engine.engine_stop();
}

#[test]
fn test_hearken_classic_voice_prefers_the_original_recording() {
    let mut r = hearken_rig();
    r.hearken_mut().record_requested_keys(true);
    r.engine.set_engine_voice(true);
    r.engine.engine_start_with(false);
    // BASS asks for exactly this: the classic cut, and nothing else when
    // it is there.
    assert_eq!(r.hearken().requested_keys(), vec![ENGINE_CLASSIC_LOOP_KEY]);
    assert!(r.hearken().engine_bands().is_empty());
    assert!(r.hearken().engine_sound().is_some());
    r.engine.engine_stop();
}

#[test]
fn test_hearken_engine_does_not_fall_back_to_legacy_samples() {
    let mut r = hearken_rig();
    r.hearken_mut().set_key_filter(Some(Box::new(|key: &str| {
        !key.starts_with("engine_stereo/")
    })));
    r.hearken_mut().record_requested_keys(true);
    r.engine.engine_start_with(false);
    assert!(r.engine.engine_running());
    assert!(r.hearken().engine_bands().is_empty());
    assert!(r.hearken().engine_sound().is_none());
    assert!(r
        .hearken()
        .requested_keys()
        .iter()
        .all(|key| !key.starts_with("engine/")));
    r.engine.engine_stop();
}

#[test]
fn test_hearken_requested_keys_keep_their_order_for_a_start_and_a_drive() {
    if !shipped_sounds() {
        return;
    }
    let mut r = hearken_rig();
    r.engine.set_engine_voice(true);
    r.hearken_mut().record_requested_keys(true);
    r.engine.engine_start(); // deliberate: the crank first, then the ring
    r.rec.finish(r.channel("engine/start"));
    r.engine.update(0.05);
    r.engine.set_road_noise(15.0);
    r.engine.horn_start();
    r.engine.horn_start(); // autorepeat asks for nothing
    r.engine.horn_stop();
    r.engine.play("ui/menu_move");
    r.engine.set_ambient(Some("poi/facility_gate"));
    let mut expected = vec![
        "engine/start".to_string(),
        ENGINE_CLASSIC_LOOP_KEY.to_string(),
    ];
    expected.extend(
        [
            "vehicle/road",
            "vehicle/horn",
            "ui/menu_move",
            "poi/facility_gate",
        ]
        .map(String::from),
    );
    assert_eq!(r.hearken().requested_keys(), expected);
}

#[test]
fn test_hearken_silent_engine_start_skips_the_ignition_crank() {
    if !shipped_sounds() {
        return;
    }
    let mut r = hearken_rig();
    r.hearken_mut().record_requested_keys(true);
    r.engine.engine_start_with(false);
    assert!(r.engine.engine_running());
    assert!(!r
        .hearken()
        .requested_keys()
        .iter()
        .any(|k| k == "engine/start"));
    if all_engine_cuts() {
        assert_eq!(r.hearken().engine_bands().len(), stereo_engine_band_count());
    } else {
        assert!(r.hearken().engine_bands().is_empty());
        assert!(r.hearken().engine_sound().is_none());
    }
    assert!(!r.engine.engine_starting());
    r.engine.engine_stop();
}

#[test]
fn test_hearken_deliberate_start_waits_for_crank_completion() {
    if !shipped_sounds() {
        return;
    }
    let mut r = hearken_rig();
    r.engine.set_engine_voice(true);
    r.engine
        .set_volumes(&VolumeUpdate::default().master(0.8).engine(0.5));
    r.engine.engine_start();
    let crank = r.channel("engine/start");
    let Call::Play { looping, mix, .. } = play_call(&r, crank) else {
        unreachable!()
    };
    assert!(!looping);
    assert!(
        (mix.gain - 0.4).abs() < 1e-6,
        "the crank at engine x master"
    );
    let h = r.hearken();
    assert_eq!(h.engine_intro_gain(), 0.0);
    assert!(r.engine.engine_starting());
    assert!(h.engine_bands().is_empty());
    assert!(h.engine_sound().is_none());
    r.rec.finish(crank);
    r.engine.update(0.05);
    r.engine.update(0.1);
    let h = r.hearken();
    assert_eq!(h.engine_intro_gain(), 1.0);
    assert_eq!(h.fade_count(), 0);
    assert!(!r.engine.engine_starting());
    assert!(r.engine.engine_running());
    assert!(!r.rec.is_playing(crank));
    assert!(h.engine_sound().is_some());
    r.engine.engine_stop();
}

#[test]
fn test_hearken_engine_stop_clears_starting_and_pending_fades() {
    let mut r = hearken_rig();
    r.engine.set_engine_voice(true);
    r.engine.engine_start();
    assert!(r.engine.engine_starting());
    assert!(r.rec.is_playing(r.channel("engine/start")));
    r.engine.engine_stop();
    assert!(!r.engine.engine_starting());
    assert_eq!(r.hearken().fade_count(), 0);
    assert_eq!(r.hearken().engine_intro_gain(), 1.0);
}

#[test]
fn test_hearken_road_noise_tracks_speed() {
    if !shipped_sounds() {
        return;
    }
    let mut r = hearken_rig();
    r.engine.set_road_noise(15.0);
    let entry = r.engine.backend().loop_entry(CH_ROAD).expect("road loop");
    assert_eq!(entry, ("vehicle/road".to_string(), 0.5));
    let rate = r.hearken().road_noise_rate().unwrap();
    assert!((rate - 0.93).abs() < 1e-6);
    let channel = r.channel("vehicle/road");
    assert!((f64::from(r.rec.last_mix(channel).unwrap().pitch) - 0.93).abs() < 1e-6);
    r.engine.set_road_noise(0.0);
    assert!(r.engine.backend().loop_entry(CH_ROAD).is_none());
}

#[test]
fn road_lane_position_survives_a_stop_and_road_noise_volume_mutes_all_layers() {
    let mut r = hearken_rig();
    if !shipped_sounds() {
        return;
    }
    r.engine.set_loop_pan(CH_ROAD, -0.35);
    r.engine.set_road_noise(29.0);
    let first = r.channel("vehicle/road");
    assert!((r.rec.last_mix(first).unwrap().pan + 0.35).abs() < 1e-6);

    r.engine.set_road_noise(0.0);
    assert!(r.engine.backend().loop_entry(CH_ROAD).is_none());
    r.engine.set_road_noise(29.0);
    let resumed = r.channel("vehicle/road");
    assert_ne!(first, resumed);
    assert!((r.rec.last_mix(resumed).unwrap().pan + 0.35).abs() < 1e-6);
    r.engine.set_loop_pan(CH_ROAD, 0.0);
    assert_eq!(r.rec.last_mix(resumed).unwrap().pan, 0.0);

    for (channel, key) in [
        (CH_TREAD_HUM, "test/road_tread_mute"),
        (CH_TIRE_SPRAY, "test/road_spray_mute"),
        (CH_SLIPSTREAM, "test/road_air_mute"),
    ] {
        register_generated_sound(key, sine_wav(0.1, 2), "wav");
        r.engine.start_loop_with(channel, key, 0.7, 0);
        assert!(r.rec.last_mix(r.channel(key)).unwrap().gain > 0.0);
    }
    r.engine.set_volumes(&VolumeUpdate {
        road_noise: Some(0.0),
        ..VolumeUpdate::default()
    });
    for key in [
        "vehicle/road",
        "test/road_tread_mute",
        "test/road_spray_mute",
        "test/road_air_mute",
    ] {
        assert_eq!(r.rec.last_mix(r.channel(key)).unwrap().gain, 0.0, "{key}");
    }
    r.engine.stop_world();
    for channel in [CH_ROAD, CH_TREAD_HUM, CH_TIRE_SPRAY, CH_SLIPSTREAM] {
        assert!(r.engine.backend().loop_entry(channel).is_none());
    }
}

#[test]
fn test_hearken_new_context_loops_enter_at_full_gain() {
    if !shipped_sounds() {
        return;
    }
    let mut r = hearken_rig();
    r.engine.set_wind(2.0);
    let entry = r.engine.backend().loop_entry(CH_WEATHER_B).unwrap();
    assert_eq!(entry, ("weather/wind".to_string(), 1.0));
    r.engine.set_ambient(Some("poi/facility_gate"));
    let entry = r.engine.backend().loop_entry(CH_AMBIENT).unwrap();
    assert_eq!(entry, ("poi/facility_gate".to_string(), 1.0));
    // A loop starts silent and fades in: a gain ramp, never a jump.
    let channel = r.channel("poi/facility_gate");
    let Call::Play { mix, looping, .. } = play_call(&r, channel) else {
        unreachable!()
    };
    assert!(looping);
    assert_eq!(mix.gain, 0.0);
    assert!(r.rec.calls().iter().any(|call| matches!(
        call,
        Call::SetMixRamped { channel: c, ramps, .. } if *c == channel && ramps.gain_ms > 0
    )));
}

#[test]
fn test_hearken_horn_sustains_then_rings_out_without_stacking() {
    if !shipped_sounds() {
        return;
    }
    let mut r = hearken_rig();
    r.engine.horn_start();
    r.engine.horn_start(); // key autorepeat must not stack a second horn
    assert_eq!(
        r.engine.backend().loop_entry(CH_HORN).unwrap().0,
        "vehicle/horn"
    );
    assert_eq!(r.hearken().sustain_channels(), vec![CH_HORN]);
    assert_eq!(play_count(&r), 1);
    let channel = r.channel("vehicle/horn");
    // The held region, in seconds of the clip's own sample rate.
    let (data, _) = asset_bytes("vehicle/horn", SFX_EXTENSIONS).unwrap();
    let rate = clip_sample_rate(&data).expect("the horn's sample rate");
    let region = r.rec.calls().into_iter().find_map(|call| match call {
        Call::SetLoopRegion { channel: c, region } if c == channel => Some(region),
        _ => None,
    });
    let expected = LoopRegion::new(
        f64::from(HORN_LOOP_START) / rate,
        f64::from(HORN_LOOP_END) / rate,
    );
    match (play_call(&r, channel), region) {
        (Call::Play { looping, .. }, Some(region)) => {
            assert!(looping);
            assert_eq!(region, expected);
        }
        (Call::Play { looping, .. }, None) => {
            // The region rode in on the start instead of a later call.
            assert!(looping);
        }
        _ => unreachable!(),
    }
    let sound = r.hearken().loop_sound(CH_HORN).unwrap();
    r.engine.horn_stop();
    // Released: the channel handed off, the tail still ringing.
    assert!(r.hearken().sustain_channels().is_empty());
    assert!(r.engine.backend().loop_entry(CH_HORN).is_none());
    assert!(r
        .rec
        .calls()
        .iter()
        .any(|call| matches!(call, Call::Release { channel: c, .. } if *c == channel)));
    let tail = r
        .hearken()
        .releasing_entry(CH_HORN)
        .expect("a ringing tail");
    assert_eq!(tail, ("vehicle/horn".to_string(), sound));
    assert!(r.hearken().pool().is_playing(sound));
    // Once the tail ends, the next press sounds.
    r.rec.finish(channel);
    r.engine.update(0.01);
    r.engine.horn_start();
    assert_eq!(play_count(&r), 2);
    assert_eq!(r.hearken().sustain_channels(), vec![CH_HORN]);
}

#[test]
fn pausing_stops_the_window_without_playing_its_end_stop() {
    if !shipped_sounds() {
        return;
    }
    let mut r = hearken_rig();
    for key in ["cab/window_lower", "cab/window_raise"] {
        assert!(r.engine.has_asset(key), "missing {key}");
        let length = asset_length_s(key);
        assert!(length >= WINDOW_TRAVEL_TAIL.loop_end);
        r.engine
            .start_sustain_loop_with(CH_CAB_WINDOW, key, WINDOW_TRAVEL_TAIL, 0.86);
        let first = r.hearken().loop_sound(CH_CAB_WINDOW).unwrap();
        r.engine
            .start_sustain_loop_with(CH_CAB_WINDOW, key, WINDOW_TRAVEL_TAIL, 0.86);
        assert_eq!(r.hearken().loop_sound(CH_CAB_WINDOW), Some(first));
        assert!(r.hearken().sustain_channels().contains(&CH_CAB_WINDOW));
        r.engine.stop_world();
        assert!(!r.hearken().sustain_channels().contains(&CH_CAB_WINDOW));
        assert!(r.hearken().loop_sound(CH_CAB_WINDOW).is_none());
    }
}

#[test]
fn test_hearken_stop_world_drops_the_surge_scale_and_lane_guide() {
    if !shipped_sounds() {
        return;
    }
    register_lane_guide_tone();
    let mut r = hearken_rig();
    r.engine
        .start_loop_with(CH_SURGE, "vehicle/liquid_wash", 0.5, 90);
    r.engine
        .start_loop_with(CH_SCALE, "poi/weigh_station_lane", 0.5, 90);
    r.engine
        .start_loop_with(CH_LANE_GUIDE, LANE_GUIDE_TONE_KEY, 0.5, 90);
    for channel in [CH_SURGE, CH_SCALE, CH_LANE_GUIDE] {
        assert!(r.engine.backend().loop_entry(channel).is_some());
    }
    r.engine.stop_world();
    for channel in [CH_SURGE, CH_SCALE, CH_LANE_GUIDE] {
        assert!(r.engine.backend().loop_entry(channel).is_none());
    }
    for key in [
        "vehicle/liquid_wash",
        "poi/weigh_station_lane",
        LANE_GUIDE_TONE_KEY,
    ] {
        let channel = r.channel(key);
        assert!(!r.rec.is_playing(channel), "{key} still playing");
    }
}

#[test]
fn test_hearken_jake_routes_to_recorded_cut() {
    if !shipped_sounds() {
        return;
    }
    let mut r = hearken_rig();
    r.engine
        .start_loop_with(CH_JAKE, "engine/jake_1400", 0.5, 300);
    assert_eq!(
        r.engine.backend().loop_entry(CH_JAKE).unwrap(),
        (JAKE_RECORDED_KEY.to_string(), 0.5)
    );
    assert!(r.rec.channel_of(JAKE_RECORDED_KEY).is_some());
    r.engine.stop_loop(CH_JAKE);
    assert!(r.engine.backend().loop_entry(CH_JAKE).is_none());
}

#[test]
fn test_hearken_one_shot_levels_are_computed_before_the_pool() {
    let mut r = hearken_rig();
    let key = "test/hearken_level_probe";
    register_generated_sound(key, sine_wav(0.05, 1), "wav");
    r.engine
        .set_volumes(&VolumeUpdate::default().master(0.5).sfx(0.8));
    r.engine.play_with(key, 0.5, -0.25);
    let mix = r.rec.last_mix(r.channel(key)).unwrap();
    assert!((mix.gain - 0.2).abs() < 1e-6);
    assert!((mix.pan + 0.25).abs() < 1e-6);
    // A level above unity (a bank's jitter) multiplies first and clamps
    // last, as BASS did.
    r.engine.play_with(key, 1.17, 0.0);
    let mix = r.rec.last_mix(r.channel(key)).unwrap();
    assert!((f64::from(mix.gain) - 1.17 * 0.4).abs() < 1e-6);
    r.engine
        .set_volumes(&VolumeUpdate::default().master(1.0).sfx(1.0));
    r.engine.play_with(key, 1.17, 0.0);
    assert_eq!(r.rec.last_mix(r.channel(key)).unwrap().gain, 1.0);
}

#[test]
fn test_hearken_bank_jitter_lands_above_unity() {
    let cuts = [
        "test/hearken_bank_01",
        "test/hearken_bank_02",
        "test/hearken_bank_03",
    ];
    for key in cuts {
        register_generated_sound(key, sine_wav(0.05, 1), "wav");
    }
    let mut r = hearken_rig();
    r.engine
        .set_volumes(&VolumeUpdate::default().master(0.5).sfx(1.0));
    for _ in 0..30 {
        r.engine
            .play_bank("test/hearken_bank", "test/hearken_bank_fallback");
    }
    let gains: Vec<f32> = r
        .rec
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            Call::Play { key, mix, .. } if cuts.contains(&key.as_str()) => Some(mix.gain),
            _ => None,
        })
        .collect();
    assert_eq!(gains.len(), 30);
    assert!(gains
        .iter()
        .all(|g| (0.85 * 0.5 - 1e-6..=1.17 * 0.5 + 1e-6).contains(&f64::from(*g))));
    assert!(gains.iter().any(|g| *g > 0.5), "no jitter above unity");
}

#[test]
fn test_hearken_hears_a_sound_registered_after_a_miss() {
    let mut r = hearken_rig();
    let key = "test/hearken_late_registration";
    r.engine.play(key);
    assert_eq!(play_count(&r), 0, "a miss plays nothing, not a stand-in");
    register_generated_sound(key, sine_wav(0.05, 1), "wav");
    r.engine.play(key);
    assert_eq!(r.rec.played(), vec![key.to_string()]);
}

/// The gain last sent to `channel`, and the ramp it was sent over.
fn last_gain(r: &HearkenRig, channel: u64) -> (f32, u32) {
    r.rec
        .calls()
        .into_iter()
        .rev()
        .find_map(|call| match call {
            Call::SetMixRamped {
                channel: c,
                mix,
                ramps,
            } if c == channel => Some((mix.gain, ramps.gain_ms)),
            Call::SetMix {
                channel: c,
                mix,
                ramp_ms,
            } if c == channel => Some((mix.gain, ramp_ms)),
            Call::Play {
                channel: c, mix, ..
            } if c == channel => Some((mix.gain, 0)),
            _ => None,
        })
        .expect("a mix for the channel")
}

#[test]
fn test_hearken_speech_duck_halves_engine_weather_and_music_at_once() {
    // The event voice ducks the engine, the weather and the music channel
    // to SPEECH_DUCK_LEVEL the instant it speaks, and lets them back up the
    // instant it is done: no ramp either way, and nothing else moves.
    let music = "test/hearken_duck_music";
    register_generated_sound(&format!("music/{music}"), sine_wav(0.5, 1), "wav");
    register_generated_sound("test/hearken_duck_rain", sine_wav(0.5, 1), "wav");
    register_generated_sound("test/hearken_duck_cue", sine_wav(0.5, 1), "wav");
    let mut r = hearken_rig();
    r.engine.set_engine_voice(true); // the classic loop, which ships
    r.engine.engine_start_with(false);
    r.engine
        .start_loop_with(CH_WEATHER, "test/hearken_duck_rain", 0.8, 0);
    r.engine
        .start_loop_with(CH_ALERT, "test/hearken_duck_cue", 0.8, 0);
    r.engine.play_music_with(music, 0);
    for _ in 0..30 {
        r.engine.update(0.05); // past the engine's resume fade
    }
    let engine = r.channel(ENGINE_CLASSIC_LOOP_KEY);
    let rain = r.channel("test/hearken_duck_rain");
    let cue = r.channel("test/hearken_duck_cue");
    let track = r.channel(music);
    let before: Vec<f32> = [engine, rain, cue, track]
        .iter()
        .map(|c| last_gain(&r, *c).0)
        .collect();
    assert!(before.iter().all(|g| *g > 0.0), "{before:?}");

    r.engine.set_speech_duck(SPEECH_DUCK_LEVEL);
    for (i, channel) in [engine, rain, track].into_iter().enumerate() {
        let (gain, ramp) = last_gain(&r, channel);
        let want = before[[0, 1, 3][i]] * SPEECH_DUCK_LEVEL as f32;
        assert!(
            (gain - want).abs() < 1e-6,
            "channel {channel}: {gain} vs {want}"
        );
        assert_eq!(ramp, 0, "the duck is instant");
    }
    assert_eq!(last_gain(&r, cue).0, before[2], "an effect is not ducked");

    r.engine.set_speech_duck(1.0);
    for (i, channel) in [engine, rain, cue, track].into_iter().enumerate() {
        let (gain, ramp) = last_gain(&r, channel);
        assert!((gain - before[i]).abs() < 1e-6, "channel {channel}");
        assert_eq!(ramp, 0);
    }
}

#[test]
fn test_hearken_cab_location_beds_follow_outside_volume_and_speech_duck() {
    use ff_core::settings::ListeningMode;

    if !shipped_sounds() {
        return;
    }

    for (slot, key) in [
        (CH_AMBIENT, "ambient/truck_stop"),
        (CH_AMBIENT, "ambient/warehouse"),
        (CH_AMBIENT, "poi/rest_stop_night"),
        (CH_AMBIENT, "poi/weigh_station_lane"),
        (CH_AMBIENT, "poi/facility_gate"),
        (CH_SCALE, "poi/weigh_station_lane"),
    ] {
        let mut r = hearken_rig();
        r.engine
            .set_volumes(&VolumeUpdate::default().master(0.8).outside(0.6).sfx(0.2));
        r.engine.set_speech_duck(0.5);
        r.engine.set_radio_voicing(Some(RadioVoicing {
            window: 0.5,
            cab_speakers: false,
        }));
        r.engine.start_loop_with(slot, key, 0.75, 400);
        let channel = r.channel(key);
        assert!(
            r.rec.inserted(channel),
            "{key} should use the exterior insert"
        );
        let check = |r: &HearkenRig, outside: f32, duck: f32| {
            let expected = 0.75 * 0.8 * outside * duck;
            let (gain, _) = last_gain(r, channel);
            assert!(
                (gain - expected).abs() < 1e-6,
                "{key}: {gain} vs {expected}"
            );
        };
        check(&r, 0.6, 0.5);
        assert_eq!(last_gain(&r, channel).1, 400);

        for mode in [
            ListeningMode::Headphones,
            ListeningMode::Speakers,
            ListeningMode::Mono,
        ] {
            r.engine.set_listening_mode(mode);
            r.engine
                .set_volumes(&VolumeUpdate::default().outside(0.3).sfx(0.9));
            check(&r, 0.3, 0.5);
            r.engine.set_speech_duck(1.0);
            check(&r, 0.3, 1.0);
            r.engine.set_speech_duck(0.5);
            check(&r, 0.3, 0.5);
            assert_eq!(r.channel(key), channel, "{key} restarted in {mode:?}");
        }
        r.engine.set_volumes(&VolumeUpdate::default().outside(0.0));
        check(&r, 0.0, 0.5);
        assert!(r.rec.is_playing(channel), "{key} stopped when muted");
        r.engine.set_volumes(&VolumeUpdate::default().outside(0.5));
        check(&r, 0.5, 0.5);
        assert_eq!(r.channel(key), channel, "{key} restarted after mute");
    }
}

#[test]
fn test_hearken_outside_volume_leaves_terminal_traffic_and_alert_gain_alone() {
    if !shipped_sounds() {
        return;
    }

    let mut r = hearken_rig();
    r.engine
        .set_volumes(&VolumeUpdate::default().master(1.0).sfx(0.5));
    let gate = "poi/facility_gate";
    r.engine.set_ambient_with(Some(gate), 0.8);
    let terminal = r.channel(gate);
    assert!(
        !r.rec.inserted(terminal),
        "the out-of-cab terminal is unfiltered"
    );

    r.engine.set_radio_voicing(Some(RadioVoicing {
        window: 0.5,
        cab_speakers: false,
    }));
    let traffic = "traffic/car_loop";
    let alert = "events/hazard_warning";
    r.engine
        .start_loop_with(CH_TRAFFIC_SOUNDS[0], traffic, 0.6, 0);
    r.engine.start_loop_with(CH_ALERT, alert, 0.7, 0);
    let channels = [terminal, r.channel(traffic), r.channel(alert)];
    let before = channels.map(|channel| last_gain(&r, channel).0);
    assert!(before.into_iter().all(|gain| gain > 0.0));

    r.engine.set_volumes(&VolumeUpdate::default().outside(0.0));
    r.engine.set_speech_duck(0.5);
    for (channel, expected) in channels.into_iter().zip(before) {
        assert_eq!(last_gain(&r, channel).0, expected);
        assert!(r.rec.is_playing(channel));
    }
}
#[path = "audio_hearken_cues.rs"]
mod cues;
