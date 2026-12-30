//! Application shell: the window, the state stack, and shared services
//! (port of `freight_fate/app.py`, with `__init__.py`'s version lookup and
//! `__main__.py`'s entry point).
//!
//! * [`GameContext`] (`app::context`) -- the services every state gets, and
//!   the state stack itself.
//! * `app::speech_delivery` -- `say` / `say_event`, the ladder, the pacer,
//!   the duck, the transcript.
//! * `app::sdl_shell` -- the SDL window, event translation, clipboard.
//! * `app::logging` -- session log configuration.
//! * `app::testing` -- the headless test rig later state ports reuse.

use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use ff_core::assets_pack::prefetch_default as prefetch_sound_pack;
use ff_core::data::world::get_world;
use ff_core::message_log::MessageLog;
use ff_core::models::economy::Economy;
use ff_core::models::profile::{self as profile_module, data_dir};
use ff_core::settings::Settings;

use crate::account_achievements::AccountAchievements;
use crate::audio::{Audio, AudioEngine, NullBackend};
use crate::cloud_saves::{BackupAnnouncements, CloudSaves, CloudSavesOptions};
use crate::controller::ControllerManager;
use crate::discord_presence::{DiscordPresence, DiscordPresenceOptions};
use crate::duty_watch::{DutyWatch, DutyWatchOptions};
use crate::jaws_script::JawsScript;
use crate::online_journal::JournalOutbox;
use crate::online_presence::{IdentityStore, OnlinePresence, OnlinePresenceOptions};
use crate::speech::{NullSpeech, SpeechSink};
use crate::states::base::{InputEvent, Key, Mods, State};
use crate::states::driving::DrivingState;
use crate::states::main_menu::{
    opens_input_practice, opens_input_practice_pad, ConfirmQuitState, InputPracticeState,
};
use crate::touch::Gesture;

mod ambient;
#[cfg(target_os = "android")]
mod android_touch;
pub mod boot_timing;
mod career_badges;
mod co_driver;
pub mod context;
mod covered_drive;
#[cfg(windows)]
mod crash_log;
pub mod held_keys;
pub mod ios_actions;
pub mod key_probe;
pub mod language;
pub(crate) mod lifecycle;
pub mod logging;
pub mod loop_watch;
pub mod sdl_shell;
pub mod speech_delivery;
pub mod synth_music;
pub mod testing;
pub mod tilt;
mod touch_holds;
pub(crate) use touch_holds::TogglePedalSource;
#[cfg(any(windows, test))]
mod win_keys;

pub use context::{
    share, Clipboard, ContextParts, GameContext, MemoryClipboard, Services, SharedState,
};
pub use held_keys::HeldKeys;
use key_probe::KeyProbe;
pub use logging::{active_log_path, configure_logging};
pub use speech_delivery::{IntoSpoken, Say, SayEvent, Spoken, FF_PACER, TRANSCRIPT_TARGET};

use sdl_shell::SdlShell;

pub const WINDOW_SIZE: (u32, u32) = (900, 640);
pub const FPS: u32 = 60;
pub const BG_COLOR: (u8, u8, u8) = (12, 12, 16);

/// The game's version (`freight_fate.__version__`): the version
/// `cargo tools build-release` stamped into `build_info.json` beside the
/// executable when there is one, else this crate's.
pub fn version() -> &'static str {
    static VERSION: OnceLock<String> = OnceLock::new();
    VERSION.get_or_init(|| baked_version().unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string()))
}

/// `package_version` from the `build_info.json` next to the executable.
fn baked_version() -> Option<String> {
    let exe = ff_core::settings::paths::game_executable().ok()?;
    let resource_dir =
        ff_core::data::data_resources::resource_dir_for_executable(&exe, cfg!(target_os = "macos"));
    let info = std::fs::read_to_string(resource_dir.join("build_info.json")).ok()?;
    let data: serde_json::Value = serde_json::from_str(&info).ok()?;
    data.get("package_version")?
        .as_str()
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

/// `pygame.time.Clock`: `tick(fps)` blocks to cap the frame rate and
/// returns the seconds since the previous tick.
pub struct FrameClock {
    last: Instant,
    /// Whether `tick` sleeps to hold the frame rate (a harness driving
    /// `frame()` itself never calls `tick`).
    pub limit: bool,
}

impl FrameClock {
    pub fn new(limit: bool) -> Self {
        Self {
            last: Instant::now(),
            limit,
        }
    }

    pub fn tick(&mut self, fps: u32) -> f64 {
        if self.limit {
            let frame = Duration::from_secs_f64(1.0 / fps as f64);
            let elapsed = self.last.elapsed();
            if elapsed < frame {
                wait_out_frame(frame - elapsed);
            }
        }
        let now = Instant::now();
        let dt = now.duration_since(self.last).as_secs_f64();
        self.last = now;
        dt
    }
}

/// The rest of the frame, asleep.
#[cfg(not(any(target_os = "ios", target_os = "macos")))]
fn wait_out_frame(rest: Duration) {
    std::thread::sleep(rest);
}

/// The rest of the frame, inside the main run loop rather than asleep.
/// With VoiceOver on, VoiceOver asks the app about its touch surface on
/// every touch and waits for the answer, which UIKit gives only while the
/// main run loop runs. Sleeping made each of those questions wait for the
/// next event pump, and a swipe's beep and line came about a quarter of a
/// second late. Speech handed to the main thread waits on it the same way.
///
/// A Mac is the same: AppKit answers VoiceOver's accessibility questions
/// only while the main run loop runs, one per question. Asleep, each waited
/// up to a frame (17.6 ms measured), and VoiceOver asks a couple of hundred
/// of them when the player switches back to the game, so the game sat deaf
/// to the keyboard for about three seconds after every Command-Tab.
/// VoiceOver announcements are posted on the main queue and wait the same.
/// Off the main thread (the tests) the run loop has nothing to run, and
/// this sleeps as before.
#[cfg(any(target_os = "ios", target_os = "macos"))]
fn wait_out_frame(rest: Duration) {
    use std::ffi::c_void;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFRunLoopDefaultMode: *const c_void;
        fn CFRunLoopRunInMode(mode: *const c_void, seconds: f64, return_after_source: u8) -> i32;
    }
    /// `kCFRunLoopRunFinished`: the mode has nothing in it to wait on.
    const RUN_FINISHED: i32 = 1;

    let until = Instant::now() + rest;
    loop {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        // SAFETY: the game loop runs on the main thread, whose run loop this
        // is, and the mode is CoreFoundation's own constant. Events handled
        // here queue up for the next `SdlShell::poll`, as they would in SDL's
        // own pump.
        let result = unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, left.as_secs_f64(), 0) };
        if result == RUN_FINISHED {
            std::thread::sleep(left);
            return;
        }
    }
}

/// What `App::run` pushes first: `MainMenuState` once `states::main_menu`
/// is ported; until then a one-row placeholder that quits, so `--smoke` and
/// the headless loop have a screen to stand on.
pub type InitialState = Box<dyn FnOnce(&mut GameContext) -> SharedState>;

fn placeholder_main_menu(ctx: &mut GameContext) -> SharedState {
    use crate::states::assist_picker::AssistPickerState;
    // The one-time Driving assistance picker goes first until it is answered.
    if AssistPickerState::is_owed(ctx) {
        return share(AssistPickerState::new());
    }
    // Then, once, where the radio stations are.
    crate::states::radio_packs_notice::RadioPacksNoticeState::or_main_menu(ctx)
}

pub struct App {
    pub ctx: GameContext,
    shell: Option<SdlShell>,
    clock: FrameClock,
    initial_state: Option<InitialState>,
    // Tooling may stage a small number of deliberate player inputs here. They
    // join the SDL batch in `frame`, so they retain the normal held-key,
    // controller, speech and state-dispatch behavior.
    queued_player_input: Vec<InputEvent>,
    /// The role each held pad bumper was pressed as, under the Second layer
    /// bumper row (see `controller::bumpers`).
    bumper_roles: crate::controller::bumpers::BumperRoles,
    /// Agent sessions: the operator's keyboard never reaches the game. The
    /// window is minimized at launch, and still the owner's typing in the
    /// next window arrived as Space readouts and an S limit report mid-run
    /// (2026-09-01); the agent's own keys come in through
    /// `queue_player_input`, which this never touches.
    operator_keys_ignored: bool,
    /// Set by an input policy for one frame: the frame runs with no time
    /// passing. The agent server's lockstep uses it so the road waits while
    /// the agent decides.
    world_held: bool,
    /// The key probe, while one is running (see `app::key_probe`).
    key_probe: Option<KeyProbe>,
    /// The co-driver's place on the screens over the drive.
    co_driver: co_driver::CoDriverHands,
    /// The watch that logs a frame part holding the loop (see
    /// `app::loop_watch`); only the windowed loop starts one.
    loop_watch: Option<loop_watch::LoopWatch>,
    /// The drive saved as the app reached the background, until it returns.
    background_save: Option<lifecycle::BackgroundSave>,
}

/// Read-only driving facts available to a normal-input policy.
///
/// This deliberately contains values the observer may use to decide its next
/// key, rather than the driving state itself. A policy cannot reach physics,
/// assists, or the state stack through this snapshot.
#[derive(Debug, Clone)]
pub struct DrivingObservation {
    pub position_mi: f64,
    pub air_ready: bool,
    pub parking_brake: bool,
    pub speed_control_armed: bool,
    pub keeper_active: bool,
    pub cruise_active: bool,
    pub departure_chain: bool,
    pub hazard_active: bool,
    pub pull_over_active: bool,
    pub lane_keeping_full: bool,
    pub off_pavement: bool,
    pub truck_damage_pct: f64,
    pub cargo_damage_pct: f64,
    pub speed_mph: f64,
    /// The limit enforcement is holding the truck to, once one has been
    /// read off the road (None on a drive's first frames).
    pub speed_limit_mph: Option<f64>,
    /// True when the limit is an assumed town figure rather than a posting
    /// (`sim::town_limits`).
    pub town_limit_assumed: bool,
    /// Adaptive cruise's set point, when it is engaged.
    pub cruise_set_mph: Option<f64>,
    /// The speed keeper's hold, when it has the zone.
    pub keeper_mph: Option<f64>,
    /// Whether the readouts and the cruise dial are in miles (the
    /// effective units), so a tool walks the dial in the unit heard.
    pub imperial: bool,
    /// Live cattle's five machines, on a cattle load.
    pub livestock: Option<LivestockObservation>,
    /// Whether the keeper is matching a slower vehicle ahead.
    pub keeper_following: bool,
    /// The clock this frame, and the traffic hold's state
    /// (`ff_core::sim::traffic_clock`).
    pub time_scale: f64,
    pub traffic_clock: &'static str,
    /// Engine speed, the gear (0 neutral, negative reverse), the pedal, and
    /// the smoothed load the engine sound mixes pull and coast by.
    pub engine: EngineReadout,
    /// The fatigue band the road last cued.
    pub alertness: ff_core::sim::alertness::Alertness,
    /// The nod-off machine: where it stands, its timer and the misses.
    pub nod: ff_core::sim::alertness::NodState,
    /// In a runaway or not.
    pub runaway: ff_core::sim::runaway::Runaway,
    /// The turbocharger's phase.
    pub turbo: ff_core::sim::turbo::TurboPhase,
    /// How the rear axle is loaded, which sets its whine.
    pub driveline: ff_core::sim::driveline_whine::DrivelinePhase,
    /// A coffee or drink's lift owed back, and the game hours until it is.
    pub lift_owed: Option<(f64, f64)>,
    /// This load's rest call to dispatch; `None` with no load on.
    pub rest_call: Option<ff_core::sim::fatigue_costs::RestCall>,
    /// The stop at the facility gate, while the trip has ended at one.
    pub gate: Option<ff_core::sim::arrival_gate::GateStop>,
    /// Where the delivery leaves the road, while the drive is still on the
    /// highway toward it.
    /// Its kind (`DestinationArrival::key`) and route mile.
    pub arrival: Option<(&'static str, f64)>,
    /// What the driver has been told about the no engine brake zone ahead
    /// or under the truck.
    pub jake_zone: &'static str,
    /// The trains' three machines and the next railway record ahead
    /// (`ff_core::sim::trains`), one line.
    pub trains: String,
    /// What a double tap at the wheel answers right now.
    pub road_offer: crate::touch::RoadOffer,
    /// The clutch a touch shift works in a manual truck.
    pub touch_clutch: ff_core::sim::touch_clutch::TouchClutch,
    /// On a load with a co-driver: where their shift stands, and the
    /// driving time or duty window their own logbook has left (None with
    /// hours off).
    pub co_driver: Option<(ff_core::sim::team_shift::TeamShift, Option<f64>)>,
    /// On a load with a co-driver: the off-duty minutes the restart still
    /// needs on the logbook off the wheel (the player's while they sleep).
    pub off_wheel_restart_rest_left: Option<f64>,
    /// On a street chain: the next corner, what the keeper is easing for,
    /// and the clock, as `agent_server::street_readout` words it.
    pub street: Option<String>,
    /// On a load with a co-driver: the hours rules the logbook off the
    /// wheel is under, and why the co-driver last handed back.
    pub off_wheel_rules: Option<ff_core::sim::hos::HosRules>,
    pub co_driver_handback: Option<String>,
    /// Whether the rest that ended at this stop can still be rejoined by
    /// a parked handover (held or broken).
    pub parked_rest: &'static str,
    /// The driver window's state machine.
    pub window: ff_core::sim::cab::Window,
    /// Windshield wiper position, blower fan/mode, glass band/issue, and clarity/frost/fog levels.
    pub wipers: ff_core::sim::cab::Wipers,
    pub fan: ff_core::sim::cab::FanSpeed,
    pub climate_mode: ff_core::sim::cab::ClimateMode,
    pub glass: ff_core::sim::cab::Glass,
    pub glass_issue: ff_core::sim::cab::GlassIssue,
    pub clarity: f64,
    pub frost_level: f64,
    pub fog_level: f64,
    /// The live weather service the truck's position is on (None: no
    /// service answers there).
    pub weather_service: Option<ff_core::sim::weather_service::WeatherService>,
    /// The live report's station and how its condition was decided:
    /// "Barrie-Oro, 6.1 mi, code, station 6151064" ("none" with no live
    /// report or no station).
    pub weather_station: String,
    /// The weather source as the trip last reported it (live, loading,
    /// last_known, fallback or simulated) and where the live checks for the
    /// truck's position stand (untried, first_check, rechecking, answered,
    /// held, too_old, failed, or none).
    pub weather_source: &'static str,
    pub weather_check: &'static str,
    /// The local area Alt+5 would name: its case (named, unspoken, none,
    /// missing) and the name where there is one.
    pub local_area: (&'static str, String),
    /// What is alive outside, and the bed playing for it ("none" if quiet).
    pub outside: ff_core::sim::outside::OutsideScene,
    pub outside_bed: &'static str,
    /// The temperature the scene was last judged on; `None` with seasons off.
    pub outside_temperature_c: Option<f64>,
    /// Over a river or away from one.
    pub water: ff_core::sim::outside::Water,
    /// The last river whose name was said, as the trip names it.
    pub river_named: Option<String>,
    /// The bridge state and the route miles of the named bridge under the
    /// truck, if any.
    pub bridge: (ff_core::sim::bridges::BridgeCrossing, Option<(f64, f64)>),
    /// Jointed (seams heard) or smooth road under the wheels, and how the
    /// game knows.
    pub road_surface: ff_core::sim::road_texture::RoadSurface,
    /// What the tires are singing, and how the game knows.
    pub tire_song: ff_core::sim::road_texture::song::TireSong,
    /// The structure the pavement layer puts under the truck, with its
    /// length in miles.
    pub structure: Option<(ff_core::data::pavement::StructureKind, f64)>,
    /// The chain law posted at the truck, and the chains against the road.
    pub chain_control: ff_core::sim::chain_control::ChainControl,
    /// The load's border papers.
    pub bond: ff_core::sim::bond::BondState,
    /// The current or next customs stop on a cross-border drive.
    pub booth_approach: Option<(ff_core::sim::booth::BoothApproach, f64)>,
    /// The full night a rest stop offers now: 8 hours only under Canadian
    /// rules on a road that stays in Canada.
    pub full_night: ff_core::sim::hos::FullNight,
    pub chains: ff_core::sim::chain_control::ChainSet,
    /// Who does the chain work now, and the chain stop they are making.
    pub chain_worker: ff_core::sim::chain_work::ChainWorker,
    pub chain_stop: Option<ff_core::sim::chain_work::ChainStopKind>,
    /// The set's wear in percent.
    pub chain_wear_pct: f64,
    /// The air supply in psi, the service brake demand (0 to 1), and
    /// whether cruise is snubbing the drums now.
    pub air_psi: f64,
    pub brake: f64,
    pub cruise_snubbing: bool,
    /// The engine brake stage now (0 is off).
    pub jake_stage: i32,
    /// The lane the truck is in, by its spoken name, and whether a stick or
    /// a tilt has asked for one lane and not come back yet.
    pub lane: String,
    pub lane_push: ff_core::sim::lane_push::LanePush,
    /// With a set of doubles hooked: the rear trailer's swing and its whip
    /// threshold, in g, and whether partial lane keeping is easing the
    /// steer.
    pub rear_trailer: Option<(f64, f64, bool)>,
    /// Slick-surface ABS modulation, drive-axle traction, single-trailer
    /// stability, and mirror-glance state machines.
    pub abs: ff_core::sim::vehicle::AbsState,
    pub drive_traction: ff_core::sim::vehicle::DriveTractionState,
    pub climb: ff_core::sim::vehicle::ClimbState,
    pub trailer_sway: ff_core::sim::vehicle::TrailerSwayState,
    pub mirror_glance: ff_core::sim::mirror_glance::MirrorGlance,
    pub predictive_cruise: ff_core::sim::predictive_cruise::PredictiveCruiseState,
    pub assisted_lane_change: ff_core::sim::lane_change_assist::AssistedLaneChange,
    pub lane_keep_availability: ff_core::sim::lane_keep_status::LaneKeepAvailability,
    pub driving_physics: ff_core::settings::DrivingPhysicsMode,
    /// Whether this trip holds passed towns (`sim::town_pass`), and whether
    /// the truck is inside a held passed town now.
    pub town_pass: ff_core::sim::town_pass::TownPass,
    pub in_passed_town: bool,
}

/// What the engine is doing, for the agent server's readout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EngineReadout {
    pub rpm: f64,
    pub gear: i32,
    pub throttle: f64,
    pub sound_load: f64,
    /// Road speed to a tenth, and the grade under the truck (rise over run).
    pub speed_mph: f64,
    pub grade: f64,
    /// The road's grip as the tires meet it, and in newtons: the force the
    /// drive wheels put down, the most they can, and what the truck fights.
    pub grip: f64,
    pub drive_force_n: f64,
    pub traction_limit_n: f64,
    pub resistance_n: f64,
}

/// The state of a cattle load, for the agent server's inspector.
#[derive(Debug, Clone, Copy)]
pub struct LivestockObservation {
    pub phase: ff_core::sim::livestock::LoadPhase,
    pub footing: ff_core::sim::livestock::Footing,
    pub limit: ff_core::sim::livestock::LimitMark,
    pub exemption: ff_core::sim::livestock::Exemption,
    pub heat: ff_core::sim::livestock::Heat,
    pub head: u32,
    pub hours_aboard: f64,
}

/// The only capability a windowed input policy receives for one frame.
///
/// It can inspect a value snapshot, queue the same input event a player can
/// make, and ask the existing event pacer whether player-facing driving
/// speech is still draining. It cannot mutate application or driving state.
pub struct PlayerInputFrame<'a> {
    app: &'a mut App,
}

fn staged_road_handoff(description: &str, start_mi: f64) -> String {
    format!("Staged: {description}. You take the wheel {start_mi:.1} miles up the road.")
}

impl PlayerInputFrame<'_> {
    /// The station packs: "<slug>: choice=<..> install=<..>" per pack.
    pub fn radio_packs_state(&self) -> String {
        self.app.ctx.services.radio_packs.status()
    }

    /// The drive's radio landing: "tuned", "landed terrestrial", "landed"
    /// or "landed past terrestrial".
    pub fn radio_landing_state(&self) -> Option<&'static str> {
        self.app.radio_landing()
    }

    /// The driver newspaper's state: "no_issue" or "holding issue N".
    pub fn newspaper_state(&self) -> String {
        self.app.ctx.services.newspaper.status()
    }

    /// The ownership ladder as `status` reports it: the stage key, what
    /// the buy-in paid, the independent's authority to leave the country and
    /// the base country, or "no_career" before a career is loaded.
    pub fn business_state(&self) -> String {
        use ff_core::models::border_authority::BorderAuthority;
        match self.app.ctx.profile.as_ref() {
            Some(p) => {
                let border = match p.border_authority {
                    BorderAuthority::Pending { ready_at_h } => format!(
                        "pending, ready in {:.0} hours",
                        (ready_at_h - p.game_hours).max(0.0)
                    ),
                    state => state.key().to_string(),
                };
                format!(
                    "business_stage {}; buy_in_paid {:.0}; border_authority {border}; base {}",
                    p.business_stage().key(),
                    p.buy_in_paid,
                    p.base_country()
                )
            }
            None => "no_career".to_string(),
        }
    }

    /// The slick stretch as `status` reports it (`SlickStretch::label`), or
    /// "not_driving".
    pub fn slick_road_state(&self) -> String {
        self.app
            .ctx
            .states()
            .iter()
            .rev()
            .find_map(|s| {
                s.borrow()
                    .as_any()
                    .downcast_ref::<crate::states::driving::DrivingState>()
                    .map(|d| d.slick_stretch.label().to_string())
            })
            .unwrap_or_else(|| "not_driving".to_string())
    }

    /// The hours clock as `status` reports it: cycle minutes left (or
    /// "unenforced"), the restart on offer, the off-duty minutes the restart
    /// still needs, active jurisdiction rules, safe-parking grace state, or
    /// "no_career".
    pub fn hours_state(&self) -> String {
        let mode = &self.app.ctx.settings.hos_mode;
        let on_arrival = self.app.ctx.states().iter().any(|s| {
            s.borrow()
                .as_any()
                .is::<crate::states::driving_menu_states::ArrivalState>()
        });
        let active_job = if on_arrival {
            None
        } else {
            self.app.ctx.states().iter().rev().find_map(|s| {
                s.borrow()
                    .as_any()
                    .downcast_ref::<crate::states::driving::DrivingState>()
                    .map(|d| d.job.clone())
            })
        };
        match self.app.ctx.profile.as_ref() {
            Some(p) => {
                let tour = ff_core::models::jobs::tour::planned_tour_state(
                    p,
                    active_job.as_ref(),
                    Some(self.app.ctx.world),
                );
                let paused = active_job
                    .as_ref()
                    .is_some_and(|job| job.personal_road_trip)
                    && !p.hos.personal_travel.on_hours();
                let state = if paused {
                    ff_core::sim::hos::HoursState::Paused
                } else {
                    p.hos.hours_state(mode, true)
                };
                format!(
                    "{}; counted_under {}; cycle_left {}; restart_offer {}; restart_rest_left {:.0} min; hos_rules {}; safe_parking_grace={}; planned_tour={}; destination_goal={}; personal_travel={}",
                    state.status_text(),
                    p.hos.counted_under.key(),
                    p.hos
                        .cycle_remaining_min(mode)
                        .map_or("unenforced".to_string(), |left| format!("{left:.0} min")),
                    p.hos.restart_offer(mode).key(),
                    p.hos.restart_remaining_min(),
                    p.hos.rules.key(),
                    p.hos.safe_parking_grace.key(),
                    tour.as_str(),
                    p.hos.destination_goal.status_value(),
                    p.hos.personal_travel.key(),
                )
            }
            None => "no_career".to_string(),
        }
    }

    /// The ferry as `status` reports it: the passage state, and at a ferry
    /// port the next sailing and fare on each route. A passage from the
    /// terminal runs inside one confirm, so between tool calls it is none.
    pub fn ferry_state(&self) -> String {
        use ff_core::sim::ferry::{fare_for, next_sailing, port_zone, truck_length_ft};
        let Some(p) = self.app.ctx.profile.as_ref() else {
            return "no_career".to_string();
        };
        let Some(data) = ff_core::data::ferries::ferries() else {
            return "state none; no timetable".to_string();
        };
        let world = self.app.ctx.world;
        let routes = data.routes_from(&p.current_city);
        if routes.is_empty() {
            return "state none; no port here".to_string();
        }
        let clock = ff_core::sim::ferry::FerryClock {
            shift_h: p.player_calendar_hours() - p.game_hours,
            live_now: p.live_calendar.then(|| chrono::Local::now().naive_local()),
        };
        let length = truck_length_ft(data, &p.active_truck_key(), false);
        let rows: Vec<String> = routes
            .iter()
            .map(|route| {
                let zone = port_zone(world, data, &route.from);
                let sailing = next_sailing(route, zone, p.game_hours, clock, length);
                let fare = fare_for(route, length).unwrap_or(0.0);
                match sailing {
                    Some(s) => format!(
                        "{} to {} operator {} departs_h {:.2} arrives_h {:.2} fare {fare:.0}",
                        route.from,
                        route.to,
                        data.operator_of(route).operator,
                        s.departs_h,
                        s.arrives_h
                    ),
                    None => format!(
                        "{} to {} operator {} no sailing",
                        route.from,
                        route.to,
                        data.operator_of(route).operator
                    ),
                }
            })
            .collect();
        let road = if data.ferry_only(world, &p.current_city) {
            "no road reaches this town"
        } else if !world.on_mainland(&p.current_city) {
            "a road reaches this town; off the mainland"
        } else {
            "a road reaches this town"
        };
        format!("state none; {road}; {}", rows.join("; "))
    }

    /// The carry-over as `status` reports it: the state key, the carrier
    /// and where the driver lives, or "no_career".
    pub fn carryover_state(&self) -> String {
        match self.app.ctx.profile.as_ref() {
            Some(p) => format!(
                "{}; carrier {}; home_city {}; home_terminal_city {}",
                p.carryover.key(),
                if p.carrier_key.is_empty() {
                    "none"
                } else {
                    p.carrier_key.as_str()
                },
                if p.home_city.is_empty() {
                    "blank"
                } else {
                    p.home_city.as_str()
                },
                p.home_terminal_city
            ),
            None => "no_career".to_string(),
        }
    }

    pub fn carrier_home_time_state(&self) -> String {
        match self.app.ctx.profile.as_ref() {
            Some(p) => format!(
                "{}; driver_city {}; truck_city {}; terminal_city {}",
                p.carrier_home_time().key(),
                p.driver_city(),
                p.current_city,
                p.home_terminal_city
            ),
            None => "no_career".to_string(),
        }
    }

    /// The drivers-board duty state and its clocks (`ff_core::online_duty`),
    /// for the agent server's `status`.
    pub fn duty_state(&self) -> String {
        self.app.ctx.services.online.duty_status().line()
    }

    /// The agent server's `duty_clocks`: set the duty clocks, and the DUTY
    /// line they leave.
    pub fn set_duty_clocks(
        &mut self,
        quiet_s: Option<f64>,
        paused_s: Option<f64>,
        terminal_s: Option<f64>,
    ) -> String {
        let online = &self.app.ctx.services.online;
        online.set_duty_clocks(quiet_s, paused_s, terminal_s);
        online.duty_status().line()
    }

    pub fn cloud_resume_state(&self) -> ff_core::cloud_resume::CheckState {
        self.app.ctx.cloud_saves_service().resume_state()
    }

    pub fn driving_observation(&self) -> Option<DrivingObservation> {
        self.app.driving_observation()
    }

    /// The volume buses as they stand, for `observe`.
    pub fn audio_mix(&self) -> Option<crate::audio::Buses> {
        self.app.ctx.audio.mix()
    }

    /// The crossing of the load under way, for `status`: at the wheel on
    /// the road to the port or from it, or parked at the terminal.
    pub fn ferry_load_state(&self) -> Option<String> {
        self.app.ferry_load_state()
    }

    /// How a touch gesture is read on the screen on top.
    pub fn touch_mode(&self) -> crate::touch::TouchMode {
        self.app.touch_mode()
    }

    /// The gesture thresholds from the Touch gestures settings.
    pub fn touch_tuning(&self) -> crate::touch::recognizer::Tuning {
        crate::touch::fingers::tuning(&self.app.ctx.settings)
    }

    /// Where a phone app is, and whether its sound is taken
    /// (`ff_core::app_lifecycle`).
    pub fn app_lifecycle(&self) -> ff_core::app_lifecycle::AppLifecycle {
        self.app.app_lifecycle()
    }

    /// Which country's words the career and the road use, for `status`:
    /// `; home_words canada_ontario; police_words us`. The police words
    /// read where the truck is, and only on a drive.
    pub fn country_words_state(&self) -> String {
        let home = self
            .app
            .ctx
            .profile
            .as_ref()
            .map_or("none", |p| p.home_words().as_str());
        let police = self.app.state().and_then(|state| {
            let state = state.borrow();
            state
                .as_any()
                .downcast_ref::<crate::states::driving::DrivingState>()
                .map(|drive| drive.trip.police_words().as_str())
        });
        match police {
            Some(police) => format!("; home_words {home}; police_words {police}"),
            None => format!("; home_words {home}"),
        }
    }

    /// The dispatch board's state for `status`, when the board is on top:
    /// `; board_mode ...; board_offer ...; board_reason ...; board_gate ...;
    /// board_away ...`.
    pub fn dispatch_board_state(&self) -> Option<String> {
        let state = self.app.state()?;
        let state = state.borrow();
        let job_board = state
            .as_any()
            .downcast_ref::<crate::states::city::JobBoardState>()?;
        let board = job_board.dispatch_board();
        let offer = board
            .offer()
            .map_or("none".to_string(), |i| format!("job {}", i + 1));
        let reason = match board.mode {
            ff_core::models::dispatch_board::BoardMode::Assigned { .. } => "assigned",
            ff_core::models::dispatch_board::BoardMode::Browse => {
                board.recommendation.map_or("none", |r| r.reason.key())
            }
        };
        let away = if job_board.truck_away() { "yes" } else { "no" };
        Some(format!(
            "; board_mode {}; board_offer {offer}; board_reason {reason}; board_gate {}; board_away {away}",
            board.mode_key(),
            board.gate.key()
        ))
    }

    /// The voices as `status` reports them: the saved main voice choice
    /// ("automatic" when empty), the bound main voice, and the bound event
    /// voice ("main voice" when events share it).
    /// The input machine as `status` reports it: whether this run is a
    /// phone, the input the prompts name, and what is connected.
    pub fn input_state(&self) -> String {
        let input = self.app.ctx.controller.input();
        format!(
            "phone {}; device {}; last_used {}; keyboard {}; controller {}",
            crate::device::phone(),
            input.device().key(),
            input.last_used().key(),
            if input.keyboard_connected() {
                "connected"
            } else {
                "none"
            },
            if input.controller_connected() {
                "connected"
            } else {
                "none"
            },
        )
    }

    pub fn speech_state(&self) -> (String, String, String) {
        let ctx = &self.app.ctx;
        let choice = match ctx.settings.main_backend.as_str() {
            "" => "automatic".to_string(),
            name => name.to_string(),
        };
        let event = if ctx.speech.has_separate_event_voice() {
            ctx.speech.event_backend_name()
        } else {
            "main voice".to_string()
        };
        (choice, ctx.speech.backend_name(), event)
    }

    /// The units as `status` reports them: the row's mode, the country they
    /// are judged in, and the units every readout uses right now.
    pub fn units_state(&self) -> String {
        let settings = &self.app.ctx.settings;
        format!(
            "mode {}; country {}; effective {}",
            settings.units_mode().key(),
            settings.units_place.country(),
            if settings.imperial() {
                "miles"
            } else {
                "kilometers"
            }
        )
    }

    /// The player's own shortcut table, for a tool call that names a
    /// control rather than a key.
    /// Tilt steering's state, level and last angle, as `status` reports it.
    pub fn tilt_status(&self) -> String {
        self.app.ctx.tilt.status_line()
    }

    /// The agent server holds the phone at this angle from flat, or sends
    /// no samples for `None` (it stands in for the motion sensor).
    pub fn set_tilt_pose(&mut self, degrees: Option<f64>) {
        self.app.ctx.tilt.set_agent_pose(degrees);
    }

    /// The pose the agent server holds the phone in, once it holds one.
    pub fn tilt_pose(&self) -> Option<Option<f64>> {
        self.app.ctx.tilt.agent_pose()
    }

    pub fn bindings(&self) -> &crate::bindings::KeyBindings {
        &self.app.ctx.bindings
    }

    /// What the touch holds are pressing, for the agent server's `status`.
    pub fn touch_holds(&self) -> ff_core::touch_holds::TouchHolds {
        self.app.ctx.touch_holds
    }

    pub fn toggle_pedal_status(&self) -> &'static str {
        if self.app.ctx.settings.toggle_pedals {
            self.app.ctx.toggle_pedal.key()
        } else {
            "off"
        }
    }

    pub fn queue_player_input(&mut self, event: InputEvent) {
        self.app.queue_player_input(event);
    }

    pub fn event_speech_busy(&mut self) -> bool {
        self.app.ctx.event_voice_busy()
    }

    /// Run this frame with no time passing: events still pump and queued
    /// input still lands, but nothing in the world moves.
    pub fn hold_world(&mut self) {
        self.app.world_held = true;
    }

    /// The agent server's `key_probe` tool: start recording what the
    /// keyboard delivers, or stop and report it (see `app::key_probe`).
    pub fn key_probe(&mut self, start: bool) -> String {
        if start {
            self.app.start_key_probe();
            let shut_out = self.app.operator_keys_ignored;
            return format!(
                "Key probe recording.{} Have the operator hold the arrow keys for several \
                 seconds, then call key_probe with action report. Do not press keys \
                 yourself meanwhile: they would be measured too.",
                if shut_out {
                    " The operator's keyboard is shut out, so call operator_keys live true first."
                } else {
                    ""
                }
            );
        }
        match self.app.stop_key_probe() {
            Some(report) => report.text(),
            None => "No key probe is running. Call key_probe with action start.".to_string(),
        }
    }

    /// Whether this frame will run with no time passing.
    pub fn world_is_held(&self) -> bool {
        self.app.world_held
    }

    /// Hand the keyboard to the operator (`live`) or take it back: the
    /// window is restored and raised so their keys land, or minimized and
    /// the keys dropped at the door again. Used by the agent server's
    /// `operator_keys` tool, at the owner's request only.
    pub fn set_operator_keys(&mut self, live: bool) -> String {
        if live {
            self.app.allow_operator_keys();
            self.app.restore_window();
            "Operator keys are live: the game window is up and the keyboard reaches the \
             game. Anything typed elsewhere while it has focus is truck input."
                .to_string()
        } else {
            self.app.ignore_operator_keys();
            self.app.minimize_window();
            "Operator keys are off: the window is minimized and the keyboard is dropped \
             at the door."
                .to_string()
        }
    }

    /// Snapshot for Hearken's screen inspector without consuming speech.
    pub fn screen_lines(&self) -> Vec<String> {
        self.app.visible_lines()
    }

    /// The rows of the menu on screen and which has focus, read the same
    /// way the playtest harness reads them (off the rendered lines), or
    /// `None` when the current screen is not a menu. A value snapshot, in
    /// the same spirit as [`PlayerInputFrame::driving_observation`].
    pub fn menu_rows(&self) -> Option<(Vec<String>, usize)> {
        let state = self.app.state()?;
        let state = state.borrow();
        crate::playtest::menu::menu_rows(&*state, &self.app.ctx)
    }

    /// Stage a drive at a discovered road feature -- the same lever
    /// `--playtest-road --find` pulls, exposed so an agent session can
    /// start where testing is needed instead of menuing its way there.
    ///
    /// This deliberately exceeds the "cannot mutate application state"
    /// contract the observer policy lives under: it is scenario staging,
    /// not play, and it swaps the screen for a freshly built drive the
    /// same way the road launcher does at startup. The staged career is
    /// whatever data dir the process runs in -- for the agent server,
    /// always the audited sandbox.
    pub fn stage_road_hit(
        &mut self,
        hit: &crate::playtest::road::Hit,
        opts: &crate::playtest::road::RoadOptions,
    ) -> Result<String, String> {
        use crate::playtest::road;
        let description = hit.describe();
        let (mut driving, start_mi) = road::build_driving(&mut self.app.ctx, hit, opts);
        let mut handoff = staged_road_handoff(&description, start_mi);
        if let Some(receiver) = &opts.ferry_to {
            let booked = crate::playtest::ferry_stage::stage_ferry_load(
                &mut self.app.ctx,
                &mut driving,
                receiver,
                opts.ferry_late,
            )?;
            handoff = format!("{handoff} {booked}");
        }
        self.app.push_state(driving);
        Ok(handoff)
    }

    /// Put the sandbox career in the situation asked for and reopen the
    /// terminal on it, whatever screen was up. Scenario staging like
    /// `stage_road_hit`: it swaps the whole screen stack for a fresh
    /// terminal, so the board, garage and clock read the new career.
    /// The agent server's `hazard` tool: fire a catalog hazard by name on
    /// the drive under way. The event lands through the normal route-event
    /// path on the next frame, so the call, the assists and the outcome are
    /// exactly a drawn hazard's.
    pub fn stage_hazard(&mut self, name: &str) -> Result<String, String> {
        let state = self
            .app
            .state()
            .ok_or_else(|| "not at the wheel: no screen is up".to_string())?;
        let mut state = state.borrow_mut();
        let drive = state
            .as_any_mut()
            .downcast_mut::<crate::states::driving::DrivingState>()
            .ok_or_else(|| "not at the wheel (a menu or stop screen is up)".to_string())?;
        if drive.ramp_mi.is_some() {
            return Err("on a ramp or a facility road, where hazards pass you by".to_string());
        }
        let staged = drive.trip.stage_hazard(name)?;
        Ok(format!(
            "Staged {staged} at mile {:.2}; it fires on the next rolling frame, so listen \
             for the call.",
            drive.trip.position_mi
        ))
    }

    /// The agent server's `train` tool: act on the drive's trains.
    pub fn stage_train(
        &mut self,
        action: &str,
        signal: Option<&str>,
        wait_s: Option<f64>,
    ) -> Result<String, String> {
        let state = self
            .app
            .state()
            .ok_or_else(|| "not at the wheel: no screen is up".to_string())?;
        let mut state = state.borrow_mut();
        let drive = state
            .as_any_mut()
            .downcast_mut::<crate::states::driving::DrivingState>()
            .ok_or_else(|| "not at the wheel (a menu or stop screen is up)".to_string())?;
        drive.trip.stage_train(action, signal, wait_s)
    }

    /// The agent server's `weather` tool, and `start_at`'s `weather` field:
    /// force the simulated sky (or free it with `None`) on every drive
    /// staged from here on, and on the drive under way when there is one,
    /// paused or not.
    pub fn force_weather(&mut self, kind: Option<ff_core::sim::weather::WeatherKind>) -> String {
        self.app.ctx.playtest_weather = Some(kind);
        let mut live = false;
        for state in self.app.states() {
            let mut state = state.borrow_mut();
            if let Some(drive) = state
                .as_any_mut()
                .downcast_mut::<crate::states::driving::DrivingState>()
            {
                drive.trip.weather.forced = kind;
                live = true;
            }
        }
        let sky = kind.map_or("a free sky".to_string(), |kind| {
            format!("forced {}", kind.value())
        });
        if live {
            format!("The drive under way, and drives staged after it, run under {sky}.")
        } else {
            format!("Drives staged from here on run under {sky}.")
        }
    }

    /// The agent server's `nod` tool: open a nod-off's reaction window on
    /// the drive under way, on its next rolling frame, with the warning,
    /// the reaction check and the outcome a counted nod has.
    pub fn stage_nod(&mut self) -> Result<String, String> {
        let state = self
            .app
            .state()
            .ok_or_else(|| "not at the wheel: no screen is up".to_string())?;
        let mut state = state.borrow_mut();
        let drive = state
            .as_any_mut()
            .downcast_mut::<crate::states::driving::DrivingState>()
            .ok_or_else(|| "not at the wheel (a menu or stop screen is up)".to_string())?;
        if drive.co_driver_driving() {
            return Err("the co-driver has the wheel".to_string());
        }
        if drive.trip.truck.physics_mode.is_chill() {
            return Err(
                "Chill driving physics has no nod-offs; stage with driving_physics realistic"
                    .to_string(),
            );
        }
        drive.nod_staged = true;
        Ok(format!(
            "Staged a nod at mile {:.2}, {} missed in a row so far; it opens on the next \
             rolling frame, so listen for the warning.",
            drive.trip.position_mi, drive.nod.misses
        ))
    }

    pub fn stage_scenario(
        &mut self,
        scenario: &crate::playtest::scenario::Scenario,
    ) -> Result<String, String> {
        use crate::states::city::CityMenuState;
        if let Some(phone) = scenario.phone {
            crate::device::force_phone(phone);
            self.app
                .ctx
                .controller
                .restart_input(crate::device::phone());
        }
        let notes = crate::playtest::scenario::apply(&mut self.app.ctx, scenario)?;
        // Down to the title screen, never past it: an empty stack is how the
        // loop knows the game is over, and the first live scenario quit the
        // game on the frame it was staged (2026-09-12). The terminal then
        // sits on the title screen exactly as a normal continue leaves it.
        while self.app.ctx.stack_len() > 1 {
            self.app.ctx.pop_state();
            self.app.ctx.run_deferred();
        }
        if scenario.radio_packs_notice {
            // The launch's first screen, as a start with the message owed
            // opens it.
            self.app
                .ctx
                .reset_to(crate::states::radio_packs_notice::RadioPacksNoticeState::new());
            self.app.ctx.run_deferred();
            let mut text = "Scenario staged:".to_string();
            for note in &notes {
                text.push(' ');
                text.push_str(note);
            }
            text.push_str(" The message at start is open; listen for it.");
            return Ok(text);
        }
        let city = CityMenuState::new(&self.app.ctx, true);
        self.app.push_state(city);
        self.app.ctx.run_deferred();
        let profile = self
            .app
            .ctx
            .profile
            .as_ref()
            .expect("apply ensured a career");
        let where_now = self
            .app
            .ctx
            .world
            .spoken_city(profile.driver_city(), Some(true));
        let location = if profile.carrier_home_time()
            == ff_core::models::carrier_home_time::CarrierHomeTime::Working
        {
            format!("at {} terminal", ff_core::speech_text::the_city(&where_now))
        } else {
            format!("at home in {where_now}")
        };
        let mut text = format!(
            "Scenario staged: {} {location}, level {}, {} deliveries, {} dollars, {}.",
            profile.name,
            profile.career.level(),
            profile.career.deliveries,
            ff_core::pyfmt::fmt_grouped(profile.money(), 0),
            profile.business_status,
        );
        if !notes.is_empty() {
            text.push(' ');
            text.push_str(&notes.join(" "));
        }
        if scenario.touch_gestures {
            self.app
                .push_state(crate::states::main_menu::TouchGesturesState::new());
            self.app.ctx.run_deferred();
            text.push_str(" Touch gestures is open over the terminal; listen for it.");
        } else {
            text.push_str(" The terminal menu is open; listen for it.");
        }
        Ok(text)
    }

    /// Keep a policy-held key held, without re-dispatching a key event.
    ///
    /// The focus-lost handler wipes the held-key store as a safety measure
    /// for real keyboards -- the OS stops delivering KeyUp to an unfocused
    /// window, so a wipe beats a stuck pedal. A policy's holds arrive
    /// through [`PlayerInputFrame::queue_player_input`], not the OS, so on
    /// a desktop where focus bounces (a screen reader working other
    /// windows) that same wipe silently released the agent's throttle.
    /// The policy re-asserts its holds every frame with this; only the
    /// held-state store is touched, so per-press handlers never re-fire.
    pub fn assert_held(&mut self, key: Key) {
        self.app.ctx.input.press(key, Mods::NONE);
    }

    /// Whether the drive would read `key` as down this frame -- physically
    /// or through the held-key tracker's screen-reader pulse. An inspector
    /// for the agent server's tests, not a control.
    pub fn key_reads_pressed(&self, key: Key) -> bool {
        self.app.ctx.input.is_pressed(key)
    }

    /// How many screens are stacked, and whether the game still means to
    /// run. An inspector for the agent server's tests: staging must leave
    /// the title screen under the terminal, or the loop reads the empty
    /// stack as the game being over.
    pub fn screen_depth(&self) -> (usize, bool) {
        (self.app.ctx.stack_len(), self.app.ctx.running)
    }
}

impl App {
    /// The windowed game: SDL, the vendored sound pack prefetch, speech via
    /// Prism, Hearken audio, every online service, the controller subsystem.
    pub fn new() -> Result<App, String> {
        // Opt PS4/PS5 pads into HIDAPI rumble so their motors work like Xbox
        // pads. Must be set before SDL init; Xbox/XInput needs no flag.
        for (name, value) in [
            ("SDL_JOYSTICK_HIDAPI_PS4_RUMBLE", "1"),
            ("SDL_JOYSTICK_HIDAPI_PS5_RUMBLE", "1"),
        ] {
            if std::env::var_os(name).is_none() {
                std::env::set_var(name, value);
            }
        }
        if std::env::var_os("FREIGHT_FATE_NO_SPEECH").is_some_and(|v| !v.is_empty()) {
            std::env::set_var("SDL_VIDEODRIVER", "dummy");
            std::env::set_var("SDL_AUDIODRIVER", "dummy");
        }
        // Kick the ~225MB sound pack's read-and-unmask onto a background
        // thread before anything else: it has no dependency on SDL or the
        // world data that follows, so it overlaps the rest of startup
        // instead of stalling the first sound played.
        prefetch_sound_pack();
        let shell = SdlShell::new(&format!("Freight Fate {}", version()))?;
        boot_timing::mark("window");
        // Prism on its own worker thread: a wedged screen-reader or SAPI
        // call costs sentences, never the drive (a synchronous call here
        // froze the whole game at an I-77 merge -- Shane, 2026-08-30).
        let speech: Box<dyn SpeechSink> = Box::new(crate::speech::spawn_worker());
        boot_timing::mark("speech");
        // Deferred: the output-device open runs on a worker thread, so a
        // machine where the probe hangs boots reading input instead of deaf.
        let audio: Box<dyn Audio> = Box::new(AudioEngine::new_deferred());
        boot_timing::mark("audio");
        Ok(Self::build(Some(shell), speech, audio))
    }

    /// The headless app: no window, no SDL, the null audio backend, the
    /// given speech sink (a `CaptureSpeech` in tests and the harness, a
    /// `NullSpeech` for `--headless`), the same `GameContext` otherwise.
    pub fn new_headless(speech: Box<dyn SpeechSink>) -> App {
        let audio: Box<dyn Audio> =
            Box::new(AudioEngine::with_backend(Box::new(NullBackend::new())));
        Self::new_headless_with(speech, audio)
    }

    /// A headless app on a caller-built audio engine (Hearken on its silent
    /// backend, a recorder, ...).
    pub fn new_headless_with(speech: Box<dyn SpeechSink>, audio: Box<dyn Audio>) -> App {
        Self::build(None, speech, audio)
    }

    fn build(shell: Option<SdlShell>, speech: Box<dyn SpeechSink>, audio: Box<dyn Audio>) -> App {
        // The restored 1.5 classics: compiled in, so they must exist before
        // the title screen's first menu theme, not just before a drive.
        // Every GameContext is built here, so this one call covers drives too.
        crate::audio::classic_music::register();
        let settings = Settings::load();
        if let Err(e) = profile_module::copy_forward_1_9_careers() {
            log::warn!("Could not carry 1.9 careers forward: {e}");
        }
        sdl_shell::set_touch_haptics(settings.touch_haptics);
        sdl_shell::set_touch_tuning(&settings);
        boot_timing::mark("settings");
        // Stations players suggested and the owner accepted; the first drive
        // reads whatever copy is saved, so this never holds up launch. A
        // windowless run (the smoke check, the tools) has no dial to fill.
        if shell.is_some() {
            crate::community_stations::refresh_in_background(&settings);
        }
        let message_log = MessageLog::new();
        let world = get_world();
        boot_timing::mark("world");
        let economy = Economy::default();
        let presence = DiscordPresence::new(DiscordPresenceOptions {
            enabled: settings.discord_presence,
            ..Default::default()
        });
        boot_timing::mark("discord presence");
        // identity is loaded unconditionally, not gated on whether any
        // online setting is currently on: OnlinePresence/CloudSaves.
        // set_enabled() both refuse to turn on without an identity already
        // in hand, and nothing re-loads it when a player flips a setting on
        // mid-session -- only the account-link flow (adopt_online_identity)
        // does that. A player who linked an account and then turned every
        // online setting off must still be able to turn one back on later
        // without re-pasting credentials.
        let data_dir = data_dir();
        // Account-achievement migration is deliberately before service setup:
        // importing existing careers must stay silent and cannot queue an
        // online action. A completed version is persisted in the ledger so
        // future starts only load it.
        let mut account_achievements = AccountAchievements::load(&data_dir);
        if let Err(error) = account_achievements.migrate_local_profiles() {
            log::error!("Could not migrate local account achievements: {error}");
        }
        boot_timing::mark("account achievements");
        let store = IdentityStore::platform(&data_dir);
        // May wait up to a few seconds on the Mac keychain; a hung ACL
        // prompt must not freeze launch with no further log (issue 266).
        let identity = store.load();
        boot_timing::mark("driver identity");
        let online = OnlinePresence::new(OnlinePresenceOptions {
            enabled: settings.online_presence,
            identity: identity.clone(),
            ..Default::default()
        });
        let duty = DutyWatch::new(DutyWatchOptions {
            enabled: settings.online_services && settings.duty_notifications,
            own_driver_id: identity.as_ref().map(|i| i.driver_id.clone()),
            ..Default::default()
        });
        let cloud = CloudSaves::new(CloudSavesOptions {
            enabled: settings.cloud_saves,
            identity: identity.clone(),
            data_dir: profile_module::career_data_dir(),
            backup_announcements: BackupAnnouncements::from_setting(&settings.backup_announcements),
            ..Default::default()
        });
        let journal = JournalOutbox::new(
            crate::online_guest::profile_identity(identity, &data_dir),
            settings.online_presence,
            &store.path().with_file_name("online-outbox.json"),
        );
        // Every profile save, wherever it happens, queues a cloud backup.
        let backup = cloud.clone();
        profile_module::set_save_listener(Some(Arc::new(
            move |profile: &profile_module::Profile| {
                backup.queue_backup(&profile.name, serde_json::Value::Object(profile.to_dict()));
            },
        )));
        let newspaper = crate::newspaper::Newspaper::new(crate::newspaper::NewspaperOptions {
            enabled: settings.online_services,
            cache_path: Some(data_dir.join(ff_core::newspaper::PAPER_FILE)),
            ..Default::default()
        });
        let game_center = if shell.is_some() {
            crate::game_center::GameCenterService::native()
        } else {
            crate::game_center::GameCenterService::dormant()
        };
        boot_timing::mark("online services");
        let pads_allowed = crate::controller::pads_allowed(
            settings.controller_enabled,
            std::env::var_os(crate::controller::NO_CONTROLLER_ENV).as_deref(),
        );
        let detection = Instant::now();
        let mut controller = match &shell {
            Some(shell) => ControllerManager::new(
                pads_allowed,
                settings.haptics_enabled,
                Some(crate::controller::sdl::sdl_factory(shell.sdl.clone())),
            ),
            None => ControllerManager::detached(pads_allowed, settings.haptics_enabled),
        };
        crate::controller::sdl::redo_a_stalled_detection(&mut controller, detection.elapsed());
        boot_timing::mark("controller");
        let clipboard: Box<dyn Clipboard> = match &shell {
            Some(shell) => Box::new(shell.clipboard()),
            None => Box::new(MemoryClipboard::default()),
        };
        let mut ctx = GameContext::new(ContextParts {
            speech,
            audio,
            controller,
            settings,
            world,
            economy,
            account_achievements,
            message_log,
            clipboard,
            services: Services {
                presence,
                online,
                duty,
                jaws_script: JawsScript::new(),
                cloud,
                journal,
                newspaper,
                game_center,
                radio_packs: crate::radio_pack::RadioPackService::default(),
            },
        });
        // The windowed game speaks the player's language. Headless runs (the
        // tests, the harness, the tools) stay English unless a language is
        // forced for the run, so a developer's own locale never changes a
        // transcript a test reads.
        if shell.is_some() {
            language::retire_old_translation_kit();
        }
        if shell.is_some() || std::env::var_os(language::LANG_ENV).is_some() {
            ctx.apply_language();
        }
        ctx.apply_volumes();
        ctx.apply_speech();
        boot_timing::mark("volumes and voice");
        App {
            ctx,
            shell,
            clock: FrameClock::new(true),
            initial_state: None,
            queued_player_input: Vec::new(),
            bumper_roles: Default::default(),
            operator_keys_ignored: false,
            world_held: false,
            key_probe: None,
            co_driver: co_driver::CoDriverHands::default(),
            loop_watch: None,
            background_save: None,
        }
    }

    /// Tell the loop watch which part of the frame is starting.
    fn mark(&self, phase: loop_watch::Phase) {
        if let Some(watch) = &self.loop_watch {
            watch.mark(phase);
        }
    }

    /// Start recording what the keyboard delivers (see `app::key_probe`).
    pub fn start_key_probe(&mut self) {
        self.key_probe = Some(KeyProbe::new(&self.ctx.input));
    }

    /// Stop the probe and hand back its report, if one was running.
    pub fn stop_key_probe(&mut self) -> Option<key_probe::Report> {
        self.key_probe.take().map(|probe| probe.report())
    }

    /// `freightfate --key-probe`: an inert screen, the probe on it, for
    /// `seconds` or until Escape. No services start, no career is touched.
    pub fn run_key_probe(&mut self, seconds: u64) -> key_probe::Report {
        self.ctx.running = true;
        self.push_shared(share(key_probe::KeyProbeState::new(seconds)));
        self.start_key_probe();
        while self.ctx.running {
            let dt = self.clock.tick(FPS);
            self.frame(dt);
            let done = self.key_probe.as_ref().is_none_or(|probe| {
                probe.escape_seen() || probe.elapsed_ms(&self.ctx.input) >= seconds * 1000
            });
            if done {
                break;
            }
        }
        self.stop_key_probe()
            .unwrap_or_else(|| KeyProbe::new(&self.ctx.input).report())
    }

    /// Choose the screen `run` starts on (the main menu, once ported).
    pub fn set_initial_state(&mut self, factory: InitialState) {
        self.initial_state = Some(factory);
    }

    pub fn is_headless(&self) -> bool {
        self.shell.is_none()
    }

    // -- state stack (forwarders; the stack lives on the context) ----------------------

    pub fn state(&self) -> Option<SharedState> {
        self.ctx.state()
    }

    pub fn states(&self) -> Vec<SharedState> {
        self.ctx.states()
    }

    /// Minimize the game window (see [`SdlShell::minimize`]); a no-op when
    /// headless. The agent server calls this so the operator's keyboard can
    /// never land in the game.
    pub fn minimize_window(&mut self) {
        if let Some(shell) = self.shell.as_mut() {
            shell.minimize();
        }
    }

    /// Undo [`App::minimize_window`]: the window comes back and asks for
    /// focus; a no-op when headless.
    pub fn restore_window(&mut self) {
        if let Some(shell) = self.shell.as_mut() {
            shell.restore();
        }
    }

    pub fn running(&self) -> bool {
        self.ctx.running
    }

    pub fn set_running(&mut self, running: bool) {
        self.ctx.running = running;
    }

    fn queue_player_input(&mut self, event: InputEvent) {
        self.queued_player_input.push(event);
    }

    /// Drop every key the operating system delivers from here on; only
    /// [`PlayerInputFrame::queue_player_input`] can press a key. Focus and
    /// quit events still pass.
    pub fn ignore_operator_keys(&mut self) {
        self.operator_keys_ignored = true;
    }

    /// Undo [`App::ignore_operator_keys`]: the operating system's keys count
    /// again, so a human can take the wheel alongside an agent.
    pub fn allow_operator_keys(&mut self) {
        self.operator_keys_ignored = false;
    }

    pub fn ferry_load_state(&self) -> Option<String> {
        use crate::states::driving::DrivingState;
        use crate::states::driving_menu_states::ferry_terminal::FerryTerminalState;
        let state = self.state()?;
        let state = state.borrow();
        let any = state.as_any();
        let line = |d: &DrivingState| -> Option<String> {
            let ferry = d.job.ferry.as_ref()?;
            let sailing = ferry.sailing().map_or("none".to_string(), |s| {
                format!(
                    "check_in_by {:.2} h, departs {:.2} h, arrives {:.2} h",
                    s.check_in_by_h, s.departs_h, s.arrives_h
                )
            });
            Some(format!(
                "passage {}; {} to {}; sailing {sailing}; fare {:.0} dollars; reposition {}",
                ferry.passage.key(),
                ferry.from,
                ferry.to,
                ferry.fare_usd,
                d.job.bobtail
            ))
        };
        if let Some(drive) = any.downcast_ref::<DrivingState>() {
            return line(drive);
        }
        any.downcast_ref::<FerryTerminalState>()?
            .drive()
            .read(|d| line(d))
            .flatten()
    }

    /// Who chose the station the drive's radio plays (`radio::landing`),
    /// or `None` with no drive on screen.
    pub fn radio_landing(&self) -> Option<&'static str> {
        let state = self.state()?;
        let state = state.borrow();
        let drive = state
            .as_any()
            .downcast_ref::<crate::states::driving::DrivingState>()?;
        Some(drive.radio.landing.status())
    }

    pub fn driving_observation(&self) -> Option<DrivingObservation> {
        let state = self.state()?;
        let state = state.borrow();
        // A Driving School lesson is a drive in a wrapper.
        let any = state.as_any();
        let drive = any
            .downcast_ref::<crate::states::driving::DrivingState>()
            .or_else(|| {
                any.downcast_ref::<crate::states::driving_school::SchoolDrivingState>()
                    .map(crate::states::driving_school::SchoolDrivingState::drive)
            })?;
        Some(DrivingObservation {
            position_mi: drive.trip.position_mi,
            air_ready: drive.trip.truck.air_ready(),
            parking_brake: drive.trip.truck.parking_brake,
            speed_control_armed: drive.speed_control_armed,
            keeper_active: drive.keeper_mph.is_some(),
            cruise_active: drive.cruise_mph.is_some(),
            departure_chain: drive.departure_chain,
            hazard_active: drive.hazard_deadline.is_some(),
            pull_over_active: drive.trip.pull_over_active,
            lane_keeping_full: self.ctx.settings.lane_is_automated(),
            off_pavement: drive.off_pavement(),
            truck_damage_pct: drive.trip.truck.damage_pct,
            cargo_damage_pct: drive.trip.truck.cargo_damage_pct,
            speed_mph: drive.trip.truck.speed_mph(),
            speed_limit_mph: drive.enforced_limit_prev,
            town_limit_assumed: drive
                .trip
                .town_limit_source_at(drive.trip.position_mi)
                .is_some(),
            cruise_set_mph: drive.cruise_mph,
            keeper_mph: drive.keeper_mph,
            imperial: self.ctx.settings.imperial(),
            livestock: drive.livestock().map(|load| LivestockObservation {
                phase: load.phase,
                footing: load.footing,
                limit: load.limit,
                exemption: load.exemption,
                heat: load.heat,
                head: load.head,
                hours_aboard: load.hours_aboard(),
            }),
            keeper_following: drive.keeper_follow.following(),
            time_scale: drive.trip.effective_time_scale(),
            traffic_clock: drive.trip.traffic_clock.label(),
            engine: EngineReadout {
                rpm: drive.trip.truck.rpm,
                gear: drive.trip.truck.transmission.gear,
                throttle: drive.trip.truck.throttle,
                sound_load: drive.engine_audio_throttle,
                speed_mph: drive.trip.truck.speed_mph(),
                grade: drive.trip.truck.grade,
                grip: drive.trip.truck.effective_grip(),
                drive_force_n: drive.trip.truck.drive_force(),
                traction_limit_n: drive.trip.truck.drive_traction_limit(),
                resistance_n: drive.trip.truck.resistance_force(),
            },
            alertness: drive.alertness,
            nod: drive.nod,
            runaway: drive.runaway,
            turbo: drive.turbo.phase,
            driveline: drive.driveline.phase,
            lift_owed: self
                .ctx
                .profile
                .as_ref()
                .and_then(|p| match p.stimulant_loan() {
                    ff_core::sim::stimulant::Loan::Open { amount, due_h, .. } => {
                        Some((amount, due_h - drive.absolute_game_hour(&self.ctx, None)))
                    }
                    ff_core::sim::stimulant::Loan::Clear => None,
                }),
            rest_call: drive.rest_call_state(),
            gate: drive.arrival_gate_query_text(&self.ctx).map(|_| drive.gate),
            arrival: drive
                .destination_arrival_ahead(&self.ctx)
                .map(|arrival| (arrival.key(), arrival.at_mi())),
            jake_zone: drive.jake_zone_notice.key(),
            trains: drive.trains_status_line(),
            road_offer: drive.road_offer(&self.ctx),
            touch_clutch: drive.touch_clutch,
            co_driver: drive.team.as_ref().map(|team| {
                let left = ff_core::models::co_driver::shift_left_min(
                    team.co_driver_hos(&self.ctx),
                    &self.ctx.settings.hos_mode,
                );
                (team.shift, left)
            }),
            #[cfg(feature = "agent-server")]
            street: crate::agent_server::street_readout::street_readout(drive),
            #[cfg(not(feature = "agent-server"))]
            street: None,
            off_wheel_restart_rest_left: drive
                .team
                .as_ref()
                .map(|team| team.off_wheel_hos.restart_remaining_min()),
            off_wheel_rules: drive.team.as_ref().map(|team| team.off_wheel_hos.rules),
            co_driver_handback: drive
                .team
                .as_ref()
                .and_then(|team| team.last_handback.clone()),
            parked_rest: drive.parked_rest.key(),
            window: drive.cab.window(),
            wipers: drive.cab.wipers(),
            fan: drive.cab.fan,
            climate_mode: drive.cab.mode,
            glass: drive.cab.windshield_glass(),
            glass_issue: drive.cab.windshield_issue(),
            clarity: drive.cab.windshield_clarity(),
            frost_level: drive.cab.windshield_frost(),
            fog_level: drive.cab.windshield_fog(),
            weather_service: drive.trip.weather.live_service(),
            weather_source: drive.trip.weather_source_status,
            weather_check: drive.trip.weather.live_check_key(),
            local_area: {
                let (kind, name, _) = drive.local_area_report(self.ctx.world);
                (kind, name)
            },
            weather_station: drive.trip.weather.live_report().map_or_else(
                || "none".to_string(),
                ff_core::sim::weather_report::describe_station,
            ),
            outside: drive.outside.scene,
            outside_bed: drive.outside.nature.bed.map_or("none", |bed| bed.name),
            outside_temperature_c: drive.outside.temperature_c(),
            water: drive.trip.river.water,
            river_named: drive
                .trip
                .river
                .last_named
                .and_then(|i| drive.trip.rivers.get(i))
                .map(|r| format!("{} ({})", r.name, r.kind)),
            bridge: (
                drive.trip.bridge,
                drive
                    .trip
                    .bridge
                    .index()
                    .and_then(|i| drive.trip.bridges.get(i))
                    .map(|b| (b.from_mi, b.to_mi)),
            ),
            road_surface: drive.road_texture.surface,
            tire_song: drive.road_texture.song,
            structure: drive.trip.structure_at_mile(drive.trip.position_mi),
            chain_control: drive.trip.chain_control,
            bond: drive.trip.bond,
            booth_approach: drive.booth_status(),
            full_night: self
                .ctx
                .profile
                .as_ref()
                .map_or(ff_core::sim::hos::FullNight::TenHours, |p| {
                    p.hos.full_night(drive.trip.road_ahead_stays_in_canada())
                }),
            chains: drive.chain_set,
            chain_worker: drive.chain_worker(&self.ctx),
            chain_stop: drive.chain_stop.as_ref().map(|stop| stop.kind),
            chain_wear_pct: drive.trip.truck.chain_wear_pct,
            air_psi: drive.trip.truck.air_pressure_psi(),
            brake: drive.trip.truck.brake,
            cruise_snubbing: drive.cruise_snubbing,
            jake_stage: drive.trip.truck.engine_brake_stage,
            lane: ff_core::sim::lane::lane_of_count(drive.lane.lane, drive.lane.lane_count),
            lane_push: drive.lane_push,
            rear_trailer: drive.trip.truck.doubles_hooked().then(|| {
                let truck = &drive.trip.truck;
                (
                    truck.rear_trailer_lateral_g(
                        drive.lane.transient_lateral_g(),
                        drive.lane.wind_lateral_g,
                    ),
                    truck.rear_trailer_whip_threshold_g(),
                    drive.lane.rear_steer_limit.is_some(),
                )
            }),
            abs: drive.trip.truck.abs_state,
            drive_traction: drive.trip.truck.drive_traction_state,
            climb: drive.trip.truck.climb_state,
            trailer_sway: drive.trip.truck.trailer_sway_state,
            mirror_glance: drive.mirror_glance,
            predictive_cruise: drive.predictive_cruise,
            assisted_lane_change: drive.assisted_lane_change,
            lane_keep_availability: drive.lane_keep_availability,
            driving_physics: drive.trip.truck.physics_mode,
            town_pass: drive.trip.town_pass,
            in_passed_town: drive.trip.passed_town_at(drive.trip.position_mi).is_some(),
        })
    }

    pub fn push_state<S: State + 'static>(&mut self, state: S) {
        self.ctx.push_state(state);
        self.ctx.run_deferred();
    }

    pub fn push_state_with<S: State + 'static>(&mut self, state: S, should_enter: bool) {
        self.ctx.push_state_with(state, should_enter);
        self.ctx.run_deferred();
    }

    pub fn push_shared(&mut self, state: SharedState) {
        self.ctx.push_shared(state);
        self.ctx.run_deferred();
    }

    pub fn pop_state(&mut self) {
        self.ctx.pop_state();
        self.ctx.run_deferred();
    }

    pub fn pop_state_with(&mut self, should_exit: bool, reentry: bool) {
        self.ctx.pop_state_with(should_exit, reentry);
        self.ctx.run_deferred();
    }

    pub fn replace_state<S: State + 'static>(&mut self, state: S) {
        self.ctx.replace_state(state);
        self.ctx.run_deferred();
    }

    pub fn replace_state_with<S: State + 'static>(
        &mut self,
        state: S,
        should_exit: bool,
        reentry: bool,
    ) {
        self.ctx.replace_state_with(state, should_exit, reentry);
        self.ctx.run_deferred();
    }

    pub fn reset_to<S: State + 'static>(&mut self, state: S) {
        self.ctx.reset_to(state);
        self.ctx.run_deferred();
    }

    pub fn reset_to_with<S: State + 'static>(
        &mut self,
        state: S,
        should_exit: bool,
        reentry: bool,
    ) {
        self.ctx.reset_to_with(state, should_exit, reentry);
        self.ctx.run_deferred();
    }

    // -- dispatch ---------------------------------------------------------------------------

    /// Feed a controller event to the manager, then to the active state.
    ///
    /// The manager updates its cached axis/modifier/hot-plug state first and
    /// reports whether the event is an accepted button press for the bound
    /// controller; only those reach the state, so a duplicate from a pad
    /// that enumerates twice can never fire an action a second time.
    pub fn dispatch_controller(&mut self, event: &InputEvent) {
        use crate::controller::ControllerAxis;
        let trigger = |ctx: &GameContext| match event {
            InputEvent::ControllerAxis {
                axis: ControllerAxis::TriggerRight,
                ..
            } => ctx.controller.throttle_target(),
            InputEvent::ControllerAxis {
                axis: ControllerAxis::TriggerLeft,
                ..
            } => ctx.controller.brake_target(),
            _ => 0.0,
        };
        let before = trigger(&self.ctx);
        let forward = self.ctx.controller.process_event(event);
        let toggle_press = self.ctx.settings.toggle_pedals
            && ((before <= 0.05 && trigger(&self.ctx) > 0.05)
                || (matches!(
                    event,
                    InputEvent::ControllerAxis {
                        axis: ControllerAxis::TriggerLeft,
                        ..
                    }
                ) && before < crate::states::driving_updates::PAD_EMERGENCY_BRAKE
                    && trigger(&self.ctx) >= crate::states::driving_updates::PAD_EMERGENCY_BRAKE));
        if (forward || toggle_press) && self.ctx.controller.active() {
            // Back plus Start opens key and button practice over any screen;
            // inside practice it is one more chord to name.
            if let InputEvent::ControllerButtonDown { button, .. } = event {
                let practising = self
                    .ctx
                    .state()
                    .is_some_and(|state| state.borrow().as_any().is::<InputPracticeState>());
                if !practising && opens_input_practice_pad(&self.ctx, *button) {
                    self.ctx.push_state(InputPracticeState::new());
                    self.ctx.run_deferred();
                    return;
                }
            }
            if let Some(state) = self.ctx.state() {
                state.borrow_mut().handle_controller(&mut self.ctx, event);
                self.ctx.run_deferred();
            }
        }
        let generated = self.ctx.controller.take_generated_events();
        if let Some(state) = self.ctx.state() {
            for event in &generated {
                state.borrow_mut().handle_controller(&mut self.ctx, event);
                self.ctx.run_deferred();
            }
        }
    }

    /// Hand a keyboard/window event to the active state.
    ///
    /// Message review gets first refusal on every key press, which is what
    /// makes the review controls work on every screen instead of only the
    /// ones that remembered to call `handle_message_review`. A state that
    /// takes typed text declines them itself.
    pub fn dispatch_to_state(&mut self, event: &InputEvent) {
        let Some(state) = self.ctx.state() else {
            return;
        };
        if let Some((key, mods, _)) = event.key_down() {
            self.ctx.controller.note_keyboard();
            // Shift F1 opens key and button practice over any screen; inside
            // practice it is one more key to name.
            if opens_input_practice(key, mods)
                && !event.key_repeat()
                && !state.borrow().as_any().is::<InputPracticeState>()
            {
                self.ctx.push_state(InputPracticeState::new());
                self.ctx.run_deferred();
                return;
            }
            let consumed = state
                .borrow_mut()
                .handle_message_review(&mut self.ctx, event);
            if consumed {
                self.ctx.run_deferred();
                return;
            }
        }
        state.borrow_mut().handle_event(&mut self.ctx, event);
        self.ctx.run_deferred();
    }

    /// Hand a touch gesture to the active state, or press its key when the
    /// state leaves it to the keyboard table. What happens is chosen by the
    /// screen's touch mode alone ([`crate::touch::route`]).
    ///
    /// Spoken hints follow: from here on they name gestures, until a key or
    /// a controller button is pressed.
    pub fn dispatch_gesture(&mut self, gesture: Gesture) {
        use crate::touch::Route;
        let mode = self.touch_mode();
        let route = crate::touch::route(mode, gesture);
        if route == Route::Keyboard {
            if gesture == Gesture::KeyboardDisconnected {
                self.ctx
                    .release_toggle_pedal_from(TogglePedalSource::Keyboard);
            }
            self.ctx
                .controller
                .set_hardware_keyboard(gesture == Gesture::KeyboardConnected);
            return;
        }
        self.ctx.controller.note_touch();
        // A lift lets go of what the holds pressed, over any screen; only
        // a lift that let go of nothing goes on to the screen.
        if let Some(event) = Self::lift_event(gesture) {
            if self.release_touch_holds(event) {
                return;
            }
        }
        match route {
            Route::Keyboard | Route::Nothing => {}
            Route::Practice => {
                self.state_takes_gesture(gesture);
            }
            Route::StopSpeech => self.ctx.stop_speech(),
            Route::Key(key) => self.press_touch_keys(crate::touch::key_press(key)),
            Route::Screen(key) => {
                if !self.state_takes_gesture(gesture) {
                    if let Some(key) = key {
                        self.press_touch_keys(crate::touch::key_press(key));
                    }
                }
            }
            Route::Lift => {
                self.state_takes_gesture(gesture);
            }
            Route::Menu(row) => {
                let command = self
                    .ctx
                    .bindings
                    .menu_command(row)
                    .unwrap_or(crate::bindings::MenuCommand::Nothing);
                self.run_menu_command(command);
            }
        }
    }

    /// Run a menu command a gesture ran: Stop speech stops it, the screen
    /// answers what it takes (Read it again, Resume from pause), and a
    /// command it leaves goes to it as its key, the way a keyboard player
    /// presses it.
    fn run_menu_command(&mut self, command: crate::bindings::MenuCommand) {
        if command == crate::bindings::MenuCommand::StopSpeech {
            self.ctx.stop_speech();
            return;
        }
        if let Some(state) = self.ctx.state() {
            let taken = state
                .borrow_mut()
                .handle_menu_command(&mut self.ctx, command);
            self.ctx.run_deferred();
            if taken {
                return;
            }
        }
        if let Some(key) = command.key() {
            self.press_touch_keys(crate::touch::key_press(key));
        }
    }

    /// The touch mode of the screen on top; a menu when there is none.
    pub fn touch_mode(&self) -> crate::touch::TouchMode {
        self.ctx
            .state()
            .map_or(crate::touch::TouchMode::Menu, |state| {
                state.borrow().touch_mode()
            })
    }

    /// Offer `gesture` to the screen on top; `true` when it took it.
    fn state_takes_gesture(&mut self, gesture: Gesture) -> bool {
        let Some(state) = self.ctx.state() else {
            return false;
        };
        let taken = state.borrow_mut().handle_gesture(&mut self.ctx, gesture);
        self.ctx.run_deferred();
        taken
    }

    /// Key events a gesture stands for, marked as the screen's.
    fn press_touch_keys(&mut self, events: Vec<InputEvent>) {
        self.ctx.controller.touch_keys = true;
        for event in events {
            self.handle_event(&event);
        }
        self.ctx.controller.touch_keys = false;
    }

    /// Alt+F4 and the window's close button ask, they do not just go.
    ///
    /// Closing the window used to end the process on the spot. Mid-drive that
    /// is destructive and silent: saving happens only at stops, so the leg
    /// being driven is gone and the save still points at the last stop.
    /// Darren lost two routes to a mis-hit Alt+F4 and asked for the same gate
    /// Escape already puts in front of quitting (2026-08-22).
    ///
    /// The second close request is obeyed without further argument. A
    /// confirmation the player cannot get past would be a worse bug than the
    /// one it fixes -- if speech has dropped, or the dialog is somehow
    /// unreachable, Alt+F4 twice always closes the game.
    ///
    /// A phone or tablet never asks. There the close request is the system
    /// ending the app (Android's activity being destroyed, from the app
    /// switcher or for memory), which no answer can refuse, and SDL's
    /// activity waits on the game's thread until it returns: a question here
    /// froze the app until Android offered to close it, and the next start
    /// then offered a crash report. The run is marked as ended cleanly at
    /// once, before the shutdown: Android's launcher kills the process well
    /// under a second after closing it from the app switcher, so a shutdown
    /// slowed by a save or a cloud backup would otherwise read as a crash.
    pub fn handle_close_request(&mut self) {
        #[cfg(windows)]
        log::info!("Window close requested");
        if crate::device::phone() {
            #[cfg(not(target_os = "ios"))]
            crate::problem_reports::end_session();
            self.ctx.running = false;
            return;
        }
        let already_asking = self
            .ctx
            .state()
            .is_some_and(|state| state.borrow().as_any().is::<ConfirmQuitState>());
        if already_asking {
            self.ctx.running = false;
            return;
        }
        let unsaved = self.drive_in_progress();
        self.push_state(ConfirmQuitState::with_unsaved_drive(unsaved));
    }

    /// The station packs' worker results: save changed choices, and speak
    /// a finished download the player started, once no drive is on.
    pub fn poll_radio_packs(&mut self) {
        let speak_now = !self.drive_in_progress();
        let lines = self.ctx.services.radio_packs.poll_lines(speak_now);
        if self
            .ctx
            .services
            .radio_packs
            .save_choices(&mut self.ctx.settings)
        {
            if let Err(e) = self.ctx.settings.save() {
                log::warn!("Could not save settings: {e}");
            }
        }
        for line in lines {
            self.ctx
                .say_with(crate::radio_pack::line_text(line), Say::queued());
        }
    }

    /// Whether a leg is being driven right now, saved nowhere.
    pub fn drive_in_progress(&self) -> bool {
        self.ctx
            .states()
            .iter()
            .any(|state| state.borrow().as_any().is::<DrivingState>())
    }

    /// One event through the loop's switch: focus, quit, controller, state.
    pub fn handle_event(&mut self, event: &InputEvent) {
        if self.ctx.co_driver_away {
            self.handle_player_event_while_away(event);
        } else {
            self.route_event(event);
        }
    }

    /// [`App::handle_event`]'s switch itself.
    fn route_event(&mut self, event: &InputEvent) {
        // Input already queued when iOS took focus must not reapply a
        // control after the background drive let it go.
        if crate::device::iphone()
            && self.app_place() != ff_core::app_lifecycle::AppPlace::Active
            && matches!(
                event,
                InputEvent::KeyDown { .. }
                    | InputEvent::ControllerButtonDown { .. }
                    | InputEvent::ControllerAxis { .. }
                    | InputEvent::Gesture(_)
                    | InputEvent::IosCustomAction(_)
            )
        {
            return;
        }
        match event {
            InputEvent::WindowFocusGained => {
                log::info!("window focus returned");
                // Switching screen readers happens outside the game;
                // re-check speech the moment the player comes back. The
                // keyboard's repeat timing is re-read for the same reason:
                // a player who changed it gets it without a restart.
                self.ctx.speech.request_refresh();
                self.ctx.input.refresh_repeat_timing();
                // Nothing held before the player left is held now, either.
                self.ctx.input.clear_pulses();
                // ...and then the screen gets it too. Python tests focus
                // with its own `if`, not the `elif` chain, so the event
                // carries on to the state; a `match` arm here quietly ate
                // it, and with it the two screens that wait for the player
                // to come back from a browser (online setup) -- it sat silent
                // on return.
                self.dispatch_to_state(event);
            }
            InputEvent::WindowFocusLost => {
                log::info!("window focus lost");
                #[cfg(windows)]
                win_keys::clear_physical_state();
                self.ctx.release_toggle_pedal();
                self.ctx.input.clear();
                self.dispatch_to_state(event);
            }
            InputEvent::Quit => self.handle_close_request(),
            InputEvent::App(event) => self.handle_app_event(*event),
            InputEvent::Gesture(gesture) => self.dispatch_gesture(*gesture),
            InputEvent::IosCustomAction(action) => self.dispatch_ios_custom_action(*action),
            InputEvent::KeyDown {
                key, mods, repeat, ..
            } => {
                // A timed freight action can finish while its select key is
                // still held. Require a new press before the next menu acts.
                if matches!(key, Key::Return | Key::Space | Key::KpEnter)
                    && self.ctx.suppress_held_menu_choice
                {
                    if *repeat {
                        return;
                    }
                    self.ctx.suppress_held_menu_choice = false;
                }
                // After a menu closes, a key held there may still repeat.
                // The cab needs a fresh press before it can use that key.
                if *repeat && !self.ctx.input.physically_down(*key) && self.ctx.top_is_driving() {
                    return;
                }
                self.ctx.input.press(*key, *mods);
                self.dispatch_to_state(event);
            }
            InputEvent::KeyUp { key, mods } => {
                self.ctx.input.release(*key, *mods);
                self.dispatch_to_state(event);
            }
            event if event.is_controller_event() => self.dispatch_controller(event),
            event => self.dispatch_to_state(event),
        }
    }

    /// The per-frame work after the events: controller repeats, the speech
    /// poll, disconnects, cloud notices, audio fades, the duck, the state
    /// update, presence, the achievement notice.
    pub fn tick(&mut self, dt: f64) {
        // The clock remembers which hours rules it counts under, so a
        // switch to the full rules starts the work day and weekly hours
        // fresh instead of out of hours (director ruling, 2026-12-09).
        let mode = self.ctx.settings.hos_mode.clone();
        if let Some(profile) = self.ctx.profile.as_mut() {
            profile.hos.observe_mode(&mode);
        }
        // Auto-repeat (held D-pad left/right) and analog smoothing.
        // Synthetic repeats go straight to the state (bypassing the manager,
        // whose press state must not be reset) and only where the menu
        // wants adjust-repeat -- driving keeps D-pad discrete.
        let repeats = self.ctx.controller.tick(dt);
        if let Some(state) = self.ctx.state() {
            if state.borrow().wants_controller_repeat() {
                for event in &repeats {
                    state.borrow_mut().handle_controller(&mut self.ctx, event);
                    self.ctx.run_deferred();
                }
            } else {
                for event in repeats.iter().filter(|event| {
                    matches!(
                        event,
                        InputEvent::ControllerButtonDown {
                            button: crate::controller::ControllerButton::RightStickUp
                                | crate::controller::ControllerButton::RightStickDown,
                            ..
                        }
                    )
                }) {
                    state.borrow_mut().handle_controller(&mut self.ctx, event);
                    self.ctx.run_deferred();
                }
            }
        }
        // Reconnect speech if the player's screen reader changed.
        self.ctx.speech.poll(dt);
        if let Some(name) = self.ctx.controller.take_connect() {
            // SDL can leave a pad unnamed; the manager then calls it
            // "controller", which would only repeat the opening word.
            let line = if name == "controller" {
                "Controller connected.".to_string()
            } else {
                format!("Controller connected: {name}.")
            };
            self.ctx.say(&line);
        }
        if self.ctx.controller.take_disconnect() {
            self.ctx
                .release_toggle_pedal_from(TogglePedalSource::Controller);
            self.ctx.say(
                "Controller disconnected. You can keep playing with the \
                 keyboard, or reconnect your controller.",
            );
            if let Some(state) = self.ctx.state() {
                state.borrow_mut().on_controller_disconnect(&mut self.ctx);
                self.ctx.run_deferred();
            }
        }
        // Cloud backup refusals speak wherever the player is -- driving or
        // in menus -- not only on the terminal's Save game item: the worker
        // thread queues them and this loop delivers, queued on the normal
        // announcement channel so a backup notice never cuts off urgent
        // driving speech.
        for line in self.ctx.services.cloud.take_announcements() {
            self.ctx.say_with(line, Say::queued());
        }
        // A reviewed career the server accepted: clear its mark silently so
        // the next backup goes up unmarked. A career that is not loaded
        // clears the next time it is accepted.
        for name in self.ctx.services.cloud.take_absolved() {
            if let Some(profile) = self
                .ctx
                .profile
                .as_mut()
                .filter(|p| crate::cloud_saves::cloud_slot_name(&p.name) == name)
            {
                profile.absolve();
                self.ctx.save_profile();
            }
        }
        // Another driver setting off or signing off, when the player asked
        // to hear it: same channel, same reason.
        for line in self.ctx.services.duty.take_announcements() {
            self.ctx.say_with(line, Say::queued());
        }
        // The rap station's pack: its download finishing, said once, and
        // never over a drive.
        self.poll_radio_packs();
        // The JAWS arrow-key script finishing on its own thread.
        for line in self.ctx.services.jaws_script.take_announcements() {
            self.ctx.say_with(line, Say::queued());
        }
        self.ctx.poll_game_center();
        self.ctx.audio.update(dt); // advance time-based audio fades
        self.ctx.update_event_voice_report();
        self.ctx.update_speech_duck(); // restore the mix after speech

        // Which calendar the player hears, for every date the career speaks.
        let live_calendar =
            self.ctx.settings.real_weather && self.ctx.settings.live_weather_controls_calendar;
        if let Some(profile) = self.ctx.profile.as_mut() {
            profile.live_calendar = live_calendar;
        }
        self.co_driver_step(dt);
        let ran_covered = self.run_covered_drive(dt);
        if let Some(state) = self.ctx.state() {
            // A drive that ran under the screens and closed them has had
            // its frame.
            if !ran_covered
                .as_ref()
                .is_some_and(|drive| std::rc::Rc::ptr_eq(drive, &state))
            {
                state.borrow_mut().update(&mut self.ctx, dt);
                self.ctx.run_deferred();
            }
            // A screen with no presence of its own (Settings, help, the
            // drivers list over the pause menu) is still wherever the state
            // under it is. Reading the top alone signed a paused driver off
            // the duty board 20 seconds into a sub-screen (2026-09-28).
            let states = self.ctx.states();
            let presence = states
                .iter()
                .rev()
                .find_map(|s| s.try_borrow().ok()?.presence(&self.ctx));
            let online = states
                .iter()
                .rev()
                .find_map(|s| s.try_borrow().ok()?.online_presence(&self.ctx));
            self.ctx.services.presence.update(presence);
            self.ctx.services.online.update(online);
        }
        if self.ctx.achievement_notice_timer > 0.0 {
            self.ctx.achievement_notice_timer = (self.ctx.achievement_notice_timer - dt).max(0.0);
            if self.ctx.achievement_notice_timer == 0.0 {
                self.ctx.achievement_notice.clear();
            }
        }
    }

    /// The lines the window would show this frame: the state's, capped at
    /// 18 (16 + a blank + the achievement notice while one shows).
    pub fn visible_lines(&self) -> Vec<String> {
        let Some(state) = self.ctx.state() else {
            return Vec::new();
        };
        let base = state.borrow().lines(&self.ctx);
        let mut lines: Vec<String> = if self.ctx.achievement_notice.is_empty() {
            base.into_iter().take(18).collect()
        } else {
            let mut lines: Vec<String> = base.into_iter().take(16).collect();
            lines.push(String::new());
            lines.push(self.ctx.achievement_notice.clone());
            lines
        };
        lines.truncate(18);
        lines
    }

    /// Draw the window: the visual display, or the plain fill when the
    /// player turned it off. Nothing is read from the game while the window
    /// cannot be seen.
    #[cfg(feature = "visuals")]
    pub fn render(&mut self) {
        let Some(shell) = self.shell.as_mut() else {
            return;
        };
        if !self.ctx.settings.visual_display {
            shell.render_plain();
            return;
        }
        if !shell.can_be_seen() {
            return;
        }
        let scene = crate::visuals::Scene::capture(&self.ctx);
        shell.render_scene(scene, &self.ctx.message_log, &self.ctx.translator);
    }

    /// Draw the window: a build without the visual display has only the
    /// plain fill.
    #[cfg(not(feature = "visuals"))]
    pub fn render(&mut self) {
        if let Some(shell) = self.shell.as_mut() {
            shell.render_plain();
        }
    }

    /// One whole frame: pump events, tick, render. `dt` is the frame time.
    pub fn frame(&mut self, dt: f64) {
        self.mark(loop_watch::Phase::Events);
        let mut events = match self.shell.as_mut() {
            Some(shell) => match shell.poll() {
                Some(events) => events,
                None => {
                    log::error!(
                        "event pump failed (controller {}); skipping this batch",
                        if self.ctx.controller.connected() {
                            "connected"
                        } else {
                            "disconnected"
                        }
                    );
                    Vec::new()
                }
            },
            None => Vec::new(),
        };
        #[cfg(target_os = "ios")]
        if let Some((text, cursor)) = self
            .shell
            .as_mut()
            .and_then(SdlShell::take_native_field_edit)
        {
            if let Some(state) = self.ctx.state() {
                state.borrow_mut().apply_ios_field_edit(&text, cursor);
            }
        }
        // The pad's own presses, not the queued ones (the agent server and
        // tests press the game's buttons, which are already the roles).
        events = self
            .bumper_roles
            .map(events, self.ctx.settings.left_bumper_layer);
        if self.operator_keys_ignored {
            events = without_operator_keys(events);
        }
        let used_queued_input = !self.queued_player_input.is_empty();
        events.append(&mut self.queued_player_input);
        // Clock the held-key tracker before this frame's events: a screen
        // reader's re-injected press-and-release pairs are told apart from a
        // finger by which frame they land in (see `app::held_keys`).
        self.ctx.input.begin_frame(dt);
        self.ctx
            .input
            .set_bridge(self.ctx.speech.backend_name().eq_ignore_ascii_case("jaws"));
        #[cfg(windows)]
        if !self.operator_keys_ignored {
            for physical in win_keys::drain_physical_keys() {
                match physical {
                    win_keys::PhysicalKeyEvent::Down(key) => self.ctx.input.physical_press(key),
                    win_keys::PhysicalKeyEvent::Up(key) => self.ctx.input.physical_release(key),
                }
            }
        }
        if let Some(probe) = self.key_probe.as_mut() {
            probe.begin_frame(&self.ctx.input);
        }
        for event in &events {
            self.mark(match event {
                InputEvent::WindowFocusLost => loop_watch::Phase::FocusLost,
                InputEvent::WindowFocusGained => loop_watch::Phase::FocusGained,
                _ => loop_watch::Phase::Input,
            });
            self.handle_event(event);
            if let Some(probe) = self.key_probe.as_mut() {
                probe.note(&self.ctx.input, event);
            }
        }
        if !self.operator_keys_ignored && !used_queued_input {
            if let Some(shell) = self.shell.as_ref() {
                self.ctx
                    .input
                    .reconcile_held(|key| shell.is_key_down(key).unwrap_or(true));
            }
        }
        if let Some(probe) = self.key_probe.as_mut() {
            probe.end_frame(&self.ctx.input);
        }
        self.mark(loop_watch::Phase::Update);
        self.update_tilt(dt);
        self.tick(dt);
        self.co_driver_fast_forward();
        if crate::device::iphone() {
            self.checkpoint_background_drive();
        }
        // iOS can keep ticking with audio while its window has no drawable.
        if !cfg!(target_os = "ios") || self.app_place() == ff_core::app_lifecycle::AppPlace::Active
        {
            self.sync_text_field();
            #[cfg(target_os = "ios")]
            {
                let actions = self.ios_custom_actions();
                if let Some(shell) = self.shell.as_mut() {
                    shell.set_ios_custom_actions(actions, &self.ctx);
                }
            }
            self.mark(loop_watch::Phase::Render);
            self.render();
        }
        self.mark(loop_watch::Phase::BetweenFrames);
    }

    /// Tell the shell whether the active screen takes typed text.
    fn sync_text_field(&mut self) {
        let Some(shell) = self.shell.as_mut() else {
            return;
        };
        let state = self.ctx.state();
        let state = state.as_ref().and_then(|state| state.try_borrow().ok());
        let open = state
            .as_ref()
            .is_some_and(|state| state.captures_text_input());
        #[cfg(target_os = "ios")]
        let open = {
            let field = if open && sdl_shell::voice_over_running() {
                state.as_ref().and_then(|state| state.ios_field())
            } else {
                None
            };
            let native = shell.set_native_field(field, |label| self.ctx.tr(label));
            open && !native
        };
        // With TalkBack suspended and no keyboard plugged in, the game's own
        // talking keyboard types instead of the system's silent one.
        #[cfg(target_os = "android")]
        let open = {
            let talking = open && crate::states::text_entry::talking_keyboard_wanted(&self.ctx);
            shell.set_talking_keyboard(talking);
            open && !talking
        };
        shell.set_text_field(open);
        let practice = self.touch_mode() == crate::touch::TouchMode::Practice;
        let shared = self.ctx.settings.touch_shared_recogniser;
        if let Some(shell) = self.shell.as_mut() {
            shell.set_report_travel(practice);
            shell.set_shared_recogniser(shared);
        }
    }

    /// Main loop. `max_frames` runs that many frames then exits cleanly;
    /// used by the `--smoke` build check.
    pub fn run(&mut self, max_frames: Option<u32>) {
        self.run_with_player_input(max_frames, |_, _| true);
    }

    /// Run the normal windowed loop while a bounded policy stages player
    /// inputs for its next frame. The policy receives only
    /// [`PlayerInputFrame`], so it cannot bypass input dispatch or drive
    /// physics.
    pub fn run_with_player_input<F>(&mut self, max_frames: Option<u32>, mut policy: F)
    where
        F: FnMut(&mut PlayerInputFrame<'_>, f64) -> bool,
    {
        self.ctx.running = true;
        // The station packs: mount checked copies, and fetch the pinned ones
        // off the loop where the player said yes. Before the first screen,
        // which asks whether the stations are installed.
        self.ctx.services.radio_packs.start_from(&self.ctx.settings);
        let factory = self
            .initial_state
            .take()
            .unwrap_or_else(|| Box::new(placeholder_main_menu));
        let first = factory(&mut self.ctx);
        self.push_shared(first);
        boot_timing::mark("first screen");
        self.ctx.services.presence.start(); // after init; never blocks if Discord is absent
        self.ctx.services.online.start(); // opt-in drivers board; dormant unless confirmed
        self.ctx.services.duty.start(); // opt-in on/off duty notices; dormant unless on
        self.ctx.services.cloud.start(); // opt-in save backup; dormant unless confirmed
        self.ctx.services.newspaper.start(); // one read; holds nothing until the site publishes
        self.ctx.services.game_center.start(); // iOS GameKit sign-in; dormant off iOS
        boot_timing::mark("background services started");
        self.loop_watch = loop_watch::LoopWatch::start();
        let mut frames = 0u32;
        while self.ctx.running {
            let dt = self.clock.tick(FPS);
            let keep_running = {
                let mut input = PlayerInputFrame { app: self };
                policy(&mut input, dt)
            };
            if !keep_running {
                self.ctx.running = false;
                break;
            }
            let dt = if std::mem::take(&mut self.world_held) {
                0.0
            } else {
                dt
            };
            self.frame(dt);
            frames += 1;
            if frames == 1 {
                boot_timing::mark("first frame");
            }
            if max_frames.is_some_and(|max| frames >= max) {
                self.ctx.running = false;
            }
        }
        self.shutdown();
    }

    pub fn shutdown(&mut self) {
        // Close the phase clock on the session first, or the save below is
        // charged with every millisecond since launch and the one quit phase
        // a player actually waits on reads as hours (Jessie's log, 2026-09-01:
        // "quit: saved 13292556 ms" for a save that took 700).
        boot_timing::mark("quit: requested");
        if let Some(mut watch) = self.loop_watch.take() {
            watch.shutdown();
            boot_timing::mark("quit: loop watch");
        }
        // No career save here. Every exit from the terminal (Escape, "Quit to
        // main menu", the close button's confirmation) saves on its way out,
        // a drive can only be saved at a stop, and the title has nothing new.
        // The quit-time save only rewrote a matching file -- and each rewrite
        // queued a cloud backup that quit then waited up to five seconds on
        // (Jessie's log, 2026-09-01). Only the settings are written here.
        if let Err(e) = self.ctx.settings.save() {
            log::warn!("Could not save settings: {e}");
        }
        boot_timing::mark("quit: saved");
        // Pump SDL events through every bounded wait below: the window
        // stays up through quit so the screen reader keeps focus for
        // "Installing the update...", and macOS can report an unpumped
        // window as not responding (issue 266). Captures only `self.shell`, so the services borrow
        // freely beside it.
        let shell = &mut self.shell;
        let mut pumps = 0u32;
        let mut longest_gap = Duration::ZERO;
        let mut last_pump = Instant::now();
        let mut pump = || {
            let now = Instant::now();
            longest_gap = longest_gap.max(now - last_pump);
            last_pump = now;
            pumps += 1;
            if let Some(shell) = shell.as_mut() {
                shell.pump_during_quit();
            }
        };
        let presence = self.ctx.services.presence.clone();
        let online = self.ctx.services.online.clone();
        let duty = self.ctx.services.duty.clone();
        let cloud = self.ctx.services.cloud.clone();
        let newspaper = self.ctx.services.newspaper.clone();
        let radio_packs = self.ctx.services.radio_packs.clone();
        run_while_pumping(
            move || {
                let started = Instant::now();
                presence.shutdown();
                log::info!(
                    "quit: rich presence in {} ms",
                    started.elapsed().as_millis()
                );
                let started = Instant::now();
                online.shutdown();
                log::info!(
                    "quit: drivers board in {} ms",
                    started.elapsed().as_millis()
                );
                let started = Instant::now();
                duty.shutdown();
                log::info!("quit: duty watch in {} ms", started.elapsed().as_millis());
                let started = Instant::now();
                cloud.shutdown(); // flushes the final save's backup, bounded
                log::info!("quit: cloud backup in {} ms", started.elapsed().as_millis());
                let started = Instant::now();
                newspaper.shutdown();
                log::info!("quit: newspaper in {} ms", started.elapsed().as_millis());
                let started = Instant::now();
                radio_packs.shutdown();
                log::info!(
                    "quit: station packs in {} ms",
                    started.elapsed().as_millis()
                );
            },
            &mut pump,
        );
        boot_timing::mark("quit: online services");
        self.ctx
            .synth_worker
            .shutdown_pumping(Duration::from_millis(2500), &mut pump);
        boot_timing::mark("quit: synthesized music");
        profile_module::set_save_listener(None);
        self.ctx.controller.shutdown();
        boot_timing::mark("quit: controller");
        self.ctx.audio.shutdown();
        boot_timing::mark("quit: audio");
        self.ctx.speech.shutdown_pumping(&mut pump);
        boot_timing::mark("quit: speech");
        if let Some(shell) = self.shell.take() {
            shell.shutdown_for_process_exit();
        }
        boot_timing::mark("quit: window");
        log::info!(
            "quit: pumped events {pumps} times, longest gap {} ms",
            longest_gap.as_millis()
        );
    }
}

/// Run `work` off the calling thread while `pump` runs on it until the
/// work finishes: each service shutdown keeps its own bound, but the
/// window keeps answering the OS through the total (issue 266). Runs
/// `work` inline when the helper thread cannot be spawned.
fn run_while_pumping(work: impl FnOnce() + Send + 'static, pump: &mut dyn FnMut()) {
    // `Builder::spawn` consumes the closure even when it fails, so hold it
    // in a slot the spawned thread takes; a failed spawn leaves it for
    // the inline fallback.
    let slot = Arc::new(Mutex::new(Some(work)));
    let in_thread = Arc::clone(&slot);
    let handle = std::thread::Builder::new()
        .name("quit-services".into())
        .spawn(move || {
            if let Some(work) = in_thread.lock().unwrap_or_else(|e| e.into_inner()).take() {
                work();
            }
        });
    match handle {
        Ok(handle) => {
            while !handle.is_finished() {
                pump();
                std::thread::sleep(Duration::from_millis(10));
            }
            if handle.join().is_err() {
                log::warn!("quit: the services thread panicked");
            }
        }
        Err(e) => {
            log::warn!("quit: the services thread did not start ({e}); shutting down inline");
            if let Some(work) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() {
                work();
            }
        }
    }
}

/// The `--smoke` build check: prove world data loads, sound assets are
/// readable, and the deepest load path (continuing a career) finds every
/// baked runtime data file -- a missing file must fail the build here, not
/// a player's first Continue career.
pub fn smoke_checks() -> Result<(), String> {
    let _ = get_world();
    crate::audio::verify_sound_assets().map_err(|e| format!("smoke: {e}"))?;
    if ff_core::data::buffs::buff_catalog().is_empty() {
        return Err("smoke: buff catalog is empty".to_string());
    }
    if ff_core::data::curves::leg_curves("aberdeen_sd_us:pierre_sd_us", true).is_empty() {
        return Err("smoke: curve shard is empty".to_string());
    }
    let approaches = ff_core::data::world_local_data::load_facility_approaches(
        &ff_core::data::data_resources::data_path("facility_approaches.json"),
    )
    .map_err(|e| format!("smoke: {e}"))?;
    if approaches.is_empty() {
        return Err("smoke: facility approaches are empty".to_string());
    }
    ff_core::radio::load_radio_catalog(ff_core::data::data_resources::data_root())
        .map_err(|e| format!("smoke: {e}"))?;
    // And that the online driver token can still reach the platform secret
    // store, which a packaged build can lose silently.
    let (store_ok, store_detail) = crate::online_presence::secret_store_report();
    log::info!("Secret store: {store_detail}");
    if !store_ok {
        return Err(format!(
            "Secret store unreachable in this build: {store_detail}"
        ));
    }
    Ok(())
}

/// Prove a packaged headless build can decode its sounds through Hearken.
///
/// The menu's own select sound is read out of the packed sounds and decoded
/// with the codecs the game plays through, without opening a sound device,
/// so a hosted runner with no audio session still proves the pack and the
/// decoders made it into the build.
pub fn smoke_audio_checks() -> Result<(), String> {
    const KEY: &str = "ui/menu_select";
    let (bytes, ext) = crate::audio::hearken_clips::FfClips::sfx(KEY)
        .ok_or_else(|| format!("smoke: {KEY} is not in the packed sounds"))?;
    let info = crate::audio::probe_clip(bytes)
        .map_err(|e| format!("smoke: {KEY}.{ext} does not decode through Hearken: {e}"))?;
    log::info!("Smoke: {KEY}.{ext} decodes at {} Hz", info.sample_rate);
    Ok(())
}

/// Command-line switches `main` understands.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CliOptions {
    /// CI: boot, render a few frames, exit 0.
    pub smoke: bool,
    /// No window: the headless app with the null speech sink.
    pub headless: bool,
    /// The controller diagnostics tool instead of the game.
    pub controller_diagnostics: bool,
}

impl CliOptions {
    pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Self {
        let mut options = Self::default();
        for arg in args {
            match arg.as_str() {
                "--smoke" => options.smoke = true,
                "--headless" => options.headless = true,
                "--controller-diagnostics" => options.controller_diagnostics = true,
                _ => {}
            }
        }
        options
    }
}

/// `freight_fate.app.main()`: the process entry, returning the exit code.
pub fn main_with(options: CliOptions) -> i32 {
    configure_logging();
    boot_timing::mark("start up");
    if options.controller_diagnostics {
        return crate::controller::diagnostics::run_controller_diagnostics();
    }
    let mut guard = crate::single_instance::SingleInstanceGuard::new(
        crate::single_instance::SINGLE_INSTANCE_MUTEX_NAME,
    );
    if !guard.acquire() {
        log::warn!("Freight Fate is already running.");
        return 0;
    }
    boot_timing::mark("single instance check");
    // Before anything is read from the game folder: an update stopped
    // part-way is put back first (the main menu says so).
    crate::updater::note_interrupted_update();
    // Check for a previous crash and start tracking this run.
    crate::problem_reports::begin_session(&ff_core::settings::data_dir());
    // Before the audio engine opens: the sound session plays through the
    // silent switch, mixes with other apps' sound, and its interruptions
    // reach the loop.
    #[cfg(target_os = "ios")]
    {
        lifecycle::native::install();
        lifecycle::note_launch_place();
    }
    let code = run_game(&options);
    #[cfg(not(target_os = "ios"))]
    crate::problem_reports::end_session();
    guard.release();
    boot_timing::mark("quit: done");
    code
}

fn run_game(options: &CliOptions) -> i32 {
    let max_frames = options.smoke.then_some(5);
    if options.smoke {
        if let Err(e) = smoke_checks() {
            return fatal_startup_error(e);
        }
        if options.headless {
            if let Err(e) = smoke_audio_checks() {
                return fatal_startup_error(e);
            }
        }
        boot_timing::mark("smoke checks");
    }
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut app = if options.headless {
            App::new_headless(Box::new(NullSpeech))
        } else {
            match App::new() {
                Ok(app) => app,
                Err(e) => return fatal_startup_error(e),
            }
        };
        app.run(max_frames);
        0
    }));
    match result {
        Ok(code) => code,
        Err(_) => {
            // The hook logs the panic. Only record it as a crash once it
            // escapes the game: SDL can recover from a panic in its pump.
            #[cfg(target_os = "ios")]
            crate::problem_reports::record_ios_crash(crate::problem_reports::IosCrash::Panic);
            log::error!("Fatal error");
            1
        }
    }
}

fn fatal_startup_error(error: impl std::fmt::Display) -> i32 {
    #[cfg(target_os = "ios")]
    crate::problem_reports::record_ios_crash(crate::problem_reports::IosCrash::FatalError);
    log::error!("Fatal error: {error}");
    1
}

#[cfg(test)]
mod tests {
    use super::{run_while_pumping, staged_road_handoff};
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    #[test]
    fn run_while_pumping_pumps_until_the_work_finishes() {
        // The work finishes only after it has seen three pumps, so the test
        // pins "keeps pumping while the work runs" without betting on how
        // many 10 ms sleeps a busy CI runner fits into a fixed window. The
        // deadline only stops a broken pump loop from hanging the run.
        let pumps = Arc::new(AtomicU32::new(0));
        let seen = Arc::clone(&pumps);
        let saw_pumps = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&saw_pumps);
        run_while_pumping(
            move || {
                let deadline = Instant::now() + Duration::from_secs(10);
                while seen.load(Ordering::SeqCst) < 3 && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(1));
                }
                flag.store(seen.load(Ordering::SeqCst) >= 3, Ordering::SeqCst);
            },
            &mut || {
                pumps.fetch_add(1, Ordering::SeqCst);
            },
        );
        assert!(
            saw_pumps.load(Ordering::SeqCst),
            "the work finished without the loop pumping, got {} pumps",
            pumps.load(Ordering::SeqCst)
        );
    }

    #[test]
    fn staged_handoff_does_not_invent_truck_state() {
        let text = staged_road_handoff("Seattle departure", 0.0);

        assert_eq!(
            text,
            "Staged: Seattle departure. You take the wheel 0.0 miles up the road."
        );
    }
}

/// The operating system's key events removed; everything else (focus, quit,
/// controller) kept in order.
pub fn without_operator_keys(events: Vec<InputEvent>) -> Vec<InputEvent> {
    events
        .into_iter()
        .filter(|event| !matches!(event, InputEvent::KeyDown { .. } | InputEvent::KeyUp { .. }))
        .collect()
}

#[cfg(test)]
mod operator_keys_tests {
    use super::without_operator_keys;
    use crate::states::base::{InputEvent, Key, Mods};

    #[test]
    fn operator_keys_are_dropped_and_the_rest_kept_in_order() {
        let events = vec![
            InputEvent::WindowFocusGained,
            InputEvent::KeyDown {
                key: Key::Space,
                mods: Mods::NONE,
                text: Some(' '),
                repeat: false,
            },
            InputEvent::KeyUp {
                key: Key::Space,
                mods: Mods::NONE,
            },
            InputEvent::Quit,
        ];
        let kept = without_operator_keys(events);
        assert!(matches!(
            kept.as_slice(),
            [InputEvent::WindowFocusGained, InputEvent::Quit]
        ));
    }
}
