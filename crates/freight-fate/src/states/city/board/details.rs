//! Dispatch descriptions and the reviewable job-detail screen.

use ff_core::data::world::air_miles;
use ff_core::models::business::{is_owner_operator, pay_label};
use ff_core::models::freight_geography;
use ff_core::models::jobs::{credentials_clause_in, facility_text, DescribeOptions, Job};
use ff_core::models::market::market_condition;
use ff_core::pyfmt::{fmt_f, fmt_grouped};
use ff_core::sim::timezones::{appointment_text, city_zone};

use crate::app::{GameContext, SharedState};
use crate::impl_state_for_menu;
use crate::states::base::{Menu, MenuCore, MenuItem};
use crate::states::city::{
    base_menu_current_help, profile, PICKUP_CHECK_IN_MIN, PICKUP_LOADING_MIN,
};

use super::briefing;
use super::fit;
use super::weight::load_weight_margin;
use super::{
    locked_reason, market_preview, pay_basis_note, pickup_drive_hours, settlement_for,
    trailer_note, JobBoardState,
};

/// Board line for a carrier-assigned reposition.
fn describe_reposition(ctx: &GameContext, total: usize, job: &Job, index: Option<usize>) -> String {
    let prefix = match index {
        Some(i) => format!("Job {i} of {total}: "),
        None => String::new(),
    };
    if job.ferry.is_some() {
        return format!(
            "{prefix}Reposition to {} by ferry.",
            job.spoken_destination()
        );
    }
    format!(
        "{prefix}Reposition, empty, to {}, {}. Pays {} dollars.",
        job.spoken_destination(),
        ctx.settings.distance_text(job.distance_mi, false),
        fmt_grouped(job.pay, 0),
    )
}

/// Job-board description. `index` is the one-based board position.
pub fn describe_job(ctx: &GameContext, total: usize, job: &Job, index: Option<usize>) -> String {
    describe_board_row(ctx, total, job, index, RowNotes::default())
}

/// Lane notes a board row leaves out because the board or the row's
/// recommendation already says them.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct RowNotes {
    pub hide_home: bool,
    pub hide_goal: bool,
}

/// Whether every load on `jobs` carries the homeward note. A note every row
/// shares tells the driver nothing (PR 951 drive: all five Miami rows said
/// it), so the rows leave it out; Job details still reads it.
pub(super) fn home_note_on_every_row(ctx: &GameContext, jobs: &[Job]) -> bool {
    let p = profile(ctx);
    if !fit::is_home_time_due(ctx.world, p, &ctx.settings.hos_mode) {
        return false;
    }
    let mut loads = jobs.iter().filter(|j| !j.bobtail).peekable();
    loads.peek().is_some() && loads.all(|j| briefing::home_lane_note(ctx, j).is_some())
}

/// Whether every load on `jobs` carries the destination-request note; the
/// rows then leave it out the way they leave out a shared homeward note.
pub(super) fn goal_note_on_every_row(ctx: &GameContext, jobs: &[Job]) -> bool {
    let mut loads = jobs.iter().filter(|j| !j.bobtail).peekable();
    loads.peek().is_some() && loads.all(|j| briefing::destination_goal_lane_note(ctx, j).is_some())
}

/// A board row. The regional market and lane rate are in Job details and
/// on Tab, not on the row: the lane rate is already in the pay, and the
/// destination's market repeated on every row bound for one region.
pub(super) fn describe_board_row(
    ctx: &GameContext,
    total: usize,
    job: &Job,
    index: Option<usize>,
    notes: RowNotes,
) -> String {
    if job.bobtail {
        return describe_reposition(ctx, total, job, index);
    }
    let p = profile(ctx);
    let business = settlement_for(p, job, true);
    let note = trailer_note(p, job);
    let mut extras: Vec<String> = Vec::new();
    let weight = load_weight_margin(ctx.world, &ctx.settings, p, job);
    if !weight.is_empty() {
        extras.push(weight);
    }
    let wait_h = job.pickup_wait_h(p.game_hours);
    if wait_h >= 0.25 {
        let zone = ctx
            .world
            .city(&job.origin)
            .map(|c| city_zone(c))
            .unwrap_or(ff_core::sim::timezones::EASTERN);
        extras.push(format!(
            "Ready {}.",
            appointment_text(p.game_hours, wait_h, zone)
        ));
    }
    if let Some(next) = &job.tour_next_leg {
        let dest = if next.destination_spoken.is_empty() {
            ctx.world.spoken_city(&next.destination, Some(true))
        } else {
            next.destination_spoken.clone()
        };
        extras.push(format!(
            "Planned two-load tour: next leg to {}, {} dollars.",
            dest,
            fmt_grouped(next.pay, 0),
        ));
    }
    let goal_note = briefing::destination_goal_lane_note(ctx, job);
    let same_city_as_goal = goal_note.is_some()
        && p.hos
            .destination_goal
            .working_toward_city()
            .is_some_and(|g| {
                fit::home_target_city(ctx.world, p)
                    .is_some_and(|h| h == ctx.world.resolve_city_key(g))
            });
    if let Some(note) = goal_note.filter(|_| !notes.hide_goal) {
        extras.push(note);
    }
    if !notes.hide_home
        && !same_city_as_goal
        && fit::is_home_time_due(ctx.world, p, &ctx.settings.hos_mode)
    {
        if let Some(note) = briefing::home_lane_note(ctx, job) {
            extras.push(note.to_string());
        }
    }
    if ctx.settings.hos_mode == "realistic" && !job.team {
        let route = super::first_drive_route(ctx.world, job);
        let plan = ff_core::models::jobs::plan_hos_for_mode(
            super::first_drive_mi(job),
            route.as_ref(),
            Some(ctx.world),
            Some(&p.hos),
            &ctx.settings.hos_mode,
        );
        if let Some(warning) =
            briefing::restart_warning_line(ctx, job, plan.restarts, plan.restart_hours)
        {
            extras.push(warning);
        }
    }
    let extra = extras.join(" ");
    let profile_words = p.home_words();
    let preview = market_preview(&business);
    let mut distance = ctx.settings.distance_text(job.distance_mi, false);
    // A ferry load's miles are the driven ones; the crossing is named. With
    // a port at both ends nothing is driven, and no line says 0 miles.
    if let Some(town) = crate::states::city::ferry::load_port_town(ctx, job) {
        distance = if job.distance_mi < 1.0 {
            format!("By the ferry from {town}")
        } else {
            format!("{distance} and the ferry from {town}")
        };
    }
    // A load dispatch relayed from a nearby city: the empty drive to the
    // pickup comes first, and the board line says how far.
    let here = ctx.world.resolve_city_key(&p.current_city);
    let empty_first = if ctx.world.resolve_city_key(&job.origin) == here {
        String::new()
    } else {
        ctx.world
            .supported_route(&here, &job.origin, None)
            .ok()
            .flatten()
            .map(|route| ctx.settings.distance_text(route.miles(), false))
            .unwrap_or_else(|| "a drive".to_string())
    };
    job.describe(&DescribeOptions {
        index,
        total: index.map(|_| total),
        trailer_note: &note,
        display_pay: Some(business.gross_pay),
        pay_preview: &preview,
        distance_text: &distance,
        empty_first: &empty_first,
        extra: &extra,
        metric: !ctx.settings.imperial(),
        words: profile_words,
    })
}

const JOB_DETAIL_INTRO_HELP: &str =
    "Up and down review the lines, Home and End jump to the ends. Enter repeats a line, or \
     accepts on Accept this dispatch. Escape returns to the dispatch board.";

const JOB_DETAIL_TOUCH_HELP: &str =
    "Flick right or left to review the lines, and flick up or down with three fingers to jump to \
     the ends. Flick down with two fingers to return to the dispatch board.";

pub struct JobDetailState {
    menu: MenuCore<Self>,
    /// The board this job came from, for `Accept this dispatch`.
    board: SharedState,
    pub job: Job,
    job_index: usize,
    /// The booked sailing, for a load that rides the ferry.
    ferry_line: Option<String>,
}

impl JobDetailState {
    /// `job_index` is the job's position on its board.
    pub fn new(board: SharedState, job: Job, job_index: usize) -> Self {
        JobDetailState {
            menu: MenuCore::new("Job details")
                .with_intro_help(JOB_DETAIL_INTRO_HELP)
                .with_touch_help(JOB_DETAIL_TOUCH_HELP),
            board,
            job,
            job_index,
            ferry_line: None,
        }
    }

    /// The booking line a ferry load's details read after its distance.
    pub fn with_ferry_line(mut self, line: Option<String>) -> Self {
        self.ferry_line = line;
        self
    }

    fn accept(&mut self, ctx: &mut GameContext) {
        ctx.pop_state();
        let board = self.board.clone();
        let index = self.job_index;
        if let Ok(mut state) = board.try_borrow_mut() {
            if let Some(board) = state.as_any_mut().downcast_mut::<JobBoardState>() {
                board.accept(ctx, index);
            }
        };
    }

    fn detail_lines(&self, ctx: &GameContext) -> Vec<String> {
        let job = &self.job;
        if job.bobtail {
            return self.reposition_detail_lines(ctx);
        }
        let p = profile(ctx);
        let business = settlement_for(p, job, true);
        let dollars_per_mile = business.gross_pay / job.distance_mi.max(1.0);
        let s = &ctx.settings;
        let world = ctx.world;
        let destination_text = facility_text(
            &job.destination_type,
            &job.destination_location,
            &world.spoken_city(&job.destination, Some(true)),
            &job.destination_locality,
        );
        let zone = world
            .city(&job.destination)
            .map(|city| city_zone(city))
            .unwrap_or(ff_core::sim::timezones::EASTERN);
        let origin_zone = world
            .city(&job.origin)
            .map(|c| city_zone(c))
            .unwrap_or(ff_core::sim::timezones::EASTERN);
        let wait_h = job.pickup_wait_h(p.game_hours);
        // The delivery clock starts when the loaded truck leaves the shipper,
        // after the drive there and the check-in and loading: a relayed
        // load's deadhead can run longer than the deadline's slack.
        let loaded_departure_h = wait_h.max(pickup_drive_hours(ctx, job))
            + (PICKUP_CHECK_IN_MIN + PICKUP_LOADING_MIN) / 60.0;
        // A ferry load with a port at both ends drives under a mile: no
        // Distance row and no per-mile figure, which would divide the pay
        // by nothing. The booking line names the crossing.
        let driven = job.distance_mi >= 1.0 || self.ferry_line.is_none();
        let mut lines = vec![
            format!("Cargo: {}.", job.spoken_cargo_label()),
            format!("Origin: {}.", job.origin_facility_text()),
            format!("Destination: {destination_text}."),
        ];
        if driven {
            lines.push(format!(
                "Distance: {}.",
                s.distance_text(job.distance_mi, false)
            ));
        }
        lines.extend(self.ferry_line.clone());
        lines.push(format!(
            "{}: {} dollars.",
            pay_label(&p.business_status),
            fmt_grouped(business.gross_pay, 0)
        ));
        if driven {
            lines.push(format!(
                "Dollars per {}: {}.",
                s.distance_unit_text(false),
                fmt_f(s.per_distance(dollars_per_mile), 2)
            ));
        }
        if wait_h >= 0.25 {
            lines.push(format!(
                "Pickup window: ready {}, about {} hours from now. You can rest first or head to \
                 the shipper and wait.",
                appointment_text(p.game_hours, wait_h, origin_zone),
                fmt_f(wait_h, 0),
            ));
        }
        lines.extend([format!(
            "Deadline {} hours after loading, about {}.",
            fmt_f(job.deadline_game_h, 0),
            appointment_text(p.game_hours, loaded_departure_h + job.deadline_game_h, zone)
        )]);
        let urgency = job.urgency.details_line();
        if !urgency.is_empty() {
            lines.push(urgency.to_string());
        }
        if let Some(next) = &job.tour_next_leg {
            let leg1_dest = if job.destination_spoken.is_empty() {
                world.spoken_city(&job.destination, Some(true))
            } else {
                job.destination_spoken.clone()
            };
            let leg2_dest = if next.destination_spoken.is_empty() {
                world.spoken_city(&next.destination, Some(true))
            } else {
                next.destination_spoken.clone()
            };
            lines.push(format!(
                "Planned two-load tour: next leg from {leg1_dest} to {leg2_dest}, {} of {}, {}, pays {} dollars.",
                s.tons_text(next.weight_tons),
                next.spoken_cargo_label(),
                s.distance_text(next.distance_mi, false),
                fmt_grouped(next.pay, 0),
            ));
        }
        // The details say it once, with the distance left; the row's short
        // note would only repeat it.
        if briefing::destination_goal_lane_note(ctx, job).is_some() {
            if let Some(goal_raw) = p.hos.destination_goal.working_toward_city() {
                let goal_key = world.resolve_city_key(goal_raw);
                let here_key = world.resolve_city_key(&p.current_city);
                let dest_key = world.resolve_city_key(job.receiver_city());
                let goal_name = world
                    .cities
                    .get(&goal_key)
                    .map_or("your requested city", |c| c.name.as_str());
                if dest_key == goal_key {
                    lines.push(format!("This load takes you to {goal_name}."));
                } else if let (Some(goal_c), Some(here_c), Some(dest_c)) = (
                    world.cities.get(&goal_key),
                    world.cities.get(&here_key),
                    world.cities.get(&dest_key),
                ) {
                    let d_here = air_miles(here_c.lat, here_c.lon, goal_c.lat, goal_c.lon);
                    let d_dest = air_miles(dest_c.lat, dest_c.lon, goal_c.lat, goal_c.lon);
                    if d_here - d_dest >= 40.0 {
                        let distance = s.distance_text(d_dest, false);
                        lines.push(format!(
                            "This load works you toward {goal_name}, leaving you about {distance} \
                             away."
                        ));
                    }
                }
            }
        }
        if let Some(note) = briefing::home_lane_note(ctx, job) {
            let show_detail = fit::is_home_time_due(world, p, &ctx.settings.hos_mode);
            if show_detail {
                lines.push(note.to_string());
                if let Some(home_key) = fit::home_target_city(world, p) {
                    let here_key = world.resolve_city_key(&p.current_city);
                    let dest_key = world.resolve_city_key(job.receiver_city());
                    let at_terminal = p.hiring_carrier().is_some()
                        && !p.home_terminal_city.trim().is_empty()
                        && home_key == world.resolve_city_key(&p.home_terminal_city);
                    if dest_key == home_key {
                        lines.push(if at_terminal {
                            "Ends at your home terminal.".to_string()
                        } else {
                            "Ends at your home city.".to_string()
                        });
                    } else if let (Some(home_c), Some(here_c), Some(dest_c)) = (
                        world.cities.get(&home_key),
                        world.cities.get(&here_key),
                        world.cities.get(&dest_key),
                    ) {
                        let d_here = air_miles(here_c.lat, here_c.lon, home_c.lat, home_c.lon);
                        let d_dest = air_miles(dest_c.lat, dest_c.lon, home_c.lat, home_c.lon);
                        if d_here - d_dest >= 40.0 {
                            let distance = s.distance_text(d_dest, false);
                            lines.push(if at_terminal {
                                format!("Leaves you about {distance} from your home terminal.")
                            } else {
                                format!("Leaves you about {distance} from your home city.")
                            });
                        }
                    }
                }
            }
        }
        // The board row gives the head count; the limit the deadline answers
        // to is said here, once.
        if let Some(head) = job.cattle_head_text() {
            lines.push(format!("Cattle: {head}. They can ride 28 hours."));
        }
        lines.extend(briefing::hours_lines(ctx, job));
        lines.push(briefing::fuel_line(ctx, job));
        lines.push(format!("Equipment: {}.", job.equipment_text()));
        match market_condition(job.market_mult) {
            "tight" => lines.push("Market: tight, so this load pays more than usual.".to_string()),
            "loose" => lines.push("Market: loose, so this load pays less than usual.".to_string()),
            _ => {}
        }
        if is_owner_operator(&p.business_status) {
            let dest_key = world.resolve_city_key(&job.destination);
            if let Some(dest_city) = world.cities.get(&dest_key) {
                let doy =
                    freight_geography::day_of_year_from_calendar_hours(p.calendar_game_hours());
                if let Some(line) = freight_geography::regional_market_line(
                    &dest_city.region,
                    doy,
                    p.market.seed as u64,
                    p.market.day,
                ) {
                    lines.push(format!("Destination market: {line}"));
                }
                if job.lane_rate_mult >= 1.05 {
                    let pct = fmt_f((job.lane_rate_mult - 1.0) * 100.0, 0);
                    lines.push(format!(
                        "Lane rate: pays about {pct} percent above average for this corridor."
                    ));
                } else if job.lane_rate_mult <= 0.95 {
                    let pct = fmt_f((1.0 - job.lane_rate_mult) * 100.0, 0);
                    lines.push(format!(
                        "Lane rate: pays about {pct} percent below average for this corridor."
                    ));
                }
            }
        }
        let weight = load_weight_margin(ctx.world, &ctx.settings, p, job);
        if !weight.is_empty() {
            lines.insert(4 + usize::from(self.ferry_line.is_some()), weight);
        }
        if let Some(material) = job.hazmat {
            lines.insert(1, format!("Material: {}.", material.card_text()));
        }
        let trailer = trailer_note(p, job);
        if !trailer.is_empty() {
            lines.push(format!("Trailer: {trailer}"));
        }
        let locked = locked_reason(p, job);
        if !locked.is_empty() {
            lines.push(format!("Locked: {locked}"));
        } else if !job.cargo.credentials.is_empty() {
            let credentials_clause = credentials_clause_in(job.cargo.credentials, p.home_words());
            lines.push(format!("Cleared for it: you hold {credentials_clause}."));
        }
        lines
    }

    fn reposition_detail_lines(&self, ctx: &GameContext) -> Vec<String> {
        let job = &self.job;
        vec![
            "Reposition, empty.".to_string(),
            format!(
                "Destination: {}.",
                ctx.world.spoken_city(&job.destination, Some(true))
            ),
            format!(
                "Distance: {}.",
                ctx.settings.distance_text(job.distance_mi, false)
            ),
            format!(
                "Pay for driving empty: {} dollars.",
                fmt_grouped(job.pay, 0)
            ),
            if profile(ctx).home_words().is_canadian() {
                "No cargo, no trailer program, no training needed."
            } else {
                "No cargo, no trailer program, no endorsement needed."
            }
            .to_string(),
        ]
    }
}

impl Menu for JobDetailState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn announce_entry(&mut self, ctx: &mut GameContext) {
        let current = self.current_text(ctx);
        ctx.say(&format!("Job details. {current}"));
    }

    fn current_help(&self, ctx: &GameContext) -> String {
        if ctx.touch_hints() {
            return format!(
                "{JOB_DETAIL_TOUCH_HELP} {}",
                base_menu_current_help(self, ctx)
            );
        }
        format!(
            "{JOB_DETAIL_INTRO_HELP} {}",
            base_menu_current_help(self, ctx)
        )
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let status = profile(ctx).business_status.clone();
        let pay_line = format!("{}: ", pay_label(&status));
        let mut items: Vec<MenuItem<Self>> = self
            .detail_lines(ctx)
            .into_iter()
            .map(|line| {
                // The pay line's help says what the listed amount is, which
                // the board's entry line no longer explains.
                let pay = !self.job.bobtail && line.starts_with(&pay_line);
                let help = if pay {
                    pay_basis_note(&status)
                } else {
                    "Enter repeats this line."
                };
                let spoken = line.clone();
                let item =
                    MenuItem::new(line, move |_s: &mut Self, ctx| ctx.say(&spoken)).help(help);
                if pay {
                    item
                } else {
                    item.touch_help("Double tap repeats this line.")
                }
            })
            .collect();
        let locked = locked_reason(profile(ctx), &self.job);
        if !locked.is_empty() {
            let spoken = locked.clone();
            items.push(
                MenuItem::new(
                    format!("Cannot accept this dispatch: {locked}"),
                    move |_s: &mut Self, ctx| ctx.say(&spoken),
                )
                .help(format!("This dispatch is locked. {locked}")),
            );
        } else {
            items.push(
                MenuItem::new("Accept this dispatch", |s: &mut Self, ctx| s.accept(ctx))
                    .help("Accepts and begins the pickup drive."),
            );
        }
        items.push(
            MenuItem::new("Back to dispatch board", |s: &mut Self, ctx| s.go_back(ctx))
                .help("Back without accepting."),
        );
        items
    }
}

impl_state_for_menu!(JobDetailState);
