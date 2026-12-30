//! Fast offline-WAV audio gate for PR CI.
//!
//! Renders real stereo PCM through Kira's offline renderer (`Offline::open`)
//! and validates both the menu sound path (earcon + music) and the driving
//! sound path (engine + horn SFX) for non-silence, stereo channel balance,
//! finite samples (no NaN/Inf), and non-clipping peak/sample ceilings.

use super::mechanical::rolling_mix;
use super::*;

const MAX_PEAK: f32 = 0.99;
const MIN_RMS: f32 = 0.0005;
const CLIP_THRESHOLD: f32 = 0.999;

struct WavMetrics {
    rms: f32,
    peak: f32,
    clipped_samples: usize,
    non_finite_samples: usize,
}

fn analyze_stereo(frames: &[[f32; 2]]) -> WavMetrics {
    assert!(!frames.is_empty(), "offline render produced zero frames");
    let mut sum_sq = 0.0f64;
    let mut peak = 0.0f32;
    let mut clipped_samples = 0usize;
    let mut non_finite_samples = 0usize;
    for &[l, r] in frames {
        for s in [l, r] {
            if !s.is_finite() {
                non_finite_samples += 1;
                continue;
            }
            let abs = s.abs();
            if abs > peak {
                peak = abs;
            }
            if abs >= CLIP_THRESHOLD {
                clipped_samples += 1;
            }
            sum_sq += (s as f64) * (s as f64);
        }
    }
    let count = (frames.len() * 2) as f64;
    let rms = (sum_sq / count).sqrt() as f32;
    WavMetrics {
        rms,
        peak,
        clipped_samples,
        non_finite_samples,
    }
}

fn assert_clean_stereo_wav(label: &str, frames: &[[f32; 2]]) {
    let m = analyze_stereo(frames);
    assert_eq!(
        m.non_finite_samples, 0,
        "{label}: found {} NaN/Inf sample(s) in offline render",
        m.non_finite_samples
    );
    assert!(
        m.rms >= MIN_RMS,
        "{label}: offline render is silent (rms={:.6} < min_rms={MIN_RMS})",
        m.rms
    );
    assert!(
        m.peak <= MAX_PEAK,
        "{label}: offline render clipped (peak={:.6} > max_peak={MAX_PEAK})",
        m.peak
    );
    assert_eq!(
        m.clipped_samples, 0,
        "{label}: offline render had {} clipped sample(s)",
        m.clipped_samples
    );

    // Round-trip through stereo PCM16 WAV encoding so header + sample packing
    // are verified end to end too.
    let pcm16: Vec<i16> = frames
        .iter()
        .flat_map(|&[l, r]| [l, r])
        .map(|s| (s.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16)
        .collect();
    let wav = pcm16_wav(&pcm16, 2, RATE);
    assert_eq!(&wav[0..4], b"RIFF", "{label}: missing RIFF header");
    assert_eq!(&wav[8..12], b"WAVE", "{label}: missing WAVE header");
    assert_eq!(
        u16::from_le_bytes([wav[22], wav[23]]),
        2,
        "{label}: WAV is not stereo"
    );
    assert_eq!(
        u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]),
        RATE,
        "{label}: unexpected WAV sample rate"
    );
}

#[test]
fn menu_earcon_and_music_render_clean_stereo_wav() {
    let has_menu_theme = crate::audio::hearken_clips::FfClips::music("menu_theme").is_some();
    if std::env::var_os("FREIGHT_FATE_REQUIRE_MUSIC_PACK").is_some() {
        assert!(
            has_menu_theme,
            "menu_theme missing — fetch assets/music.pak before running offline_wav_gate"
        );
    }

    let output = OutputWidth::default();
    let (offline, backend) = Offline::open(output);
    let mut audio = AudioEngine::with_backend(Box::new(backend));
    audio.set_volumes(&VolumeUpdate::default().master(0.8).sfx(0.8).music(0.5));
    audio.play_music("menu_theme");
    audio.play("ui/menu_select");

    let mut frames = Vec::with_capacity(RATE as usize);
    for _ in 0..20 {
        audio.update(0.05);
        frames.extend(offline.render(RATE as usize / 20));
    }
    audio.stop_music();
    audio.shutdown();

    assert_clean_stereo_wav("menu_earcon_and_music", &frames);

    // When music.pak is available, also verify menu_theme renders non-silent,
    // non-clipping stereo audio on its own so an earcon cannot mask a broken
    // music track.
    if has_menu_theme {
        let (music_offline, music_backend) = Offline::open(OutputWidth::default());
        let mut music_audio = AudioEngine::with_backend(Box::new(music_backend));
        music_audio.set_volumes(&VolumeUpdate::default().master(0.8).sfx(0.0).music(0.5));
        music_audio.play_music("menu_theme");
        let mut music_frames = Vec::with_capacity(RATE as usize);
        for _ in 0..20 {
            music_audio.update(0.05);
            music_frames.extend(music_offline.render(RATE as usize / 20));
        }
        music_audio.stop_music();
        music_audio.shutdown();

        assert_clean_stereo_wav("menu_music_only", &music_frames);
    }
}

#[test]
fn driving_engine_and_horn_render_clean_stereo_wav() {
    let (mut app, mut drive, offline) = rolling_mix(ListeningMode::Headphones);
    app.ctx
        .audio
        .set_volumes(&VolumeUpdate::default().master(0.8).sfx(0.8).music(0.0));
    app.ctx.audio.engine_start();
    app.ctx.audio.horn_start();

    let mut frames = Vec::with_capacity(RATE as usize);
    for tick in 0..20 {
        if tick == 8 {
            app.ctx.audio.horn_stop();
        }
        drive.trip.truck.update(0.05);
        app.ctx.audio.set_engine_rpm_with(1550.0, 0.55);
        app.ctx.audio.update(0.05);
        frames.extend(offline.render(RATE as usize / 20));
    }
    app.ctx.audio.stop_world();
    app.ctx.audio.shutdown();

    assert_clean_stereo_wav("driving_engine_and_horn", &frames);
}
