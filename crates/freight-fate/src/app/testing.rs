//! Shared rigging for tests that build a headless [`App`]: the conftest of
//! the Python suite in one place, so every later state port reuses it.
//!
//! * [`TestApp`] pins its own save directory on its OWN THREAD, so any
//!   number of them run at once without seeing each other's saves. It used
//!   to set the process-global `FREIGHT_FATE_DATA_DIR` instead, which meant
//!   holding [`env_lock`] for the whole life of the app -- and that lock,
//!   not the work, was what the suite's runtime actually was: 123.6 seconds
//!   on one thread against 117.4 on eight, twenty-seven cores idle.
//! * [`env_lock`] remains for the handful of tests that genuinely do write a
//!   process-global environment variable (`FREIGHT_FATE_ONLINE_URL`,
//!   `FREIGHT_FATE_LOG_FILE`). Those still have one environment between
//!   them and still have to queue; there are few enough that it costs
//!   nothing. Reach for a pinned root instead wherever the variable is only
//!   standing in for "this test's own directory".
//! * [`TestApp`] is `App()` under the conftest fixtures: headless drivers,
//!   an isolated data directory, the first-run online offer already seen,
//!   a `CaptureSpeech` in place of Prism, the null audio backend.
//! * [`RecordingAudio`] is the `monkeypatch.setattr(app.ctx.audio, "play",
//!   ...)` seam: an `Audio` that records `play` and `set_speech_duck`.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use ff_core::settings::Settings;

use crate::audio::{Audio, AudioError, SustainLoopSpec, VolumeUpdate};
use crate::speech::{CaptureSpeech, EventSpeechPacer};

use super::App;

static ENV_LOCK: Mutex<()> = Mutex::new(());
/// Which thread holds [`ENV_LOCK`] right now, as the hash of its `ThreadId`,
/// or 0 for nobody. Only [`EnvGuard`] writes it, so it is accurate for as
/// long as a guard is alive and cleared the moment one drops.
static ENV_OWNER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static DIR_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A fresh directory under the system temp dir, removed on drop (the
/// pytest `tmp_path`).
pub struct TempDir {
    path: std::path::PathBuf,
}

impl TempDir {
    pub fn new(prefix: &str) -> TempDir {
        let n = DIR_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "{prefix}-{}-{n}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&path).expect("a temp data dir");
        TempDir { path }
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Holds the environment lock and remembers which thread it belongs to, so
/// [`env_lock`] can tell a real self-deadlock from an honest queue.
pub struct EnvGuard {
    _inner: MutexGuard<'static, ()>,
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        ENV_OWNER.store(0, std::sync::atomic::Ordering::SeqCst);
    }
}

fn thread_key() -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    std::thread::current().id().hash(&mut h);
    // 0 means "nobody", so never hand it back as a thread's key.
    h.finish() | 1
}

/// Take the environment lock (poison-tolerant: a failed test must not take
/// the rest of the file down with it).
///
/// A test that builds a second [`TestApp`] while the first is still alive
/// would block here forever -- the guard is held for the app's whole
/// lifetime, and shadowing a binding does not drop it. That deadlock is
/// invisible: the test simply never finishes, and every other test in the
/// binary queues behind it. So the guard records its owner and the panic
/// fires the instant a thread asks for a lock it already holds; `drop(app)`
/// before building the next one is the fix.
///
/// Waiting on ANOTHER thread is not a deadlock, and must not be treated as
/// one. Every `TestApp` in a binary queues on this lock, so the serial time
/// of a whole file is what the last test waits: `playtest_harness.rs` alone
/// runs 39 seconds of drives back to back. A wall-clock deadline turned that
/// into a failure naming whichever test happened to be last in the queue.
pub fn env_lock() -> EnvGuard {
    let me = thread_key();
    // A backstop for a hang that is not this thread's own doing: long enough
    // that no honest queue reaches it, short enough that CI still reports.
    let deadline = Instant::now() + Duration::from_secs(600);
    loop {
        match ENV_LOCK.try_lock() {
            Ok(guard) => {
                ENV_OWNER.store(me, std::sync::atomic::Ordering::SeqCst);
                return EnvGuard { _inner: guard };
            }
            Err(TryLockError::Poisoned(e)) => {
                ENV_OWNER.store(me, std::sync::atomic::Ordering::SeqCst);
                return EnvGuard {
                    _inner: e.into_inner(),
                };
            }
            Err(TryLockError::WouldBlock) => {
                assert!(
                    ENV_OWNER.load(std::sync::atomic::Ordering::SeqCst) != me,
                    "this thread already holds the test environment lock. A \
                     TestApp holds it until it is dropped, so building a \
                     second one in the same scope deadlocks -- shadowing the \
                     binding does not drop the first. Call drop(app) before \
                     building the next TestApp."
                );
                assert!(
                    Instant::now() < deadline,
                    "the test environment lock was held by another thread for \
                     over ten minutes; something in this binary is hung."
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

/// The headless environment the Python conftest forced for every test.
///
/// Set exactly once per process, however many tests ask. All three values
/// are constants, so the first caller's answer is every caller's answer --
/// and writing a process-global from many threads at once is the one thing
/// worth avoiding now that tests really do run at once.
pub fn set_headless_env() {
    static HEADLESS: std::sync::Once = std::sync::Once::new();
    HEADLESS.call_once(|| {
        std::env::set_var("SDL_VIDEODRIVER", "dummy");
        std::env::set_var("SDL_AUDIODRIVER", "dummy");
        std::env::set_var("FREIGHT_FATE_NO_SPEECH", "1");
    });
}

/// Pins this thread's save directory for as long as it lives, then puts back
/// whatever was pinned before.
///
/// This is what [`TestApp`] holds in place of the old environment-lock
/// guard, and the reason a suite of app tests can now run in parallel: the
/// directory is the thread's, not the process's.
pub struct DataDirGuard {
    previous: Option<std::path::PathBuf>,
}

impl DataDirGuard {
    /// Point this thread's saves at `dir`.
    pub fn pin(dir: std::path::PathBuf) -> DataDirGuard {
        DataDirGuard {
            previous: ff_core::settings::set_thread_data_dir(Some(dir)),
        }
    }
}

impl Drop for DataDirGuard {
    fn drop(&mut self) {
        ff_core::settings::set_thread_data_dir(self.previous.take());
    }
}

thread_local! {
    /// Whether this thread already has a live [`TestApp`].
    ///
    /// Two at once on one thread would share the thread's pinned directory
    /// and its save-listener slot, and the second one's shutdown would tear
    /// out the first one's hook -- the same corruption the process-global
    /// lock used to prevent, now scoped to the thread that can actually
    /// cause it. Building a second one panics with the fix, exactly as the
    /// old self-deadlock assertion did.
    static APP_ALIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A headless app over an isolated data directory, pinned to this thread
/// until dropped.
///
/// Field order is drop order and matters: `app` shuts down first and writes
/// its final settings and profile, `data_dir` then deletes the directory it
/// wrote them to, and `_guard` unpins the thread last -- so the writes land
/// where the test could see them and nothing leaks into the next test on
/// this thread.
pub struct TestApp {
    pub app: App,
    pub data_dir: TempDir,
    capture: Rc<RefCell<CaptureSpeech>>,
    _guard: DataDirGuard,
}

impl std::ops::Deref for TestApp {
    type Target = App;
    fn deref(&self) -> &App {
        &self.app
    }
}

impl std::ops::DerefMut for TestApp {
    fn deref_mut(&mut self) -> &mut App {
        &mut self.app
    }
}

/// The first dispatch board every test app rolls (see
/// `GameContext::dispatch_board_seed`). Any value works; this one is the
/// date the game stopped rolling the test boards from OS entropy.
const DISPATCH_BOARD_SEED: i64 = 20_260_902;

impl TestApp {
    /// `App()` under the conftest fixtures, speech captured.
    pub fn new() -> TestApp {
        Self::with_speech(CaptureSpeech::new())
    }

    /// `App()` with a particular capture (e.g. `CaptureSpeech::full_voice()`
    /// for a machine with a separate event voice).
    pub fn with_speech(speech: CaptureSpeech) -> TestApp {
        assert!(
            !APP_ALIVE.with(|alive| alive.replace(true)),
            "this thread already has a live TestApp. A TestApp pins the \
             thread's save directory and save-listener hook until it is \
             dropped, so building a second one in the same scope would let \
             the two share both -- shadowing the binding does not drop the \
             first. Call drop(app) before building the next TestApp."
        );
        set_headless_env();
        let data_dir = TempDir::new("ff-rust-app");
        // The thread's own saves, not the process's: see the module note.
        let guard = DataDirGuard::pin(data_dir.path().join("data"));
        // Seed the one-time first-run orinks.net offer as already spent, so a
        // test that is not about the offer can drive a career through the
        // app without knowing it exists.
        let settings = Settings {
            online_offer_seen: true,
            // The one-time Driving assistance picker likewise.
            assist_preset_chosen: true,
            // And the message at start about the radio stations.
            radio_packs_notice_seen: true,
            // The live diesel feed is on by default for players; a test app
            // must not ask the network for it on every frame (the guard
            // would refuse it, noisily, from a worker thread). Tests that
            // want the week's price seed an offline provider and turn it on.
            real_fuel_prices: false,
            // Off here, on for players since the fresh install moved to the
            // Balanced preset (2026-09-18). A test that drives a gate or an
            // arrival BY HAND must not have an assist reaching for the same
            // pedals, and twenty-two of them stopped arriving the moment this
            // default flipped. The cases that are about the assist turn it on
            // themselves, which is the right way round: a fixture should not
            // inherit a player-facing default that changes what the truck
            // does for you.
            destination_approach_assist: false,
            // Existing driving and terminal tests pin the strict 14-hour
            // window, 70-hour cycle, and manual planning opt-in while the
            // shipped defaults start new players on Relaxed hours and hints on.
            hos_mode: "realistic".to_string(),
            hos_planning_hints: false,
            ..Default::default()
        };
        let _ = settings.save();
        let capture = Rc::new(RefCell::new(speech));
        let mut app = App::new_headless(Box::new(SharedCapture(Rc::clone(&capture))));
        app.ctx.dispatch_board_seed = Some(DISPATCH_BOARD_SEED);
        for (pack, path) in stand_in_station_packs() {
            if *pack != ff_core::radio_packs::RadioPack::Channel3000 {
                app.ctx.services.radio_packs.mount_stand_in(*pack, path);
            }
        }
        TestApp {
            app,
            data_dir,
            capture,
            _guard: guard,
        }
    }

    /// The capture behind `ctx.speech`.
    pub fn speech(&self) -> std::cell::Ref<'_, CaptureSpeech> {
        self.capture.borrow()
    }

    /// The capture behind `ctx.speech`, to script how it answers.
    pub fn speech_mut(&self) -> std::cell::RefMut<'_, CaptureSpeech> {
        self.capture.borrow_mut()
    }

    /// Install Channel 3000's stand-in pack, as a player who added it from
    /// Settings has it: the station goes on the dial of the next drive.
    /// Every test that adds or removes the pack holds
    /// [`channel3000_pack_lock`] first, since the pack's slot is the
    /// process's.
    pub fn add_channel3000(&mut self) {
        use ff_core::radio_packs::RadioPack;
        if let Some((_, path)) = stand_in_station_packs()
            .iter()
            .find(|(pack, _)| *pack == RadioPack::Channel3000)
        {
            self.ctx
                .services
                .radio_packs
                .mount_stand_in(RadioPack::Channel3000, path);
        }
    }

    /// Raise the loaded career past the new-driver warnings, so a test of
    /// what a citation costs sees one.
    pub fn seasoned_driver(&mut self) {
        if let Some(profile) = self.ctx.profile.as_mut() {
            let level = ff_core::models::enforcement::NEW_DRIVER_WARNING_LEVEL as usize;
            profile.career.xp = profile
                .career
                .xp
                .max(ff_core::models::career::LEVEL_XP[level - 1]);
        }
    }

    /// Drop everything said so far.
    pub fn clear_speech(&self) {
        self.capture.borrow_mut().clear();
    }

    /// Main-channel `(text, interrupt)` calls since the last clear.
    pub fn main_calls(&self) -> Vec<(String, bool)> {
        self.speech().calls(crate::speech::SpeechChannel::Main)
    }

    /// Event-channel `(text, interrupt)` calls since the last clear.
    pub fn event_calls(&self) -> Vec<(String, bool)> {
        self.speech().calls(crate::speech::SpeechChannel::Event)
    }

    /// Main-channel texts since the last clear.
    pub fn main_lines(&self) -> Vec<String> {
        self.speech().main_lines()
    }

    /// Event-channel texts since the last clear.
    pub fn event_lines(&self) -> Vec<String> {
        self.speech().event_lines()
    }

    /// Replace `ctx.audio` with a [`RecordingAudio`] and hand back its log.
    pub fn record_audio(&mut self) -> AudioLog {
        let audio = RecordingAudio::new();
        let log = audio.log();
        self.app.ctx.audio = Box::new(audio);
        log
    }

    /// Replace the event pacer with one on a [`FakeClock`] (`app.ctx._event_pacer
    /// = EventSpeechPacer(clock=clock)`).
    pub fn fake_pacer_clock(&mut self) -> FakeClock {
        let clock = FakeClock::new(100.0);
        self.app.ctx.event_pacer =
            EventSpeechPacer::with_clock(crate::app::FF_PACER, clock.boxed());
        clock
    }

    /// Shut the app down (also runs on drop).
    pub fn shutdown(&mut self) {
        self.app.shutdown();
    }
}

impl Default for TestApp {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for TestApp {
    fn drop(&mut self) {
        self.app.shutdown();
        APP_ALIVE.with(|alive| alive.set(false));
    }
}

/// A `SpeechSink` over a shared `CaptureSpeech`, so the test keeps a handle
/// to read what the app said while the app owns the sink. Hearken's, kept at
/// this path for the tests that name it here.
pub use crate::speech::SharedCapture;

/// A controllable clock for the pacer (`FakeClock` in the Python tests).
#[derive(Clone)]
pub struct FakeClock {
    now: Rc<RefCell<f64>>,
}

impl FakeClock {
    pub fn new(now: f64) -> Self {
        Self {
            now: Rc::new(RefCell::new(now)),
        }
    }

    pub fn now(&self) -> f64 {
        *self.now.borrow()
    }

    pub fn set(&self, now: f64) {
        *self.now.borrow_mut() = now;
    }

    pub fn advance(&self, seconds: f64) {
        *self.now.borrow_mut() += seconds;
    }

    /// The clock as the pacer takes it.
    pub fn boxed(&self) -> ff_core::speech_pacing::Clock {
        let now = Rc::clone(&self.now);
        Box::new(move || *now.borrow())
    }
}

/// A clock that jumps `step` seconds every time it is read (the Python
/// `_stepping_clock`), so a test can assert what the RUNG did with an
/// identical line without the pacer's repeat window deciding it.
pub fn stepping_clock(step: f64) -> ff_core::speech_pacing::Clock {
    let mut now = 0.0;
    Box::new(move || {
        now += step;
        now
    })
}

/// What a [`RecordingAudio`] was asked to do.
#[derive(Debug, Default)]
pub struct AudioCalls {
    /// Assets to withhold when exercising a fallback. All others are present.
    pub missing_assets: Vec<String>,
    /// `play(key, volume, pan)` in order.
    pub played: Vec<(String, f64, f64)>,
    /// `release_cue_with(key, fade_ms)` in order.
    pub released_cues: Vec<(String, u32)>,
    /// `set_speech_duck(level)` in order.
    pub ducks: Vec<f64>,
    pub music: Vec<(String, u32)>,
    /// Seconds into the track each `music` entry was asked to start at.
    /// Parallel to `music`; zero for a track played from the top.
    pub music_start_s: Vec<f64>,
    /// `play_music_loop(track, fade_ms)` in order.
    pub music_loops: Vec<(String, u32)>,
    /// `stop_music_with(fade_ms)` in order.
    pub music_stops: Vec<u32>,
    /// `set_volumes(&update)` in order.
    pub volumes: Vec<VolumeUpdate>,
    pub listening_modes: Vec<ff_core::settings::ListeningMode>,
    pub audio_views: Vec<crate::audio::AudioView>,
    /// `"start"` / `"stop"` for every horn call, in order.
    pub horn: Vec<&'static str>,
    /// `set_engine_rpm(rpm, throttle)` in order. What the engine loop was
    /// told to sound like, which is not the same as what the truck model
    /// holds: a stop that settles the truck to idle without telling the audio
    /// leaves the loop roaring at highway revs.
    pub engine_rpm: Vec<(f64, f64)>,
    /// Shift gain before speech and user volume are applied.
    pub engine_duck: Vec<f64>,
    /// The loops sounding now, by channel: what a listener would hear.
    pub loops: std::collections::HashMap<u32, RecordedLoop>,
    /// The last `set_outside_lift`: what the open driver window adds.
    pub outside_lift: Option<f64>,
    /// Every `set_radio_voicing`, in order.
    pub radio_voicing: Vec<Option<crate::audio::RadioVoicing>>,
    /// The ambient bed sounding now, or `None` once it was stopped.
    pub ambient: Option<String>,
}

/// One running loop as [`RecordingAudio`] last left it.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordedLoop {
    pub key: String,
    pub volume: f64,
    pub pan: f64,
    pub rate: f64,
}

pub type AudioLog = Rc<RefCell<AudioCalls>>;

/// An `Audio` that records the calls the app-shell tests watch and ignores
/// the rest.
#[derive(Default)]
pub struct RecordingAudio {
    log: AudioLog,
    cues_muted: bool,
}

impl RecordingAudio {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn log(&self) -> AudioLog {
        Rc::clone(&self.log)
    }
}

impl Audio for RecordingAudio {
    fn set_audio_view(&mut self, view: crate::audio::AudioView) {
        self.log.borrow_mut().audio_views.push(view);
    }

    fn enabled(&self) -> bool {
        false
    }
    fn backend_name(&self) -> &str {
        "recording"
    }
    fn master_volume(&self) -> f64 {
        1.0
    }
    fn sfx_volume(&self) -> f64 {
        1.0
    }
    fn music_volume(&self) -> f64 {
        1.0
    }
    fn weather_volume(&self) -> f64 {
        1.0
    }
    fn engine_volume(&self) -> f64 {
        1.0
    }
    fn ui_volume(&self) -> f64 {
        1.0
    }
    fn engine_running(&self) -> bool {
        false
    }
    fn engine_starting(&self) -> bool {
        false
    }
    fn voice_key(&self, key: &str) -> String {
        key.to_string()
    }
    fn set_cues_muted(&mut self, muted: bool) {
        self.cues_muted = muted;
    }
    fn play_with(&mut self, key: &str, volume: f64, pan: f64) {
        if self.cues_muted && crate::audio::is_game_cue(key) {
            return;
        }
        self.log
            .borrow_mut()
            .played
            .push((key.to_string(), volume, pan));
    }
    fn play_bank_with(&mut self, base: &str, _fallback: &str, volume: f64, pan: f64) {
        self.play_with(base, volume, pan);
    }
    fn set_engine_duck(&mut self, duck: f64) {
        self.log.borrow_mut().engine_duck.push(duck);
    }
    fn set_speech_duck(&mut self, duck: f64) {
        self.log.borrow_mut().ducks.push(duck);
    }
    fn set_engine_voice(&mut self, _classic: bool) {}
    fn has_asset(&mut self, key: &str) -> bool {
        !self
            .log
            .borrow()
            .missing_assets
            .iter()
            .any(|asset| asset == key)
    }
    fn start_tracked_once(&mut self, channel: u32, key: &str, volume: f64) {
        self.play_with(key, volume, 0.0);
        self.start_loop_with(channel, key, volume, 0);
    }
    fn start_loop_with(&mut self, channel: u32, key: &str, volume: f64, _fade_ms: u32) {
        let mut log = self.log.borrow_mut();
        let entry = log.loops.entry(channel).or_insert_with(|| RecordedLoop {
            key: key.to_string(),
            volume,
            pan: 0.0,
            rate: 1.0,
        });
        if entry.key != key {
            *entry = RecordedLoop {
                key: key.to_string(),
                volume,
                pan: 0.0,
                rate: 1.0,
            };
        }
        entry.volume = volume;
    }
    fn set_loop_volume(&mut self, channel: u32, volume: f64) {
        if let Some(entry) = self.log.borrow_mut().loops.get_mut(&channel) {
            entry.volume = volume;
        }
    }
    fn set_loop_pan(&mut self, channel: u32, pan: f64) {
        if let Some(entry) = self.log.borrow_mut().loops.get_mut(&channel) {
            entry.pan = pan;
        }
    }
    fn set_loop_rate(&mut self, channel: u32, rate: f64) {
        if let Some(entry) = self.log.borrow_mut().loops.get_mut(&channel) {
            entry.rate = rate;
        }
    }
    fn stop_loop_with(&mut self, channel: u32, _fade_ms: u32) {
        self.log.borrow_mut().loops.remove(&channel);
    }
    fn set_outside_lift(&mut self, lift: f64) {
        self.log.borrow_mut().outside_lift = Some(lift);
    }
    fn set_radio_voicing(&mut self, voicing: Option<crate::audio::RadioVoicing>) {
        self.log.borrow_mut().radio_voicing.push(voicing);
    }
    fn start_sustain_loop_with(
        &mut self,
        channel: u32,
        key: &str,
        _spec: SustainLoopSpec,
        volume: f64,
    ) {
        self.start_loop_with(channel, key, volume, 0);
    }
    fn release_sustain_loop_with(&mut self, channel: u32, fade_ms: u32) {
        self.stop_loop_with(channel, fade_ms);
    }
    fn hold_alert_with(&mut self, _key: &str, _volume: f64, _fade_ms: u32) {}
    fn release_alert_with(&mut self, _fade_ms: u32) {}
    fn hold_cue(&mut self, _name: &str) {}
    fn cue_held(&self, _name: &str) -> bool {
        false
    }
    fn release_cue(&mut self, _name: &str) {}
    fn release_cue_with(&mut self, name: &str, fade_ms: u32) {
        self.log
            .borrow_mut()
            .released_cues
            .push((name.to_string(), fade_ms));
    }
    fn engine_start_with(&mut self, _play_start_sound: bool) {}
    fn engine_stop_with(&mut self, _shutdown_sound: bool) {}
    fn update(&mut self, _dt: f64) {}
    fn set_engine_rpm_with(&mut self, rpm: f64, throttle: f64) {
        self.log.borrow_mut().engine_rpm.push((rpm, throttle));
    }
    fn set_road_noise(&mut self, _speed_mps: f64) {}
    fn set_weather_with(&mut self, key: Option<&str>, intensity: f64) {
        if let Some(key) = key {
            self.start_loop_with(crate::audio::CH_WEATHER, key, intensity, 0);
        } else {
            self.stop_loop_with(crate::audio::CH_WEATHER, 0);
        }
    }
    fn set_wind(&mut self, _intensity: f64) {}
    fn set_ambient_with(&mut self, key: Option<&str>, volume: f64) {
        self.log.borrow_mut().ambient = key.filter(|_| volume > 0.0).map(str::to_string);
    }
    fn horn_start(&mut self) {
        self.log.borrow_mut().horn.push("start");
    }
    fn horn_stop(&mut self) {
        self.log.borrow_mut().horn.push("stop");
    }
    fn reverse_start(&mut self) {}
    fn reverse_stop(&mut self) {}
    fn stop_world(&mut self) {
        let mut log = self.log.borrow_mut();
        log.ambient = None;
        log.loops.remove(&crate::audio::CH_WEATHER);
        log.loops.remove(&crate::audio::CH_RAIN_GLASS);
        log.loops.remove(&crate::audio::CH_WILDLIFE);
    }
    fn play_music_with(&mut self, track: &str, fade_ms: u32) {
        self.play_music_at(track, fade_ms, 0.0);
    }
    fn play_music_at(&mut self, track: &str, fade_ms: u32, start_s: f64) {
        let mut log = self.log.borrow_mut();
        log.music.push((track.to_string(), fade_ms));
        log.music_start_s.push(start_s);
    }
    fn play_music_loop(&mut self, track: &str, fade_ms: u32) {
        self.log
            .borrow_mut()
            .music_loops
            .push((track.to_string(), fade_ms));
    }
    fn play_radio_stream_with(&mut self, _url: &str, _fade_ms: u32) -> Result<(), AudioError> {
        Ok(())
    }
    fn play_music_file_with(&mut self, _path: &str, _fade_ms: u32) -> Result<(), AudioError> {
        Ok(())
    }
    fn music_playing(&self) -> bool {
        false
    }
    fn radio_now_playing(&self) -> Option<String> {
        None
    }
    fn stop_music_with(&mut self, fade_ms: u32) {
        self.log.borrow_mut().music_stops.push(fade_ms);
    }
    fn set_volumes(&mut self, volumes: &VolumeUpdate) {
        self.log.borrow_mut().volumes.push(*volumes);
    }
    fn set_listening_mode(&mut self, mode: ff_core::settings::ListeningMode) {
        self.log.borrow_mut().listening_modes.push(mode);
    }
    fn shutdown(&mut self) {}
}

/// Held by every test that adds or removes Channel 3000's pack.
pub fn channel3000_pack_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// One stand-in per station pack except the Sticky's, written once per
/// process: every clip name the pack holds, one byte each. A test app
/// mounts them so the dial is whole on any machine, with or without the
/// real packs in `assets/`. The Sticky stays a pack the player has not
/// added, as it was before the cut, and so does Channel 3000 until a test
/// adds it ([`TestApp::add_channel3000`]).
fn stand_in_station_packs() -> &'static [(ff_core::radio_packs::RadioPack, std::path::PathBuf)] {
    use ff_core::radio_packs::{keys_of, RadioPack};
    static PACKS: once_cell::sync::Lazy<Vec<(RadioPack, std::path::PathBuf)>> =
        once_cell::sync::Lazy::new(|| {
            let root =
                std::env::temp_dir().join(format!("ff-stand-in-packs-{}", std::process::id()));
            RadioPack::ALL
                .into_iter()
                .filter(|pack| *pack != RadioPack::Rap)
                .filter_map(|pack| {
                    let tree = root.join(pack.slug());
                    let folder = pack.slot().prefix();
                    for key in keys_of(pack) {
                        let stem = if key.starts_with(folder) {
                            key
                        } else {
                            format!("{folder}{key}")
                        };
                        let file = tree.join(format!("{stem}.ogg"));
                        std::fs::create_dir_all(file.parent()?).ok()?;
                        std::fs::write(&file, b"x").ok()?;
                    }
                    let out = root.join(pack.file());
                    ff_core::assets_pack::write_pack(&tree, &out, None, None).ok()?;
                    Some((pack, out))
                })
                .collect()
        });
    &PACKS
}
