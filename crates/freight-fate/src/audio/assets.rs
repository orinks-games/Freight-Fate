//! Where sounds come from: the generated-sound registry, the shipped packs,
//! the licensed overlay and the loose tree -- in that order -- plus the
//! clip-length and cab-sealed caches built on top of the lookup.
//!
//! The module-level half of `freight_fate/audio.py` (`_asset_path`,
//! `_asset_bytes`, `_playback_bytes`, `asset_length_s`,
//! `verify_sound_assets`). The lookup is also offered with the pack and the
//! roots injected (`asset_bytes_from`, `asset_path_in`) so the resolution
//! rules can be pinned against fixture packs and trees without touching the
//! process-wide defaults.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ff_core::assets_pack::{self, generated_sound, generated_sound_version, CombinedPack};
use ff_core::data::data_resources::data_root;
use once_cell::sync::Lazy;

use super::{is_stereo_cab_loop, AudioError, STEREO_ENGINE_BANDS};

/// The bytes behind a sound key and the extension they were found under.
pub type AssetBytes = (Arc<[u8]>, String);

/// Extension preference for effects and loops.
pub const SFX_EXTENSIONS: &[&str] = &["ogg", "wav"];
/// Extension preference for music. Music ships as Opus
/// (`tools/encode_music_opus.py`): far smaller for background beds at the
/// same perceived quality. Ogg stays in the list so a partial migration and
/// the effects tree, which are still Vorbis, keep resolving. WAV, MP3 and
/// FLAC decode too. Tracker modules still resolve, so a key that names one
/// is found and refused (see [`MODULE_EXTENSIONS`]) rather than missing.
pub const MUSIC_EXTENSIONS: &[&str] = &[
    "opus", "ogg", "wav", "mp3", "flac", "it", "xm", "s3m", "mod", "mo3",
];
/// Tracker modules (as made in OpenMPT). BASS played them; Hearken has no
/// tracker player, so the music channel refuses them and a playlist skips
/// the entry.
pub const MODULE_EXTENSIONS: &[&str] = &["it", "xm", "s3m", "mod", "mo3"];

/// The parent of the data tree: the repo root in a checkout (`data/`,
/// `assets/sounds/`, `assets/lib/`), `<exe dir>/freight_fate/` when packaged
/// (`data/`, `assets/sounds/`, `lib/`).
pub fn package_root() -> PathBuf {
    package_root_for(data_root())
}

fn package_root_for(data_root: &Path) -> PathBuf {
    data_root
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("freight_fate"))
}

/// The committed sound tree (`ASSETS` in Python).
pub fn assets_dir() -> PathBuf {
    package_root().join("assets").join("sounds")
}

/// Licensed sound-library overlay (gitignored, never committed). A machine
/// that owns the purchased libraries drops encoded assets here under the
/// same keys; they take precedence over the committed tree, so a clean
/// clone still runs on the synthesized fallbacks. Release builds bake the
/// overlay into sounds.pak.
pub fn assets_licensed_dir() -> PathBuf {
    package_root().join("assets").join("sounds-licensed")
}

/// The loose-file roots in lookup order: the licensed overlay, then the
/// committed tree.
pub fn asset_roots() -> [PathBuf; 2] {
    [assets_licensed_dir(), assets_dir()]
}

/// Loose-file lookup over the given roots; source checkouts and asset
/// tooling only.
pub fn asset_path_in(roots: &[PathBuf], key: &str, extensions: &[&str]) -> Option<PathBuf> {
    for root in roots {
        for ext in extensions {
            let path = root.join(format!("{key}.{ext}"));
            if path.exists() {
                return Some(path);
            }
        }
    }
    None
}

/// Loose-file lookup over the default roots.
pub fn asset_path(key: &str, extensions: &[&str]) -> Option<PathBuf> {
    asset_path_in(&asset_roots(), key, extensions)
}

/// Recordings that replace a logical game sound, leaving old packs and
/// generated fallbacks available under the original logical key.
fn recording_alias(key: &str) -> Option<&'static str> {
    match key {
        "vehicle/road" => Some("vehicle/asphalt"),
        "traffic/highway_bed" => Some("traffic/distant_freeway"),
        "cab/fan" => Some("cab/blower"),
        "cab/wiper_swipe_low_a" => Some("cab/blade_wet_low_a"),
        "cab/wiper_swipe_low_b" => Some("cab/blade_wet_low_b"),
        "cab/wiper_swipe_high_a" => Some("cab/blade_wet_high_a"),
        "cab/wiper_swipe_high_b" => Some("cab/blade_wet_high_b"),
        "cab/wiper_squeak_low_a" => Some("cab/blade_dry_low_a"),
        "cab/wiper_squeak_low_b" => Some("cab/blade_dry_low_b"),
        "cab/wiper_squeak_high_a" => Some("cab/blade_dry_high_a"),
        "cab/wiper_squeak_high_b" => Some("cab/blade_dry_high_b"),
        "vehicle/edge_clip" => Some("action/edge_clip"),
        "vehicle/edge_strip" => Some("action/edge_strip"),
        "vehicle/edge_shoulder" => Some("action/edge_shoulder"),
        "vehicle/lane_line_cross" => Some("action/lane_line_cross"),
        "vehicle/rumble_strip" => Some("action/rumble_strip"),
        "vehicle/transverse_strips" => Some("action/transverse_strips"),
        "vehicle/turn_signal" => Some("action/turn_signal"),
        "vehicle/turn_signal_off" => Some("action/turn_signal_off"),
        "vehicle/air_pressurize" => Some("action/air_pressurize"),
        "vehicle/air_dryer_purge_cab" => Some("action/air_dryer_purge_cab"),
        "vehicle/low_air_buzzer" => Some("action/low_air_buzzer"),
        "vehicle/brake_set" => Some("action/brake_set"),
        "vehicle/brake_release" => Some("action/brake_release"),
        "vehicle/brake_air" => Some("action/brake_air"),
        "vehicle/ebrake" => Some("action/ebrake"),
        "vehicle/tire_screech" => Some("action/tire_screech"),
        "vehicle/gear_grind" => Some("action/gear_grind"),
        "vehicle/gear_shift" => Some("action/gear_shift"),
        "vehicle/air_dryer_purge" => Some("action/air_dryer_purge_cab"),
        "ui/menu_move" => Some("action/ui_menu_move"),
        "ui/menu_select" => Some("action/ui_menu_select"),
        "ui/menu_back" => Some("action/ui_menu_back"),
        "ui/menu_open" => Some("action/ui_menu_open"),
        "ui/notify" => Some("action/ui_notify"),
        "ui/error" => Some("action/ui_error"),
        "ui/warning" => Some("action/ui_warning"),
        "ui/pause" => Some("action/ui_pause"),
        "ui/unpause" => Some("action/ui_unpause"),
        "ui/tick" => Some("action/ui_tick"),
        "ui/level_up" => Some("action/ui_level_up"),
        "ui/cash" => Some("action/ui_cash"),
        "ui/job_complete" => Some("action/ui_job_complete"),
        "events/hazard_warning" => Some("action/hazard_warning"),
        "events/hazard_clear" => Some("action/hazard_clear"),
        "events/traffic_slowing" => Some("action/traffic_slowing"),
        "events/turn_ahead" => Some("action/turn_ahead"),
        "events/turn_left" => Some("action/turn_left"),
        "events/turn_right" => Some("action/turn_right"),
        "events/inspection_warning" => Some("action/inspection_warning"),
        "events/weigh_station_warning" => Some("action/weigh_station_warning"),
        "events/scale_green" => Some("action/scale_green"),
        "events/scale_red" => Some("action/scale_red"),
        "events/ramp_light_green" => Some("action/ramp_light_green"),
        "events/ramp_light_red" => Some("action/ramp_light_red"),
        "events/construction_zone" => Some("action/construction_zone"),
        "events/spike_strip" => Some("action/spike_strip"),
        "driver/yawn" => Some("action/yawn"),
        "events/police_siren" => Some("action/police_siren"),
        "cab/fog_cue" => Some("action/fog_cue"),
        "cab/frost_cue" => Some("action/frost_cue"),
        "cab/glass_clear" => Some("action/glass_clear"),
        "vehicle/collision" => Some("action/collision"),
        "vehicle/brake_squeal" => Some("action/brake_squeal"),
        "vehicle/lane_centered" => Some("action/lane_centered"),
        "vehicle/overspeed_chime" => Some("action/overspeed_chime"),
        "vehicle/liquid_wash" => Some("action/liquid_wash"),
        "vehicle/liquid_hit" => Some("action/liquid_hit"),
        "vehicle/liquid_hit_lateral" => Some("action/liquid_hit_lateral"),
        "vehicle/reverse" => Some("action/reverse"),
        "vehicle/brake_hiss_bed" => Some("action/brake_hiss_bed"),
        "cab/splitter_click" => Some("action/splitter_click"),
        "guide/lane_guide_tone" => Some("action/lane_guide_tone"),
        "assist/blind_spot_chirp" => Some("action/blind_spot_chirp"),
        "assist/keeper_lock" => Some("action/keeper_lock"),
        "assist/curve_servo" => Some("action/curve_servo"),
        "assist/lane_keep_dropout" => Some("action/lane_keep_dropout"),
        "enforcement/signature" => Some("action/signature"),
        _ => None,
    }
}

/// Whether `key` exists in the shipped pack or loose sound roots (ignoring any
/// runtime-synthesized fallback in the generated-sound registry).
pub fn has_shipped_asset(key: &str, extensions: &[&str]) -> bool {
    let pack = assets_pack::open_default();
    has_shipped_asset_in(pack.as_deref(), &asset_roots(), key, extensions)
}

fn has_shipped_asset_in(
    pack: Option<&CombinedPack>,
    roots: &[PathBuf],
    key: &str,
    extensions: &[&str],
) -> bool {
    let present = |key: &str, extensions: &[&str]| {
        pack.is_some_and(|pack| {
            extensions
                .iter()
                .any(|ext| pack.has(&format!("{key}.{ext}")))
        }) || asset_path_in(roots, key, extensions).is_some()
    };
    (extensions.contains(&"ogg")
        && recording_alias(key).is_some_and(|alias| present(alias, &["ogg"])))
        || present(key, extensions)
}

/// Stereo is a complete, calibrated stepped ladder or legacy five-band ring of
/// WAV cuts. Check membership before opening tracks so a partial overlay never
/// starts.
pub fn stereo_engine_available() -> bool {
    let pack = assets_pack::open_default();
    let roots = asset_roots();
    let has_wav = |key: &str| {
        generated_sound(key).is_some()
            || pack
                .as_ref()
                .is_some_and(|pack| pack.has(&format!("{key}.wav")))
            || asset_path_in(&roots, key, &["wav"]).is_some()
    };
    if let Some((bytes, _)) = asset_bytes_from(
        pack.as_deref(),
        &roots,
        super::STEREO_LADDER_MANIFEST_KEY,
        &["json"],
    ) {
        if let Some(loops) = super::hearken_ladder::parse_manifest(&bytes) {
            if loops
                .iter()
                .any(|cab| cab.role != super::BandRole::Coast && has_wav(&cab.key))
            {
                return true;
            }
        }
    }
    STEREO_ENGINE_BANDS.iter().all(|(key, _)| has_wav(key))
}

/// Bytes and extension for a sound key, from `pack` or the loose `roots`.
///
pub fn asset_bytes_from(
    pack: Option<&CombinedPack>,
    roots: &[PathBuf],
    key: &str,
    extensions: &[&str],
) -> Option<AssetBytes> {
    if let Some((data, ext)) = generated_sound(key) {
        return Some((Arc::from(data.as_slice()), ext));
    }
    if let Some(pack) = pack {
        for ext in extensions {
            if let Some(data) = pack.read(&format!("{key}.{ext}")) {
                return Some((Arc::from(data), (*ext).to_string()));
            }
        }
    }
    let path = asset_path_in(roots, key, extensions)?;
    match std::fs::read(&path) {
        Ok(data) => {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_string();
            Some((Arc::from(data), ext))
        }
        Err(err) => {
            log::warn!("Unreadable sound file: {} ({err})", path.display());
            None
        }
    }
}

/// Bytes and extension for a sound key, from the shipped pack or loose
/// files.
///
/// Frozen builds carry the sounds packed into `sounds.pak` (see
/// `assets_pack`); source checkouts read the editable `assets/sounds` tree.
/// Synthesized cues published through `register_generated_sound` win over
/// both.
pub fn asset_bytes(key: &str, extensions: &[&str]) -> Option<AssetBytes> {
    let pack = assets_pack::open_default();
    asset_bytes_from(pack.as_deref(), &asset_roots(), key, extensions)
}

/// A cache whose entries each remember their key's generated-sound version:
/// registering or dropping that key invalidates its entry alone, because
/// anything measured or rendered from the old bytes was measuring nothing
/// (the Python `register_generated_sound` popped the key from `_LENGTHS`
/// and `_CAB_SEALED`). A synthesized piece coming and going never costs an
/// engine band its sealed cut.
struct VersionedCache<T> {
    map: HashMap<String, (u64, T)>,
}

impl<T> VersionedCache<T> {
    fn new() -> Self {
        Self {
            map: HashMap::new(),
        }
    }

    fn get(&self, key: &str) -> Option<&T> {
        self.map
            .get(key)
            .filter(|(version, _)| *version == generated_sound_version(key))
            .map(|(_, value)| value)
    }

    fn insert(&mut self, key: &str, value: T) {
        self.map
            .insert(key.to_string(), (generated_sound_version(key), value));
    }
}

/// Measured playing times, by sound key. See [`asset_length_s`].
static LENGTHS: Lazy<Mutex<VersionedCache<f64>>> = Lazy::new(|| Mutex::new(VersionedCache::new()));

/// Bytes for a sound as the player should HEAR it.
///
/// The licensed stereo engine cuts are WAV recordings and never fall through
/// to an older format with the same key.
pub fn playback_bytes(key: &str, extensions: &[&str]) -> Option<AssetBytes> {
    let pack = assets_pack::open_default();
    playback_bytes_from(pack.as_deref(), &asset_roots(), key, extensions)
}

fn playback_bytes_from(
    pack: Option<&CombinedPack>,
    roots: &[PathBuf],
    key: &str,
    extensions: &[&str],
) -> Option<AssetBytes> {
    if is_stereo_cab_loop(key) {
        return asset_bytes_from(pack, roots, key, &["wav"]);
    }
    if extensions.contains(&"ogg") {
        if let Some(asset) =
            recording_alias(key).and_then(|alias| asset_bytes_from(pack, roots, alias, &["ogg"]))
        {
            return Some(asset);
        }
    }
    asset_bytes_from(pack, roots, key, extensions)
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn i64_at(data: &[u8], at: usize) -> Option<i64> {
    Some(i64::from_le_bytes(data.get(at..at + 8)?.try_into().ok()?))
}

/// Playing time of a RIFF/WAVE file from its headers, as Python's `wave`
/// module measured it: data-chunk frames over the sample rate. `None` for
/// anything `wave.open` would have refused (not RIFF/WAVE, no PCM `fmt `
/// chunk, no `data` chunk).
pub(crate) fn wav_seconds(data: &[u8]) -> Option<f64> {
    if data.len() < 12 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return None;
    }
    let mut pos = 12;
    let mut fmt: Option<(u16, u32, u16)> = None; // (format, rate, frame size)
    let mut data_len: Option<u32> = None;
    while pos + 8 <= data.len() {
        let id = &data[pos..pos + 4];
        let size = u32_at(data, pos + 4)? as usize;
        let body = pos + 8;
        if id == b"fmt " {
            let format = u16_at(data, body)?;
            let channels = u16_at(data, body + 2)?;
            let rate = u32_at(data, body + 4)?;
            let bits = u16_at(data, body + 14)?;
            // wave.py: sampwidth = (bits + 7) // 8; framesize = nchannels * sampwidth
            let sampwidth = (bits as u32).div_ceil(8);
            let frame = channels as u32 * sampwidth;
            // wave.py accepts WAVE_FORMAT_PCM and WAVE_FORMAT_EXTENSIBLE only.
            if format != 1 && format != 0xFFFE {
                return None;
            }
            fmt = Some((format, rate, frame as u16));
        } else if id == b"data" {
            data_len = Some(size as u32);
            break; // wave.py stops reading chunks at the data chunk
        }
        pos = body + size + (size & 1); // chunks are word-aligned
    }
    let (_format, rate, frame) = fmt?;
    let data_len = data_len?;
    if frame == 0 {
        return None;
    }
    let frames = data_len / frame as u32;
    Some(if rate > 0 {
        frames as f64 / rate as f64
    } else {
        0.0
    })
}

/// Playing time of an Ogg Vorbis stream, from its own page headers.
///
/// The last page's granule position IS the final sample number, and the
/// sample rate sits in the identification header on the first page, so the
/// whole answer is two reads and a division -- no decoding, no backend, and
/// the same number on a machine with no audio device at all.
pub(crate) fn ogg_seconds(data: &[u8]) -> f64 {
    let Some(first) = find(data, b"OggS", 0) else {
        return 0.0;
    };
    if data.len() < first + 28 {
        return 0.0;
    }
    let packet = first + 27 + data[first + 26] as usize; // page header, then its segment table
    if data.get(packet..packet + 7) != Some(b"\x01vorbis".as_slice()) {
        return 0.0;
    }
    let Some(rate) = u32_at(data, packet + 12) else {
        return 0.0;
    };
    let Some(last) = rfind(data, b"OggS") else {
        return 0.0;
    };
    if rate == 0 {
        return 0.0;
    }
    let Some(granule) = i64_at(data, last + 6) else {
        return 0.0;
    };
    if granule > 0 {
        granule as f64 / rate as f64
    } else {
        0.0
    }
}

fn find(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if haystack.len() < from + needle.len() {
        return None;
    }
    haystack[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|i| i + from)
}

fn rfind(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).rposition(|w| w == needle)
}

/// How long the clip behind `key` sounds for, in seconds.
///
/// Zero when the key resolves to nothing, or to a container this cannot
/// measure. Cached, because callers ask about the same handful of keys
/// repeatedly and the answer cannot change while the game is running.
///
/// A one-shot handed to `AudioEngine::play` comes back with no handle, so a
/// caller that needs to know when it has finished -- the Learn game sounds
/// demo, which must not lay a second copy over the first -- has this and
/// nothing else to go on.
pub fn asset_length_s(key: &str) -> f64 {
    if let Some(cached) = LENGTHS.lock().unwrap_or_else(|e| e.into_inner()).get(key) {
        return *cached;
    }
    let seconds = match super::hearken_clips::FfClips::sfx(key) {
        None => 0.0,
        Some((data, ext)) => {
            if ext == "ogg" {
                ogg_seconds(&data)
            } else {
                match wav_seconds(&data) {
                    Some(seconds) => seconds,
                    None => {
                        // An unreadable header is "unknown", never a crash.
                        log::warn!("Could not measure the length of {key}");
                        0.0
                    }
                }
            }
        }
    };
    LENGTHS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, seconds);
    seconds
}

/// Fail if the canonical UI sound is unreadable (packed or loose).
///
/// Used by the --smoke build check to prove frozen builds can read the
/// shipped sound pack.
pub fn verify_sound_assets() -> Result<(), AudioError> {
    if asset_bytes("ui/menu_select", SFX_EXTENSIONS).is_none() {
        return Err(AudioError::new(SOUND_ASSETS_MISSING));
    }
    Ok(())
}

/// The message [`verify_sound_assets`] fails with, named so the smoke test's
/// skip-on-an-LFS-less-checkout guard matches the same string this returns
/// rather than a copy that can drift out of step with it.
pub const SOUND_ASSETS_MISSING: &str = "Sound assets are missing or unreadable: ui/menu_select";

#[cfg(test)]
pub(super) const ALERT_ACTION_KEYS: &[&str] = &[
    "events/hazard_warning",
    "events/hazard_clear",
    "events/traffic_slowing",
    "events/turn_ahead",
    "events/turn_left",
    "events/turn_right",
    "events/inspection_warning",
    "events/weigh_station_warning",
    "events/scale_green",
    "events/scale_red",
    "events/ramp_light_green",
    "events/ramp_light_red",
    "events/construction_zone",
    "events/spike_strip",
    "driver/yawn",
    "events/police_siren",
    "cab/fog_cue",
    "cab/frost_cue",
    "cab/glass_clear",
    "vehicle/collision",
    "vehicle/brake_squeal",
    "vehicle/lane_centered",
    "vehicle/overspeed_chime",
    "vehicle/liquid_wash",
    "vehicle/liquid_hit",
    "vehicle/liquid_hit_lateral",
];

#[cfg(test)]
pub(super) const MANEUVER_ACTION_KEYS: &[&str] = &[
    "vehicle/reverse",
    "vehicle/brake_hiss_bed",
    "cab/splitter_click",
];

#[cfg(test)]
mod tests {
    use super::*;

    /// A 16-bit PCM WAV header over `frames` frames of silence.
    fn wav(rate: u32, channels: u16, frames: u32) -> Vec<u8> {
        let block = channels * 2;
        let data_len = frames * block as u32;
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * block as u32).to_le_bytes());
        out.extend_from_slice(&block.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        out.resize(out.len() + data_len as usize, 0);
        out
    }

    #[test]
    fn wav_seconds_reads_frames_over_rate() {
        assert_eq!(wav_seconds(&wav(44100, 2, 44100)), Some(1.0));
        assert_eq!(wav_seconds(&wav(22050, 1, 11025)), Some(0.5));
        assert_eq!(wav_seconds(b"not a wav at all"), None);
        assert_eq!(wav_seconds(&wav(44100, 2, 0)), Some(0.0));
    }

    #[test]
    fn ogg_seconds_reads_the_last_granule_over_the_id_header_rate() {
        // A minimal two-page shape: an identification header page with a
        // one-segment table, then a final page carrying the granule.
        let mut ogg = Vec::new();
        ogg.extend_from_slice(b"OggS");
        ogg.extend_from_slice(&[0u8; 22]); // version .. page sequence/crc
        ogg.push(1); // one segment
        ogg.push(30); // its length
        ogg.extend_from_slice(b"\x01vorbis");
        ogg.extend_from_slice(&[0u8; 5]); // vorbis version (4) + channels (1)
        ogg.extend_from_slice(&48000u32.to_le_bytes());
        ogg.resize(ogg.len() + 14, 0); // rest of the id header
        ogg.extend_from_slice(b"OggS");
        ogg.extend_from_slice(&[0u8; 2]);
        ogg.extend_from_slice(&96000i64.to_le_bytes());
        ogg.extend_from_slice(&[0u8; 14]);
        assert!((ogg_seconds(&ogg) - 2.0).abs() < 1e-12);
        assert_eq!(ogg_seconds(b"OggS"), 0.0);
        assert_eq!(ogg_seconds(b"nothing"), 0.0);
    }

    #[test]
    fn a_music_registration_leaves_an_engine_band_cache_entry_alone() {
        let engine = "engine/test_cache_band_1200";
        let mut cache = VersionedCache::new();
        cache.insert(engine, 7u32);
        ff_core::assets_pack::register_generated_sound(
            "music/test_cache_piece",
            wav(22050, 2, 10),
            "wav",
        );
        ff_core::assets_pack::unregister_generated_sound("music/test_cache_piece");
        assert_eq!(cache.get(engine), Some(&7), "an unrelated key cleared it");
        // Registering the entry's own key does invalidate it.
        ff_core::assets_pack::register_generated_sound(engine, wav(22050, 2, 10), "wav");
        assert_eq!(cache.get(engine), None);
        ff_core::assets_pack::unregister_generated_sound(engine);
    }

    #[test]
    fn installed_wiper_recording_counts_as_a_full_cycle_with_no_legacy_file() {
        let temp = tempfile::tempdir().unwrap();
        let roots = [temp.path().to_path_buf()];
        std::fs::create_dir(temp.path().join("cab")).unwrap();
        let logical = "cab/wiper_swipe_low_a";
        assert!(!has_shipped_asset_in(None, &roots, logical, SFX_EXTENSIONS));
        std::fs::write(temp.path().join("cab/blade_wet_low_a.ogg"), b"recording").unwrap();
        assert!(has_shipped_asset_in(None, &roots, logical, SFX_EXTENSIONS));
        assert!(!has_shipped_asset_in(
            None,
            &roots,
            "cab/wiper_swipe_low_b",
            SFX_EXTENSIONS
        ));
    }

    #[test]
    fn action_recording_precedes_the_legacy_key_when_installed() {
        let temp = tempfile::tempdir().unwrap();
        let roots = [temp.path().to_path_buf()];
        let logical = "vehicle/air_dryer_purge";
        std::fs::create_dir(temp.path().join("vehicle")).unwrap();
        std::fs::write(temp.path().join("vehicle/air_dryer_purge.wav"), b"legacy").unwrap();
        let load = |key| playback_bytes_from(None, &roots, key, SFX_EXTENSIONS);
        assert_eq!(load(logical).unwrap().0.as_ref(), b"legacy");

        std::fs::create_dir(temp.path().join("action")).unwrap();
        std::fs::write(
            temp.path().join("action/air_dryer_purge_cab.ogg"),
            b"recorded",
        )
        .unwrap();
        assert_eq!(load(logical).unwrap().0.as_ref(), b"recorded");
        assert_eq!(
            load("vehicle/air_dryer_purge_cab").unwrap().0.as_ref(),
            b"recorded"
        );
        assert!(has_shipped_asset_in(
            None,
            &roots,
            "vehicle/air_dryer_purge_cab",
            SFX_EXTENSIONS
        ));
    }

    #[test]
    fn learn_and_assist_recordings_keep_logical_keys_and_fallbacks() {
        let temp = tempfile::tempdir().unwrap();
        let roots = [temp.path().to_path_buf()];
        std::fs::create_dir(temp.path().join("action")).unwrap();
        for (logical, stem) in [
            ("guide/lane_guide_tone", "lane_guide_tone"),
            ("assist/blind_spot_chirp", "blind_spot_chirp"),
            ("assist/keeper_lock", "keeper_lock"),
            ("assist/curve_servo", "curve_servo"),
            ("assist/lane_keep_dropout", "lane_keep_dropout"),
            ("enforcement/signature", "signature"),
        ] {
            // A parallel drive may already have registered the legacy WAV.
            let load = |key: &str| playback_bytes_from(None, &roots, key, SFX_EXTENSIONS);
            assert!(!has_shipped_asset_in(None, &roots, logical, SFX_EXTENSIONS));
            let legacy = temp.path().join(format!("{logical}.wav"));
            std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
            std::fs::write(&legacy, b"legacy").unwrap();
            assert_eq!(load(logical).unwrap().1, "wav", "{logical}");

            std::fs::write(
                temp.path().join(format!("action/{stem}.ogg")),
                logical.as_bytes(),
            )
            .unwrap();
            assert_eq!(
                load(logical).unwrap().0.as_ref(),
                logical.as_bytes(),
                "{logical}"
            );
            assert!(has_shipped_asset_in(None, &roots, logical, SFX_EXTENSIONS));
        }
    }

    #[test]
    fn menu_recordings_keep_the_logical_ui_keys_and_use_legacy_when_missing() {
        let temp = tempfile::tempdir().unwrap();
        let roots = [temp.path().to_path_buf()];
        std::fs::create_dir(temp.path().join("action")).unwrap();
        std::fs::create_dir(temp.path().join("ui")).unwrap();
        std::fs::write(temp.path().join("ui/job_complete.wav"), b"legacy").unwrap();
        let load = |key: &str| playback_bytes_from(None, &roots, key, SFX_EXTENSIONS);
        assert_eq!(load("ui/job_complete").unwrap().0.as_ref(), b"legacy");
        for stem in [
            "menu_move",
            "menu_select",
            "menu_back",
            "menu_open",
            "notify",
            "error",
            "warning",
            "pause",
            "unpause",
            "tick",
            "level_up",
            "cash",
            "job_complete",
        ] {
            let logical = format!("ui/{stem}");
            let filename = format!("action/ui_{stem}.ogg");
            std::fs::write(temp.path().join(filename), stem.as_bytes()).unwrap();
            assert_eq!(
                load(&logical).unwrap().0.as_ref(),
                stem.as_bytes(),
                "{logical}"
            );
            assert!(has_shipped_asset_in(None, &roots, &logical, SFX_EXTENSIONS));
        }
    }

    #[test]
    fn alert_recordings_keep_the_logical_keys_and_use_legacy_when_missing() {
        let temp = tempfile::tempdir().unwrap();
        let roots = [temp.path().to_path_buf()];
        std::fs::create_dir(temp.path().join("action")).unwrap();
        std::fs::create_dir(temp.path().join("events")).unwrap();
        std::fs::write(temp.path().join("events/inspection_warning.wav"), b"legacy").unwrap();
        let load = |key: &str| playback_bytes_from(None, &roots, key, SFX_EXTENSIONS);
        assert_eq!(
            load("events/inspection_warning").unwrap().0.as_ref(),
            b"legacy"
        );

        let references = ff_core::sound_catalog::catalog_keys();
        for &logical in ALERT_ACTION_KEYS.iter().chain(MANEUVER_ACTION_KEYS) {
            let (_, stem) = logical.split_once('/').unwrap();
            let legacy = temp.path().join(format!("{logical}.wav"));
            std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
            std::fs::write(legacy, b"legacy").unwrap();
            let (raw, _) = asset_bytes_from(None, &roots, logical, SFX_EXTENSIONS).unwrap();
            assert_eq!(load(logical).unwrap().0, raw, "{logical}");
            let filename = format!("action/{stem}.ogg");
            std::fs::write(temp.path().join(filename), logical.as_bytes()).unwrap();
            assert_eq!(
                load(logical).unwrap().0.as_ref(),
                logical.as_bytes(),
                "{logical}"
            );
            assert!(has_shipped_asset_in(None, &roots, logical, SFX_EXTENSIONS));
            if ALERT_ACTION_KEYS.contains(&logical) {
                assert!(
                    references.contains(logical),
                    "missing reference for {logical}"
                );
            } else {
                assert!(ff_core::sound_catalog::is_excluded(logical));
            }
        }
    }

    #[test]
    fn roots_are_under_the_package_directory() {
        let [licensed, committed] = asset_roots();
        assert!(committed.ends_with(Path::new("assets").join("sounds")));
        assert!(licensed.ends_with(Path::new("assets").join("sounds-licensed")));
    }

    #[test]
    fn a_checkout_finds_its_sounds_under_assets() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("the game crate sits two levels under the repo root");
        assert_eq!(package_root(), repo);
        assert_eq!(assets_dir(), repo.join("assets").join("sounds"));
        assert!(assets_dir().join("CREDITS.md").is_file());
    }

    #[test]
    fn an_installed_layout_resolves_beside_its_data_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let package = tmp.path().join("freight_fate");
        std::fs::create_dir_all(package.join("data")).unwrap();
        let root = package_root_for(&package.join("data"));
        assert_eq!(root, package);
    }
}
