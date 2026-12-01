//! A pack the player can add or remove while the game runs.
//!
//! Channel 3000's [`LazyPack`](super::LazyPack) settles once: a file missing
//! at the first lookup stays missing until the game restarts. A radio
//! station pack (`crate::radio_packs`) is a download that can arrive
//! mid-session and can be removed from Settings, so each gets a slot instead: [`PackSlot::point`]
//! names the file (it is opened on the next lookup), and [`PackSlot::clear`]
//! drops it. Clearing closes the file once any read in flight finishes,
//! which is what lets Windows delete it.
//!
//! A slot that is empty, or points at a file that will not open, answers
//! "absent" to every name, and the radio moves on to the next song.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use once_cell::sync::Lazy;

use super::StreamedPack;

enum SlotState {
    Empty,
    /// Named, not opened yet.
    Pointed(PathBuf),
    Open(Arc<StreamedPack>),
    /// Named, and it would not open; tried again only after a new point.
    Unreadable,
}

/// One optional pack: a radio station pack, or a test's pack routed by a
/// key prefix.
pub struct PackSlot {
    prefix: &'static str,
    pack: Option<crate::radio_packs::RadioPack>,
    state: Mutex<SlotState>,
    opens: AtomicUsize,
}

impl PackSlot {
    pub fn new(prefix: &'static str) -> Self {
        Self {
            prefix,
            pack: None,
            state: Mutex::new(SlotState::Empty),
            opens: AtomicUsize::new(0),
        }
    }

    /// The slot of a radio station pack. The Sticky's answers for `rap/`;
    /// the others for the `music/` names [`crate::radio_packs::pack_for_key`]
    /// gives them.
    pub fn for_pack(pack: crate::radio_packs::RadioPack) -> Self {
        let prefix = if pack == crate::radio_packs::RadioPack::Rap {
            crate::radio_rap::CLIP_KEY_PREFIX
        } else {
            "music/"
        };
        Self {
            pack: Some(pack),
            ..Self::new(prefix)
        }
    }

    /// The key prefix this slot answers for, such as `rap/`.
    pub fn prefix(&self) -> &'static str {
        self.prefix
    }

    /// The station pack this slot holds, if it is one.
    pub fn radio_pack(&self) -> Option<crate::radio_packs::RadioPack> {
        self.pack
    }

    pub fn routes(&self, name: &str) -> bool {
        name.starts_with(self.prefix)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, SlotState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Name the pack file. Nothing is opened until a clip is asked for; a
    /// pack already open is let go first.
    pub fn point(&self, path: &Path) {
        *self.lock() = SlotState::Pointed(path.to_path_buf());
        log::info!("Optional pack {} set to {}", self.prefix, path.display());
    }

    /// Let the pack go. The file closes as soon as a read in flight ends.
    pub fn clear(&self) {
        let was = std::mem::replace(&mut *self.lock(), SlotState::Empty);
        if !matches!(was, SlotState::Empty) {
            log::info!("Optional pack {} cleared", self.prefix);
        }
    }

    /// Whether a file is named, opened or not.
    pub fn is_pointed(&self) -> bool {
        !matches!(*self.lock(), SlotState::Empty)
    }

    /// Whether the named file is open right now.
    pub fn is_open(&self) -> bool {
        matches!(*self.lock(), SlotState::Open(_))
    }

    /// How many times a file was opened; tests read it.
    pub fn opens(&self) -> usize {
        self.opens.load(Ordering::SeqCst)
    }

    fn pack(&self) -> Option<Arc<StreamedPack>> {
        let mut state = self.lock();
        let path = match &*state {
            SlotState::Empty | SlotState::Unreadable => return None,
            SlotState::Open(pack) => return Some(Arc::clone(pack)),
            SlotState::Pointed(path) => path.clone(),
        };
        self.opens.fetch_add(1, Ordering::SeqCst);
        match StreamedPack::open(&path) {
            Ok(pack) => {
                log::info!(
                    "Optional pack opened: {} ({} entries)",
                    path.display(),
                    pack.len()
                );
                let pack = Arc::new(pack);
                *state = SlotState::Open(Arc::clone(&pack));
                Some(pack)
            }
            Err(err) => {
                log::warn!("Unreadable optional pack at {} ({err})", path.display());
                *state = SlotState::Unreadable;
                None
            }
        }
    }

    pub fn has(&self, name: &str) -> bool {
        self.pack().is_some_and(|pack| pack.has(name))
    }

    /// Whether the pack holds a clip for `key` under any of the extensions
    /// a clip ships as (`<key>.opus`, `.ogg`...), with `folder` (`music/`,
    /// `rap/` or empty) in front when the key does not carry it.
    pub fn has_key(&self, folder: &str, key: &str) -> bool {
        let Some(pack) = self.pack() else {
            return false;
        };
        let stem = if key.starts_with(folder) {
            key.to_string()
        } else {
            format!("{folder}{key}")
        };
        CLIP_EXTENSIONS
            .iter()
            .any(|ext| pack.has(&format!("{stem}.{ext}")))
    }

    /// One clip's bytes. The read runs outside the slot's lock, so a clear
    /// never waits on the disk.
    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        self.pack().and_then(|pack| pack.read(name))
    }

    /// Every name in the pack, opening it if it is not open.
    pub fn names(&self) -> Vec<String> {
        self.pack().map(|pack| pack.names()).unwrap_or_default()
    }
}

/// The extensions a radio clip ships as, in the order a lookup tries them.
pub const CLIP_EXTENSIONS: [&str; 5] = ["opus", "ogg", "wav", "mp3", "flac"];

/// The rap station's slot, which every default pack view routes `rap/` to.
pub static RAP_PACK_SLOT: Lazy<Arc<PackSlot>> =
    Lazy::new(|| crate::radio_packs::RadioPack::Rap.slot());

#[cfg(test)]
mod tests {
    #[test]
    fn the_rap_slot_routes_rap_names() {
        assert!(super::RAP_PACK_SLOT.routes("rap/x.opus"));
        assert_eq!(
            super::RAP_PACK_SLOT.radio_pack(),
            Some(crate::radio_packs::RadioPack::Rap)
        );
    }

    use super::super::{write_pack, CombinedPack, SoundPack};
    use super::*;

    fn rap_pack(tmp: &Path, name: &str, clip: &[u8]) -> PathBuf {
        let src = tmp.join(format!("{name}_src"));
        std::fs::create_dir_all(src.join("rap")).unwrap();
        std::fs::write(src.join("rap").join("song.opus"), clip).unwrap();
        write_pack(&src, &tmp.join(name), None, None).unwrap()
    }

    #[test]
    fn an_empty_slot_answers_absent_and_opens_nothing() {
        let slot = PackSlot::new("rap/");
        assert!(slot.read("rap/song.opus").is_none());
        assert!(!slot.has("rap/song.opus"));
        assert_eq!(slot.opens(), 0);
    }

    #[test]
    fn a_pack_that_arrives_mid_session_is_heard_and_one_removed_is_let_go() {
        let tmp = tempfile::tempdir().unwrap();
        let path = rap_pack(tmp.path(), "radio-rap.pak", b"first");
        let slot = Arc::new(PackSlot::new("rap/"));
        let combined = CombinedPack::new(None, None).with_optional(Arc::clone(&slot));
        assert!(combined.read("rap/song.opus").is_none());
        slot.point(&path);
        assert!(!slot.is_open(), "pointing opens nothing");
        assert_eq!(combined.read("rap/song.opus").unwrap(), b"first");
        assert!(slot.is_open());
        slot.clear();
        assert!(combined.read("rap/song.opus").is_none());
        // Cleared, the file is closed and can go: Windows refuses an open one.
        std::fs::remove_file(&path).unwrap();
        // A new copy arrives under the same name and is read afresh.
        rap_pack(tmp.path(), "radio-rap.pak", b"second");
        slot.point(&path);
        assert_eq!(combined.read("rap/song.opus").unwrap(), b"second");
        assert_eq!(slot.opens(), 2);
    }

    #[test]
    fn an_unreadable_pack_answers_absent_until_pointed_again() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("radio-rap.pak");
        std::fs::write(&path, b"not a pack").unwrap();
        let slot = PackSlot::new("rap/");
        slot.point(&path);
        assert!(slot.read("rap/song.opus").is_none());
        assert!(slot.read("rap/song.opus").is_none());
        assert_eq!(slot.opens(), 1, "a bad file is tried once");
        rap_pack(tmp.path(), "radio-rap.pak", b"fixed");
        slot.point(&path);
        assert_eq!(slot.read("rap/song.opus").unwrap(), b"fixed");
    }

    #[test]
    fn rap_names_never_reach_the_sounds_pack() {
        let tmp = tempfile::tempdir().unwrap();
        let path = rap_pack(tmp.path(), "sounds.pak", b"stray");
        let combined = CombinedPack::new(Some(Arc::new(SoundPack::open(&path).unwrap())), None)
            .with_optional(Arc::new(PackSlot::new("rap/")));
        assert!(combined.read("rap/song.opus").is_none());
    }

    // -- a station pack cut from music.pak ------------------------------

    const BLUES_SONG: &str = "music/radio_blues_catfish_county.opus";

    fn music_pack(tmp: &Path, name: &str, clip: &[u8]) -> PathBuf {
        let src = tmp.join(format!("{name}_src"));
        std::fs::create_dir_all(src.join("music")).unwrap();
        std::fs::write(src.join(BLUES_SONG), clip).unwrap();
        std::fs::write(src.join("music").join("menu_theme.opus"), b"menu").unwrap();
        write_pack(&src, &tmp.join(name), None, None).unwrap()
    }

    fn blues_downloads(pack: crate::radio_packs::RadioPack) -> bool {
        pack == crate::radio_packs::RadioPack::Blues
    }

    fn nothing_downloads(_: crate::radio_packs::RadioPack) -> bool {
        false
    }

    #[test]
    fn a_download_packs_music_names_go_to_its_slot_and_never_to_music_pak() {
        use crate::radio_packs::RadioPack;
        let tmp = tempfile::tempdir().unwrap();
        let music =
            Arc::new(SoundPack::open(&music_pack(tmp.path(), "music.pak", b"old")).unwrap());
        let blues_file = music_pack(tmp.path(), "radio-blues.pak", b"pack");
        let slot = Arc::new(PackSlot::for_pack(RadioPack::Blues));
        let country = Arc::new(PackSlot::for_pack(RadioPack::Country));
        let combined = CombinedPack::new(None, Some(Arc::clone(&music)))
            .with_optional(Arc::clone(&country))
            .with_optional(Arc::clone(&slot))
            .with_download_rule(blues_downloads);
        // The pack is a download and not installed: absent, not music.pak's.
        assert!(combined.read(BLUES_SONG).is_none());
        assert!(!combined.has(BLUES_SONG));
        slot.point(&blues_file);
        assert_eq!(combined.read(BLUES_SONG).unwrap(), b"pack");
        assert!(slot.has_key("music/", "radio_blues_catfish_county"));
        assert!(!country.is_open(), "another pack's slot is never opened");
        // A clip kept in the game still comes from music.pak.
        assert_eq!(combined.read("music/menu_theme.opus").unwrap(), b"menu");
        // While the pack is part of music.pak, music.pak answers.
        let in_music = CombinedPack::new(None, Some(music))
            .with_optional(Arc::clone(&slot))
            .with_download_rule(nothing_downloads);
        assert_eq!(in_music.read(BLUES_SONG).unwrap(), b"old");
    }

    #[test]
    fn a_download_packs_names_never_reach_the_sounds_pack() {
        let tmp = tempfile::tempdir().unwrap();
        let path = music_pack(tmp.path(), "sounds.pak", b"stray");
        let combined = CombinedPack::new(Some(Arc::new(SoundPack::open(&path).unwrap())), None)
            .with_download_rule(blues_downloads);
        assert!(combined.read(BLUES_SONG).is_none());
    }
}
