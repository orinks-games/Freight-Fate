//! The rap station's optional pack on the game side: the startup check, the
//! download, and mounting or deleting the file.
//!
//! The rules are `ff_core::radio_rap::install`: [`RapPack::next`] moves the
//! state and hands back effects, and this module carries them out. The
//! game loop calls [`RapPackService::poll`] each frame, which applies what
//! the workers sent and returns the one line to speak, if any; the loop
//! saves the choice to settings when it changed.
//!
//! - **Where**: `<data dir>/packs/radio-rap.pak`, with its checked digest in
//!   `radio-rap.pak.sha256` beside it. Nothing is written beside the game.
//! - **The download** runs on its own thread: a temporary file in the packs
//!   folder, a SHA-256 taken while the bytes stream in, a stop at the
//!   pinned size, and a rename over the pack only once the digest is the
//!   pin's. A failed, cut-off or wrong download leaves nothing behind and
//!   never touches an installed copy. Progress reaches the loop through a
//!   bounded channel, and a full channel drops a progress report, never a
//!   result.
//! - **The network**: every request checks `net::require_real_network`, and
//!   a URL on a `.invalid` host (where the agent and playtest sandboxes
//!   point it) fails as unreachable without being sent.
//!   `FREIGHT_FATE_RADIO_RAP_URL` names another URL, for a test server; the
//!   pinned digest still decides.
//! - **Shutdown** signals the worker, then waits at most
//!   [`SHUTDOWN_WAIT`]; nothing joins in `Drop`.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use ff_core::assets_pack::{PackSlot, RAP_PACK_SLOT};
use ff_core::radio_rap::install::{
    Choice, DiskCheck, Effect, Event, Failure, Install, Line, RapPack,
};
use ff_core::radio_rap::{
    digest_record_path, installed_pack_path, packs_dir, pending_delete_path, PACK_BYTES,
    PACK_SHA256, PACK_URL,
};
use sha2::{Digest, Sha256};

/// How long quitting waits for a download or a hash in flight.
pub const SHUTDOWN_WAIT: Duration = Duration::from_secs(2);

/// Where the pack is fetched from: the pin, or a test server named in the
/// environment.
pub const URL_ENV: &str = "FREIGHT_FATE_RADIO_RAP_URL";

/// Progress reports the channel holds before it drops one.
const PROGRESS_SLOTS: usize = 8;
/// Bytes between progress reports.
const PROGRESS_STEP: u64 = 512 * 1024;

/// What a worker tells the loop.
#[derive(Debug)]
enum Message {
    Event(Event),
}

/// Stream `url` into `sink` a chunk at a time, stopping when `cancel` is
/// set. The real one is [`http_fetch`]; tests pass their own.
pub type Fetch = Arc<
    dyn Fn(&str, &mut dyn FnMut(&[u8]) -> bool, &AtomicBool) -> Result<(), Failure> + Send + Sync,
>;

/// The pin a download is checked against. The game uses the shipped one;
/// tests use a small pack of their own.
#[derive(Debug, Clone)]
pub struct Pin {
    pub url: String,
    pub sha256: String,
    pub bytes: u64,
}

impl Pin {
    /// The shipped pin, with the URL from [`URL_ENV`] when it is set.
    pub fn shipped() -> Self {
        Self {
            url: std::env::var(URL_ENV)
                .ok()
                .filter(|u| !u.trim().is_empty())
                .unwrap_or_else(|| PACK_URL.to_string()),
            sha256: PACK_SHA256.to_string(),
            bytes: PACK_BYTES,
        }
    }
}

pub struct RapPackOptions {
    /// The player's data folder; `None` until [`RapPackService::start`]
    /// asks for the real one.
    pub data_dir: Option<PathBuf>,
    pub pin: Pin,
    pub fetch: Fetch,
    /// False runs the hash and the download on the calling thread (tests).
    pub threaded: bool,
    /// The pack slot the audio reads `rap/` from. Tests use their own.
    pub slot: Arc<PackSlot>,
}

impl Default for RapPackOptions {
    fn default() -> Self {
        Self {
            data_dir: None,
            pin: Pin::shipped(),
            fetch: Arc::new(http_fetch),
            threaded: true,
            slot: Arc::clone(&RAP_PACK_SLOT),
        }
    }
}

struct Inner {
    data_dir: Mutex<Option<PathBuf>>,
    pin: Pin,
    fetch: Fetch,
    threaded: bool,
    slot: Arc<PackSlot>,
    state: Mutex<RapPack>,
    /// The choice changed and settings should save it.
    choice_dirty: AtomicBool,
    tx: SyncSender<Message>,
    rx: Mutex<Receiver<Message>>,
    /// Results go through here when the channel is full: never dropped.
    overflow: Mutex<Vec<Event>>,
    /// Lines waiting for the drive to end.
    held: Mutex<Vec<Line>>,
    cancel: Mutex<Arc<AtomicBool>>,
    worker: Mutex<Option<JoinHandle<()>>>,
    stopping: AtomicBool,
}

/// The rap pack's state and its workers. Cheap to clone.
#[derive(Clone)]
pub struct RapPackService {
    inner: Arc<Inner>,
}

impl Default for RapPackService {
    fn default() -> Self {
        Self::new(RapPackOptions::default())
    }
}

impl RapPackService {
    pub fn new(options: RapPackOptions) -> Self {
        let (tx, rx) = sync_channel(PROGRESS_SLOTS);
        Self {
            inner: Arc::new(Inner {
                data_dir: Mutex::new(options.data_dir),
                pin: options.pin,
                fetch: options.fetch,
                threaded: options.threaded,
                slot: options.slot,
                state: Mutex::new(RapPack::default()),
                choice_dirty: AtomicBool::new(false),
                tx,
                rx: Mutex::new(rx),
                overflow: Mutex::new(Vec::new()),
                held: Mutex::new(Vec::new()),
                cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
                worker: Mutex::new(None),
                stopping: AtomicBool::new(false),
            }),
        }
    }

    /// The state now.
    pub fn state(&self) -> RapPack {
        *lock(&self.inner.state)
    }

    /// Whether the station can go on the dial.
    pub fn installed(&self) -> bool {
        self.state().installed()
    }

    /// For the agent server's `status`.
    pub fn status(&self) -> String {
        self.state().status()
    }

    /// The pin's size, for the screens.
    pub fn pack_bytes(&self) -> u64 {
        self.inner.pin.bytes
    }

    /// Read the saved choice, look in the packs folder, and act on what is
    /// there: mount a checked copy, hash one with no record (off the loop),
    /// or start the download when the choice is yes and the copy is missing
    /// or not the pin's. Call once, at launch.
    pub fn start(&self, choice: Choice) {
        let data_dir = self.data_dir();
        *lock(&self.inner.state) = RapPack::with_choice(choice);
        let check = disk_check(&data_dir, &self.inner.pin, &self.inner.slot);
        log::info!("Rap pack at launch: {check:?}, choice {choice:?}");
        self.apply(Event::Startup(check));
    }

    /// The update offer was answered.
    pub fn offer_answered(&self, yes: bool) {
        self.apply(Event::OfferAnswered(yes));
    }

    /// The Settings row: add the pack (start its download).
    pub fn add(&self) {
        self.apply(Event::Add);
    }

    /// The Settings row: remove the pack, or stop its download.
    pub fn remove(&self) {
        self.apply(Event::Remove);
    }

    /// Apply what the workers sent, and return the lines to speak now. A
    /// line that arrives while `speak_now` is false (a drive is on) is held
    /// and returned by the first poll after it.
    pub fn poll_lines(&self, speak_now: bool) -> Vec<Line> {
        let lines = self.poll();
        let mut held = lock(&self.inner.held);
        held.extend(lines);
        if speak_now {
            std::mem::take(&mut *held)
        } else {
            Vec::new()
        }
    }

    /// Apply what the workers sent. Returns the lines to speak.
    pub fn poll(&self) -> Vec<Line> {
        let mut events: Vec<Event> = std::mem::take(&mut *lock(&self.inner.overflow));
        {
            let rx = lock(&self.inner.rx);
            while let Ok(Message::Event(event)) = rx.try_recv() {
                events.push(event);
            }
        }
        events
            .into_iter()
            .flat_map(|event| self.apply(event))
            .collect()
    }

    /// The choice, once, after it changed: the loop saves it to settings.
    pub fn take_choice_change(&self) -> Option<Choice> {
        self.inner
            .choice_dirty
            .swap(false, Ordering::SeqCst)
            .then(|| self.state().choice)
    }

    /// Stop: cancel a download or hash in flight and wait for it at most
    /// [`SHUTDOWN_WAIT`]. Idempotent.
    pub fn shutdown(&self) {
        self.inner.stopping.store(true, Ordering::SeqCst);
        lock(&self.inner.cancel).store(true, Ordering::SeqCst);
        let handle = lock(&self.inner.worker).take();
        if let Some(handle) = handle {
            crate::online_presence::join_with_timeout(handle, SHUTDOWN_WAIT);
        }
    }

    /// Stage the pack for the agent server and tests, with no network:
    /// `Some(file)` copies `file` in as the installed pack and runs the
    /// startup check on it; `None` takes the pack away.
    pub fn stage(&self, file: Option<&Path>) -> std::io::Result<()> {
        let data_dir = self.data_dir();
        match file {
            Some(file) => {
                self.inner.slot.clear();
                std::fs::create_dir_all(packs_dir(&data_dir))?;
                std::fs::copy(file, installed_pack_path(&data_dir))?;
                let _ = std::fs::remove_file(digest_record_path(&data_dir));
                let choice = self.state().choice;
                self.start(if choice == Choice::No {
                    Choice::Undecided
                } else {
                    choice
                });
            }
            None => {
                self.remove();
                *lock(&self.inner.state) = RapPack::with_choice(Choice::Undecided);
                self.inner.choice_dirty.store(true, Ordering::SeqCst);
            }
        }
        Ok(())
    }

    fn data_dir(&self) -> PathBuf {
        lock(&self.inner.data_dir)
            .get_or_insert_with(ff_core::settings::paths::data_dir)
            .clone()
    }

    /// Move the state and carry out the effects. Returns lines to speak.
    fn apply(&self, event: Event) -> Vec<Line> {
        let effects = {
            let mut state = lock(&self.inner.state);
            let (next, effects) = state.next(event, self.inner.pin.bytes);
            if next != *state {
                log::info!("Rap pack: {} -> {}", state.status(), next.status());
            }
            *state = next;
            effects
        };
        let mut lines = Vec::new();
        for effect in effects {
            match effect {
                Effect::SaveChoice => self.inner.choice_dirty.store(true, Ordering::SeqCst),
                Effect::Hash => self.spawn(Job::Hash),
                Effect::Download => self.spawn(Job::Download),
                Effect::Cancel => {
                    lock(&self.inner.cancel).store(true, Ordering::SeqCst);
                }
                Effect::Mount => self
                    .inner
                    .slot
                    .point(&installed_pack_path(&self.data_dir())),
                Effect::Unmount => self.inner.slot.clear(),
                Effect::Delete => delete_pack(&self.data_dir(), &self.inner.slot),
                Effect::RecordDigest => {
                    let data_dir = self.data_dir();
                    if let Err(err) =
                        std::fs::write(digest_record_path(&data_dir), &self.inner.pin.sha256)
                    {
                        log::warn!("Could not record the rap pack's digest: {err}");
                    }
                }
                Effect::Announce(line) => lines.push(line),
            }
        }
        lines
    }

    fn spawn(&self, job: Job) {
        if self.inner.stopping.load(Ordering::SeqCst) {
            return;
        }
        // A new job gets a new cancel flag; an old worker still winding
        // down keeps its own, already set.
        let cancel = Arc::new(AtomicBool::new(false));
        *lock(&self.inner.cancel) = Arc::clone(&cancel);
        let ctx = WorkerCtx {
            data_dir: self.data_dir(),
            pin: self.inner.pin.clone(),
            fetch: Arc::clone(&self.inner.fetch),
            tx: self.inner.tx.clone(),
            inner: Arc::clone(&self.inner),
            cancel,
        };
        if !self.inner.threaded {
            ctx.run(job);
            return;
        }
        let spawned = thread::Builder::new()
            .name("rap-pack".into())
            .spawn(move || ctx.run(job));
        match spawned {
            Ok(handle) => {
                // A previous worker is cancelled or finished by now: its
                // handle is let go without a join.
                *lock(&self.inner.worker) = Some(handle);
            }
            Err(err) => {
                log::warn!("Rap pack worker failed to start: {err}");
                self.apply(Event::Failed(Failure::Disk));
            }
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, Clone, Copy)]
enum Job {
    Hash,
    Download,
}

struct WorkerCtx {
    data_dir: PathBuf,
    pin: Pin,
    fetch: Fetch,
    tx: SyncSender<Message>,
    inner: Arc<Inner>,
    cancel: Arc<AtomicBool>,
}

impl WorkerCtx {
    fn run(&self, job: Job) {
        let result = match job {
            Job::Hash => Some(Event::Hashed(
                file_sha256(&installed_pack_path(&self.data_dir)).as_deref()
                    == Some(self.pin.sha256.as_str()),
            )),
            Job::Download => self.download(),
        };
        if let Some(event) = result {
            if !self.cancel.load(Ordering::SeqCst) {
                self.send(event);
            }
        }
    }

    /// A result never drops: a full channel puts it in the overflow list.
    fn send(&self, event: Event) {
        if let Err(TrySendError::Full(Message::Event(event))) =
            self.tx.try_send(Message::Event(event))
        {
            lock(&self.inner.overflow).push(event);
        }
    }

    fn progress(&self, done: u64) {
        // Progress may drop when the loop is behind; the next one carries on.
        let _ = self.tx.try_send(Message::Event(Event::Progress {
            done,
            total: self.pin.bytes,
        }));
    }

    /// One download. `None` when cancelled.
    fn download(&self) -> Option<Event> {
        let dir = packs_dir(&self.data_dir);
        if let Err(err) = std::fs::create_dir_all(&dir) {
            log::warn!("Rap pack: cannot make {}: {err}", dir.display());
            return Some(Event::Failed(Failure::Disk));
        }
        let mut temp = match tempfile::Builder::new()
            .prefix("radio-rap.pak.")
            .suffix(".download")
            .tempfile_in(&dir)
        {
            Ok(temp) => temp,
            Err(err) => {
                log::warn!("Rap pack: cannot write in {}: {err}", dir.display());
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
        log::info!("Rap pack download from {}", self.pin.url);
        let fetched = (self.fetch)(&self.pin.url, &mut sink, &self.cancel);
        if self.cancel.load(Ordering::SeqCst) {
            log::info!("Rap pack download cancelled at {done} bytes");
            return None; // the temporary file goes with `temp`
        }
        if disk_error {
            return Some(Event::Failed(Failure::Disk));
        }
        if overrun {
            log::warn!("Rap pack download ran past the pinned {limit} bytes");
            return Some(Event::Failed(Failure::Digest));
        }
        if let Err(why) = fetched {
            log::warn!("Rap pack download failed at {done} bytes: {why:?}");
            return Some(Event::Failed(why));
        }
        let digest = hex::encode(hasher.finalize());
        if done != limit || digest != self.pin.sha256 {
            log::warn!("Rap pack download is not the pinned pack: {done} bytes, SHA-256 {digest}");
            return Some(Event::Failed(Failure::Digest));
        }
        if temp.as_file().sync_all().is_err() {
            return Some(Event::Failed(Failure::Disk));
        }
        let target = installed_pack_path(&self.data_dir);
        self.inner.slot.clear();
        if let Err(err) = temp.persist(&target) {
            log::warn!("Rap pack: cannot put the download in place: {}", err.error);
            return Some(Event::Failed(Failure::Disk));
        }
        let _ = std::fs::write(digest_record_path(&self.data_dir), &self.pin.sha256);
        let _ = std::fs::remove_file(pending_delete_path(&self.data_dir));
        log::info!("Rap pack installed: {done} bytes, SHA-256 {digest}");
        Some(Event::Verified)
    }
}

/// What the packs folder holds, without reading the pack itself unless
/// there is no record. A pack left from a failed delete goes first.
fn disk_check(data_dir: &Path, pin: &Pin, slot: &PackSlot) -> DiskCheck {
    if pending_delete_path(data_dir).exists() {
        delete_pack(data_dir, slot);
    }
    let path = installed_pack_path(data_dir);
    let Ok(meta) = std::fs::metadata(&path) else {
        return DiskCheck::Missing;
    };
    if meta.len() != pin.bytes {
        return DiskCheck::Stale;
    }
    match std::fs::read_to_string(digest_record_path(data_dir)) {
        Ok(record) if record.trim() == pin.sha256 => DiskCheck::Valid,
        Ok(_) => DiskCheck::Stale,
        Err(_) => DiskCheck::Unrecorded,
    }
}

/// Delete the pack and its record. The slot is cleared first so the file
/// is closed; if the delete still fails, a marker makes the next start
/// try again.
fn delete_pack(data_dir: &Path, slot: &PackSlot) {
    slot.clear();
    let _ = std::fs::remove_file(digest_record_path(data_dir));
    let path = installed_pack_path(data_dir);
    match std::fs::remove_file(&path) {
        Ok(()) => {
            let _ = std::fs::remove_file(pending_delete_path(data_dir));
            log::info!("Rap pack deleted");
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let _ = std::fs::remove_file(pending_delete_path(data_dir));
        }
        Err(err) => {
            log::warn!("Rap pack could not be deleted now ({err}); the next start deletes it");
            let _ = std::fs::write(pending_delete_path(data_dir), b"");
        }
    }
}

fn file_sha256(path: &Path) -> Option<String> {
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
        log::info!("Rap pack: {url} is an offline address; nothing sent");
        return Err(Failure::Network);
    }
    crate::net::require_real_network("GET", url);
    let response = crate::net::download_agent()
        .get(url)
        .header("User-Agent", "Freight-Fate")
        .call()
        .map_err(|err| {
            log::warn!("Rap pack request failed: {err}");
            Failure::Network
        })?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        log::warn!("Rap pack request answered HTTP {status}");
        return Err(Failure::Network);
    }
    let mut reader = response.into_body().into_reader();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Ok(());
        }
        let n = reader.read(&mut buf).map_err(|err| {
            log::warn!("Rap pack connection dropped: {err}");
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

/// The station's name, from the catalog row.
pub fn station_name() -> String {
    ff_core::radio::default_radio_catalog()
        .iter()
        .find(|s| s.id == ff_core::radio_rap::RAP_STATION_ID)
        .map(|s| s.name.clone())
        .unwrap_or_else(|| "The rap station".to_string())
}

/// The station's format from the catalog row, capitalized: "Hip-hop, rap
/// and R&B".
pub fn station_format() -> String {
    let format = ff_core::radio::default_radio_catalog()
        .iter()
        .find(|s| s.id == ff_core::radio_rap::RAP_STATION_ID)
        .map(|s| s.format.clone())
        .unwrap_or_default();
    let mut chars = format.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// What [`Line`] says.
pub fn line_text(line: Line) -> String {
    match line {
        Line::Installed => format!("{} downloaded.", station_name()),
        Line::Failed => format!(
            "{} could not download. Try again from Settings, Audio.",
            station_name()
        ),
    }
}

/// The settings row's state word.
pub fn row_state(pack: &RapPack) -> String {
    match pack.install {
        Install::Installed => "installed".to_string(),
        Install::Downloading { .. } => {
            format!("downloading, {} percent", pack.percent().unwrap_or(0))
        }
        Install::Checking => "checking".to_string(),
        Install::Failed(_) => "download failed".to_string(),
        Install::NotInstalled => "not installed".to_string(),
    }
}

#[cfg(test)]
mod tests;
