//! Opt-in offline audition of the freight clips through the gameplay mixer.

use std::path::Path;

use ff_core::models::freight_handling::FreightHandling;
use hearken::audio::{GainCurve, KiraBackend, PanLaw};

use super::{Audio, AudioEngine, HearkenBackend, VolumeUpdate};

const SAMPLE_RATE: u32 = 48_000;
const BLOCK: usize = 2432;
const BLOCK_SECONDS: f64 = BLOCK as f64 / SAMPLE_RATE as f64;
const MIN_RMS: f64 = 0.0002;

fn frame_count(seconds: f64) -> usize {
    (seconds * f64::from(SAMPLE_RATE)).round() as usize
}

fn start_cue(key: &str, sfx: f64) -> AudioEngine {
    // Match the live Freight Fate backend's gain curve and centered balance.
    let kira = KiraBackend::offline(SAMPLE_RATE)
        .expect("open offline Kira")
        .with_gain_curve(GainCurve::Linear)
        .with_pan_law(PanLaw::Balance);
    let mut audio =
        AudioEngine::with_backend(Box::new(HearkenBackend::with_backend(Box::new(kira))));
    audio.set_volumes(&VolumeUpdate::default().master(1.0).sfx(sfx));
    assert!(audio.has_asset(key), "missing freight recording {key}");
    audio.play_if_idle(key, 1.0, 0.0);
    audio
}

fn render(audio: &mut AudioEngine, frames: usize) -> Vec<[f32; 2]> {
    audio
        .hearken_mut()
        .expect("offline Hearken backend")
        .audio
        .render(frames)
        .expect("render offline freight audio")
}

fn render_held(audio: &mut AudioEngine, key: &str, blocks: usize) -> Vec<[f32; 2]> {
    let mut samples = Vec::with_capacity(blocks * BLOCK);
    for _ in 0..blocks {
        audio.update(BLOCK_SECONDS);
        assert!(audio.cue_held(key), "freight keepalive expired for {key}");
        audio.hold_cue(key);
        let block = render(audio, BLOCK);
        assert_eq!(block.len(), BLOCK, "unexpected Kira block size");
        samples.extend(block);
    }
    samples
}

fn mean_square(frames: &[[f32; 2]], sample: impl Fn([f32; 2]) -> f64) -> f64 {
    frames
        .iter()
        .map(|&frame| sample(frame).powi(2))
        .sum::<f64>()
        / frames.len() as f64
}

fn rms(frames: &[[f32; 2]]) -> f64 {
    (0.5 * (mean_square(frames, |frame| f64::from(frame[0]))
        + mean_square(frames, |frame| f64::from(frame[1]))))
    .sqrt()
}

fn peak(frames: &[[f32; 2]]) -> f32 {
    frames
        .iter()
        .flatten()
        .map(|sample| sample.abs())
        .fold(0.0, f32::max)
}

fn write_wav(path: &Path, frames: &[[f32; 2]]) {
    let pcm: Vec<i16> = frames
        .iter()
        .flatten()
        .map(|sample| (sample.clamp(-1.0, 1.0) * 32767.0) as i16)
        .collect();
    std::fs::write(path, ff_core::wav::pcm16_wav(&pcm, 2, SAMPLE_RATE))
        .expect("write freight audition WAV");
}

fn fade_windows(frames: &[[f32; 2]]) -> (f64, f64) {
    let early = &frames[..frame_count(0.020)];
    let late = &frames[frame_count(0.045)..frame_count(0.065)];
    (rms(early), rms(late))
}

fn audit_early_release(key: &str, full: &[[f32; 2]]) {
    // Choose a moment with audible material throughout the fade so a gap
    // already in the recording cannot pass the release assertions.
    let reference = |block: usize| fade_windows(&full[block * BLOCK..]);
    let strength = |block: usize| {
        let (early, late) = reference(block);
        early.min(late)
    };
    let release_block = (frame_count(2.5) / BLOCK..frame_count(4.5) / BLOCK)
        .max_by(|&left, &right| strength(left).total_cmp(&strength(right)))
        .expect("release candidate within the cue");
    let (early_ref, late_ref) = reference(release_block);
    assert!(
        early_ref.min(late_ref) > MIN_RMS,
        "no audible fade reference in {key}"
    );

    let mut audio = start_cue(key, 1.0);
    render_held(&mut audio, key, release_block);
    audio.release_cue_with(key, 70); // Freight handling's skip fade.
    assert!(!audio.cue_held(key));
    // Render continuously through the fade. Kira's channel disposal uses
    // wall time, while this mixer advances its gain in rendered samples.
    let tail = render(&mut audio, frame_count(0.2));
    let (early, late) = fade_windows(&tail);
    let (early_gain, late_gain) = (early / early_ref, late / late_ref);
    assert!(
        (0.55..1.05).contains(&early_gain) && late_gain < 0.55 * early_gain,
        "{key} release gain should fall from early to late, got {early_gain:.3} to {late_gain:.3}"
    );
    assert!(
        peak(&tail[frame_count(0.12)..]) < 1e-6,
        "{key} leaked after release"
    );
}

#[test]
fn render_freight_handling_auditions_when_requested() {
    let Some(out_dir) = std::env::var_os("FREIGHT_FATE_AUDIT_DIR") else {
        return;
    };
    let out_dir = std::path::PathBuf::from(out_dir).join("freight_handling");
    std::fs::create_dir_all(&out_dir).expect("create freight audit dir");

    for handling in FreightHandling::ALL {
        let key = handling.cue();
        let frame_limit = frame_count(handling.seconds());
        let blocks = frame_limit.div_ceil(BLOCK);
        let full = render_held(&mut start_cue(key, 1.0), key, blocks);
        let left = mean_square(&full, |frame| f64::from(frame[0])).sqrt();
        let right = mean_square(&full, |frame| f64::from(frame[1])).sqrt();
        let side = mean_square(&full, |[l, r]| f64::from(l - r) * 0.5).sqrt();
        assert!(
            left.min(right) > MIN_RMS && side > 0.02 * left.max(right),
            "{key} stereo RMS L {left:.5}, R {right:.5}, side {side:.5}"
        );
        let late = &full[frame_count(handling.seconds() - 2.0)..frame_limit];
        assert!(
            rms(late) > MIN_RMS,
            "{key} fell silent before its wait ended"
        );

        let half = render_held(&mut start_cue(key, 0.5), key, blocks);
        let gain = rms(&half) / rms(&full);
        assert!(
            (gain - 0.5).abs() < 0.02,
            "{key} half SFX gain was {gain:.3}"
        );
        let muted = render_held(&mut start_cue(key, 0.0), key, blocks);
        assert!(peak(&muted) < 1e-6, "{key} played at zero SFX volume");
        audit_early_release(key, &full);

        let stem = key
            .strip_prefix("poi/")
            .expect("freight key starts with poi/");
        write_wav(&out_dir.join(format!("{stem}.wav")), &full[..frame_limit]);
        println!(
            "{key}: {:.1} s, stereo RMS L {left:.5}, R {right:.5}, side {side:.5}",
            handling.seconds()
        );
    }
}
