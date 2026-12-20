//! The presence service: the duty machine ([`ff_core::online_duty`]) fed by
//! the screens' reports, and the worker that keeps the server's row in step
//! with what the machine says the list should show.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use ff_core::online_duty::{DutyEvent, DutyState, DutyTimes, Listing, OnlineDuty, Report, Tell};
use serde_json::{json, Value};

use super::{
    default_transport, presence_api_url, truthy, OnlineIdentity, HEARTBEAT_INTERVAL_S,
    IDLE_SIGNOFF_S, MIN_CHANGE_INTERVAL_S, OFF_DUTY_GRACE_S, PAUSED_ACTIVITY, PAUSE_HOLD_S,
    RADIO_CLAUSE,
};
use crate::discord_presence::PresenceState;
use crate::net::{wait_seconds, Event, SharedTransport};
use ff_core::sim::real_traffic::{wall_clock, Clock};

const WORKER_TICK_S: f64 = HEARTBEAT_INTERVAL_S;

/// The log target duty transitions are written under: not the presence
/// service's own, which the playtest watcher reads as network trouble.
const DUTY_LOG: &str = "freight_fate.online_duty";

/// What one screen tells the drivers list about the player: which kind of
/// report it is, the line the list shows for it, and, at the wheel, how far
/// along the run the truck is.
#[derive(Clone, Debug, PartialEq)]
pub struct OnlineReport {
    pub kind: Report,
    pub line: PresenceState,
    /// Miles along the run, the highway and street chains counted as one
    /// (as `journey_progress_fraction` counts them). Only the screen at the
    /// wheel reports it; the truck covering ground is a sign of life. It
    /// rides beside the line, never in it: the line is compared every frame
    /// to dedupe posts, and a value that moves every frame would post every
    /// frame.
    pub progress_mi: Option<f64>,
}

impl OnlineReport {
    /// Driving, pulled over, resting, delivering, at a pickup dock.
    pub fn hauling(line: PresenceState) -> Self {
        Self {
            kind: Report::Hauling,
            line,
            progress_mi: None,
        }
    }

    /// The pause menu over a drive. The list shows [`PAUSED_ACTIVITY`] with
    /// the drive's own detail once the pause outlasts the hold.
    pub fn pause_menu(line: PresenceState) -> Self {
        Self {
            kind: Report::PauseMenu,
            line,
            progress_mi: None,
        }
    }

    /// The terminal, between loads.
    pub fn terminal(line: PresenceState) -> Self {
        Self {
            kind: Report::Terminal,
            line,
            progress_mi: None,
        }
    }

    pub fn with_progress(mut self, progress_mi: f64) -> Self {
        self.progress_mi = Some(progress_mi);
        self
    }
}

/// Everything [`OnlinePresence::new`] takes; `Default` is the disabled,
/// identity-less, real-network, threaded service the app builds.
pub struct OnlinePresenceOptions {
    pub enabled: bool,
    pub identity: Option<OnlineIdentity>,
    pub heartbeat_s: f64,
    pub min_change_s: f64,
    pub off_duty_grace_s: f64,
    pub idle_signoff_s: f64,
    pub pause_hold_s: f64,
    pub clock: Clock,
    pub transport: SharedTransport,
    pub threaded: bool,
}

impl Default for OnlinePresenceOptions {
    fn default() -> Self {
        Self {
            enabled: false,
            identity: None,
            heartbeat_s: HEARTBEAT_INTERVAL_S,
            min_change_s: MIN_CHANGE_INTERVAL_S,
            off_duty_grace_s: OFF_DUTY_GRACE_S,
            idle_signoff_s: IDLE_SIGNOFF_S,
            pause_hold_s: PAUSE_HOLD_S,
            clock: wall_clock(),
            transport: default_transport(),
            threaded: true,
        }
    }
}

/// The duty state as `status` reports it: the state's name and its clocks
/// in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DutyStatus {
    pub state: DutyState,
    pub quiet_s: f64,
    pub paused_s: f64,
    pub terminal_s: f64,
}

impl DutyStatus {
    /// The `DUTY:` line of the agent server's `status`.
    pub fn line(&self) -> String {
        format!(
            "{}; quiet {:.0} s; paused {:.0} s; at_terminal {:.0} s",
            self.state.key(),
            self.quiet_s,
            self.paused_s,
            self.terminal_s
        )
    }
}

#[derive(Default)]
struct Shared {
    /// The duty machine. Nothing else decides whether the player is listed.
    duty: OnlineDuty,
    /// The last line a hauling screen reported, which On and PauseHeld list
    /// and Paused borrows its detail from.
    hauling: Option<PresenceState>,
    /// The terminal's last line.
    terminal: Option<PresenceState>,
    /// The run position at the last report that carried one.
    progress_mi: Option<f64>,
    /// A sign of life since the last successful post: the next post carries
    /// `alive`, which keeps a rolling driver inside the site's idle filter.
    alive: bool,
    /// The background asked for the listing now, past the change throttle.
    urgent: bool,
    // -- sync: what the server was last told, and when.
    last_sent: Option<PresenceState>,
    last_send_t: Option<f64>,
    // The last post failed and nothing has changed since. Its retry waits for
    // the heartbeat: a refused driver or an unreachable site used to be asked
    // again on every change window (or, for a sign-off, every worker wake).
    failed: bool,
}

impl Shared {
    /// The line the list should show now, from the duty state.
    fn listing(&self) -> Option<PresenceState> {
        match self.duty.listing() {
            Listing::None => None,
            Listing::Hauling => self.hauling.clone(),
            Listing::Paused => Some(PresenceState::new(
                PAUSED_ACTIVITY,
                self.hauling.as_ref().map_or("", |h| h.detail.as_str()),
            )),
            Listing::Terminal => self.terminal.clone(),
        }
    }

    /// One event through the machine. Returns whether the site has
    /// something new to hear.
    fn step(&mut self, event: DutyEvent, now: f64, times: DutyTimes) -> bool {
        let before = self.duty.state;
        let (next, tell) = self.duty.next(event, now, times);
        self.duty = next;
        if next.state != before {
            log::info!(
                target: DUTY_LOG,
                "online duty: {} -> {}",
                before.key(),
                next.state.key()
            );
            if next.state == DutyState::Off {
                self.hauling = None;
                self.terminal = None;
            }
        }
        if tell == Tell::ListNow {
            self.urgent = true;
        }
        tell != Tell::Nothing
    }
}

struct Inner {
    identity: Mutex<Option<OnlineIdentity>>,
    enabled: AtomicBool,
    heartbeat: f64,
    min_change: f64,
    times: DutyTimes,
    clock: Clock,
    transport: SharedTransport,
    threaded: bool,
    state: Mutex<Shared>,
    wake: Event,
    stop: Event,
    thread: Mutex<Option<JoinHandle<()>>>,
    started: AtomicBool,
}

/// Best-effort heartbeat sender for the live drivers board.
///
/// Gameplay calls [`update`](Self::update) every frame with the report of
/// the first screen down the stack that has one (or `None` when no screen
/// does); it returns immediately. The duty machine decides what the list
/// should show, and a worker thread owns all HTTP: it posts a heartbeat
/// every [`HEARTBEAT_INTERVAL_S`] while the listing beats, pushes changes
/// sooner (throttled), and posts one empty-activity request to leave the
/// board when the machine takes the player off. [`shutdown`](Self::shutdown)
/// sends that sign-off too.
///
/// The worker is optional (`threaded: false`) so tests can drive the exact
/// same schedule/send logic synchronously with an injected clock and
/// transport.
#[derive(Clone)]
pub struct OnlinePresence {
    inner: Arc<Inner>,
}

impl OnlinePresence {
    pub fn new(options: OnlinePresenceOptions) -> Self {
        let enabled = options.enabled && options.identity.is_some();
        Self {
            inner: Arc::new(Inner {
                identity: Mutex::new(options.identity),
                enabled: AtomicBool::new(enabled),
                heartbeat: options.heartbeat_s.max(1.0),
                min_change: options.min_change_s.max(0.0),
                times: DutyTimes {
                    grace_s: options.off_duty_grace_s.max(0.0),
                    idle_s: options.idle_signoff_s.max(1.0),
                    hold_s: options.pause_hold_s.max(0.0),
                },
                clock: options.clock,
                transport: options.transport,
                threaded: options.threaded,
                state: Mutex::new(Shared::default()),
                wake: Event::new(),
                stop: Event::new(),
                thread: Mutex::new(None),
                started: AtomicBool::new(false),
            }),
        }
    }

    // -- public API -----------------------------------------------------------

    pub fn enabled(&self) -> bool {
        self.inner.enabled.load(Ordering::SeqCst)
    }

    /// Adopt credentials or park the worker when the server revokes them.
    pub fn set_identity(&self, identity: Option<OnlineIdentity>) {
        let none = identity.is_none();
        *self.inner.identity.lock().unwrap() = identity;
        if none && self.inner.enabled.swap(false, Ordering::SeqCst) {
            self.inner.close();
        }
    }

    /// Begin the worker after app initialisation. Safe when disabled.
    pub fn start(&self) {
        if !self.enabled() || self.inner.started.load(Ordering::SeqCst) {
            return;
        }
        self.inner.started.store(true, Ordering::SeqCst);
        self.inner.stop.clear();
        if self.inner.threaded {
            let inner = Arc::clone(&self.inner);
            let handle = thread::Builder::new()
                .name("online-presence".to_string())
                .spawn(move || inner.run())
                .ok();
            *self.inner.thread.lock().unwrap() = handle;
        } else {
            self.inner.pump();
        }
    }

    /// This frame's report from the screens; `None` when no screen has one
    /// (the main menu, anything outside a career).
    ///
    /// The duty machine runs whether or not online presence is on, so the
    /// agent sandbox still has a state to report; only the posts are gated.
    pub fn update(&self, report: Option<OnlineReport>) {
        let now = (self.inner.clock)();
        let times = self.inner.times;
        let news = {
            let mut st = self.inner.state.lock().unwrap();
            let before = st.listing();
            let mut news = st.step(DutyEvent::Tick, now, times);
            let kind = report.as_ref().map_or(Report::Nothing, |r| r.kind);
            let mut line_changed = false;
            let mut advanced = false;
            if let Some(report) = report {
                match report.kind {
                    Report::Hauling => {
                        // The drive's line changing is a sign of life; the
                        // radio moving on to its next song is not.
                        line_changed = st.hauling.as_ref().is_some_and(|old| {
                            drive_key(Some(old)) != drive_key(Some(&report.line))
                        });
                        st.hauling = Some(report.line);
                        if let Some(mi) = report.progress_mi {
                            advanced = st.progress_mi.is_some_and(|old| (mi - old).abs() > 1e-9);
                            st.progress_mi = Some(mi);
                        }
                    }
                    Report::Terminal => st.terminal = Some(report.line),
                    Report::PauseMenu | Report::Nothing => {}
                }
            }
            news |= st.step(
                DutyEvent::Report {
                    report: kind,
                    line_changed,
                },
                now,
                times,
            );
            if advanced {
                news |= st.step(DutyEvent::SignOfLife, now, times);
            }
            if line_changed || advanced {
                st.alive = true;
            }
            let after = st.listing();
            if after != before {
                st.failed = false;
                news = true;
            }
            news
        };
        if news && self.enabled() {
            self.inner.nudge();
        }
    }

    /// The app reached the background at the wheel: list the driver as
    /// paused now, past the change throttle. iOS gives an app about five
    /// seconds before it is suspended, so this hands the post to the worker
    /// and returns; the save that follows never waits on it.
    pub fn app_backgrounded(&self) {
        let now = (self.inner.clock)();
        let news =
            self.inner
                .state
                .lock()
                .unwrap()
                .step(DutyEvent::Background, now, self.inner.times);
        if news && self.enabled() {
            self.inner.nudge();
        }
    }

    /// The duty state and its clocks, for the agent server's `status`.
    pub fn duty_status(&self) -> DutyStatus {
        let now = (self.inner.clock)();
        let duty = self.inner.state.lock().unwrap().duty;
        let (quiet_s, paused_s, terminal_s) = duty.clocks(now);
        DutyStatus {
            state: duty.state,
            quiet_s,
            paused_s,
            terminal_s,
        }
    }

    /// Set the duty clocks to read these many seconds (the agent server's
    /// `scenario` levers), so a drive can reach Away or Paused without
    /// waiting half an hour. The state moves on the next frame.
    pub fn set_duty_clocks(
        &self,
        quiet_s: Option<f64>,
        paused_s: Option<f64>,
        terminal_s: Option<f64>,
    ) {
        let now = (self.inner.clock)();
        self.inner
            .state
            .lock()
            .unwrap()
            .duty
            .set_clocks(now, quiet_s, paused_s, terminal_s);
    }

    /// Toggle at runtime (from the settings menu).
    pub fn set_enabled(&self, enabled: bool) {
        let enabled = enabled && self.inner.identity.lock().unwrap().is_some();
        if enabled == self.enabled() {
            return;
        }
        self.inner.enabled.store(enabled, Ordering::SeqCst);
        if enabled {
            {
                // Throwing the switch is proof the player is here, so the
                // quiet clock starts over rather than keeping them off.
                let now = (self.inner.clock)();
                let mut st = self.inner.state.lock().unwrap();
                st.last_sent = None;
                st.last_send_t = None;
                st.failed = false;
                st.step(DutyEvent::SignOfLife, now, self.inner.times);
            }
            self.start();
            if self.inner.threaded {
                self.inner.wake.set();
            }
        } else {
            self.inner.close();
            self.inner.stop_worker();
            self.inner.sign_off(0.0); // fire and forget; never stalls the menu
        }
    }

    /// Leave the board and stop the worker. Never raises.
    pub fn shutdown(&self) {
        self.inner.close();
        self.inner.stop_worker();
        self.inner.sign_off(2.0);
    }

    /// Send at most one request: a change, a heartbeat, or a sign-off.
    /// Public so tests can drive the synchronous service step by step.
    pub fn pump(&self) {
        self.inner.pump();
    }
}

impl Inner {
    fn enabled(&self) -> bool {
        self.enabled.load(Ordering::SeqCst)
    }

    /// Something new for the site: wake the worker, or post now when there
    /// is none.
    fn nudge(&self) {
        if self.threaded {
            self.wake.set();
        } else {
            self.pump();
        }
    }

    /// Online presence off, or the game closing: the machine goes Off.
    fn close(&self) {
        let now = (self.clock)();
        self.state
            .lock()
            .unwrap()
            .step(DutyEvent::Close, now, self.times);
    }

    fn stop_worker(&self) {
        self.stop.set();
        self.wake.set();
        let handle = self.thread.lock().unwrap().take();
        if let Some(handle) = handle {
            join_with_timeout(handle, Duration::from_secs(2));
        }
        self.started.store(false, Ordering::SeqCst);
        self.stop.clear();
    }

    fn run(&self) {
        while !self.stop.is_set() {
            self.pump();
            wait_seconds(&self.wake, self.worker_wait());
            self.wake.clear();
        }
    }

    /// Seconds until the next pump: the duty machine's next window, soon for
    /// a pending change (once the change throttle allows it), otherwise the
    /// next scheduled heartbeat.
    fn worker_wait(&self) -> f64 {
        if !self.enabled() {
            return WORKER_TICK_S;
        }
        let now = (self.clock)();
        let st = self.state.lock().unwrap();
        let clock_wait = st
            .duty
            .until_clock(now, self.times)
            .unwrap_or(WORKER_TICK_S);
        let since = st.last_send_t.map(|t| now - t);
        let sync_wait = match st.listing() {
            // Nothing to show: a sign-off owed, or a failed one's retry on
            // the heartbeat, or nothing at all.
            None => match (st.last_sent.is_some(), st.failed, since) {
                (false, _, _) => WORKER_TICK_S,
                (true, true, Some(s)) => self.heartbeat - s,
                (true, _, _) => 0.0,
            },
            Some(desired) => {
                let pending = st.last_sent.as_ref() != Some(&desired);
                match since {
                    None => 0.0,
                    Some(s) if pending && !st.failed => {
                        let until_change = if st.urgent { 0.0 } else { self.min_change - s };
                        until_change.min(self.heartbeat - s)
                    }
                    // A paused listing has said its word: the duty clock's
                    // window is the next thing it hears.
                    Some(_) if !st.duty.beats() && !st.failed => WORKER_TICK_S,
                    Some(s) => self.heartbeat - s,
                }
            }
        };
        clock_wait.min(sync_wait).max(0.05)
    }

    fn pump(&self) {
        if self.stop.is_set() || !self.enabled() || self.identity.lock().unwrap().is_none() {
            return;
        }
        let now = (self.clock)();
        let (desired, last_sent, last_send_t, failed, urgent, beats, alive) = {
            let mut st = self.state.lock().unwrap();
            st.step(DutyEvent::Tick, now, self.times);
            (
                st.listing(),
                st.last_sent.clone(),
                st.last_send_t,
                st.failed,
                st.urgent,
                st.duty.beats(),
                st.alive,
            )
        };
        let since_send = last_send_t.map(|t| now - t);

        let Some(desired) = desired else {
            // Off the list: one sign-off request, if the server still has us.
            if last_sent.is_none() {
                return;
            }
            if failed && since_send.is_some_and(|s| s < self.heartbeat) {
                return;
            }
            let ok = self.post("", "", false);
            let mut st = self.state.lock().unwrap();
            if ok {
                st.last_sent = None;
            }
            st.failed = !ok;
            st.last_send_t = Some(now);
            return;
        };

        let changed = Some(&desired) != last_sent.as_ref();
        let due =
            if changed && !failed && (urgent || since_send.is_none_or(|s| s >= self.min_change)) {
                true // send the change now
            } else if !beats && !failed {
                // A paused game has said its one word; the server holds a paused
                // row for the idle window without beats, and the duty clock's
                // sign-off is the next thing it hears.
                false
            } else {
                // steady-state heartbeat keeps the TTL alive
                since_send.is_none_or(|s| s >= self.heartbeat)
            };
        if !due {
            return; // nothing due yet
        }

        let ok = self.post(&desired.activity, &desired.detail, alive);
        let mut st = self.state.lock().unwrap();
        if ok {
            st.last_sent = Some(desired);
            st.urgent = false;
            if alive {
                st.alive = false;
            }
        }
        st.failed = !ok;
        // Count failures as attempts too, so an unreachable site is retried on
        // the heartbeat schedule instead of every worker wake-up.
        st.last_send_t = Some(now);
    }

    fn post(&self, activity: &str, detail: &str, alive: bool) -> bool {
        let identity = match self.identity.lock().unwrap().clone() {
            Some(id) => id,
            None => return false,
        };
        let mut body = json!({
            "driverId": identity.driver_id,
            "activity": activity,
            "detail": detail,
        });
        if alive {
            // A sign of life since the last post: the site keeps a rolling
            // driver's row inside its idle filter. Older servers ignore it.
            body["alive"] = Value::Bool(true);
        }
        let reply = self.transport.call(
            &presence_api_url("presence"),
            Some(&body),
            &identity.auth_headers(),
            None,
        );
        match reply {
            Ok(reply) => truthy(reply.get("ok")),
            Err(e) => {
                log::debug!("Online presence post failed: {e}");
                false
            }
        }
    }

    /// Best-effort empty-activity post so the board drops us promptly.
    ///
    /// Called from the game loop (settings toggle) and from shutdown, so the
    /// post runs on its own short-lived thread: a slow or unreachable site
    /// must never freeze the game. The board's TTL cleans up anyway if the
    /// post is lost. Synchronous mode keeps tests deterministic.
    fn sign_off(self: &Arc<Self>, wait_s: f64) {
        {
            let mut st = self.state.lock().unwrap();
            if st.last_sent.is_none() {
                return;
            }
            st.last_sent = None;
        }
        if !self.threaded {
            self.post("", "", false);
            return;
        }
        let inner = Arc::clone(self);
        let done = Arc::new(Event::new());
        let flag = Arc::clone(&done);
        let _ = thread::Builder::new()
            .name("online-sign-off".to_string())
            .spawn(move || {
                inner.post("", "", false);
                flag.set();
            });
        if wait_s > 0.0 {
            wait_seconds(&done, wait_s);
        }
    }
}

/// The part of a snapshot that says what the truck is doing: everything but
/// the radio clause, which changes with every song on its own.
fn drive_key(state: Option<&PresenceState>) -> Option<(&str, &str)> {
    state.map(|s| (s.activity.as_str(), without_radio(&s.detail)))
}

/// `detail` with the trailing radio clause (see [`RADIO_CLAUSE`]) removed.
pub fn without_radio(detail: &str) -> &str {
    if detail.starts_with(RADIO_CLAUSE) {
        return "";
    }
    match detail.find(&format!(", {RADIO_CLAUSE}")) {
        Some(i) => &detail[..i],
        None => detail,
    }
}

/// `thread.join(timeout=...)`: wait for the worker, but never hang the game
/// on it. A thread that outlives the wait is detached.
pub(crate) fn join_with_timeout(handle: JoinHandle<()>, timeout: Duration) {
    let deadline = std::time::Instant::now() + timeout;
    while !handle.is_finished() && std::time::Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    if handle.is_finished() {
        let _ = handle.join();
    }
}
