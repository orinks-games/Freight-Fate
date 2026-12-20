//! The speed keeper stopping behind a vehicle that is stopped, or much
//! slower, close ahead in its lane.
//!
//! The keeper's queue rule follows a slower lead "all the way down to a
//! stop", but its snub is a comfort brake (`KEEPER_SNUB_DECEL_MPS2`, capped
//! at `KEEPER_SNUB_MAX_BRAKE`): about 2 mph a second off the truck, so from
//! 45 it needs a fifth of a mile. A vehicle stopped closer than that was run
//! through at 29 to 42 mph, and on a street no hazard call or automatic
//! emergency braking backs it up: streets are facility approaches, where
//! `check_hazards` stands down (harness bench, 2026-12-11).
//!
//! The answer is the brake the game's other stopping assists already use,
//! not a new figure: the deceleration that stops the truck short of the
//! vehicle, mapped onto the pedal against `assist_full_decel_mps2` (the ramp
//! assist's nominal full service brake, or the truck's own if it cannot make
//! that). It rides the keeper's held snub, which only ever firms while it
//! lasts, so it is one steady application rather than pulses: issue 520 was
//! the keeper fanning the brakes behind a queue until the air ran out.

use ff_core::sim::cross_traffic::MIN_GAP_MI as QUEUE_GAP_MI;

use crate::states::driving::DrivingState;
use crate::states::driving_core::*;
use crate::states::driving_stops::assist_full_decel_mps2;

impl DrivingState {
    /// The deceleration (m/s^2) the truck needs to stop, or come down to the
    /// lead's speed, a queue gap short of the vehicle ahead in its lane.
    /// Zero when there is no such vehicle, it is not slower, or the truck is
    /// already at its speed.
    pub fn keeper_lead_stop_decel_mps2(&self) -> f64 {
        let Some(context) = self.trip.traffic_context() else {
            return 0.0;
        };
        let truck = self.trip.truck.speed_mph() / MPH_PER_MPS;
        let lead = context.lead.speed_mph.max(0.0) / MPH_PER_MPS;
        if truck <= lead {
            return 0.0;
        }
        // The gap is map miles, covered at the effective pace; the brake works
        // on the real clock. Priced in real metres, as the approach control is.
        let scale = self.trip.effective_time_scale().max(1.0);
        let room_m = (context.gap_mi - QUEUE_GAP_MI) * METERS_PER_MILE / scale;
        if room_m <= 0.0 {
            // Already inside the queue gap: everything there is.
            return f64::INFINITY;
        }
        (truck * truck - lead * lead) / (2.0 * room_m)
    }

    /// The pedal the keeper's snub needs to make `keeper_lead_stop_decel_mps2`:
    /// zero until the keeper's own snub rate is no longer enough, then the
    /// stopping assists' firm brake. A dry pedal, carried to the road's grip
    /// by the caller.
    pub fn keeper_lead_stop_pedal(&self) -> f64 {
        let needed = self.keeper_lead_stop_decel_mps2();
        if needed < RAMP_ASSIST_DECEL_START_MPS2 {
            return 0.0;
        }
        let gravity_mps2 = 0.0f64.max(-self.trip.truck.grade) * G;
        1.0f64.min((needed + gravity_mps2) / assist_full_decel_mps2(&self.trip.truck))
    }
}
