//! Team driving: the co-driver at the wheel (owner design, 2026-10-17).
//!
//! A long load can run as a team. The player hands the wheel over from the
//! pause menu, rides along in the sleeper or sleeps through the shift, and
//! takes it back with the same menu. While the co-driver drives:
//!
//! - **They use the player's own controls.** [`pilot`] decides each frame
//!   which pedal is down and which key to press, and the frame reads those
//!   through [`DrivingState::held`] in place of the keyboard and the pad.
//!   Every assist is on (the player's own set is stashed in settings and
//!   never written to the file), the box is automatic, and the screens a
//!   stop opens are worked by [`overlay`] through the same menu keys.
//! - **The logbooks swap.** The profile's clock is always the clock of
//!   whoever is driving, so every rule that reads it -- warnings, the
//!   inspection's hours check, the C readout -- reads the co-driver's while
//!   they drive. The player's own clock sits here and gets sleeper-berth
//!   time; the co-driver's sits here and gets the same while the player
//!   drives.
//! - **The road goes quiet.** `GameContext::co_driver_away` holds back
//!   every line the player did not ask for; only the summon speaks.
//! - **They hand back** when their shift ends, when the delivery is in, or
//!   when something comes up only the driver can decide.
//!
//! Nothing here is saved while the co-driver is at the wheel: a drive that
//! is saved, quit or resumed always resumes with the player driving.

pub mod customs;
pub mod handover;
pub mod notes;
pub mod overlay;
pub mod pilot;
pub mod radio;
pub mod readouts;
pub mod settle;
pub mod shift;
pub mod shoulder;
pub mod sleep_ahead;
mod sleep_gate;
pub mod stop_work;

use serde_json::{json, Map, Value};

use ff_core::models::co_driver::{self, CoDriver, PairingReason};
use ff_core::sim::hos::{self, HosClock};
use ff_core::sim::team_shift::{TeamShift, TeamShiftEvent};

use crate::app::{GameContext, TRANSCRIPT_TARGET};
use crate::bindings::Action;
use crate::states::driving::DrivingState;
use crate::states::driving_core::*;

use pilot::Pilot;
use radio::RadioMood;

/// How the player spends the co-driver's shift.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeamMode {
    /// The drive plays out at the normal pace.
    RideAlong,
    /// The shift runs ahead without waiting, and the player wakes up where
    /// the truck got to.
    SleepThrough,
}

/// The pedals the co-driver is holding this frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pedals {
    pub accelerate: bool,
    pub brake: bool,
}

/// What happened on one shift, for the wake-up summary.
#[derive(Debug, Clone, Default)]
pub struct ShiftLog {
    pub miles: f64,
    pub game_minutes: f64,
    pub fuel_stops: Vec<String>,
    /// What the co-driver's fuel cost the player on this shift.
    pub fuel_spent: f64,
    pub scales: Vec<String>,
    pub notes: Vec<String>,
    /// The player's cycle restarted while the co-driver held the wheel:
    /// hours were on it at the handover and the berth time cleared them.
    pub cycle_restarted: bool,
}

/// The sentence a handback adds after the rest sentence when the berth
/// time restarted the player's cycle.
pub fn cycle_restarted_sentence(log: &ShiftLog) -> Option<&'static str> {
    log.cycle_restarted.then_some("Your weekly hours reset.")
}

/// The co-driver while they hold the wheel.
pub struct Wheel {
    pub mode: TeamMode,
    pub pedals: Pedals,
    pub pilot: Pilot,
    pub radio: RadioMood,
    pub log: ShiftLog,
    /// Why they are handing back, once they are.
    pub summon: Option<String>,
    /// The player still needed rest when they handed over, so the shift
    /// ends once that rest is in.
    pub player_rest_owed: bool,
    /// The truck's damage the co-driver knows about: what it had at the
    /// handover, and any animal strike they drove on from. More than this
    /// is damage they hand back for.
    pub damage_seen: f64,
    /// On-duty minutes on the player's cycle at the handover, to tell at
    /// the handback whether the berth time restarted it.
    pub cycle_used_before: f64,
}

/// The co-driver for this load.
pub struct TeamDrive {
    pub co_driver: &'static CoDriver,
    pub reason: PairingReason,
    /// The logbook the profile is not holding: the co-driver's while the
    /// player drives, the player's while the co-driver does.
    pub off_wheel_hos: HosClock,
    /// Miles the co-driver drove on this load.
    pub co_driver_mi: f64,
    pub wheel: Option<Wheel>,
    /// The last wake-up summary, kept for the Driver screen.
    pub last_summary: Vec<String>,
    /// Where the co-driver's shift stands. Moved only through
    /// [`DrivingState::team_shift_event`].
    pub shift: TeamShift,
    /// Why the co-driver last handed the wheel back (the summon's reason
    /// key), for the agent server's `status`. Not saved.
    pub last_handback: Option<String>,
}

impl TeamDrive {
    pub fn new(co_driver: &'static CoDriver, reason: PairingReason) -> Self {
        Self {
            co_driver,
            reason,
            off_wheel_hos: HosClock::new(),
            co_driver_mi: 0.0,
            wheel: None,
            last_summary: Vec::new(),
            shift: TeamShift::Bunk,
            last_handback: None,
        }
    }

    /// The co-driver's logbook, wherever it is right now.
    pub fn co_driver_hos<'a>(&'a self, ctx: &'a GameContext) -> &'a HosClock {
        if self.wheel.is_some() {
            hos_of(ctx)
        } else {
            &self.off_wheel_hos
        }
    }

    /// The player's logbook, wherever it is right now.
    pub fn player_hos<'a>(&'a self, ctx: &'a GameContext) -> &'a HosClock {
        if self.wheel.is_some() {
            &self.off_wheel_hos
        } else {
            hos_of(ctx)
        }
    }

    /// The snapshot record. Always written as if the player held the wheel,
    /// because that is how a saved drive resumes.
    pub fn snapshot(&self, ctx: &GameContext) -> Value {
        json!({
            "co_driver": self.co_driver.key,
            "reason": reason_key(self.reason),
            "co_driver_hos": self.co_driver_hos(ctx).to_dict(),
            "player_hos": self.player_hos(ctx).to_dict(),
            "co_driver_mi": self.co_driver_mi,
            "last_summary": self.last_summary,
        })
    }

    /// Rebuild from [`TeamDrive::snapshot`]; the player's logbook goes back
    /// into the profile if the save caught the co-driver at the wheel.
    pub fn from_snapshot(ctx: &mut GameContext, data: &Map<String, Value>) -> Option<Self> {
        let key = data.get("co_driver")?.as_str()?;
        let member = co_driver::co_driver(key)?;
        let reason = data
            .get("reason")
            .and_then(Value::as_str)
            .map(reason_from_key)
            .unwrap_or(PairingReason::Classmate);
        let mut team = TeamDrive::new(member, reason);
        if let Some(hos) = data.get("co_driver_hos") {
            team.off_wheel_hos = HosClock::from_dict(hos);
        }
        if let Some(hos) = data.get("player_hos") {
            *hos_mut_of(ctx) = HosClock::from_dict(hos);
        }
        team.co_driver_mi = data
            .get("co_driver_mi")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        team.last_summary = data
            .get("last_summary")
            .and_then(Value::as_array)
            .map(|lines| {
                lines
                    .iter()
                    .filter_map(|line| line.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        Some(team)
    }
}

fn reason_key(reason: PairingReason) -> &'static str {
    match reason {
        PairingReason::FirstTeam => "first",
        PairingReason::Classmate => "classmate",
        PairingReason::Hire => "hire",
        PairingReason::Meridian => "meridian",
        PairingReason::Trainer => "trainer",
    }
}

fn reason_from_key(key: &str) -> PairingReason {
    match key {
        "first" => PairingReason::FirstTeam,
        "hire" => PairingReason::Hire,
        "meridian" => PairingReason::Meridian,
        "trainer" => PairingReason::Trainer,
        _ => PairingReason::Classmate,
    }
}

impl DrivingState {
    /// Where the co-driver's shift stands; in the bunk with no team.
    pub fn team_shift(&self) -> TeamShift {
        self.team
            .as_ref()
            .map_or(TeamShift::Bunk, |team| team.shift)
    }

    /// Move the co-driver's shift, and log the move.
    pub fn team_shift_event(&mut self, event: TeamShiftEvent) {
        let Some(team) = self.team.as_mut() else {
            return;
        };
        let next = team.shift.next(event);
        if next != team.shift {
            log::info!(
                target: TRANSCRIPT_TARGET,
                "[co-driver] shift {} -> {} ({event:?})",
                team.shift.key(),
                next.key()
            );
        }
        team.shift = next;
    }

    /// Whether the co-driver holds the wheel right now.
    pub fn co_driver_driving(&self) -> bool {
        self.team.as_ref().is_some_and(|team| team.wheel.is_some())
    }

    /// Whether this held control is down: the co-driver's pedals while they
    /// drive, the player's keys or touch holds otherwise. The co-driver never steers
    /// or touches the emergency brake; the assists do the one and the
    /// automatic braking the other.
    pub fn held(&self, ctx: &GameContext, action: Action) -> bool {
        match self.team.as_ref().and_then(|team| team.wheel.as_ref()) {
            Some(wheel) => match action {
                Action::Accelerate => wheel.pedals.accelerate,
                Action::Brake => wheel.pedals.brake,
                _ => false,
            },
            None => ctx.control_held(action),
        }
    }

    /// Whether the controller's sticks and triggers are live: never while
    /// the co-driver drives.
    pub fn pad_live(&self, ctx: &GameContext) -> bool {
        ctx.controller.active() && !self.co_driver_driving()
    }

    /// Whether this load has a co-driver aboard: a team load, or one the
    /// dock offered a co-driver for. Dispatch pairs the team before the
    /// load leaves, so nobody joins or leaves on the road, whatever the
    /// player's hours do after (owner, 2026-11-09).
    pub fn team_available(&self) -> bool {
        if self.phase != DRIVE_PHASE_DELIVERY || self.trip.finished {
            return false;
        }
        self.team.is_some() || self.job.team
    }

    /// Whether the loaded departure takes a co-driver along: the dock's own
    /// test, a team load or one long enough that driving it alone needs a
    /// sleep.
    pub fn team_at_departure(&self, ctx: &GameContext) -> bool {
        if self.phase != DRIVE_PHASE_DELIVERY || self.trip.finished {
            return false;
        }
        if self.job.team {
            return true;
        }
        // The planner's own pace for the road ahead, curves and towns
        // included.
        let drive_min_left = ff_core::models::jobs::route_drive_hours(
            Some(&self.trip.route),
            self.trip.position_mi,
            Some(ctx.world),
        ) * 60.0;
        let mode = ctx.settings.hos_mode.clone();
        co_driver::team_worthwhile(self.team_player_hos(ctx), &mode, drive_min_left)
    }

    fn team_player_hos<'a>(&'a self, ctx: &'a GameContext) -> &'a HosClock {
        match &self.team {
            Some(team) => team.player_hos(ctx),
            None => hos_of(ctx),
        }
    }

    /// Pair a co-driver for this load if there is none yet: at the loaded
    /// departure, or when the dock hands them the wheel.
    pub fn ensure_team(&mut self, ctx: &mut GameContext) {
        if self.team.is_some() {
            return;
        }
        let pairing = self.team_pairing(ctx);
        let mut team = TeamDrive::new(pairing.co_driver, pairing.reason);
        // They start the load rested, from the bunk.
        team.off_wheel_hos.sleep();
        // A sandbox scenario's counters, for a drive that starts short.
        if let Some(staged) = ctx.playtest_co_driver_hos.take() {
            staged.apply(&mut team.off_wheel_hos);
        }
        self.team = Some(team);
    }

    /// The line naming the co-driver, for the handover.
    pub fn team_pairing_line(&self, ctx: &GameContext) -> String {
        let Some(team) = &self.team else {
            return String::new();
        };
        let pairing = co_driver::Pairing {
            co_driver: team.co_driver,
            reason: team.reason,
        };
        let carrier = ff_core::models::career::carrier_name_of(profile_of(ctx));
        co_driver::pairing_line(&pairing, &carrier)
    }

    /// Hand the wheel to the co-driver.
    pub fn hand_wheel_to_co_driver(&mut self, ctx: &mut GameContext, mode: TeamMode) {
        self.ensure_team(ctx);
        let radio_on = self.radio.enabled;
        let Some(team) = self.team.as_mut() else {
            return;
        };
        if team.wheel.is_some() {
            return;
        }
        self.rejoin_parked_rest(ctx);
        let Some(team) = self.team.as_mut() else {
            return;
        };
        ctx.release_toggle_pedal();
        std::mem::swap(hos_mut_of(ctx), &mut team.off_wheel_hos);
        let player_rest_owed = !co_driver::fully_rested(&team.off_wheel_hos);
        let cycle_used_before = team.off_wheel_hos.cycle_used_min();
        let seed = self.trip_seed + self.trip.game_minutes as i64;
        team.wheel = Some(Wheel {
            mode,
            pedals: Pedals::default(),
            pilot: Pilot::new(),
            radio: RadioMood::new(team.co_driver, radio_on, seed),
            log: ShiftLog::default(),
            summon: None,
            player_rest_owed,
            damage_seen: self.trip.truck.damage_pct,
            cycle_used_before,
        });
        let co_driver_name = team.co_driver.name;
        self.team_shift_event(TeamShiftEvent::HandedOver);
        ctx.settings.hand_assists_to_co_driver();
        // The co-driver drives the automatic box. Set here, not by the
        // frame, which would announce it as the player's own change.
        self.trip.truck.transmission.automatic = ctx.settings.automatic_transmission;
        ctx.co_driver_away = true;
        ctx.sync_cue_mute();
        if mode == TeamMode::SleepThrough {
            // The road's lines in flight are for a driver who is now asleep:
            // none is handed back at the wake-up summary.
            ctx.stop_event_speech();
            ctx.co_driver_fast_forward = true;
            self.stop_radio_fringe(ctx);
            ctx.audio.set_radio_voicing(None);
            ctx.apply_volumes();
            ctx.audio
                .play_music_loop(ff_core::music::SLEEPER_BERTH_TRACK_KEY, 600);
        }
        // Nothing the player was holding carries over to the co-driver.
        self.brake_latch = Default::default();
        self.nod.next(NodEvent::WheelHandedOver);
        log::info!(
            target: TRANSCRIPT_TARGET,
            "[co-driver] {co_driver_name} takes the wheel ({mode:?})"
        );
    }

    /// Give the wheel back to the player. Returns the shift's log.
    pub fn take_wheel_back(&mut self, ctx: &mut GameContext) -> Option<ShiftLog> {
        let team = self.team.as_mut()?;
        let mut wheel = team.wheel.take()?;
        std::mem::swap(hos_mut_of(ctx), &mut team.off_wheel_hos);
        // Berth time is off duty, so a long enough shift restarts the
        // player's cycle (34 hours, 36 under Canadian rules; owner ruling
        // 2026-11-28). Said once, at the handback, and only under the full
        // rules: Relaxed has no weekly hours.
        wheel.log.cycle_restarted = hos::cycle_limit(&ctx.settings.hos_mode).is_some()
            && hos_of(ctx).cycle_restarted_since(wheel.cycle_used_before);
        self.team_shift_event(TeamShiftEvent::TakenBack);
        ctx.settings.take_assists_back();
        self.trip.truck.transmission.automatic = ctx.settings.automatic_transmission;
        ctx.co_driver_away = false;
        ctx.sync_cue_mute();
        if std::mem::take(&mut ctx.co_driver_fast_forward) {
            ctx.audio.stop_music_with(400);
            ctx.apply_volumes();
            self.apply_radio_voicing(ctx);
            if self.radio.enabled && self.trip.truck.engine_on {
                self.play_radio_current(ctx);
            }
        }
        log::info!(
            target: TRANSCRIPT_TARGET,
            "[co-driver] hands back after {:.1} miles",
            wheel.log.miles
        );
        Some(wheel.log)
    }

    /// The per-frame team bookkeeping, run with the hours: the logbook not
    /// in use rests, the player's fatigue clears while the co-driver drives,
    /// and the co-driver's miles add up.
    pub fn update_team_hours(&mut self, ctx: &mut GameContext, gm: f64) {
        // The trip's own distance this frame: the time compression is in
        // it, where speed times the real frame time would leave it out.
        let miles = self.trip.last_moved_mi.max(0.0);
        let Some(team) = self.team.as_mut() else {
            return;
        };
        team.off_wheel_hos.sleeper(gm);
        let Some(wheel) = team.wheel.as_mut() else {
            return;
        };
        team.co_driver_mi += miles;
        wheel.log.miles += miles;
        wheel.log.game_minutes += gm;
        let profile = profile_mut_of(ctx);
        profile.fatigue = (profile.fatigue - co_driver::sleeper_fatigue_relief(gm)).max(0.0);
    }
}

impl DrivingState {
    /// Minutes a stop's menu spent, for whoever is off the wheel: the
    /// sleeper berth on their logbook, and the shift's log while the
    /// co-driver drives.
    pub fn team_menu_minutes(&mut self, ctx: &mut GameContext, minutes: f64) {
        let Some(team) = self.team.as_mut() else {
            return;
        };
        team.off_wheel_hos.sleeper(minutes);
        let Some(wheel) = team.wheel.as_mut() else {
            return;
        };
        wheel.log.game_minutes += minutes;
        let profile = profile_mut_of(ctx);
        profile.fatigue = (profile.fatigue - co_driver::sleeper_fatigue_relief(minutes)).max(0.0);
    }
}

/// What the co-driver says when they need the player back.
fn summon_line(co_driver_name: &str, reason: &str) -> String {
    match reason {
        "gate" => format!("{co_driver_name} has the truck at the receiver's gate."),
        "hours up" => {
            format!("{co_driver_name} has parked and hands you the wheel. Their hours are up.")
        }
        "hours up, yours reach" => format!(
            "{co_driver_name} has parked and hands you the wheel. Their hours are up, and yours reach the \
             receiver."
        ),
        "shoulder hours" => format!(
            "{co_driver_name} stopped on the shoulder with no lot in reach and hands you the wheel. Their \
             hours are up."
        ),
        "shoulder hours, yours reach" => format!(
            "{co_driver_name} stopped on the shoulder with no lot in reach and hands you the wheel. Their \
             hours are up, and yours reach the receiver."
        ),
        "shoulder break" => {
            format!("{co_driver_name} stopped on the shoulder and hands you the wheel. Their break is due.")
        }
        "rested" => format!("{co_driver_name} has parked and hands you the wheel. Your 10-hour rest is in."),
        "slept on" => format!(
            "{co_driver_name} parked when their hours ran out, and you slept on. Your 10-hour rest is in."
        ),
        "shoulder" => format!(
            "{co_driver_name} pulled onto the shoulder when their hours ran out, with no lot in reach, and \
             you slept on there. Your 10-hour rest is in."
        ),
        "last lot" => format!(
            "{co_driver_name} has parked for the end of their shift. Their hours run out before the next place to park."
        ),
        "damage" => format!("{co_driver_name} needs you. The truck took damage."),
        "fuel" => format!("{co_driver_name} needs you. The tank is empty."),
        "off the road" => format!("{co_driver_name} needs you. The truck has left the road."),
        "stalled" => format!("{co_driver_name} needs you. The truck is stopped and will not go on."),
        "money" => format!("{co_driver_name} needs you. There is not enough money for fuel."),
        "roadside" => format!("{co_driver_name} needs you. A trooper has the truck stopped."),
        "parking" => format!("{co_driver_name} needs you. The lot is full."),
        "chains" => format!(
            "{co_driver_name} needs you. The chain control is holding the truck, and there are no chains aboard."
        ),
        "screen" | "stop" => format!("{co_driver_name} has the truck stopped and needs you to choose what to do."),
        _ => format!("{co_driver_name} needs you to decide this one."),
    }
}

/// Woken before the rest was in: how much of it the player had.
///
/// After a slept-through shift whose sleep was the whole of the rest so far,
/// "You slept" already gave the time, so the line says what is left instead.
fn rest_short_line(
    owed: bool,
    player: &HosClock,
    slept_min: Option<f64>,
    ctx: &GameContext,
) -> Option<String> {
    let mode = &ctx.settings.hos_mode;
    if !owed || !co_driver::enforced(mode) {
        return None;
    }
    if co_driver::fully_rested(player) {
        return None;
    }
    let rested = co_driver::rested_min(player);
    if slept_min.is_some_and(|slept| (slept - rested).abs() < 1.0) {
        return Some(format!(
            "{} of your 10-hour rest still to go.",
            hos::duration_text(co_driver::rest_left_min(player) / 60.0)
        ));
    }
    Some(format!(
        "You had {} of your 10-hour rest.",
        hos::duration_text(rested / 60.0)
    ))
}

/// The wake-up summary after a slept-through shift.
fn wake_summary(co_driver_name: &str, log: &ShiftLog, distance_text: &str) -> String {
    let hours = log.game_minutes / 60.0;
    let slept = if hours >= 1.0 {
        format!("You slept {} hours.", ff_core::pyfmt::fmt_f(hours, 1))
    } else {
        format!("You slept {} minutes.", log.game_minutes.round())
    };
    let mut drove = format!("{co_driver_name} drove {distance_text}");
    if let Some(stop) = log.fuel_stops.last() {
        drove.push_str(&format!(" and fueled at {stop}"));
    }
    drove.push('.');
    if log.fuel_spent > 0.0 {
        let cost = ff_core::models::solvency::money_text(log.fuel_spent);
        drove.push(' ');
        drove.push_str(&format!("Fuel on this shift cost {cost}."));
    }
    let mut summary = format!("{slept} {drove}");
    for note in &log.notes {
        summary.push(' ');
        summary.push_str(note);
    }
    summary
}

impl DrivingState {
    /// The co-driver hands back: the wheel is the player's again, the sound
    /// comes back, and one line says why.
    pub fn co_driver_summon(&mut self, ctx: &mut GameContext, reason: &str) {
        let Some(team) = self.team.as_ref() else {
            return;
        };
        let co_driver_name = team.co_driver.name;
        let mode = team.wheel.as_ref().map(|wheel| wheel.mode);
        let owed_rest = team
            .wheel
            .as_ref()
            .is_some_and(|wheel| wheel.player_rest_owed);
        // The rest on the shoulder is slept while the co-driver still holds
        // the wheel, so it goes on the player's logbook as the sleeper.
        let shoulder = if reason == "shoulder" {
            self.co_driver_sleeps_on_shoulder(ctx)
        } else {
            Vec::new()
        };
        let Some(log) = self.take_wheel_back(ctx) else {
            return;
        };
        log::info!(target: TRANSCRIPT_TARGET, "[co-driver] summons the driver: {reason}");
        let mut lines = Vec::new();
        if mode == Some(TeamMode::SleepThrough) {
            let distance_text = ctx.settings.distance_text(log.miles, false);
            lines.push(wake_summary(co_driver_name, &log, &distance_text));
        }
        if reason == "roadside" && self.trip.police_words().is_canadian() {
            // The stop is where the truck is: the country it happened in.
            lines.push(format!(
                "{co_driver_name} needs you. Police have the truck stopped."
            ));
        } else {
            lines.push(summon_line(co_driver_name, reason));
        }
        lines.extend(shoulder);
        let slept_min = (mode == Some(TeamMode::SleepThrough)).then_some(log.game_minutes);
        // Straight after "yours reach the receiver", a line about the rest
        // still owed reads as an instruction to go and rest; the rest is on
        // the Driver screen and the logbook (director, 2026-11-21).
        let yours_reach = reason.ends_with("yours reach");
        let short = (!yours_reach)
            .then(|| rest_short_line(owed_rest, self.player_hos_now(ctx), slept_min, ctx))
            .flatten();
        if let Some(short) = short {
            lines.push(short);
        }
        lines.extend(cycle_restarted_sentence(&log).map(str::to_string));
        if let Some(team) = self.team.as_mut() {
            team.last_summary = lines.clone();
            team.last_handback = Some(reason.to_string());
        }
        ctx.audio.play("ui/notify");
        let text = lines.join(" ");
        ctx.player_asked(|ctx| ctx.say_with(text, crate::app::Say::new()));
    }

    /// The player wakes themselves and takes the wheel back. A slept-through
    /// shift gets the same wake summary a hand-back gives, so the stops,
    /// fuel and customs the shift brought are heard either way; then the
    /// rest still owed and a finished cycle restart.
    pub fn wake_and_take_wheel_back(&mut self, ctx: &mut GameContext) -> Vec<String> {
        let Some(team) = self.team.as_ref() else {
            return Vec::new();
        };
        let co_driver_name = team.co_driver.name;
        let mode = team.wheel.as_ref().map(|wheel| wheel.mode);
        let owed_rest = team
            .wheel
            .as_ref()
            .is_some_and(|wheel| wheel.player_rest_owed);
        let Some(log) = self.take_wheel_back(ctx) else {
            return Vec::new();
        };
        let mut lines = Vec::new();
        let slept_min = (mode == Some(TeamMode::SleepThrough)).then_some(log.game_minutes);
        if slept_min.is_some() {
            let distance_text = ctx.settings.distance_text(log.miles, false);
            lines.push(wake_summary(co_driver_name, &log, &distance_text));
        }
        lines.push("You have the wheel.".to_string());
        if let Some(short) = rest_short_line(owed_rest, self.player_hos_now(ctx), slept_min, ctx) {
            lines.push(short);
        }
        lines.extend(cycle_restarted_sentence(&log).map(str::to_string));
        if let Some(team) = self.team.as_mut() {
            team.last_summary = lines.clone();
        }
        lines
    }

    /// The co-driver chose a row on a stop's screen: keep the shift's log,
    /// and a stop they are leaving is no longer one they are making for.
    pub fn note_co_driver_choice(&mut self, _ctx: &mut GameContext, label: &str) {
        let here = self.trip.nearest_stop_within(1.5).cloned();
        let Some(wheel) = self.team.as_mut().and_then(|team| team.wheel.as_mut()) else {
            return;
        };
        if label.starts_with("Refuel") {
            if let Some(stop) = &here {
                wheel.log.fuel_stops.push(stop.spoken_name());
            }
            return;
        }
        let done = label == "Back to the road"
            || label.starts_with("Take a 30-minute break")
            || label.starts_with("Drive on to the next stop");
        if !done {
            return;
        }
        // The stop is done with, here or at the one they had planned: the
        // plan goes with it, or the truck pulls in again further on with
        // nothing to do there.
        let plan = wheel.pilot.making_for.take().map(|(key, _)| key);
        let here = here.map(|stop| stop.key());
        let finished = |key: &String| Some(key) == plan.as_ref() || Some(key) == here.as_ref();
        if self.trip.planned_stop_key.as_ref().is_some_and(finished) {
            self.trip.planned_stop_key = None;
        }
        if self.selected_stop_key.as_ref().is_some_and(finished) {
            self.clear_selected_stop_intent();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{summon_line, wake_summary, ShiftLog};
    use ff_core::l10n::{Catalog, Translator};

    #[test]
    fn the_wake_summary_says_what_the_co_drivers_fuel_cost() {
        let log = ShiftLog {
            miles: 324.0,
            game_minutes: 324.0,
            fuel_stops: vec!["Pilot Travel Center Stratford".into()],
            fuel_spent: 1010.4,
            ..ShiftLog::default()
        };
        assert_eq!(
            wake_summary("Dan", &log, "522 kilometers"),
            "You slept 5.4 hours. Dan drove 522 kilometers and fueled at \
             Pilot Travel Center Stratford. Fuel on this shift cost 1,010 dollars."
        );
        let unpaid = ShiftLog {
            fuel_spent: 0.0,
            ..log
        };
        assert!(!wake_summary("Dan", &unpaid, "522 kilometers").contains("dollars"));
    }

    #[test]
    fn june_stays_verbatim_through_handbacks_and_wake_summary() {
        let cases = [
            (
                "vi",
                include_str!("../../../../lang/vi.po"),
                "Tháng Sáu",
                "June đã đưa xe tới cổng bên nhận hàng.",
            ),
            (
                "tr",
                include_str!("../../../../lang/tr.po"),
                "Haziran",
                "June tırı alıcının kapısına getirdi.",
            ),
        ];

        for (language, po, month, expected_arrival) in cases {
            let translator = Translator::new(Catalog::from_po(language, po).expect("parses"));
            let arrival = summon_line("June", "gate");
            let translated_arrival = translator.translate(&arrival);
            assert_eq!(translated_arrival, expected_arrival, "{language}");
            assert_eq!(translator.translate("June"), month, "{language}");
            assert!(!translated_arrival.contains(month), "{language}");

            for reason in ["hours up", "shoulder break"] {
                let line = summon_line("June", reason);
                let translated = translator.translate(&line);
                assert_ne!(translated, line, "{language}: {line}");
                assert!(translated.contains("June"), "{language}: {translated}");
                assert!(!translated.contains(month), "{language}: {translated}");
            }

            let log = ShiftLog {
                miles: 100.0,
                game_minutes: 120.0,
                ..ShiftLog::default()
            };
            let summary = wake_summary("June", &log, "100 miles");
            let translated = translator.translate(&summary);
            assert_ne!(translated, summary, "{language}: {summary}");
            assert!(translated.contains("June"), "{language}: {translated}");
            assert!(!translated.contains(month), "{language}: {translated}");
        }
    }
}
