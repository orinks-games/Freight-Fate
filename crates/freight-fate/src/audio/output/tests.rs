use std::convert::Infallible;
use std::path::Path;
use std::sync::Mutex;

use ff_core::assets_pack::{register_generated_sound, unregister_generated_sound};
use ff_core::wav::pcm16_wav;
use hearken::audio::{Bus, Feed, FeedRead, Insert, Sound};
use kira::backend::{Backend, Renderer};

use super::*;
use crate::audio::{
    Audio as _, AudioEngine, HearkenBackend, RadioVoicing, VolumeUpdate, CH_TRAFFIC_SOUNDS,
};

mod cab_controls;
mod cab_scene;
mod exterior_mono;
mod mechanical;
mod mixer_profile;
mod offline_wav_gate;
mod road_surfaces;
mod traffic_overtakes;
mod trains;

const RATE: u32 = 48_000;

/// Drives the same Kira renderer and main-track chain without a sound device.
#[derive(Clone, Default)]
struct Offline(Arc<Mutex<Option<Renderer>>>);

impl Backend for Offline {
    type Settings = Self;
    type Error = Infallible;

    fn setup(
        settings: Self::Settings,
        _internal_buffer_size: usize,
    ) -> Result<(Self, u32), Self::Error> {
        Ok((settings, RATE))
    }

    fn start(&mut self, renderer: Renderer) -> Result<(), Self::Error> {
        *self.0.lock().unwrap() = Some(renderer);
        Ok(())
    }
}

impl Offline {
    fn open(output: OutputWidth) -> (Self, HearkenBackend) {
        let offline = Self::default();
        let settings = AudioManagerSettings::<Self> {
            backend_settings: offline.clone(),
            ..AudioManagerSettings::default()
        };
        let kira = open_with_output(settings, output.clone()).unwrap();
        (
            offline,
            HearkenBackend::with_backend_and_output(Box::new(kira), output),
        )
    }

    fn render(&self, count: usize) -> Vec<[f32; 2]> {
        let mut interleaved = vec![0.0; count * 2];
        self.render_into(&mut interleaved);
        interleaved.as_chunks::<2>().0.to_vec()
    }

    fn render_into(&self, interleaved: &mut [f32]) {
        let mut renderer = self.0.lock().unwrap();
        let renderer = renderer.as_mut().expect("offline renderer started");
        renderer.on_start_processing();
        renderer.process(interleaved, 2);
    }

    fn change_sample_rate(&self, rate: u32) {
        self.0
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .on_change_sample_rate(rate);
    }
}

struct StereoFeed([f32; 2]);

impl Feed for StereoFeed {
    fn read(&self, out: &mut [[f32; 2]]) -> FeedRead {
        out.fill(self.0);
        FeedRead {
            frames: out.len(),
            sample_rate: RATE,
        }
    }
}

fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.002, "{actual} vs {expected}");
}

#[test]
fn master_folds_each_ear_and_cancels_pure_side_on_the_stream_path() {
    let (offline, mut engine) = Offline::open(OutputWidth::default());
    // Network radio takes this exact feed route into the music bus.
    let start = |engine: &mut HearkenBackend, frame| {
        let sound =
            engine
                .audio
                .start_feed_at_volume(Arc::new(StereoFeed(frame)), None, Bus::MUSIC, 1.0);
        assert_ne!(sound, Sound::NONE);
        sound
    };
    let left = start(&mut engine, [0.4, 0.0]);
    assert_eq!(offline.render(4096)[4095], [0.4, 0.0]);

    engine.set_listening_mode(ListeningMode::Speakers);
    let speaker = offline.render(4096)[4095];
    near(speaker[0], 0.37);
    near(speaker[1], 0.03);

    engine.set_listening_mode(ListeningMode::Mono);
    let changing = offline.render(4096);
    near(changing[0][0], speaker[0]);
    near(changing[0][1], speaker[1]);
    assert!(changing[1000][0] > changing[1000][1], "width should ramp");
    for frame in &changing[2300..] {
        assert_eq!(frame[0], frame[1]);
        near(frame[0], 0.2);
    }

    // A different physical output can supply a new sample rate to this
    // renderer. Its source and current output mode must stay in place.
    offline.change_sample_rate(44_100);
    let after_reopen = offline.render(4096);
    assert!(after_reopen.iter().all(|frame| frame[0] == frame[1]));
    near(after_reopen[4095][0], 0.2);
    engine.audio.stop(left, 0);
    for (input, output) in [([0.0, 0.6], 0.3), ([0.4, -0.4], 0.0), ([0.3, 0.3], 0.3)] {
        let sound = start(&mut engine, input);
        let sample = offline.render(4096)[4095];
        assert_eq!(sample[0], sample[1]);
        near(sample[0], output);
        engine.audio.stop(sound, 0);
    }

    // A second game output in the same process is independent.
    let (other, mut other_engine) = Offline::open(OutputWidth::default());
    start(&mut other_engine, [0.0, 0.4]);
    assert_eq!(other.render(4096)[4095], [0.0, 0.4]);
}

#[test]
fn a_mode_chosen_before_open_is_in_effect_on_the_first_audio_buffer() {
    let control = OutputWidth::default();
    control.set(ListeningMode::Mono);
    let (offline, mut engine) = Offline::open(control);
    engine
        .audio
        .start_feed(Arc::new(StereoFeed([0.0, 0.4])), None, Bus::MUSIC);
    let frames = offline.render(4096);
    assert!(frames.iter().all(|frame| frame[0] == frame[1]));
    near(frames[4095][0], 0.2);
}

#[test]
fn moving_source_switches_modes_in_place_and_mono_keeps_positional_cue_level() {
    let moving = "probe/listening-mode-moving";
    let cue = "probe/listening-mode-cue";
    let samples: Vec<i16> = (0..8192)
        .map(|i| ((i * 7919) % 7000 - 3500) as i16)
        .collect();
    for key in [moving, cue] {
        register_generated_sound(key, pcm16_wav(&samples, 1, RATE), "wav");
    }

    let (offline, backend) = Offline::open(OutputWidth::default());
    let mut engine = AudioEngine::with_backend(Box::new(backend));
    let slot = CH_TRAFFIC_SOUNDS[0];
    let ratio = |frames: &[[f32; 2]]| {
        let energy = |side: usize| {
            frames[2500..]
                .iter()
                .map(|frame| frame[side].powi(2))
                .sum::<f32>()
        };
        energy(0) / energy(1)
    };
    engine.start_loop_with(slot, moving, 0.65, 0);
    let sound = engine.hearken().unwrap().loop_sound(slot);
    let Some(Insert::Headphones(spatial)) = engine
        .hearken()
        .unwrap()
        .pool()
        .bus_insert(Bus("vehicle_1"))
    else {
        panic!("missing moving source insert");
    };
    let spatial = spatial.clone();

    engine.set_traffic_position(slot, -0.95, Some(-90.0));
    assert_eq!(spatial.azimuth(), Some(-90.0));
    assert!(ratio(&offline.render(8192)) > 2.0);

    engine.set_listening_mode(ListeningMode::Speakers);
    assert_eq!(spatial.azimuth(), None);
    assert!(ratio(&offline.render(8192)) > 8.0);
    engine.set_traffic_position(slot, 0.95, Some(90.0));
    assert_eq!(spatial.azimuth(), None);
    assert!(ratio(&offline.render(8192)) < 0.125);

    engine.set_listening_mode(ListeningMode::Mono);
    let mono = offline.render(8192);
    assert!(mono[2500..].iter().all(|frame| frame[0] == frame[1]));
    assert!(mono[2500..].iter().any(|frame| frame[0].abs() > 0.01));
    engine.set_listening_mode(ListeningMode::Headphones);
    assert_eq!(spatial.azimuth(), Some(90.0));
    assert_eq!(engine.hearken().unwrap().loop_sound(slot), sound);
    assert!(ratio(&offline.render(8192)) < 0.5);
    engine.stop_loop_with(slot, 0);

    engine.set_listening_mode(ListeningMode::Mono);
    offline.render(4096);
    engine.play_with(cue, 0.80, -1.0);
    let hard_left = offline.render(8192);
    engine.play_with(cue, 0.80, 0.0);
    let centered = offline.render(8192);
    assert!(hard_left[4096..].iter().any(|frame| frame[0].abs() > 0.01));
    let rms = |frames: &[[f32; 2]]| {
        let energy: f32 = frames[1024..].iter().map(|frame| frame[0].powi(2)).sum();
        (energy / (frames.len() - 1024) as f32).sqrt()
    };
    assert!(hard_left[1024..].iter().all(|frame| frame[0] == frame[1]));
    near(rms(&hard_left), rms(&centered));

    for key in [moving, cue] {
        unregister_generated_sound(key);
    }
}

#[test]
fn comparison_clips_take_the_clean_sfx_path_at_the_center() {
    use crate::audio::backend::{one_shot_category, Category};
    use crate::audio::hearken_backend::one_shot_bus;

    let (recording, _) = hearken::audio::RecordingBackend::new();
    let mut backend = HearkenBackend::with_backend(Box::new(recording));
    backend.record_requested_keys(true);
    let mut engine = AudioEngine::with_backend(Box::new(backend));
    // Check mix behavior without depending on how the authored assets are
    // installed in this checkout. The listening audit uses the actual keys.
    for key in [HEADPHONE_PREVIEW, SPEAKER_PREVIEW] {
        assert_eq!(one_shot_category(key), Category::Sfx);
        assert_eq!(one_shot_bus(key, Category::Sfx), Bus::EFFECTS);
        assert_eq!(engine.hearken().unwrap().cue_pan(key, 0.9), 0.0);
    }
    let key = "traffic/listen_speakers_extra";
    assert_ne!(one_shot_bus(key, Category::Sfx), Bus::EFFECTS);
    assert_eq!(engine.hearken().unwrap().cue_pan(key, 0.9), 0.9);

    engine.set_cues_muted(true);
    for key in [HEADPHONE_PREVIEW, SPEAKER_PREVIEW] {
        engine.play_with(key, 0.6, -0.8);
    }
    assert!(engine.hearken().unwrap().requested_keys().is_empty());
}

#[test]
fn render_listening_modes_when_requested() {
    let Some(dir) = std::env::var_os("FREIGHT_FATE_AUDIT_DIR") else {
        return;
    };
    let dir = Path::new(&dir);
    std::fs::create_dir_all(dir).expect("create audio audit directory");
    let (offline, backend) = Offline::open(OutputWidth::default());
    let mut engine = AudioEngine::with_backend(Box::new(backend));
    engine.set_volumes(&VolumeUpdate::default().master(1.0).sfx(1.0));

    let mut out = Vec::new();
    let mut append = |frames| {
        out.extend(
            offline
                .render(frames)
                .into_iter()
                .flatten()
                .map(|x| (x.clamp(-1.0, 1.0) * 32767.0).round() as i16),
        );
    };

    for (mode, key) in [
        (ListeningMode::Headphones, HEADPHONE_PREVIEW),
        (ListeningMode::Speakers, SPEAKER_PREVIEW),
        (ListeningMode::Mono, SPEAKER_PREVIEW),
    ] {
        engine.set_listening_mode(mode);
        append((RATE / 4) as usize);
        assert!(
            crate::audio::hearken_clips::FfClips::sfx(key).is_some(),
            "missing authored clip {key}"
        );
        engine.play_with(key, 0.85, 0.0);
        append((RATE as usize * 19) / 4);
    }

    let slot = CH_TRAFFIC_SOUNDS[0];
    let key = "traffic/car_loop";
    assert!(
        crate::audio::hearken_clips::FfClips::sfx(key).is_some(),
        "missing {key}"
    );
    engine.set_radio_voicing(Some(RadioVoicing {
        cab_speakers: true,
        window: 0.5,
    }));
    engine.set_listening_mode(ListeningMode::Headphones);
    engine.start_loop_with(slot, key, 0.55, 150);
    for mode in [
        ListeningMode::Headphones,
        ListeningMode::Speakers,
        ListeningMode::Mono,
        ListeningMode::Headphones,
    ] {
        engine.set_listening_mode(mode);
        for step in 0..30 {
            let pan = f64::from(step) / 29.0 * 1.9 - 0.95;
            engine.set_traffic_position(slot, pan, Some(pan * 110.0));
            append((RATE / 10) as usize);
        }
    }
    engine.stop_loop_with(slot, 250);
    append(RATE as usize);
    std::fs::write(dir.join("listening_modes.wav"), pcm16_wav(&out, 2, RATE))
        .expect("write audio audit");
    std::fs::write(
        dir.join("listening_modes.txt"),
        concat!(
            "listening_modes.wav\n",
            "00:00.25 Headphones preview\n",
            "00:05.25 Speakers preview\n",
            "00:10.25 Same speaker preview in Mono\n",
            "00:15.00 Left to right car in Headphones\n",
            "00:18.00 Same car switched to Speakers\n",
            "00:21.00 Same car switched to Mono\n",
            "00:24.00 Same car switched back to Headphones\n",
            "00:27.00 Car fades out\n",
        ),
    )
    .expect("write audio audit map");
}

#[test]
fn camera_changes_the_running_mix_without_restarting_sources() {
    use crate::audio::{AudioView, CH_HORN, CH_LANE_GUIDE};
    let (offline, backend) = Offline::open(OutputWidth::default());
    let mut game = AudioEngine::with_backend(Box::new(backend));
    game.select_truck_engine("rig");
    game.set_volumes(&VolumeUpdate::default().master(1.0).sfx(1.0));
    let mut reel = Vec::new();
    for (slot, key) in [
        (CH_HORN, "vehicle/horn"),
        (CH_TRAFFIC_SOUNDS[0], "traffic/car_loop"),
        (CH_LANE_GUIDE, "vehicle/lane_locator"),
    ] {
        if slot == CH_HORN {
            game.horn_start();
        } else {
            game.start_loop_with(slot, key, 0.65, 0);
        }
        let voice = game.hearken().unwrap().loop_sound(slot).expect(key);
        for view in [
            AudioView::Driver,
            AudioView::Hood,
            AudioView::Chase,
            AudioView::Driver,
        ] {
            game.set_audio_view(view);
            let frames = offline.render(RATE as usize);
            assert_eq!(game.hearken().unwrap().loop_sound(slot), Some(voice));
            let peak = frames[16000..]
                .iter()
                .flatten()
                .map(|v| v.abs())
                .fold(0.0f32, f32::max);
            if slot == CH_LANE_GUIDE && view != AudioView::Driver {
                assert!(peak < 0.0001, "{view:?} {peak}");
            } else {
                assert!(peak > 0.0001, "{key} {view:?} {peak}");
            }
            reel.extend(
                frames
                    .into_iter()
                    .flatten()
                    .map(|x| (x.clamp(-1.0, 1.0) * 32767.0) as i16),
            );
        }
        game.stop_loop_with(slot, 0);
        offline.render(24000);
    }
    if let Some(dir) = std::env::var_os("FREIGHT_FATE_AUDIT_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            Path::new(&dir).join("view-cycle.wav"),
            pcm16_wav(&reel, 2, RATE),
        )
        .unwrap();
    }
}
