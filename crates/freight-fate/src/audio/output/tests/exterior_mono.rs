use super::{Offline, OutputWidth, RATE};
use crate::audio::diesel::AUDITION_BANKS;
use crate::audio::hearken_clips::diesel_loop_samples;
use crate::audio::hearken_powertrain::{DIESEL_BAY_BUS, DIESEL_STACK_BUS};
use crate::audio::{asset_bytes, Audio, AudioEngine, AudioView, VolumeUpdate};
use ff_core::assets_pack::open_default;
use ff_core::settings::ListeningMode;
use hearken::audio::{Bus, Sound, Start};

fn rms(frames: &[[f32; 2]]) -> f64 {
    let power = frames
        .iter()
        .flatten()
        .map(|&sample| {
            assert!(sample.is_finite() && sample.abs() < 1.0, "sample {sample}");
            f64::from(sample).powi(2)
        })
        .sum::<f64>();
    (power / (2 * frames.len()) as f64).sqrt()
}

fn check_fold(stereo: &[[f32; 2]], mono: &[[f32; 2]], label: &str) {
    assert!(mono.iter().all(|frame| frame[0] == frame[1]), "{label}");
    let stereo_rms = rms(stereo);
    let mono_rms = rms(mono);
    assert!(stereo_rms > 0.003 && mono_rms > 0.003, "{label}: inaudible");
    let db = 20.0 * (mono_rms / stereo_rms).log10();
    assert!(db.abs() < 1.0, "{label}: mono level changed by {db:.3} dB");
    eprintln!("{label}: mono level {db:+.3} dB relative to stereo");
}

#[test]
fn loaded_exterior_diesel_folds_to_mono_in_place_and_respects_game_volume() {
    const MICS: [&str; 2] = ["diesel/touring/bay", "diesel/touring/stack"];
    // These recordings are optional in older packs. The touring keys are
    // separate from the heavy and classic fixtures published by other tests.
    if !MICS.iter().all(|key| asset_bytes(key, &["wav"]).is_some()) {
        return;
    }
    let start = || {
        let (offline, backend) = Offline::open(OutputWidth::default());
        let mut audio = AudioEngine::with_backend(Box::new(backend));
        audio.select_truck_engine("interstate_condo");
        audio.engine_start_with(false);
        audio.set_engine_rpm_with(1_350.0, 0.62);
        (offline, audio)
    };
    let (stereo, mut reference) = start();
    let (switchable, mut audio) = start();
    let bank_handles = |audio: &AudioEngine| {
        let pool = audio.hearken().unwrap().pool();
        let sounds = pool.live();
        for (key, bus) in MICS.into_iter().zip([DIESEL_BAY_BUS, DIESEL_STACK_BUS]) {
            assert!(
                sounds
                    .iter()
                    .any(|sound| sound.key == key && sound.bus == bus && sound.looping),
                "{key} did not start",
            );
        }
        sounds
            .iter()
            .filter(|sound| sound.key.starts_with("diesel/"))
            .map(|sound| {
                assert!(pool.is_playing(sound.sound), "{} stopped", sound.key);
                sound.sound
            })
            .collect::<Vec<_>>()
    };
    let original = bank_handles(&audio);
    let render_pair = |reference: &mut AudioEngine, audio: &mut AudioEngine, count| {
        let dt = count as f64 / f64::from(RATE);
        reference.update(dt);
        audio.update(dt);
        (stereo.render(count), switchable.render(count))
    };
    for _ in 0..4 {
        render_pair(&mut reference, &mut audio, 4_800);
    }
    for view in [AudioView::Hood, AudioView::Chase] {
        reference.set_audio_view(view);
        audio.set_audio_view(view);
        audio.set_listening_mode(ListeningMode::Headphones);
        let (a, b) = render_pair(&mut reference, &mut audio, 19_200);
        assert!(
            a[12_000..].iter().any(|frame| frame[0] != frame[1]),
            "{view:?}"
        );
        assert!((rms(&a[12_000..]) - rms(&b[12_000..])).abs() < 0.001);

        audio.set_listening_mode(ListeningMode::Mono);
        let (a, b) = render_pair(&mut reference, &mut audio, RATE as usize);
        check_fold(&a[2_400..], &b[2_400..], &format!("{view:?}"));
        assert_eq!(bank_handles(&audio), original);
    }

    audio.set_volumes(&VolumeUpdate::default().engine(0.275));
    let (a, b) = render_pair(&mut reference, &mut audio, 24_000);
    let ratio = rms(&b[12_000..]) / rms(&a[12_000..]);
    assert!((0.45..0.53).contains(&ratio), "engine volume ratio {ratio}");
    for engine in [&mut reference, &mut audio] {
        engine.set_volumes(&VolumeUpdate::default().engine(0.0));
    }
    let (_, muted) = render_pair(&mut reference, &mut audio, 12_000);
    assert!(rms(&muted[9_600..]) < 1e-5);
    assert_eq!(bank_handles(&audio), original);

    // Compare the actual game SFX path with the engine muted in both mixes.
    reference.set_listening_mode(ListeningMode::Mono);
    audio.set_volumes(&VolumeUpdate::default().sfx(0.4));
    for engine in [&mut reference, &mut audio] {
        engine.play_with("vehicle/gear_shift", 0.75, 0.0);
    }
    let (a, b) = render_pair(&mut reference, &mut audio, 19_200);
    let (a, b) = (&a[2_400..], &b[2_400..]);
    let reference_rms = rms(a);
    assert!(reference_rms > 0.001, "gear shift did not play");
    assert!(b.iter().all(|frame| frame[0] == frame[1]));
    let ratio = rms(b) / reference_rms;
    assert!((0.47..0.53).contains(&ratio), "SFX volume ratio {ratio}");
}

#[test]
fn packed_exterior_mics_keep_their_energy_when_folded_on_the_game_main_track() {
    let Some(pack) = open_default() else {
        return;
    };
    for (family, ..) in AUDITION_BANKS {
        for mic in ["bay", "stack"] {
            let key = format!("diesel/{family}/{mic}");
            // Read the local pack directly so the concurrent fake heavy and
            // classic fixtures cannot substitute their PCM for the recording.
            let Some(bytes) = pack.read(&format!("{key}.wav")) else {
                continue;
            };
            let frames = diesel_loop_samples(&key, &bytes).expect("valid packed exterior loop");
            let frame_count = frames.len() / 4;
            let clip: std::sync::Arc<[u8]> = bytes.into();
            let render = |mode| {
                let output = OutputWidth::default();
                output.set(mode);
                let (offline, mut engine) = Offline::open(output);
                let sound = engine.audio.play_clip(
                    &key,
                    clip.clone(),
                    Bus::EFFECTS,
                    Start::LOOP.volume(0.5),
                );
                assert_ne!(sound, Sound::NONE, "{key}");
                let samples = offline.render(frame_count + 4_800);
                samples[4_800..].to_vec()
            };
            let stereo = render(ListeningMode::Headphones);
            let mono = render(ListeningMode::Mono);
            check_fold(&stereo, &mono, &key);
        }
    }
}
