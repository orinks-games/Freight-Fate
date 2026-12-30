//! The truck's approach to the next grade crossing on its road. It follows
//! the customs booth machine in `sim/booth.rs`.

/// Where the truck is with the next crossing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TruckAtCrossing {
    /// No crossing within reach.
    #[default]
    Clear,
    /// A crossing is within reach and it is idle.
    Approaching,
    /// The crossing is active and the truck has not stopped yet.
    MustStop,
    /// Stopped short of an active crossing.
    Stopped,
    /// The crossing cleared while the truck waited or slowed for it.
    Released,
    /// The truck entered an active crossing.
    Ran,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApproachEvent {
    /// A crossing came within reach.
    Near,
    /// The crossing's signal went active.
    SignalActive,
    /// The truck came to a stop short of the crossing.
    Halted,
    /// The signal went idle.
    SignalClear,
    /// The front of the truck entered the crossing while it was active.
    Entered,
    /// The whole truck is past the crossing.
    Passed,
    /// The truck that ran the signal backed off the rails with it still on.
    BackedOff,
    /// The truck was staged or a drive resumed.
    Placed,
}

impl TruckAtCrossing {
    pub fn next(self, event: ApproachEvent) -> Self {
        use ApproachEvent::*;
        use TruckAtCrossing::*;
        match (self, event) {
            (_, Placed) => Clear,
            (Clear, Near) => Approaching,
            (Approaching | Released, SignalActive) => MustStop,
            (MustStop, Halted) => Stopped,
            (MustStop | Stopped, SignalClear) => Released,
            (Approaching | MustStop | Stopped | Released, Entered) => Ran,
            (Approaching | MustStop | Stopped | Released | Ran, Passed) => Clear,
            // Each train is its own activation: a truck that ran one signal
            // meets the next one afresh.
            (Ran, SignalClear) => Approaching,
            // Backed off the rails: held short again.
            (Ran, BackedOff) => MustStop,
            _ => self,
        }
    }

    /// The truck must hold short: the assists brake for it as for a red
    /// light, and the time scale runs on the real clock.
    pub fn holding(self) -> bool {
        matches!(self, Self::MustStop | Self::Stopped)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Clear => "clear",
            Self::Approaching => "approaching",
            Self::MustStop => "must_stop",
            Self::Stopped => "stopped",
            Self::Released => "released",
            Self::Ran => "ran",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ApproachEvent::*;
    use super::TruckAtCrossing::*;

    #[test]
    fn transition_table() {
        let table = [
            (Clear, Near, Approaching),
            (Clear, SignalActive, Clear),
            (Clear, Entered, Clear),
            (Clear, Passed, Clear),
            (Approaching, SignalActive, MustStop),
            (Approaching, Halted, Approaching),
            (Approaching, Entered, Ran),
            (Approaching, Passed, Clear),
            (MustStop, Halted, Stopped),
            (MustStop, SignalClear, Released),
            (MustStop, Entered, Ran),
            (Stopped, SignalClear, Released),
            (Stopped, Entered, Ran),
            (Stopped, Halted, Stopped),
            (Released, SignalActive, MustStop),
            (Released, Passed, Clear),
            (Released, Entered, Ran),
            (Ran, SignalClear, Approaching),
            (Ran, BackedOff, MustStop),
            (Ran, SignalActive, Ran),
            (Approaching, BackedOff, Approaching),
            (MustStop, BackedOff, MustStop),
            (Stopped, BackedOff, Stopped),
            (Released, BackedOff, Released),
            (Clear, BackedOff, Clear),
            (Clear, SignalClear, Clear),
            (Ran, Passed, Clear),
            (Approaching, Placed, Clear),
            (MustStop, Placed, Clear),
            (Stopped, Placed, Clear),
            (Ran, Placed, Clear),
        ];
        for (from, event, to) in table {
            assert_eq!(from.next(event), to, "{from:?} + {event:?}");
        }
    }

    #[test]
    fn holding_is_must_stop_and_stopped() {
        for state in [Clear, Approaching, MustStop, Stopped, Released, Ran] {
            assert_eq!(state.holding(), matches!(state, MustStop | Stopped));
        }
    }
}
