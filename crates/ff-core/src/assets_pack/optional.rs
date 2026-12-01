//! A pack the player can add or remove while the game runs.
//!
//! Channel 3000's [`LazyPack`](super::LazyPack) settles once: a file missing
//! at the first lookup stays missing until the game restarts. The rap
//! station's pack is a download that can arrive mid-session and can be
//! removed from Settings, so it gets a slot instead: [`PackSlot::point`]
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

/// One optional pack, routed by its key prefix.
pub struct PackSlot {
    prefix: &'static str,
    state: Mutex<SlotState>,
    opens: AtomicUsize,
}

impl PackSlot {
    pub fn new(prefix: &'static str) -> Self {
        Self {
            prefix,
            state: Mutex::new(SlotState::Empty),
            opens: AtomicUsize::new(0),
        }
    }

    /// The key prefix this slot answers for, such as `rap/`.
    pub fn prefix(&self) -> &'static str {
        self.prefix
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

/// The rap station's slot, which every default pack view routes `rap/` to.
pub static RAP_PACK_SLOT: Lazy<Arc<PackSlot>> =
    Lazy::new(|| Arc::new(PackSlot::new(crate::radio_rap::CLIP_KEY_PREFIX)));

/// One pack the game reads beside `sounds.pak`: its file name, the key
/// prefix it serves, its pin, and whether the player may go without it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackSpec {
    /// The file name, in the packs folder for an optional pack.
    pub name: &'static str,
    /// Every key the pack serves starts with this, and no other pack's do.
    pub prefix: &'static str,
    /// Where the published copy is.
    pub url: &'static str,
    /// The SHA-256 every download and installed copy is checked against.
    pub sha256: &'static str,
    /// Its size in bytes: a download stops here.
    pub bytes: u64,
    /// Downloaded on the player's word into their data folder, never shipped
    /// in a release archive.
    pub optional: bool,
}

/// The optional packs. A new one is a row here, a [`PackSlot`] routed by its
/// prefix, and a manifest; today there is The Sticky's.
pub const OPTIONAL_PACKS: &[PackSpec] = &[crate::radio_rap::PACK];

#[cfg(test)]
mod tests {
    #[test]
    fn optional_packs_have_their_own_names_and_prefixes() {
        use super::OPTIONAL_PACKS;
        for (i, a) in OPTIONAL_PACKS.iter().enumerate() {
            assert!(a.optional);
            assert!(a.prefix.ends_with('/'), "{}", a.prefix);
            assert!(!["music/", "c3k/"].contains(&a.prefix), "{}", a.prefix);
            for b in &OPTIONAL_PACKS[i + 1..] {
                assert_ne!(a.name, b.name);
                assert!(!a.prefix.starts_with(b.prefix) && !b.prefix.starts_with(a.prefix));
            }
        }
        assert!(super::RAP_PACK_SLOT.routes(&format!("{}x.opus", OPTIONAL_PACKS[0].prefix)));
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
}
