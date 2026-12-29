//! Recorded combustion and mechanical detail for truck-specific cab audio.
//! The anchors start once per ignition or resume. Their gains change with
//! RPM and load, with no clip preparation or voice starts during driving.

use hearken::audio::{
    Audio, Bus, CabSpeakers, CabSpeakersParams, CabTone, Insert, LoopRegion, Sound, Start,
};

use super::{smoothstep, STRAIN_START_LOAD};
use crate::audio::assets::asset_bytes;
use crate::audio::hearken_backend::HearkenBackend;
use crate::audio::hearken_clips::CAB_SAMPLE_RATE;
use crate::audio::hearken_ladder::{parse_manifest, pull_share};
use crate::audio::{
    fill_ladder_weights, AudioView, BandRole, ENGINE_RPM_IDLE, STEREO_LADDER_MANIFEST_KEY,
};

const BUS: Bus = Bus("cab_diesel_recorded");
pub(in crate::audio) const IDLE: &str = "engine_stereo/ladder/idle";
const ANCHORS: [(&str, BandRole); 6] = [
    (IDLE, BandRole::Solo),
    ("engine_stereo/ladder/p1100", BandRole::Pull),
    ("engine_stereo/ladder/p1389", BandRole::Pull),
    ("engine_stereo/ladder/p1716", BandRole::Pull),
    ("engine_stereo/ladder/c1110", BandRole::Coast),
    ("engine_stereo/ladder/c1710", BandRole::Coast),
];

pub(in crate::audio) struct Foundation {
    voices: [Anchor; ANCHORS.len()],
    bank_trim: f64,
}

#[derive(Clone, Copy)]
struct Anchor {
    native: f64,
    sound: Sound,
    gain: f32,
}

fn anchor_rpms(manifest: &[u8]) -> Option<[f64; ANCHORS.len()]> {
    let loops = parse_manifest(manifest)?;
    let mut natives = [0.0; ANCHORS.len()];
    for ((key, role), native) in ANCHORS.into_iter().zip(&mut natives) {
        *native = loops
            .iter()
            .find(|entry| entry.key == key && entry.role == role)?
            .native;
    }
    let [idle, pull_low, pull_mid, pull_high, coast_low, coast_high] = natives;
    (idle < pull_low
        && pull_low < pull_mid
        && pull_mid < pull_high
        && idle < coast_low
        && coast_low < coast_high)
        .then_some(natives)
}

fn cabin_filter() -> Insert {
    let cab = CabTone {
        low_shelf_hz: 150.0,
        low_shelf_db: 1.5,
        high_shelf_hz: 740.0,
        high_shelf_db: -4.5,
        makeup_db: 0.0,
    };
    // Keep the combustion pulses under load and let the truck's own bank
    // carry the very lowest idle notes. These mics already include the cab.
    Insert::CabSpeakers(CabSpeakers::new(CabSpeakersParams {
        highpass_hz: 48.0,
        lowpass_hz: 4_800.0,
        mid_hz: 122.0,
        mid_db: 1.2,
        mid_q: 0.8,
        sealed: cab,
        open: cab,
        width: 1.0,
        far_db: 0.0,
        far_delay_ms: 0.0,
        reflections_left: Vec::new(),
        reflections_right: Vec::new(),
        room_wet: 0.0,
        ..CabSpeakersParams::default()
    }))
}

fn shares(rpm: f64, load: f64, natives: [f64; ANCHORS.len()]) -> [f64; ANCHORS.len()] {
    let [idle, pull_low, pull_mid, pull_high, coast_low, coast_high] = natives;
    let mut on = [0.0; 4];
    let mut off = [0.0; 3];
    fill_ladder_weights(rpm, &[idle, pull_low, pull_mid, pull_high], &mut on);
    fill_ladder_weights(rpm, &[idle, coast_low, coast_high], &mut off);
    let pull = pull_share(load);
    let coast = 1.0 - pull;
    // As revs fall under heavy torque, keep the firing pulses of the
    // lowest pull recording audible before idle takes over. Pitch still
    // follows the crank. Coasting and free revs never need this emphasis.
    let strain = smoothstep(STRAIN_START_LOAD, 0.82, load) * (1.0 - smoothstep(970.0, 1230.0, rpm));
    [
        (pull * on[0] * on[0] + coast * off[0] * off[0]).sqrt(),
        pull.sqrt() * on[1] * (1.0 + 0.65 * strain),
        pull.sqrt() * on[2],
        pull.sqrt() * on[3],
        coast.sqrt() * off[1],
        coast.sqrt() * off[2],
    ]
}

/// All heads are queued with the main bank, so even a slow clip decode
/// cannot move the recorded idle relative to the starter.
pub(super) struct Plan {
    natives: [f64; ANCHORS.len()],
    keys: [String; ANCHORS.len()],
    starts: [Start; ANCHORS.len()],
}

impl Plan {
    pub(super) fn prepare(backend: &mut HearkenBackend, prefix: Option<usize>) -> Option<Self> {
        let (manifest, _) = asset_bytes(STEREO_LADDER_MANIFEST_KEY, &["json"])?;
        let natives = anchor_rpms(&manifest)?;
        if !ANCHORS.iter().all(|&(key, _)| backend.sfx_allowed(key)) {
            return None;
        }
        let start = Start::LOOP
            .volume(0.0)
            .pan(backend.output_pan(backend.engine_pan));
        let mut starts =
            natives.map(|native| start.pitch((backend.engine_last_rpm / native) as f32));
        let mut keys = ANCHORS.map(|(key, _)| key.to_owned());
        if let Some(half_frames) = prefix {
            let rate = ENGINE_RPM_IDLE / natives[0];
            let frames = ((2 * half_frames) as f64 * rate).round() as usize;
            keys[0] = format!("{IDLE}@catch-{frames}");
            starts[0] = start
                .pitch(rate as f32)
                .region(LoopRegion::from(frames as f64 / f64::from(CAB_SAMPLE_RATE)));
        }
        backend.audio.set_bus_insert(BUS, Some(cabin_filter()));
        Some(Self {
            natives,
            keys,
            starts,
        })
    }

    pub(super) fn queue<'a>(&'a self, starts: &mut Vec<(&'a str, Bus, Start)>) {
        starts.extend(
            self.keys
                .iter()
                .zip(self.starts)
                .map(|(key, start)| (key.as_str(), BUS, start)),
        );
    }

    pub(super) fn finish(self, audio: &mut Audio, sounds: &[Sound]) -> Option<Foundation> {
        Foundation::bind(audio, self.natives, sounds)
    }
}

impl Foundation {
    fn bind(audio: &mut Audio, natives: [f64; ANCHORS.len()], sounds: &[Sound]) -> Option<Self> {
        if sounds.len() != ANCHORS.len() || sounds.contains(&Sound::NONE) {
            for &sound in sounds {
                if sound != Sound::NONE {
                    audio.stop(sound, 0);
                }
            }
            return None;
        }
        Some(Self {
            voices: std::array::from_fn(|i| Anchor {
                native: natives[i],
                sound: sounds[i],
                gain: 0.0,
            }),
            bank_trim: 1.0,
        })
    }

    pub(super) fn playing(&self, audio: &Audio) -> bool {
        self.sounds().all(|sound| audio.is_playing(sound))
    }

    pub(in crate::audio) fn sounds(&self) -> impl Iterator<Item = Sound> + '_ {
        self.voices.iter().map(|voice| voice.sound)
    }

    pub(in crate::audio) fn stop(self, audio: &mut Audio, fade_ms: u32) {
        for sound in self.sounds() {
            audio.stop(sound, fade_ms);
        }
    }

    pub(super) fn bank_trim(&self) -> f64 {
        self.bank_trim
    }

    pub(super) fn mix(
        &mut self,
        audio: &mut Audio,
        rpm: f64,
        load: f64,
        level: f64,
        recorded: f64,
    ) {
        let shares = shares(rpm, load, self.voices.map(|voice| voice.native));
        let working = smoothstep(760.0, 1_260.0, rpm);
        let blend = recorded * (1.0 - smoothstep(2_150.0, 2_550.0, rpm));
        self.bank_trim = 1.0 - blend * (0.24 + 0.19 * working);
        let detail = level * blend * (0.48 + 0.25 * working);
        for (voice, share) in self.voices.iter_mut().zip(shares) {
            voice.gain = (detail * share) as f32;
            audio.set_pitch_over(voice.sound, (rpm / voice.native) as f32, 65);
        }
    }

    pub(super) fn apply_view(&self, audio: &mut Audio, view: AudioView, ramp_ms: u32) {
        for voice in &self.voices {
            let gain = if view == AudioView::Driver {
                voice.gain
            } else {
                0.0
            };
            audio.set_volume_over(voice.sound, gain, ramp_ms);
        }
    }
}

#[cfg(test)]
mod tests {
    use ff_core::settings::ListeningMode;
    use ff_core::wav::pcm16_wav;
    use hearken::audio::{Call, RecordingBackend};

    use super::*;
    use crate::audio::backend::AudioBackend;
    use crate::audio::VolumeUpdate;

    const NATIVES: [f64; ANCHORS.len()] = [649.1, 1100.0, 1389.0, 1716.0, 1110.0, 1710.0];

    fn bind_test_clips(engine: &mut HearkenBackend) -> Option<Foundation> {
        use std::sync::Arc;
        engine.audio.set_bus_insert(BUS, Some(cabin_filter()));
        let wav: Arc<[u8]> = pcm16_wav(&[512, -256, -512, 256].repeat(128), 2, 48_000).into();
        let sounds = ANCHORS.map(|(key, _)| {
            engine
                .audio
                .try_play_clip(key, Arc::clone(&wav), BUS, Start::LOOP.volume(0.0))
                .unwrap_or(Sound::NONE)
        });
        Foundation::bind(&mut engine.audio, NATIVES, &sounds)
    }

    #[test]
    fn requires_idle_pull_and_coast_anchors() {
        let rows = ANCHORS.into_iter().zip(NATIVES).map(|((key, role), rpm)| {
            let role = match role {
                BandRole::Solo => "both",
                BandRole::Pull => "pull",
                BandRole::Coast => "coast",
            };
            serde_json::json!({"key": key, "role": role, "rpm": rpm})
        });
        let mut rows = rows.collect::<Vec<_>>();
        let manifest = |rows: &[serde_json::Value]| serde_json::json!({"loops": rows}).to_string();
        assert_eq!(anchor_rpms(manifest(&rows).as_bytes()), Some(NATIVES));
        rows.pop();
        assert!(anchor_rpms(manifest(&rows).as_bytes()).is_none());
    }

    #[test]
    fn only_the_low_pull_gains_weight_as_the_loaded_engine_slows() {
        let pull = |rpm, load| shares(rpm, load, NATIVES);
        let light = pull(910.0, 0.3);
        assert_eq!(light, pull(910.0, crate::audio::SHIFT_LOAD_CAP));
        let loaded = pull(910.0, 0.90);
        assert!(loaded[1] > pull(910.0, 0.70)[1] && pull(910.0, 0.70)[1] > light[1]);
        assert_eq!(loaded[0], light[0]);
        assert_eq!(loaded[2..], light[2..]);
        // The warning in the engine note should precede a loaded downshift.
        assert!(pull(1050.0, 0.90)[1] > 1.4 * pull(1050.0, 0.3)[1]);
        assert_eq!(pull(1250.0, 0.90), pull(1250.0, 0.3));
        assert_eq!(pull(NATIVES[0], 0.90), pull(NATIVES[0], 0.3));
        assert_eq!(pull(910.0, 0.0)[1], 0.0);
    }

    #[test]
    fn recorded_detail_follows_ignition_load_and_driver_controls() {
        let (backend, recording) = RecordingBackend::new();
        let mut engine = HearkenBackend::with_backend(Box::new(backend));
        engine.select_truck_engine("rig");
        // Inject only the optional clips. The truck bank and starter use
        // their ordinary paths, regardless of which licensed pack is set up.
        engine.set_key_filter(Some(Box::new(|key| {
            !key.starts_with("engine_stereo/ladder/")
        })));
        engine.engine_start(true);
        assert!(engine.diesel_foundation.is_none());
        engine.diesel_foundation = bind_test_clips(&mut engine);
        let channels = ANCHORS.map(|(key, _)| recording.channel_of(key).unwrap());
        let gain = |index: usize| recording.last_mix(channels[index]).unwrap().gain;
        let silent = |indices: &[usize]| indices.iter().all(|&index| gain(index) == 0.0);
        assert!(channels.iter().all(|&channel| recording.inserted(channel)));
        let starter = recording.channel_of("diesel/fleet/start").unwrap();
        engine.set_engine_rpm(1230.0, 0.7);
        assert!(gain(0) > 0.0 && silent(&[1, 2, 3, 4, 5]));

        recording.finish(starter);
        engine.update(0.01);
        assert!(gain(1) > 0.0 && gain(2) > 0.0 && silent(&[0, 3, 4, 5]));
        for index in 1..3 {
            let pitch = recording.last_mix(channels[index]).unwrap().pitch;
            assert!((f64::from(pitch) * NATIVES[index] - 1230.0).abs() < 0.001);
        }
        engine.set_engine_rpm(1320.0, 0.0);
        assert!(gain(4) > 0.0 && silent(&[0, 1, 2, 3]));

        engine.set_engine_pan(0.3);
        assert_eq!(recording.last_mix(channels[4]).unwrap().pan, 0.3);
        engine.set_listening_mode(ListeningMode::Mono);
        assert_eq!(recording.last_mix(channels[4]).unwrap().pan, 0.0);
        engine.set_audio_view(AudioView::Hood);
        assert!(silent(&[0, 1, 2, 3, 4, 5]));
        engine.set_audio_view(AudioView::Driver);
        assert!(gain(4) > 0.0);
        let normal = gain(4);
        engine.set_speech_duck(0.5);
        assert!((gain(4) - normal * 0.5).abs() < 1e-5);
        engine.set_speech_duck(1.0);
        assert_eq!(gain(4), normal);
        engine.set_volumes(&VolumeUpdate::default().engine(0.0));
        assert!(silent(&[0, 1, 2, 3, 4, 5]));

        engine.engine_stop(true);
        assert!(engine.diesel_foundation.is_none());
        assert!(recording.channel_of("diesel/fleet/stop").is_some());
        for (channel, (key, _)) in channels.into_iter().zip(ANCHORS) {
            assert!(recording.calls().contains(&Call::Stop {
                channel,
                fade_ms: 80
            }));
            assert_eq!(
                recording
                    .played()
                    .iter()
                    .filter(|played| played.as_str() == key)
                    .count(),
                1
            );
        }
    }

    #[test]
    fn a_refused_recording_releases_the_silent_partial_set() {
        let (backend, recording) = RecordingBackend::new();
        let mut engine = HearkenBackend::with_backend(Box::new(backend));
        recording.refuse(ANCHORS[2].0);
        assert!(bind_test_clips(&mut engine).is_none());
        assert!(engine.audio.live().iter().all(|sound| sound.bus != BUS));
    }
}
