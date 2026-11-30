//! The rap station on 93.5: its clips, its running order and its pack.
//!
//! The station's audio is not in `music.pak` and not in the release archive.
//! It is `radio-rap.pak`, an optional download the game keeps in the
//! player's data folder (`<data dir>/packs/radio-rap.pak`), because the
//! install folder can be read-only and the updater replaces it. Every clip's
//! key starts with `rap/`, and `CombinedPack` routes those to the pack slot
//! in `assets_pack::optional`, which can be pointed at the file and cleared
//! while the game runs.
//!
//! What the pack holds is the committed manifest,
//! `assets/radio-rap/tracks.json`, compiled in here. Its `song` clips are
//! the station's playlist and its `id` clips are the station's ID rows, so
//! a new clip is a manifest line and a rebuild of the pack, and a row never
//! exists without the clip behind it. The `explicit` flag is kept in the
//! manifest and read by nothing in the game.
//!
//! The pin (URL, SHA-256, size) lives here rather than in a file beside the
//! game, so the game has it with nothing on disk to edit. `ff-tools` mirrors
//! it for the release build, and a test holds the two copies equal.
//!
//! The download and what the player chose about it are [`install`].

pub mod install;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};

use crate::music::MusicTrack;

/// The station's id in `radio_catalog.json`.
pub const RAP_STATION_ID: &str = "ff-rap-station";
/// The catalog `playlist` that picks [`RAP_TRACKS`].
pub const RAP_PLAYLIST: &str = "rap";
/// The pack file, in [`packs_dir`].
pub const RAP_PACK_NAME: &str = "radio-rap.pak";
/// Every clip's asset key starts with this.
pub const CLIP_KEY_PREFIX: &str = "rap/";
/// The suffix on the key of a second take of a song sung by a woman.
pub const SECOND_TAKE_SUFFIX: &str = "_f";

/// Where the published pack is. Each rebuild is published under a new name
/// (`radio-rap-<first 8 hex of its SHA-256>.pak`), so a build pinned to an
/// older pack keeps finding its own.
pub const PACK_URL: &str = "https://crisp-crystal-9a9y.here.now/radio-rap-1bd8f681.pak";
/// The SHA-256 every download and every installed copy is checked against.
pub const PACK_SHA256: &str = "1bd8f6817180e0a358b86f1adde4ede78d155131ca251b5a0634e069c0db4cfd";
/// The pack's size in bytes. A download stops here, and the progress the
/// settings row reads is a share of it.
pub const PACK_BYTES: u64 = 75_231_092;

/// The committed manifest, compiled in.
const MANIFEST_JSON: &str = include_str!("../../../assets/radio-rap/tracks.json");

/// What a manifest clip is to the station.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClipKind {
    /// A song in the playlist.
    Song,
    /// A station ID, played between songs.
    Id,
}

/// One clip of the pack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManifestClip {
    /// The asset key, `rap/<name>`; the file in the pack is `<key>.opus`.
    pub key: String,
    pub kind: ClipKind,
    pub title: String,
    /// Kept for the record. Nothing in the game reads it.
    #[serde(default)]
    pub explicit: bool,
    #[serde(default)]
    pub voice: String,
    pub seconds: f64,
    pub bytes: u64,
    pub sha256: String,
}

impl ManifestClip {
    /// The file name inside the pack.
    pub fn pack_entry(&self) -> String {
        format!("{}.opus", self.key)
    }
}

/// `assets/radio-rap/tracks.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub pack: String,
    pub station: String,
    pub clips: Vec<ManifestClip>,
}

/// Why a manifest was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestError {
    Json(String),
    /// A key outside `rap/`, or one used twice.
    BadKey(String),
    NoSongs,
}

impl std::fmt::Display for ManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json(err) => write!(f, "the rap manifest is not valid JSON: {err}"),
            Self::BadKey(key) => write!(
                f,
                "the rap manifest key {key:?} is outside {CLIP_KEY_PREFIX} or used twice"
            ),
            Self::NoSongs => write!(f, "the rap manifest lists no songs"),
        }
    }
}

impl std::error::Error for ManifestError {}

/// Read and check a manifest: every key under `rap/`, none twice, at least
/// one song.
pub fn parse_manifest(text: &str) -> Result<Manifest, ManifestError> {
    let manifest: Manifest =
        serde_json::from_str(text).map_err(|e| ManifestError::Json(e.to_string()))?;
    let mut seen = std::collections::HashSet::new();
    for clip in &manifest.clips {
        let name = clip.key.strip_prefix(CLIP_KEY_PREFIX).unwrap_or("");
        if name.is_empty() || name.contains('/') || !seen.insert(clip.key.as_str()) {
            return Err(ManifestError::BadKey(clip.key.clone()));
        }
    }
    if !manifest.clips.iter().any(|c| c.kind == ClipKind::Song) {
        return Err(ManifestError::NoSongs);
    }
    Ok(manifest)
}

/// The shipped manifest.
pub static MANIFEST: Lazy<Manifest> = Lazy::new(|| {
    parse_manifest(MANIFEST_JSON).expect("assets/radio-rap/tracks.json is a valid manifest")
});

fn tracks_of(kind: ClipKind, description: &str) -> Vec<MusicTrack> {
    MANIFEST
        .clips
        .iter()
        .filter(|clip| clip.kind == kind)
        .map(|clip| MusicTrack::new(&clip.key, &clip.title, description, clip.seconds))
        .collect()
}

/// The station's songs, every take.
pub static RAP_TRACKS: Lazy<Vec<MusicTrack>> = Lazy::new(|| tracks_of(ClipKind::Song, "Rap song"));

/// The station's IDs: empty until the pack carries some.
pub static RAP_STATION_IDS: Lazy<Vec<MusicTrack>> =
    Lazy::new(|| tracks_of(ClipKind::Id, "Station ID"));

/// The song a take belongs to: its key without the second-take suffix.
pub fn song_of(key: &str) -> &str {
    key.strip_suffix(SECOND_TAKE_SUFFIX).unwrap_or(key)
}

/// Reorder a shuffled running order so no two takes of one song play back
/// to back, the last song into the first included (the rotation wraps).
///
/// A key that follows a take of its own song trades places with the first
/// key elsewhere that leaves neither spot next to a take of its own song. Keys
/// that need no move keep their places, so the shuffle stays the shuffle.
/// A pool that cannot be separated (one song, all takes) comes back as
/// close as the walk gets it.
pub fn separate_takes(mut order: Vec<String>) -> Vec<String> {
    let n = order.len();
    if n < 3 {
        return order;
    }
    let clashes_at = |order: &[String], k: usize| {
        let song = song_of(&order[k]);
        song == song_of(&order[(k + n - 1) % n]) || song == song_of(&order[(k + 1) % n])
    };
    // A few passes settle any real pool; the bound keeps a hopeless one
    // from spinning.
    for _ in 0..4 {
        let mut moved = false;
        for i in 0..n {
            let next = (i + 1) % n;
            if song_of(&order[i]) != song_of(&order[next]) {
                continue;
            }
            for j in 0..n {
                if j == i || j == next {
                    continue;
                }
                order.swap(next, j);
                if !clashes_at(&order, next) && !clashes_at(&order, j) {
                    moved = true;
                    break;
                }
                order.swap(next, j);
            }
        }
        if !moved {
            break;
        }
    }
    order
}

/// The folder optional packs live in: `<data dir>/packs`.
pub fn packs_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("packs")
}

/// Where the installed pack is.
pub fn installed_pack_path(data_dir: &Path) -> PathBuf {
    packs_dir(data_dir).join(RAP_PACK_NAME)
}

/// The digest recorded beside an installed pack once it was checked, so
/// the next start does not hash 100-odd megabytes again.
pub fn digest_record_path(data_dir: &Path) -> PathBuf {
    packs_dir(data_dir).join(format!("{RAP_PACK_NAME}.sha256"))
}

/// A pack that was meant to be deleted but could not be (Windows keeps an
/// open file), so the next start deletes it.
pub fn pending_delete_path(data_dir: &Path) -> PathBuf {
    packs_dir(data_dir).join(format!("{RAP_PACK_NAME}.delete"))
}

/// The published file name for a pack with this digest.
pub fn published_name(sha256: &str) -> String {
    format!(
        "radio-rap-{}.pak",
        &sha256.to_ascii_lowercase()[..8.min(sha256.len())]
    )
}

/// The pack's size as the player hears it: whole megabytes, at least one.
pub fn pack_megabytes() -> u64 {
    (PACK_BYTES as f64 / 1e6).round().max(1.0) as u64
}
