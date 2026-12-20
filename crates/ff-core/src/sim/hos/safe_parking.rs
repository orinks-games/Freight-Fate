//! Safe-parking grace after receiver unloading: an explicit state machine
//! allowing an empty tractor to reach the nearest sleep-capable rest stop
//! when receiver unloading puts the driver past their hours of service.

/// Whether safe-parking grace is currently allowing a driver who ran out of
/// hours during receiver unloading to reach the nearest sleep-capable rest stop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SafeParkingGrace {
    #[default]
    Inactive,
    Active,
}

/// Inputs to the safe-parking grace state machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SafeParkingEvent {
    ReceiverUnloadFinished { out_of_hours: bool },
    RestTaken,
    PassedSafeParkingStop,
    CommercialDispatchStarted,
}

/// Spoken/status transition side effects emitted when moving states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SafeParkingNotice {
    GrantedAfterUnload,
    EndedOnPassedStop,
}

impl SafeParkingNotice {
    pub const fn text(self) -> &'static str {
        match self {
            Self::GrantedAfterUnload => {
                "Out of hours after unloading. Safe-parking grace active to the nearest rest stop."
            }
            Self::EndedOnPassedStop => {
                "Passed safe parking without stopping. Safe-parking grace ended."
            }
        }
    }
}

impl SafeParkingGrace {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Inactive => "inactive",
            Self::Active => "active",
        }
    }

    pub fn from_key(key: &str) -> Self {
        if key.trim().eq_ignore_ascii_case("active") {
            Self::Active
        } else {
            Self::Inactive
        }
    }

    pub const fn is_active(self) -> bool {
        matches!(self, Self::Active)
    }

    /// Pure transition table: every `(state, event)` pair is explicit.
    pub fn next(self, event: SafeParkingEvent) -> (Self, Option<SafeParkingNotice>) {
        match (self, event) {
            (Self::Inactive, SafeParkingEvent::ReceiverUnloadFinished { out_of_hours: true }) => {
                (Self::Active, Some(SafeParkingNotice::GrantedAfterUnload))
            }
            (
                Self::Inactive,
                SafeParkingEvent::ReceiverUnloadFinished {
                    out_of_hours: false,
                },
            )
            | (Self::Inactive, SafeParkingEvent::RestTaken)
            | (Self::Inactive, SafeParkingEvent::PassedSafeParkingStop)
            | (Self::Inactive, SafeParkingEvent::CommercialDispatchStarted) => {
                (Self::Inactive, None)
            }
            (Self::Active, SafeParkingEvent::ReceiverUnloadFinished { out_of_hours: true }) => {
                (Self::Active, None)
            }
            (
                Self::Active,
                SafeParkingEvent::ReceiverUnloadFinished {
                    out_of_hours: false,
                },
            ) => (Self::Inactive, None),
            (Self::Active, SafeParkingEvent::RestTaken) => (Self::Inactive, None),
            (Self::Active, SafeParkingEvent::PassedSafeParkingStop) => {
                (Self::Inactive, Some(SafeParkingNotice::EndedOnPassedStop))
            }
            (Self::Active, SafeParkingEvent::CommercialDispatchStarted) => (Self::Inactive, None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exhaustive_safe_parking_transition_table() {
        use SafeParkingEvent as E;
        use SafeParkingGrace as S;
        use SafeParkingNotice as N;

        let table = [
            (
                S::Inactive,
                E::ReceiverUnloadFinished {
                    out_of_hours: false,
                },
                S::Inactive,
                None,
            ),
            (
                S::Inactive,
                E::ReceiverUnloadFinished { out_of_hours: true },
                S::Active,
                Some(N::GrantedAfterUnload),
            ),
            (S::Inactive, E::RestTaken, S::Inactive, None),
            (S::Inactive, E::PassedSafeParkingStop, S::Inactive, None),
            (S::Inactive, E::CommercialDispatchStarted, S::Inactive, None),
            (
                S::Active,
                E::ReceiverUnloadFinished {
                    out_of_hours: false,
                },
                S::Inactive,
                None,
            ),
            (
                S::Active,
                E::ReceiverUnloadFinished { out_of_hours: true },
                S::Active,
                None,
            ),
            (S::Active, E::RestTaken, S::Inactive, None),
            (
                S::Active,
                E::PassedSafeParkingStop,
                S::Inactive,
                Some(N::EndedOnPassedStop),
            ),
            (S::Active, E::CommercialDispatchStarted, S::Inactive, None),
        ];

        assert_eq!(table.len(), 10);
        for (state, event, want_state, want_notice) in table {
            let (got_state, got_notice) = state.next(event);
            assert_eq!(
                (got_state, got_notice),
                (want_state, want_notice),
                "({state:?}, {event:?})"
            );
        }

        assert_eq!(S::Inactive.key(), "inactive");
        assert_eq!(S::Active.key(), "active");
        assert!(!S::Inactive.is_active());
        assert!(S::Active.is_active());
        assert_eq!(S::from_key("active"), S::Active);
        assert_eq!(S::from_key("inactive"), S::Inactive);
        assert_eq!(S::from_key("unexpected"), S::Inactive);
        assert_eq!(
            N::GrantedAfterUnload.text(),
            "Out of hours after unloading. Safe-parking grace active to the nearest rest stop."
        );
        assert_eq!(
            N::EndedOnPassedStop.text(),
            "Passed safe parking without stopping. Safe-parking grace ended."
        );
    }
}
