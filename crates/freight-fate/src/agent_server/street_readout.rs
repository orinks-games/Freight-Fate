//! The street readout `observe` prints on a facility's streets: the next
//! corner, what the speed keeper is easing for, and the clock with its pin.
//! For the agent play tester only; nothing here is spoken.

use crate::states::driving::DrivingState;

/// The agent server's street readout: the next corner, what the keeper
/// is easing for, and the clock with its pin. None off the streets.
pub fn street_readout(drive: &DrivingState) -> Option<String> {
    if !drive.surface_chain && !drive.trip.is_facility_approach_route() {
        return None;
    }
    let corner = drive
        .turn_cue_in_play_read()
        .map_or("none".to_string(), |cue| {
            format!(
                "{} at {:.3} advise {:.0}",
                cue.direction,
                cue.at_mi,
                drive.turn_speed_mph(&cue)
            )
        });
    let easing = drive
        .keeper_ease_target
        .as_ref()
        .map_or("nothing".to_string(), |(at, mph, why)| {
            format!("{mph:.0} for {why} to {at:.3}")
        });
    Some(format!(
        "Street: corner {corner}; keeper easing {easing}; clock x{:.1} {}.",
        drive.trip.effective_time_scale(),
        drive.trip.real_time_override().unwrap_or("paced")
    ))
}
