//! The posted-limit lookahead: which lower limit adaptive cruise is slowing
//! for, and how far ahead it starts.
//!
//! The window is the road a slowdown takes on the clock the game runs
//! (`ff_core::sim::limit_ease`) plus a few real seconds at the new number.
//! Arriving late costs the driver an overspeed warning for a speed cruise
//! chose; arriving early costs seconds, so the seconds are the smallest that
//! never arrive late on the bench (`cruise_ease_bench` in the tests).

use ff_core::sim::limit_ease::{limit_ease_mi, real_seconds_mi, ClosingTrim, EaseClock};
use ff_core::sim::vehicle::ASSIST_BRAKE_PEDAL_CAP;
use ff_core::sim::trip::{is_highway_zone_reason, LIMIT_WARNING_MAX_LEAD_MI};

use crate::app::GameContext;
use crate::states::driving::DrivingState;
use crate::states::driving_core::*;

impl DrivingState {
    /// The clock a slowdown starting now runs on. The paced clock follows
    /// the truck's speed down; one pinned for an exit approach, a police
    /// stop or a corner stays where it is.
    pub fn acc_limit_clock(&self) -> EaseClock {
        let trip = &self.trip;
        if trip.real_time_override().is_some()
            || trip.exit_approach_release_s > 0.0
            || trip.turn_clock > 0.0
        {
            EaseClock::Fixed(trip.effective_time_scale())
        } else {
            EaseClock::Paced(trip.time_scale)
        }
    }

    /// The clock a hold is priced on: the trip's full pacing, so the truck's
    /// own slowing cannot shrink the window, unless the clock is pinned to
    /// real time. A drop caught five miles out at full pace stayed held after
    /// a signaled exit put the clock on real time, and cruise crawled the
    /// real miles to it at the lower number (owner's drive into Jamestown,
    /// 2026-11-04).
    fn acc_limit_hold_clock(&self) -> EaseClock {
        if self.trip.real_time_override().is_some() {
            EaseClock::Fixed(self.trip.effective_time_scale())
        } else {
            EaseClock::Paced(self.trip.time_scale)
        }
    }

    /// Distance ACC needs to ease down to a specific lower limit.
    ///
    /// Everything here runs on the REAL clock. The truck's physics steps in
    /// real seconds and only the road it covers is compressed, and the
    /// compression falls with speed below `FULL_COMPRESSION_MPH`. So the
    /// slowdown is priced along the way down, and the margin is a time:
    /// `ACC_LIMIT_MARGIN_REAL_S` at the new speed, for the brake trim to
    /// taper onto the number.
    ///
    /// Sized on physics and margin at real time, cruise at ten times reached
    /// a drop from 55 to 35 in the rain at 42, and the overspeed warning fired
    /// for a speed cruise itself had chosen (agent drive into Wausau on WI-29,
    /// 2026-10-27). Priced at the compression the truck started at, with a
    /// quarter mile of margin at every pacing, it went the other way: the
    /// truck was at 25 for La Crosse's 30 more than forty seconds before the
    /// sign (agent drive on US-183, 2026-12-09).
    pub fn acc_limit_lookahead_mi(&self, speed_mph: f64, target_mph: f64) -> f64 {
        self.acc_limit_lookahead_on_mi(speed_mph, target_mph, self.acc_limit_clock())
    }

    /// [`Self::acc_limit_lookahead_mi`] on a given clock.
    pub fn acc_limit_lookahead_on_mi(
        &self,
        speed_mph: f64,
        target_mph: f64,
        clock: EaseClock,
    ) -> f64 {
        let trim = self.acc_limit_closing_trim();
        let ease = limit_ease_mi(speed_mph, target_mph, trim, ACC_LIMIT_MARGIN_REAL_S, clock);
        self.acc_limit_lookahead_max_mi().min(ease)
    }

    /// How the window plans the slowdown: the closing trim cruise brakes
    /// with (`hold_cruise_from_above`), in proportion to the overspeed and
    /// carried to this road's grip, never planned harder than the comfort
    /// rate, and arrived once inside the band where the trim feathers off.
    pub fn acc_limit_closing_trim(&self) -> ClosingTrim {
        let truck = &self.trip.truck;
        // Road deceleration per unit of dry pedal: the foundation brake is
        // linear in the pedal, and `assist_brake_pedal` is linear in the dry
        // pedal up to its own cap.
        let full_mph_per_s = truck.full_service_decel_mps2() * MPH_PER_MPS;
        let per_dry_pedal = truck.assist_brake_pedal(0.01) / 0.01;
        let trim_ceiling =
            (CRUISE_CLOSE_MAX_BRAKE * per_dry_pedal).min(ASSIST_BRAKE_PEDAL_CAP) * full_mph_per_s;
        ClosingTrim {
            gain_per_s: per_dry_pedal * full_mph_per_s / CRUISE_CLOSE_FULL_TRIM_MPH,
            max_mph_per_s: trim_ceiling.min(ACC_LIMIT_COMFORT_DECEL_MPS2 * MPH_PER_MPS),
            settle_over_mph: CRUISE_CLOSE_FEATHER_FROM_MPH + 1.0,
        }
    }

    /// How far ahead the posted-limit scan looks.
    ///
    /// The real-time ceiling opens up with compression so the slowdown can
    /// fit, but never past the spoken limit warning's own ceiling: cruise
    /// must not ease for a number the driver has not been told about.
    pub fn acc_limit_lookahead_max_mi(&self) -> f64 {
        let scale = self.trip.effective_time_scale().max(1.0);
        LIMIT_WARNING_MAX_LEAD_MI.min(ACC_LIMIT_LOOKAHEAD_MAX_MI * scale)
    }

    /// The gore of the exit cruise is set for, while the truck is short of it.
    ///
    /// The road past it is not the truck's: the trip's miles run on along the
    /// highway into town, and a town limit there is on the highway, not on
    /// the ramp. Read as a drop ahead, the 50 inside Oshawa held cruise at 58
    /// on Highway 401 for three kilometres, then let go 800 meters before exit
    /// 415, and cruise built from 59 to 87 into a 50 ramp (agent drive,
    /// 2026-11-25). The ramp has its own number, `cruise_exit_mph`.
    pub fn armed_exit_gore_mi(&self) -> Option<f64> {
        self.cruise_exit_mph?;
        if self.ramp_mi.is_some() {
            return None;
        }
        self.exit_stop
            .as_ref()
            .map(|stop| stop.at_mi)
            .filter(|gore| *gore > self.trip.position_mi)
    }

    /// Lowest posted limit close enough that ACC should start slowing now.
    pub fn acc_posted_limit_ahead(&mut self, ctx: &mut GameContext) -> (f64, Option<String>) {
        let start = self.trip.position_mi;
        let end = self
            .trip
            .total_miles()
            .min(start + self.acc_limit_lookahead_max_mi())
            .min(self.armed_exit_gore_mi().unwrap_or(f64::INFINITY));
        let (under_wheels, under_reason) = self.trip.speed_limit_at(start);
        let (mut lowest_limit, mut lowest_reason) = (under_wheels, under_reason);
        let road_mph = under_wheels + ACC_LIMIT_OFFSET_MPH;
        let open_mph = self
            .trip
            .truck
            .speed_mph()
            .max(self.cruise_mph.map_or(road_mph, |set| set.min(road_mph)));
        let hold_clock = self.acc_limit_hold_clock();
        // Keep aiming at a drop already being slowed for. The window below
        // is priced from the truck's speed, so it retracts as cruise slows:
        // without this the drop fell back out of sight, the cap lifted, and
        // cruise wound the truck up again -- then found the drop again a
        // moment later (see `acc_limit_hold`).
        //
        // Held only while the drop is still inside the window this road
        // calls for, priced where the truck's own slowing cannot shrink it:
        // at the open-road speed the ease began from and the hold's clock.
        // Kept with the hold, that speed outlives a sign passed on the way:
        // past La Crosse's 30, priced from the 35 cruise could climb back to,
        // the 20 a few hundred yards on fell out of the window and the truck
        // surged between the two.
        let mut lowest_at = start;
        let mut caught_open_mph = open_mph;
        match self.acc_limit_hold.clone() {
            // Not past the gore either: a hold caught before the exit was
            // set is the same town limit the scan below no longer reads.
            Some((at_mi, limit, reason, held_open_mph))
                if start < at_mi
                    && at_mi <= end
                    && limit < lowest_limit
                    && at_mi - start
                        <= self.acc_limit_lookahead_on_mi(
                            open_mph.max(held_open_mph),
                            limit + ACC_LIMIT_OFFSET_MPH,
                            hold_clock,
                        ) + ACC_LIMIT_LOOKAHEAD_STEP_MI =>
            {
                lowest_limit = limit;
                lowest_reason = reason;
                lowest_at = at_mi;
                caught_open_mph = open_mph.max(held_open_mph);
            }
            Some(_) => self.acc_limit_hold = None,
            None => {}
        }
        // Priced at the speed cruise is climbing to (what it held last frame,
        // after every cap) as well as the speed it is doing: a truck pulling
        // up from 44 toward 80 found a drop to 40 a quarter mile ahead only
        // once it was already past 47, and then had to ease back for it
        // (owner's drive out of Buffalo, 2026-11-04).
        let speed = self
            .trip
            .truck
            .speed_mph()
            .max(self.cruise_held_mph.unwrap_or(0.0));
        let clock = self.acc_limit_clock();
        // A second, lower posting close behind the first, whose own ease
        // would begin within `ACC_LIMIT_STAIR_MERGE_REAL_S` of the first's,
        // is told in the first's line (`acc_limit_stair_mph`). Two easing
        // lines three seconds apart, the first cut off by the second, were La
        // Crosse's 30 and 20 (agent drive on US-183, 2026-12-09). Only the
        // line: the truck still slows for each posting in its own window, so
        // it does not crawl to the second one from the first.
        let merge_mi = real_seconds_mi(ACC_LIMIT_STAIR_MERGE_REAL_S, speed, clock);
        let stair_end = self
            .trip
            .total_miles()
            .min(end + merge_mi)
            .min(self.armed_exit_gore_mi().unwrap_or(f64::INFINITY));
        let mut stair: Option<f64> = None;
        let mut probe = start + ACC_LIMIT_LOOKAHEAD_STEP_MI;
        while probe <= stair_end + 1e-6 {
            let (limit, reason) = self.trip.speed_limit_at(probe);
            if limit < lowest_limit.min(stair.unwrap_or(f64::INFINITY)) {
                // Where the posting really starts, to the hundredth: the
                // probe can land a tenth past it, which at real time is five
                // seconds of road, the margin's whole worth.
                let mut sign_mi = probe;
                while sign_mi - ACC_LIMIT_SIGN_STEP_MI > start
                    && self.trip.speed_limit_at(sign_mi - ACC_LIMIT_SIGN_STEP_MI).0 <= limit
                {
                    sign_mi -= ACC_LIMIT_SIGN_STEP_MI;
                }
                let ahead_mi = sign_mi - start;
                let window_mi = self.acc_limit_lookahead_mi(speed, limit + ACC_LIMIT_OFFSET_MPH);
                if probe <= end + 1e-6 && ahead_mi <= window_mi && limit < lowest_limit {
                    lowest_limit = limit;
                    lowest_reason = reason;
                    lowest_at = sign_mi;
                } else if lowest_limit < under_wheels && ahead_mi <= window_mi + merge_mi {
                    stair = Some(limit);
                }
            }
            probe += ACC_LIMIT_LOOKAHEAD_STEP_MI;
        }
        self.acc_limit_stair_mph = stair.filter(|limit| *limit < lowest_limit);
        if lowest_limit < under_wheels {
            self.acc_limit_hold = Some((
                lowest_at,
                lowest_limit,
                lowest_reason.clone(),
                caught_open_mph,
            ));
        }
        if let Some(restricted) = self.restricted_zone_limit_ahead(ctx) {
            if restricted.0 <= lowest_limit && self.restricted_limit_due(restricted.0, open_mph) {
                self.acc_limit_stair_mph = None;
                return (restricted.0, Some(restricted.1));
            }
        }
        (lowest_limit, lowest_reason)
    }

    /// Whether a work zone's or a jam's number, which cruise holds exactly,
    /// is close enough to ease for. The zone is aimed at from its warning
    /// (`restricted_zone_limit_ahead`), which at real time is two miles out:
    /// the truck held 45 for two and a half minutes before the barrels on
    /// the bench. Priced like a hold -- from the open-road speed on the
    /// hold's clock -- so the window cannot retract as the truck slows.
    fn restricted_limit_due(&self, limit_mph: f64, open_mph: f64) -> bool {
        let position = self.trip.position_mi;
        let Some(meet_at) = self
            .trip
            .zones
            .iter()
            .filter(|zone| {
                is_highway_zone_reason(&zone.reason)
                    && zone.end_mi > position
                    && (zone.limit_mph - limit_mph).abs() < 0.01
            })
            .map(|zone| zone.start_mi)
            .reduce(f64::min)
        else {
            return true;
        };
        meet_at <= position
            || meet_at - position
                <= self.acc_limit_lookahead_on_mi(open_mph, limit_mph, self.acc_limit_hold_clock())
    }
}
