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

/// How the truck learned of the crossing's current activation, and what
/// came of it (design rules, 2026-12-30). A truck told "Train at the
/// crossing." has had its warning: one that drives on meets the train. A
/// truck caught on the rails when the signal came on is told to clear it,
/// and no train reaches it sooner than twenty real seconds after the signal
/// came on. A truck that ran the signal waits for the outcome: cited once it
/// is off the rails again or the signal goes off, never cited if the train
/// hits it. Each train is its own activation: the signal going off returns
/// every state to idle, so the next train's signal starts clean.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Activation {
    /// The signal is off, or on with the truck nowhere near.
    #[default]
    Idle,
    /// The truck was told to stop for this activation.
    Told,
    /// The signal came on with the truck already on the rails.
    Caught,
    /// Told to stop, the truck entered the crossing anyway. Nothing is said
    /// or charged yet: the citation comes when the truck is off the rails on
    /// either side or the signal goes off, whichever is first, unless the
    /// train hits it.
    Ran,
    /// The truck ran this activation's signal, then backed off the rails
    /// with the signal still on, and was cited for it. It is held short
    /// again without a word, can still be hit if it enters again, and is
    /// never cited twice for one train.
    Cited,
    /// The train hit the truck on this activation: the hit is the
    /// consequence, and there is no citation.
    Struck,
}

/// What happened between the truck and the crossing's signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivationEvent {
    /// The signal went idle.
    SignalOff,
    /// "Train at the crossing." was sent.
    StopCalled,
    /// The signal is on and the truck is on the rails without having been
    /// told to stop.
    OnTheRails,
    /// The truck entered the crossing against the signal it was told of.
    Entered,
    /// The train hit the truck.
    Hit,
    /// The truck's rear cleared the crossing.
    Cleared,
    /// The truck's front backed off the rails, short of the crossing.
    BackedOff,
}

impl Activation {
    pub fn next(self, event: ActivationEvent) -> Self {
        use Activation::*;
        use ActivationEvent::*;
        match (self, event) {
            (_, Cleared | SignalOff) => Idle,
            (Idle, StopCalled) => Told,
            (Idle, OnTheRails) => Caught,
            (Told, Entered) => Ran,
            (Ran, BackedOff) => Cited,
            (Told | Caught | Ran | Cited, Hit) => Struck,
            _ => self,
        }
    }

    /// The truck was told of this activation: it is never treated as caught
    /// on the rails by it.
    pub fn was_told(self) -> bool {
        matches!(self, Self::Told | Self::Ran | Self::Cited | Self::Struck)
    }

    /// Leaving this state for `to` issues the citation: the truck ran the
    /// signal and the outcome came without a hit.
    pub fn cites_on(self, to: Self) -> bool {
        self == Self::Ran && !matches!(to, Self::Ran | Self::Struck)
    }

    /// The name the agent server reports.
    pub fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Told => "told to stop",
            Self::Caught => "caught on the rails",
            Self::Ran => "ran the signal",
            Self::Cited => "cited for the signal",
            Self::Struck => "hit by the train",
        }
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
    fn activation_transition_table() {
        use super::Activation::{Caught, Cited, Idle as Off, Ran, Struck, Told};
        use super::ActivationEvent::*;
        let table = [
            (Off, StopCalled, Told),
            (Off, OnTheRails, Caught),
            (Off, SignalOff, Off),
            (Off, Entered, Off),
            (Off, Hit, Off),
            (Off, Cleared, Off),
            (Off, BackedOff, Off),
            (Told, OnTheRails, Told),
            (Told, StopCalled, Told),
            (Told, Entered, Ran),
            (Told, Hit, Struck),
            (Told, SignalOff, Off),
            (Told, Cleared, Off),
            (Told, BackedOff, Told),
            (Caught, StopCalled, Caught),
            (Caught, OnTheRails, Caught),
            (Caught, Entered, Caught),
            (Caught, Hit, Struck),
            (Caught, SignalOff, Off),
            (Caught, Cleared, Off),
            (Caught, BackedOff, Caught),
            // Ran waits for the outcome: off the rails either way, or the
            // signal off, cites (`cites_on`); a hit does not.
            (Ran, SignalOff, Off),
            (Ran, StopCalled, Ran),
            (Ran, OnTheRails, Ran),
            (Ran, Entered, Ran),
            (Ran, Hit, Struck),
            (Ran, Cleared, Off),
            (Ran, BackedOff, Cited),
            // Cited: held again, silent, hit if it enters, never cited again.
            (Cited, StopCalled, Cited),
            (Cited, OnTheRails, Cited),
            (Cited, Entered, Cited),
            (Cited, BackedOff, Cited),
            (Cited, Hit, Struck),
            (Cited, SignalOff, Off),
            (Cited, Cleared, Off),
            (Struck, Hit, Struck),
            (Struck, OnTheRails, Struck),
            (Struck, Entered, Struck),
            (Struck, BackedOff, Struck),
            (Struck, SignalOff, Off),
            (Struck, Cleared, Off),
        ];
        for (from, event, to) in table {
            assert_eq!(from.next(event), to, "{from:?} + {event:?}");
        }
    }

    #[test]
    fn only_an_unhit_way_out_of_ran_cites() {
        use super::Activation as A;
        use super::ActivationEvent as E;
        let states = [A::Idle, A::Told, A::Caught, A::Ran, A::Cited, A::Struck];
        let events = [
            E::SignalOff,
            E::StopCalled,
            E::OnTheRails,
            E::Entered,
            E::Hit,
            E::Cleared,
            E::BackedOff,
        ];
        for from in states {
            for event in events {
                let cites =
                    from == A::Ran && matches!(event, E::SignalOff | E::Cleared | E::BackedOff);
                assert_eq!(
                    from.cites_on(from.next(event)),
                    cites,
                    "{from:?} + {event:?}"
                );
            }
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
