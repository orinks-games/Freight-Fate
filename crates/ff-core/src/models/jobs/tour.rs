//! Explicit state machine for planned two-load tours (`Job.tour_next_leg`
//! and `Job.tour_leg_number`).

use serde_json::Value;

use crate::data::world::World;
use crate::models::jobs::{job_from_payload, Job};
use crate::models::profile::Profile;

/// Cache key storing the staged second leg on arrival at Leg 1's destination.
pub const TOUR_SECOND_LEG_KEY: &str = "tour_second_leg";

/// Explicit lifecycle state of a planned two-load tour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlannedTourState {
    #[default]
    Inactive,
    FirstLegActive,
    SecondLegWaiting,
    SecondLegActive,
}

/// Events that move a planned two-load tour from one state to the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlannedTourEvent {
    TourAccepted,
    FirstLegOnlyAccepted,
    FirstLegSettled,
    SecondLegAccepted,
    TourAbandonedOrReplaced,
}

impl PlannedTourState {
    /// Canonical snake_case key reported in agent `status` and `scenario`.
    pub const fn as_str(self) -> &'static str {
        match self {
            PlannedTourState::Inactive => "inactive",
            PlannedTourState::FirstLegActive => "first_leg_active",
            PlannedTourState::SecondLegWaiting => "second_leg_waiting",
            PlannedTourState::SecondLegActive => "second_leg_active",
        }
    }

    /// Parse a persisted/scenario tour state key; unknown strings fall back to `Inactive`.
    pub fn from_key(key: &str) -> Self {
        match key.trim().to_ascii_lowercase().as_str() {
            "first_leg_active" => PlannedTourState::FirstLegActive,
            "second_leg_waiting" => PlannedTourState::SecondLegWaiting,
            "second_leg_active" => PlannedTourState::SecondLegActive,
            _ => PlannedTourState::Inactive,
        }
    }

    /// Pure transition table for every `(PlannedTourState, PlannedTourEvent)` pair.
    pub const fn next(self, event: PlannedTourEvent) -> Self {
        match (self, event) {
            (_, PlannedTourEvent::TourAccepted) => PlannedTourState::FirstLegActive,
            (_, PlannedTourEvent::FirstLegOnlyAccepted) => PlannedTourState::Inactive,
            (PlannedTourState::FirstLegActive, PlannedTourEvent::FirstLegSettled) => {
                PlannedTourState::SecondLegWaiting
            }
            (other, PlannedTourEvent::FirstLegSettled) => other,
            (_, PlannedTourEvent::SecondLegAccepted) => PlannedTourState::SecondLegActive,
            (_, PlannedTourEvent::TourAbandonedOrReplaced) => PlannedTourState::Inactive,
        }
    }
}

impl PlannedTourState {
    /// Write this state into a load's tour fields. Game code moves a tour
    /// with [`Self::next`] and then this, never by setting the fields: the
    /// fields are where the state is kept, and [`planned_tour_state`] reads
    /// it back from them.
    pub fn write_job(self, job: &mut Job) {
        match self {
            PlannedTourState::Inactive => {
                job.tour_leg_number = 0;
                job.tour_next_leg = None;
            }
            PlannedTourState::FirstLegActive => job.tour_leg_number = 1,
            PlannedTourState::SecondLegWaiting | PlannedTourState::SecondLegActive => {
                job.tour_leg_number = 2;
                job.tour_next_leg = None;
            }
        }
    }
}

/// Derive the live [`PlannedTourState`] from the active job (or persisted active
/// trip payload when in a city/pickup screen) and `dispatch_board_cache`.
pub fn planned_tour_state(
    p: &Profile,
    active_job: Option<&Job>,
    world: Option<&World>,
) -> PlannedTourState {
    if let Some(job) = active_job {
        if job.tour_leg_number == 1 && job.tour_next_leg.is_some() {
            return PlannedTourState::FirstLegActive;
        }
        if job.tour_leg_number == 2 {
            return PlannedTourState::SecondLegActive;
        }
        return PlannedTourState::Inactive;
    }
    if let Some(trip) = p.active_trip.as_ref().and_then(Value::as_object) {
        if let Some(job_data) = trip.get("job").and_then(Value::as_object) {
            let leg_num = job_data
                .get("tour_leg_number")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let has_next = job_data
                .get("tour_next_leg")
                .or_else(|| job_data.get("tour_next"))
                .and_then(Value::as_object)
                .is_some();
            if leg_num == 1 && has_next {
                return PlannedTourState::FirstLegActive;
            }
            if leg_num == 2 {
                return PlannedTourState::SecondLegActive;
            }
        }
    }
    if has_waiting_second_leg(p, world) {
        return PlannedTourState::SecondLegWaiting;
    }
    PlannedTourState::Inactive
}

fn has_waiting_second_leg(p: &Profile, world: Option<&World>) -> bool {
    let Some(entry) = p
        .dispatch_board_cache
        .as_ref()
        .and_then(Value::as_object)
        .and_then(|cache| cache.get(TOUR_SECOND_LEG_KEY))
        .and_then(Value::as_object)
    else {
        return false;
    };
    let Some(city) = entry.get("city").and_then(Value::as_str) else {
        return false;
    };
    let Some(job_obj) = entry.get("job").and_then(Value::as_object) else {
        return false;
    };
    if job_from_payload(job_obj).is_none() {
        return false;
    }
    match world {
        Some(w) => w.resolve_city_key(city) == w.resolve_city_key(&p.current_city),
        None => city == p.current_city,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exhaustive_transition_table() {
        use PlannedTourEvent::*;
        use PlannedTourState::*;

        let expected = [
            // Inactive
            ((Inactive, TourAccepted), FirstLegActive),
            ((Inactive, FirstLegOnlyAccepted), Inactive),
            ((Inactive, FirstLegSettled), Inactive),
            ((Inactive, SecondLegAccepted), SecondLegActive),
            ((Inactive, TourAbandonedOrReplaced), Inactive),
            // FirstLegActive
            ((FirstLegActive, TourAccepted), FirstLegActive),
            ((FirstLegActive, FirstLegOnlyAccepted), Inactive),
            ((FirstLegActive, FirstLegSettled), SecondLegWaiting),
            ((FirstLegActive, SecondLegAccepted), SecondLegActive),
            ((FirstLegActive, TourAbandonedOrReplaced), Inactive),
            // SecondLegWaiting
            ((SecondLegWaiting, TourAccepted), FirstLegActive),
            ((SecondLegWaiting, FirstLegOnlyAccepted), Inactive),
            ((SecondLegWaiting, FirstLegSettled), SecondLegWaiting),
            ((SecondLegWaiting, SecondLegAccepted), SecondLegActive),
            ((SecondLegWaiting, TourAbandonedOrReplaced), Inactive),
            // SecondLegActive
            ((SecondLegActive, TourAccepted), FirstLegActive),
            ((SecondLegActive, FirstLegOnlyAccepted), Inactive),
            ((SecondLegActive, FirstLegSettled), SecondLegActive),
            ((SecondLegActive, SecondLegAccepted), SecondLegActive),
            ((SecondLegActive, TourAbandonedOrReplaced), Inactive),
        ];

        assert_eq!(expected.len(), 20);
        for ((state, event), want) in expected {
            assert_eq!(state.next(event), want, "{state:?} + {event:?}");
        }
    }

    #[test]
    fn each_state_written_to_a_load_reads_back_as_itself() {
        let next = Job::new(
            crate::models::jobs::cargo_type("food").expect("food"),
            10.0,
            "b",
            "x",
            "c",
            100.0,
            500.0,
            10.0,
        );
        let mut job = next.clone();
        job.tour_next_leg = Some(Box::new(next));
        let p = Profile::named_in("Tour", "chicago_il_us");

        let accepted = PlannedTourState::Inactive.next(PlannedTourEvent::TourAccepted);
        accepted.write_job(&mut job);
        assert_eq!(planned_tour_state(&p, Some(&job), None), accepted);

        let leg2 = accepted.next(PlannedTourEvent::FirstLegSettled);
        let mut second = (**job.tour_next_leg.as_ref().unwrap()).clone();
        leg2.next(PlannedTourEvent::SecondLegAccepted)
            .write_job(&mut second);
        assert_eq!(
            planned_tour_state(&p, Some(&second), None),
            PlannedTourState::SecondLegActive
        );

        PlannedTourState::Inactive
            .next(PlannedTourEvent::FirstLegOnlyAccepted)
            .write_job(&mut job);
        assert!(job.tour_next_leg.is_none());
        assert_eq!(
            planned_tour_state(&p, Some(&job), None),
            PlannedTourState::Inactive
        );
    }

    #[test]
    fn key_round_trip_and_unknown_fallback() {
        for state in [
            PlannedTourState::Inactive,
            PlannedTourState::FirstLegActive,
            PlannedTourState::SecondLegWaiting,
            PlannedTourState::SecondLegActive,
        ] {
            let key = state.as_str();
            assert_eq!(PlannedTourState::from_key(key), state);
            assert_eq!(PlannedTourState::from_key(&key.to_ascii_uppercase()), state);
        }
        assert_eq!(
            PlannedTourState::from_key("unknown"),
            PlannedTourState::Inactive
        );
    }
}
