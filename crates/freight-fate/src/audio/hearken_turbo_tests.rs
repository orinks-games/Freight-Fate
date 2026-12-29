use ff_core::assets_pack::{register_generated_sound, unregister_generated_sound};
use ff_core::settings::EngineVoiceMode;
use hearken::audio::{Call, Recorder, RecordingBackend};

use super::*;
use crate::audio::backend::AudioBackend;
use crate::audio::hearken_clips::FfClips;
use crate::audio::hearken_powertrain::{RELEASE_BUS, SPOOL_BUS};
use crate::audio::CH_ALERT;

struct Clip {
    key: &'static str,
    bytes: Vec<u8>,
}

impl Clip {
    fn register(key: &'static str, sample: i16) -> Self {
        let bytes = ff_core::wav::pcm16_wav(&[sample; 256], 1, 48_000);
        register_generated_sound(key, bytes.clone(), "ogg");
        Self { key, bytes }
    }
}

impl Drop for Clip {
    fn drop(&mut self) {
        unregister_generated_sound(self.key);
    }
}

fn clip_played(recording: &Recorder, key: &str) -> Arc<[u8]> {
    recording
        .calls()
        .into_iter()
        .rev()
        .find_map(|call| match call {
            Call::Play { key: got, clip, .. } if key == got => clip,
            _ => None,
        })
        .unwrap_or_else(|| panic!("no clip played for {key}"))
}

fn stock(key: &str) -> Arc<[u8]> {
    FfClips::sfx(key).unwrap().0
}

#[test]
fn turbo_follows_the_running_bank_and_keeps_logical_keys_and_live_handles() {
    let fleet_boost = Clip::register("diesel/fleet/boost", 111);
    let fleet_unload = Clip::register("diesel/fleet/unload", 222);
    let touring_boost = Clip::register("diesel/touring/boost", 333);
    let (backend, recording) = RecordingBackend::new();
    let mut engine = HearkenBackend::with_backend(Box::new(backend));
    engine.select_truck_engine("rig");
    engine.engine_start(false);
    assert_eq!(engine.running_bank, Some(Bank::Fleet));
    engine.record_requested_keys(true);
    engine.start_loop(CH_TURBO, TURBO_SPOOL_KEY, 0.25, TURBO_FADE_MS);
    engine.play(TURBO_BLOWOFF_KEY, 0.3, 0.0);
    assert_eq!(*clip_played(&recording, TURBO_SPOOL_KEY), fleet_boost.bytes);
    assert_eq!(
        *clip_played(&recording, TURBO_BLOWOFF_KEY),
        fleet_unload.bytes
    );
    let original = engine.loop_sound(CH_TURBO).unwrap();
    let live = engine.audio.live();
    assert!(live
        .iter()
        .any(|sound| sound.sound == original && sound.bus == SPOOL_BUS));
    assert!(live
        .iter()
        .any(|sound| sound.key == TURBO_BLOWOFF_KEY && sound.bus == RELEASE_BUS));
    assert_eq!(
        engine.requested_keys(),
        [TURBO_SPOOL_KEY, TURBO_BLOWOFF_KEY]
    );
    for tick in 0..10 {
        engine.start_loop(
            CH_TURBO,
            TURBO_SPOOL_KEY,
            0.18 + f64::from(tick) * 0.02,
            TURBO_FADE_MS,
        );
        engine.set_loop_rate(CH_TURBO, 0.87);
        assert_eq!(engine.loop_sound(CH_TURBO), Some(original));
    }
    assert_eq!(engine.loop_rate(CH_TURBO), Some(0.87));
    assert_eq!(
        engine.requested_keys(),
        [TURBO_SPOOL_KEY, TURBO_BLOWOFF_KEY]
    );

    engine.select_truck_engine("interstate_condo");
    engine.play(TURBO_BLOWOFF_KEY, 0.3, 0.0);
    assert_eq!(
        *clip_played(&recording, TURBO_BLOWOFF_KEY),
        fleet_unload.bytes
    );
    engine.engine_stop(false);
    assert!(engine.loop_sound(CH_TURBO).is_none());
    engine.engine_start(false);
    assert_eq!(engine.running_bank, Some(Bank::Touring));
    // Model an older or incomplete pack even when the checkout has a
    // complete set of authored recordings installed.
    engine.bank_turbo.unload = None;
    engine.start_loop(CH_TURBO, TURBO_SPOOL_KEY, 0.25, TURBO_FADE_MS);
    assert_ne!(engine.loop_sound(CH_TURBO), Some(original));
    assert_eq!(
        *clip_played(&recording, TURBO_SPOOL_KEY),
        touring_boost.bytes
    );
    engine.play(TURBO_BLOWOFF_KEY, 0.3, 0.0);
    assert_eq!(
        clip_played(&recording, TURBO_BLOWOFF_KEY),
        stock(TURBO_BLOWOFF_KEY)
    );

    // The old bank wins when its replacement is missing, and a named
    // variant never bypasses a filter on the requested logical cue.
    engine.engine_stop(false);
    engine.set_key_filter(Some(Box::new(|key| {
        !key.starts_with("diesel/touring/") && key != TURBO_BLOWOFF_KEY
    })));
    engine.engine_start(true);
    assert_eq!(engine.running_bank, Some(Bank::Fleet));
    recording.clear();
    engine.start_loop(CH_TURBO, TURBO_SPOOL_KEY, 0.25, TURBO_FADE_MS);
    assert_eq!(*clip_played(&recording, TURBO_SPOOL_KEY), fleet_boost.bytes);
    engine.play(TURBO_BLOWOFF_KEY, 0.3, 0.0);
    assert!(!recording
        .played()
        .iter()
        .any(|key| key == TURBO_BLOWOFF_KEY));

    engine.start_loop(CH_ALERT, TURBO_SPOOL_KEY, 0.25, TURBO_FADE_MS);
    assert_eq!(
        clip_played(&recording, TURBO_SPOOL_KEY),
        stock(TURBO_SPOOL_KEY)
    );
}

#[test]
fn legacy_voices_and_refused_optional_clips_keep_the_stock_turbo() {
    let _boost = Clip::register("diesel/heavy/boost", 444);
    let _unload = Clip::register("diesel/heavy/unload", 555);
    let (backend, recording) = RecordingBackend::new();
    let mut engine = HearkenBackend::with_backend(Box::new(backend));
    engine.select_truck_engine("heavy_hauler");
    engine.engine_start(false);
    assert_eq!(engine.running_bank, Some(Bank::HeavyHauler));
    recording.fail_next_play("invalid optional spool clip");
    engine.start_loop(CH_TURBO, TURBO_SPOOL_KEY, 0.25, TURBO_FADE_MS);
    assert!(engine.bank_turbo.boost.is_none());
    assert!(engine.loop_sound(CH_TURBO).is_some());
    assert_eq!(
        clip_played(&recording, TURBO_SPOOL_KEY),
        stock(TURBO_SPOOL_KEY)
    );
    recording.fail_next_play("invalid optional release clip");
    engine.play(TURBO_BLOWOFF_KEY, 0.3, 0.0);
    assert!(engine.bank_turbo.unload.is_none());
    assert_eq!(
        clip_played(&recording, TURBO_BLOWOFF_KEY),
        stock(TURBO_BLOWOFF_KEY)
    );

    for mode in [EngineVoiceMode::Mack, EngineVoiceMode::Classic] {
        engine.engine_stop(false);
        engine.stop_loop(CH_TURBO, 0);
        engine.set_engine_voice_mode(mode);
        engine.engine_start(false);
        assert_eq!(engine.running_bank, None);
        recording.clear();
        engine.start_loop(CH_TURBO, TURBO_SPOOL_KEY, 0.25, TURBO_FADE_MS);
        engine.play(TURBO_BLOWOFF_KEY, 0.3, 0.0);
        for key in [TURBO_SPOOL_KEY, TURBO_BLOWOFF_KEY] {
            assert_eq!(clip_played(&recording, key), stock(key));
        }
    }
}

#[test]
fn quiet_trucks_do_not_prepare_a_turbo_voice_from_their_shared_bank() {
    let _city = Clip::register("diesel/city/boost", 666);
    let (backend, _) = RecordingBackend::new();
    let mut engine = HearkenBackend::with_backend(Box::new(backend));
    for truck in ["trainer_day_cab", "city_shuttle", "hand_me_down_sleeper"] {
        engine.select_truck_engine(truck);
        engine.engine_start(false);
        assert!(engine.running_bank.is_some(), "{truck}");
        assert!(
            engine.bank_turbo.boost.is_none() && engine.bank_turbo.unload.is_none(),
            "{truck}"
        );
        engine.engine_stop(false);
    }
}
