//! The co-driver's run to the receiver's gate while the player sleeps,
//! passed as time (see `sleep_ahead`). It is taken only when nothing between
//! the truck and the receiver is driven live and no need comes due before
//! the gate; otherwise the jump ends short of the receiver's exit, as before,
//! and the exit, ramp and streets are driven.

use ff_core::sim::trip_models::RoadStop;

use crate::app::{GameContext, TRANSCRIPT_TARGET};
use crate::states::driving::DrivingState;
use crate::states::driving_core::*;

use super::sleep_ahead::{Jump, STREET_MPH};

/// Game minutes from the receiver's exit gore to the end of its ramp: the
/// deceleration lane, the ramp and the wait at its stop bar or light.
/// Measured on the live drive, the co-driver at the wheel (2026-12-08): 1.0
/// to 1.6 game minutes at four receivers with Facility streets off, 1.1 to
/// 2.1 with them on (the ramp's light), 1.7 at Real time. The upper end.
const EXIT_RAMP_MIN: f64 = 2.0;

impl DrivingState {
    /// Pass the run to the receiver's `exit`, its ramp and the receiver's
    /// streets as time, and arrive at the gate the way the scripted arrival
    /// does: the dock flow opens and the player is woken for it. None, with
    /// nothing changed, when a need comes due on the way or the weather cuts
    /// the jump short.
    pub(super) fn sleep_run_to_gate(
        &mut self,
        ctx: &mut GameContext,
        exit: &RoadStop,
    ) -> Option<Jump> {
        let ramp_mi = self.trip.exit_ramp_layout(exit).length_mi() + RAMP_ACCESS_MI;
        let street_mi = self
            .surface_chain_route(ctx)
            .map_or(0.0, |route| route.miles());
        let tail = Jump {
            miles: ramp_mi + street_mi,
            minutes: EXIT_RAMP_MIN + street_mi / STREET_MPH * 60.0,
        };
        let (highway, tail, whole) = self.sleep_walk(ctx, exit.at_mi, Some(tail), true);
        if !whole {
            return None;
        }
        let run = Jump {
            miles: highway.miles + tail.miles,
            minutes: highway.minutes + tail.minutes,
        };
        log::info!(
            target: TRANSCRIPT_TARGET,
            "[co-driver] drives {:.1} miles to the receiver's gate in {:.0} minutes while you sleep",
            run.miles,
            run.minutes
        );
        self.sleep_drive_clocks(ctx, run);
        // The highway up to the exit: tolls passed are charged, and the
        // posts passed are behind the truck.
        self.trip.position_mi = exit.at_mi;
        self.settle_enforcement_at(exit.at_mi);
        self.trip.check_tolls();
        let minutes = self.trip.game_minutes;
        self.trip.restore(exit.at_mi, minutes);
        self.trip.set_npc_vehicles(Vec::new());
        self.sleep_pass_weather(run.minutes);
        self.sleep_clear_plan();
        self.sleep_stop_truck();
        self.destination_exit_taken = true;
        // The scripted arrival (`update_exit`): the end of the trip, the
        // trip finished, and the gate wakes the player.
        self.trip.position_mi = self.trip.total_miles();
        self.trip.finished = true;
        self.open_facility_arrival(ctx);
        Some(run)
    }
}
