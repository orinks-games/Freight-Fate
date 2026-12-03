//! Dispatch descriptions and the reviewable job-detail screen.

use ff_core::models::business::pay_label;
use ff_core::models::jobs::{credentials_clause, facility_text, DescribeOptions, Job};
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
    if job.bobtail {
        return describe_reposition(ctx, total, job, index);
    }
    let p = profile(ctx);
    let business = settlement_for(p, job, true);
    let note = trailer_note(p, job);
    let weight = load_weight_margin(ctx.world, &ctx.settings, p, job);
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
        extra: &weight,
        metric: !ctx.settings.imperial(),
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
        // The delivery clock starts when the loaded truck leaves the shipper,
        // after the drive there and the check-in and loading: a relayed
        // load's deadhead can run longer than the deadline's slack.
        let loaded_departure_h =
            pickup_drive_hours(ctx, job) + (PICKUP_CHECK_IN_MIN + PICKUP_LOADING_MIN) / 60.0;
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
        lines.extend([format!(
            "Deadline {} hours after loading, about {}.",
            fmt_f(job.deadline_game_h, 0),
            appointment_text(p.game_hours, loaded_departure_h + job.deadline_game_h, zone)
        )]);
        let urgency = job.urgency.details_line();
        if !urgency.is_empty() {
            lines.push(urgency.to_string());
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
            lines.push(format!(
                "Cleared for it: you hold {}.",
                credentials_clause(job.cargo.credentials)
            ));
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
            "No cargo, no trailer program, no endorsement needed.".to_string(),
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
