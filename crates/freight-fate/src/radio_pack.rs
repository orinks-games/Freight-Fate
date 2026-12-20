//! The radio station packs on the game side: the startup check, the
//! downloads, and mounting, swapping or deleting the files.
//!
//! The rules are `ff_core::radio_packs::install`: [`Packs::next`] moves
//! every pack's state and hands back effects, and this module carries them
//! out. The game loop calls [`RadioPackService::poll_lines`] each frame,
//! which applies what the workers sent and returns the lines to speak; the
//! loop saves changed choices to settings.
//!
//! - **Which packs**: those whose source is a download. A pack still inside
//!   `music.pak` has no worker and counts as installed, unless a scenario
//!   made it absent for a test drive.
//! - **Where**: `<data dir>/packs/<file>`, with its checked digest in
//!   `<file>.sha256` beside it. Nothing is written beside the game. A source
//!   checkout also plays a pack from `assets/<file>` at its pinned size when
//!   the packs folder has none (`cargo tools fetch-radio-packs`), without
//!   changing the player's choice; removing it lets the copy go and deletes
//!   nothing. A packaged build looks only in the packs folder.
//! - **The download** runs on its own thread: a temporary file in the packs
//!   folder, a SHA-256 taken while the bytes stream in, a stop at the
//!   pinned size, and a rename only once the digest is the pin's. A failed,
//!   cut-off or wrong download leaves nothing behind and never touches an
//!   installed copy. An update waits beside the mounted copy until the loop
//!   swaps it in. One download runs at a time.
//! - **The network**: every request checks `net::require_real_network`, and
//!   a URL on a `.invalid` host (where the agent and playtest sandboxes
//!   point them) fails as unreachable without being sent.
//!   `FREIGHT_FATE_RADIO_RAP_URL` names another URL for The Sticky, and
//!   `FREIGHT_FATE_RADIO_PACK_URL_BASE` a folder every pack is fetched from
//!   by its published file name, for a test server; the pinned digest
//!   still decides. In builds with the agent server (never a player's),
//!   `FREIGHT_FATE_RADIO_PACK_PINS` names a JSON file of test pins
//!   (`{"country": {"url", "sha256", "bytes"}}`) that make those packs
//!   downloads, so a list of several can be driven before the cut.
//! - **Shutdown** signals every worker, then waits at most
//!   [`SHUTDOWN_WAIT`] for all of them; nothing joins in `Drop`.

mod text;
mod worker;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use ff_core::assets_pack::PackSlot;
use ff_core::radio_packs::install::{
    Choice, DiskCheck, Effect, Event, Failure, Install, Line, PackState, Packs,
};
use ff_core::radio_packs::{digest_record_path, installed_path, packs_dir, RadioPack, Source};

pub use text::{
    download_all_value, line_text, megabytes_of, row_help, row_state, station_format, station_name,
};
pub use worker::http_fetch;
use worker::{delete_pack, disk_check, swap_in_update, Job, WorkerCtx};

/// How long quitting waits for the downloads and hashes in flight.
pub const SHUTDOWN_WAIT: Duration = Duration::from_secs(2);

/// Where The Sticky's pack is fetched from: the pin, or a test server.
pub const URL_ENV: &str = "FREIGHT_FATE_RADIO_RAP_URL";
/// A folder every pack is fetched from, by its published file name.
pub const URL_BASE_ENV: &str = "FREIGHT_FATE_RADIO_PACK_URL_BASE";
/// A JSON file of test pins that make packs downloads.
pub const PINS_ENV: &str = "FREIGHT_FATE_RADIO_PACK_PINS";

/// Progress reports the channel holds before it drops one.
const PROGRESS_SLOTS: usize = 8;

/// What a worker tells the loop.
/// What a worker tells the loop: its pack, the job it ran (a worker
/// superseded by a newer job is not listened to), and what happened.
type Message = (RadioPack, u64, Event);

/// Stream `url` into `sink` a chunk at a time, stopping when `cancel` is
/// set. The real one is [`http_fetch`]; tests pass their own.
pub type Fetch = Arc<
    dyn Fn(&str, &mut dyn FnMut(&[u8]) -> bool, &AtomicBool) -> Result<(), Failure> + Send + Sync,
>;

/// The pin a download is checked against.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct Pin {
    pub url: String,
    pub sha256: String,
    pub bytes: u64,
}

impl Pin {
    /// The pin for `pack`: the table's, or a test pin from [`PINS_ENV`],
    /// with its URL moved by [`URL_ENV`] or [`URL_BASE_ENV`] when set.
    /// `None` for a pack inside `music.pak`.
    pub fn shipped(pack: RadioPack, test_pins: &HashMap<RadioPack, Pin>) -> Option<Self> {
        let mut pin = match (test_pins.get(&pack), pack.source()) {
            (Some(pin), _) => pin.clone(),
            (None, Source::Download(pin)) => Self {
                url: pin.url.to_string(),
                sha256: pin.sha256.to_string(),
                bytes: pin.bytes,
            },
            (None, Source::InMusicPack) => return None,
        };
        let env = |name: &str| {
            std::env::var(name)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        if let Some(url) = env(URL_ENV).filter(|_| pack == RadioPack::Rap) {
            pin.url = url;
        } else if let Some(base) = env(URL_BASE_ENV) {
            let file = pin
                .url
                .rsplit('/')
                .next()
                .unwrap_or(pack.file())
                .to_string();
            pin.url = format!("{}/{file}", base.trim_end_matches('/'));
        }
        Some(pin)
    }
}

/// Read [`PINS_ENV`]: the test pins, each making its pack a download. Only
/// in builds with the agent server; a player build downloads what the
/// table pins and nothing else.
#[cfg(feature = "agent-server")]
pub fn test_pins_from_env() -> HashMap<RadioPack, Pin> {
    let Some(path) = std::env::var_os(PINS_ENV) else {
        return HashMap::new();
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) => {
            log::warn!("Station pack test pins unreadable: {err}");
            return HashMap::new();
        }
    };
    let pins: HashMap<String, Pin> = match serde_json::from_str(&text) {
        Ok(pins) => pins,
        Err(err) => {
            log::warn!("Station pack test pins are not valid: {err}");
            return HashMap::new();
        }
    };
    pins.into_iter()
        .filter_map(|(slug, pin)| Some((RadioPack::from_slug(&slug)?, pin)))
        .collect()
}

/// A line to speak, and the pack it is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spoken {
    pub pack: RadioPack,
    pub line: Line,
}

pub struct RadioPackOptions {
    /// The player's data folder; `None` until the service first needs it.
    pub data_dir: Option<PathBuf>,
    /// The download packs and their pins, in table order.
    pub pins: Vec<(RadioPack, Pin)>,
    pub fetch: Fetch,
    /// False runs the hash and the download on the calling thread (tests).
    pub threaded: bool,
    /// The slot the audio reads each pack from. Tests use their own.
    pub slots: Vec<(RadioPack, Arc<PackSlot>)>,
    /// A source checkout's `assets/` folder: a pack found there at its
    /// pinned size plays from it when the packs folder has none. `None` in
    /// a packaged build.
    pub checkout_dir: Option<PathBuf>,
    /// Where an older packaged build kept Channel 3000's pack, beside the
    /// game (the in-game updater leaves a file the new build no longer
    /// lists). At launch, a copy there with no pack in the packs folder is
    /// adopted when it is the pinned pack and deleted when it is not.
    /// `None` in a source checkout, whose `assets/channel3000.pak` is the
    /// developer's own.
    pub beside_game: Option<PathBuf>,
}

impl Default for RadioPackOptions {
    fn default() -> Self {
        #[cfg(feature = "agent-server")]
        let test_pins = {
            let pins = test_pins_from_env();
            for pack in pins.keys() {
                ff_core::radio_packs::set_source_override(*pack, Some(true));
            }
            pins
        };
        #[cfg(not(feature = "agent-server"))]
        let test_pins = HashMap::new();
        Self {
            data_dir: None,
            pins: RadioPack::ALL
                .iter()
                .filter_map(|pack| Some((*pack, Pin::shipped(*pack, &test_pins)?)))
                .collect(),
            fetch: Arc::new(http_fetch),
            threaded: true,
            slots: RadioPack::ALL.iter().map(|p| (*p, p.slot())).collect(),
            checkout_dir: ff_core::assets_pack::source_checkout_assets(),
            beside_game: old_channel3000_beside_game(),
        }
    }
}

/// See [`RadioPackOptions::beside_game`].
fn old_channel3000_beside_game() -> Option<PathBuf> {
    if ff_core::assets_pack::source_checkout_assets().is_some()
        || std::env::var("FREIGHT_FATE_IGNORE_SOUND_PACK").as_deref() == Ok("1")
    {
        return None;
    }
    Some(
        ff_core::assets_pack::default_pack_dir().join(ff_core::channel3000::CHANNEL_3000_PACK_NAME),
    )
}

/// One download pack's worker side.
struct Runtime {
    pack: RadioPack,
    pin: Pin,
    slot: Arc<PackSlot>,
    cancel: Mutex<Arc<AtomicBool>>,
    /// The job now running; each spawn takes the next number.
    job: AtomicU64,
    worker: Mutex<Option<JoinHandle<()>>>,
}

pub(crate) struct Inner {
    data_dir: Mutex<Option<PathBuf>>,
    fetch: Fetch,
    threaded: bool,
    runtimes: Vec<Runtime>,
    packs: Mutex<Packs>,
    /// Packs whose choice changed and settings should save.
    choice_dirty: Mutex<HashSet<RadioPack>>,
    /// Packs a scenario made absent although they are inside `music.pak`.
    absent: Mutex<HashSet<RadioPack>>,
    /// See [`RadioPackOptions::checkout_dir`].
    checkout_dir: Option<PathBuf>,
    /// See [`RadioPackOptions::beside_game`].
    beside_game: Option<PathBuf>,
    /// Packs playing from the checkout's copy, by its path.
    from_checkout: Mutex<HashMap<RadioPack, PathBuf>>,
    tx: SyncSender<Message>,
    rx: Mutex<Receiver<Message>>,
    /// Results go through here when the channel is full: never dropped.
    overflow: Mutex<Vec<Message>>,
    /// Lines waiting for the drive to end.
    held: Mutex<Vec<Spoken>>,
    stopping: AtomicBool,
}

/// Every station pack's state and workers. Cheap to clone.
#[derive(Clone)]
pub struct RadioPackService {
    inner: Arc<Inner>,
}

impl Default for RadioPackService {
    fn default() -> Self {
        Self::new(RadioPackOptions::default())
    }
}

impl RadioPackService {
    pub fn new(options: RadioPackOptions) -> Self {
        let (tx, rx) = sync_channel(PROGRESS_SLOTS);
        let slot_of = |pack: RadioPack| {
            options
                .slots
                .iter()
                .find(|(p, _)| *p == pack)
                .map(|(_, slot)| Arc::clone(slot))
                .unwrap_or_else(|| pack.slot())
        };
        let runtimes = options
            .pins
            .into_iter()
            .map(|(pack, pin)| Runtime {
                pack,
                pin,
                slot: slot_of(pack),
                cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
                job: AtomicU64::new(0),
                worker: Mutex::new(None),
            })
            .collect();
        Self {
            inner: Arc::new(Inner {
                data_dir: Mutex::new(options.data_dir),
                fetch: options.fetch,
                threaded: options.threaded,
                runtimes,
                packs: Mutex::new(Packs::default()),
                choice_dirty: Mutex::new(HashSet::new()),
                absent: Mutex::new(HashSet::new()),
                checkout_dir: options.checkout_dir,
                beside_game: options.beside_game,
                from_checkout: Mutex::new(HashMap::new()),
                tx,
                rx: Mutex::new(rx),
                overflow: Mutex::new(Vec::new()),
                held: Mutex::new(Vec::new()),
                stopping: AtomicBool::new(false),
            }),
        }
    }

    fn runtime(&self, pack: RadioPack) -> Option<&Runtime> {
        self.inner.runtimes.iter().find(|r| r.pack == pack)
    }

    /// The packs the player adds or removes, in table order: the rows of
    /// Settings, Audio, Radio stations.
    pub fn download_packs(&self) -> Vec<RadioPack> {
        self.inner.runtimes.iter().map(|r| r.pack).collect()
    }

    /// Whether `pack` is a download (it has a row in the list).
    pub fn is_download(&self, pack: RadioPack) -> bool {
        self.runtime(pack).is_some()
    }

    /// One pack's state now.
    pub fn state(&self, pack: RadioPack) -> PackState {
        lock(&self.inner.packs).get(pack)
    }

    /// Whether `pack`'s stations can go on the dial: a download that is
    /// installed, or a pack inside `music.pak`, unless a scenario made it
    /// absent.
    pub fn installed(&self, pack: RadioPack) -> bool {
        if lock(&self.inner.absent).contains(&pack) {
            return false;
        }
        match self.runtime(pack) {
            Some(_) => self.state(pack).installed(),
            None => true,
        }
    }

    /// For the agent server's `status`: every pack, `slug: choice=..
    /// install=..`. A pack inside `music.pak` reads `in music pack`, or
    /// `absent` when a scenario took it away.
    pub fn status(&self) -> String {
        let packs = lock(&self.inner.packs).clone();
        let absent = lock(&self.inner.absent).clone();
        RadioPack::ALL
            .iter()
            .map(|pack| {
                let state = if absent.contains(pack) {
                    "absent".to_string()
                } else if self.is_download(*pack) {
                    packs.get(*pack).status()
                } else {
                    "in music pack".to_string()
                };
                format!("{}: {state}", pack.slug())
            })
            .collect::<Vec<_>>()
            .join("; ")
    }

    /// A pack's pinned size, for the screens; 0 for one with no download.
    pub fn pack_bytes(&self, pack: RadioPack) -> u64 {
        self.runtime(pack).map_or(0, |r| r.pin.bytes)
    }

    /// Read the saved choices, look in the packs folder, and act on what is
    /// there: mount a checked copy, hash one with no record (off the loop),
    /// keep an older copy playing while its update downloads, or start the
    /// download when the choice is yes and the copy is missing. Call once,
    /// at launch.
    pub fn start(&self, choices: &[(RadioPack, Choice)]) {
        let data_dir = self.data_dir();
        for runtime in &self.inner.runtimes {
            let choice = choices
                .iter()
                .find(|(p, _)| *p == runtime.pack)
                .map_or(Choice::Undecided, |(_, c)| *c);
            lock(&self.inner.packs).reset(runtime.pack, PackState::with_choice(choice));
            let check = disk_check(&data_dir, runtime.pack, &runtime.pin, &runtime.slot);
            log::info!(
                "Station pack {} at launch: {check:?}, choice {choice:?}",
                runtime.pack.slug()
            );
            if check == DiskCheck::Missing && choice != Choice::No && self.mount_checkout(runtime) {
                continue;
            }
            if check == DiskCheck::Missing && self.adopt_beside_game(runtime, choice) {
                continue;
            }
            self.apply(runtime.pack, Event::Startup(check));
        }
    }

    /// Channel 3000's copy from an older build, beside the game: check it
    /// off the loop as the pack's startup check (see
    /// [`RadioPackOptions::beside_game`]). False when there is none.
    fn adopt_beside_game(&self, runtime: &Runtime, choice: Choice) -> bool {
        if runtime.pack != RadioPack::Channel3000 {
            return false;
        }
        let Some(old) = self.inner.beside_game.as_ref() else {
            return false;
        };
        let installed = installed_path(&self.data_dir(), runtime.pack);
        if !old.is_file() || *old == installed {
            return false;
        }
        if choice == Choice::No {
            // Removed from Settings since: the old copy is only in the way.
            let _ = std::fs::remove_file(old);
            return false;
        }
        log::info!(
            "Station pack {} found beside the game at {}",
            runtime.pack.slug(),
            old.display()
        );
        lock(&self.inner.packs).reset(
            runtime.pack,
            PackState {
                choice,
                install: Install::Checking,
            },
        );
        self.spawn(runtime, Job::Adopt(old.clone()));
        true
    }

    /// The checkout's copy of `pack`, when this is a source checkout and it
    /// is there at the pinned size.
    fn checkout_copy(&self, runtime: &Runtime) -> Option<PathBuf> {
        let path = self.inner.checkout_dir.as_ref()?.join(runtime.pack.file());
        let size = std::fs::metadata(&path).ok()?.len();
        (size == runtime.pin.bytes).then_some(path)
    }

    /// Play `pack` from the checkout's copy, as installed, leaving the
    /// player's choice as it was. False when there is no copy.
    fn mount_checkout(&self, runtime: &Runtime) -> bool {
        let Some(path) = self.checkout_copy(runtime) else {
            return false;
        };
        self.mount_outside(runtime, path);
        true
    }

    /// Play `pack` from a copy outside the packs folder, as installed,
    /// leaving the choice as it was. The test app mounts a stand-in for
    /// every station pack this way, so a test hears the whole dial on any
    /// machine. Removing the pack unmounts the copy and never deletes it.
    #[doc(hidden)]
    pub fn mount_stand_in(&self, pack: RadioPack, path: &Path) {
        if let Some(runtime) = self.runtime(pack) {
            self.mount_outside(runtime, path.to_path_buf());
        }
    }

    fn mount_outside(&self, runtime: &Runtime, path: PathBuf) {
        log::info!(
            "Station pack {} plays from {}",
            runtime.pack.slug(),
            path.display()
        );
        let choice = self.state(runtime.pack).choice;
        lock(&self.inner.packs).reset(
            runtime.pack,
            PackState {
                choice,
                install: Install::Installed,
            },
        );
        runtime.slot.point(&path);
        lock(&self.inner.from_checkout).insert(runtime.pack, path);
    }

    /// [`RadioPackService::start`] with the choices saved in `settings`.
    pub fn start_from(&self, settings: &ff_core::settings::Settings) {
        self.start(&saved_choices(settings));
    }

    /// The Sticky's update offer was answered.
    pub fn offer_answered(&self, yes: bool) {
        self.apply(RadioPack::Rap, Event::OfferAnswered(yes));
    }

    /// The Settings row: add the pack (start its download, or queue it).
    pub fn add(&self, pack: RadioPack) {
        self.apply(pack, Event::Add { batch: false });
    }

    /// The Settings row: remove the pack, or stop or unqueue its download.
    pub fn remove(&self, pack: RadioPack) {
        self.apply(pack, Event::Remove);
    }

    /// Download all: every download pack with nothing installed, queued or
    /// downloading, one at a time.
    pub fn add_all(&self) {
        let packs = self.download_packs();
        let effects = {
            let mut state = lock(&self.inner.packs);
            state.add_all(&packs, &|p| self.pack_bytes(p))
        };
        let lines = self.carry_out(effects);
        lock(&self.inner.held).extend(lines);
    }

    /// Apply what the workers sent, and return the lines to speak now. A
    /// line that arrives while `speak_now` is false (a drive is on) is held
    /// and returned by the first poll after it.
    pub fn poll_lines(&self, speak_now: bool) -> Vec<Spoken> {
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
    pub fn poll(&self) -> Vec<Spoken> {
        let mut messages: Vec<Message> = std::mem::take(&mut *lock(&self.inner.overflow));
        {
            let rx = lock(&self.inner.rx);
            while let Ok(message) = rx.try_recv() {
                messages.push(message);
            }
        }
        messages
            .into_iter()
            .filter(|(pack, job, _)| {
                // A result from a job since replaced (a remove, then an add
                // before the old worker wound down, or a scenario restaging
                // the pack) belongs to nothing now.
                self.runtime(*pack)
                    .is_some_and(|r| r.job.load(Ordering::SeqCst) == *job)
            })
            .flat_map(|(pack, _, event)| self.apply(pack, event))
            .collect()
    }

    /// The packs whose choice changed, once each: the loop saves them.
    pub fn take_choice_changes(&self) -> Vec<(RadioPack, Choice)> {
        let dirty: Vec<RadioPack> = lock(&self.inner.choice_dirty).drain().collect();
        let mut out: Vec<(RadioPack, Choice)> = dirty
            .into_iter()
            .map(|pack| (pack, self.state(pack).choice))
            .collect();
        out.sort_by_key(|(pack, _)| *pack);
        out
    }

    /// Write changed choices into `settings`; true when anything changed.
    pub fn save_choices(&self, settings: &mut ff_core::settings::Settings) -> bool {
        let changes = self.take_choice_changes();
        if changes.is_empty() {
            return false;
        }
        let mut others = ff_core::radio_packs::parse_choices(&settings.radio_pack_choices);
        for (pack, choice) in changes {
            if pack == RadioPack::Rap {
                settings.radio_rap_pack = choice.as_setting().to_string();
            } else {
                others.retain(|(p, _)| *p != pack);
                others.push((pack, choice));
            }
        }
        settings.radio_pack_choices = ff_core::radio_packs::format_choices(&others);
        true
    }

    /// Stop: cancel every download or hash in flight and wait for them at
    /// most [`SHUTDOWN_WAIT`] in all. Idempotent.
    pub fn shutdown(&self) {
        self.inner.stopping.store(true, Ordering::SeqCst);
        for runtime in &self.inner.runtimes {
            lock(&runtime.cancel).store(true, Ordering::SeqCst);
        }
        let deadline = std::time::Instant::now() + SHUTDOWN_WAIT;
        for runtime in &self.inner.runtimes {
            let handle = lock(&runtime.worker).take();
            if let Some(handle) = handle {
                let left = deadline.saturating_duration_since(std::time::Instant::now());
                crate::online_presence::join_with_timeout(handle, left);
                log::info!("Station pack {} worker stopped", runtime.pack.slug());
            }
        }
    }

    /// Stage a pack for the agent server and tests, with no network.
    /// A download pack: `Some(file)` copies `file` in as the installed pack
    /// and runs the startup check on it; `None` takes the pack away and
    /// leaves its choice unanswered. A pack inside `music.pak`: `None` makes
    /// it absent for the dial, `Some` brings it back.
    pub fn stage(&self, pack: RadioPack, file: Option<&Path>) -> std::io::Result<()> {
        let Some(runtime) = self.runtime(pack) else {
            self.set_absent(pack, file.is_none());
            return Ok(());
        };
        lock(&self.inner.absent).remove(&pack);
        let data_dir = self.data_dir();
        match file {
            Some(file) => {
                // Whatever the pack was doing stops: its worker's result
                // must not land on the staged copy.
                lock(&runtime.cancel).store(true, Ordering::SeqCst);
                runtime.job.fetch_add(1, Ordering::SeqCst);
                runtime.slot.clear();
                worker::make_packs_dir(&packs_dir(&data_dir))?;
                std::fs::copy(file, installed_path(&data_dir, pack))?;
                let _ = std::fs::remove_file(digest_record_path(&data_dir, pack));
                let choice = match self.state(pack).choice {
                    Choice::No => Choice::Undecided,
                    choice => choice,
                };
                lock(&self.inner.packs).reset(pack, PackState::with_choice(choice));
                let check = disk_check(&data_dir, pack, &runtime.pin, &runtime.slot);
                self.apply(pack, Event::Startup(check));
            }
            None => {
                self.remove(pack);
                lock(&self.inner.packs).reset(pack, PackState::with_choice(Choice::Undecided));
                lock(&self.inner.choice_dirty).insert(pack);
            }
        }
        Ok(())
    }

    /// Stage a pack as installed: a download pack's is its pinned file in
    /// the packs folder already, a `music.pak` pack's is simply present.
    pub fn stage_installed(&self, pack: RadioPack) -> std::io::Result<()> {
        if self.runtime(pack).is_none() {
            self.set_absent(pack, false);
            return Ok(());
        }
        let path = installed_path(&self.data_dir(), pack);
        if !path.exists() {
            if let Some(runtime) = self.runtime(pack) {
                if self.mount_checkout(runtime) {
                    lock(&self.inner.absent).remove(&pack);
                    return Ok(());
                }
            }
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("no {} in the packs folder or the checkout", pack.file()),
            ));
        }
        let copy = path.with_extension("staged");
        std::fs::copy(&path, &copy)?;
        let result = self.stage(pack, Some(&copy));
        let _ = std::fs::remove_file(&copy);
        result
    }

    fn set_absent(&self, pack: RadioPack, absent: bool) {
        let mut set = lock(&self.inner.absent);
        if absent {
            set.insert(pack);
        } else {
            set.remove(&pack);
        }
    }

    fn data_dir(&self) -> PathBuf {
        lock(&self.inner.data_dir)
            .get_or_insert_with(ff_core::settings::paths::data_dir)
            .clone()
    }

    /// Move the state and carry out the effects. Returns lines to speak.
    fn apply(&self, pack: RadioPack, event: Event) -> Vec<Spoken> {
        if self.runtime(pack).is_none() {
            return Vec::new();
        }
        let effects = {
            let mut packs = lock(&self.inner.packs);
            let before = packs.get(pack);
            let effects = packs.next(pack, event, &|p| self.pack_bytes(p));
            let after = packs.get(pack);
            if before != after {
                log::info!(
                    "Station pack {}: {} -> {}",
                    pack.slug(),
                    before.status(),
                    after.status()
                );
            }
            effects
        };
        self.carry_out(effects)
    }

    fn carry_out(&self, effects: Vec<(RadioPack, Effect)>) -> Vec<Spoken> {
        let mut lines = Vec::new();
        for (pack, effect) in effects {
            let Some(runtime) = self.runtime(pack) else {
                continue;
            };
            match effect {
                Effect::SaveChoice => {
                    lock(&self.inner.choice_dirty).insert(pack);
                }
                Effect::Hash => self.spawn(runtime, Job::Hash),
                Effect::Download => self.spawn(runtime, Job::Download),
                Effect::Update => self.spawn(runtime, Job::Update),
                Effect::Cancel => lock(&runtime.cancel).store(true, Ordering::SeqCst),
                Effect::Mount => {
                    lock(&self.inner.from_checkout).remove(&pack);
                    runtime.slot.point(&installed_path(&self.data_dir(), pack));
                }
                Effect::Unmount => runtime.slot.clear(),
                Effect::Swap => {
                    if !swap_in_update(&self.data_dir(), pack, &runtime.pin) {
                        let mut packs = lock(&self.inner.packs);
                        let mut state = packs.get(pack);
                        state.install = Install::InstalledStale;
                        packs.reset(pack, state);
                    }
                }
                Effect::Delete => {
                    // A checkout's copy is let go, never deleted.
                    lock(&self.inner.from_checkout).remove(&pack);
                    delete_pack(&self.data_dir(), pack, &runtime.slot);
                }
                Effect::RecordDigest => {
                    let path = digest_record_path(&self.data_dir(), pack);
                    if let Err(err) = std::fs::write(path, &runtime.pin.sha256) {
                        log::warn!("Could not record the {} pack's digest: {err}", pack.slug());
                    }
                }
                Effect::Announce(line) => lines.push(Spoken { pack, line }),
            }
        }
        lines
    }

    fn spawn(&self, runtime: &Runtime, job: Job) {
        if self.inner.stopping.load(Ordering::SeqCst) {
            return;
        }
        // A new job gets a new cancel flag; an old worker still winding
        // down keeps its own, already set.
        let cancel = Arc::new(AtomicBool::new(false));
        *lock(&runtime.cancel) = Arc::clone(&cancel);
        let job_id = runtime.job.fetch_add(1, Ordering::SeqCst) + 1;
        let ctx = WorkerCtx {
            pack: runtime.pack,
            job: job_id,
            data_dir: self.data_dir(),
            pin: runtime.pin.clone(),
            fetch: Arc::clone(&self.inner.fetch),
            tx: self.inner.tx.clone(),
            inner: Arc::clone(&self.inner),
            slot: Arc::clone(&runtime.slot),
            cancel,
        };
        if !self.inner.threaded {
            // Run now, but deliver the result through the channel so the
            // state is never moved from inside its own transition.
            ctx.run(job);
            return;
        }
        let spawned = thread::Builder::new()
            .name(format!("station-pack-{}", runtime.pack.slug()))
            .spawn(move || ctx.run(job));
        match spawned {
            Ok(handle) => {
                // A previous worker is cancelled or finished by now: its
                // handle is let go without a join.
                *lock(&runtime.worker) = Some(handle);
            }
            Err(err) => {
                log::warn!(
                    "Station pack {} worker failed to start: {err}",
                    runtime.pack.slug()
                );
                let _ =
                    self.inner
                        .tx
                        .try_send((runtime.pack, job_id, Event::Failed(Failure::Disk)));
            }
        }
    }
}

/// Every pack's saved choice: The Sticky's from `radio_rap_pack`, the rest
/// from `radio_pack_choices`.
pub fn saved_choices(settings: &ff_core::settings::Settings) -> Vec<(RadioPack, Choice)> {
    let mut choices = ff_core::radio_packs::parse_choices(&settings.radio_pack_choices);
    choices.push((
        RadioPack::Rap,
        Choice::from_setting(&settings.radio_rap_pack),
    ));
    choices
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests;
