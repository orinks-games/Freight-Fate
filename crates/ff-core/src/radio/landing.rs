//! Who put the radio on the station it plays: the player, or the radio
//! itself landing after a station was lost. A station that refuses to open
//! is answered by that alone (Director's review of the station packs,
//! 2026-12-01):
//!
//! - one the player tuned hands over to the next station on its band
//!   (owner, 2026-08-22), whichever station it was, strongest included;
//! - one the radio landed on goes to the next landing, The Eagle and then
//!   the Roadhouse, never down a band: each failed open is seconds of
//!   silence;
//! - a terrestrial landing that refused is remembered only until the player
//!   tunes or a later landing begins, so a new landing in a new place tries
//!   terrestrial radio again.
//!
//! `RadioState::landing` is the only place this moves, through [`Landing::next`].

/// The radio's landing state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Landing {
    /// The player chose the station (or the game restored their choice).
    #[default]
    Tuned,
    /// The radio put itself on the station: a terrestrial one, or not.
    Landed { terrestrial: bool },
    /// A terrestrial landing refused to open; this landing goes on past
    /// terrestrial radio.
    LandedPastTerrestrial,
}

/// What moves the landing state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LandingEvent {
    /// The player tuned, selected or jumped to a station.
    PlayerTuned,
    /// The radio landed on a station of its own accord.
    RadioLanded { terrestrial: bool },
    /// The station playing refused to open.
    Refused,
}

impl Landing {
    pub fn next(self, event: LandingEvent) -> Self {
        match (self, event) {
            (_, LandingEvent::PlayerTuned) => Landing::Tuned,
            (_, LandingEvent::RadioLanded { terrestrial }) => Landing::Landed { terrestrial },
            (Landing::Landed { terrestrial: true }, LandingEvent::Refused) => {
                Landing::LandedPastTerrestrial
            }
            (state, LandingEvent::Refused) => state,
        }
    }

    /// Whether the radio, not the player, chose the station playing.
    pub fn landed(self) -> bool {
        !matches!(self, Landing::Tuned)
    }

    /// Whether a landing now must pass terrestrial radio by.
    pub fn past_terrestrial(self) -> bool {
        matches!(self, Landing::LandedPastTerrestrial)
    }

    /// The agent server's word for it.
    pub fn status(self) -> &'static str {
        match self {
            Landing::Tuned => "tuned",
            Landing::Landed { terrestrial: true } => "landed terrestrial",
            Landing::Landed { terrestrial: false } => "landed",
            Landing::LandedPastTerrestrial => "landed past terrestrial",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Landing::*;
    use LandingEvent::*;

    #[test]
    fn transition_table() {
        let t = Landed { terrestrial: true };
        let n = Landed { terrestrial: false };
        let rows = [
            (Tuned, PlayerTuned, Tuned),
            (Tuned, RadioLanded { terrestrial: true }, t),
            (Tuned, RadioLanded { terrestrial: false }, n),
            (Tuned, Refused, Tuned),
            (t, PlayerTuned, Tuned),
            (t, RadioLanded { terrestrial: false }, n),
            (t, Refused, LandedPastTerrestrial),
            (n, PlayerTuned, Tuned),
            (n, RadioLanded { terrestrial: true }, t),
            (n, Refused, n),
            (LandedPastTerrestrial, PlayerTuned, Tuned),
            (LandedPastTerrestrial, RadioLanded { terrestrial: true }, t),
            (LandedPastTerrestrial, RadioLanded { terrestrial: false }, n),
            (LandedPastTerrestrial, Refused, LandedPastTerrestrial),
        ];
        for (from, event, to) in rows {
            assert_eq!(from.next(event), to, "{from:?} + {event:?}");
        }
    }

    #[test]
    fn only_a_refused_terrestrial_landing_passes_terrestrial_by() {
        for state in [
            Tuned,
            Landed { terrestrial: true },
            Landed { terrestrial: false },
        ] {
            assert!(!state.past_terrestrial());
        }
        assert!(LandedPastTerrestrial.past_terrestrial());
        assert!(!Tuned.landed());
        assert!(LandedPastTerrestrial.landed());
    }
}
