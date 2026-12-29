//! The dispatch board and its per-job detail reader (`JobBoardState`,
//! `JobDetailState`).

use crate::states::base::default_handle_event;
use std::collections::HashSet;

use serde_json::Value;

use ff_core::data::ferries::ferries;
use ff_core::models::business::{
    build_business_settlement, has_weigh_station_transponder, is_owner_operator,
    BusinessSettlement, SettlementTerms, INDEPENDENT_AUTHORITY,
};
use ff_core::models::dispatch_board::{BoardEvent, BoardStep, DispatchBoard};
use ff_core::models::dispatch_fit::{assignment_order, recommend, FitReason};
use ff_core::models::dispatch_policy::{
    declines_remaining, dispatch_policy, DECLINE_REPUTATION_PENALTY, SENIOR_LOAD_CHOICE_LEVEL,
};
use ff_core::models::enforcement;
use ff_core::models::jobs::{cross_border, route_drive_hours, start_counts, Job};
use ff_core::models::profile::Profile;
use ff_core::models::trailers::{
    compatible_with_programs, owned_trailer_for_cargo, required_program_text,
};
use ff_core::pyfmt::{fmt_grouped, round_py_n};
use ff_core::sim::hos::limits;

use crate::app::{GameContext, Say, SharedState};
use crate::bindings::{MenuCommand, TouchForm};
use crate::impl_state_for_menu;
use crate::meaningful_play::MeaningfulPlayReason;
use crate::states::base::{InputEvent, Key, Menu, MenuCore, MenuItem};
use crate::states::city::{
    held_load, launch_driving, parked_at, profile, profile_mut, sleeps_needed, DrivingLaunch,
    LaunchAnnouncement, DRIVE_PHASE_DELIVERY, DRIVE_PHASE_PICKUP, PICKUP_CHECK_IN_MIN,
    PICKUP_LOADING_MIN,
};
use crate::states::city_pickup::warm_route_feeds;
use crate::states::city_pickup::{
    pickup_snapshot, PickupFacilityState, PickupOptions, PickupSnapshotOptions,
};

pub(crate) mod briefing;
mod chains;
mod details;
mod equipment;
mod fit;
mod weight;
pub use details::{describe_job, JobDetailState};

/// The board's class-level `intro_help` (the browsable board; an assigned
/// board swaps in its own on construction).
pub const JOB_BOARD_INTRO_HELP: &str =
    "Enter accepts. F1 is job details. Tab is the market. Escape goes back.";

const ASSIGNED_INTRO_HELP: &str = "Assigned load. Enter accepts. F1 is details. Escape goes back.";

const JOB_BOARD_TOUCH_HELP: &str = "Double tap accepts. Flick up with two fingers for job \
     details, and tap with three fingers for the market.";

const ASSIGNED_TOUCH_HELP: &str =
    "Assigned load. Double tap accepts. Flick up with two fingers for details.";

/// How long dispatch keeps assigning loads: a new hire waits for level 8, but
/// a driver at level 8 or above is only here because standing slipped.
fn assignment_ends(p: &Profile) -> String {
    if p.career.level() < SENIOR_LOAD_CHOICE_LEVEL {
        format!("until level {SENIOR_LOAD_CHOICE_LEVEL}")
    } else {
        "until your standing recovers".to_string()
    }
}

// -- shared job wording ----------------------------------------------------------------

fn settlement_for(p: &Profile, job: &Job, with_reputation: bool) -> BusinessSettlement {
    let owned: Vec<String> = p.visible_owned_trailers();
    let owned_refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    // An owner-operator buys the ferry ticket at the terminal, so the
    // board's take-home counts the fare.
    let fare = if is_owner_operator(&p.business_status) {
        job.ferry_fare_usd()
    } else {
        0.0
    };
    build_business_settlement(
        &p.business_status,
        job,
        job.pay,
        true,
        fare,
        &SettlementTerms {
            carrier_key: Some(&p.carrier_key),
            owned_trailers: &owned_refs,
            reputation: if with_reputation {
                Some(p.standing())
            } else {
                None
            },
            transponder: has_weigh_station_transponder(p),
            record_surcharge: enforcement::record_insurance_surcharge(p),
            level: Some(p.career.level()),
        },
    )
}

/// Minutes of shift the hours warning refuses to plan away.
///
/// The route estimate already runs slower than the posted limits
/// (`DEADLINE_PLANNING_SPEED_FACTOR`), but a plan that lands on the last
/// minute of the window still loses to rain, town limits and a slow ramp.
/// Half an hour is the smallest unit a dispatcher plans in (the break
/// requirement is 30 minutes), so a load that fits with less than that to
/// spare is called what it is: one that needs a rest first.
pub const HOS_FIT_CUSHION_MIN: f64 = 30.0;

/// Whether the job's origin facility is the yard the truck is parked in.
///
/// The home terminal is a real facility in the city's list (a template
/// company yard where the data has none), so the board can hand out loads
/// that ship from it. Name and city both have to match: a same-named yard
/// in another city is a drive away.
pub fn job_origin_is_this_yard(ctx: &GameContext, job: &Job, terminal_name: &str) -> bool {
    if job.bobtail {
        return false;
    }
    let here = ctx.world.resolve_city_key(&profile(ctx).current_city);
    ctx.world.resolve_city_key(&job.origin) == here
        && job.origin_location.trim() == terminal_name.trim()
}

/// Driving hours from the board to the shipper's dock: nothing for a load
/// from this yard, else the facility approach, or the corridor to the origin
/// city when dispatch relayed the load from a nearby one (with the shipper's
/// streets on its end when the drive takes them).
fn pickup_drive_hours(ctx: &GameContext, job: &Job) -> f64 {
    if job_origin_is_this_yard(ctx, job, &parked_at(ctx).name) {
        return 0.0;
    }
    let here = ctx.world.resolve_city_key(&profile(ctx).current_city);
    let origin = ctx.world.resolve_city_key(&job.origin);
    let route = if origin != here {
        ctx.world
            .supported_route(&here, &origin, None)
            .ok()
            .flatten()
            .map(|corridor| {
                ctx.world.pickup_deadhead_route(
                    &corridor,
                    &origin,
                    &job.origin_location,
                    ctx.settings.facility_streets,
                )
            })
    } else {
        ctx.world
            .facility_approach_route_with(
                &job.origin,
                &job.origin_location,
                ctx.settings.facility_streets,
            )
            .ok()
    };
    route
        .map(|route| route_drive_hours(Some(&route), 0.0, Some(ctx.world)))
        .unwrap_or(0.0)
}

fn dispatch_blocked(ctx: &mut GameContext) -> bool {
    let p = profile(ctx);
    let line = if p.active_trip.is_some() {
        "Finish your current trip before accepting another load.".to_string()
    } else if p.driving_record.suspended(p.game_hours) {
        enforcement::suspension_refusal_line(p)
    } else {
        return false;
    };
    ctx.audio.play("ui/error");
    ctx.say(&line);
    true
}

/// `JobBoardState._locked_reason`: why this driver cannot take the job, or "".
pub fn locked_reason(p: &Profile, job: &Job) -> String {
    let endorsements: Vec<&str> = p.career.endorsements().into_iter().collect();
    let programs = p.active_trailer_programs();
    let program_refs: Vec<&str> = programs.iter().map(String::as_str).collect();
    job.locked_reason_in(
        &endorsements,
        p.career.level(),
        Some(&program_refs),
        !is_owner_operator(&p.business_status),
        p.home_words(),
    )
}

/// `JobBoardState._trailer_note`.
pub fn trailer_note(p: &Profile, job: &Job) -> String {
    if !is_owner_operator(&p.business_status) {
        return String::new();
    }
    let cargo_key = job.cargo.key;
    if p.business_status == INDEPENDENT_AUTHORITY {
        if let Some(owned) = owned_trailer_for_cargo(cargo_key, p.visible_owned_trailers()) {
            return format!("Owned trailer: {}.", owned.label);
        }
        if compatible_with_programs(cargo_key, p.active_trailer_programs()) {
            return format!("Trailer program: {}.", required_program_text(cargo_key));
        }
        return format!(
            "Needs {} trailer program or owned trailer.",
            required_program_text(cargo_key)
        );
    }
    if compatible_with_programs(cargo_key, p.active_trailer_programs()) {
        return format!("Trailer program: {}.", required_program_text(cargo_key));
    }
    format!(
        "Needs {} trailer program.",
        required_program_text(cargo_key)
    )
}

/// Book each ferry load on the sailing the truck can make from this board:
/// the drive to the shipper, check-in and loading first, then the road to
/// the port at the estimate's pace. The deadline follows the booking.
/// The road the first drive of this load runs: to the departure port for a
/// load booked on a ferry, else to the receiver, on the road the load is
/// posted on (a placarded load's legal road around a refusing crossing).
/// `None` when the drive is the town's own streets, or there is no road.
pub(crate) fn first_drive_route(
    world: &ff_core::data::world::World,
    job: &Job,
) -> Option<ff_core::data::world_models::Route> {
    let to = job
        .ferry
        .as_ref()
        .filter(|f| !f.crossed())
        .map_or(job.destination.as_str(), |f| f.depart_city.as_str());
    if world.resolve_city_key(&job.origin) == world.resolve_city_key(to) {
        return None;
    }
    job.posted_route_to(world, to)
}

/// The miles of that first drive.
pub(crate) fn first_drive_mi(job: &Job) -> f64 {
    job.ferry
        .as_ref()
        .filter(|f| !f.crossed())
        .map_or(job.distance_mi, |f| f.to_port_mi)
}

pub(crate) fn rebook_ferry_loads(ctx: &mut GameContext, jobs: &mut [Job]) {
    let Some(data) = ferries() else {
        return;
    };
    let clock = super::ferry::ferry_clock(ctx);
    let now = profile(ctx).game_hours;
    for job in jobs.iter_mut().filter(|job| job.ferry_ahead()) {
        // A reposition by ferry leaves from here, with nothing to load.
        let loaded_departure_h = if job.bobtail {
            0.0
        } else {
            pickup_drive_hours(ctx, job) + (PICKUP_CHECK_IN_MIN + PICKUP_LOADING_MIN) / 60.0
        };
        let world = ctx.world;
        if let Some(deadline) = job
            .ferry
            .as_mut()
            .and_then(|f| f.rebook_from(world, data, now + loaded_departure_h, clock))
        {
            job.deadline_game_h = round_py_n(deadline, 1);
        }
    }
}

/// What the listed amounts on the board mean for this business status:
/// the help on a job's pay line (F1 on it in the job details).
pub(super) fn pay_basis_note(status: &str) -> &'static str {
    if status == INDEPENDENT_AUTHORITY {
        "Listed pay is the full rate. Insurance, compliance, trailer, truck and billing fees \
         come out at settlement."
    } else if is_owner_operator(status) {
        "Listed pay is the full rate for the load. Trailer program needs are listed on \
         each job."
    } else {
        "Listed pay is what the carrier earns. You are paid wages from it. Routing is \
         assigned until you run your own truck."
    }
}

/// After "Pays N dollars, " on a board line: what the driver keeps.
fn market_preview(business: &BusinessSettlement) -> String {
    let take_home = fmt_grouped(business.net_before_advance, 0);
    if business.business_charge_total() > 0.0 {
        return format!("about {take_home} after costs");
    }
    format!("about {take_home} to you")
}

// -- JobBoardState ------------------------------------------------------------------------

pub struct JobBoardState {
    menu: MenuCore<Self>,
    pub jobs: Vec<Job>,
    /// The help on a reposition by ferry, read with the board's clock.
    reposition_help: Option<String>,
    /// Mode, accept gate and recommendation: moved only through
    /// [`JobBoardState::advance`].
    board: DispatchBoard,
    session_declined: HashSet<usize>,
    /// The truck stood away from its carrier's roads when dispatch last
    /// planned the board (`ff_core::models::carrier_home`).
    away: bool,
}

impl JobBoardState {
    pub fn new(ctx: &GameContext, jobs: Vec<Job>) -> Self {
        let mut state = JobBoardState {
            menu: MenuCore::new("Dispatch board")
                .with_intro_help(JOB_BOARD_INTRO_HELP)
                .with_touch_help(JOB_BOARD_TOUCH_HELP),
            jobs,
            board: DispatchBoard::default(),
            session_declined: HashSet::new(),
            reposition_help: None,
            away: false,
        };
        state.plan(ctx);
        if state.assigned_mode() {
            state.menu.intro_help = ASSIGNED_INTRO_HELP.to_string();
            state.menu.touch_help = Some(ASSIGNED_TOUCH_HELP.to_string());
        } else if let Some(held) = held_load::held_index(profile(ctx)) {
            // The load the driver went to sleep for is where they left it.
            state.menu.index = held.min(state.jobs.len().saturating_sub(1));
        } else if let Some(tour) = held_load::tour_index(profile(ctx)) {
            state.menu.index = tour.min(state.jobs.len().saturating_sub(1));
        } else if let Some(recommended) = state.recommended_row(ctx) {
            state.menu.index = recommended;
        }
        state
    }

    /// The one place the board's state moves.
    fn advance(&mut self, event: BoardEvent) -> BoardStep {
        let (board, step) = self.board.next(event);
        self.board = board;
        step
    }

    /// Dispatch plans the board: on opening, after a decline, and after a
    /// pulled offer. Assigns when the policy says so and anything on the
    /// board is unlocked; otherwise recommends at most one row.
    fn plan(&mut self, ctx: &GameContext) {
        let facts = fit::load_facts(ctx, &self.jobs);
        let goal = fit::goal_for(profile(ctx));
        let assigned = if dispatch_policy(profile(ctx)).assigns_load {
            let priority =
                held_load::held_index(profile(ctx)).or_else(|| held_load::tour_index(profile(ctx)));
            assignment_order(&facts, goal, &self.declined_indices(ctx), priority)
        } else {
            Vec::new()
        };
        let recommendation = recommend(&facts, goal);
        self.away = fit::truck_away(ctx);
        self.advance(BoardEvent::Planned {
            assigned,
            recommendation,
        });
    }

    /// Whether the truck stood away from its carrier's roads when dispatch
    /// last planned this board, for the agent server's `status`.
    pub fn truck_away(&self) -> bool {
        self.away
    }

    /// The board's state, for the agent server's `status`.
    pub fn dispatch_board(&self) -> &DispatchBoard {
        &self.board
    }

    /// Dispatch picks the load: new company hires get an assignment,
    /// not a browsable board. Falls back to browsing when nothing on the
    /// board is unlocked, so the player can still hear what is there.
    pub fn assigned_mode(&self) -> bool {
        !self.board.assigned_queue().is_empty()
    }

    pub fn intro_help(&self) -> &str {
        &self.menu.intro_help
    }

    /// `_assigned_job`: the load dispatch is offering right now.
    pub fn assigned_job(&self) -> &Job {
        &self.jobs[self.board.assigned_queue()[0]]
    }

    /// Whether the load dispatch is offering is staged in the home yard --
    /// the case `accept` answers with the shipping office in place of a
    /// deadhead. For the test rigs whose subject is the deadhead itself.
    pub fn assigned_load_is_staged_here(&self, ctx: &GameContext) -> bool {
        job_origin_is_this_yard(ctx, self.assigned_job(), &parked_at(ctx).name)
    }

    /// `_assigned_queue`: the order dispatch will offer the board in.
    pub fn assigned_queue(&self) -> &[usize] {
        self.board.assigned_queue()
    }

    fn describe(&self, ctx: &GameContext, job: &Job, index: Option<usize>) -> String {
        let notes = details::RowNotes {
            hide_home: details::home_note_on_every_row(ctx, &self.jobs),
            hide_goal: details::goal_note_on_every_row(ctx, &self.jobs),
        };
        details::describe_board_row(ctx, self.jobs.len(), job, index, notes)
    }

    /// A row whose recommendation already says it heads home, or toward the
    /// destination request, leaves that row note out as well.
    fn describe_row(&self, ctx: &GameContext, job: &Job, index: usize) -> String {
        let reason = self
            .board
            .recommendation
            .filter(|r| r.index == index - 1)
            .map(|r| r.reason);
        let notes = details::RowNotes {
            hide_home: reason == Some(FitReason::TowardHome)
                || details::home_note_on_every_row(ctx, &self.jobs),
            hide_goal: reason == Some(FitReason::TowardDestination)
                || details::goal_note_on_every_row(ctx, &self.jobs),
        };
        details::describe_board_row(ctx, self.jobs.len(), job, Some(index), notes)
    }

    fn announce_assignment(&mut self, ctx: &mut GameContext) {
        // The load comes first. The declines left are on the Decline item,
        // and Tab reads the market watch.
        let hos_note = if self.job_exceeds_current_hos(ctx, self.assigned_job()) {
            " This assignment needs an extra rest on your current hours."
        } else {
            ""
        };
        let current = self.current_text(ctx);
        ctx.say(&format!("Dispatch board. {current}{hos_note}"));
    }

    fn build_assignment_items(&mut self, ctx: &GameContext) -> Vec<MenuItem<Self>> {
        let queue = self.board.assigned_queue().to_vec();
        let index = queue[0];
        let job = &self.jobs[index];
        let assignment_help = if let Some(help) = self.ferry_help(job) {
            help
        } else if job.bobtail {
            "Dispatch is sending you empty, with no pickup. After you accept, Route \
             planning lists rest, fuel, tolls and weather."
                .to_string()
        } else {
            "Dispatch assigned this load. Accepting starts the empty drive to the pickup. \
             After pickup, Route planning lists rest, fuel, tolls and weather."
                .to_string()
        };
        let is_tour_leg2 =
            job.tour_leg_number == 2 || held_load::tour_index(profile(ctx)) == Some(index);
        let assigned_label = if is_tour_leg2 {
            format!(
                "Tour second leg: Assigned load: {}",
                self.describe(ctx, job, None)
            )
        } else {
            format!("Assigned load: {}", self.describe(ctx, job, None))
        };
        let mut items = vec![MenuItem::new(assigned_label, move |s: &mut Self, ctx| {
            s.accept(ctx, index)
        })
        .help(assignment_help)];
        let remaining = declines_remaining(profile(ctx));
        if queue.len() > 1 && remaining > 0 {
            items.push(
                MenuItem::new(
                    format!(
                        "Decline and request another load: \
                         {remaining} decline{} left",
                        if remaining != 1 { "s" } else { "" }
                    ),
                    |s: &mut Self, ctx| s.decline_assignment(ctx),
                )
                .help(
                    "Dispatch picks another load. Costs reputation and one decline. Declines \
                     refill at your next promotion.",
                ),
            );
        }
        if queue.len() > 1 {
            items.push(
                MenuItem::new("Review the rest of today's board", |s: &mut Self, ctx| {
                    s.review_locked_board(ctx)
                })
                .help(format!(
                    "The other loads dispatch posted today. Assigned loads only {}.",
                    assignment_ends(profile(ctx))
                )),
            );
        }
        items.push(MenuItem::new("Back to terminal", |s: &mut Self, ctx| {
            s.go_back(ctx)
        }));
        items
    }

    /// Speak the pool behind the assignment, as flavor (owner design,
    /// 2026-07-24): the offer pool widens with every level, and growth the
    /// driver cannot hear is not a reward yet. On demand, never automatic.
    pub fn review_locked_board(&mut self, ctx: &mut GameContext) {
        let lines: Vec<String> = self.board.assigned_queue()[1..]
            .iter()
            .map(|&i| &self.jobs[i])
            .map(|job| {
                if job.bobtail && job.ferry.is_some() {
                    format!(
                        "a reposition to {} by ferry, no cargo",
                        job.spoken_destination()
                    )
                } else if job.bobtail {
                    format!(
                        "a reposition to {}, \
                         {}, no cargo",
                        job.spoken_destination(),
                        ctx.settings.distance_text(job.distance_mi, false)
                    )
                } else {
                    format!(
                        "{} of {} to \
                         {}, {}",
                        ctx.settings.tons_text(job.weight_tons),
                        job.spoken_cargo_label(),
                        job.spoken_destination(),
                        ctx.settings.distance_text(job.distance_mi, false)
                    )
                }
            })
            .collect();
        ctx.say(&format!("Also posted today: {}.", lines.join("; ")));
    }

    /// Board indices dispatch already re-drew past, remembered with the
    /// cached board so leaving and reopening does not re-offer them.
    fn declined_indices(&self, ctx: &GameContext) -> HashSet<usize> {
        let mut declined = self.session_declined.clone();
        if let Some(cache) = profile(ctx)
            .dispatch_board_cache
            .as_ref()
            .and_then(Value::as_object)
        {
            if let Some(list) = cache.get("declined").and_then(Value::as_array) {
                for index in list {
                    if let Some(n) = index.as_f64() {
                        declined.insert(n as usize);
                    }
                }
            }
        }
        declined
    }

    fn remember_decline(&mut self, ctx: &mut GameContext, index: usize) {
        self.session_declined.insert(index);
        if let Some(cache) = profile_mut(ctx)
            .dispatch_board_cache
            .as_mut()
            .and_then(Value::as_object_mut)
        {
            let mut declined: Vec<i64> = cache
                .get("declined")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(Value::as_f64)
                        .map(|n| n as i64)
                        .collect()
                })
                .unwrap_or_default();
            if !declined.contains(&(index as i64)) {
                declined.push(index as i64);
            }
            cache.insert("declined".into(), Value::from(declined));
        }
    }

    pub fn decline_assignment(&mut self, ctx: &mut GameContext) {
        if declines_remaining(profile(ctx)) <= 0 {
            ctx.audio.play("ui/error");
            ctx.say("No declines left until your next promotion.");
            return;
        }
        {
            let p = profile_mut(ctx);
            p.career.dispatch_declines_used += 1;
            p.career.reputation = (p.career.reputation - DECLINE_REPUTATION_PENALTY).max(0.0);
        }
        let declined = self.board.assigned_queue()[0];
        self.remember_decline(ctx, declined);
        self.plan(ctx);
        ctx.save_profile();
        ctx.audio.play("ui/notify");
        self.refresh(ctx, false);
        let remaining = declines_remaining(profile(ctx));
        let note = if remaining > 0 {
            format!(
                "You have {remaining} decline{} left.",
                if remaining != 1 { "s" } else { "" }
            )
        } else {
            "That was your last decline until your next promotion.".to_string()
        };
        let described = self.describe(ctx, self.assigned_job(), None);
        ctx.say(&format!(
            "Load declined, on your service record. {note} New assignment: {described}"
        ));
    }

    fn job_label(&self, ctx: &GameContext, job: &Job, index: usize) -> String {
        let label = self.describe_row(ctx, job, index);
        let is_tour_leg2 =
            job.tour_leg_number == 2 || held_load::tour_index(profile(ctx)) == Some(index - 1);
        let with_rec = match self.board.recommendation {
            Some(r) if r.index == index - 1 => match r.reason {
                FitReason::BestPayForHours => {
                    format!("Recommended dispatch, best pay for the hours: {label}")
                }
                FitReason::BestNetForHours => {
                    format!("Recommended dispatch, best net for the hours: {label}")
                }
                FitReason::MostDeadlineRoom => {
                    format!("Recommended dispatch, most room on the deadline: {label}")
                }
                FitReason::LoadBack => {
                    let state = self.here_state(ctx);
                    format!("Recommended dispatch, a load out of {state}: {label}")
                }
                FitReason::TowardHome => {
                    let p = profile(ctx);
                    let at_terminal = p.hiring_carrier().is_some()
                        && !p.home_terminal_city.trim().is_empty()
                        && fit::home_target_city(ctx.world, p).as_deref()
                            == Some(ctx.world.resolve_city_key(&p.home_terminal_city).as_str());
                    if at_terminal {
                        format!("Recommended dispatch, heads toward your home terminal: {label}")
                    } else {
                        format!("Recommended dispatch, heads toward your home city: {label}")
                    }
                }
                FitReason::TowardDestination => {
                    let p = profile(ctx);
                    let goal_name = p
                        .hos
                        .destination_goal
                        .working_toward_city()
                        .and_then(|g| ctx.world.cities.get(&ctx.world.resolve_city_key(g)))
                        .map_or("your requested city", |c| c.name.as_str());
                    let goal_key = p
                        .hos
                        .destination_goal
                        .working_toward_city()
                        .map(|g| ctx.world.resolve_city_key(g))
                        .unwrap_or_default();
                    let dest_key = ctx.world.resolve_city_key(job.receiver_city());
                    if !goal_key.is_empty() && dest_key == goal_key {
                        format!("Recommended dispatch, takes you to {goal_name}: {label}")
                    } else {
                        format!("Recommended dispatch, works you toward {goal_name}: {label}")
                    }
                }
                FitReason::Plain => format!("Recommended dispatch: {label}"),
                FitReason::Training => match fit::training_label(profile(ctx)) {
                    Some(recommendation) => {
                        format!("Recommended dispatch, {recommendation}: {label}")
                    }
                    None => label,
                },
            },
            _ => label,
        };
        if is_tour_leg2 {
            format!("Tour second leg: {with_rec}")
        } else {
            with_rec
        }
    }

    /// The spoken name of the state the truck stands in ("Alaska").
    fn here_state(&self, ctx: &GameContext) -> String {
        let world = ctx.world;
        let here = world.resolve_city_key(&profile(ctx).current_city);
        world
            .cities
            .get(&here)
            .map_or_else(String::new, |c| c.state.clone())
    }

    /// The row the cursor opens on: the recommended load, when its row
    /// says so.
    fn recommended_row(&self, ctx: &GameContext) -> Option<usize> {
        let r = self.board.recommendation?;
        match r.reason {
            FitReason::Training => fit::training_label(profile(ctx)).map(|_| r.index),
            _ => Some(r.index),
        }
    }

    /// `_locked_reason(job)`.
    pub fn locked_reason(&self, ctx: &GameContext, job: &Job) -> String {
        locked_reason(profile(ctx), job)
    }

    /// The job the current menu row refers to, in either board mode.
    fn focused_job(&self) -> Option<usize> {
        if self.assigned_mode() {
            return if self.menu.index == 0 {
                Some(self.board.assigned_queue()[0])
            } else {
                None
            };
        }
        if self.menu.index < self.jobs.len() {
            return Some(self.menu.index);
        }
        None
    }

    /// True when hours already spent this shift force an extra 10-hour
    /// rest the job would not need on a fresh clock. Multi-shift routes
    /// budget their own sleeps into the deadline, so a rested driver is
    /// never warned just because the run is long.
    /// The hours the accept confirm reads: the counts the plan started
    /// from. A route that enters the United States under Canadian rules
    /// planned from the US counts, so the US hours line takes the place of
    /// the Canadian readout (director, 2026-11-25).
    fn hours_for_confirm(&self, ctx: &GameContext, job: &Job) -> String {
        let hos = &profile(ctx).hos;
        let mode = &ctx.settings.hos_mode;
        let enters_us = matches!(
            first_drive_route(ctx.world, job),
            Some(route) if !cross_border::route_stays_in_canada(&route)
        );
        hos.summary_ahead(mode, !(hos.rules.is_canadian() && enters_us))
    }

    fn job_exceeds_current_hos(&self, ctx: &GameContext, job: &Job) -> bool {
        // A team load is booked for two drivers: the co-driver can take the
        // first shift while this driver rests, so hours already spent today
        // never cost it an extra rest (issue 590).
        if job.team {
            return false;
        }
        let p = profile(ctx);
        let Some((drive_limit, duty_limit, _break_after)) = limits(&ctx.settings.hos_mode) else {
            return false;
        };
        let Some(route) = first_drive_route(ctx.world, job) else {
            return false;
        };
        // Pickup check-in and loading are on-duty work before the first route
        // mile; being over 30 non-driving minutes, they also reset the break
        // clock, so only the drive and duty limits matter here.
        let pickup_work_min = PICKUP_CHECK_IN_MIN + PICKUP_LOADING_MIN;
        // The deadhead to the pickup is driving too. Counting the loaded
        // route alone let a 5-hour job through on 4 h 17 m of window
        // (Chippewa Falls to Duluth, owner, 2026-09-12): it fit by minutes on
        // paper, the pickup and the yard roads ate them, and the drive ended
        // with a forced 10-hour sleep 5 hours past the deadline.
        let drive_h =
            pickup_drive_hours(ctx, job) + route_drive_hours(Some(&route), 0.0, Some(ctx.world));
        let shift_h = drive_limit / 60.0;
        let fresh_first_h = (drive_limit - HOS_FIT_CUSHION_MIN)
            .min(duty_limit - pickup_work_min - HOS_FIT_CUSHION_MIN)
            / 60.0;
        // The counts this road holds the driver to: the Canadian ones on a
        // load that stays in Canada, the US ones otherwise.
        let (driving_h, duty_h) = start_counts(&p.hos, Some(&route));
        let current_first_h = (drive_limit - driving_h * 60.0 - HOS_FIT_CUSHION_MIN)
            .min(duty_limit - duty_h * 60.0 - pickup_work_min - HOS_FIT_CUSHION_MIN)
            .max(0.0)
            / 60.0;
        sleeps_needed(drive_h, current_first_h, shift_h)
            > sleeps_needed(drive_h, fresh_first_h, shift_h)
    }

    fn hos_board_note(&self, ctx: &GameContext) -> String {
        if self.jobs.is_empty() {
            return String::new();
        }
        let risky = self
            .jobs
            .iter()
            .filter(|job| self.job_exceeds_current_hos(ctx, job))
            .count();
        if risky == self.jobs.len() {
            return "Every load needs an extra rest on your current hours. ".to_string();
        }
        if risky > 0 {
            if risky == 1 {
                return "1 load needs an extra rest on your current hours. ".to_string();
            }
            return format!("{risky} loads need an extra rest on your current hours. ");
        }
        String::new()
    }

    /// Drop a dead offer and rebuild the rows: a cached board can outlive
    /// its facilities (a data update may retire one), and the next board
    /// visit rebuilds.
    fn drop_dead_offer(&mut self, ctx: &mut GameContext, index: usize) {
        profile_mut(ctx).dispatch_board_cache = None;
        self.jobs.remove(index);
        self.plan(ctx);
        self.refresh(ctx, false);
        ctx.audio.play("ui/warning");
    }

    /// `_accept(job)`: take the job at `index` off the board.
    pub fn accept(&mut self, ctx: &mut GameContext, index: usize) {
        let Some(job) = self.jobs.get(index).cloned() else {
            return;
        };
        if dispatch_blocked(ctx) {
            return;
        }
        let locked = locked_reason(profile(ctx), &job);
        if !locked.is_empty() {
            ctx.audio.play("ui/error");
            if locked.contains("trailer program") {
                if profile(ctx).business_status == INDEPENDENT_AUTHORITY {
                    ctx.say(&format!(
                        "{locked} Open Garage, Trailer programs to buy a matching trailer."
                    ));
                } else {
                    ctx.say(&format!(
                        "{locked} Open Garage, Trailer programs to add it."
                    ));
                }
            } else {
                ctx.say(&format!(
                    "{locked} Courses are under Licenses and training at the terminal."
                ));
            }
            return;
        }
        // The hours warning once, the chain reminder once, then accept; a
        // warning belongs to the load it was heard for (`DispatchBoard`).
        let needs_hours = self.job_exceeds_current_hos(ctx, &job);
        let mut step = self.advance(BoardEvent::Select {
            load: index,
            needs_hours,
        });
        let mut reminder = None;
        if step == BoardStep::CheckChains {
            reminder = chains::chain_reminder_before_accepting(ctx, &job);
            step = self.advance(BoardEvent::ChainsChecked {
                load: index,
                due: reminder.is_some(),
            });
        }
        if step == BoardStep::WarnHours {
            held_load::hold_for_rest(profile_mut(ctx), &job);
            ctx.save_profile();
            ctx.audio.play("ui/warning");
            let summary = self.hours_for_confirm(ctx, &job);
            if ctx.touch_hints() {
                let line = match ctx.bindings.menu_moved(MenuCommand::Choose, TouchForm::Opening) {
                    None => format!(
                        "Needs an extra rest on this shift's hours. {summary} Double tap again to accept."
                    ),
                    Some(choose) => format!(
                        "Needs an extra rest on this shift's hours. {summary} {choose} again to accept."
                    ),
                };
                ctx.say(&line);
            } else {
                ctx.say(&format!(
                    "Needs an extra rest on this shift's hours. {summary} Enter again to accept."
                ));
            }
            return;
        }
        if let (BoardStep::RemindChains, Some(reminder)) = (step, reminder) {
            ctx.audio.play("ui/warning");
            ctx.say(&reminder);
            return;
        }
        if job.bobtail {
            self.accept_reposition(ctx, index);
            return;
        }
        if job.tour_next_leg.is_some() && job.tour_leg_number != 2 {
            ctx.push_state(TourOfferState::new(job));
            return;
        }
        let here = ctx.world.resolve_city_key(&profile(ctx).current_city);
        if ctx.world.resolve_city_key(&job.origin) != here {
            self.accept_relay(ctx, index, job, &here);
            return;
        }
        let route = ctx.world.facility_approach_route_with(
            &job.origin,
            &job.origin_location,
            ctx.settings.facility_streets,
        );
        let Ok(route) = route else {
            // A cached board can outlive its facilities (a data update may
            // retire one, e.g. a template gated out by geography). Drop the
            // dead offer instead of crashing; the next board visit rebuilds.
            self.drop_dead_offer(ctx, index);
            ctx.say("That load's facility is no longer on the network. Dispatch pulled the offer.");
            return;
        };
        self.dispatch_accepted_here(ctx, job, route);
    }

    fn dispatch_accepted_here(
        &mut self,
        ctx: &mut GameContext,
        job: Job,
        route: ff_core::data::world_models::Route,
    ) {
        let terminal = parked_at(ctx);
        if job_origin_is_this_yard(ctx, &job, &terminal.name) {
            self.accept_at_home_yard(ctx, job);
            return;
        }
        let equipment_note = equipment::dispatch_equipment_note(ctx, &job);
        profile_mut(ctx).dispatch_board_cache = None;
        let line = format!(
            "Accepted.{equipment_note} {} empty to {}.",
            ctx.settings.distance_text(route.miles(), false),
            job.origin_short_name()
        );
        ctx.mark_meaningful_play(MeaningfulPlayReason::JobAccepted);
        warm_route_feeds(ctx, &job.origin, &job.destination);
        launch_driving(
            ctx,
            DrivingLaunch::new(
                job,
                route,
                DRIVE_PHASE_PICKUP,
                LaunchAnnouncement::Line(line),
            ),
        );
    }

    /// Accept a load dispatch relayed from a nearby city (`jobs::relay`):
    /// the corridor to that city and its shipper's own approach, joined as
    /// one pickup drive, so the deadhead is driven, paid and timed as part
    /// of the assignment and the pickup opens on arrival.
    fn accept_relay(&mut self, ctx: &mut GameContext, index: usize, job: Job, here: &str) {
        let origin = ctx.world.resolve_city_key(&job.origin);
        let corridor = ctx
            .world
            .supported_route(here, &origin, None)
            .ok()
            .flatten();
        let Some(corridor) = corridor else {
            self.drop_dead_offer(ctx, index);
            ctx.say("That load's city is no longer on the network. Dispatch pulled the offer.");
            return;
        };
        // Off at the town's exit, unless the drive takes the shipper's streets.
        let route = ctx.world.pickup_deadhead_route(
            &corridor,
            &origin,
            &job.origin_location,
            ctx.settings.facility_streets,
        );
        let equipment_note = equipment::dispatch_equipment_note(ctx, &job);
        profile_mut(ctx).dispatch_board_cache = None;
        // The facility text already names its city; whole miles for a run
        // this long (heard live: "in Las Vegas, Nevada in Las Vegas, Nevada"
        // and "211.0 miles", 2026-09-12).
        let line = format!(
            "Accepted.{equipment_note} {} empty to {}.",
            ctx.settings.distance_text(corridor.miles(), false),
            job.origin_offer_text(),
        );
        ctx.mark_meaningful_play(MeaningfulPlayReason::JobAccepted);
        warm_route_feeds(ctx, &job.origin, &job.destination);
        launch_driving(
            ctx,
            DrivingLaunch::new(
                job,
                route,
                DRIVE_PHASE_PICKUP,
                LaunchAnnouncement::Line(line),
            ),
        );
    }

    /// Accept a load staged at the home yard: no deadhead, the shipping
    /// office is here. Same bookkeeping as the deadhead launch (the slip-seat
    /// draw, the board cache, a trip snapshot so a save resumes at the
    /// pickup), then the pickup facility itself instead of a drive to it.
    fn accept_at_home_yard(&mut self, ctx: &mut GameContext, job: Job) {
        warm_route_feeds(ctx, &job.origin, &job.destination);
        let equipment_note = equipment::dispatch_equipment_note(ctx, &job);
        profile_mut(ctx).dispatch_board_cache = None;
        let snapshot = pickup_snapshot(&job, &PickupSnapshotOptions::default());
        profile_mut(ctx).active_trip = Some(Value::Object(snapshot));
        ctx.save_profile();
        ctx.mark_meaningful_play(MeaningfulPlayReason::JobAccepted);
        ctx.say(&format!(
            "Accepted.{equipment_note} The load is here in the yard."
        ));
        let state = PickupFacilityState::new(ctx, job, PickupOptions::default());
        ctx.push_state(state);
    }

    /// Accept a carrier-ASSIGNED reposition straight off the board.
    ///
    /// There is no pickup facility to deadhead to -- the whole job IS the
    /// deadhead -- so this skips facility_approach_route and the pickup
    /// phase entirely, the same city-to-city drive BobtailDestState._start
    /// builds for a self-serve bobtail.
    fn accept_reposition(&mut self, ctx: &mut GameContext, index: usize) {
        if self.jobs[index].ferry.is_some() {
            self.accept_ferry_reposition(ctx, index);
            return;
        }
        let job = self.jobs[index].clone();
        let route = ctx
            .world
            .supported_route(&job.origin, &job.destination, None)
            .ok()
            .flatten();
        let Some(route) = route else {
            // A cached board can outlive the world it was built from, same
            // as the facility case above.
            self.drop_dead_offer(ctx, index);
            ctx.say("That route is no longer on the network. Dispatch pulled the offer.");
            return;
        };
        profile_mut(ctx).dispatch_board_cache = None;
        let line = format!(
            "Reposition to {}, {} on {}. Pays {} dollars.",
            job.spoken_destination(),
            // Whole numbers, the board row's distance: "177.0 kilometers"
            // read a decimal the row did not have.
            ctx.settings.distance_text(job.distance_mi, false),
            route.highways().first().cloned().unwrap_or_default(),
            fmt_grouped(job.pay, 0),
        );
        ctx.mark_meaningful_play(MeaningfulPlayReason::JobAccepted);
        launch_driving(
            ctx,
            DrivingLaunch::new(
                job,
                route,
                DRIVE_PHASE_DELIVERY,
                LaunchAnnouncement::Line(line),
            ),
        );
    }
}

impl JobBoardState {
    /// The help on a reposition by ferry; None for any other row.
    fn ferry_help(&self, job: &Job) -> Option<String> {
        (job.bobtail && job.ferry.is_some())
            .then(|| self.reposition_help.clone())
            .flatten()
    }

    /// Read the help a reposition by ferry carries, on the board's clock.
    pub(crate) fn read_reposition_help(&mut self, ctx: &mut GameContext) {
        self.reposition_help = self
            .jobs
            .iter()
            .find(|job| job.bobtail && job.ferry.is_some())
            .cloned()
            .and_then(|job| super::ferry::reposition_help(ctx, &job));
    }

    /// A reposition by ferry boards straight from the board: the docking
    /// line, then the terminal in the far town. A sailing gone by is
    /// rebooked and the row stays.
    fn accept_ferry_reposition(&mut self, ctx: &mut GameContext, index: usize) {
        let mut job = self.jobs[index].clone();
        let boarded = super::ferry::board_reposition(ctx, &mut job);
        if !boarded {
            self.jobs[index] = job;
            self.read_reposition_help(ctx);
            self.refresh(ctx, true);
            return;
        }
        ctx.mark_meaningful_play(MeaningfulPlayReason::JobAccepted);
        ctx.pop_state_with(true, false);
        ctx.replace_state(crate::states::city::CityMenuState::new(ctx, true));
    }
}

impl Menu for JobBoardState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn announce_entry(&mut self, ctx: &mut GameContext) {
        let n = self.jobs.len();
        let plural = if n != 1 { "es" } else { "" };
        // A board the player cannot take work from explains itself before it
        // lists anything. An unexplained empty or refusing board is exactly the
        // kind of silence this game does not do.
        {
            let p = profile(ctx);
            if p.driving_record.suspended(p.game_hours) {
                let line = enforcement::suspension_board_line(p);
                ctx.say(&line);
                return;
            }
        }
        if n == 0 {
            ctx.say("Dispatch board. No jobs available.");
        } else if self.assigned_mode() {
            self.announce_assignment(ctx);
        } else {
            let cal_hours = crate::states::city::dispatch_calendar_hours(ctx);
            let p = profile(ctx);
            let region = ctx
                .world
                .cities
                .get(&ctx.world.resolve_city_key(&p.current_city))
                .map(|c| c.region.as_str());
            // What listed amounts mean is on the job details' pay line, and
            // the objective in Career plan: the entry line is today's board.
            let hos_note = self.hos_board_note(ctx);
            let market = p.market.headline_for_region(region, cal_hours);
            // The board's only key a row cannot explain: F1 on a row opens
            // the job details, so the menu's intro, which had it, is never
            // heard (director, 2026-12-11). No setting gates key hints in
            // menu entry lines; a touch screen has its own market gesture.
            let line =
                format!("Dispatch board. {n} dispatch{plural} available. {hos_note}{market}");
            let line = line.trim_end();
            if ctx.touch_hints() {
                ctx.say(line);
            } else {
                ctx.say(&format!("{line} {}", "Tab is the market."));
            }
            let current = self.current_text(ctx);
            ctx.say_with(current, Say::queued().review(false));
        }
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        if self.assigned_mode() {
            return self.build_assignment_items(ctx);
        }
        let p = profile(ctx);
        let mut items: Vec<MenuItem<Self>> = Vec::new();
        for (i, job) in self.jobs.iter().enumerate() {
            let locked = locked_reason(p, job);
            let mut label = self.job_label(ctx, job, i + 1);
            if !locked.is_empty() {
                label = label.replacen("Job ", "Locked job ", 1);
            }
            let help_text = if let Some(help) = self.ferry_help(job) {
                help
            } else if job.bobtail {
                format!(
                    "Dispatch is sending you empty to {}. After you \
                     accept, Route planning lists rest, fuel, tolls \
                     and weather.",
                    job.spoken_destination()
                )
            } else {
                format!(
                    "Load offer from {} to \
                     {}. After pickup, Route planning lists rest, \
                     fuel, tolls and weather.",
                    job.origin_facility_text(),
                    job.destination_facility_text()
                )
            };
            items.push(
                MenuItem::new(label, move |s: &mut Self, ctx| s.accept(ctx, i)).help(help_text),
            );
        }
        items.push(MenuItem::new("Back to terminal", |s: &mut Self, ctx| {
            s.go_back(ctx)
        }));
        items
    }

    fn handle_event(&mut self, ctx: &mut GameContext, event: &InputEvent) {
        if let Some((key, _, _)) = event.key_down() {
            if key == Key::F1 && !self.jobs.is_empty() {
                if let Some(index) = self.focused_job() {
                    let board: SharedState = ctx.state().expect("the board is the active state");
                    let job = self.jobs[index].clone();
                    // A reposition by ferry has no miles or pay to detail:
                    // F1 reads the sailing, the arrival and who pays.
                    if let Some(help) = self.ferry_help(&job) {
                        ctx.say(&help);
                        return;
                    }
                    let ferry = super::ferry::load_booking_line(ctx, &job);
                    ctx.push_state(JobDetailState::new(board, job, index).with_ferry_line(ferry));
                    return;
                }
            }
            if key == Key::Tab {
                let cal_hours = crate::states::city::dispatch_calendar_hours(ctx);
                let p = profile(ctx);
                let region = ctx
                    .world
                    .cities
                    .get(&ctx.world.resolve_city_key(&p.current_city))
                    .map(|c| c.region.as_str());
                let summary = p.market.summary_for_region(region, cal_hours);
                ctx.say(&summary);
                return;
            }
        }
        default_handle_event(self, ctx, event);
    }
}

impl_state_for_menu!(JobBoardState);

fn dispatch_accepted_board_job(ctx: &mut GameContext, job: Job) {
    let here = ctx.world.resolve_city_key(&profile(ctx).current_city);
    let origin = ctx.world.resolve_city_key(&job.origin);
    if origin != here {
        let Some(corridor) = ctx
            .world
            .supported_route(&here, &origin, None)
            .ok()
            .flatten()
        else {
            profile_mut(ctx).dispatch_board_cache = None;
            ctx.say("That load's city is no longer on the network. Dispatch pulled the offer.");
            return;
        };
        let route = ctx.world.pickup_deadhead_route(
            &corridor,
            &origin,
            &job.origin_location,
            ctx.settings.facility_streets,
        );
        let equipment_note = equipment::dispatch_equipment_note(ctx, &job);
        profile_mut(ctx).dispatch_board_cache = None;
        let line = format!(
            "Accepted.{equipment_note} {} empty to {}.",
            ctx.settings.distance_text(corridor.miles(), false),
            job.origin_offer_text(),
        );
        ctx.mark_meaningful_play(MeaningfulPlayReason::JobAccepted);
        warm_route_feeds(ctx, &job.origin, &job.destination);
        launch_driving(
            ctx,
            DrivingLaunch::new(
                job,
                route,
                DRIVE_PHASE_PICKUP,
                LaunchAnnouncement::Line(line),
            ),
        );
        return;
    }
    let route = ctx.world.facility_approach_route_with(
        &job.origin,
        &job.origin_location,
        ctx.settings.facility_streets,
    );
    let Ok(route) = route else {
        profile_mut(ctx).dispatch_board_cache = None;
        ctx.say("That load's facility is no longer on the network. Dispatch pulled the offer.");
        return;
    };
    let terminal = parked_at(ctx);
    if job_origin_is_this_yard(ctx, &job, &terminal.name) {
        warm_route_feeds(ctx, &job.origin, &job.destination);
        let equipment_note = equipment::dispatch_equipment_note(ctx, &job);
        profile_mut(ctx).dispatch_board_cache = None;
        let snapshot = pickup_snapshot(&job, &PickupSnapshotOptions::default());
        profile_mut(ctx).active_trip = Some(Value::Object(snapshot));
        ctx.save_profile();
        ctx.mark_meaningful_play(MeaningfulPlayReason::JobAccepted);
        ctx.say(&format!(
            "Accepted.{equipment_note} The load is here in the yard."
        ));
        let state = PickupFacilityState::new(ctx, job, PickupOptions::default());
        ctx.push_state(state);
        return;
    }
    let equipment_note = equipment::dispatch_equipment_note(ctx, &job);
    profile_mut(ctx).dispatch_board_cache = None;
    let line = format!(
        "Accepted.{equipment_note} {} empty to {}.",
        ctx.settings.distance_text(route.miles(), false),
        job.origin_short_name()
    );
    ctx.mark_meaningful_play(MeaningfulPlayReason::JobAccepted);
    warm_route_feeds(ctx, &job.origin, &job.destination);
    launch_driving(
        ctx,
        DrivingLaunch::new(
            job,
            route,
            DRIVE_PHASE_PICKUP,
            LaunchAnnouncement::Line(line),
        ),
    );
}

/// Two-option confirmation menu opened when accepting a planned two-load tour
/// offer from the dispatch board (`Job.tour_next_leg.is_some()`).
pub struct TourOfferState {
    menu: MenuCore<Self>,
    pub job: Job,
}

impl TourOfferState {
    pub fn new(job: Job) -> Self {
        TourOfferState {
            menu: MenuCore::new("Planned two-load tour").with_intro_help(
                "Enter accepts your choice. Escape returns to the dispatch board.",
            ),
            job,
        }
    }

    fn choose(&mut self, ctx: &mut GameContext, take_whole_tour: bool) {
        use ff_core::models::jobs::tour::{PlannedTourEvent, PlannedTourState};
        if dispatch_blocked(ctx) {
            return;
        }
        let locked = locked_reason(profile(ctx), &self.job);
        if !locked.is_empty() {
            ctx.audio.play("ui/error");
            ctx.say(&locked);
            return;
        }
        if take_whole_tour {
            let Some(next) = self.job.tour_next_leg.as_deref() else {
                ctx.say("The second load is no longer available.");
                return;
            };
            let locked = locked_reason(profile(ctx), next);
            if !locked.is_empty() {
                ctx.audio.play("ui/error");
                ctx.say(&format!(
                    "Second load: {locked} You can still take the first load."
                ));
                return;
            }
        }
        let mut chosen = self.job.clone();
        let event = if take_whole_tour {
            PlannedTourEvent::TourAccepted
        } else {
            PlannedTourEvent::FirstLegOnlyAccepted
        };
        PlannedTourState::Inactive
            .next(event)
            .write_job(&mut chosen);
        // Back to the board without re-entering it: the dispatch line that
        // follows is the answer, and the board's own opening would only be
        // cut off by it.
        ctx.pop_state_with(true, false);
        dispatch_accepted_board_job(ctx, chosen);
    }
}

impl Menu for TourOfferState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let dest1 = if self.job.destination_spoken.is_empty() {
            ctx.world.spoken_city(&self.job.destination, Some(true))
        } else {
            self.job.destination_spoken.clone()
        };
        let dest2 = self
            .job
            .tour_next_leg
            .as_ref()
            .map_or_else(String::new, |next| {
                if next.destination_spoken.is_empty() {
                    ctx.world.spoken_city(&next.destination, Some(true))
                } else {
                    next.destination_spoken.clone()
                }
            });
        let pay2 = self
            .job
            .tour_next_leg
            .as_ref()
            .map_or_else(|| "0".to_string(), |next| fmt_grouped(next.pay, 0));
        vec![
            MenuItem::new(
                format!("Accept two-load tour ({dest1}, then {dest2})"),
                |s: &mut Self, ctx| s.choose(ctx, true),
            )
            .help(format!(
                "Dispatches leg 1 to {dest1}, then stages leg 2 to {dest2} for {pay2} dollars \
                 on the dispatch board there."
            )),
            MenuItem::new(
                format!("Take first leg only ({dest1})"),
                |s: &mut Self, ctx| s.choose(ctx, false),
            )
            .help(format!(
                "Dispatches the load to {dest1} on its own without committing to the second leg."
            )),
        ]
    }

    fn announce_entry(&mut self, ctx: &mut GameContext) {
        let current = self.current_text(ctx);
        ctx.say(&format!("Planned two-load tour. {current}"));
    }
}

impl_state_for_menu!(TourOfferState);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testing::TestApp;
    use ff_core::models::dispatch_board::AcceptGate;
    use ff_core::models::jobs::cargo_type;

    fn load(pickup: &str) -> Job {
        Job::new(
            cargo_type("general").expect("general freight"),
            12.0,
            "Denver",
            pickup,
            "Silverthorne",
            70.0,
            900.0,
            9.0,
        )
    }

    #[test]
    fn test_dropping_a_dead_offer_clears_both_confirmations() {
        // The rows shift up, so a confirmation heard for one row must not
        // let the load that moves into it skip its own warning.
        let mut app = TestApp::new();
        app.ctx.profile = Some(Profile::named_in("Chain Board", "Denver"));
        let jobs = vec![load("Denver Gone-Away Storage"), load("Denver Cross-Dock")];
        let mut board = JobBoardState::new(&app.ctx, jobs);
        board.advance(BoardEvent::Select {
            load: 0,
            needs_hours: true,
        });
        assert_eq!(board.board.gate, AcceptGate::HoursHeard(0));
        board.drop_dead_offer(&mut app.ctx, 0);
        assert_eq!(board.jobs.len(), 1);
        assert_eq!(board.board.gate, AcceptGate::Clear);
    }

    #[test]
    fn tour_offer_menu_dispatches_both_legs_or_first_leg_only_or_escapes() {
        let mut app = TestApp::new();
        app.ctx.profile = Some(Profile::named_in("Tour Tester", "Chicago"));
        let real_pickup = app.ctx.world.cities["chicago_il_us"]
            .locations
            .iter()
            .find(|l| !matches!(l.facility_type.as_str(), "travel_center" | "truck_parking"))
            .expect("Chicago shipper")
            .name
            .clone();
        let leg2 = Job::new(
            cargo_type("general").expect("general"),
            15.0,
            "indianapolis_in_us",
            "Indianapolis Dock",
            "columbus_oh_us",
            175.0,
            1100.0,
            10.0,
        );
        let mut leg1 = Job::new(
            cargo_type("general").expect("general"),
            15.0,
            "chicago_il_us",
            &real_pickup,
            "indianapolis_in_us",
            185.0,
            980.0,
            10.0,
        );
        leg1.origin_spoken = "Chicago, Illinois".to_string();
        leg1.destination_spoken = "Indianapolis, Indiana".to_string();
        leg1.tour_next_leg = Some(Box::new(leg2.clone()));

        let board = JobBoardState::new(&app.ctx, vec![leg1.clone()]);
        app.push_state(board);
        let existing = serde_json::json!({"existing":true});
        app.ctx.profile.as_mut().unwrap().active_trip = Some(existing.clone());
        app.dispatch_to_state(&InputEvent::key(Key::Return));
        assert!(app.state().unwrap().borrow().as_any().is::<JobBoardState>());
        assert_eq!(
            app.ctx.profile.as_mut().unwrap().active_trip.take(),
            Some(existing)
        );
        app.dispatch_to_state(&InputEvent::key(Key::Return));
        assert!(app
            .state()
            .is_some_and(|s| s.borrow().as_any().is::<TourOfferState>()));
        let tour_row0 = app
            .state()
            .map(|s| {
                let borrow = s.borrow();
                let tour = borrow.as_any().downcast_ref::<TourOfferState>().unwrap();
                tour.menu().items[0].text(tour, &app.ctx)
            })
            .unwrap();
        assert!(
            tour_row0.contains("Indianapolis, Indiana, then Columbus, Ohio"),
            "{tour_row0}"
        );

        // A stale second offer must not commit either leg.
        let mut stale = leg1.clone();
        stale.tour_next_leg.as_mut().unwrap().cargo = cargo_type("turnpike_doubles").unwrap();
        let mut offer = TourOfferState::new(stale);
        offer.choose(&mut app.ctx, true);
        assert!(app.ctx.profile.as_ref().unwrap().active_trip.is_none());
        assert!(app
            .state()
            .unwrap()
            .borrow()
            .as_any()
            .is::<TourOfferState>());

        // Escape leaves neither load taken and returns to the board.
        app.dispatch_to_state(&InputEvent::key(Key::Escape));
        assert!(app
            .state()
            .is_some_and(|s| s.borrow().as_any().is::<JobBoardState>()));
        assert!(app.ctx.profile.as_ref().unwrap().active_trip.is_none());

        // Accept first leg only drops tour_next_leg and sets tour_leg_number = 0.
        app.dispatch_to_state(&InputEvent::key(Key::Return));
        app.dispatch_to_state(&InputEvent::key(Key::Down));
        app.dispatch_to_state(&InputEvent::key(Key::Return));
        assert!(app.state().is_some_and(|s| s
            .borrow()
            .as_any()
            .is::<crate::states::driving::DrivingState>()));
        assert_eq!(
            ff_core::models::jobs::tour::planned_tour_state(
                app.ctx.profile.as_ref().unwrap(),
                None,
                Some(app.ctx.world),
            ),
            ff_core::models::jobs::tour::PlannedTourState::Inactive
        );

        // Now accept both legs and verify FirstLegActive.
        drop(app);
        let mut app2 = TestApp::new();
        app2.ctx.profile = Some(Profile::named_in("Tour Full", "Chicago"));
        let board2 = JobBoardState::new(&app2.ctx, vec![leg1]);
        app2.push_state(board2);
        app2.dispatch_to_state(&InputEvent::key(Key::Return));
        app2.dispatch_to_state(&InputEvent::key(Key::Return));
        let active_job = app2.state().and_then(|s| {
            s.borrow()
                .as_any()
                .downcast_ref::<crate::states::driving::DrivingState>()
                .map(|d| d.job.clone())
        });
        assert_eq!(
            ff_core::models::jobs::tour::planned_tour_state(
                app2.ctx.profile.as_ref().unwrap(),
                active_job.as_ref(),
                Some(app2.ctx.world),
            ),
            ff_core::models::jobs::tour::PlannedTourState::FirstLegActive
        );
    }
}
