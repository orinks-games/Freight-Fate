//! A slept-through shift, simulated (owner design, 2026-10-18): the player
//! should not wait while the co-driver drives, so the shift passes as time
//! instead of being played.
//!
//! The open road runs on the cruise model (the posted limit, the highway
//! fuel burn, the co-driver's logbook). The stops the shift needs are worked
//! out where they fall: fuel and the 30-minute break cost their minutes and
//! money without the truck leaving the road, and the shift's end parks the
//! truck at the stop with its menu open for the player. The origin's streets
//! pass the same way, and so does the run to the receiver's gate when
//! nothing on the way is driven live (`sleep_gate`). The jump is paced at
//! the speed the co-driver holds, so it runs in snow and on ice too, for at
//! most an hour at a time while the weather is bad. What is still driven,
//! sped up with the sound down, is the merge onto the highway, a scale that
//! wants the truck in, a customs booth, a line where the hours rules change,
//! a chain law area with something to judge, and chains.

use ff_core::models::co_driver;
use ff_core::sim::hos::HosClock;
use ff_core::sim::team_shift::TeamShiftEvent;
use ff_core::sim::trip_models::RoadStop;

use crate::app::{GameContext, TRANSCRIPT_TARGET};
use crate::states::driving::DrivingState;
use crate::states::driving_border::BOOTH_ASSIST_LOOKAHEAD_MI;
use crate::states::driving_core::*;

use super::overlay::TOP_UP_FRACTION;
use super::pilot::{StopPurpose, FUEL_STOP_FRACTION};
use super::TeamMode;

/// The walk's step along the route.
const STEP_MI: f64 = 0.25;
/// A jump shorter than this is left to the live drive.
const MIN_JUMP_MI: f64 = 2.0;
/// Where a jump ends ahead of the receiver's exit, beyond the exit window
/// it is signalled in.
const STOP_LEAD_MI: f64 = 1.0;
/// Where a jump ends ahead of the receiver, beyond the gate's warning.
const GATE_LEAD_MI: f64 = 3.0;
/// The share of the posted limit the cruise holds over a long stretch.
const CRUISE_SHARE: f64 = 0.96;
/// The slowest the cruise model drives a stretch.
const FLOOR_MPH: f64 = 25.0;
/// The pace of the origin's and the receiver's streets, lights and corners
/// included.
pub(super) const STREET_MPH: f64 = 18.0;
/// Jumps and stops in one go, at most: a guard, far above any real shift,
/// with its hour-long jumps in bad weather.
const MAX_JUMPS: usize = 400;
/// The longest jump while the weather takes grip or sight. The jump is paced
/// by the weather at its start, so it ends after this and the next one reads
/// the weather again.
const ADVERSE_JUMP_MAX_MIN: f64 = 60.0;
/// How near a chain law area's edge the truck must be for the area to be
/// judged from where it is: a jump that ended at the edge, give or take
/// the walk's rounding.
const EDGE_SLACK_MI: f64 = 0.05;
/// The most a jump may start under the pace it walks at.
const READY_UNDER_PACE_MPH: f64 = 5.0;
/// The speed a jump may start from in clear weather.
const READY_MPH: f64 = 40.0;

/// What a jump covered.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Jump {
    pub miles: f64,
    pub minutes: f64,
}

/// How far a jump may go: to `mile` on the highway, or past the receiver's
/// exit to the gate when `gate_exit` is set.
#[derive(Debug, Clone)]
pub struct JumpLimit {
    pub mile: f64,
    /// The receiver's exit, when nothing between the truck and it is
    /// driven live.
    pub gate_exit: Option<RoadStop>,
}

/// A slept-through stretch ends before the tank goes under this share.
const SLEEP_FUEL_RESERVE_FRACTION: f64 = 0.05;

impl DrivingState {
    /// The player is asleep and the co-driver has the wheel, with nothing
    /// handed back yet.
    pub(super) fn sleeping_through(&self, ctx: &GameContext) -> bool {
        ctx.co_driver_fast_forward
            && self
                .team
                .as_ref()
                .and_then(|team| team.wheel.as_ref())
                .is_some_and(|wheel| wheel.mode == TeamMode::SleepThrough && wheel.summon.is_none())
    }

    /// Whether the truck is on the open road at speed with nothing the
    /// co-driver is in the middle of: the only place a jump may start.
    fn sleep_jump_ready(&mut self, ctx: &GameContext) -> bool {
        self.sleeping_through(ctx)
            && self.phase == DRIVE_PHASE_DELIVERY
            && !self.trip.finished
            && !self.trip.on_ramp
            && self.ramp_mi.is_none()
            && self.ramp_stop.is_none()
            && self.departure_ramp_mi.is_none()
            && !self.exit_signal_on
            && self.pull_over.is_none()
            && self.hazard_deadline.is_none()
            && !self.chain_checkpoint_hold
            // Chains on, or a chain stop coming: driven live, so the
            // bare-road cue and the stop happen on the road.
            && !self.trip.truck.chains_on
            && self.chain_stop.is_none()
            && !self.departure_chain
            && !self.trip.truck.parking_brake
            && self.decel_lane_brake <= 0.0
            && self.trip.truck.speed_mph() >= self.sleep_ready_mph()
            && (self.keeper_mph.is_some() || self.cruise_mph.is_some())
    }

    /// The pace the jump walks a stretch at: a share of the speed the
    /// co-driver holds, with a floor that never goes over what the weather
    /// allows.
    fn sleep_pace_mph(&mut self, mile: f64) -> f64 {
        let hold = self.co_driver_hold_mph(mile);
        let floor = if self.trip.weather.effects().is_adverse() {
            FLOOR_MPH.min(hold)
        } else {
            FLOOR_MPH
        };
        (hold * CRUISE_SHARE).max(floor)
    }

    /// The speed a jump may start from: near the pace it walks at.
    fn sleep_ready_mph(&mut self) -> f64 {
        READY_MPH.min(self.sleep_pace_mph(self.trip.position_mi) - READY_UNDER_PACE_MPH)
    }

    /// Whether a chain law area has nothing to judge, so a jump may pass
    /// it: no law in force, and the carry rule has nothing to cite (off a
    /// Colorado carry corridor in season, or chains aboard). Montana's carry
    /// line is a warning with no fine, so it does not hold a jump.
    fn chain_area_passes(&self, ctx: &GameContext, start: f64, end: f64) -> bool {
        if self.trip.chain_law_level() > 0 {
            return false;
        }
        if self.usable_chains_aboard(ctx) {
            return true;
        }
        let mut mile = start;
        while mile <= end {
            if self.trip.on_co_chain_carry_corridor(mile) {
                return false;
            }
            mile += 1.0;
        }
        !self.trip.on_co_chain_carry_corridor(end)
    }

    /// How far the shift may pass: short of the receiver's exit, of a
    /// chain law area with something to judge, of the next customs booth
    /// and of any line where the hours rules change. When none of those is
    /// before the receiver's exit, the limit carries it, for a run to the
    /// gate. None when nothing allows a jump.
    pub fn sleep_jump_limit(&mut self, ctx: &mut GameContext) -> Option<JumpLimit> {
        // Off the highway for the receiver: the streets are driven live.
        if self.destination_exit_taken {
            return None;
        }
        let here = self.trip.position_mi;
        let window = self.exit_window_mi();
        let mut limit = self.trip.total_miles() - self.gate_warning_window_mi() - GATE_LEAD_MI;
        // No receiver's exit ahead means the truck is at it, or past it
        // and looping back: driven live.
        let exit = self.destination_exit_stop(ctx)?;
        limit = limit.min(exit.at_mi - window - STOP_LEAD_MI);
        // Something before the receiver's exit that is driven live.
        let mut held = false;
        // An open scale that wants the truck in is driven live, so the
        // co-driver checks in there as they would awake; one the
        // transponder clears is passed in the jump.
        if !self.enforcement_bypassed(ctx) {
            if let Some((scale, _)) = self.check_in_scale_ahead(ctx, exit.at_mi - here) {
                limit = limit.min(scale.at_mi - window - STOP_LEAD_MI);
                held = true;
            }
        }
        // A customs booth is stopped at live (owner ruling, 2026-11-28 13:00
        // UTC: the co-driver clears it alone): the jump ends short of where
        // the booth's stop starts braking. Cleared, the booth is no longer
        // ahead, and the next jump is free to start.
        if let Some(booth) = self.customs_booth_ahead() {
            limit = limit.min(booth.at_mi - BOOTH_ASSIST_LOOKAHEAD_MI - STOP_LEAD_MI);
            held |= booth.at_mi < exit.at_mi;
        }
        // A river ferry is boarded live: the jump ends short of the
        // landing's notice, and the next jump starts from the far bank.
        if let Some(landing) = self.trip.ferry_landing_ahead(here) {
            limit = limit.min(landing - ff_core::sim::trip::LANDING_NOTICE_MI - STOP_LEAD_MI);
            held |= landing < exit.at_mi;
        }
        // Never across a line where the hours rules change, booth or none
        // (60 north has none): the time jumped is counted under one rule
        // set, and the line is crossed live. The line into a booth's
        // country always changes them, so a booth past its line (Beaver
        // Creek, about 18 miles in) is reached by a jump that starts after
        // the line.
        if let Some(line) = self.rules_lines_ahead(ctx).first() {
            limit = limit.min(line.at_mi - STOP_LEAD_MI);
            held |= line.at_mi < exit.at_mi;
        }
        // A chain law area is the checkpoint's to judge, live, unless it
        // has nothing to judge. It is judged on the weather at its edge, not
        // the weather here: a jump ends at the edge, which places the
        // weather there, and the next jump judges the area from it.
        for &(start, end) in &self.trip.chain_law_areas {
            if end < here || start >= exit.at_mi {
                continue;
            }
            let edge = start - window;
            if edge > here + EDGE_SLACK_MI {
                limit = limit.min(edge);
                held = true;
                break;
            }
            if self.chain_area_passes(ctx, start, end) {
                continue;
            }
            limit = limit.min(start.max(here) - window);
            held = true;
            break;
        }
        let gate_exit = (!held).then_some(exit);
        (limit - here >= MIN_JUMP_MI || gate_exit.is_some()).then_some(JumpLimit {
            mile: limit,
            gate_exit,
        })
    }

    /// What the co-driver needs to stop for now, the way they plan it.
    fn sleep_need(&self, ctx: &GameContext) -> Option<StopPurpose> {
        let mode = &ctx.settings.hos_mode;
        if co_driver::shift_over(hos_of(ctx), mode) || self.player_rest_complete(ctx) {
            Some(StopPurpose::ShiftEnd)
        } else if co_driver::break_wanted(hos_of(ctx), mode) {
            Some(StopPurpose::Break)
        } else if self.trip.truck.fuel_fraction() < FUEL_STOP_FRACTION {
            Some(StopPurpose::Fuel)
        } else {
            None
        }
    }

    /// Walk the cruise model from the truck to `limit`. With `stop_at_need`,
    /// the walk ends where a fuel stop, the break or the shift's end first
    /// becomes due; a need already due at the start does not stop it. In bad
    /// weather it ends after [`ADVERSE_JUMP_MAX_MIN`]. Changes nothing.
    fn sleep_jump_walk(&mut self, ctx: &GameContext, limit: f64, stop_at_need: bool) -> Jump {
        self.sleep_walk(ctx, limit, None, stop_at_need).0
    }

    /// [`Self::sleep_jump_walk`], then `tail` past the highway's end at its
    /// own pace: the receiver's exit, ramp and streets. Returns the
    /// highway's part, the tail's part, and whether the whole walk was made
    /// with nothing coming due on the way.
    pub(super) fn sleep_walk(
        &mut self,
        ctx: &GameContext,
        limit: f64,
        tail: Option<Jump>,
        stop_at_need: bool,
    ) -> (Jump, Jump, bool) {
        let mode = ctx.settings.hos_mode.clone();
        let mut hos: HosClock = hos_of(ctx).clone();
        let truck = &self.trip.truck;
        let gal_per_mi = truck.cruise_gal_per_mile();
        let tank = truck.specs.fuel_tank_gal.max(1.0);
        let mut fuel = truck.fuel_gal;
        let fuel_due_at_start = fuel / tank < FUEL_STOP_FRACTION;
        let break_due_at_start = co_driver::break_wanted(&hos, &mode);
        let shift_due_at_start =
            co_driver::shift_over(&hos, &mode) || self.player_rest_complete(ctx);
        // The player's rest comes in this many minutes into the walk.
        let rest_in_min = self
            .player_rest_left_min(ctx)
            .filter(|_| !shift_due_at_start);
        // The last lot the hours reach, when the player's rest would not be
        // in before the co-driver's hours run out.
        let rest_left = self.player_rest_left_min(ctx);
        let last_lot_due_at_start = self.co_driver_last_lot(ctx).is_some();
        let max_minutes = if self.trip.weather.effects().is_adverse() {
            ADVERSE_JUMP_MAX_MIN
        } else {
            f64::INFINITY
        };
        let start = self.trip.position_mi;
        let mut mile = start;
        let mut minutes = 0.0;
        let mut tail_walked = Jump::default();
        let mut whole = true;
        loop {
            let on_highway = mile < limit;
            let tail_left = tail.map_or(0.0, |tail| tail.miles - tail_walked.miles);
            if !on_highway && tail_left <= 1e-9 {
                break;
            }
            // Whatever the walk was for, it never carries the truck onto
            // its last few gallons: the rest is driven live, where a fuel
            // stop is planned or the player is woken for it. Judged before
            // the step, so a tank already in the reserve jumps nowhere.
            if fuel / tank < SLEEP_FUEL_RESERVE_FRACTION || (on_highway && minutes >= max_minutes) {
                whole = false;
                break;
            }
            let (step, step_min) = if on_highway {
                let step = STEP_MI.min(limit - mile);
                (step, step / self.sleep_pace_mph(mile) * 60.0)
            } else {
                let tail = tail.unwrap_or_default();
                let step = STEP_MI.min(tail_left);
                (step, step / tail.miles.max(1e-9) * tail.minutes)
            };
            hos.drive(step_min);
            fuel -= step * gal_per_mi;
            if on_highway {
                mile += step;
            } else {
                tail_walked.miles += step;
                tail_walked.minutes += step_min;
            }
            minutes += step_min;
            let due = (!fuel_due_at_start && fuel / tank < FUEL_STOP_FRACTION)
                || (!break_due_at_start && co_driver::break_wanted(&hos, &mode))
                || (!shift_due_at_start && co_driver::shift_over(&hos, &mode))
                || rest_in_min.is_some_and(|rest| minutes >= rest)
                || (!last_lot_due_at_start
                    && self
                        .hours_end_lot(ctx, &hos, rest_left.map(|rest| rest - minutes), mile)
                        .is_some());
            if due {
                whole = false;
                if stop_at_need {
                    break;
                }
            }
        }
        let highway = Jump {
            miles: mile - start,
            minutes: minutes - tail_walked.minutes,
        };
        (highway, tail_walked, whole)
    }

    /// The clocks and the truck over a stretch the co-driver drove while
    /// the player slept. The weather's clock is moved by
    /// [`Self::sleep_pass_weather`], once the truck is at its new place.
    pub(super) fn sleep_drive_clocks(&mut self, ctx: &mut GameContext, jump: Jump) {
        let start_hour = self.absolute_game_hour(ctx, None);
        self.trip.game_minutes += jump.minutes;
        hos_mut_of(ctx).drive(jump.minutes);
        record_duty_interval(
            self,
            ctx,
            start_hour,
            start_hour + jump.minutes / 60.0,
            "driving",
            "",
            None,
        );
        self.trip.last_moved_mi = jump.miles;
        self.update_team_hours(ctx, jump.minutes);
        self.trip.last_moved_mi = 0.0;
        self.trip.truck.odometer_mi += jump.miles;
        self.trip.truck.burn_cruise_fuel_over_miles(jump.miles);
    }

    /// The weather over a jump's `minutes`, read where the truck now is.
    pub(super) fn sleep_pass_weather(&mut self, minutes: f64) {
        self.trip.place_weather();
        self.trip.weather.update(minutes);
        self.trip.refresh_chain_control();
    }

    /// Move the truck along the highway by `jump`.
    fn sleep_apply_jump(&mut self, ctx: &mut GameContext, jump: Jump) {
        log::info!(
            target: TRANSCRIPT_TARGET,
            "[co-driver] drives {:.1} miles in {:.0} minutes while you sleep",
            jump.miles,
            jump.minutes
        );
        let to = self.trip.position_mi + jump.miles;
        self.sleep_drive_clocks(ctx, jump);
        // The road: tolls passed are charged, everything else behind the
        // truck is history, and the traffic is the traffic here.
        self.trip.position_mi = to;
        self.sleep_pass_weather(jump.minutes);
        // The posts passed are behind the truck, not just crossed: no pass
        // cue, and no stretch over the limit read out of the jump.
        self.settle_enforcement_at(to);
        self.trip.check_tolls();
        let minutes = self.trip.game_minutes;
        self.trip.restore(to, minutes);
        self.trip.set_npc_vehicles(Vec::new());
    }

    /// The origin's streets, passed at once: the truck comes out at the
    /// on-ramp and merges live.
    fn sleep_past_departure_streets(&mut self, ctx: &mut GameContext) -> bool {
        let started = self.trip.truck.speed_mph() >= 1.0 && !self.trip.truck.parking_brake;
        if !self.departure_chain || !started || !self.sleeping_through(ctx) {
            return false;
        }
        let miles = (self.trip.total_miles() - self.trip.position_mi).max(0.0);
        let jump = Jump {
            miles,
            minutes: miles / STREET_MPH * 60.0,
        };
        log::info!(
            target: TRANSCRIPT_TARGET,
            "[co-driver] drives the {:.1} miles of streets to the highway while you sleep",
            miles
        );
        self.sleep_drive_clocks(ctx, jump);
        self.trip.position_mi = self.trip.total_miles();
        self.sleep_pass_weather(jump.minutes);
        self.finish_departure_chain(ctx);
        true
    }

    /// The co-driver's plan is served or overtaken: none of it is left to
    /// steer the live drive.
    pub(super) fn sleep_clear_plan(&mut self) {
        if let Some(wheel) = self.team.as_mut().and_then(|team| team.wheel.as_mut()) {
            wheel.pilot.making_for = None;
        }
        self.trip.planned_stop_key = None;
        if self.selected_stop_key.is_some() {
            self.clear_selected_stop_intent();
        }
    }

    /// The shift ends at `stop`: the truck is parked there with the stop's
    /// menu open, and the co-driver hands back from it.
    /// `last_lot`: the last lot the co-driver's hours reach, with the
    /// player's rest still to come.
    fn sleep_park_for_shift_end(&mut self, ctx: &mut GameContext, stop: &RoadStop, last_lot: bool) {
        self.team_shift_event(if last_lot {
            TeamShiftEvent::LastLotInReach
        } else {
            TeamShiftEvent::RestIn
        });
        self.trip.position_mi = stop.at_mi;
        self.settle_enforcement_at(stop.at_mi);
        self.sleep_stop_truck();
        log::info!(
            target: TRANSCRIPT_TARGET,
            "[co-driver] parks at {} for the end of the shift",
            stop.spoken_name()
        );
        self.open_poi_stop(ctx, stop, false, None);
    }

    /// The truck stopped where a jump left it, in its lane, with no exit or
    /// lane change under way.
    pub(super) fn sleep_stop_truck(&mut self) {
        self.lane.recentre(0);
        self.lane_change_target = None;
        self.reset_exit_lane_state();
        self.exit_signal_on = false;
        self.exit_stop = None;
        self.trip.truck.velocity_mps = 0.0;
    }

    /// Whether the lot at `stop` is full when the truck gets there.
    pub(crate) fn lot_full_now(&self, stop: &RoadStop) -> bool {
        self.lot_at(stop).is_full()
    }

    /// The stop the co-driver makes for, short of `limit`. The shift's end,
    /// once the player's rest is in, is wherever their hours reach, less the
    /// lead they keep in hand: the first lot with room, or the last stop in
    /// reach when every lot is full. Short of hours, nothing is in reach and
    /// the live drive stops on the shoulder.
    fn sleep_stop_for(
        &self,
        ctx: &GameContext,
        purpose: StopPurpose,
        limit: f64,
    ) -> Option<RoadStop> {
        let here = self.trip.position_mi;
        let reach = self.co_driver_reach_mi(ctx, purpose);
        let stops: Vec<&RoadStop> = self
            .co_driver_stops(purpose, here)
            .into_iter()
            .filter(|stop| stop.at_mi <= limit && stop.at_mi <= here + reach)
            .collect();
        if purpose != StopPurpose::ShiftEnd {
            return stops.first().map(|stop| (*stop).clone());
        }
        stops
            .iter()
            .find(|stop| !self.lot_full_now(stop))
            .or(stops.last())
            .map(|stop| (*stop).clone())
    }

    /// Pass the shift as time while the player sleeps, up to the next
    /// thing that is still driven: the merge, the receiver's exit, a
    /// chain law area with something to judge, or the shift's end parked at
    /// a stop. With nothing driven before the receiver, the run ends at
    /// the gate. Returns the road covered, if any.
    pub fn sleep_ahead(&mut self, ctx: &mut GameContext) -> Option<Jump> {
        let mut total = Jump::default();
        if self.sleep_past_departure_streets(ctx) {
            return None; // the merge comes first
        }
        for _ in 0..MAX_JUMPS {
            if !self.sleep_jump_ready(ctx) {
                break;
            }
            let Some(JumpLimit {
                mile: limit,
                gate_exit,
            }) = self.sleep_jump_limit(ctx)
            else {
                break;
            };
            let need = self.sleep_need(ctx);
            if need.is_none() && self.co_driver_last_lot(ctx).is_none() {
                if let Some(exit) = gate_exit {
                    if let Some(run) = self.sleep_run_to_gate(ctx, &exit) {
                        total.miles += run.miles;
                        total.minutes += run.minutes;
                        break;
                    }
                }
            }
            if limit - self.trip.position_mi < MIN_JUMP_MI {
                break;
            }
            // The break and fuel come first; otherwise the last lot the
            // hours reach ends the shift.
            let last_lot = matches!(need, None | Some(StopPurpose::ShiftEnd))
                .then(|| self.co_driver_last_lot(ctx).cloned())
                .flatten()
                .filter(|lot| lot.at_mi <= limit);
            let to_last_lot = last_lot.is_some();
            let stop = match last_lot {
                Some(lot) => Some((StopPurpose::ShiftEnd, lot)),
                None => need.and_then(|purpose| {
                    self.sleep_stop_for(ctx, purpose, limit)
                        .map(|stop| (purpose, stop))
                }),
            };
            let Some((purpose, stop)) = stop else {
                // No stop for a break or the shift's end in reach: the live
                // drive hands back for it.
                if matches!(need, Some(StopPurpose::Break | StopPurpose::ShiftEnd)) {
                    break;
                }
                let jump = self.sleep_jump_walk(ctx, limit, true);
                if jump.miles < MIN_JUMP_MI {
                    break;
                }
                self.sleep_apply_jump(ctx, jump);
                total.miles += jump.miles;
                total.minutes += jump.minutes;
                continue;
            };
            // Another need coming due on the way is taken first.
            let jump = self.sleep_jump_walk(ctx, stop.at_mi, true);
            // Short of the stop with nowhere left to jump (the fuel reserve):
            // the live drive takes it from here.
            if jump.miles < MIN_JUMP_MI && self.trip.position_mi + jump.miles < stop.at_mi - 0.01 {
                break;
            }
            self.sleep_apply_jump(ctx, jump);
            total.miles += jump.miles;
            total.minutes += jump.minutes;
            if self.trip.position_mi < stop.at_mi - 0.01 {
                continue;
            }
            self.sleep_clear_plan();
            if purpose == StopPurpose::ShiftEnd {
                self.sleep_park_for_shift_end(ctx, &stop, to_last_lot);
                break;
            }
            let sells_fuel = stop.actions.iter().any(|action| action == "fuel");
            if sells_fuel && self.trip.truck.fuel_fraction() < TOP_UP_FRACTION {
                self.co_driver_refuel(ctx, &stop);
            }
            let breaks_here = stop.actions.iter().any(|action| action == "break");
            if purpose == StopPurpose::Break && breaks_here {
                self.co_driver_break(ctx, &stop);
            }
        }
        (total.miles > 0.0).then_some(total)
    }
}
