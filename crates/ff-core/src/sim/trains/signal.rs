//! The warning at one grade crossing: bell, lights and gates.
//!
//! A crossing with crossbucks only ([`Warning::Passive`]) still runs this
//! machine, so the truck's own machine reads one answer to "is it active",
//! but it has no bell and no gates: the train's horn is its warning.
//!
//! [`Warning::Passive`]: super::route::Warning::Passive

/// Where one crossing's warning is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CrossingSignal {
    /// Nothing due. A truck may cross.
    #[default]
    Idle,
    /// A train is due: the bell rings, the gates come down.
    Warning,
    /// The train is on the crossing.
    Occupied,
    /// The last car is past and the gates are rising.
    Clearing,
}

/// What happened at the crossing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalEvent {
    /// A train is committed to the crossing.
    TrainDue,
    /// The locomotive reached the crossing.
    TrainArrives,
    /// The last car cleared the crossing.
    LastCarClear,
    /// The gates are up.
    GatesUp,
    /// The truck was staged or a drive resumed: every crossing starts idle.
    Placed,
}

impl CrossingSignal {
    pub fn next(self, event: SignalEvent) -> Self {
        use CrossingSignal::*;
        use SignalEvent::*;
        match (self, event) {
            (_, Placed) => Idle,
            (Idle, TrainDue) => Warning,
            // A long train drawn already part of the way across goes straight
            // to occupied: its warning rang before the truck was in hearing.
            (Idle | Warning, TrainArrives) => Occupied,
            (Occupied, LastCarClear) => Clearing,
            (Clearing, GatesUp) => Idle,
            _ => self,
        }
    }

    /// The crossing must not be entered: a red light for the truck and the
    /// assists.
    pub fn active(self) -> bool {
        matches!(self, Self::Warning | Self::Occupied | Self::Clearing)
    }

    /// The name the agent server reports.
    pub fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Warning => "warning",
            Self::Occupied => "occupied",
            Self::Clearing => "clearing",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "idle" => Self::Idle,
            "warning" => Self::Warning,
            "occupied" => Self::Occupied,
            "clearing" => Self::Clearing,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::CrossingSignal::*;
    use super::SignalEvent::*;
    use super::*;

    #[test]
    fn transition_table() {
        let table = [
            (Idle, TrainDue, Warning),
            (Idle, TrainArrives, Occupied),
            (Idle, LastCarClear, Idle),
            (Idle, GatesUp, Idle),
            (Warning, TrainArrives, Occupied),
            (Warning, TrainDue, Warning),
            (Warning, LastCarClear, Warning),
            (Warning, GatesUp, Warning),
            (Occupied, LastCarClear, Clearing),
            (Occupied, TrainDue, Occupied),
            (Occupied, GatesUp, Occupied),
            (Clearing, GatesUp, Idle),
            (Clearing, TrainArrives, Clearing),
            (Idle, Placed, Idle),
            (Warning, Placed, Idle),
            (Occupied, Placed, Idle),
            (Clearing, Placed, Idle),
        ];
        for (from, event, to) in table {
            assert_eq!(from.next(event), to, "{from:?} + {event:?}");
        }
    }

    #[test]
    fn only_idle_lets_the_truck_cross() {
        assert!(!Idle.active());
        assert!(Warning.active() && Occupied.active() && Clearing.active());
    }

    #[test]
    fn names_round_trip() {
        for state in [Idle, Warning, Occupied, Clearing] {
            assert_eq!(CrossingSignal::from_name(state.name()), Some(state));
        }
    }
}
