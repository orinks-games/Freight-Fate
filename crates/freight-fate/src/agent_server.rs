//! `--agent-server`: an MCP server inside the real game, so an AI agent can
//! play Freight Fate the way a player does -- keys in, ears out.
//!
//! This is deliberately NOT built on the headless playtest harness. The
//! harness runs the game's own states, but not the game's own runtime: it
//! fakes the pacer clock, records audio instead of running the sound device, captures
//! speech instead of speaking, and never executes the real startup path --
//! which is exactly where bugs like the deaf-for-sixteen-seconds menu live.
//! Here the agent connects to the game itself: the real window loop, real
//! wall-clock time, real audio engine, real speech through Prism (audible on
//! the operator's screen reader, so you can listen to your agent play), and
//! the real menus from the title screen on. Nothing is staged for it; it
//! presses New career like anyone else.
//!
//! The agent's capabilities are a player's, enforced by the same seam the
//! autonomous road observer uses: inputs go through
//! [`PlayerInputFrame::queue_player_input`], which "cannot bypass input
//! dispatch or drive physics", and observation is what came out of the
//! speakers -- both channels of speech, plus every earcon, cue, loop, and
//! engine pitch move, because quiet mode exists precisely so that sound
//! carries what speech does not. One inspector tool (`observe`) exposes the
//! same bounded [`DrivingObservation`] snapshot the observer gets, labeled
//! as ground truth rather than ears: an agent that NEEDS it to drive has
//! found an accessibility gap, and that is a finding.
//!
//! The session always runs in the playtest sandbox (prepared and audited by
//! the same code as `--playtest-sandbox`), so an agent can never touch the
//! operator's real careers, settings, or keyring. `SingleInstanceGuard`
//! still applies: one game at a time, agent or human.
//!
//! Transport: newline-delimited JSON-RPC 2.0 over stdio (the MCP stdio
//! transport). Stdout carries protocol messages only; everything else this
//! mode prints goes to stderr.
//!
//! The handshake needs no game. An MCP client spawns every server it knows
//! at startup just to ask for the tool list -- Claude Code does it for each
//! session in this repo -- and the first shipped server booted the real
//! game before it read a byte of stdin, so enabling it launched a game
//! window into every session and held the one-game-at-a-time lock against
//! the owner (found live, 2026-09-01). Now `initialize`, `tools/list` and
//! `ping` are answered from the serve thread alone; the sandbox, the lock,
//! the window, audio and speech all wait for the first play request, and a
//! client that hangs up takes the game down with it.
//!
//! "Hangs up" is wider than stdin closing. On Windows the client's pipe can
//! stay open after the client is gone, and orphaned servers with a game up
//! held the lock against the next session until they were ended by hand
//! (owner, 2026-10-08). So the server also ends when stdout stops taking
//! replies and when the process that started it exits (`lifeline`), even in
//! the middle of a `wait`; and a new server refused the lock reads who holds
//! it (`holder`) and names that process rather than a bare "already running".

use std::sync::mpsc;

use crate::app::{App, PlayerInputFrame};
use crate::bindings::{key_saved_name, Action, KeyBindings};
use crate::states::base::{InputEvent, Key, Mods};

/// One `wait` may hold the wheel for at most this much real time.
const MAX_WAIT_SECONDS: f64 = 300.0;
/// A `pedal` hold may last at most this long: a pedal is a gesture, and a
/// held throttle for a minute is what `hold` is for.
const MAX_PEDAL_SECONDS: f64 = 30.0;
/// How long after a pedal lifts before its reply is written, so the ears
/// carry what the truck did with the input, not only the input.
const PEDAL_SETTLE_SECONDS: f64 = 0.5;
/// How long `status` waits for the readouts it asked for before replying.
const STATUS_SETTLE_SECONDS: f64 = 3.0;
/// Long enough for a screen read again on return to be heard.
const APP_EVENT_SETTLE_SECONDS: f64 = 2.0;
/// Frames between a K tap and reading what cruise captured, and after the
/// last dial tap before the reply: a tap is two frames, the drive answers
/// on the next.
const CRUISE_SETTLE_FRAMES: u32 = 8;
const CRUISE_REPLY_FRAMES: u32 = 30;
/// The dial is walked one mile per hour at a time (Ctrl with plus or
/// minus); no target is ever this far from what K captured.
const MAX_CRUISE_TAPS: i64 = 60;

/// The taps that walk the cruise dial from `set` to `wanted` the way a
/// player would, `true` for a Ctrl (one mile per hour) tap: a plain tap
/// whenever the fives grid does not overshoot, Ctrl taps for the rest.
/// Off the grid, 61 to 55 used to be six Ctrl taps and six spoken lines in
/// the transcript (Whitehorse to Tok drive, 2026-11-22); a player taps
/// twice, 60 then 55.
fn dial_taps(set: f64, wanted: f64, imperial: bool) -> Vec<bool> {
    use crate::states::driving_core::cruise_step_target_in;
    use ff_core::units::MILES_TO_KM;
    // Walked in the unit the player hears: in kilometers the dial steps
    // fives and ones of km/h, so a 100 sign is 100, not 62 mph read back
    // as 99 (border drive, 2026-11-22).
    let per_mph = if imperial { 1.0 } else { MILES_TO_KM };
    let shown = |mph: f64| mph * per_mph;
    let wanted = (wanted * per_mph).round();
    let direction: i32 = if wanted > shown(set) { 1 } else { -1 };
    let mut taps = Vec::new();
    let mut at = set;
    while (wanted - shown(at)).abs() >= 0.5 && taps.len() < MAX_CRUISE_TAPS as usize {
        let coarse = cruise_step_target_in(at, direction, false, imperial);
        let fits = if direction > 0 {
            shown(coarse) <= wanted + 0.01
        } else {
            shown(coarse) >= wanted - 0.01
        };
        let (fine, next) = if fits && (shown(coarse) - shown(at)).abs() > 0.01 {
            (false, coarse)
        } else {
            (true, cruise_step_target_in(at, direction, true, imperial))
        };
        if (shown(next) - shown(at)).abs() < 0.01 {
            break; // pinned at the dial's floor or ceiling
        }
        taps.push(fine);
        at = next;
    }
    taps
}

/// The volume buses for `observe`: each setting's level as the mix holds
/// it now, so a test can tell which row moved which sound.
fn mix_line(b: &crate::audio::Buses) -> String {
    format!(
        " Mix: master {:.2}, gameplay cues {:.2}, road noise {:.2}, road surface {:.2}, \
         weather {:.2}, outside {:.2}, engine {:.2}, music {:.2}, menu {:.2}, speech duck {:.2}.",
        b.master,
        b.sfx,
        b.road_noise,
        b.road,
        b.weather,
        b.outside,
        b.engine,
        b.music,
        b.ui,
        b.speech_duck
    )
}

#[cfg(test)]
mod dial_tests {
    use super::dial_taps;

    #[test]
    fn the_dial_walks_the_fives_first_like_a_player() {
        // 61 to 55: 60, then 55.
        assert_eq!(dial_taps(61.0, 55.0, true), vec![false, false]);
        // 30 to 55: five plain taps.
        assert_eq!(dial_taps(30.0, 55.0, true), vec![false; 5]);
        // 55 to 58: three Ctrl taps, no overshoot to 60.
        assert_eq!(dial_taps(55.0, 58.0, true), vec![true; 3]);
        // 62 to 70: 65, 70.
        assert_eq!(dial_taps(62.0, 70.0, true), vec![false, false]);
        assert!(dial_taps(55.0, 55.0, true).is_empty());
        // In kilometers: 97 km/h to a 100 sign is one plain tap to 100.
        let kmh = |v: f64| v / ff_core::units::MILES_TO_KM;
        assert_eq!(dial_taps(kmh(97.0), kmh(100.0), false), vec![false]);
        // 100 to 103 km/h: three Ctrl taps, no overshoot to 105.
        assert_eq!(dial_taps(kmh(100.0), kmh(103.0), false), vec![true; 3]);
    }
}

mod bed_levels;
mod ears;
mod fingers;
mod gestures;
mod holder;
mod lifeline;
mod protocol;
pub mod street_readout;
mod tilt;

pub use ears::{install_ears, Ears, SharedEars};
pub use holder::{judge, HolderRecord, HolderVerdict};
pub use lifeline::{
    parent_alive_check, pid_alive, spawn_watch, spawn_watch_with, Lifeline, ParentWatch,
};
pub use protocol::{build_command, serve_lines, serve_lines_with_lifeline};

use ears::{drain_ears, CAB_CUT_IN};
use protocol::{discover, serve};
// -- commands between the MCP thread and the game loop --------------------------------

/// What a key tool was asked to press: a key by name, or a driving control
/// by its shortcut id, resolved against the player's own table when the
/// loop runs it (so a sandbox with moved keys is driven the way its player
/// would drive it).
#[derive(Clone, Debug, PartialEq)]
pub enum KeySpec {
    Key { key: Key, text: Option<char> },
    Action(Action),
}

impl KeySpec {
    /// The key, its typed character, and the modifiers the chord carries.
    /// A control the keyboard does not have (the pad-only ones) is refused.
    pub fn resolve(&self, bindings: &KeyBindings) -> Result<(Key, Option<char>, Mods), String> {
        match self {
            KeySpec::Key { key, text } => Ok((*key, *text, Mods::NONE)),
            KeySpec::Action(action) => {
                let chord = bindings
                    .chords(*action)
                    .into_iter()
                    .next()
                    .ok_or_else(|| format!("{} has no keyboard key", action.label()))?;
                let text = key_saved_name(chord.key)
                    .filter(|name| name.chars().count() == 1)
                    .and_then(|name| name.chars().next());
                Ok((chord.key, text, chord.mods))
            }
        }
    }
}

pub enum Command {
    Press {
        key: KeySpec,
        mods: Mods,
        times: i64,
    },
    Hold {
        key: KeySpec,
    },
    Release {
        key: KeySpec,
    },
    /// Put the sandbox career in any situation and reopen the terminal on
    /// it (`playtest::scenario`). Scenario staging, not play.
    Scenario(Box<crate::playtest::scenario::Scenario>),
    Wait {
        seconds: f64,
    },
    /// Hold a key for a bounded stretch and let the LOOP release it. A
    /// hold-then-release through the client is a second or more of round
    /// trip, and at standard pacing that is twenty seconds of road: every
    /// throttle tap overshot the limit and every brake landed late (agent
    /// drive, 2026-09-02). Replies after the release with what was heard.
    Pedal {
        key: KeySpec,
        seconds: f64,
    },
    /// A touch gesture by name, through the same translator and dispatch
    /// the iPhone screen uses. A hold with `seconds` is lifted by the loop.
    Gesture {
        gesture: crate::touch::Gesture,
        seconds: Option<f64>,
        /// How far the finger travelled, in points, sent as it lifts the
        /// way the phone does while Practice gestures is open.
        length: Option<u16>,
    },
    IosCustomAction(crate::app::ios_actions::CustomAction),
    /// Raw finger events through the shared recognizer, each at its time
    /// from the call's start.
    Fingers {
        events: Vec<fingers::ScriptedFinger>,
    },
    /// Hold the phone at `degrees` from flat for `seconds`, or send no
    /// samples (`None`), then hold it at `then`, or where it was. It stands
    /// in for the motion sensor, as `gesture` stands in for the screen.
    Tilt {
        degrees: Option<f64>,
        seconds: f64,
        then: Option<f64>,
    },
    /// Run until a line carrying `text` is heard, or a menu opens, or the
    /// clock runs out -- whichever first. Replies with what was heard.
    WaitFor {
        text: Option<String>,
        menu: bool,
        seconds: f64,
    },
    /// Choose a menu row by (part of) its label: Home, Down to it, Enter.
    Select {
        label: String,
    },
    /// Engage adaptive cruise and walk the dial to a number, the posted
    /// limit, or off -- K and the Ctrl plus/minus taps a player would use.
    Cruise {
        target: CruiseTarget,
    },
    /// A phone app's lifecycle notification (`ff_core::app_lifecycle`),
    /// with the window focus change SDL sends beside it on iOS.
    AppEvent {
        event: ff_core::app_lifecycle::AppEvent,
    },
    /// The wheel's readouts in one call: speed, limit, grade, what is ahead,
    /// the route, the clock, fuel.
    Status,
    /// Hand the keyboard to the operator or take it back (see
    /// [`PlayerInputFrame::set_operator_keys`]).
    OperatorKeys {
        live: bool,
    },
    /// Freeze the world between tool calls, so time passes only inside
    /// `wait`, `pedal`, `wait_for` and the frames a call scripts.
    Lockstep {
        on: bool,
    },
    /// Start the key probe, or stop it and report (`app::key_probe`).
    KeyProbe {
        start: bool,
    },
    Listen,
    Screen,
    Menu,
    Observe,
    /// Fire a catalog hazard on the live drive by name (`Trip::stage_hazard`),
    /// so each kind can be driven on purpose.
    Hazard {
        name: String,
    },
    /// Act on the live drive's trains (`Trip::stage_train`).
    Train {
        action: String,
        signal: Option<String>,
        wait_s: Option<f64>,
    },
    /// Open a nod-off's reaction window on the live drive
    /// (`PlayerInputFrame::stage_nod`).
    Nod,
    /// Set the drivers-board duty clocks (`ff_core::online_duty`) where the
    /// player stands, without restaging anything.
    DutyClocks {
        quiet_s: Option<f64>,
        paused_s: Option<f64>,
        terminal_s: Option<f64>,
    },
    /// Force the simulated sky on the live drive and later ones
    /// (`PlayerInputFrame::force_weather`); `None` unlocks it.
    Weather {
        kind: Option<ff_core::sim::weather::WeatherKind>,
    },
    /// The hit is discovered on the serve thread (world data only) so the
    /// game loop never blocks on a search; the loop only builds the drive.
    StageHit {
        hit: Box<crate::playtest::road::Hit>,
        opts: Box<crate::playtest::road::RoadOptions>,
        found: usize,
        picked: usize,
        weather: Option<Option<ff_core::sim::weather::WeatherKind>>,
    },
    Quit,
}

/// Where the cruise tool is asked to put the dial.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CruiseTarget {
    Mph(f64),
    /// The limit enforcement is holding the truck to right now.
    Limit,
    Off,
}

type Reply = mpsc::Sender<Result<String, String>>;

/// What a deferred reply is waiting on.
enum Until {
    /// The clock alone.
    Elapsed,
    /// Any ear line carrying this (lower-cased) text, or the clock.
    Heard(String),
    /// A menu on screen, or the clock.
    Menu,
}

struct Waiting {
    remaining: f64,
    until: Until,
    /// Where in the ears the scan resumes.
    scanned: usize,
    /// True for `wait_for`: it also stops when the cab cuts in, and says
    /// when the clock, not the thing waited for, ended the wait. A blind
    /// wait_for drove past "Exit lane opening. Steer right into it." and
    /// missed the exit (agent drive, Dallas, 2026-09-25).
    reports_timeout: bool,
    /// True for `status`: the reply ends with the fatigue machines' state.
    fatigue_state: bool,
    /// Mirror glance active when `status` was called, before its 3 s readout
    /// settle window ticks past `MIRROR_GLANCE_DURATION_S` (2.5 s).
    initial_mirror_glance: Option<ff_core::sim::mirror_glance::MirrorGlance>,
    reply: Reply,
}

/// What the phone delivers for one app notification: on iOS SDL sends the
/// window's focus change beside the resign and the return, lost before the
/// app event and gained after it.
fn app_event_inputs(event: ff_core::app_lifecycle::AppEvent) -> Vec<InputEvent> {
    use ff_core::app_lifecycle::AppEvent;
    match event {
        AppEvent::WillResignActive => vec![InputEvent::WindowFocusLost, InputEvent::App(event)],
        AppEvent::DidBecomeActive => vec![InputEvent::App(event), InputEvent::WindowFocusGained],
        _ => vec![InputEvent::App(event)],
    }
}

/// The fatigue machines as `status` reports them, by their field names.
fn fatigue_state_line(
    o: &crate::app::DrivingObservation,
    mode: crate::touch::TouchMode,
    recognizer: &str,
    place: ff_core::app_lifecycle::AppLifecycle,
) -> String {
    let (timer, unit) = o.nod.timer();
    let lift = match o.lift_owed {
        Some((amount, due_in_h)) => format!("{amount:.1} due in {due_in_h:.2} h"),
        None => "none".to_string(),
    };
    let rest_call = o.rest_call.map_or("none", |state| state.key());
    let booth = o.booth_approach.map_or(String::new(), |(state, gap)| {
        use ff_core::sim::booth::BoothApproach;
        let phase = match state {
            BoothApproach::Ahead => "ahead",
            BoothApproach::Noticed => "noticed",
            BoothApproach::Reminded => "reminded",
            BoothApproach::Stopped => "stopped",
            BoothApproach::Ran => "ran",
            BoothApproach::Cleared => "cleared",
        };
        format!("; booth_approach {phase} ({gap:.3} mi)")
    });
    // The facility gate's stop, only while the trip has ended at a gate.
    let gate = o
        .gate
        .map_or(String::new(), |gate| format!("; gate {}", gate.key()));
    // Where the delivery leaves the road, while the highway still leads there.
    let arrival = o.arrival.map_or(String::new(), |(kind, at_mi)| {
        format!("; arrival {kind} at {at_mi:.1} mi")
    });
    // On a load with a co-driver: their shift and their minutes left.
    let co_driver = o.co_driver.map_or(String::new(), |(shift, left)| {
        let left = left.map_or("hours off".to_string(), |min| format!("{min:.0} min"));
        let rest = o.off_wheel_restart_rest_left.map_or(String::new(), |min| {
            format!("; off_wheel_restart_rest_left {min:.0} min")
        });
        let rules = o.off_wheel_rules.map_or(String::new(), |rules| {
            format!("; off_wheel_rules {}", rules.key())
        });
        let handback = o
            .co_driver_handback
            .as_deref()
            .map_or(String::new(), |reason| {
                format!("; co_driver_handback {reason}")
            });
        format!(
            "; co_driver_shift {}; co_driver_left {left}{rest}{rules}{handback}; parked_rest {}",
            shift.key(),
            o.parked_rest
        )
    });
    format!(
        "STATE: alertness {}; nod {} ({timer:.2} {unit}); nod_misses {}; lift_owed {lift}; \
         rest_call {rest_call}; runaway {}{gate}{arrival}{co_driver}; jake_zone {}; trains {}; touch_mode {}; recognizer {recognizer}; road_offer {}; \
         touch_clutch {}; lane {}; lane_push {}; window {}; wipers {}; fan {} ({}); glass {} ({:.2}, issue {}, frost {:.2}, fog {:.2}); outside {} ({}, {}); water {} (last water named: {}); bridge {}; road_surface {}, {}; \
         tire song {}; structure {}; chain_control {}; bond {}{booth}; full_night {}; chains {}; abs {}; drive_traction {}; climb {}; trailer_sway {}; mirror_glance {}; \
         predictive_cruise {}; assisted_lane_change {}; lane_keep_availability {}; driving_physics {}; town_pass {}; in_passed_town {}; chain_worker {}; chain_stop {}; chain_wear {:.3} at {:.2} mph; \
         air {:.1} psi; brake {:.2}{}; jake {}; turbo {}; driveline {}; weather_service {}; weather_station {}; weather_source {}; weather_check {}; local_area {}{}; app {}.",
        o.alertness.key(),
        o.nod.key(),
        o.nod.misses,
        o.runaway.key(),
        o.jake_zone,
        o.trains,
        mode.key(),
        o.road_offer.key(),
        o.touch_clutch.name(),
        o.lane,
        o.lane_push.key(),
        o.window.name(),
        o.wipers.name(),
        o.fan.name(),
        o.climate_mode.name(),
        o.glass.name(),
        o.clarity,
        o.glass_issue.name(),
        o.frost_level,
        o.fog_level,
        o.outside.name(),
        o.outside_bed,
        o.outside_temperature_c
            .map_or("seasons off".to_string(), |t| format!("{t:.1} C")),
        o.water.name(),
        o.river_named.as_deref().unwrap_or("none"),
        match &o.bridge {
            (state, Some((from, to))) => format!("{} (mile {from:.1} to {to:.1})", state.key()),
            (state, None) => state.key().to_string(),
        },
        o.road_surface.name(),
        o.road_surface.origin(),
        o.tire_song.describe(),
        o.structure
            .map_or("none".to_string(), |(kind, mi)| format!("{} {mi:.2} mi", kind.name())),
        o.chain_control.key(),
        o.bond.key(),
        o.full_night.key(),
        o.chains.key(),
        o.abs.label(),
        o.drive_traction.label(),
        o.climb.label(),
        o.trailer_sway.label(),
        o.mirror_glance.label(),
        o.predictive_cruise.key(),
        o.assisted_lane_change.key(),
        o.lane_keep_availability.key(),
        o.driving_physics.as_str(),
        o.town_pass.as_str(),
        o.in_passed_town,
        o.chain_worker.key(),
        o.chain_stop.map_or("none", |kind| kind.key()),
        o.chain_wear_pct,
        o.speed_mph,
        o.air_psi,
        o.brake,
        if o.cruise_snubbing { ", cruise snubbing" } else { "" },
        o.jake_stage,
        o.turbo.name(),
        o.driveline.key(),
        ff_core::sim::weather_service::service_key(o.weather_service),
        o.weather_station,
        o.weather_source,
        o.weather_check,
        o.local_area.0,
        if o.local_area.1.is_empty() {
            String::new()
        } else {
            format!(" ({})", o.local_area.1)
        },
        place.key()
    )
}

enum CruiseStage {
    /// Tap K if nothing is holding speed, then settle.
    Engage,
    /// Frames until the captured set point is read and the dial walked.
    Settle(u32),
    /// Frames until the reply, once the dial taps are scripted.
    Trim(u32),
}

struct CruisePlan {
    target: CruiseTarget,
    stage: CruiseStage,
    reply: Reply,
}

pub struct Request {
    command: Command,
    reply: Reply,
}

impl Request {
    pub fn command(&self) -> &Command {
        &self.command
    }

    /// Answer the tool call this request carries.
    pub fn answer(self, result: Result<String, String>) {
        let _ = self.reply.send(result);
    }

    #[doc(hidden)]
    pub fn for_test(command: Command, reply: Reply) -> Self {
        Self { command, reply }
    }
}

/// Block until the client asks for something only a running game can do.
/// `None` when the client hangs up first, or quits with no game up: the
/// handshake alone never boots a game, and an idle server still holds the
/// release executable open, so a quit ends the process either way and the
/// next build is not refused "access denied" (owner, 2026-09-22).
pub fn await_play_request(requests: &mpsc::Receiver<Request>) -> Option<Request> {
    await_play_request_for(requests, IDLE_SERVER_EXIT)
}

/// How long a server with no game waits for its first play request before
/// it ends. Every open agent session spawns its servers at startup and keeps
/// stdin open for as long as the session lives, so without a bound an idle
/// session anywhere on the machine holds the release executable and the
/// next build fails "access denied" (owner, 2026-10-08: "we always have this
/// issue"). The client spawns a fresh server at the next tool call.
pub const IDLE_SERVER_EXIT: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// [`await_play_request`] with the idle bound given: `None` as well when
/// `idle` passes with no request at all.
pub fn await_play_request_for(
    requests: &mpsc::Receiver<Request>,
    idle: std::time::Duration,
) -> Option<Request> {
    let request = requests.recv_timeout(idle).ok()?;
    if matches!(request.command, Command::Quit) {
        request.answer(Ok(
            "No game was running; the server has ended. The next tool call starts a fresh one."
                .to_string(),
        ));
        return None;
    }
    Some(request)
}

/// The per-frame policy servicing agent commands inside the real game loop.
pub struct AgentPolicy {
    requests: mpsc::Receiver<Request>,
    /// The request that woke the game, served on the first frame.
    pending: Option<Request>,
    ears: SharedEars,
    waiting: Option<Waiting>,
    /// Keys the agent is holding. Re-asserted every frame, because the
    /// focus-lost safety wipe (built for real keyboards) otherwise drops
    /// them whenever the operator's screen reader moves window focus --
    /// which on a working desktop is constantly. Found live: the agent's
    /// first throttle hold worked (window still focused from launch) and
    /// every later one silently died.
    held: Vec<Key>,
    /// A `pedal`: the key and the real seconds left before the loop lifts
    /// it. Asserted every frame like a hold; released here, never by the
    /// client.
    timed_hold: Option<(Key, f64)>,
    /// A `cruise` call in progress across frames.
    cruise_plan: Option<CruisePlan>,
    /// The touch screen's translator, the way `ios/ff_touch.m` feeds it.
    touch: crate::touch::TouchInput,
    /// A timed `gesture` hold: what lifts it, the real seconds left, and
    /// the length it reports as it lifts.
    gesture_lift: Option<(crate::touch::Gesture, f64, Option<u16>)>,
    /// A timed `tilt`: the real seconds left, and the pose after.
    tilt_hold: Option<(f64, f64)>,
    /// The `fingers` tool's recognizer, clock and events still to come.
    fingers: fingers::FingerPlay,
    /// Key events scripted frame by frame, front first. A tap is two
    /// frames -- down, then up -- because the held-key tracker reads a
    /// press and release inside ONE frame as a screen reader's re-injected
    /// pair and holds the key for the repeat delay (half a second): a
    /// tapped brake became the reverse-selection hold and a tapped P
    /// toggled the parking brake against the approach assist (found live,
    /// 2026-09-01). No finger taps inside a frame, so the agent must not.
    scripted: std::collections::VecDeque<Vec<InputEvent>>,
    /// The world waits while no call is working. A client round trip is a
    /// second or two of thinking, and with lane keeping off at highway speed
    /// that is the truck across half a lane before the answer to a cue
    /// lands (agent drive, 2026-09-23): every correction arrived late
    /// whatever the guide said. Off by default, so an owner driving
    /// alongside with operator keys keeps a live road.
    lockstep: bool,
    quit: bool,
    lifeline: Lifeline,
}

impl AgentPolicy {
    fn next_request(&mut self) -> Result<Request, mpsc::TryRecvError> {
        match self.pending.take() {
            Some(request) => Ok(request),
            None => self.requests.try_recv(),
        }
    }

    /// Script a finger tap: down on one frame, up on the next.
    fn tap(&mut self, key: Key, text: Option<char>, mods: Mods) {
        self.scripted.push_back(vec![InputEvent::KeyDown {
            key,
            mods,
            text,
            repeat: false,
        }]);
        self.scripted
            .push_back(vec![InputEvent::KeyUp { key, mods }]);
    }

    /// Park a reply until the clock, a line, or a menu releases it.
    fn wait_until(&mut self, seconds: f64, until: Until, reports_timeout: bool, reply: Reply) {
        // Scanned from the start of the unreported ears, not from the
        // moment the call arrived: the line waited for is often spoken
        // during the round trip that follows the key that caused it (a
        // menu row after Enter), and a wait that began scanning after it
        // ran its whole clock out and then reported the line anyway
        // (first live use, 2026-09-02).
        self.waiting = Some(Waiting {
            remaining: seconds.clamp(0.05, MAX_WAIT_SECONDS),
            until,
            scanned: 0,
            reports_timeout,
            fatigue_state: false,
            initial_mirror_glance: None,
            reply,
        });
    }

    /// The cruise tool's frame: K, then read what it captured, then walk
    /// the dial, then answer with what was heard.
    fn advance_cruise_plan(&mut self, input: &mut PlayerInputFrame<'_>) {
        let Some(mut plan) = self.cruise_plan.take() else {
            return;
        };
        let Some(observed) = input.driving_observation() else {
            let _ = plan.reply.send(Err(
                "Not at the wheel: cruise needs the drive on screen.".to_string()
            ));
            return;
        };
        let holding = observed.cruise_set_mph.is_some() || observed.keeper_mph.is_some();
        match plan.stage {
            CruiseStage::Engage => {
                if plan.target == CruiseTarget::Off {
                    if holding {
                        self.tap(Key::K, Some('k'), Mods::NONE);
                    }
                    let _ = plan.reply.send(Ok(if holding {
                        "Cancelling with K. Wait a moment, then listen.".to_string()
                    } else {
                        "Nothing was holding speed; cruise is already off.".to_string()
                    }));
                    return;
                }
                if !holding {
                    self.tap(Key::K, Some('k'), Mods::NONE);
                    plan.stage = CruiseStage::Settle(CRUISE_SETTLE_FRAMES);
                } else {
                    plan.stage = CruiseStage::Settle(0);
                }
            }
            CruiseStage::Settle(0) => {
                let Some(set) = observed.cruise_set_mph else {
                    let _ = plan.reply.send(Ok(if observed.keeper_mph.is_some() {
                        format!(
                            "Low-speed cruise has this zone, so open-road cruise is not \
                             available here; the dial is not walked.\n{}",
                            drain_ears(&self.ears)
                        )
                    } else {
                        format!(
                            "Cruise did not engage; listen for why (engine, air, \
                             speed, or the zone).\n{}",
                            drain_ears(&self.ears)
                        )
                    }));
                    return;
                };
                let wanted = match plan.target {
                    CruiseTarget::Mph(mph) => Some(mph),
                    CruiseTarget::Limit => observed.speed_limit_mph,
                    CruiseTarget::Off => None,
                };
                let Some(wanted) = wanted else {
                    let _ = plan.reply.send(Ok(format!(
                        "Cruise is set at {set:.0}; no posted limit has been read yet, so \
                         the dial was left there.\n{}",
                        drain_ears(&self.ears)
                    )));
                    return;
                };
                // Walk the dial the way a player would: a plain tap whenever
                // the fives grid does not overshoot, Ctrl taps for the rest.
                // Off the grid, 61 to 55 used to be six Ctrl taps and six
                // spoken lines in the transcript (Whitehorse to Tok drive,
                // 2026-11-22); a player taps twice, 60 then 55.
                let key = if wanted > set { Key::Plus } else { Key::Minus };
                let text = Some(if wanted > set { '+' } else { '-' });
                let fine = Mods {
                    ctrl: true,
                    ..Mods::NONE
                };
                let mut taps = 0u32;
                for fine_tap in dial_taps(set, wanted, observed.imperial) {
                    self.tap(key, text, if fine_tap { fine } else { Mods::NONE });
                    taps += 1;
                }
                plan.stage = CruiseStage::Trim(taps * 2 + CRUISE_REPLY_FRAMES);
            }
            CruiseStage::Settle(frames) => plan.stage = CruiseStage::Settle(frames - 1),
            CruiseStage::Trim(0) => {
                let _ = plan.reply.send(Ok(drain_ears(&self.ears)));
                return;
            }
            CruiseStage::Trim(frames) => plan.stage = CruiseStage::Trim(frames - 1),
        }
        self.cruise_plan = Some(plan);
    }

    /// One frame. Returns false to end the game loop.
    pub fn step(&mut self, input: &mut PlayerInputFrame<'_>, dt: f64) -> bool {
        if self.quit {
            return false;
        }
        if self.lifeline.is_cut() {
            eprintln!(
                "The MCP client is gone; {}.",
                self.lifeline
                    .reason()
                    .unwrap_or_else(|| "the game is quitting".to_string())
            );
            let error = Err("The MCP client is gone; the game is quitting.".to_string());
            if let Some(waiting) = self.waiting.take() {
                let _ = waiting.reply.send(error.clone());
            }
            if let Some(plan) = self.cruise_plan.take() {
                let _ = plan.reply.send(error);
            }
            for key in self.held.drain(..) {
                input.queue_player_input(InputEvent::KeyUp {
                    key,
                    mods: Mods::NONE,
                });
            }
            if let Some((key, _)) = self.timed_hold.take() {
                input.queue_player_input(InputEvent::KeyUp {
                    key,
                    mods: Mods::NONE,
                });
            }
            self.release_touch(input);
            self.quit = true;
            return false;
        }
        for key in &self.held {
            input.assert_held(*key);
        }
        self.advance_touch(input, dt);
        self.advance_fingers(input, dt);
        self.hold_phone(input);
        self.advance_tilt(input, dt);
        if let Some((key, remaining)) = self.timed_hold.take() {
            let remaining = remaining - dt;
            if remaining > 0.0 {
                input.assert_held(key);
                self.timed_hold = Some((key, remaining));
            } else {
                input.queue_player_input(InputEvent::KeyUp {
                    key,
                    mods: Mods::NONE,
                });
            }
        }
        if let Some(frame) = self.scripted.pop_front() {
            for event in frame {
                input.queue_player_input(event);
            }
        }
        self.advance_cruise_plan(input);
        if let Some(mut waiting) = self.waiting.take() {
            waiting.remaining -= dt;
            let out_of_time = waiting.remaining <= 0.0;
            let (heard, cut_in) = {
                let ears = self.ears.borrow();
                let fresh = &ears.lines[waiting.scanned.min(ears.lines.len())..];
                let heard = match &waiting.until {
                    Until::Heard(needle) => fresh
                        .iter()
                        .any(|line| line.to_lowercase().contains(needle.as_str())),
                    _ => false,
                };
                let cut_in =
                    waiting.reports_timeout && fresh.iter().any(|l| l.starts_with(CAB_CUT_IN));
                waiting.scanned = ears.lines.len();
                (heard, cut_in)
            };
            let arrived = match &waiting.until {
                Until::Elapsed => false,
                Until::Heard(_) => heard,
                Until::Menu => input.menu_rows().is_some(),
            };
            if !(arrived || cut_in || out_of_time) {
                self.waiting = Some(waiting);
                return true;
            }
            let mut text = drain_ears(&self.ears);
            if !arrived && waiting.reports_timeout && !matches!(waiting.until, Until::Elapsed) {
                text.push_str(if cut_in {
                    "\n(the cab cut in before that arrived)"
                } else {
                    "\n(the clock ran out before that arrived)"
                });
            }
            if waiting.fatigue_state {
                text.push('\n');
                let mode = input.touch_mode();
                let place = input.app_lifecycle();
                match input.driving_observation() {
                    Some(mut o) => {
                        if let Some(glance) = waiting.initial_mirror_glance {
                            if matches!(
                                o.mirror_glance,
                                ff_core::sim::mirror_glance::MirrorGlance::Forward
                            ) {
                                o.mirror_glance = glance;
                            }
                        }
                        let line = fatigue_state_line(&o, mode, self.fingers.phase_key(), place);
                        let line = line.strip_suffix('.').unwrap_or(&line);
                        text.push_str(&format!("{line}{}.", input.country_words_state()));
                    }
                    None => text.push_str(&format!(
                        "STATE: touch_mode {}; recognizer {}{}; app {}{}.",
                        mode.key(),
                        self.fingers.phase_key(),
                        input.dispatch_board_state().unwrap_or_default(),
                        place.key(),
                        input.country_words_state()
                    )),
                }
                text.push_str(&format!("\nTILT: {}.", input.tilt_status()));
                text.push_str(&format!(
                    "\nTOGGLE PEDALS: {}.",
                    input.toggle_pedal_status()
                ));
                let moved = input.bindings().touch_saved();
                text.push_str(&format!(
                    "\nTOUCH BINDINGS: {}.",
                    if moved.is_empty() { "defaults" } else { &moved }
                ));
                let moved = input.bindings().menu_saved();
                text.push_str(&format!(
                    "\nTOUCH MENU BINDINGS: {}.",
                    if moved.is_empty() { "defaults" } else { &moved }
                ));
                text.push_str(&format!(
                    "\nTOUCH HOLDS: {}.",
                    input.touch_holds().describe()
                ));
                let (choice, main, event) = input.speech_state();
                text.push_str(&format!(
                    "\nCLOUD RESUME: {:?}.",
                    input.cloud_resume_state()
                ));
                text.push_str(&format!(
                    "\nSPEECH: main_backend {choice}; main {main}; event {event}."
                ));
                text.push_str(&format!("\nUNITS: {}.", input.units_state()));
                text.push_str(&format!("\nINPUT: {}.", input.input_state()));
                text.push_str(&format!("\nNEWSPAPER: {}.", input.newspaper_state()));
                text.push_str(&format!("\nRADIO PACKS: {}.", input.radio_packs_state()));
                if let Some(landing) = input.radio_landing_state() {
                    text.push_str(&format!("\nRADIO LANDING: {landing}."));
                }
                text.push_str(&format!("\nBUSINESS: {}.", input.business_state()));
                text.push_str(&format!("\nHOURS: {}.", input.hours_state()));
                text.push_str(&format!("\nSLICK ROAD: {}.", input.slick_road_state()));
                text.push_str(&format!("\nFERRY: {}.", input.ferry_state()));
                if let Some(load) = input.ferry_load_state() {
                    text.push_str(&format!("\nFERRY LOAD: {load}."));
                }
                text.push_str(&format!("\nCARRYOVER: {}.", input.carryover_state()));
                text.push_str(&format!(
                    "\nHOME TIME: {}.",
                    input.carrier_home_time_state()
                ));
                text.push_str(&format!("\nDUTY: {}.", input.duty_state()));
            }
            let _ = waiting.reply.send(Ok(text));
        }
        loop {
            let request = match self.next_request() {
                Ok(request) => request,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    // The client hung up (stdin closed): nobody is left to
                    // play, and an idle game would hold the one-game-at-a-
                    // time lock against the operator until they found it.
                    eprintln!("The MCP client is gone; quitting the game.");
                    self.quit = true;
                    return false;
                }
            };
            let reply = request.reply;
            match request.command {
                Command::Press { key, mods, times } => {
                    let (key, text, chord_mods) = match key.resolve(input.bindings()) {
                        Ok(resolved) => resolved,
                        Err(text) => {
                            let _ = reply.send(Err(text));
                            continue;
                        }
                    };
                    let mods = Mods {
                        shift: mods.shift || chord_mods.shift,
                        ctrl: mods.ctrl || chord_mods.ctrl,
                        alt: mods.alt || chord_mods.alt,
                    };
                    for _ in 0..times.clamp(1, 50) {
                        self.scripted.push_back(vec![InputEvent::KeyDown {
                            key,
                            mods,
                            text,
                            repeat: false,
                        }]);
                        self.scripted
                            .push_back(vec![InputEvent::KeyUp { key, mods }]);
                    }
                    let _ = reply.send(Ok(
                        "pressed. Wait a moment (wait tool) then listen; the game \
                         speaks on its own time."
                            .to_string(),
                    ));
                }
                Command::Hold { key } => {
                    let (key, text, _) = match key.resolve(input.bindings()) {
                        Ok(resolved) => resolved,
                        Err(text) => {
                            let _ = reply.send(Err(text));
                            continue;
                        }
                    };
                    if !self.held.contains(&key) {
                        self.held.push(key);
                    }
                    input.queue_player_input(InputEvent::KeyDown {
                        key,
                        mods: Mods::NONE,
                        text,
                        repeat: false,
                    });
                    let _ = reply.send(Ok("held down.".to_string()));
                }
                Command::Release { key } => {
                    let (key, _, _) = match key.resolve(input.bindings()) {
                        Ok(resolved) => resolved,
                        Err(text) => {
                            let _ = reply.send(Err(text));
                            continue;
                        }
                    };
                    self.held.retain(|held| *held != key);
                    input.queue_player_input(InputEvent::KeyUp {
                        key,
                        mods: Mods::NONE,
                    });
                    let _ = reply.send(Ok("released.".to_string()));
                }
                Command::Wait { seconds } => {
                    // Replied when the time has really passed; only one wait
                    // can be in flight because the MCP thread blocks on it.
                    self.wait_until(seconds, Until::Elapsed, false, reply);
                    break;
                }
                Command::Pedal { key, seconds } => {
                    let (key, text, _) = match key.resolve(input.bindings()) {
                        Ok(resolved) => resolved,
                        Err(text) => {
                            let _ = reply.send(Err(text));
                            continue;
                        }
                    };
                    if self.timed_hold.is_some() {
                        let _ = reply.send(Err(
                            "A pedal is already down; its reply arrives when it lifts.".to_string(),
                        ));
                        continue;
                    }
                    // A client hold of the same key would fight the release.
                    self.held.retain(|held| *held != key);
                    input.queue_player_input(InputEvent::KeyDown {
                        key,
                        mods: Mods::NONE,
                        text,
                        repeat: false,
                    });
                    let seconds = seconds.clamp(0.05, MAX_PEDAL_SECONDS);
                    self.timed_hold = Some((key, seconds));
                    self.wait_until(seconds + PEDAL_SETTLE_SECONDS, Until::Elapsed, false, reply);
                    break;
                }
                Command::Gesture {
                    gesture,
                    seconds,
                    length,
                } => {
                    if self.send_gesture(gesture, seconds, length, reply) {
                        break;
                    }
                }
                Command::IosCustomAction(action) => {
                    input.queue_player_input(InputEvent::IosCustomAction(action));
                    self.wait_until(PEDAL_SETTLE_SECONDS, Until::Elapsed, false, reply);
                    break;
                }
                Command::Fingers { events } => {
                    if self.send_fingers(events, reply) {
                        break;
                    }
                }
                Command::Tilt {
                    degrees,
                    seconds,
                    then,
                } => {
                    if self.send_tilt(input, degrees, seconds, then, reply) {
                        break;
                    }
                }
                Command::WaitFor {
                    text,
                    menu,
                    seconds,
                } => {
                    let until = if menu {
                        Until::Menu
                    } else {
                        match text {
                            Some(text) => Until::Heard(text.to_lowercase()),
                            None => Until::Elapsed,
                        }
                    };
                    self.wait_until(seconds, until, true, reply);
                    break;
                }
                Command::Select { label } => {
                    let _ = reply.send(match input.menu_rows() {
                        None => Err("No menu is on screen right now.".to_string()),
                        Some((labels, _focus)) => {
                            let needle = label.to_lowercase();
                            match labels
                                .iter()
                                .position(|row| row.to_lowercase().contains(&needle))
                            {
                                None => Err(format!(
                                    "No row carries {label:?}. The rows are:\n{}",
                                    labels
                                        .iter()
                                        .enumerate()
                                        .map(|(i, row)| format!("{}. {row}", i + 1))
                                        .collect::<Vec<_>>()
                                        .join("\n")
                                )),
                                Some(index) => {
                                    // Home first, so the focus row never matters.
                                    self.tap(Key::Home, None, Mods::NONE);
                                    for _ in 0..index {
                                        self.tap(Key::Down, None, Mods::NONE);
                                    }
                                    self.tap(Key::Return, None, Mods::NONE);
                                    Ok(format!(
                                        "Selecting row {}: {}. Wait a moment, then listen.",
                                        index + 1,
                                        labels[index]
                                    ))
                                }
                            }
                        }
                    });
                }
                Command::Cruise { target } => {
                    if self.cruise_plan.is_some() {
                        let _ =
                            reply.send(Err("A cruise call is still walking the dial.".to_string()));
                        continue;
                    }
                    self.cruise_plan = Some(CruisePlan {
                        target,
                        stage: CruiseStage::Engage,
                        reply,
                    });
                    break;
                }
                Command::AppEvent { event } => {
                    for queued in app_event_inputs(event) {
                        input.queue_player_input(queued);
                    }
                    self.wait_until(APP_EVENT_SETTLE_SECONDS, Until::Elapsed, false, reply);
                    break;
                }
                Command::Status => {
                    // On the dispatch board the readout keys are menu keys
                    // (Space accepts, letters jump), so nothing is pressed
                    // and the STATE line is the whole answer.
                    // Any other menu takes them as menu keys too: at the
                    // ferry terminal Space boarded the ship.
                    let keys: &[(Key, Option<char>)] =
                        if input.dispatch_board_state().is_some() || input.menu_rows().is_some() {
                            &[]
                        } else {
                            &[
                                (Key::Space, None),
                                (Key::S, Some('s')),
                                (Key::G, Some('g')),
                                (Key::U, Some('u')),
                                (Key::R, Some('r')),
                                (Key::C, Some('c')),
                                (Key::F, Some('f')),
                            ]
                        };
                    for &(key, text) in keys {
                        self.tap(key, text, Mods::NONE);
                    }
                    let initial_mirror_glance = input
                        .driving_observation()
                        .map(|o| o.mirror_glance)
                        .filter(|g| {
                            !matches!(g, ff_core::sim::mirror_glance::MirrorGlance::Forward)
                        });
                    self.wait_until(STATUS_SETTLE_SECONDS, Until::Elapsed, false, reply);
                    if let Some(waiting) = self.waiting.as_mut() {
                        waiting.fatigue_state = true;
                        waiting.initial_mirror_glance = initial_mirror_glance;
                    }
                    break;
                }
                Command::Listen => {
                    let _ = reply.send(Ok(drain_ears(&self.ears)));
                }
                Command::Screen => {
                    let _ = reply.send(Ok(input.screen_lines().join("\n")));
                }
                Command::Menu => {
                    let _ = reply.send(match input.menu_rows() {
                        Some((labels, focus)) => Ok(labels
                            .iter()
                            .enumerate()
                            .map(|(i, label)| {
                                let marker = if i == focus { " (focused)" } else { "" };
                                format!("{}. {label}{marker}", i + 1)
                            })
                            .collect::<Vec<_>>()
                            .join("\n")),
                        None => Err("No menu is on screen right now. If you are at the wheel, \
                             the driving keys and spoken readouts are the interface."
                            .to_string()),
                    });
                }
                Command::Observe => {
                    let mix = input.audio_mix().map_or(String::new(), |b| mix_line(&b));
                    let _ = reply.send(Ok(match input.driving_observation() {
                        Some(o) => {
                            let cattle = o.livestock.map_or(String::new(), |l| {
                                format!(
                                    " Cattle: {} head, phase {}, footing {}, limit {}, hours \
                                     {}, heat {}, {:.1} hours aboard.",
                                    l.head,
                                    l.phase.key(),
                                    l.footing.key(),
                                    l.limit.key(),
                                    l.exemption.key(),
                                    l.heat.key(),
                                    l.hours_aboard
                                )
                            });
                            let street = o
                                .street
                                .as_ref()
                                .map_or(String::new(), |line| format!(" {line}"));
                            let rear =
                                o.rear_trailer
                                    .map_or(String::new(), |(swing, whip, eased)| {
                                        format!(
                                    "Rear trailer: swing {swing:.3} g, whips at {whip:.3} g, \
                                     steer eased: {eased}. "
                                )
                                    });
                            format!(
                                "INSPECTOR (ground truth, not ears): mile {:.2}. Speed {:.0} mph, \
                             limit {}. Air ready: {}. Parking brake: {}. Speed control armed: \
                             {}. Keeper: {}. Cruise: {}. Clock: x{:.1}, {}. Hazard active: {}. Pull-over active: \
                             {}. Off pavement: {}. Truck damage: {:.0}%. Cargo damage: \
                             {:.0}%. Engine: {:.0} rpm, gear {}, throttle {:.2}, sound load \
                             {:.2}. Wheels: {:.1} mph, grade {:+.2}%, grip {:.3}, drive {:.0} N \
                             of {:.0} N, resisting {:.0} N. {rear}{}{cattle}{street}{mix}",
                                o.position_mi,
                                o.speed_mph,
                                o.speed_limit_mph.map_or("not read yet".to_string(), |mph| {
                                    if o.town_limit_assumed {
                                        format!("{mph:.0} (assumed town limit)")
                                    } else {
                                        format!("{mph:.0}")
                                    }
                                }),
                                o.air_ready,
                                o.parking_brake,
                                o.speed_control_armed,
                                o.keeper_mph.map_or("off".to_string(), |mph| format!(
                                    "holding {mph:.0}, following traffic: {}",
                                    o.keeper_following
                                )),
                                o.cruise_set_mph
                                    .map_or("off".to_string(), |mph| format!("set {mph:.0}")),
                                o.time_scale,
                                o.traffic_clock,
                                o.hazard_active,
                                o.pull_over_active,
                                o.off_pavement,
                                o.truck_damage_pct,
                                o.cargo_damage_pct,
                                o.engine.rpm,
                                o.engine.gear,
                                o.engine.throttle,
                                o.engine.sound_load,
                                o.engine.speed_mph,
                                o.engine.grade * 100.0,
                                o.engine.grip,
                                o.engine.drive_force_n,
                                o.engine.traction_limit_n,
                                o.engine.resistance_n,
                                fatigue_state_line(
                                    &o,
                                    input.touch_mode(),
                                    self.fingers.phase_key(),
                                    input.app_lifecycle()
                                ),
                            )
                        }
                        None => {
                            format!("INSPECTOR: not at the wheel (a menu or stop screen is up).{mix}")
                        }
                    }));
                }
                Command::Hazard { name } => {
                    let _ = reply.send(input.stage_hazard(&name));
                }
                Command::Train {
                    action,
                    signal,
                    wait_s,
                } => {
                    let _ = reply.send(input.stage_train(&action, signal.as_deref(), wait_s));
                }
                Command::DutyClocks {
                    quiet_s,
                    paused_s,
                    terminal_s,
                } => {
                    let line = input.set_duty_clocks(quiet_s, paused_s, terminal_s);
                    let _ = reply.send(Ok(format!("DUTY: {line}.")));
                }
                Command::Nod => {
                    let _ = reply.send(input.stage_nod());
                }
                Command::Weather { kind } => {
                    let _ = reply.send(Ok(input.force_weather(kind)));
                }
                Command::StageHit {
                    hit,
                    opts,
                    found,
                    picked,
                    weather,
                } => {
                    if let Some(kind) = weather {
                        input.force_weather(kind);
                    }
                    // Dropping into a fresh drive: whatever the agent was
                    // holding belongs to the old screen.
                    self.held.clear();
                    self.timed_hold = None;
                    let _ = reply.send(
                        input
                            .stage_road_hit(&hit, &opts)
                            .map(|text| format!("({found} match(es), took {picked}) {text}")),
                    );
                }
                Command::Scenario(scenario) => {
                    // A new situation: whatever the agent was holding belongs
                    // to the old screen, the same as a staged drive.
                    self.held.clear();
                    self.timed_hold = None;
                    let _ = reply.send(input.stage_scenario(&scenario));
                }
                Command::OperatorKeys { live } => {
                    let _ = reply.send(Ok(input.set_operator_keys(live)));
                }
                Command::Lockstep { on } => {
                    self.lockstep = on;
                    let _ = reply.send(Ok(protocol::lockstep_reply(on)));
                }
                Command::KeyProbe { start } => {
                    let _ = reply.send(Ok(input.key_probe(start)));
                }
                Command::Quit => {
                    let _ = reply.send(Ok("Quitting the game.".to_string()));
                    self.quit = true;
                    return false;
                }
            }
        }
        let working = self.waiting.is_some()
            || self.timed_hold.is_some()
            || self.gesture_lift.is_some()
            || self.tilt_hold.is_some()
            || self.fingers.playing()
            || self.cruise_plan.is_some()
            || !self.scripted.is_empty();
        if self.lockstep && !working {
            input.hold_world();
        }
        true
    }
}

/// A drive to boot the session straight into, skipping every menu.
pub struct LaunchAt {
    pub feature: String,
    pub origin: Option<String>,
    pub destination: Option<String>,
    pub seed: i64,
}

/// Build the policy over the receiver the MCP thread feeds. `first` is the
/// request that woke the game; it is served on the first frame, once the
/// title screen (or the staged drive) exists to receive it.
pub fn policy(
    ears: SharedEars,
    requests: mpsc::Receiver<Request>,
    first: Option<Request>,
) -> AgentPolicy {
    policy_with_lifeline(ears, requests, first, Lifeline::new())
}

/// Build a policy that stops immediately when this MCP client's lifeline is cut.
pub fn policy_with_lifeline(
    ears: SharedEars,
    requests: mpsc::Receiver<Request>,
    first: Option<Request>,
    lifeline: Lifeline,
) -> AgentPolicy {
    AgentPolicy {
        requests,
        pending: first,
        ears,
        waiting: None,
        held: Vec::new(),
        timed_hold: None,
        cruise_plan: None,
        touch: crate::touch::TouchInput::new(),
        gesture_lift: None,
        tilt_hold: None,
        fingers: fingers::FingerPlay::default(),
        scripted: std::collections::VecDeque::new(),
        lockstep: false,
        quit: false,
        lifeline,
    }
}

/// Where the sandbox's road journal keeps what it queued, for an agent to
/// read a delivery's payload after a drive.
pub const JOURNAL_CAPTURE_FILE: &str = "journal-capture.json";

/// The road journal in the sandbox: events are queued as a signed-in game
/// queues them, so a drive can be checked against the payload, and nothing
/// is ever sent. The identity is a placeholder no site knows, and the
/// transport refuses every call before anything reaches the network.
fn journal_capture(dir: &std::path::Path) -> crate::online_journal::JournalOutbox {
    use crate::net::{NetError, SharedTransport};
    let never_sends: SharedTransport = std::sync::Arc::new(crate::net::testing::ClosureTransport(
        |_url: &str,
         _payload: Option<&serde_json::Value>,
         _headers: &[(String, String)],
         _method: Option<&str>| {
            Err(NetError::Connection(
                "the agent sandbox never posts".to_string(),
            ))
        },
    ));
    crate::online_journal::JournalOutbox::with(
        Some(crate::online_presence::OnlineIdentity::new(
            "agent-sandbox",
            "ffd_agent_sandbox_placeholder",
        )),
        true,
        &dir.join(JOURNAL_CAPTURE_FILE),
        never_sends,
        ff_core::sim::real_traffic::wall_clock(),
    )
}

/// The whole `--agent-server` mode: sandbox, real game, MCP on stdio.
/// With `launch`, the session boots straight into a staged drive at the
/// found feature -- no menu ever exists. With `operator_keys`, the window
/// stays up and the operator's keyboard reaches the game, so a human can
/// take the wheel alongside the agent; off, the keys are dropped at the
/// door (see [`run_with_staged`]).
pub fn run(reset: bool, launch: Option<LaunchAt>, operator_keys: bool, staging: bool) -> i32 {
    // Discover BEFORE the window opens: pure world data, and a failed
    // search should refuse cleanly rather than boot a game.
    let staged = match launch {
        None => None,
        Some(at) => match discover(
            &at.feature,
            at.origin,
            at.destination,
            at.seed,
            1,
            None,
            None,
        ) {
            Ok((hit, opts, found, _)) => {
                eprintln!("Launching at ({found} match(es)): {}", hit.describe());
                Some((hit, opts))
            }
            Err(refusal) => {
                eprintln!("{refusal}");
                return 1;
            }
        },
    };
    run_with_staged(reset, staged, operator_keys, staging)
}

fn run_with_staged(
    reset: bool,
    staged: Option<(
        crate::playtest::road::Hit,
        crate::playtest::road::RoadOptions,
    )>,
    operator_keys: bool,
    staging: bool,
) -> i32 {
    use crate::playtest::sandbox;
    let (requests, rx) = mpsc::channel();
    let lifeline = Lifeline::new();
    let serve_lifeline = lifeline.clone();
    let serve_requests = requests.clone();
    let server = std::thread::spawn(move || serve(serve_requests, serve_lifeline));
    let _watch = spawn_watch(
        lifeline.clone(),
        requests.clone(),
        parent_alive_check(),
        std::time::Duration::from_secs(1),
    );
    drop(requests);
    eprintln!("MCP serving on stdio; the game boots at the first play request.");
    let mut staged = staged;
    loop {
        // Only a play request boots anything. A client that asked for the
        // tool list and hung up gets its answers and never a game window.
        let Some(first) = await_play_request(&rx) else {
            lifeline.cut("the server is ending without a game");
            finish_serving(&server);
            return 0;
        };
        let (mut app, mut guard) = match boot(reset, staging) {
            Ok(booted) => booted,
            Err(text) => {
                // Answered, not fatal: "already running" clears when the
                // human quits, and the next call tries again.
                eprintln!("{text}");
                first.answer(Err(text));
                if lifeline.is_cut() {
                    finish_serving(&server);
                    return 0;
                }
                continue;
            }
        };
        // Never let the operator's keyboard land in the game: a focused
        // game window turns their typing elsewhere into truck inputs -- and
        // minimizing alone did not hold (the owner's typing in the next
        // window arrived as readouts mid-run, 2026-09-01), so the keys are
        // dropped at the door as well. `--operator-keys` is the owner's
        // opt-in to play alongside the agent (asked for 2026-09-11): the
        // window stays up and every key counts, so the keyboard belongs to
        // the game for the whole session. Restoring shows a window the
        // launcher's STARTUPINFO kept hidden (the desktop app spawns MCP
        // servers that way) and gives it focus.
        if operator_keys {
            app.restore_window();
            eprintln!("Operator keys are live: the keyboard reaches the game.");
        } else {
            app.minimize_window();
            app.ignore_operator_keys();
        }
        if let Some((hit, opts)) = staged.take() {
            // The staged drive IS the first screen, exactly as the road
            // launcher does it; quitting reaches the real main menu.
            app.set_initial_state(Box::new(move |ctx| {
                let (driving, _start_mi) = crate::playtest::road::build_driving(ctx, &hit, &opts);
                crate::app::share(driving)
            }));
        }
        let ears = install_ears(&mut app);
        let mut policy = policy_with_lifeline(ears, rx, Some(first), lifeline.clone());
        eprintln!("Game up; it speaks aloud while the agent plays.");
        app.run_with_player_input(None, |input, dt| policy.step(input, dt));
        lifeline.cut("the game has ended");
        guard.release();
        sandbox::close_session();
        holder::remove_if_ours(&holder::path(), std::process::id());
        finish_serving(&server);
        return 0;
    }
}

/// Give the stdio thread a bounded moment to write the last reply (the
/// quit's own answer) before the process exits under it. It returns by
/// itself after a quit or when stdin closes; a human quitting from the menu
/// leaves it blocked on stdin, which the bound covers.
fn finish_serving(server: &std::thread::JoinHandle<()>) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !server.is_finished() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    eprintln!("MCP server exiting.");
}

/// Everything a running game needs, in the order it can be refused:
/// the sandbox prepared and audited, the one-game-at-a-time lock, the
/// session file for the watcher, then the real window, audio and speech.
/// An error leaves nothing held, so the next play request can try again.
fn boot(
    reset: bool,
    staging: bool,
) -> Result<(App, crate::single_instance::SingleInstanceGuard), String> {
    use crate::playtest::sandbox;
    let source = sandbox::real_saves();
    let dir = if staging {
        sandbox::staging_sandbox()
    } else {
        sandbox::default_sandbox()
    };
    if staging {
        sandbox::prepare_staging(&dir, reset, &source)
            .map_err(|e| format!("Could not prepare the staging agent session: {e}"))?;
        eprintln!(
            "STAGING: this session's own driver backs up to {}; connect it from the \
             Online menu the first time.",
            sandbox::STAGING_URL
        );
    } else {
        sandbox::prepare(&dir, reset, true, &source)
            .map_err(|e| format!("Could not prepare the agent sandbox: {e}"))?;
    }
    let problems = if staging {
        Vec::new()
    } else {
        sandbox::audit(&dir)
    };
    if !problems.is_empty() {
        return Err(format!(
            "{}\nRefusing to boot: an agent must never reach the real account. \
             Restart the server with --reset.",
            problems.join("\n")
        ));
    }
    eprintln!("Agent sandbox: {}", dir.display());
    let mut guard = crate::single_instance::SingleInstanceGuard::new(
        crate::single_instance::SINGLE_INSTANCE_MUTEX_NAME,
    );
    if !guard.acquire() {
        match holder::judge(holder::read(&holder::path()), pid_alive, std::process::id()) {
            HolderVerdict::DeadRecord { .. } => {
                holder::remove(&holder::path());
                if !guard.acquire() {
                    return Err(
                        "Freight Fate is already running; one game at a time, agent or human. \
                         Call again once it has quit."
                            .to_string(),
                    );
                }
            }
            HolderVerdict::Stale { pid, .. } => {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
                while std::time::Instant::now() < deadline {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    if guard.acquire() {
                        break;
                    }
                }
                if !guard.acquired() {
                    return Err(format!(
                        "A leftover agent server (process {pid}) still holds the game, but the \
                         program that started it has exited. It should quit by itself within a few \
                         seconds; if it does not, end process {pid} and call again."
                    ));
                }
            }
            HolderVerdict::Live { pid } => {
                return Err(format!(
                "Another agent server (process {pid}) is running a game for a live MCP client; \
                 one game at a time. Call again once it has quit."
            ))
            }
            HolderVerdict::NoRecord => {
                return Err(
                    "Freight Fate is already running; one game at a time, agent or human. \
                     Call again once it has quit."
                        .to_string(),
                );
            }
        }
    }
    let log_path = ff_core::settings::game_root()
        .join("logs")
        .join("agent-session.log");
    // The session file names this log for the watcher, so it has to exist:
    // the other playtest modes configure logging in `main`, but this mode
    // returns before that, and its first sessions wrote nothing at all.
    if let Some(parent) = log_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::env::set_var("FREIGHT_FATE_LOG_FILE", &log_path);
    if std::env::var_os("FREIGHT_FATE_LOG").is_none() {
        std::env::set_var("FREIGHT_FATE_LOG", "INFO");
    }
    crate::app::configure_logging();
    if let Err(error) = holder::write(&holder::path(), &holder::current()) {
        eprintln!("Could not record the agent server holder: {error}");
    }
    sandbox::open_session(&dir, &log_path);
    match App::new() {
        Ok(mut app) => {
            if !staging {
                app.ctx.services.journal = journal_capture(&dir);
            }
            Ok((app, guard))
        }
        Err(e) => {
            guard.release();
            sandbox::close_session();
            holder::remove_if_ours(&holder::path(), std::process::id());
            Err(format!("The game could not start: {e}"))
        }
    }
}
