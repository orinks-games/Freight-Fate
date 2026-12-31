//! The horn for one public crossing: long, long, short, long, the last held
//! until the locomotive is on the crossing (49 CFR 222.21; Canada's rule 14 l
//! is the same pattern).
//!
//! The sequence starts 15 to 20 seconds before the crossing and never more
//! than a quarter mile out. The blast lengths are assumed: the rule fixes
//! the pattern, not the seconds.

/// Seconds of a long blast (assumed).
pub const LONG_S: f64 = 3.0;
/// Seconds of a short blast (assumed).
pub const SHORT_S: f64 = 1.0;
/// Seconds between blasts (assumed).
pub const GAP_S: f64 = 1.0;
/// The sequence starts this many seconds before the crossing (read: the
/// rule's 15 to 20; the middle).
pub const LEAD_S: f64 = 17.0;
/// And never more than this far out (read: 49 CFR 222.21(b)).
pub const MAX_LEAD_FT: f64 = 1_320.0;

/// Where the horn is in its sequence for one crossing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HornCall {
    /// Not started.
    #[default]
    Waiting,
    FirstLong,
    SecondLong,
    Short,
    /// The last long blast, held until the crossing.
    LastLong,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HornEvent {
    /// The locomotive reached the sequence's start point.
    Start,
    /// The current blast and the gap after it ran their time.
    BlastDone,
    /// The locomotive is on the crossing.
    OnCrossing,
}

impl HornCall {
    pub fn next(self, event: HornEvent) -> Self {
        use HornCall::*;
        use HornEvent::*;
        match (self, event) {
            (Waiting, Start) => FirstLong,
            (FirstLong, BlastDone) => SecondLong,
            (SecondLong, BlastDone) => Short,
            (Short, BlastDone) => LastLong,
            // A train that reaches the crossing early (a short lead at low
            // speed) still ends on the crossing.
            (FirstLong | SecondLong | Short | LastLong, OnCrossing) => Done,
            _ => self,
        }
    }

    /// Seconds the blast plus its gap lasts; the last one has no end of its
    /// own.
    pub fn blast_s(self) -> Option<f64> {
        match self {
            Self::FirstLong | Self::SecondLong => Some(LONG_S + GAP_S),
            Self::Short => Some(SHORT_S + GAP_S),
            _ => None,
        }
    }

    /// Seconds of sound at the start of the blast's span.
    pub fn sound_s(self) -> f64 {
        match self {
            Self::Short => SHORT_S,
            Self::FirstLong | Self::SecondLong | Self::LastLong => LONG_S,
            _ => 0.0,
        }
    }

    pub fn active(self) -> bool {
        !matches!(self, Self::Waiting | Self::Done)
    }
}

/// Feet before a crossing at which the sequence starts, for a train at
/// `speed_mph`.
pub fn lead_ft(speed_mph: f64) -> f64 {
    (speed_mph.max(1.0) * 5280.0 / 3600.0 * LEAD_S).min(MAX_LEAD_FT)
}

/// The horn for one crossing, with the seconds left in the current blast.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Horn {
    pub call: HornCall,
    /// Seconds since the current blast began.
    pub in_blast_s: f64,
}

impl Horn {
    /// Advance by `dt` seconds with the locomotive `to_go_ft` short of the
    /// crossing (negative once past). Returns whether the horn sounds now.
    pub fn tick(&mut self, dt: f64, to_go_ft: f64, speed_mph: f64) -> bool {
        if self.call == HornCall::Waiting && to_go_ft > 0.0 && to_go_ft <= lead_ft(speed_mph) {
            self.call = self.call.next(HornEvent::Start);
            self.in_blast_s = 0.0;
        } else if self.call.active() {
            self.in_blast_s += dt;
        }
        if self.call.active() && to_go_ft <= 0.0 {
            self.call = self.call.next(HornEvent::OnCrossing);
        }
        while let Some(span) = self.call.blast_s() {
            if self.in_blast_s < span {
                break;
            }
            self.in_blast_s -= span;
            self.call = self.call.next(HornEvent::BlastDone);
        }
        match self.call {
            HornCall::LastLong => true,
            call if call.active() => self.in_blast_s < call.sound_s(),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::HornCall::*;
    use super::HornEvent::*;
    use super::*;

    #[test]
    fn transition_table() {
        let table = [
            (Waiting, Start, FirstLong),
            (Waiting, BlastDone, Waiting),
            (Waiting, OnCrossing, Waiting),
            (FirstLong, BlastDone, SecondLong),
            (SecondLong, BlastDone, Short),
            (Short, BlastDone, LastLong),
            (LastLong, BlastDone, LastLong),
            (FirstLong, OnCrossing, Done),
            (Short, OnCrossing, Done),
            (LastLong, OnCrossing, Done),
            (Done, Start, Done),
        ];
        for (from, event, to) in table {
            assert_eq!(from.next(event), to, "{from:?} + {event:?}");
        }
    }

    #[test]
    fn the_lead_is_never_past_a_quarter_mile() {
        assert!((lead_ft(30.0) - 30.0 * 5280.0 / 3600.0 * LEAD_S).abs() < 1e-9);
        assert_eq!(lead_ft(79.0), MAX_LEAD_FT);
    }

    #[test]
    fn a_train_at_40_sounds_long_long_short_long() {
        let mph: f64 = 40.0;
        let fps = mph * 5280.0 / 3600.0;
        let mut horn = Horn::default();
        let mut to_go = lead_ft(mph) + 10.0;
        let mut blasts = Vec::new();
        let mut on = false;
        let mut started = 0.0;
        let mut t = 0.0;
        let dt = 0.05;
        while to_go > -50.0 {
            let now = horn.tick(dt, to_go, mph);
            if now && !on {
                started = t;
            }
            if !now && on {
                blasts.push(t - started);
            }
            on = now;
            to_go -= fps * dt;
            t += dt;
        }
        // Long, long, short, then the last long ends on the crossing.
        assert_eq!(blasts.len(), 4, "{blasts:?}");
        assert!((blasts[0] - LONG_S).abs() < 0.1, "{blasts:?}");
        assert!((blasts[1] - LONG_S).abs() < 0.1, "{blasts:?}");
        assert!((blasts[2] - SHORT_S).abs() < 0.1, "{blasts:?}");
        assert!(blasts[3] >= LONG_S, "{blasts:?}");
        assert_eq!(horn.call, Done);
    }
}
