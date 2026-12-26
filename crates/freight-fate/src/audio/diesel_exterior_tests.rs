use crate::audio::backend::AudioBackend;
use ff_core::assets_pack::{register_generated_sound, unregister_generated_sound};
use hearken::audio::{Call, RecordingBackend};

use super::*;

fn pcm(frames: usize) -> Vec<u8> {
    let mut bytes = ff_core::wav::pcm16_header(2 * frames, 2, CAB_SAMPLE_RATE);
    bytes.resize(bytes.len() + 4 * frames, 1);
    bytes
}

fn close(actual: f32, expected: f64) {
    assert!(
        (f64::from(actual) - expected).abs() < 1e-6,
        "{actual} != {expected}"
    );
}

struct ExteriorClips([String; 2]);

impl ExteriorClips {
    fn register(bank: Bank, bay_frames: usize, stack_frames: usize) -> Self {
        let clips = Self(ExteriorMic::ALL.map(|mic| format!("{}/{}", bank.family(), mic.name())));
        for (key, frames) in clips.0.iter().zip([bay_frames, stack_frames]) {
            register_generated_sound(key, pcm(frames), "wav");
        }
        clips
    }
}

impl Drop for ExteriorClips {
    fn drop(&mut self) {
        for key in &self.0 {
            unregister_generated_sound(key);
        }
    }
}

#[test]
fn exterior_clips_require_their_own_frame_count_in_a_known_family() {
    for bank in BANKS {
        for (suffix, cycles) in [("bay", 14), ("stack", 15)] {
            let key = format!("{}/{suffix}", bank.family());
            let frames = cycles * 9_600;
            assert!(is_layer(&key));
            assert!(diesel_loop_samples(&key, &pcm(frames)).is_some());
            assert!(diesel_loop_samples(&key, &pcm(frames - 1)).is_none());
            assert!(diesel_loop_samples(&key, &pcm(96_000)).is_none());
            let mut wrong_rate = pcm(frames);
            wrong_rate[24..28].copy_from_slice(&44_100u32.to_le_bytes());
            assert!(diesel_loop_samples(&key, &wrong_rate).is_none());
        }
    }
    assert!(!is_layer("diesel/future/bay"));
}

#[test]
fn exterior_mics_share_crank_and_pitch_but_follow_view_and_load() {
    let clips = ExteriorClips::register(Bank::HeavyHauler, 14 * 9_600, 15 * 9_600);
    let (backend, recording) = RecordingBackend::new();
    let mut engine = HearkenBackend::with_backend(Box::new(backend));
    engine.select_truck_engine("heavy_hauler");
    let starter = Bank::HeavyHauler.starter();
    let prefix = cab_start_frames(&engine.sfx_bytes(starter).unwrap())
        .unwrap()
        .div_ceil(2);
    let playback_keys = clips.0.each_ref().map(|key| format!("{key}@{prefix}"));
    engine.engine_start(true);
    assert_eq!(engine.running_bank, Some(Bank::HeavyHauler));
    let channels = playback_keys
        .each_ref()
        .map(|key| recording.channel_of(key).unwrap());
    let calls = recording.calls();
    for ((key, channel), (cycles, bus)) in playback_keys
        .iter()
        .zip(channels)
        .zip([(14, DIESEL_BAY_BUS), (15, DIESEL_STACK_BUS)])
    {
        let play = calls
            .iter()
            .find(|call| matches!(call, Call::Play { channel: id, .. } if *id == channel));
        let Some(Call::Play {
            clip: Some(clip),
            looping,
            mix,
            ..
        }) = play
        else {
            panic!("missing prerolled clip {key}");
        };
        assert!(looping);
        assert_eq!(mix.pitch, 0.5);
        assert_eq!(mix.gain, 0.0);
        assert_eq!(clip.len(), 44 + 4 * (prefix + cycles * CYCLE_FRAMES));
        assert!(clip[44..44 + 4 * prefix].iter().all(|&byte| byte == 0));
        assert!(calls.contains(&Call::SetLoopRegion {
            channel,
            region: LoopRegion::from(prefix as f64 / f64::from(CAB_SAMPLE_RATE)),
        }));
        assert!(engine
            .audio
            .live()
            .iter()
            .any(|sound| sound.key == *key && sound.bus == bus));
        assert!(!recording.inserted(channel));
    }

    engine.set_audio_view(AudioView::Hood);
    assert!(channels
        .iter()
        .all(|&channel| recording.last_mix(channel).unwrap().gain == 0.0));
    recording.finish(recording.channel_of(starter).unwrap());
    engine.update(0.3);
    let gain = |i: usize| recording.last_mix(channels[i]).unwrap().gain;
    engine.mix_bank(1_320.0, 0.0, 0.5, 0);
    close(gain(0), 0.5 * 0.68 * 0.85);
    close(gain(1), 0.5 * 0.13 * 0.36);
    assert!(engine
        .engine_bands
        .iter()
        .all(|band| (band.last_rate - 1.1).abs() < 1e-9));

    engine.mix_bank(1_320.0, 1.0, 0.5, 0);
    close(gain(0), 0.5 * 0.68);
    close(gain(1), 0.5 * 0.13);
    engine.set_audio_view(AudioView::Chase);
    close(gain(0), 0.5 * 0.13);
    close(gain(1), 0.5 * 0.90);
    assert!(channels.iter().all(|channel| recording.calls().iter().any(|call| {
        matches!(call, Call::SetMixRamped { channel: id, ramps, .. } if id == channel && ramps.gain_ms == 200)
    })));

    let exhaust = recording.last_mix(channels[1]).unwrap();
    engine.powertrain.set_window(0.95, 200);
    assert_eq!(recording.last_mix(channels[1]).unwrap(), exhaust);
    engine.set_engine_pan(0.4);
    assert_eq!(recording.last_mix(channels[1]).unwrap().pan, 0.4);
    engine.set_listening_mode(ff_core::settings::ListeningMode::Mono);
    for channel in channels {
        assert_eq!(recording.last_mix(channel).unwrap().pan, 0.0);
    }
    engine.set_audio_view(AudioView::Driver);
    assert_eq!([gain(0), gain(1)], [0.0; 2]);
    let plays = recording.played();
    assert!(playback_keys
        .iter()
        .all(|key| plays.iter().filter(|&played| played == key).count() == 1));

    engine.engine_stop(true);
    assert!(engine.engine_bands.is_empty());
    for channel in channels {
        assert!(recording.calls().contains(&Call::Stop {
            channel,
            fade_ms: 80
        }));
    }
}

#[test]
fn invalid_or_refused_mics_and_absent_character_leave_the_rest_of_the_bank() {
    let clips = ExteriorClips::register(Bank::Classic, 96_000, 15 * 9_600);
    for refuse_stack in [false, true] {
        let (backend, recording) = RecordingBackend::new();
        let mut engine = HearkenBackend::with_backend(Box::new(backend));
        engine.select_truck_engine("old_longnose");
        engine.set_key_filter(Some(Box::new(|key| !key.starts_with("diesel/character/"))));
        if refuse_stack {
            recording.refuse(&clips.0[1]);
        }
        engine.engine_start(false);
        assert_eq!(engine.running_bank, Some(Bank::Classic));
        assert_eq!(
            engine
                .engine_bands
                .iter()
                .map(|band| band.band)
                .collect::<Vec<_>>(),
            if refuse_stack {
                vec![0, 1, 2, 3]
            } else {
                vec![0, 1, 2, 3, STACK_BAND]
            },
        );
        assert!(recording.channel_of(&clips.0[0]).is_none());
        engine.mix_bank(1_320.0, 0.6, 0.8, 0);
        let interior_energy = engine.engine_bands[..4]
            .iter()
            .map(|band| band.last_volume.powi(2))
            .sum::<f64>();
        assert!((interior_energy - 0.64).abs() < 1e-6);
        if !refuse_stack {
            let channel = recording.channel_of(&clips.0[1]).unwrap();
            assert_eq!(recording.last_mix(channel).unwrap().gain, 0.0);
            engine.set_audio_view(AudioView::Chase);
            close(
                recording.last_mix(channel).unwrap().gain,
                0.8 * 0.90 * (0.36 + 0.64 * 0.6),
            );
        }
    }
}
