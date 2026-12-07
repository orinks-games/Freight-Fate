//! Which load dispatch recommends, and the order it assigns them in.
//!
//! A carrier's planner values a load by what the truck earns for the time
//! it takes, not by its length. Dispatch scores each unlocked load by what
//! the driver takes home per hour of the whole trip on their current clock:
//! the empty drive to the shipper, check-in and loading, the drive, its
//! breaks and its sleeps. A long load that needs a 10-hour sleep has to pay
//! for those hours; a load that fits the hours left today scores well.
//!
//! The driver's situation picks the goal ([`DispatchGoal`]): a new hire in
//! training keeps the training score, a driver whose standing slipped is
//! steered to the load with the most room on its deadline, and everyone
//! else to the best take-home for the hours.
//!
//! A truck away from its carrier's roads (`carrier_home`) is steered back:
//! a load back goes ahead in the assignment order and is the recommended
//! row whenever the board holds one, under every goal.
//!
//! Headless: the game measures each load into a [`LoadFacts`] (routes,
//! settlement, clock) and this module only compares numbers. Design:
//! `docs/dispatch-realism-design.md`, section "Posted order and a
//! recommendation with a reason (2026-11-21)".

use std::collections::HashSet;

use crate::models::career_training::TrainingStage;

#[cfg(test)]
mod tests;

/// How far the best score must lead the second for dispatch to recommend
/// anything, as a share of the second. A design choice, not a measurement:
/// a recommendation should mean one load stands out, and inside 5 percent
/// two loads are the same load to a planner, so the board says nothing and
/// the cursor opens on the first row.
pub const CLEAR_LEAD: f64 = 0.05;

/// Service score below which dispatch plans for standing instead of pay.
/// The same line the career objective uses for "Build dispatcher trust"
/// (`career_objectives::company_driver_objective`).
pub const REPAIR_STANDING_BELOW: f64 = 70.0;

/// The shortest trip a score divides by, in hours: a load from this yard to
/// the next town is still at least a quarter hour of work, and a zero here
/// would make any pay infinite.
const MIN_TRIP_H: f64 = 0.25;

/// How much a load moving directly toward home improves its planner score in
/// the last days before home time.
pub const HOME_TIME_HEADING_BONUS: f64 = 0.25;

/// Minimum progress fraction toward home (`closer_mi / dist_to_home`) to call
/// out a recommendation as heading toward home.
pub const HOME_TIME_NOTE_MIN_PROGRESS: f64 = 0.35;

/// How much a load moving toward an active personal destination goal improves
/// its planner score.
pub const DESTINATION_GOAL_HEADING_BONUS: f64 = 0.40;

/// Minimum progress fraction toward a requested destination (`closer_mi / dist_to_goal`)
/// before dispatch calls out a recommendation as working toward that city.
pub const DESTINATION_GOAL_NOTE_MIN_PROGRESS: f64 = 0.15;

/// One load on the board, measured by the game for dispatch to compare.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadFacts {
    /// What the driver keeps: the company wage, or an owner-operator's net
    /// before any advance (the board's "about N to you" figure).
    pub take_home: f64,
    /// Hours from accepting to delivering, on the driver's current clock:
    /// the empty drive, check-in and loading, then the drive with its breaks
    /// and sleeps (a team load swaps drivers instead of sleeping).
    pub trip_h: f64,
    /// Hours to spare on the delivery window once the loaded drive is
    /// planned on the clock the driver will have at the shipper.
    pub deadline_room_h: f64,
    /// The lane, in either direction, is one the driver just ran.
    pub recent_lane: bool,
    /// The driver lacks a credential, level or trailer for it.
    pub locked: bool,
    /// [`crate::models::career_training::training_recommendation_score`]:
    /// lower fits a trainee better. Read only by [`DispatchGoal::Training`].
    pub training_score: f64,
    /// Dispatch relayed it from a nearby city because the board here was
    /// thin: the assignment whenever dispatch assigns.
    pub relay: bool,
    /// Its destination is the playtest lever's forced one.
    pub forced: bool,
    /// The truck is away from its carrier's roads and this load ends on
    /// them ([`crate::models::carrier_home::is_load_back`]). Always false
    /// when the truck is not away.
    pub load_back: bool,
    /// Outbound reload balance of the destination region (`1.0` when neutral/untracked).
    pub dest_outbound: f64,
    /// Regional directional lane rate multiplier (`1.0` when neutral/untracked).
    pub lane_rate_mult: f64,
    /// How much closer to home this load leaves the truck, in `[-1.0, 1.0]`,
    /// when [`Self::home_time_due`] is true (`0.0` otherwise). `1.0` means
    /// ending at home.
    pub home_progress: f64,
    /// The driver is away from home and in the last days before home time.
    pub home_time_due: bool,
    /// The load delivers right into the driver's home city or terminal.
    pub ends_at_home: bool,
    /// How much closer to an active destination request this load leaves the truck,
    /// in `[0.0, 1.0]`, when [`Self::goal_active`] is true (`1.0` at destination).
    pub goal_progress: f64,
    /// The driver has an active personal destination request (`"Work me toward a city"`).
    pub goal_active: bool,
    /// The load delivers directly to the requested destination city.
    pub ends_at_goal: bool,
}

impl Default for LoadFacts {
    fn default() -> Self {
        Self {
            take_home: 0.0,
            trip_h: 0.0,
            deadline_room_h: 0.0,
            recent_lane: false,
            locked: false,
            training_score: 0.0,
            relay: false,
            forced: false,
            load_back: false,
            dest_outbound: 1.0,
            lane_rate_mult: 1.0,
            home_progress: 0.0,
            home_time_due: false,
            ends_at_home: false,
            goal_progress: 0.0,
            goal_active: false,
            ends_at_goal: false,
        }
    }
}

/// What dispatch is planning for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispatchGoal {
    /// A company new hire: short runs, easy deadlines, plain freight.
    Training(TrainingStage),
    /// Service slipped or load choice was revoked: the load most likely to
    /// arrive on time.
    RepairStanding,
    /// Best take-home for the hours. `after_costs` for owner-operators and
    /// own authority, whose take-home is a net.
    Earn { after_costs: bool },
}

/// Why a row is marked. Each spoken reason is said only when it is true of
/// that load.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FitReason {
    /// The training guidance's own label, as before.
    Training,
    BestPayForHours,
    BestNetForHours,
    MostDeadlineRoom,
    /// The truck is away from its carrier's roads and this load takes it
    /// back: the best-scoring load back on the board.
    LoadBack,
    /// Approaching home time: this load works the truck toward its home terminal.
    TowardHome,
    /// Personal destination request: this load moves toward or reaches the requested city.
    TowardDestination,
    /// The lane rule moved the pick off the board's top score, so no
    /// superlative is true of it.
    Plain,
}

impl FitReason {
    /// The name the agent server's `status` reports.
    pub fn key(self) -> &'static str {
        match self {
            FitReason::Training => "training",
            FitReason::BestPayForHours => "best_pay_for_hours",
            FitReason::BestNetForHours => "best_net_for_hours",
            FitReason::MostDeadlineRoom => "most_deadline_room",
            FitReason::LoadBack => "load_back",
            FitReason::TowardHome => "toward_home",
            FitReason::TowardDestination => "toward_destination",
            FitReason::Plain => "plain",
        }
    }
}

/// The load dispatch recommends, by board index, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recommendation {
    pub index: usize,
    pub reason: FitReason,
}

/// The goal for a driver: training first, then standing, then pay.
pub fn dispatch_goal(
    training: Option<TrainingStage>,
    service: f64,
    load_choice_revoked: bool,
    owner_operator: bool,
) -> DispatchGoal {
    if let Some(stage) = training.filter(|s| *s != TrainingStage::NormalGuidance) {
        if !owner_operator {
            return DispatchGoal::Training(stage);
        }
    }
    if service < REPAIR_STANDING_BELOW || load_choice_revoked {
        return DispatchGoal::RepairStanding;
    }
    DispatchGoal::Earn {
        after_costs: owner_operator,
    }
}

/// Score a dispatch offer under `goal`; larger fits better.
pub fn score_dispatch_offer(facts: &LoadFacts, goal: DispatchGoal) -> f64 {
    fit_score(facts, goal)
}

/// The load's score under `goal`; larger fits better.
pub fn fit_score(facts: &LoadFacts, goal: DispatchGoal) -> f64 {
    let hours = facts.trip_h.max(MIN_TRIP_H);
    match goal {
        DispatchGoal::Training(_) => -facts.training_score,
        DispatchGoal::RepairStanding => facts.deadline_room_h / hours,
        DispatchGoal::Earn { .. } => {
            let base = facts.take_home / hours;
            let reload_mult = (0.85 + 0.15 * facts.dest_outbound.clamp(0.5, 1.4))
                * (0.95 + 0.05 * facts.lane_rate_mult.clamp(0.85, 1.20));
            let home_mult = if facts.home_time_due && facts.home_progress > 0.0 {
                1.0 + HOME_TIME_HEADING_BONUS * facts.home_progress.min(1.0)
            } else {
                1.0
            };
            let goal_mult = if facts.goal_active && facts.goal_progress > 0.0 {
                1.0 + DESTINATION_GOAL_HEADING_BONUS * facts.goal_progress.min(1.0)
            } else {
                1.0
            };
            base * reload_mult * home_mult * goal_mult
        }
    }
}

/// Unlocked loads, best score first; ties keep board order.
fn ranked(facts: &[LoadFacts], goal: DispatchGoal) -> Vec<(f64, usize)> {
    let mut scored: Vec<(f64, usize)> = facts
        .iter()
        .enumerate()
        .filter(|(_, f)| !f.locked)
        .map(|(i, f)| (fit_score(f, goal), i))
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    scored
}

/// The load dispatch recommends, or `None` when nothing stands out.
///
/// The best score among unlocked loads on lanes the driver has not just
/// run, either way; every unlocked load when every lane is recent. Outside
/// training, a board with one unlocked load, or a best that leads the
/// runner-up by less than [`CLEAR_LEAD`], recommends nothing.
///
/// A truck away from its carrier's roads is steered back first: when some
/// unlocked loads are loads back and some are not, the recommendation is
/// the best-scoring load back, lane or lead aside, with
/// [`FitReason::LoadBack`]. A lone unlocked load is still no pick, and when
/// every unlocked load is a load back there is nothing to steer.
pub fn recommend(facts: &[LoadFacts], goal: DispatchGoal) -> Option<Recommendation> {
    let all = ranked(facts, goal);
    let backs = all.iter().filter(|(_, i)| facts[*i].load_back).count();
    if all.len() >= 2 && backs > 0 && backs < all.len() {
        let &(_, index) = all.iter().find(|(_, i)| facts[*i].load_back)?;
        return Some(Recommendation {
            index,
            reason: FitReason::LoadBack,
        });
    }
    let home_exempt = |f: &LoadFacts| f.home_time_due && f.ends_at_home;
    let goal_exempt = |f: &LoadFacts| {
        f.goal_active && (f.ends_at_goal || f.goal_progress >= DESTINATION_GOAL_NOTE_MIN_PROGRESS)
    };
    let fresh: Vec<(f64, usize)> = all
        .iter()
        .copied()
        .filter(|(_, i)| {
            !facts[*i].recent_lane || home_exempt(&facts[*i]) || goal_exempt(&facts[*i])
        })
        .collect();
    let pool = if fresh.is_empty() { &all } else { &fresh };
    let &(best, index) = pool.first()?;
    if !matches!(goal, DispatchGoal::Training(_)) {
        // One load to take is not a pick dispatch made.
        if all.len() < 2 {
            return None;
        }
        if let Some(&(second, _)) = pool.get(1) {
            if best - second < CLEAR_LEAD * second.abs() {
                return None;
            }
        }
    }
    let toward_destination = matches!(goal, DispatchGoal::Earn { .. })
        && facts[index].goal_active
        && (facts[index].ends_at_goal
            || facts[index].goal_progress >= DESTINATION_GOAL_NOTE_MIN_PROGRESS);
    let toward_home = matches!(goal, DispatchGoal::Earn { .. })
        && facts[index].home_time_due
        && (facts[index].ends_at_home || facts[index].home_progress >= HOME_TIME_NOTE_MIN_PROGRESS);
    let reason = match goal {
        DispatchGoal::Training(_) => FitReason::Training,
        _ if toward_destination => FitReason::TowardDestination,
        _ if toward_home => FitReason::TowardHome,
        _ if all.first().map(|c| c.1) != Some(index) => FitReason::Plain,
        DispatchGoal::RepairStanding => FitReason::MostDeadlineRoom,
        DispatchGoal::Earn { after_costs: false } => FitReason::BestPayForHours,
        DispatchGoal::Earn { after_costs: true } => FitReason::BestNetForHours,
    };
    Some(Recommendation { index, reason })
}

/// Unlocked loads in the order dispatch assigns them, best first.
///
/// Score order, then stable partitions, each moving its loads ahead of the
/// rest without reordering either side: loads not yet declined before
/// declined ones (a refused load comes back only after the fresh ones run
/// out), loads back before the rest (fresh loads only, and a load back is
/// never held behind for its lane: the straight return is the way home),
/// lanes not just run before recent ones, then to the front the relayed
/// load, the held load unless declined, and the
/// playtest lever's forced destination, in that order so the last wins.
pub fn assignment_order(
    facts: &[LoadFacts],
    goal: DispatchGoal,
    declined: &HashSet<usize>,
    held: Option<usize>,
) -> Vec<usize> {
    let ordered: Vec<usize> = ranked(facts, goal).into_iter().map(|c| c.1).collect();
    let (fresh, reoffered): (Vec<usize>, Vec<usize>) =
        ordered.iter().partition(|i| !declined.contains(i));
    let (mut queue, rest): (Vec<usize>, Vec<usize>) =
        fresh.iter().partition(|i| facts[**i].load_back);
    let (not_recent, recent): (Vec<usize>, Vec<usize>) = rest.iter().partition(|i| {
        let f = &facts[**i];
        !f.recent_lane
            || (f.home_time_due && f.ends_at_home)
            || (f.goal_active
                && (f.ends_at_goal || f.goal_progress >= DESTINATION_GOAL_NOTE_MIN_PROGRESS))
    });
    queue.extend(not_recent);
    queue.extend(recent);
    queue.extend(reoffered);
    let to_front = |queue: &mut Vec<usize>, pos: Option<usize>| {
        if let Some(pos) = pos {
            let index = queue.remove(pos);
            queue.insert(0, index);
        }
    };
    let relay = queue.iter().position(|&i| facts[i].relay);
    to_front(&mut queue, relay);
    if let Some(held) = held.filter(|h| !declined.contains(h)) {
        let pos = queue.iter().position(|&i| i == held);
        to_front(&mut queue, pos);
    }
    let forced = queue.iter().position(|&i| facts[i].forced);
    to_front(&mut queue, forced);
    queue
}
