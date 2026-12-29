//! Port of `tests/test_audio_backends.py`: audio backend selection, the
//! engine model, and the facade's bank / jake-voice / asset logic.
//!
//! The pygame-only tests of the Python file (`test_env_var_forces_pygame_
//! backend` asserted "pygame or none", the pygame horn and music tests) have
//! no backend to run against here: the Rust build routes the pygame
//! preference to the null backend, which the first test pins. Tests that
//! faked `sound_lib` streams run against Hearken over its recording backend
//! instead (they ran on the BASS no-sound device until BASS was replaced),
//! with a localhost station standing in for the faked URL stream.
//!
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use ff_core::lane_guide_tone::{register_lane_guide_tone, LANE_GUIDE_TONE_KEY};
use ff_core::music::ALL_MUSIC_TRACKS;
use freight_fate::audio::{hearken_clips::FfClips, *};

use hearken::audio::{Call, ClipSource};

use crate::audio_support::{
    hearken_rig, local_music_track, recordings_rig, rig, shipped_music, shipped_sound_exists,
    shipped_sounds, sine_wav, stereo_engine_band_count, wait_for, HearkenRig, IcyServer,
};

/// Every facade call must be safe regardless of backend.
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
    a.stop_world();
    a.stop_music();
    a.shutdown();
}

#[test]
fn test_hearken_backend_selected_by_default() {
    let mut r = rig();
    assert_eq!(r.engine.backend_name(), "hearken");
    assert!(r.engine.enabled());
    exercise(&mut r.engine);
    // A preference saved before Hearken still names BASS: it gets Hearken.
    let mut saved = AudioEngine::from_preference("bass");
    assert_eq!(saved.backend_name(), "hearken");
    saved.shutdown();
}

#[test]
fn test_env_var_forces_pygame_backend() {
    // The Rust build has no pygame mixer: the preference lands on the
    // null backend, and every call stays safe.
    let _guard = crate::audio_support::audio_lock();
    let mut a = AudioEngine::from_preference("pygame");
    assert_eq!(a.backend_name(), "none");
    assert!(!a.enabled());
    exercise(&mut a);
}

#[test]
fn test_fallback_to_the_null_backend_keeps_every_call_safe() {
    // What the facade builds when asked for no backend at all: the null one, with
    // the whole surface still callable.
    let _guard = crate::audio_support::audio_lock();
    let mut a = AudioEngine::with_backend(Box::new(NullBackend::new()));
    assert_eq!(a.backend_name(), "none");
    exercise(&mut a);
}

#[test]
fn test_engine_band_weights_keep_native_points_pure_and_blend_midpoints() {
    let natives: Vec<f64> = STEREO_ENGINE_BANDS.iter().map(|(_key, rpm)| *rpm).collect();
    let n = natives.len();
    let solo = |index: usize| {
        let mut expected = vec![0.0; n];
        expected[index] = 1.0;
        expected
    };
    assert_eq!(engine_band_weights(0.0, &natives), solo(0));
    assert_eq!(engine_band_weights(natives[0], &natives), solo(0));
    assert_eq!(engine_band_weights(natives[n - 1], &natives), solo(n - 1));
    assert_eq!(engine_band_weights(9999.0, &natives), solo(n - 1));
    for (index, native) in natives.iter().enumerate() {
        assert_eq!(engine_band_weights(*native, &natives), solo(index));
    }
    for i in 0..n - 1 {
        let midpoint = (natives[i] * natives[i + 1]).sqrt();
        let weights = engine_band_weights(midpoint, &natives);
        assert!((weights[i] - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-9);
        assert!((weights[i + 1] - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-9);
        assert_eq!(
            weights
                .iter()
                .enumerate()
                .filter(|(_, weight)| **weight > 0.0)
                .map(|(index, _)| index)
                .collect::<Vec<_>>(),
            vec![i, i + 1]
        );
    }
}

#[test]
fn test_engine_load_gain_keeps_audible_load_contour() {
    // Floor sits high enough that releasing the throttle keeps the engine
    // solid instead of fading out, while preserving a clear effort contour.
    assert!((engine_load_gain(-1.0) - 0.82).abs() < 1e-9);
    assert!((engine_load_gain(0.0) - 0.82).abs() < 1e-9);
    assert!((engine_load_gain(0.45) - 0.901).abs() < 1e-9);
    assert!(engine_load_gain(0.08) < engine_load_gain(0.7));
    assert_eq!(engine_load_gain(1.0), 1.0);
    assert_eq!(engine_load_gain(2.0), 1.0);
}

#[test]
fn test_split_volume_settings_apply_to_silent_backend() {
    let mut backend = NullBackend::new();
    backend.set_volumes(
        &VolumeUpdate::default()
            .master(0.8)
            .sfx(0.7)
            .music(0.6)
            .weather(0.5)
            .engine(0.4)
            .ui(0.9),
    );
    let buses = backend.buses();
    assert_eq!(buses.master, 0.8);
    assert_eq!(buses.sfx, 0.7);
    assert_eq!(buses.music, 0.6);
    assert_eq!(buses.weather, 0.5);
    assert_eq!(buses.engine, 0.4);
    assert_eq!(buses.ui, 0.9);
}

#[test]
fn test_sound_lookup_prefers_ogg_when_available() {
    // asset_bytes answers from the pack on clean clones and from the
    // loose tree on builder machines; the extension preference holds
    // either way. Neither one here means there is nothing to prefer.
    if !shipped_sounds() {
        return;
    }
    for key in [
        "weather/rain_light",
        "weather/snow_wind",
        "vehicle/brake_air",
        "vehicle/brake_release",
        "vehicle/brake_set",
        "vehicle/horn",
        "vehicle/gear_shift",
        "vehicle/road",
    ] {
        let found = asset_bytes(key, SFX_EXTENSIONS);
        let (_data, ext) = found.unwrap_or_else(|| panic!("{key}"));
        assert_eq!(ext, "ogg", "{key}");
    }
}

#[test]
fn test_main_menu_ambience_ships_in_the_pack() {
    if !shipped_sounds() {
        return;
    }
    for key in ff_core::music::MENU_AMBIENCE {
        assert!(asset_bytes(key, SFX_EXTENSIONS).is_some(), "{key}");
    }
}

#[test]
fn test_engine_recordings_resolve_for_the_stereo_ring_and_one_shots() {
    if !shipped_sounds() {
        return;
    }
    assert!(!shipped_sound_exists("engine/idle"));
    for (key, _) in STEREO_ENGINE_BANDS {
        if let Some((_, ext)) = asset_bytes(key, SFX_EXTENSIONS) {
            assert_eq!(ext, "wav", "{key}");
        }
    }
    assert_eq!(
        asset_bytes("engine/start", SFX_EXTENSIONS).unwrap().1,
        "ogg"
    );
    assert_eq!(
        asset_bytes("engine/shutdown", SFX_EXTENSIONS).unwrap().1,
        "ogg"
    );
}

/// The clip's real length, decoded through Hearken (the Python test used
/// soundfile; this one used BASS until BASS was replaced).
fn shipped_duration_s(key: &str) -> Option<f64> {
    let (data, _ext) = asset_bytes(key, SFX_EXTENSIONS).unwrap_or_else(|| panic!("{key}"));
    hearken::audio::probe_clip(data).ok()?.length_s
}

#[test]
fn test_engine_start_recording_is_short_one_shot() {
    if !shipped_sounds() {
        return;
    }
    assert!(shipped_duration_s("engine/start").unwrap() <= 4.25);
}

#[test]
fn test_vehicle_horn_and_shift_recordings_are_short_one_shots() {
    if !shipped_sounds() {
        return;
    }
    assert!(shipped_duration_s("vehicle/horn").unwrap() <= 1.0);
    assert!(shipped_duration_s("vehicle/gear_shift").unwrap() <= 0.8);
}

#[test]
fn test_asset_length_matches_a_real_decode_of_the_same_clip() {
    // A one-shot is handed to the mixer without a handle, so the only way
    // to know when it stops sounding is to measure the clip. Read from
    // the container's own headers -- no decoder, no audio device -- and
    // cross-checked here against an actual decode.
    if !shipped_sounds() {
        return;
    }
    ff_core::cab_sounds::register_missing_cab_sounds(|key| has_shipped_asset(key, SFX_EXTENSIONS));
    let mut clips = FfClips;
    for (key, recording) in [
        ("driver/yawn", Some("action/yawn")),
        ("events/police_siren", Some("action/police_siren")),
        ("cab/fog_cue", Some("action/fog_cue")),
        ("cab/frost_cue", Some("action/frost_cue")),
        ("cab/glass_clear", Some("action/glass_clear")),
        ("events/spike_strip", Some("action/spike_strip")),
        ("vehicle/signal_tone", None),
        ("vehicle/turn_signal_off", Some("action/turn_signal_off")),
        ("vehicle/bar_solid", None),
        ("cab/rain_glass_light", Some("cab/drops_light")),
        ("cab/rain_glass_medium", Some("cab/drops_medium")),
        ("cab/rain_glass_ice", Some("cab/drops_ice")),
    ] {
        let data = clips
            .load(key)
            .unwrap_or_else(|| panic!("missing playback clip for {key}"));
        // Older packs may still play the legacy clip. When a replacement is
        // installed, check the actual bytes before decoding the playing time.
        if let Some((expected, _)) = recording.and_then(|key| asset_bytes(key, &["ogg"])) {
            assert!(
                data.as_ref() == expected.as_ref(),
                "replacement not selected for {key}"
            );
        }
        let decoded = hearken::audio::probe_clip(data)
            .unwrap_or_else(|error| panic!("decoding {key}: {error}"))
            .length_s
            .unwrap_or_else(|| panic!("missing decoded length for {key}"));
        if key == "events/police_siren" && asset_bytes("action/police_siren", &["ogg"]).is_some() {
            let loop_end = freight_fate::states::driving_core::siren::SIREN_LOOP_END_S;
            assert!(
                decoded > loop_end,
                "replacement siren ends before its release tail"
            );
        }
        let measured = asset_length_s(key);
        assert!(
            (measured - decoded).abs() <= 0.01,
            "{key}: header {measured} vs decode {decoded}",
        );
    }
}

#[test]
fn test_asset_length_covers_synthesized_cues_and_shrugs_at_unknown_keys() {
    // The Python test registered the enforcement signature; the lane guide
    // tone is a synthesized cue this build carries.
    register_lane_guide_tone();
    assert!(
        asset_length_s(LANE_GUIDE_TONE_KEY) > 0.0,
        "a generated cue has a length too"
    );
    assert_eq!(asset_length_s("nothing/at_all"), 0.0);
}

#[test]
fn test_hearken_music_never_loops_catalog_tracks() {
    // Exercise the real base catalog and any station available to the mixer.
    if !shipped_music() {
        return;
    }
    let mut r = hearken_rig();
    assert!(r.hearken().music_sound().is_none());
    for track in ALL_MUSIC_TRACKS
        .iter()
        .filter(|track| local_music_track(&track.key))
    {
        r.engine.play_music_with(&track.key, 123);
        r.hearken()
            .music_sound()
            .unwrap_or_else(|| panic!("{} did not open", track.key));
        let looping = r.rec.calls().into_iter().rev().find_map(|call| match call {
            Call::Play { key, looping, .. } if key == track.key => Some(looping),
            _ => None,
        });
        assert_eq!(looping, Some(false), "{}", track.key);
        r.engine.stop_music_with(0);
    }
}

#[test]
fn test_hearken_play_music_loop_loops_on_music_bus() {
    let key = "test_sleeper_berth_loop";
    ff_core::assets_pack::register_generated_sound(
        &format!("music/{key}"),
        crate::audio_support::sine_wav(0.1, 2),
        "wav",
    );
    let mut r = hearken_rig();
    r.engine.play_music_loop(key, 600);
    assert!(r.hearken().music_sound().is_some());
    let looping = r.rec.calls().into_iter().rev().find_map(|call| match call {
        Call::Play {
            key: k, looping, ..
        } if k == key => Some(looping),
        _ => None,
    });
    assert_eq!(looping, Some(true), "play_music_loop should loop the clip");
    r.engine.stop_music_with(0);
}

/// Frames pass (each one a backend update) until `done`, for up to five
/// seconds.
fn frames_until(r: &mut HearkenRig, mut done: impl FnMut(&HearkenRig) -> bool) -> bool {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        r.engine.update(0.01);
        if done(r) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    done(r)
}

/// The `SetMixRamped`/`SetMix` gain ramps sent to `channel`, in order.
fn gain_ramps(r: &HearkenRig, channel: u64) -> Vec<(f32, u32)> {
    r.rec
        .calls()
        .into_iter()
        .filter_map(|call| match call {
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
            _ => None,
        })
        .collect()
}

#[test]
fn test_hearken_radio_stream_uses_url_stream() {
    let options = radio_stream_options();
    assert_eq!(options.buffer.as_millis(), u128::from(RADIO_NET_BUFFER_MS));
    assert_eq!(
        options.prebuffer.as_millis(),
        u128::from(RADIO_NET_BUFFER_MS * RADIO_NET_PREBUF_PERCENT / 100)
    );
    let mut r = hearken_rig();
    let server = IcyServer::start(sine_wav(6.0, 1), None);
    r.engine.play_radio_stream_with(&server.url, 321).unwrap();
    let hearken = r.hearken();
    assert!(hearken.music_track().is_none()); // the connect happens off-thread
    assert_eq!(hearken.radio_connecting_url(), Some(server.url.as_str()));
    // Collected on a frame once it plays; never inside the call.
    assert!(
        frames_until(&mut r, |r| r.hearken().music_track().is_some()),
        "the station never opened"
    );
    // One tune: a Shoutcast v1 station is called once more over a plain
    // socket after the HTTP client balks at `ICY 200`, and never again.
    let calls = server.connections();
    assert!((1..=2).contains(&calls), "{calls} connections");
    assert_eq!(r.hearken().music_track(), Some(server.url.as_str()));
    assert!(r.engine.music_playing());
    for _ in 0..20 {
        r.engine.update(0.01);
    }
    assert_eq!(server.connections(), calls, "the station was called again");
    // Started from silence, then faded in over the requested fade only once
    // it was audible, so the ramp protects the first sample.
    let feed = r.rec.channel_of("feed").expect("the station's feed");
    let Some(Call::Play { mix, looping, .. }) = r
        .rec
        .calls()
        .into_iter()
        .find(|call| matches!(call, Call::Play { channel, .. } if *channel == feed))
    else {
        unreachable!()
    };
    assert!(looping);
    assert_eq!(mix.gain, 0.0);
    let level = r.engine.buses().music_level() as f32;
    let ramps = gain_ramps(&r, feed);
    assert_eq!(ramps.last(), Some(&(level, 321)), "{ramps:?}");
    r.engine.stop_music_with(0);
}

#[test]
fn test_hearken_radio_names_freight_fate_to_the_station() {
    let mut r = hearken_rig();
    let server = IcyServer::start(sine_wav(2.0, 1), None);
    r.engine.play_radio_stream_with(&server.url, 0).unwrap();
    assert!(
        // Only the request's head matters here, and a loaded test machine
        // may take a while to dial, or dial twice.
        wait_for(Duration::from_secs(15), || server.connections() >= 1
            && !server.last_request().is_empty()),
        "the station was never called"
    );
    let request = server.last_request();
    let agent = format!(
        "User-Agent: FreightFate/{} (+https://orinks.net/freight-fate)\r\n",
        freight_fate::app::version()
    );
    assert!(request.contains(&agent), "{request}");
    assert!(!request.contains("Hearken"), "{request}");
    r.engine.stop_music_with(0);
}

#[test]
fn test_hearken_radio_stream_recreates_a_stalled_stream() {
    // Re-tuning the SAME url must rebuild a dead connection (the dock bed
    // or a network stall killed it); only a live stream is allowed to
    // dedupe.
    let mut r = hearken_rig();
    let server = IcyServer::start(sine_wav(6.0, 1), None);
    r.engine.play_radio_stream_with(&server.url, 100).unwrap();
    assert!(frames_until(&mut r, |r| r.engine.music_playing()));
    // One tune (a Shoutcast v1 station takes two sockets to call).
    let calls = server.connections();
    assert!(calls >= 1);
    // Live: the same url is a no-op.
    r.engine.play_radio_stream_with(&server.url, 100).unwrap();
    for _ in 0..20 {
        r.engine.update(0.01);
    }
    assert_eq!(server.connections(), calls);
    // The station's audio runs out -- a dead station -- once its buffer is
    // played (by hand here: the recording backend plays nothing) ...
    let feed = r.hearken().radio_stream().unwrap().feed();
    let mut out = vec![[0.0f32; 2]; 4_096];
    assert!(frames_until(&mut r, |r| {
        feed.read(&mut out);
        !r.engine.music_playing()
    }));
    // ... and the retune reconnects.
    r.engine.play_radio_stream_with(&server.url, 100).unwrap();
    assert!(frames_until(&mut r, |r| r.engine.music_playing()));
    assert!(
        server.connections() > calls,
        "the retune did not call again"
    );
    r.engine.stop_music_with(0);
}

#[test]
fn test_hearken_engine_model_matches_available_cuts_on_the_facade() {
    // The default engine uses only the complete licensed stereo ring.
    let Some(mut r) = recordings_rig() else {
        return;
    };
    let have_all_cuts = freight_fate::audio::stereo_engine_available();
    r.engine.engine_start_with(false);
    assert!(r.engine.engine_running());
    let h = r.hearken();
    if have_all_cuts {
        assert_eq!(h.engine_bands().len(), stereo_engine_band_count());
        assert!(h.engine_sound().is_none());
    } else {
        assert!(h.engine_bands().is_empty());
        assert!(h.engine_sound().is_none());
    }
    // rate targets follow RPM; repeated slides must be safe
    for rpm in [600.0, 1100.0, 1800.0, 2200.0, 900.0] {
        r.engine.set_engine_rpm_with(rpm, 0.7);
    }
    r.engine.engine_stop();
    assert!(!r.engine.engine_running());
    let h = r.hearken();
    assert!(h.engine_sound().is_none());
    assert!(h.engine_bands().is_empty());
}

#[test]
fn test_engine_voice_setting_switches_models_live() {
    let Some(mut r) = recordings_rig() else {
        return;
    };
    let have_all_cuts = freight_fate::audio::stereo_engine_available();
    r.engine.set_engine_voice(true); // classic
    r.engine.engine_start_with(false);
    assert!(r.hearken().engine_bands().is_empty());
    assert!(r.hearken().engine_sound().is_some());
    if have_all_cuts {
        r.engine.set_engine_voice(false); // back to real, live, mid-run
        assert!(r.engine.engine_running());
        assert_eq!(r.hearken().engine_bands().len(), stereo_engine_band_count());
        assert!(r.hearken().engine_sound().is_none());
    }
    r.engine.engine_stop();
}

#[test]
fn test_recorded_jake_ships_without_the_retired_synthesized_cuts() {
    if !shipped_sounds() {
        return;
    }
    assert!(shipped_sound_exists(JAKE_RECORDED_KEY));
    for removed in [
        "engine/jake_1600_synth",
        "engine/jake_1200",
        "engine/jake_1400",
        "engine/jake_1800",
        "engine/jake_2000",
        "engine/jake_2200",
    ] {
        assert!(
            !shipped_sound_exists(removed),
            "synthesized jake asset {removed} should be removed from shipped sounds"
        );
    }
}

#[test]
fn test_jake_bands_always_route_to_recorded_jake() {
    let Some(mut r) = recordings_rig() else {
        return;
    };
    assert!(r.engine.has_asset(JAKE_RECORDED_KEY));
    for key in [
        JAKE_RECORDED_KEY,
        "engine/jake_1800",
        "engine/jake_1600_synth",
    ] {
        r.engine.start_loop_with(CH_JAKE, key, 0.5, 300);
        let entry = r.engine.backend().loop_entry(CH_JAKE).unwrap();
        assert_eq!(entry.0, JAKE_RECORDED_KEY);
        assert_eq!(entry.1, 0.5);
    }
    r.engine.stop_loop(CH_JAKE);
}

#[test]
fn test_classic_voice_prefers_the_original_recording() {
    // Settings "classic" promises the 1.8.x engine. Its cut ships under
    // its own key (engine_classic/idle) precisely because the licensed
    // overlay owns engine/idle -- with the rebuilt bank installed the
    // shared key is the rebuilt cut, and classic must not quietly follow
    // it.
    assert!(asset_bytes(ENGINE_CLASSIC_LOOP_KEY, SFX_EXTENSIONS).is_some());
    let mut r = hearken_rig();
    r.hearken_mut().record_requested_keys(true);
    r.engine.set_engine_voice(true); // classic
    r.engine.engine_start_with(false);
    let h = r.hearken();
    assert!(h
        .requested_keys()
        .iter()
        .any(|k| k == ENGINE_CLASSIC_LOOP_KEY));
    assert!(h.engine_bands().is_empty());
    assert!(h.engine_sound().is_some());
    r.engine.engine_stop();
}

#[test]
fn test_hearken_engine_has_no_legacy_fallback_without_stereo_cuts() {
    let Some(mut r) = recordings_rig() else {
        return;
    };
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
    for rpm in [600.0, 1500.0, 2200.0] {
        r.engine.set_engine_rpm_with(rpm, 0.5);
    }
    r.engine.engine_stop();
}

#[test]
fn test_silent_engine_start_skips_the_ignition_crank() {
    let Some(mut r) = recordings_rig() else {
        return;
    };
    r.hearken_mut().record_requested_keys(true);
    r.engine.engine_start_with(false); // resume / menu-return path
    assert!(r.engine.engine_running());
    let h = r.hearken();
    assert!(!h.requested_keys().iter().any(|k| k == "engine/start")); // the crank must not replay
    let have_stereo = freight_fate::audio::stereo_engine_available();
    assert_eq!(
        h.engine_bands().len(),
        usize::from(have_stereo) * stereo_engine_band_count()
    );
    assert!(h.engine_sound().is_none());
    r.engine.engine_stop();
}

#[test]
fn test_default_engine_start_does_not_fall_back_to_the_old_crank() {
    let Some(mut r) = recordings_rig() else {
        return;
    };
    r.hearken_mut().set_key_filter(Some(Box::new(|key: &str| {
        !key.starts_with("engine_stereo/")
    })));
    r.hearken_mut().record_requested_keys(true);
    r.engine.engine_start();
    assert!(r.engine.engine_running());
    assert!(!r.engine.engine_starting());
    assert!(r
        .hearken()
        .requested_keys()
        .iter()
        .all(|key| key != "engine/start"));
    r.engine.engine_stop();
}

#[test]
fn test_classic_engine_start_plays_only_the_crank() {
    let Some(mut r) = recordings_rig() else {
        return;
    };
    r.engine.set_engine_voice(true);
    r.hearken_mut().record_requested_keys(true);
    r.engine.engine_start(); // deliberate ignition
    let h = r.hearken();
    assert!(h.requested_keys().iter().any(|k| k == "engine/start"));
    assert!(h.engine_bands().is_empty());
    assert!(h.engine_sound().is_none());
    assert!(r.engine.engine_starting());
    r.engine.engine_stop();
}

#[test]
fn test_classic_running_engine_starts_only_after_crank_finishes() {
    let Some(mut r) = recordings_rig() else {
        return;
    };
    r.engine.set_engine_voice(true);
    r.engine.engine_start();
    let crank = r.channel("engine/start");
    assert_eq!(r.hearken().engine_intro_gain(), 0.0);
    r.engine.update(10.0);
    assert!(r.rec.is_playing(crank));
    assert!(r.hearken().engine_bands().is_empty());
    assert!(r.hearken().engine_sound().is_none());
    r.rec.finish(crank);
    let before = r.rec.calls().len();
    r.engine.update(0.0);
    assert!(!r.engine.engine_starting());
    assert!(r.hearken().engine_bands().is_empty());
    assert!(r.hearken().engine_sound().is_some());
    assert!(r.rec.calls()[before..].iter().any(|call| matches!(
        call,
        Call::SetMixRamped { mix, ramps, .. } if mix.gain > 0.0 && ramps.gain_ms == 10
    )));
    let h = r.hearken();
    assert_eq!(h.engine_intro_gain(), 1.0);
    assert_eq!(h.fade_count(), 0); // finished fades are dropped
    r.engine.engine_stop();
}

#[test]
fn test_classic_engine_starting_true_during_crank_then_clears() {
    let Some(mut r) = recordings_rig() else {
        return;
    };
    r.engine.set_engine_voice(true);
    r.engine.engine_start(); // deliberate ignition
    assert!(r.engine.engine_starting());
    r.rec.finish(r.channel("engine/start"));
    r.engine.update(0.05);
    assert!(!r.engine.engine_starting()); // loop has taken over
    assert!(r.engine.engine_running());
    r.engine.engine_stop();
}

#[test]
fn test_silent_engine_start_is_never_marked_starting() {
    let Some(mut r) = recordings_rig() else {
        return;
    };
    r.engine.engine_start_with(false); // resume / menu-return path
    assert!(!r.engine.engine_starting()); // no crank, nothing to gate on
    r.engine.engine_stop();
}

#[test]
fn test_classic_engine_stop_clears_engine_starting() {
    let Some(mut r) = recordings_rig() else {
        return;
    };
    r.engine.set_engine_voice(true);
    r.engine.engine_start();
    assert!(r.engine.engine_starting());
    r.engine.engine_stop(); // stopping mid-crank must leave clean state
    assert!(!r.engine.engine_starting());
}

#[test]
fn test_null_backend_is_never_engine_starting() {
    assert!(!NullBackend::new().engine_starting());
}

#[test]
fn test_engine_stop_clears_pending_ignition() {
    let Some(mut r) = recordings_rig() else {
        return;
    };
    r.engine.set_engine_voice(true);
    r.engine.engine_start();
    let crank = r.channel("engine/start");
    assert!(r.rec.is_playing(crank));
    r.engine.engine_stop();
    assert!(!r.rec.is_playing(crank));
    let h = r.hearken();
    assert_eq!(h.fade_count(), 0);
    assert_eq!(h.engine_intro_gain(), 1.0);
}

#[test]
fn test_road_noise_loop_tracks_speed() {
    let Some(mut r) = recordings_rig() else {
        return;
    };
    r.engine.set_road_noise(30.0);
    let entry = r.engine.backend().loop_entry(CH_ROAD).expect("road loop");
    assert_eq!(entry.0, "vehicle/road");
    assert_eq!(entry.1, 1.0);
    r.engine.set_road_noise(0.0);
    assert!(r.engine.backend().loop_entry(CH_ROAD).is_none());
}

#[test]
fn test_new_context_loops_enter_mixer_at_full_gain() {
    let Some(mut r) = recordings_rig() else {
        return;
    };
    r.engine.set_wind(2.0);
    let entry = r.engine.backend().loop_entry(CH_WEATHER_B).unwrap();
    assert_eq!(entry.0, "weather/wind");
    assert_eq!(entry.1, 1.0);
    r.engine.set_ambient(Some("poi/facility_gate"));
    let entry = r.engine.backend().loop_entry(CH_AMBIENT).unwrap();
    assert_eq!(entry.0, "poi/facility_gate");
    assert_eq!(entry.1, 1.0);
    assert_eq!(ENGINE_LOOP_GAIN, 1.0);
}

#[test]
fn test_horn_uses_reserved_loop_slot() {
    let Some(mut r) = recordings_rig() else {
        return;
    };
    r.engine.horn_start();
    assert_eq!(
        r.engine.backend().loop_entry(CH_HORN).unwrap().0,
        "vehicle/horn"
    );
    r.engine.horn_stop();
    assert!(r.engine.backend().loop_entry(CH_HORN).is_none());
}

#[test]
fn test_stop_world_drops_the_liquid_surge_wash() {
    // A tank still sloshing when the pause menu opens must not be heard
    // through it: stop_world is what the pause menu calls, and the surge
    // wash is a gated world loop like the jake and the air, not music or a
    // menu sound that should survive a pause.
    let Some(mut r) = recordings_rig() else {
        return;
    };
    r.engine
        .start_loop_with(CH_SURGE, "vehicle/liquid_wash", 0.5, 90);
    assert!(r.engine.backend().loop_entry(CH_SURGE).is_some());
    r.engine.stop_world();
    assert!(r.engine.backend().loop_entry(CH_SURGE).is_none());
}

#[test]
fn test_stop_world_drops_the_scale_bed_and_lane_guide_tone() {
    // Both are plain per-frame loops with no dead-man's switch of their own
    // (unlike the alert and siren): leaving the drive with either still
    // running left it playing into the main menu until the game closed.
    let Some(mut r) = recordings_rig() else {
        return;
    };
    r.engine
        .start_loop_with(CH_SCALE, "poi/weigh_station_lane", 0.5, 90);
    r.engine
        .start_loop_with(CH_LANE_GUIDE, "ui/menu_select", 0.5, 90);
    assert!(r.engine.backend().loop_entry(CH_SCALE).is_some());
    assert!(r.engine.backend().loop_entry(CH_LANE_GUIDE).is_some());
    r.engine.stop_world();
    assert!(r.engine.backend().loop_entry(CH_SCALE).is_none());
    assert!(r.engine.backend().loop_entry(CH_LANE_GUIDE).is_none());
}

#[test]
fn test_stop_world_clears_the_tire_material_before_a_menu() {
    use freight_fate::audio::CH_TIRE_MATERIAL;

    let Some(mut r) = recordings_rig() else {
        return;
    };
    r.engine
        .start_loop_with(CH_TIRE_MATERIAL, "vehicle/concrete_roll", 0.55, 400);
    assert!(r.engine.backend().loop_entry(CH_TIRE_MATERIAL).is_some());
    r.engine.stop_world();
    assert!(r.engine.backend().loop_entry(CH_TIRE_MATERIAL).is_none());
}

#[test]
fn test_stop_world_releases_all_parked_cab_power_loops() {
    use freight_fate::audio::{
        CH_APU, CH_APU_TRANSITION, CH_CAB_FAN, CH_REEFER, CH_REEFER_COMPRESSOR, CH_REEFER_ENGAGE,
    };

    let Some(mut r) = recordings_rig() else {
        return;
    };
    let channels = [
        CH_APU,
        CH_APU_TRANSITION,
        CH_CAB_FAN,
        CH_REEFER,
        CH_REEFER_COMPRESSOR,
        CH_REEFER_ENGAGE,
    ];
    for channel in channels {
        r.engine
            .start_loop_with(channel, "ui/menu_select", 0.5, 400);
        assert!(r.engine.backend().loop_entry(channel).is_some());
    }
    r.engine.stop_world();
    for channel in channels {
        assert!(r.engine.backend().loop_entry(channel).is_none());
    }
}

#[test]
fn test_hearken_horn_sustains_then_rings_out_on_release() {
    let Some(mut r) = recordings_rig() else {
        return;
    };
    r.engine.horn_start();
    r.engine.horn_start(); // key autorepeat must not stack a second horn
    assert_eq!(r.hearken().sustain_channels(), vec![CH_HORN]);
    let sound = r.hearken().loop_sound(CH_HORN).unwrap();
    r.engine.horn_stop();
    // The loop is released and the channel handed off, but the sound keeps
    // playing its release tail.
    let h = r.hearken();
    assert!(h.sustain_channels().is_empty());
    assert!(r.engine.backend().loop_entry(CH_HORN).is_none());
    assert!(h.pool().is_playing(sound));
}

#[test]
fn test_hearken_horn_press_during_release_tail_does_not_stack() {
    let Some(mut r) = recordings_rig() else {
        return;
    };
    r.engine.horn_start();
    let first = r.channel("vehicle/horn");
    r.engine.horn_stop(); // tail is now ringing out on the channel
    let tail = r
        .hearken()
        .releasing_entry(CH_HORN)
        .expect("a ringing tail");
    assert!(r.hearken().pool().is_playing(tail.1));
    let plays = r.rec.played().len();
    r.engine.horn_start();
    r.engine.horn_start(); // repeated keydown must still be a single attack
    let h = r.hearken();
    assert_eq!(h.sustain_channels(), vec![CH_HORN]);
    assert!(h.releasing_entry(CH_HORN).is_none());
    assert_ne!(h.loop_sound(CH_HORN), Some(tail.1));
    assert_eq!(r.rec.played().len(), plays + 1);
    assert!(r.rec.calls().iter().any(|call| matches!(
        call,
        Call::Stop { channel, fade_ms: 12 } if *channel == first
    )));
}

#[test]
fn test_hearken_radio_failed_connect_reports_on_the_next_call() {
    // A connect that never produces audio fails on the NEXT call for the
    // same URL -- when the driving state's reconnect loop retries -- and
    // a later tune back starts a fresh attempt.
    let mut r = hearken_rig();
    // A server that takes each connection and hangs up before a byte of
    // audio. A freed port was flaky: another process can take it, and on
    // Windows a connect to a closed port can take seconds to be refused.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://127.0.0.1:{}/dead",
        listener.local_addr().unwrap().port()
    );
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            drop(stream);
        }
    });
    r.engine.play_radio_stream_with(&url, 100).unwrap(); // silence: the caller's retry cue
    let h = r.hearken_mut();
    h.settle_radio(Duration::from_secs(10));
    assert_eq!(h.radio_failed_url(), Some(url.as_str()));
    assert!(h.radio_connecting_url().is_none());
    let err = r.engine.play_radio_stream_with(&url, 100).unwrap_err();
    assert_eq!(err.message, "radio stream unavailable");
    // The latch is spent: the third call is a fresh connect.
    r.engine.play_radio_stream_with(&url, 100).unwrap();
    let h = r.hearken_mut();
    h.settle_radio(Duration::from_secs(10));
    assert_eq!(h.radio_failed_url(), Some(url.as_str()));
}

#[test]
fn test_play_music_file_reads_the_file_and_refuses_what_it_cannot() {
    // Over the device the environment gives (silent here), so the decode is
    // Hearken's own: a recording backend would take any bytes.
    let mut r = rig();
    let tmp = tempfile::tempdir().unwrap();
    let track = tmp.path().join("song.wav");
    std::fs::write(&track, sine_wav(1.0, 2)).unwrap();
    let path = track.to_str().unwrap().to_string();
    r.engine.play_music_file_with(&path, 50).unwrap();
    let h = r.engine.hearken().unwrap();
    assert_eq!(h.music_track(), Some(format!("file:{path}").as_str()));
    assert!(h.music_sound().is_some());
    let missing = tmp.path().join("missing.wav").to_str().unwrap().to_string();
    let err = r.engine.play_music_file(&missing).unwrap_err();
    assert_eq!(err.message, format!("could not read {missing}"));
    let garbage = tmp.path().join("garbage.wav");
    std::fs::write(&garbage, b"not audio at all").unwrap();
    let garbage = garbage.to_str().unwrap().to_string();
    let err = r.engine.play_music_file(&garbage).unwrap_err();
    assert_eq!(err.message, format!("could not decode {garbage}"));
    // A refused file left the channel empty (the previous track was
    // faded out before the attempt, as in the Python backend).
    assert!(r.engine.hearken().unwrap().music_track().is_none());
}

/// The `(key, volume)` plays a recording backend saw.
type Played = Rc<RefCell<Vec<(String, f64)>>>;

/// A recording backend: the facade over it, its plays recorded, and a
/// fake asset universe (the Python `_bank_facade`).
struct RecordingBackend {
    buses: Buses,
    played: Played,
}

impl AudioBackend for RecordingBackend {
    fn name(&self) -> &'static str {
        "recording"
    }
    fn enabled(&self) -> bool {
        true
    }
    fn buses(&self) -> &Buses {
        &self.buses
    }
    fn buses_mut(&mut self) -> &mut Buses {
        &mut self.buses
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
    fn play(&mut self, key: &str, volume: f64, _pan: f64) {
        self.played.borrow_mut().push((key.to_string(), volume));
    }
}

fn bank_facade(present: &[&str]) -> (AudioEngine, Played) {
    let played = Rc::new(RefCell::new(Vec::new()));
    let mut a = AudioEngine::with_backend(Box::new(RecordingBackend {
        buses: Buses::new(),
        played: Rc::clone(&played),
    }));
    let present: Vec<String> = present.iter().map(|k| k.to_string()).collect();
    a.set_asset_probe(Some(Box::new(move |key: &str| {
        present.iter().any(|p| p == key)
    })));
    (a, played)
}

#[test]
fn test_play_bank_cycles_every_cut_without_immediate_repeats() {
    let cuts = ["vehicle/hit_01", "vehicle/hit_02", "vehicle/hit_03"];
    let (mut a, played) = bank_facade(&cuts);
    for _ in 0..30 {
        a.play_bank("vehicle/hit", "vehicle/fallback");
    }
    let played = played.borrow();
    let keys: Vec<&str> = played.iter().map(|(k, _v)| k.as_str()).collect();
    let mut seen: Vec<&str> = keys.clone();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen, cuts);
    // Shuffled full cycles: every block of three is a permutation of the
    // bank, and no cut ever lands twice in a row across cycle seams.
    for block in keys.chunks(3) {
        let mut block: Vec<&str> = block.to_vec();
        block.sort_unstable();
        assert_eq!(block, cuts);
    }
    assert!(keys.windows(2).all(|w| w[0] != w[1]));
    // The per-trigger level jitter stays inside its band.
    assert!(played.iter().all(|(_k, vol)| (0.85..=1.17).contains(vol)));
}

#[test]
fn test_play_bank_falls_back_to_the_classic_cue() {
    let (mut a, played) = bank_facade(&[]);
    a.play_bank_with("vehicle/hit", "vehicle/fallback", 0.6, 0.0);
    assert_eq!(
        *played.borrow(),
        vec![("vehicle/fallback".to_string(), 0.6)] // exact volume: no jitter on fallback
    );
}

#[test]
fn test_truck_shift_prefers_the_cab_bank_and_keeps_the_existing_fallbacks() {
    for (available, expected) in [
        (
            &["vehicle/shift_auto_01", "vehicle/shift_cab_01"][..],
            "vehicle/shift_cab_01",
        ),
        (&["vehicle/shift_auto_01"][..], "vehicle/shift_auto_01"),
        (&[][..], "vehicle/gear_shift"),
    ] {
        let (mut audio, played) = bank_facade(available);
        audio.play_bank_with("vehicle/shift_auto", "vehicle/gear_shift", 0.4, 0.0);
        assert_eq!(played.borrow()[0].0, expected);
    }
}

#[test]
fn test_service_brake_prefers_the_new_bank_and_keeps_both_fallbacks() {
    let new_cuts = [
        "action/brake_apply_01",
        "action/brake_apply_02",
        "action/brake_apply_03",
        "action/brake_apply_04",
        "action/brake_apply_05",
        "action/brake_apply_06",
    ];
    let old_cuts = ["vehicle/brake_clunk_01", "vehicle/brake_clunk_02"];
    let available: Vec<_> = new_cuts.into_iter().chain(old_cuts).collect();
    let (mut audio, played) = bank_facade(&available);
    let gain = 0.525;
    for _ in 0..12 {
        audio.play_bank_with("vehicle/brake_clunk", "vehicle/brake_air", gain, 0.0);
    }
    let played = played.borrow();
    for cycle in played.chunks_exact(new_cuts.len()) {
        let mut keys: Vec<_> = cycle.iter().map(|(key, _)| key.as_str()).collect();
        keys.sort_unstable();
        assert_eq!(keys, new_cuts);
    }
    assert_eq!(played.len(), 12);
    assert!(played.windows(2).all(|pair| pair[0].0 != pair[1].0));
    assert!(played
        .iter()
        .all(|(_, volume)| (gain * BANK_JITTER.0..=gain * BANK_JITTER.1).contains(volume)));

    let (mut audio, played) = bank_facade(&old_cuts);
    audio.play_bank_with("vehicle/brake_clunk", "vehicle/brake_air", gain, 0.0);
    assert!(old_cuts.contains(&played.borrow()[0].0.as_str()));

    let (mut audio, played) = bank_facade(&[]);
    audio.play_bank_with("vehicle/brake_clunk", "vehicle/brake_air", gain, 0.0);
    assert_eq!(*played.borrow(), [("vehicle/brake_air".to_owned(), gain)]);
}

#[test]
fn test_has_asset_caches_the_lookup() {
    let (mut a, _played) = bank_facade(&["vehicle/ebrake"]);
    assert!(a.has_asset("vehicle/ebrake"));
    assert!(!a.has_asset("vehicle/not_there"));
    a.set_asset_probe(Some(Box::new(|_key: &str| false)));
    assert!(a.has_asset("vehicle/ebrake")); // cached, not re-probed
}

#[test]
fn a_burst_of_menu_movement_sounds_once_per_frame_without_swallowing_select() {
    let (mut engine, played) = bank_facade(&[]);
    for _ in 0..7 {
        engine.play("ui/menu_move");
    }
    engine.play("ui/menu_select");
    engine.update(1.0 / 60.0);
    engine.play("ui/menu_move");
    let log = played.borrow();
    let keys: Vec<_> = log.iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(keys, ["ui/menu_move", "ui/menu_select", "ui/menu_move"]);
}

#[test]
fn test_hearken_one_shots_play_to_their_end() {
    // A one-shot is handed to the pool and nobody keeps its handle; the
    // pool must keep it sounding until playback ends, or every one-shot
    // (menu sounds, horn, warnings) is cut off instantly.
    let Some(mut r) = recordings_rig() else {
        return;
    };
    r.engine.play("ui/menu_move");
    let channel = r.channel("ui/menu_move");
    let sound = r
        .hearken()
        .pool()
        .live()
        .into_iter()
        .find(|live| live.key == "ui/menu_move")
        .expect("the one-shot is live in the pool")
        .sound;
    for _ in 0..10 {
        r.engine.update(0.05);
    }
    assert!(r.rec.is_playing(channel)); // the one-shot really started
    assert!(
        r.hearken().pool().is_playing(sound),
        "cut off before its end"
    );
    assert!(!r
        .rec
        .calls()
        .iter()
        .any(|call| matches!(call, Call::Stop { channel: c, .. } if *c == channel)));
    // Once it ends, the pool lets it go.
    r.rec.finish(channel);
    r.engine.update(0.05);
    assert!(!r.hearken().pool().is_playing(sound));
}

#[test]
fn test_hearken_fading_loops_stay_alive_during_fade() {
    let key = "weather/test_mixer_fade";
    ff_core::assets_pack::register_generated_sound(key, sine_wav(0.1, 1), "wav");
    let mut r = hearken_rig();
    r.engine.set_weather_with(Some(key), 0.8);
    ff_core::assets_pack::unregister_generated_sound(key);
    let channel = r.channel(key);
    let sound = r
        .hearken()
        .pool()
        .live()
        .into_iter()
        .find(|live| live.key == key)
        .expect("weather loop is live")
        .sound;

    r.engine.update(1.2); // Finish the fade-in before measuring the fade-out.
    let full_gain = r.rec.last_mix(channel).unwrap().gain;
    assert!(full_gain > 0.0);

    r.engine.set_weather(None);
    assert!(r.hearken().loop_channels().is_empty());
    assert!(r.hearken().pool().is_playing(sound));
    assert_eq!(r.rec.last_mix(channel).unwrap().gain, full_gain);

    let mut previous_gain = full_gain;
    for frame in 1..=23 {
        // The game requests no rain every frame. This must leave the
        // original fade progressing and the outgoing source alive.
        r.engine.set_weather(None);
        r.engine.update(0.05);
        let gain = r.rec.last_mix(channel).unwrap().gain;
        assert!(gain > 0.0 && gain < previous_gain, "frame {frame}: {gain}");
        assert!(r.rec.is_playing(channel));
        assert!(r.hearken().pool().is_playing(sound));
        if frame == 12 {
            assert!((gain / full_gain - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5);
        }
        previous_gain = gain;
    }
    let stop_calls = |calls: Vec<Call>| {
        calls
            .into_iter()
            .filter(|call| matches!(call, Call::Stop { channel: c, .. } if *c == channel))
            .collect::<Vec<_>>()
    };
    assert!(stop_calls(r.rec.calls()).is_empty());

    r.engine.set_weather(None);
    r.engine.update(0.051); // Cross 1200 ms total.
    assert!(!r.rec.is_playing(channel));
    assert!(!r.hearken().pool().is_playing(sound));
    assert!(!r
        .hearken()
        .pool()
        .live()
        .iter()
        .any(|live| live.sound == sound));
    assert!(r.rec.last_mix(channel).unwrap().gain < 1e-6);
    assert_eq!(
        stop_calls(r.rec.calls()),
        [Call::Stop {
            channel,
            fade_ms: 0,
        }]
    );
}

#[test]
fn test_hearken_headless_uses_the_silent_backend() {
    // The rig sets SDL_AUDIODRIVER=dummy, which must route Hearken to its
    // silent backend so CI runs the full pipeline without hardware, and
    // must not read as a missing device.
    let mut r = rig();
    assert!(r.engine.enabled());
    let h = r.engine.hearken().unwrap();
    assert_eq!(h.pool().backend_name(), "silent");
    assert!(!h.no_device());
    assert!(!r.engine.take_silence_notice());
}

#[test]
fn test_hearken_road_noise_rate_changes_with_speed() {
    let Some(mut r) = recordings_rig() else {
        return;
    };
    r.engine.set_road_noise(15.0);
    let rate = r.hearken().road_noise_rate().unwrap();
    assert!((rate - 0.93).abs() < 1e-6);
}

#[path = "audio_backend_jake.rs"]
mod jake;
