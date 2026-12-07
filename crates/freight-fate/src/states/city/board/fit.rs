//! What dispatch needs to know about each load to recommend or assign one
//! (`ff_core::models::dispatch_fit`): the board measures, ff-core judges.

use ff_core::models::business::is_owner_operator;
use ff_core::models::career_objectives::career_objective;
use ff_core::models::career_training::{
    company_training_stage, is_company_training_profile, training_guidance,
    training_recommendation_score, TrainingStage,
};
use ff_core::models::carrier_home::{is_load_back, truck_is_away};
use ff_core::models::dispatch_fit::{dispatch_goal, DispatchGoal, LoadFacts};
use ff_core::models::dispatch_policy::{dispatch_policy, SENIOR_LOAD_CHOICE_LEVEL};
use ff_core::models::freight_geography::{day_of_year_from_calendar_hours, regional_balance};
use ff_core::models::jobs::{
    lane_key, lane_recent_either_way, plan_hos, plan_hos_for_mode, route_drive_hours,
    team_required_hours, Job,
};
use ff_core::models::profile::Profile;
use ff_core::playtest_levers::forced_dispatch_destination;
use ff_core::sim::hos::limits;

use crate::app::GameContext;
use crate::states::city::{first_dispatch_done, profile};
use crate::states::city_pickup::{PICKUP_CHECK_IN_MIN, PICKUP_LOADING_MIN};

use super::{locked_reason, pickup_drive_hours, settlement_for};

/// What dispatch is planning this driver's board for.
pub(super) fn goal_for(p: &Profile) -> DispatchGoal {
    let owner = is_owner_operator(&p.business_status);
    let training = (!owner).then(|| company_training_stage(p));
    let revoked = p.career.level() >= SENIOR_LOAD_CHOICE_LEVEL && dispatch_policy(p).assigns_load;
    dispatch_goal(training, p.standing(), revoked, owner)
}

/// The training guidance's label for a recommended row, as the board has
/// always spoken it: the first-dispatch label until the first delivery,
/// then the career objective's.
pub(super) fn training_label(p: &Profile) -> Option<String> {
    if is_company_training_profile(p) {
        let guidance = training_guidance(p);
        if guidance.stage == TrainingStage::FirstDispatch && !first_dispatch_done(p) {
            return Some(guidance.recommendation_label);
        }
    }
    if first_dispatch_done(p) || is_company_training_profile(p) {
        return Some(career_objective(p).recommendation);
    }
    None
}

/// Whether the truck stands away from its carrier's roads
/// (`ff_core::models::carrier_home`). Never under its own authority.
pub(super) fn truck_away(ctx: &GameContext) -> bool {
    let p = profile(ctx);
    p.hiring_carrier()
        .is_some_and(|c| truck_is_away(ctx.world, c, &p.current_city))
}

/// The home terminal or city dispatch steers toward near the end of a week
/// ([`ff_core::models::home_base::home_time_target`]).
pub(super) fn home_target_city(world: &ff_core::data::world::World, p: &Profile) -> Option<String> {
    ff_core::models::home_base::home_time_target(
        world,
        &p.home_terminal_city,
        &p.home_city,
        p.hiring_carrier().is_some(),
    )
}

/// True when the driver is away from home and nearing home time (either low
/// cycle hours under Realistic HOS or >= 36 hours on duty away from home).
pub(super) fn is_home_time_due(
    world: &ff_core::data::world::World,
    p: &Profile,
    hos_mode: &str,
) -> bool {
    if limits(hos_mode).is_none() {
        return false;
    }
    let Some(home) = home_target_city(world, p) else {
        return false;
    };
    if world.resolve_city_key(&p.current_city) == home {
        return false;
    }
    if hos_mode == "realistic" {
        p.hos
            .cycle_remaining_min("realistic")
            .is_some_and(|rem| rem <= ff_core::sim::hos::CYCLE_SPEAK_MIN)
    } else {
        p.hos.cycle_used_min() >= 36.0 * 60.0
    }
}

/// Every load on the board, measured on the driver's current clock.
pub(super) fn load_facts(ctx: &GameContext, jobs: &[Job]) -> Vec<LoadFacts> {
    let p = profile(ctx);
    let world = ctx.world;
    let here = world.resolve_city_key(&p.current_city);
    let away_carrier = p
        .hiring_carrier()
        .filter(|c| truck_is_away(world, c, &here));
    let home_time_due = is_home_time_due(world, p, &ctx.settings.hos_mode);
    let home_city = home_target_city(world, p).and_then(|key| world.cities.get(&key));
    let goal_key = p
        .hos
        .destination_goal
        .working_toward_city()
        .map(|g| world.resolve_city_key(g))
        .filter(|g| g != &here && world.cities.contains_key(g));
    let here_city = world.cities.get(&here);
    let forced = forced_dispatch_destination();
    let forced = (!forced.is_empty()).then(|| world.resolve_city_key(&forced));
    let doy = day_of_year_from_calendar_hours(p.calendar_game_hours());
    jobs.iter()
        .map(|job| {
            let (trip_h, loaded_h) = trip_hours(ctx, job);
            let dest_city = world
                .cities
                .get(&world.resolve_city_key(job.receiver_city()));
            let dest_outbound = dest_city
                .and_then(|c| regional_balance(&c.region, doy, p.market.seed as u64, p.market.day))
                .map_or(1.0, |b| b.outbound);
            let (home_progress, ends_at_home) =
                match (home_time_due, home_city, here_city, dest_city) {
                    (true, Some(home), Some(here_c), Some(dest_c)) => {
                        let ends_home = dest_c.key == home.key;
                        let d_here = ff_core::data::world::air_miles(
                            here_c.lat, here_c.lon, home.lat, home.lon,
                        );
                        let d_dest = ff_core::data::world::air_miles(
                            dest_c.lat, dest_c.lon, home.lat, home.lon,
                        );
                        let progress = if ends_home {
                            1.0
                        } else if d_here > 1.0 {
                            ((d_here - d_dest) / d_here).clamp(-1.0, 1.0)
                        } else {
                            0.0
                        };
                        (progress, ends_home)
                    }
                    _ => (0.0, false),
                };
            let (ends_at_goal, goal_progress) = match (goal_key.as_deref(), job.bobtail) {
                (Some(goal), false) => ff_core::models::jobs::city_heading_progress(
                    world,
                    &here,
                    job.receiver_city(),
                    goal,
                ),
                _ => (false, 0.0),
            };
            LoadFacts {
                take_home: settlement_for(p, job, true).net_before_advance,
                trip_h,
                deadline_room_h: job.deadline_game_h - loaded_h,
                recent_lane: lane_recent_either_way(&p.recent_lanes, &lane_key(world, job)),
                locked: !locked_reason(p, job).is_empty(),
                training_score: training_recommendation_score(p, job),
                relay: !job.bobtail && world.resolve_city_key(&job.origin) != here,
                forced: forced
                    .as_ref()
                    .is_some_and(|key| &world.resolve_city_key(&job.destination) == key),
                load_back: away_carrier
                    .is_some_and(|c| is_load_back(world, c, &here, job.receiver_city())),
                dest_outbound,
                lane_rate_mult: job.lane_rate_mult,
                home_progress,
                home_time_due,
                ends_at_home,
                goal_progress,
                goal_active: goal_key.is_some(),
                ends_at_goal,
            }
        })
        .collect()
}

/// `(whole trip, loaded drive)` in hours from accepting this load.
///
/// The empty drive and the pickup's check-in and loading come first and
/// burn the shift; the loaded drive is planned on the clock that leaves the
/// shipper, with its breaks and 10-hour sleeps (a team load swaps drivers
/// instead). With hours of service off nothing forces a rest, so the drive
/// time alone counts.
fn trip_hours(ctx: &GameContext, job: &Job) -> (f64, f64) {
    let world = ctx.world;
    let route = world
        .supported_route(&job.origin, &job.destination, None)
        .ok()
        .flatten();
    let pickup_h = pickup_drive_hours(ctx, job);
    let work_min = if job.bobtail {
        0.0
    } else {
        PICKUP_CHECK_IN_MIN + PICKUP_LOADING_MIN
    };
    let wait_h = job.pickup_wait_h(profile(ctx).game_hours);
    // A load booked on a ferry is delivered when the booked sailing docks
    // and the road from the far port is driven: the wait for the sailing
    // and the crossing are hours of the trip, though no miles.
    if let Some(ferry) = job.ferry.as_ref().filter(|f| !f.crossed()) {
        if let Some(sailing) = ferry.sailing() {
            let leaves_h = profile(ctx).game_hours + wait_h.max(pickup_h) + work_min / 60.0;
            let after_route = (ferry.from_port_mi > 0.0)
                .then(|| {
                    world
                        .supported_route(&ferry.arrive_city, job.receiver_city(), None)
                        .ok()
                        .flatten()
                })
                .flatten();
            let after_h =
                plan_hos(ferry.from_port_mi, after_route.as_ref(), Some(world), None).total_h();
            let loaded_h = (sailing.arrives_h - leaves_h).max(0.0) + after_h;
            return (wait_h.max(pickup_h) + work_min / 60.0 + loaded_h, loaded_h);
        }
    }
    let loaded_h = if limits(&ctx.settings.hos_mode).is_none() {
        route_drive_hours(route.as_ref(), 0.0, Some(world))
    } else if job.team {
        team_required_hours(job.distance_mi, route.as_ref(), Some(world))
    } else {
        let p = profile(ctx);
        let reset_h = if p.hos.rules.is_canadian() { 8.0 } else { 10.0 };
        if (wait_h - pickup_h).max(0.0) >= reset_h {
            let mut fresh = p.hos.clone();
            fresh.sleep();
            fresh.duty_min = work_min;
            fresh.ca_on_duty_min = work_min;
            plan_hos_for_mode(
                job.distance_mi,
                route.as_ref(),
                Some(world),
                Some(&fresh),
                &ctx.settings.hos_mode,
            )
            .total_h()
        } else {
            let mut clock = p.hos.clone();
            clock.driving_min += pickup_h * 60.0;
            clock.duty_min += pickup_h * 60.0 + work_min;
            // The Canadian counts, which a load that stays in Canada plans from.
            clock.ca_driving_min += pickup_h * 60.0;
            clock.ca_on_duty_min += pickup_h * 60.0 + work_min;
            // Check-in and loading are more than 30 minutes off the wheel,
            // which is the break the clock asks for.
            clock.since_break_min = if work_min >= 30.0 {
                0.0
            } else {
                clock.since_break_min + pickup_h * 60.0
            };
            plan_hos_for_mode(
                job.distance_mi,
                route.as_ref(),
                Some(world),
                Some(&clock),
                &ctx.settings.hos_mode,
            )
            .total_h()
        }
    };
    (wait_h.max(pickup_h) + work_min / 60.0 + loaded_h, loaded_h)
}
