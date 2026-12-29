//! Where the Hearken backend's clips come from: Freight Fate's own lookup,
//! handed to Hearken as bytes.
//!
//! Hearken knows nothing of the game's packs. The generated-sound registry,
//! `sounds.pak`, the licensed overlay and the loose tree are searched here in
//! the order [`playback_bytes`] and [`asset_bytes`] always searched them,
//! stereo engine loops use tuned phase-matched boundaries, and a miss is never
//! cached:
//! a sound the game generates and registers as it runs (the lane guide tone,
//! the siren signature, a synthesized music piece) is heard the first time it
//! is asked for after it exists.

use std::borrow::Cow;
use std::sync::Arc;

use hearken::audio::ClipSource;

use super::assets::{asset_bytes, playback_bytes, AssetBytes, MUSIC_EXTENSIONS, SFX_EXTENSIONS};
use super::{is_stereo_cab_loop, STEREO_HIGH_COAST, STEREO_HIGH_PULL};

pub(super) const CAB_SAMPLE_RATE: u32 = 48_000;
pub(super) const CAB_START_MAX_FRAMES: usize = CAB_SAMPLE_RATE as usize * 10;
const CAB_LOOP_CROSSFADE_FRAMES: usize = 4_800;
const CAB_FRAME_BYTES: usize = 4;
// Where each known cab recording loops, and the RPM it was recorded at. The
// older rows are zero-crossing and phase matches in the first approved cab
// recordings: cropping there avoids the comb filtering that a long head/tail
// crossfade added to the steady engine note. The Mack rows (2026-11-30) were
// cut to whole engine cycles with their seam already blended, so they loop
// whole. The frame count guards against applying one recording's edit points
// or native RPM to a replacement.
const CAB_LOOP_RANGES: [(&str, usize, usize, usize, f64); 22] = [
    ("engine_stereo/idle", 141_773, 28_359, 108_091, 650.0),
    ("engine_stereo/low", 23_516, 0, 23_516, 898.0),
    ("engine_stereo/low", 115_761, 804, 84_393, 898.0),
    ("engine_stereo/mid", 95_062, 0, 95_062, 1274.0),
    ("engine_stereo/mid", 121_569, 3_925, 118_938, 1274.0),
    ("engine_stereo/midhigh", 68_512, 0, 68_512, 1473.0),
    ("engine_stereo/midhigh", 175_932, 1_923, 141_387, 1473.0),
    ("engine_stereo/high", 49_472, 0, 49_472, 1988.0),
    ("engine_stereo/high", 136_293, 1_466, 128_564, 1988.0),
    (STEREO_HIGH_PULL.0, 17_702, 0, 17_702, 2160.0),
    // The pull loop in the pack before the Mack set. Measured on the owner's
    // PC: the step across its ends is under half the 99th-percentile step
    // between neighbouring samples inside the file, so it loops whole.
    (STEREO_HIGH_PULL.0, 52_848, 0, 52_848, 2160.0),
    (STEREO_HIGH_COAST.0, 16_372, 0, 16_372, 2115.0),
    (STEREO_HIGH_COAST.0, 52_848, 0, 52_848, 2115.0),
    // The in-cab Mack 427 set: native RPM measured from the half-order line
    // spacing (rpm / 120) after each cut was time-warped to one steady RPM.
    ("engine_stereo/idle", 141_928, 0, 141_928, 649.1),
    ("engine_stereo/low", 88_068, 0, 88_068, 1133.8),
    ("engine_stereo/low_coast", 63_914, 0, 63_914, 1126.3),
    ("engine_stereo/mid", 159_616, 0, 159_616, 1322.4),
    ("engine_stereo/mid_coast", 90_283, 0, 90_283, 1352.4),
    ("engine_stereo/midhigh", 286_300, 0, 286_300, 1629.6),
    ("engine_stereo/midhigh_coast", 105_715, 0, 105_715, 1588.9),
    ("engine_stereo/high", 63_686, 0, 63_686, 1902.7),
    ("engine_stereo/high_coast", 52_716, 0, 52_716, 1667.5),
];

/// The game's sound lookup as a Hearken [`ClipSource`]. Stateless, so it
/// caches nothing, misses included.
#[derive(Debug, Default, Clone, Copy)]
pub struct FfClips;

impl FfClips {
    /// Optional replacement recordings are deliberately separate keys. This
    /// lets a pack or loose asset improve a weather seam without replacing the
    /// shipped/generated source cue, and keeps a clean checkout on its normal
    /// fallback.
    fn weather_replacement(key: &str) -> Option<&'static str> {
        match key {
            "weather/rain_light" => Some("weather/cab_roof_light"),
            "weather/rain_heavy" => Some("weather/cab_roof_heavy"),
            "weather/rain_ice" => Some("weather/cab_roof_ice"),
            "cab/rain_glass_light" => Some("cab/drops_light"),
            "cab/rain_glass_medium" => Some("cab/drops_medium"),
            "cab/rain_glass_heavy" => Some("cab/drops_heavy"),
            "cab/rain_glass_ice" => Some("cab/drops_ice"),
            "weather/thunder" => Some("weather/distant_roll"),
            "weather/wind" => Some("weather/crosswind"),
            "weather/snow_wind" => Some("weather/snow_gust"),
            _ => None,
        }
    }

    /// An effect or loop: the bytes BASS played for `key`, and their
    /// extension.
    pub fn sfx(key: &str) -> Option<AssetBytes> {
        if let Some(replacement) = Self::weather_replacement(key) {
            if let Some(clip) = asset_bytes(replacement, SFX_EXTENSIONS) {
                return Some(clip);
            }
            if matches!(key, "weather/rain_ice" | "cab/rain_glass_ice") {
                let fallback = if key == "weather/rain_ice" {
                    "weather/rain_light"
                } else {
                    "cab/rain_glass_light"
                };
                if let Some(clip) = playback_bytes(fallback, SFX_EXTENSIONS) {
                    return Some(clip);
                }
            }
        }
        // Retain the spool channel, window filtering and old-pack fallback.
        if key == ff_core::sim::turbo::TURBO_SPOOL_KEY {
            if let Some(clip) = asset_bytes("vehicle/cab_turbine", &["ogg"]) {
                return Some(clip);
            }
        }
        if key == ff_core::sim::turbo::TURBO_BLOWOFF_KEY {
            if let Some(clip) = asset_bytes("vehicle/cab_turbine_release", &["ogg"]) {
                return Some(clip);
            }
        }
        playback_bytes(key, SFX_EXTENSIONS)
    }

    /// A shipped music track by its catalog name: Channel 3000's clips from
    /// their own pack under `c3k/`, every other track under `music/`.
    pub fn music(track: &str) -> Option<AssetBytes> {
        asset_bytes(
            &ff_core::channel3000::music_asset_key(track),
            MUSIC_EXTENSIONS,
        )
    }
}

impl ClipSource for FfClips {
    fn load(&mut self, key: &str) -> Option<Arc<[u8]>> {
        if let Some((band, lead)) = key.split_once("@catch-") {
            if band != super::diesel::foundation::IDLE {
                return None;
            }
            let (bytes, _) = Self::sfx(band)?;
            let idle = cab_loop_wav(band, &bytes)?;
            return idle_under_starter(&idle, lead.parse().ok()?);
        }
        if let Some((band, frames)) = key.split_once('@') {
            if is_stereo_cab_loop(band) || super::diesel::is_layer(band) {
                let frames = frames.parse::<usize>().ok()?;
                let (bytes, _) = Self::sfx(band)?;
                return cab_band_with_preroll(band, &bytes, frames);
            }
            if band.starts_with("diesel/") {
                return None;
            }
        }
        if is_stereo_cab_loop(key) {
            let (bytes, _) = Self::sfx(key)?;
            return cab_loop_wav(key, &bytes);
        }
        if super::diesel::is_layer(key) {
            let (bytes, _) = Self::sfx(key)?;
            diesel_loop_samples(key, &bytes)?;
            return Some(bytes);
        }
        if key.starts_with("diesel/character/") {
            return None;
        }
        FfClips::sfx(key).map(|(bytes, _ext)| bytes)
    }
}

/// The cab overlay uses stereo PCM16 at 48 kHz. Read chunks so a WAV
/// with producer metadata before its samples still works.
fn cab_wav_samples(bytes: &[u8]) -> Option<&[u8]> {
    pcm16_samples(bytes, 2)
}

pub(super) fn pcm16_samples(bytes: &[u8], channels: u16) -> Option<&[u8]> {
    if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut position = 12;
    let mut pcm = false;
    while let Some(header) = bytes.get(position..position + 8) {
        let size = u32::from_le_bytes(header[4..8].try_into().ok()?) as usize;
        let start = position + 8;
        let chunk = bytes.get(start..start.checked_add(size)?)?;
        match &header[..4] {
            b"fmt " => {
                pcm = chunk.get(..2)? == [1, 0]
                    && chunk.get(2..4)? == channels.to_le_bytes()
                    && chunk.get(4..8)? == CAB_SAMPLE_RATE.to_le_bytes()
                    && chunk.get(12..14)? == (channels * 2).to_le_bytes()
                    && chunk.get(14..16)? == [16, 0];
            }
            b"data" => {
                return (pcm
                    && !chunk.is_empty()
                    && chunk.len() % (usize::from(channels) * 2) == 0)
                    .then_some(chunk);
            }
            _ => {}
        }
        position = start + size + (size & 1);
    }
    None
}

pub(super) fn cab_start_frames(bytes: &[u8]) -> Option<usize> {
    let frames = cab_wav_samples(bytes)?.len() / CAB_FRAME_BYTES;
    (frames <= CAB_START_MAX_FRAMES).then_some(frames)
}

pub(super) fn diesel_loop_samples<'a>(key: &str, bytes: &'a [u8]) -> Option<&'a [u8]> {
    let samples = cab_wav_samples(bytes)?;
    super::diesel::valid_layer_frames(key, samples.len() / CAB_FRAME_BYTES).then_some(samples)
}

// Run the last part of the prepared idle under the starter. Only the
// leading copy fades up. The loop begins at its original first sample
// and never revisits the fade or the silence, even if an update is late.
fn idle_under_starter(bytes: &[u8], frames: usize) -> Option<Arc<[u8]>> {
    if !(1..=CAB_START_MAX_FRAMES).contains(&frames) {
        return None;
    }
    let samples = cab_wav_samples(bytes)?;
    let overlap = (CAB_SAMPLE_RATE as usize * 4 / 5)
        .min(frames / 3)
        .min(samples.len() / CAB_FRAME_BYTES);
    let length = frames * CAB_FRAME_BYTES + samples.len();
    let mut out = ff_core::wav::pcm16_header(length / 2, 2, CAB_SAMPLE_RATE);
    out.resize(out.len() + (frames - overlap) * CAB_FRAME_BYTES, 0);
    let tail = &samples[samples.len() - overlap * CAB_FRAME_BYTES..];
    let (tail_frames, _) = tail.as_chunks::<CAB_FRAME_BYTES>();
    for (i, frame) in tail_frames.iter().enumerate() {
        let t = (i + 1) as f64 / overlap as f64;
        let gain = t * t * (3.0 - 2.0 * t);
        for &channel in frame.as_chunks::<2>().0 {
            let sample = i16::from_le_bytes(channel);
            let scaled = (f64::from(sample) * gain).round() as i16;
            out.extend_from_slice(&scaled.to_le_bytes());
        }
    }
    out.extend_from_slice(samples);
    Some(out.into())
}

fn cab_band_with_preroll(key: &str, bytes: &[u8], frames: usize) -> Option<Arc<[u8]>> {
    if !(1..=CAB_START_MAX_FRAMES).contains(&frames) {
        return None;
    }
    let samples = if super::diesel::is_layer(key) {
        Cow::Borrowed(diesel_loop_samples(key, bytes)?)
    } else if is_stereo_cab_loop(key) {
        Cow::Owned(cab_loop_samples(key, bytes)?)
    } else {
        return None;
    };
    let silence_bytes = frames * CAB_FRAME_BYTES;
    let mut out =
        ff_core::wav::pcm16_header((silence_bytes + samples.len()) / 2, 2, CAB_SAMPLE_RATE);
    out.resize(out.len() + silence_bytes, 0);
    out.extend_from_slice(&samples);
    Some(out.into())
}

/// The RPM a known cab recording was made at, read from the loop table by
/// its key and length. A pull loop shares its band's plain rows, since the
/// Mack set ships the same cut under both names. `None` for a recording the
/// table does not know, which then plays at its band's default native.
pub(super) fn cab_loop_native(key: &str, bytes: &[u8]) -> Option<f64> {
    let frames = cab_wav_samples(bytes)?.len() / CAB_FRAME_BYTES;
    cab_loop_row(key, frames).map(|&(.., native)| native)
}

fn cab_loop_row(
    key: &str,
    frames: usize,
) -> Option<&'static (&'static str, usize, usize, usize, f64)> {
    let plain = key.strip_suffix("_pull");
    let matches = |candidate: &str, expected: usize| expected == frames && candidate == key;
    CAB_LOOP_RANGES
        .iter()
        .find(|(candidate, expected, ..)| matches(candidate, *expected))
        .or_else(|| {
            let plain = plain?;
            CAB_LOOP_RANGES
                .iter()
                .find(|(candidate, expected, ..)| *expected == frames && *candidate == plain)
        })
}

pub(super) fn cab_loop_wav(key: &str, bytes: &[u8]) -> Option<Arc<[u8]>> {
    if key.starts_with(super::STEREO_LADDER_PREFIX) {
        type LadderCacheMap = std::collections::HashMap<(String, usize), Arc<[u8]>>;
        static LADDER_CACHE: std::sync::OnceLock<std::sync::Mutex<LadderCacheMap>> =
            std::sync::OnceLock::new();
        let cache = LADDER_CACHE.get_or_init(|| std::sync::Mutex::new(Default::default()));
        let cache_key = (key.to_string(), bytes.len());
        if let Ok(guard) = cache.lock() {
            if let Some(hit) = guard.get(&cache_key) {
                return Some(Arc::clone(hit));
            }
        }
        let samples = cab_loop_samples(key, bytes)?;
        let mut out = ff_core::wav::pcm16_header(samples.len() / 2, 2, CAB_SAMPLE_RATE);
        out.extend_from_slice(&samples);
        let arc: Arc<[u8]> = out.into();
        if let Ok(mut guard) = cache.lock() {
            guard.insert(cache_key, Arc::clone(&arc));
        }
        return Some(arc);
    }
    let samples = cab_loop_samples(key, bytes)?;
    let mut out = ff_core::wav::pcm16_header(samples.len() / 2, 2, CAB_SAMPLE_RATE);
    out.extend_from_slice(&samples);
    Some(out.into())
}

const LADDER_LOOP_MIN_FRAMES: usize = CAB_SAMPLE_RATE as usize / 2;
const LADDER_LEVEL_BLOCK_FRAMES: usize = CAB_SAMPLE_RATE as usize / 200; // 5 ms
const LADDER_LEVEL_HALF_WINDOW_BLOCKS: usize = 30; // +/-150 ms = 300 ms circular window
const LADDER_FADE_FRAMES: usize = CAB_SAMPLE_RATE as usize / 2; // 500 ms equal-power overlap
const LADDER_SEARCH_FRAMES: usize = CAB_SAMPLE_RATE as usize / 4; // 250 ms phase search
const LADDER_CORR_FRAMES: usize = CAB_SAMPLE_RATE as usize / 10; // 100 ms correlation window
const LADDER_SEARCH_DECIM: usize = 16; // 2.75 kHz coarse grid for fast O(N) phase search

/// Align a ladder loop's wrap seam to the best-correlated engine firing cycle
/// with a long equal-power crossfade, then level slow RMS drift circularly
/// across the assembled loop so highway loops play without boundary clicks,
/// timbre jumps, or crossfade volume pulses.
fn prepare_ladder_loop_samples(samples: &[u8]) -> Option<Vec<u8>> {
    let frames = samples.len() / CAB_FRAME_BYTES;
    if frames < LADDER_LOOP_MIN_FRAMES {
        return Some(samples.to_vec());
    }
    let mut pcm = Vec::with_capacity(frames * 2);
    for &chunk in samples.as_chunks::<2>().0 {
        pcm.push(f64::from(i16::from_le_bytes(chunk)));
    }

    // 1. Two-stage phase-locked correlation search across up to 250 ms:
    // coarse 16x-decimated scan followed by +/-16 frame full-rate refinement
    // over the center of the equal-power overlap.
    let fade = LADDER_FADE_FRAMES.min(frames / 3);
    let search = LADDER_SEARCH_FRAMES.min(frames / 4);
    let corr_len = LADDER_CORR_FRAMES.min(fade);
    let corr_off = (fade - corr_len) / 2;
    let mono: Vec<f64> = (0..frames)
        .map(|i| (pcm[i * 2] + pcm[i * 2 + 1]) * 0.5)
        .collect();
    let corr_at = |t0: usize, step: usize| -> f64 {
        let (mut dot, mut e1, mut e2) = (0.0, 0.0, 0.0);
        let mut i = corr_off;
        let end = corr_off + corr_len;
        while i < end {
            let a = mono[i];
            let b = mono[t0 + i];
            dot += a * b;
            e1 += a * a;
            e2 += b * b;
            i += step;
        }
        dot / ((e1 * e2).sqrt() + 1e-9)
    };
    let mut best_d = 0usize;
    let mut best_score = f64::NEG_INFINITY;
    let mut d = 0usize;
    while d <= search {
        let t0 = frames - fade - d;
        if t0 <= fade {
            break;
        }
        let sc = corr_at(t0, LADDER_SEARCH_DECIM);
        if sc > best_score {
            best_score = sc;
            best_d = d;
        }
        d += LADDER_SEARCH_DECIM;
    }
    let refine_lo = best_d.saturating_sub(LADDER_SEARCH_DECIM);
    let refine_hi = (best_d + LADDER_SEARCH_DECIM).min(search);
    for d in refine_lo..=refine_hi {
        let t0 = frames - fade - d;
        if t0 <= fade {
            break;
        }
        let sc = corr_at(t0, 4);
        if sc > best_score {
            best_score = sc;
            best_d = d;
        }
    }
    let t0 = frames - fade - best_d;

    // 2. Assemble [fade..t0] followed by the long equal-power seam crossfade.
    let mut assembled = Vec::with_capacity(t0 * 2);
    assembled.extend_from_slice(&pcm[fade * 2..t0 * 2]);
    let half_pi = std::f64::consts::FRAC_PI_2;
    for i in 0..fade {
        let u = i as f64 / fade as f64;
        let w_tail = (u * half_pi).cos();
        let w_head = (u * half_pi).sin();
        for ch in 0..2 {
            assembled.push(pcm[(t0 + i) * 2 + ch] * w_tail + pcm[i * 2 + ch] * w_head);
        }
    }

    // 3. Circular slow RMS leveling on the assembled loop so any crossfade
    // energy bump/dip and any recording swell are flattened seamlessly.
    let out_frames = assembled.len() / 2;
    let blk = LADDER_LEVEL_BLOCK_FRAMES;
    let nb = out_frames.div_ceil(blk);
    let mut blk_e = Vec::with_capacity(nb);
    for b in 0..nb {
        let i0 = b * blk * 2;
        let i1 = ((b + 1) * blk).min(out_frames) * 2;
        let seg = &assembled[i0..i1];
        let e = seg.iter().map(|&x| x * x).sum::<f64>() / seg.len().max(1) as f64;
        blk_e.push(e);
    }
    let mean_rms = (blk_e.iter().sum::<f64>() / nb.max(1) as f64).sqrt();
    let half = LADDER_LEVEL_HALF_WINDOW_BLOCKS.min(nb / 2);
    let win_len = (half * 2 + 1) as f64;
    let mut gains = Vec::with_capacity(nb);
    for b in 0..nb {
        let mut sum = 0.0;
        for off in 0..=(half * 2) {
            let idx = (b + nb + off - half) % nb;
            sum += blk_e[idx];
        }
        let loc_rms = (sum / win_len).sqrt();
        gains.push((mean_rms / loc_rms.max(1.0)).clamp(0.65, 1.50));
    }

    let mut out = Vec::with_capacity(out_frames * CAB_FRAME_BYTES);
    for i in 0..out_frames {
        let pos_b = i as f64 / blk as f64;
        let b0 = (pos_b as usize).min(nb - 1);
        let b1 = (b0 + 1) % nb;
        let frac = pos_b - b0 as f64;
        let g = gains[b0] * (1.0 - frac) + gains[b1] * frac;
        for ch in 0..2 {
            let v = (assembled[i * 2 + ch] * g)
                .round()
                .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    Some(out)
}

fn cab_loop_samples(key: &str, bytes: &[u8]) -> Option<Vec<u8>> {
    let samples = cab_wav_samples(bytes)?;
    if key.starts_with(super::STEREO_LADDER_PREFIX) {
        return prepare_ladder_loop_samples(samples);
    }
    let frames = samples.len() / CAB_FRAME_BYTES;
    if let Some(&(_, _, start, end, _)) = cab_loop_row(key, frames) {
        return Some(
            samples
                .get(start * CAB_FRAME_BYTES..end * CAB_FRAME_BYTES)?
                .to_vec(),
        );
    }
    let fade_bytes = CAB_LOOP_CROSSFADE_FRAMES * CAB_FRAME_BYTES;
    let middle = samples.get(fade_bytes..samples.len().checked_sub(fade_bytes)?)?;
    let tail = samples.get(samples.len() - fade_bytes..)?;
    let head = samples.get(..fade_bytes)?;
    let mut out = Vec::with_capacity(samples.len() - fade_bytes);
    out.extend_from_slice(middle);
    for i in 0..CAB_LOOP_CROSSFADE_FRAMES {
        let progress = (i + 1) as f64 / (CAB_LOOP_CROSSFADE_FRAMES + 1) as f64;
        let tail_gain = (progress * std::f64::consts::FRAC_PI_2).cos();
        let head_gain = (progress * std::f64::consts::FRAC_PI_2).sin();
        for channel in 0..2 {
            let offset = (i * 2 + channel) * 2;
            let tail_sample = i16::from_le_bytes(tail[offset..offset + 2].try_into().ok()?);
            let head_sample = i16::from_le_bytes(head[offset..offset + 2].try_into().ok()?);
            let sample = (f64::from(tail_sample) * tail_gain + f64::from(head_sample) * head_gain)
                .round()
                .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
            out.extend_from_slice(&sample.to_le_bytes());
        }
    }
    Some(out)
}

/// The sample rate a clip was recorded at, read from its own headers: what
/// BASS reported as a stream's starting `FREQ`, which sample-unit loop
/// points are counted in. WAV and Ogg Vorbis read their headers; Opus always
/// decodes at 48 kHz. `None` for anything else.
pub fn clip_sample_rate(bytes: &[u8]) -> Option<f64> {
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        let mut at = 12;
        while at + 8 <= bytes.len() {
            let size = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().ok()?) as usize;
            if &bytes[at..at + 4] == b"fmt " {
                let rate = bytes.get(at + 12..at + 16)?;
                return Some(f64::from(u32::from_le_bytes(rate.try_into().ok()?)));
            }
            at += 8 + size + (size & 1);
        }
        return None;
    }
    if bytes.len() >= 28 && &bytes[0..4] == b"OggS" {
        let packet = 27 + bytes[26] as usize;
        let head = bytes.get(packet..packet + 16)?;
        if &head[..7] == b"\x01vorbis" {
            let rate = u32::from_le_bytes(head[12..16].try_into().ok()?);
            return (rate > 0).then_some(f64::from(rate));
        }
        if &head[..8] == b"OpusHead" {
            return Some(48_000.0);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wav_reports_its_fmt_rate() {
        let wav = hearken::synth::wav_bytes(&[0.0; 100], 22_050);
        assert_eq!(clip_sample_rate(&wav), Some(22_050.0));
        assert_eq!(clip_sample_rate(b"not audio"), None);
    }

    #[test]
    fn truck_idle_catches_once_before_the_unmodified_loop() {
        let frames = CAB_SAMPLE_RATE as usize * 3;
        let wav = ff_core::wav::pcm16_wav(&[3000, -1500].repeat(48_000), 2, CAB_SAMPLE_RATE);
        let prepared = idle_under_starter(&wav, frames).unwrap();
        let pcm = cab_wav_samples(&prepared).unwrap();
        let join = frames * CAB_FRAME_BYTES;
        assert!(pcm[..join - 38_400 * CAB_FRAME_BYTES]
            .iter()
            .all(|&v| v == 0));
        let middle = join - 19_200 * CAB_FRAME_BYTES;
        assert_eq!(&pcm[middle..middle + 2], &1500_i16.to_le_bytes());
        assert_eq!(
            &pcm[join - CAB_FRAME_BYTES..join],
            &pcm[join..join + CAB_FRAME_BYTES]
        );
        assert_eq!(&pcm[join..], cab_wav_samples(&wav).unwrap());
        assert!(idle_under_starter(&wav, usize::MAX).is_none());
    }

    #[test]
    fn cab_band_is_silent_for_the_intro_and_uses_the_prepared_loop() {
        let intro_frames = 9_600;
        let pcm: Vec<i16> = (0..12_000).flat_map(|i| [100 + i, -100 - i]).collect();
        let wav = ff_core::wav::pcm16_wav(&pcm, 2, CAB_SAMPLE_RATE);
        assert_eq!(cab_start_frames(&wav), Some(12_000));
        let prepared = cab_band_with_preroll("engine_stereo/idle", &wav, intro_frames).unwrap();
        let samples = cab_wav_samples(&prepared).unwrap();
        let silence_end = intro_frames * CAB_FRAME_BYTES;
        assert!(samples[..silence_end].iter().all(|&byte| byte == 0));
        assert_eq!(
            &samples[silence_end..],
            cab_loop_samples("engine_stereo/idle", &wav)
                .unwrap()
                .as_slice()
        );
    }

    #[test]
    fn diesel_preroll_leaves_new_and_legacy_loop_frames_intact() {
        const KEY: &str = "diesel/fleet/idle";
        let intro_frames = 9_600;
        for length in [23 * 9_600, 96_000] {
            let mut pcm = vec![0; length * 2];
            pcm[..2].copy_from_slice(&[123, -456]);
            pcm[(length - 1) * 2..].copy_from_slice(&[-321, 654]);
            let wav = ff_core::wav::pcm16_wav(&pcm, 2, CAB_SAMPLE_RATE);
            let prepared = cab_band_with_preroll(KEY, &wav, intro_frames).unwrap();
            let samples = cab_wav_samples(&prepared).unwrap();
            let silence_end = intro_frames * CAB_FRAME_BYTES;
            assert_eq!(samples.len(), (intro_frames + length) * CAB_FRAME_BYTES);
            assert!(samples[..silence_end].iter().all(|&byte| byte == 0));
            assert_eq!(
                &samples[silence_end..],
                diesel_loop_samples(KEY, &wav).unwrap()
            );
        }

        let wrong_layer = ff_core::wav::pcm16_wav(&vec![0; 19 * 9_600 * 2], 2, CAB_SAMPLE_RATE);
        assert!(cab_band_with_preroll(KEY, &wrong_layer, intro_frames).is_none());
        assert!(
            cab_band_with_preroll("diesel/character/unknown", &wrong_layer, intro_frames).is_none()
        );
    }

    #[test]
    fn cab_loop_crossfades_its_tail_into_its_head() {
        let pcm: Vec<i16> = (0..12_000).flat_map(|i| [100 + i, -100 - i]).collect();
        let wav = ff_core::wav::pcm16_wav(&pcm, 2, CAB_SAMPLE_RATE);
        let looped = cab_loop_samples("engine_stereo/test", &wav).unwrap();
        assert_eq!(
            looped.len(),
            (12_000 - CAB_LOOP_CROSSFADE_FRAMES) * CAB_FRAME_BYTES
        );
        assert_eq!(
            &looped[..CAB_FRAME_BYTES],
            &cab_wav_samples(&wav).unwrap()[CAB_LOOP_CROSSFADE_FRAMES * CAB_FRAME_BYTES..]
                [..CAB_FRAME_BYTES]
        );
    }

    #[test]
    fn approved_cab_loop_uses_its_phase_matched_boundaries() {
        let (_, frames, start, end, _) = CAB_LOOP_RANGES[0];
        let pcm: Vec<i16> = (0..frames)
            .flat_map(|frame| {
                let sample = (frame % i16::MAX as usize) as i16;
                [sample, -sample]
            })
            .collect();
        let wav = ff_core::wav::pcm16_wav(&pcm, 2, CAB_SAMPLE_RATE);
        let looped = cab_loop_samples("engine_stereo/idle", &wav).unwrap();
        assert_eq!(looped.len(), (end - start) * CAB_FRAME_BYTES);
        assert_eq!(
            &looped[..CAB_FRAME_BYTES],
            &cab_wav_samples(&wav).unwrap()[start * CAB_FRAME_BYTES..(start + 1) * CAB_FRAME_BYTES]
        );
    }

    #[test]
    fn retained_cab_loop_uses_its_original_phase_matched_boundaries() {
        let (_, frames, start, end, _) = CAB_LOOP_RANGES[2];
        let pcm: Vec<i16> = (0..frames)
            .flat_map(|frame| {
                let sample = (frame % i16::MAX as usize) as i16;
                [sample, -sample]
            })
            .collect();
        let wav = ff_core::wav::pcm16_wav(&pcm, 2, CAB_SAMPLE_RATE);
        let looped = cab_loop_samples("engine_stereo/low", &wav).unwrap();
        assert_eq!(looped.len(), (end - start) * CAB_FRAME_BYTES);
        assert_eq!(
            &looped[..CAB_FRAME_BYTES],
            &cab_wav_samples(&wav).unwrap()[start * CAB_FRAME_BYTES..(start + 1) * CAB_FRAME_BYTES]
        );
    }

    #[test]
    fn packed_high_pull_loops_whole() {
        let frames = 52_848;
        let pcm: Vec<i16> = (0..frames)
            .flat_map(|frame| {
                let sample = (frame % i16::MAX as usize) as i16;
                [sample, -sample]
            })
            .collect();
        let wav = ff_core::wav::pcm16_wav(&pcm, 2, CAB_SAMPLE_RATE);
        let looped = cab_loop_samples(STEREO_HIGH_PULL.0, &wav).unwrap();
        assert_eq!(looped, cab_wav_samples(&wav).unwrap());
    }

    #[test]
    fn a_generated_sound_registered_after_a_miss_resolves() {
        let key = "test/hearken_clips_late_registration";
        let mut clips = FfClips;
        assert!(clips.load(key).is_none());
        let wav = hearken::synth::wav_bytes(&[0.0; 10], 44_100);
        ff_core::assets_pack::register_generated_sound(key, wav.clone(), "wav");
        assert_eq!(clips.load(key).as_deref(), Some(&wav[..]));
    }

    #[test]
    fn turbo_replacements_resolve_to_ogg_files() {
        for key in [
            ff_core::sim::turbo::TURBO_BLOWOFF_KEY,
            ff_core::sim::turbo::TURBO_SPOOL_KEY,
        ] {
            let (bytes, extension) = FfClips::sfx(key).expect("turbo asset");
            assert_eq!(extension, "ogg");
            assert!(bytes.starts_with(b"OggS"), "{key} is not an Ogg file");
        }
    }

    #[test]
    fn ladder_loop_phase_aligns_and_smooths_wrap_seam() {
        // 1.2 s synthetic 90 Hz stereo tone with a non-integer cycle count so
        // raw wrap has a large discontinuity, plus a slow amplitude swell.
        let frames = CAB_SAMPLE_RATE as usize * 6 / 5;
        let pcm: Vec<i16> = (0..frames)
            .flat_map(|i| {
                let t = i as f64 / f64::from(CAB_SAMPLE_RATE);
                let swell = 1.0 + 0.18 * (2.0 * std::f64::consts::PI * 0.8 * t).sin();
                let v =
                    (9000.0 * swell * (2.0 * std::f64::consts::PI * 93.7 * t).sin()).round() as i16;
                [v, v]
            })
            .collect();
        let wav = ff_core::wav::pcm16_wav(&pcm, 2, CAB_SAMPLE_RATE);
        let looped = cab_loop_samples("engine_stereo/ladder/p1858", &wav).unwrap();
        let out_frames = looped.len() / CAB_FRAME_BYTES;
        assert!(out_frames > frames / 2 && out_frames < frames);
        let first = i16::from_le_bytes([looped[0], looped[1]]);
        let last = i16::from_le_bytes([
            looped[(out_frames - 1) * CAB_FRAME_BYTES],
            looped[(out_frames - 1) * CAB_FRAME_BYTES + 1],
        ]);
        let seam_jump = (i32::from(first) - i32::from(last)).abs();
        assert!(
            seam_jump < 400,
            "expected phase-aligned seam jump < 400, got {seam_jump}"
        );
    }
}
