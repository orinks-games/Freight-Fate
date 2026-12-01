//! The off-loop work of a station pack: the download, the hash of a copy
//! with no record, and the files around them. Each runs on its own thread
//! (or the caller's, in tests) and reports through the service's bounded
//! channel; a full channel drops a progress report, never a result.

use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError};
use std::sync::Arc;

use ff_core::assets_pack::{PackSlot, StreamedPack};
use ff_core::radio_packs::install::{DiskCheck, Event, Failure};
use ff_core::radio_packs::{
    digest_record_path, installed_path, packs_dir, pending_delete_path, update_path, RadioPack,
};
use sha2::{Digest, Sha256};

use super::{lock, Fetch, Inner, Message, Pin};

/// Bytes between progress reports.
const PROGRESS_STEP: u64 = 512 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Job {
    Hash,
    /// Take in the copy an older build left beside the game (Channel 3000
    /// shipped there until it became a download): moved into the packs
    /// folder when it is the pinned pack, deleted when it is not.
    Adopt(std::path::PathBuf),
    /// A download that goes in place of the pack.
    Download,
    /// A download that waits beside the mounted pack for the swap.
    Update,
}

pub(super) struct WorkerCtx {
    pub pack: RadioPack,
    pub job: u64,
    pub data_dir: std::path::PathBuf,
    pub pin: Pin,
    pub fetch: Fetch,
    pub tx: SyncSender<Message>,
    pub inner: Arc<Inner>,
    pub slot: Arc<PackSlot>,
    pub cancel: Arc<AtomicBool>,
}

impl WorkerCtx {
    pub fn run(&self, job: Job) {
        let result = match job {
            Job::Hash => Some(Event::Hashed(
                file_sha256(&installed_path(&self.data_dir, self.pack)).as_deref()
                    == Some(self.pin.sha256.as_str()),
            )),
            Job::Adopt(old) => Some(Event::Hashed(self.adopt(&old))),
            Job::Download => self.download(false),
            Job::Update => self.download(true),
        };
        if let Some(event) = result {
            if !self.cancel.load(Ordering::SeqCst) {
                self.send(event);
            }
        }
    }

    /// A result never drops: a full channel puts it in the overflow list.
    fn send(&self, event: Event) {
        if let Err(TrySendError::Full(message)) = self.tx.try_send((self.pack, self.job, event)) {
            lock(&self.inner.overflow).push(message);
        }
    }

    fn progress(&self, done: u64) {
        // Progress may drop when the loop is behind; the next one carries on.
        let _ = self.tx.try_send((
            self.pack,
            self.job,
            Event::Progress {
                done,
                total: self.pin.bytes,
            },
        ));
    }

    /// Whether `old` was the pinned pack and is now installed. Either way
    /// it is gone from beside the game afterwards, unless it could not be
    /// removed: a dead 114 MB file helps nobody.
    fn adopt(&self, old: &Path) -> bool {
        let name = self.pack.slug();
        let pinned = std::fs::metadata(old).is_ok_and(|m| m.len() == self.pin.bytes)
            && file_sha256(old).as_deref() == Some(self.pin.sha256.as_str());
        if !pinned {
            log::info!(
                "Station pack {name}: the copy at {} is not the pinned pack; deleting it",
                old.display()
            );
            if let Err(err) = std::fs::remove_file(old) {
                log::warn!(
                    "Station pack {name}: cannot delete {}: {err}",
                    old.display()
                );
            }
            return false;
        }
        let dir = packs_dir(&self.data_dir);
        let target = installed_path(&self.data_dir, self.pack);
        let moved = make_packs_dir(&dir).is_ok()
            && (std::fs::rename(old, &target).is_ok() || copy_then_remove(old, &dir, &target));
        if moved {
            let _ = std::fs::write(
                digest_record_path(&self.data_dir, self.pack),
                &self.pin.sha256,
            );
            log::info!(
                "Station pack {name}: adopted the copy from {} into {}",
                old.display(),
                target.display()
            );
        } else {
            log::warn!(
                "Station pack {name}: could not move {} into {}",
                old.display(),
                dir.display()
            );
        }
        moved
    }

    /// One download. `None` when cancelled. An update's verified file is
    /// left at [`update_path`] for the swap; a new pack's goes in place.
    fn download(&self, update: bool) -> Option<Event> {
        let name = self.pack.slug();
        let dir = packs_dir(&self.data_dir);
        if let Err(err) = make_packs_dir(&dir) {
            log::warn!("Station pack {name}: cannot make {}: {err}", dir.display());
            return Some(Event::Failed(Failure::Disk));
        }
        let mut temp = match tempfile::Builder::new()
            .prefix(&format!("{}.", self.pack.file()))
            .suffix(".download")
            .tempfile_in(&dir)
        {
            Ok(temp) => temp,
            Err(err) => {
                log::warn!(
                    "Station pack {name}: cannot write in {}: {err}",
                    dir.display()
                );
                return Some(Event::Failed(Failure::Disk));
            }
        };
        let mut hasher = Sha256::new();
        let mut done: u64 = 0;
        let mut reported: u64 = 0;
        let mut overrun = false;
        let mut disk_error = false;
        let limit = self.pin.bytes;
        let mut sink = |chunk: &[u8]| -> bool {
            if done + chunk.len() as u64 > limit {
                overrun = true;
                return false;
            }
            if temp.write_all(chunk).is_err() {
                disk_error = true;
                return false;
            }
            hasher.update(chunk);
            done += chunk.len() as u64;
            if done - reported >= PROGRESS_STEP {
                reported = done;
                self.progress(done);
            }
            true
        };
        log::info!("Station pack {name} download from {}", self.pin.url);
        let fetched = (self.fetch)(&self.pin.url, &mut sink, &self.cancel);
        if self.cancel.load(Ordering::SeqCst) {
            log::info!("Station pack {name} download cancelled at {done} bytes");
            return None; // the temporary file goes with `temp`
        }
        if disk_error {
            return Some(Event::Failed(Failure::Disk));
        }
        if overrun {
            log::warn!("Station pack {name} download ran past the pinned {limit} bytes");
            return Some(Event::Failed(Failure::Digest));
        }
        if let Err(why) = fetched {
            log::warn!("Station pack {name} download failed at {done} bytes: {why:?}");
            return Some(Event::Failed(why));
        }
        let digest = hex::encode(hasher.finalize());
        if done != limit || digest != self.pin.sha256 {
            log::warn!(
                "Station pack {name} download is not the pinned pack: {done} bytes, SHA-256 {digest}"
            );
            return Some(Event::Failed(Failure::Digest));
        }
        if temp.as_file().sync_all().is_err() {
            return Some(Event::Failed(Failure::Disk));
        }
        if update {
            // The old copy stays mounted; the loop swaps the files.
            let target = update_path(&self.data_dir, self.pack);
            if let Err(err) = temp.persist(&target) {
                log::warn!("Station pack {name}: cannot keep the update: {}", err.error);
                return Some(Event::Failed(Failure::Disk));
            }
            log::info!("Station pack {name} update ready: {done} bytes, SHA-256 {digest}");
            return Some(Event::Verified);
        }
        let target = installed_path(&self.data_dir, self.pack);
        self.slot.clear();
        if let Err(err) = temp.persist(&target) {
            log::warn!(
                "Station pack {name}: cannot put the download in place: {}",
                err.error
            );
            return Some(Event::Failed(Failure::Disk));
        }
        let _ = std::fs::write(
            digest_record_path(&self.data_dir, self.pack),
            &self.pin.sha256,
        );
        let _ = std::fs::remove_file(pending_delete_path(&self.data_dir, self.pack));
        log::info!("Station pack {name} installed: {done} bytes, SHA-256 {digest}");
        Some(Event::Verified)
    }
}

/// Copy `from` into `dir` under a temporary name, rename it to `to`, then
/// remove `from`: a move across drives, where a rename cannot go.
fn copy_then_remove(from: &Path, dir: &Path, to: &Path) -> bool {
    let Ok(temp) = tempfile::Builder::new().suffix(".adopt").tempfile_in(dir) else {
        return false;
    };
    if std::fs::copy(from, temp.path()).is_err() || temp.persist(to).is_err() {
        return false;
    }
    if let Err(err) = std::fs::remove_file(from) {
        log::warn!(
            "Could not remove {} after copying it: {err}",
            from.display()
        );
    }
    true
}

/// What the packs folder holds for `pack`, without reading the pack itself
/// unless there is no record. A pack left from a failed delete goes first;
/// so does an update left half done.
pub(super) fn disk_check(
    data_dir: &Path,
    pack: RadioPack,
    pin: &Pin,
    slot: &PackSlot,
) -> DiskCheck {
    if pending_delete_path(data_dir, pack).exists() {
        delete_pack(data_dir, pack, slot);
    }
    let _ = std::fs::remove_file(update_path(data_dir, pack));
    let path = installed_path(data_dir, pack);
    let Ok(meta) = std::fs::metadata(&path) else {
        return DiskCheck::Missing;
    };
    if meta.len() == pin.bytes {
        match std::fs::read_to_string(digest_record_path(data_dir, pack)) {
            Ok(record) if record.trim() == pin.sha256 => return DiskCheck::Valid,
            Ok(_) => {}
            Err(_) => return DiskCheck::Unrecorded,
        }
    }
    // Not the pin: an older pack plays on while its update downloads; a
    // copy that will not open is nothing to play.
    if StreamedPack::open(&path).is_ok() {
        DiskCheck::Outdated
    } else {
        DiskCheck::Stale
    }
}

/// Move a verified update over the installed pack (the slot is cleared
/// first, so the file is closed) and record its digest.
pub(super) fn swap_in_update(data_dir: &Path, pack: RadioPack, pin: &Pin) -> bool {
    let from = update_path(data_dir, pack);
    let to = installed_path(data_dir, pack);
    match std::fs::rename(&from, &to) {
        Ok(()) => {
            let _ = std::fs::write(digest_record_path(data_dir, pack), &pin.sha256);
            log::info!("Station pack {} updated in place", pack.slug());
            true
        }
        Err(err) => {
            log::warn!(
                "Station pack {}: the update could not replace the old copy ({err}); the next start tries again",
                pack.slug()
            );
            let _ = std::fs::remove_file(&from);
            false
        }
    }
}

/// Delete the pack and its record. The slot is cleared first so the file
/// is closed; if the delete still fails, a marker makes the next start
/// try again.
pub(super) fn delete_pack(data_dir: &Path, pack: RadioPack, slot: &PackSlot) {
    slot.clear();
    let _ = std::fs::remove_file(digest_record_path(data_dir, pack));
    let _ = std::fs::remove_file(update_path(data_dir, pack));
    let path = installed_path(data_dir, pack);
    match std::fs::remove_file(&path) {
        Ok(()) => {
            let _ = std::fs::remove_file(pending_delete_path(data_dir, pack));
            log::info!("Station pack {} deleted", pack.slug());
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let _ = std::fs::remove_file(pending_delete_path(data_dir, pack));
        }
        Err(err) => {
            log::warn!(
                "Station pack {} could not be deleted now ({err}); the next start deletes it",
                pack.slug()
            );
            let _ = std::fs::write(pending_delete_path(data_dir, pack), b"");
        }
    }
}

pub(super) fn file_sha256(path: &Path) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Some(hex::encode(hasher.finalize()))
}

/// The real fetch: one GET through the download client, streamed.
pub fn http_fetch(
    url: &str,
    sink: &mut dyn FnMut(&[u8]) -> bool,
    cancel: &AtomicBool,
) -> Result<(), Failure> {
    if crate::net::names_reserved_offline_host(url) {
        log::info!("Station pack: {url} is an offline address; nothing sent");
        return Err(Failure::Network);
    }
    crate::net::require_real_network("GET", url);
    // A batch asks one host for pack after pack, and the client reuses the
    // idle connection the last download left. A server that has closed it
    // answers "peer disconnected" before a byte arrives, so the request
    // goes once more on a fresh connection before it counts as a failure.
    let get = || {
        crate::net::download_agent()
            .get(url)
            .header("User-Agent", "Freight-Fate")
            .call()
    };
    let response = get()
        .or_else(|err| match err {
            ureq::Error::Io(_) => {
                log::info!("Station pack request failed ({err}); asking once more");
                get()
            }
            err => Err(err),
        })
        .map_err(|err| {
            log::warn!("Station pack request failed: {err}");
            Failure::Network
        })?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        log::warn!("Station pack request answered HTTP {status}");
        return Err(Failure::Network);
    }
    let mut reader = response.into_body().into_reader();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Ok(());
        }
        let n = reader.read(&mut buf).map_err(|err| {
            log::warn!("Station pack connection dropped: {err}");
            Failure::Network
        })?;
        if n == 0 {
            return Ok(());
        }
        if !sink(&buf[..n]) {
            return Ok(());
        }
    }
}

/// Make the packs folder, kept out of the device's backup where the system
/// would otherwise copy it: the packs are downloads the game can fetch
/// again. Android leaves it out in `data_extraction_rules.xml`.
pub(super) fn make_packs_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(target_os = "ios")]
    exclude_from_backup(dir);
    Ok(())
}

#[cfg(target_os = "ios")]
fn exclude_from_backup(dir: &Path) {
    extern "C" {
        fn ff_exclude_from_backup(path: *const std::ffi::c_char) -> i32;
    }
    let Ok(path) = std::ffi::CString::new(dir.to_string_lossy().as_bytes()) else {
        return;
    };
    // SAFETY: `path` is a NUL-terminated string that outlives the call, and
    // the bridge only reads it.
    let done = unsafe { ff_exclude_from_backup(path.as_ptr()) };
    if done != 1 {
        log::warn!("Could not keep {} out of the backup", dir.display());
    }
}
