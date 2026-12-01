//! An independent owner-operator's authority to haul loads that leave the
//! country, as one state machine.
//!
//! A company driver and a leased owner-operator run on their carrier's
//! authority: `cross_border` on the carrier decides. A driver on their own
//! authority (`BusinessStage::OwnAuthority`) is domestic until they apply
//! for the other country's authority in Business status, pay the fee and
//! wait out the approval. `Profile::lane_authority` turns this state into
//! the lane law's answer.
//!
//! Stored on the profile as two fields, `border_authority` (the key) and
//! `border_authority_ready_h` (the career hour a pending application is
//! approved at). The only writer is `Profile::apply_border_authority_event`.

/// What the application costs, paid when applying and never returned.
///
/// - READ: FMCSA charges 300 US dollars for each operating authority, not
///   refundable.
///   https://www.fmcsa.dot.gov/faq/what-cost-obtaining-operating-authority-mcffmx-number
/// - READ: an Ontario CVOR certificate costs 287 Canadian dollars, and a US
///   carrier needs one to run in Ontario.
///   https://ontario.ca/page/get-commercial-vehicle-operators-registration-cvor-certificate ,
///   https://www.fmcsa.dot.gov/international-programs/canada/us-carriers-cmvs-operating-ontario-072017
/// - READ: a bonded highway carrier posts security with the Canada Border
///   Services Agency of 5,000 Canadian dollars per vehicle, to a maximum of
///   25,000. https://www.cbsa-asfc.gc.ca/services/carrier-transporteur/prepare-preparer-eng.html
/// - ASSUMED: 2,500 dollars is the game's price for the filings together. No
///   page read gives the premium on that security.
pub const BORDER_AUTHORITY_FEE: f64 = 2_500.0;

/// Game days from applying to approval.
///
/// - ASSUMED: 10 days. None of the pages read publishes a processing time.
pub const BORDER_AUTHORITY_WAIT_DAYS: f64 = 10.0;

/// Where an independent driver's authority to leave the country stands.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum BorderAuthority {
    /// No application, and every career not on its own authority.
    #[default]
    NotHeld,
    /// Applied; approved when the career clock reaches `ready_at_h`.
    Pending { ready_at_h: f64 },
    /// Approved.
    Held,
}

/// What moves the application along.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BorderAuthorityEvent {
    /// The fee is paid in Business status.
    Apply { ready_at_h: f64 },
    /// The career clock reached the approval hour.
    Approve,
    /// The driver left own authority, by choice or by repossession.
    End,
}

/// One of each state, for tables and tests.
pub const ALL_BORDER_AUTHORITY: [BorderAuthority; 3] = [
    BorderAuthority::NotHeld,
    BorderAuthority::Pending { ready_at_h: 240.0 },
    BorderAuthority::Held,
];

/// One of each event, for tables and tests.
pub const ALL_BORDER_AUTHORITY_EVENTS: [BorderAuthorityEvent; 3] = [
    BorderAuthorityEvent::Apply { ready_at_h: 240.0 },
    BorderAuthorityEvent::Approve,
    BorderAuthorityEvent::End,
];

impl BorderAuthority {
    /// The state this event moves to, or `None` when the move is not legal
    /// from here (nothing changes then).
    pub fn next(self, event: BorderAuthorityEvent) -> Option<BorderAuthority> {
        use BorderAuthority as S;
        use BorderAuthorityEvent as E;
        match (self, event) {
            (S::NotHeld, E::Apply { ready_at_h }) => Some(S::Pending { ready_at_h }),
            (S::Pending { .. }, E::Approve) => Some(S::Held),
            (S::Pending { .. } | S::Held, E::End) => Some(S::NotHeld),
            _ => None,
        }
    }

    /// The saved key, also what the agent server and scenarios use.
    pub fn key(self) -> &'static str {
        match self {
            BorderAuthority::NotHeld => "not_held",
            BorderAuthority::Pending { .. } => "pending",
            BorderAuthority::Held => "held",
        }
    }

    /// The state for a saved key and approval hour; `None` for an unknown
    /// key.
    pub fn from_key(key: &str, ready_at_h: f64) -> Option<BorderAuthority> {
        match key {
            "not_held" => Some(BorderAuthority::NotHeld),
            "pending" => Some(BorderAuthority::Pending { ready_at_h }),
            "held" => Some(BorderAuthority::Held),
            _ => None,
        }
    }

    /// The approval hour of a pending application, 0 otherwise.
    pub fn ready_at_h(self) -> f64 {
        match self {
            BorderAuthority::Pending { ready_at_h } => ready_at_h,
            _ => 0.0,
        }
    }

    /// Whether this state lets an independent haul loads that leave the
    /// country.
    pub fn held(self) -> bool {
        self == BorderAuthority::Held
    }

    /// The state an old save with no field loads as: held at own authority
    /// (a career that was independent before the application existed keeps
    /// its lanes), not held otherwise.
    pub fn for_save_without_field(own_authority: bool) -> BorderAuthority {
        if own_authority {
            BorderAuthority::Held
        } else {
            BorderAuthority::NotHeld
        }
    }
}

/// What the authority is called for a driver based in `base_country`
/// ("US" or "CA"): the other country's.
pub fn authority_noun(base_country: &str) -> &'static str {
    if base_country.eq_ignore_ascii_case("CA") {
        "US authority"
    } else {
        "Canadian authority"
    }
}

/// The other country as a load's destination for a driver based in
/// `base_country`.
pub fn other_country(base_country: &str) -> &'static str {
    if base_country.eq_ignore_ascii_case("CA") {
        "the United States"
    } else {
        "Canada"
    }
}

/// What `Career::unacknowledged_grants` holds for an approval heard in
/// delivery chatter, so the next terminal repeats it: this prefix and the
/// base country's code.
pub const GRANT_KEY_PREFIX: &str = "border_authority_";

/// The approval line for a driver based in `base_country`.
pub fn approval_line(base_country: &str) -> String {
    // Whole lines, so each is translated.
    if base_country.eq_ignore_ascii_case("CA") {
        "US authority approved. Dispatch now lists loads into the United States.".to_string()
    } else {
        "Canadian authority approved. Dispatch now lists loads into Canada.".to_string()
    }
}

/// The repeat for a queued grant key, or `None` when the key is not one of
/// these.
pub fn approval_line_for_grant_key(key: &str) -> Option<String> {
    key.strip_prefix(GRANT_KEY_PREFIX).map(approval_line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use BorderAuthority as S;
    use BorderAuthorityEvent as E;

    #[test]
    fn every_state_and_event_pair_follows_the_table() {
        // (from, event, to) for every pair; None changes nothing.
        let table: [(S, E, Option<S>); 9] = [
            (
                S::NotHeld,
                E::Apply { ready_at_h: 240.0 },
                Some(S::Pending { ready_at_h: 240.0 }),
            ),
            (S::NotHeld, E::Approve, None),
            (S::NotHeld, E::End, None),
            (
                S::Pending { ready_at_h: 240.0 },
                E::Apply { ready_at_h: 240.0 },
                None,
            ),
            (S::Pending { ready_at_h: 240.0 }, E::Approve, Some(S::Held)),
            (S::Pending { ready_at_h: 240.0 }, E::End, Some(S::NotHeld)),
            (S::Held, E::Apply { ready_at_h: 240.0 }, None),
            (S::Held, E::Approve, None),
            (S::Held, E::End, Some(S::NotHeld)),
        ];
        for state in ALL_BORDER_AUTHORITY {
            for event in ALL_BORDER_AUTHORITY_EVENTS {
                let expected = table
                    .iter()
                    .find(|(from, on, _)| *from == state && *on == event)
                    .map(|(_, _, to)| *to)
                    .expect("every pair is in the table");
                assert_eq!(state.next(event), expected, "{} on {event:?}", state.key());
            }
        }
    }

    #[test]
    fn apply_carries_its_approval_hour() {
        assert_eq!(
            S::NotHeld.next(E::Apply { ready_at_h: 1234.5 }),
            Some(S::Pending { ready_at_h: 1234.5 })
        );
    }

    #[test]
    fn keys_round_trip() {
        for state in ALL_BORDER_AUTHORITY {
            assert_eq!(S::from_key(state.key(), state.ready_at_h()), Some(state));
        }
        assert_eq!(S::from_key("approved", 0.0), None);
        assert_eq!(S::from_key("", 0.0), None);
    }

    #[test]
    fn an_old_save_is_held_only_at_own_authority() {
        assert_eq!(S::for_save_without_field(true), S::Held);
        assert_eq!(S::for_save_without_field(false), S::NotHeld);
    }

    #[test]
    fn the_noun_names_the_other_country() {
        assert_eq!(authority_noun("US"), "Canadian authority");
        assert_eq!(authority_noun("CA"), "US authority");
        assert_eq!(other_country("US"), "Canada");
        assert_eq!(other_country("CA"), "the United States");
    }
}
