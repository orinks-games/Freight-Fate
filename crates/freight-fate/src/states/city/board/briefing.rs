//! The hours and fuel a dispatch will ask of the driver, as Job details
//! lines: what a run needs is read before it is accepted, not met as a
//! countdown at the wheel (player report, 2026-10-17).

use ff_core::data::world_models::Route;
use ff_core::models::jobs::{plan_hos, plan_hos_for_mode, Job};
use ff_core::pyfmt::fmt_f;
use ff_core::sim::hos::{limits, night_driving_line};
use ff_core::sim::timezones::to_local;

use crate::app::GameContext;
use crate::states::city::{city_local_zone, profile};
use crate::states::city_pickup::{PICKUP_CHECK_IN_MIN, PICKUP_LOADING_MIN};
use crate::states::driving_core::ASSUMED_RANGE_MPG;

use super::{fit, pickup_drive_hours};

/// Concise homeward lane note when away from home on a load that delivers at
/// home or materially closes the distance toward home.
pub(super) fn home_lane_note(ctx: &GameContext, job: &Job) -> Option<&'static str> {
    if job.bobtail {
        return None;
    }
    let p = profile(ctx);
    let home_key = fit::home_target_city(ctx.world, p)?;
    let here_key = ctx.world.resolve_city_key(&p.current_city);
    if here_key == home_key {
        return None;
    }
    let dest_key = ctx.world.resolve_city_key(job.receiver_city());
    if dest_key == home_key {
        return Some("This load works you toward home.");
    }
    let (Some(home_c), Some(here_c), Some(dest_c)) = (
        ctx.world.cities.get(&home_key),
        ctx.world.cities.get(&here_key),
        ctx.world.cities.get(&dest_key),
    ) else {
        return None;
    };
    let d_here = ff_core::data::world::air_miles(here_c.lat, here_c.lon, home_c.lat, home_c.lon);
    let d_dest = ff_core::data::world::air_miles(dest_c.lat, dest_c.lon, home_c.lat, home_c.lon);
    if d_here - d_dest >= 40.0 {
        Some("This load works you toward home.")
    } else {
        None
    }
}

/// Concise destination-request lane note on a board offer when a load
/// delivers directly to the requested city, or closes at least 40 air miles
/// and [`DESTINATION_GOAL_NOTE_MIN_PROGRESS`] of the distance toward it. The
/// share keeps a short hop into the mountains from Denver (Silverthorne, 40
/// air miles nearer Phoenix out of 590) from reading as progress (PR 953 drive).
///
/// [`DESTINATION_GOAL_NOTE_MIN_PROGRESS`]: ff_core::models::dispatch_fit::DESTINATION_GOAL_NOTE_MIN_PROGRESS
pub(super) fn destination_goal_lane_note(ctx: &GameContext, job: &Job) -> Option<String> {
    if job.bobtail {
        return None;
    }
    let p = profile(ctx);
    let goal_raw = p.hos.destination_goal.working_toward_city()?;
    let goal_key = ctx.world.resolve_city_key(goal_raw);
    let here_key = ctx.world.resolve_city_key(&p.current_city);
    if here_key == goal_key {
        return None;
    }
    let goal_city = ctx.world.cities.get(&goal_key)?;
    let goal_name = goal_city.name.as_str();
    let dest_key = ctx.world.resolve_city_key(job.receiver_city());
    if dest_key == goal_key {
        return Some(format!("This load takes you to {goal_name}."));
    }
    let (Some(here_c), Some(dest_c)) = (
        ctx.world.cities.get(&here_key),
        ctx.world.cities.get(&dest_key),
    ) else {
        return None;
    };
    let d_here =
        ff_core::data::world::air_miles(here_c.lat, here_c.lon, goal_city.lat, goal_city.lon);
    let d_dest =
        ff_core::data::world::air_miles(dest_c.lat, dest_c.lon, goal_city.lat, goal_city.lon);
    let closer = d_here - d_dest;
    (closer >= 40.0
        && closer / d_here >= ff_core::models::dispatch_fit::DESTINATION_GOAL_NOTE_MIN_PROGRESS)
        .then(|| format!("This load works you toward {goal_name}."))
}

/// Spoken cycle-restart warning under Realistic HOS when `plan.restarts > 0` or
/// `job.deadline_covers_restart`. Never emitted under Relaxed HOS.
pub(super) fn restart_warning_line(
    ctx: &GameContext,
    job: &Job,
    plan_restarts: u32,
    plan_restart_h: f64,
) -> Option<String> {
    if job.team || ctx.settings.hos_mode != "realistic" {
        return None;
    }
    if plan_restarts == 0 && !job.deadline_covers_restart {
        return None;
    }
    let canada_route = super::first_drive_route(ctx.world, job)
        .as_ref()
        .is_none_or(ff_core::models::jobs::cross_border::route_stays_in_canada);
    let canadian = plan_restart_h >= 35.5
        || (plan_restarts == 0 && profile(ctx).hos.rules.is_canadian() && canada_route);
    Some(
        if canadian {
            "Requires a 36-hour restart along the way."
        } else {
            "Requires a 34-hour restart along the way."
        }
        .to_string(),
    )
}

/// "Trip hours: about 14 driving hours, with a 10-hour sleep." then the
/// driver's own driving time left.
///
/// "About 4 hours of night driving." follows the trip line, and stands alone
/// with hours of service off, where it is the planning line left.
pub(super) fn hours_lines(ctx: &GameContext, job: &Job) -> Vec<String> {
    let mode = &ctx.settings.hos_mode;
    let p = profile(ctx);
    // The clock as the loaded truck leaves the shipper: the drive to the
    // pickup and the check-in and loading come off the shift first.
    let pickup_h = pickup_drive_hours(ctx, job);
    let mut clock = p.hos.clone();
    if pickup_h > 0.0 {
        clock.drive(pickup_h * 60.0);
    }
    clock.on_duty(PICKUP_CHECK_IN_MIN + PICKUP_LOADING_MIN);
    // A load booked on a ferry: the drive to the port, the part on the clock.
    let route = super::first_drive_route(ctx.world, job);
    let plan = plan_hos_for_mode(
        super::first_drive_mi(job),
        route.as_ref(),
        Some(ctx.world),
        Some(&clock),
        mode,
    );
    let night = night_line(ctx, pickup_h + plan.drive_h);
    if limits(mode).is_none() {
        return night.into_iter().collect();
    }
    // Whole lines, so a translation matches each one as it is spoken.
    let hours = fmt_f(pickup_h + plan.drive_h, 1);
    let sleeps = plan.sleeps;
    // A route that stays in Canada plans the 8-hour Canadian night.
    let eight = plan.eight_hour_nights();
    let trip = match (sleeps, plan.breaks) {
        // A team load's deadline has the drivers changing over where a solo
        // driver would sleep: naming the sleeps planned a run the deadline
        // cannot fit (player report, 2026-10-20).
        (1.., _) if job.team && eight => format!(
            "Trip hours: about {hours} driving hours, with the co-driver taking turns instead of \
             8-hour sleeps."
        ),
        (1.., _) if job.team => format!(
            "Trip hours: about {hours} driving hours, with the co-driver taking turns instead of \
             10-hour sleeps."
        ),
        (0, 0) => format!("Trip hours: about {hours} driving hours."),
        (0, _) => format!("Trip hours: about {hours} driving hours, with a 30-minute break."),
        (1, _) if eight => {
            format!("Trip hours: about {hours} driving hours, with an 8-hour sleep.")
        }
        (1, _) => format!("Trip hours: about {hours} driving hours, with a 10-hour sleep."),
        _ if eight => {
            format!("Trip hours: about {hours} driving hours, with {sleeps} 8-hour sleeps.")
        }
        _ => format!("Trip hours: about {hours} driving hours, with {sleeps} 10-hour sleeps."),
    };
    let mut lines = match job.ferry.as_ref().filter(|_| job.ferry_ahead()) {
        // A ferry load says its two drives apart (Brief D, ruling 2): the
        // trip line planned only the drive to the port, and read 0.0 from
        // a town where the shipper stands by the terminal.
        Some(ferry) => ferry_hours_lines(ctx, job, ferry, &hours, &plan),
        None => vec![trip],
    };
    if let Some(restart) = restart_warning_line(ctx, job, plan.restarts, plan.restart_hours) {
        lines.push(restart);
    }
    lines.extend(night);
    lines.push(p.hos.drive_time_summary(mode, true, false));
    // Where the co-driver is offered, before the rows turn up there: the
    // dock's own test, on the clock the loaded truck leaves with. A team
    // load says so in its deadline already.
    let drive_min = crate::states::city_pickup_team::team_drive_min(ctx, job);
    if !job.team && ff_core::models::co_driver::team_worthwhile(&clock, mode, drive_min) {
        lines.push(
            "Co-driver: offered at the shipper's dock or from the pause menu, on your current hours."
                .to_string(),
        );
    }
    lines
}

/// "To the ferry: about 0.5 driving hours." with the trip line's endings,
/// then "After the ferry: about 33.2 driving hours." planned on a rested
/// clock with no ending, since the driver plans that part when they land.
/// A part under a tenth of an hour has no line.
fn ferry_hours_lines(
    ctx: &GameContext,
    job: &Job,
    ferry: &ff_core::models::jobs::ferry_lane::FerryLoad,
    hours: &str,
    plan: &ff_core::models::jobs::HosPlan,
) -> Vec<String> {
    let (sleeps, breaks) = (plan.sleeps, plan.breaks);
    let mut lines = Vec::new();
    // The ferry ports are in Washington and British Columbia; a drive to
    // Prince Rupert that stays in Canada plans the 8-hour night.
    if hours != "0.0" && plan.eight_hour_nights() {
        lines.push(match (sleeps, breaks) {
            (1.., _) if job.team => format!(
                "To the ferry: about {hours} driving hours, with the co-driver taking turns \
                 instead of 8-hour sleeps."
            ),
            (0, 0) => format!("To the ferry: about {hours} driving hours."),
            (0, _) => format!("To the ferry: about {hours} driving hours, with a 30-minute break."),
            (1, _) => format!("To the ferry: about {hours} driving hours, with an 8-hour sleep."),
            _ => {
                format!("To the ferry: about {hours} driving hours, with {sleeps} 8-hour sleeps.")
            }
        });
    } else if hours != "0.0" {
        lines.push(match (sleeps, breaks) {
            (1.., _) if job.team => format!(
                "To the ferry: about {hours} driving hours, with the co-driver taking turns \
                 instead of 10-hour sleeps."
            ),
            (0, 0) => format!("To the ferry: about {hours} driving hours."),
            (0, _) => format!("To the ferry: about {hours} driving hours, with a 30-minute break."),
            (1, _) => format!("To the ferry: about {hours} driving hours, with a 10-hour sleep."),
            _ => {
                format!("To the ferry: about {hours} driving hours, with {sleeps} 10-hour sleeps.")
            }
        });
    }
    if ferry.from_port_mi > 0.0 {
        let route = ctx
            .world
            .supported_route(&ferry.arrive_city, &job.destination, None)
            .ok()
            .flatten();
        let after = plan_hos(ferry.from_port_mi, route.as_ref(), Some(ctx.world), None);
        let hours = fmt_f(after.drive_h, 1);
        if hours != "0.0" {
            lines.push(format!("After the ferry: about {hours} driving hours."));
        }
    }
    lines
}

/// "About 4 hours of night driving.": how much of `drive_h` hours of
/// driving, leaving now and driving straight through, falls between 9 PM and
/// 5 AM on the clock where the driver stands.
fn night_line(ctx: &GameContext, drive_h: f64) -> Option<String> {
    let start_local = to_local(profile(ctx).game_hours, city_local_zone(ctx));
    night_driving_line(start_local, drive_h)
}

/// "Fuel: 60 percent, about 900 miles of range.", and "short of this trip"
/// when the tank will not reach the destination.
pub(super) fn fuel_line(ctx: &GameContext, job: &Job) -> String {
    let p = profile(ctx);
    let tank = p.truck_specs().fuel_tank_gal;
    let fuel = p.truck_fuel_gal().min(tank);
    let pct = if tank > 0.0 { fuel / tank * 100.0 } else { 0.0 };
    let range_mi = fuel * ASSUMED_RANGE_MPG;
    let here = ctx.world.resolve_city_key(&p.current_city);
    let deadhead_mi = if ctx.world.resolve_city_key(&job.origin) == here {
        0.0
    } else {
        ctx.world
            .supported_route(&here, &job.origin, None)
            .ok()
            .flatten()
            .map(|route| route.miles())
            .unwrap_or(0.0)
    };
    let percent = fmt_f(pct, 0);
    let range = ctx.settings.distance_text(range_mi, false);
    if range_mi < deadhead_mi + job.distance_mi {
        format!("Fuel: {percent} percent, about {range} of range, short of this trip.")
    } else {
        format!("Fuel: {percent} percent, about {range} of range.")
    }
}

/// The departure briefing, spoken once as the loaded truck leaves: the
/// driver's hours and tank, then the one stop this run will need, if any.
/// "Driving time left: 7 hours, duty window 9 hours. Fuel: 60 percent. This
/// run needs a 10-hour sleep. About 4 hours of night driving."
///
/// With the co-driver taking the wheel (`team`), the stop line is left out:
/// the team changes drivers instead of stopping for the solo driver's sleep.
pub(crate) fn departure_briefing(ctx: &GameContext, route: &Route, team: bool) -> String {
    let p = profile(ctx);
    let mode = &ctx.settings.hos_mode;
    let mut parts: Vec<String> = Vec::new();
    let mut needs: Option<String> = None;
    // Only what changes the plan: hours already out, the stop this run
    // needs, a tank short of the trip. Full hours and fuel are on H and F
    // (owner, 2026-11-04: "we only need the essential information").
    let shift_over = matches!(
        p.hos.hours_state(mode, true),
        ff_core::sim::hos::HoursState::OutOfHours { limit, .. }
            if limit != ff_core::sim::hos::HoursLimit::Break
    );
    if shift_over {
        parts.push(p.hos.drive_time_summary(mode, true, true));
    }
    if limits(mode).is_some() && !team && !shift_over {
        let plan = plan_hos(route.miles(), Some(route), Some(ctx.world), Some(&p.hos));
        let eight = plan.eight_hour_nights();
        needs = match (plan.sleeps, plan.breaks) {
            (0, 0) => None,
            (0, _) => Some("This run needs a 30-minute break.".to_string()),
            (1, _) if eight => Some("This run needs an 8-hour sleep.".to_string()),
            (1, _) => Some("This run needs a 10-hour sleep.".to_string()),
            (sleeps, _) if eight => Some(format!("This run needs {sleeps} 8-hour sleeps.")),
            (sleeps, _) => Some(format!("This run needs {sleeps} 10-hour sleeps.")),
        };
    }
    let tank = p.truck_specs().fuel_tank_gal;
    let fuel = p.truck_fuel_gal().min(tank);
    let percent = fmt_f(if tank > 0.0 { fuel / tank * 100.0 } else { 0.0 }, 0);
    let range_mi = fuel * ASSUMED_RANGE_MPG;
    if range_mi < route.miles() {
        let range = ctx.settings.distance_text(range_mi, false);
        parts.push(format!(
            "Fuel: {percent} percent, about {range} of range, short of this trip."
        ));
    }
    parts.extend(needs);
    let drive_h = plan_hos(route.miles(), Some(route), Some(ctx.world), None).drive_h;
    parts.extend(night_line(ctx, drive_h));
    parts.join(" ")
}

#[cfg(test)]
mod ferry_tests {
    use super::*;
    use crate::app::testing::TestApp;
    use ff_core::models::jobs::cargo_type;
    use ff_core::models::jobs::ferry_lane::FerryLoad;
    use ff_core::models::profile::Profile;
    use ff_core::sim::ferry::{FerryPassage, Sailing};

    fn ferry_load(origin: &str, depart: &str, arrive: &str, to_port_mi: f64) -> Job {
        let mut job = Job::new(
            cargo_type("food").expect("food"),
            12.0,
            origin,
            "x",
            "seattle_wa_us",
            to_port_mi + 90.0,
            900.0,
            200.0,
        );
        job.ferry = Some(FerryLoad {
            from: String::new(),
            to: String::new(),
            depart_city: depart.to_string(),
            arrive_city: arrive.to_string(),
            to_port_mi,
            from_port_mi: 90.0,
            fare_usd: 0.0,
            after_road_h: 0.0,
            to_port_h: 0.0,
            passage: FerryPassage::Booked(Sailing {
                from: String::new(),
                to: String::new(),
                check_in_by_h: 0.0,
                departs_h: 0.0,
                arrives_h: 0.0,
            }),
            final_stop: None,
            empty: false,
            to_port_cities: Vec::new(),
        });
        job
    }

    #[test]
    fn a_ferry_load_says_its_two_drives_apart() {
        let mut app = TestApp::new();
        app.ctx.profile = Some(Profile::named_in("Ferry Hours", "anchorage_ak_us"));
        let lines = hours_lines(
            &app.ctx,
            &ferry_load("anchorage_ak_us", "haines_ak_us", "bellingham_wa_us", 775.0),
        );
        assert!(
            !lines.iter().any(|l| l.starts_with("Trip hours:")),
            "{lines:?}"
        );
        assert!(
            lines[0].starts_with("To the ferry: about ")
                && lines[0].ends_with(" driving hours, with a 10-hour sleep."),
            "{lines:?}"
        );
        assert!(
            lines[1].starts_with("After the ferry: about ")
                && lines[1].ends_with(" driving hours."),
            "{lines:?}"
        );

        // From a shipper beside the terminal the drive to the port is under
        // a tenth of an hour, and has no line.
        app.ctx.profile = Some(Profile::named_in("Ferry Hours", "juneau_ak_us"));
        let lines = hours_lines(
            &app.ctx,
            &ferry_load("juneau_ak_us", "juneau_ak_us", "bellingham_wa_us", 0.0),
        );
        assert!(
            !lines.iter().any(|l| l.starts_with("To the ferry:")),
            "{lines:?}"
        );
        assert!(lines[0].starts_with("After the ferry: about "), "{lines:?}");
    }
}
