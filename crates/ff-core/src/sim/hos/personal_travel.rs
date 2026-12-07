//! Explicit state machine for off-duty owner-operator personal road trips
//! and the required rest before reopening commercial dispatch at the destination.

/// Canada's personal-use allowance, in kilometers. READ: driving for
/// personal use is not on-duty time while, among other conditions, the
/// vehicle is unloaded, any trailer is unhitched and "the distance travelled
/// does not exceed 75 km in a day" (SOR/2005-313 s.2, "on-duty time" (b)(iv)).
/// <https://laws-lois.justice.gc.ca/eng/regulations/SOR-2005-313/page-1.html>
pub const CANADA_PERSONAL_USE_KM: f64 = 75.0;

/// Explicit lifecycle state of an owner-operator's off-duty personal road trip.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PersonalTravelState {
    #[default]
    Inactive,
    /// On the road, off duty: no hours spent or earned.
    RoadTripActive,
    /// On the road past Canada's 75 km personal-use allowance: the rest of
    /// the trip is driving time on the driver's hours.
    RoadTripOnHours,
    RestRequiredBeforeDispatch,
}

/// Inputs that transition [`PersonalTravelState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersonalTravelEvent {
    StartRoadTrip,
    /// The trip has driven past [`CANADA_PERSONAL_USE_KM`] in Canada.
    PersonalUseSpent,
    ArrivedFromRoadTrip,
    AbandonRoadTrip,
    RestCompleted,
    CommercialDispatchStarted,
}

impl PersonalTravelState {
    /// Canonical snake_case key persisted in `hos` and reported by agent `status`.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Inactive => "inactive",
            Self::RoadTripActive => "road_trip_active",
            Self::RoadTripOnHours => "road_trip_on_hours",
            Self::RestRequiredBeforeDispatch => "rest_required_before_dispatch",
        }
    }

    /// Tolerant parser for saved / scenario keys; unknown strings fall back to `Inactive`.
    pub fn from_key(key: &str) -> Self {
        match key.trim().to_ascii_lowercase().as_str() {
            "road_trip_active" => Self::RoadTripActive,
            "road_trip_on_hours" => Self::RoadTripOnHours,
            "rest_required_before_dispatch" => Self::RestRequiredBeforeDispatch,
            _ => Self::Inactive,
        }
    }

    /// On a road trip, off duty or on hours.
    pub const fn is_road_trip_active(self) -> bool {
        matches!(self, Self::RoadTripActive | Self::RoadTripOnHours)
    }

    /// On a road trip whose driving counts on the driver's hours.
    pub const fn on_hours(self) -> bool {
        matches!(self, Self::RoadTripOnHours)
    }

    pub const fn blocks_dispatch(self) -> bool {
        matches!(self, Self::RestRequiredBeforeDispatch)
    }

    /// Exhaustive pure transition table for every `(PersonalTravelState, PersonalTravelEvent)` pair.
    pub const fn next(self, event: PersonalTravelEvent) -> Self {
        match (self, event) {
            (_, PersonalTravelEvent::StartRoadTrip) => Self::RoadTripActive,
            (Self::RoadTripActive, PersonalTravelEvent::PersonalUseSpent) => Self::RoadTripOnHours,
            (other, PersonalTravelEvent::PersonalUseSpent) => other,
            (
                Self::RoadTripActive | Self::RoadTripOnHours,
                PersonalTravelEvent::ArrivedFromRoadTrip,
            ) => Self::RestRequiredBeforeDispatch,
            (other, PersonalTravelEvent::ArrivedFromRoadTrip) => other,
            (
                Self::RoadTripActive | Self::RoadTripOnHours,
                PersonalTravelEvent::AbandonRoadTrip,
            ) => Self::Inactive,
            (other, PersonalTravelEvent::AbandonRoadTrip) => other,
            (Self::RestRequiredBeforeDispatch, PersonalTravelEvent::RestCompleted) => {
                Self::Inactive
            }
            // A mid-trip truck-stop sleep recovers fatigue without ending the
            // active road trip, and does not give the personal use back.
            (Self::RoadTripActive, PersonalTravelEvent::RestCompleted) => Self::RoadTripActive,
            (Self::RoadTripOnHours, PersonalTravelEvent::RestCompleted) => Self::RoadTripOnHours,
            (Self::Inactive, PersonalTravelEvent::RestCompleted) => Self::Inactive,
            (_, PersonalTravelEvent::CommercialDispatchStarted) => Self::Inactive,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exhaustive_personal_travel_transition_table() {
        use PersonalTravelEvent as E;
        use PersonalTravelState as S;

        let table = [
            // Inactive
            ((S::Inactive, E::StartRoadTrip), S::RoadTripActive),
            ((S::Inactive, E::PersonalUseSpent), S::Inactive),
            ((S::Inactive, E::ArrivedFromRoadTrip), S::Inactive),
            ((S::Inactive, E::AbandonRoadTrip), S::Inactive),
            ((S::Inactive, E::RestCompleted), S::Inactive),
            ((S::Inactive, E::CommercialDispatchStarted), S::Inactive),
            // RoadTripActive
            ((S::RoadTripActive, E::StartRoadTrip), S::RoadTripActive),
            ((S::RoadTripActive, E::PersonalUseSpent), S::RoadTripOnHours),
            (
                (S::RoadTripActive, E::ArrivedFromRoadTrip),
                S::RestRequiredBeforeDispatch,
            ),
            ((S::RoadTripActive, E::AbandonRoadTrip), S::Inactive),
            ((S::RoadTripActive, E::RestCompleted), S::RoadTripActive),
            (
                (S::RoadTripActive, E::CommercialDispatchStarted),
                S::Inactive,
            ),
            // RoadTripOnHours
            ((S::RoadTripOnHours, E::StartRoadTrip), S::RoadTripActive),
            (
                (S::RoadTripOnHours, E::PersonalUseSpent),
                S::RoadTripOnHours,
            ),
            (
                (S::RoadTripOnHours, E::ArrivedFromRoadTrip),
                S::RestRequiredBeforeDispatch,
            ),
            ((S::RoadTripOnHours, E::AbandonRoadTrip), S::Inactive),
            ((S::RoadTripOnHours, E::RestCompleted), S::RoadTripOnHours),
            (
                (S::RoadTripOnHours, E::CommercialDispatchStarted),
                S::Inactive,
            ),
            // RestRequiredBeforeDispatch
            (
                (S::RestRequiredBeforeDispatch, E::StartRoadTrip),
                S::RoadTripActive,
            ),
            (
                (S::RestRequiredBeforeDispatch, E::PersonalUseSpent),
                S::RestRequiredBeforeDispatch,
            ),
            (
                (S::RestRequiredBeforeDispatch, E::ArrivedFromRoadTrip),
                S::RestRequiredBeforeDispatch,
            ),
            (
                (S::RestRequiredBeforeDispatch, E::AbandonRoadTrip),
                S::RestRequiredBeforeDispatch,
            ),
            (
                (S::RestRequiredBeforeDispatch, E::RestCompleted),
                S::Inactive,
            ),
            (
                (S::RestRequiredBeforeDispatch, E::CommercialDispatchStarted),
                S::Inactive,
            ),
        ];

        assert_eq!(table.len(), 24);
        for ((state, event), want) in table {
            assert_eq!(state.next(event), want, "{state:?} + {event:?}");
        }
    }

    #[test]
    fn key_round_trip_and_helpers() {
        for state in [
            PersonalTravelState::Inactive,
            PersonalTravelState::RoadTripActive,
            PersonalTravelState::RoadTripOnHours,
            PersonalTravelState::RestRequiredBeforeDispatch,
        ] {
            let key = state.key();
            assert_eq!(PersonalTravelState::from_key(key), state);
            assert_eq!(
                PersonalTravelState::from_key(&key.to_ascii_uppercase()),
                state
            );
        }
        assert_eq!(
            PersonalTravelState::from_key("unexpected"),
            PersonalTravelState::Inactive
        );
        assert!(!PersonalTravelState::Inactive.is_road_trip_active());
        assert!(!PersonalTravelState::Inactive.blocks_dispatch());
        assert!(PersonalTravelState::RoadTripActive.is_road_trip_active());
        assert!(!PersonalTravelState::RoadTripActive.on_hours());
        assert!(!PersonalTravelState::RoadTripActive.blocks_dispatch());
        assert!(PersonalTravelState::RoadTripOnHours.is_road_trip_active());
        assert!(PersonalTravelState::RoadTripOnHours.on_hours());
        assert!(!PersonalTravelState::RoadTripOnHours.blocks_dispatch());
        assert!(!PersonalTravelState::RestRequiredBeforeDispatch.is_road_trip_active());
        assert!(PersonalTravelState::RestRequiredBeforeDispatch.blocks_dispatch());
    }
}
