//! An independent's Canadian (or US) authority on a `Profile`: the one
//! writer of the saved state, the approval on the clock, and the lane law's
//! answer for this career.

use super::Profile;
use crate::models::border_authority::{
    approval_line, authority_noun, BorderAuthority, BorderAuthorityEvent, BORDER_AUTHORITY_FEE,
    BORDER_AUTHORITY_WAIT_DAYS, GRANT_KEY_PREFIX,
};
use crate::models::business_stage::BusinessStage;
use crate::models::enforcement::{self, HOURS_PER_DAY};
use crate::models::jobs::cross_border::{carrier_base, LaneAuthority};
use crate::pyfmt::fmt_grouped;

impl Profile {
    /// Move the application along. Clears the dispatch board on every
    /// transition, since the lanes it was drawn on may have changed. Returns
    /// the new state, or `None` (nothing changed) when the move is not legal.
    pub fn apply_border_authority_event(
        &mut self,
        event: BorderAuthorityEvent,
    ) -> Option<BorderAuthority> {
        let next = self.border_authority.next(event)?;
        self.border_authority = next;
        self.dispatch_board_cache = None;
        Some(next)
    }

    /// The lane law's answer for this career. Under its own authority the
    /// driver's base is the one its carrier key always gave, and it crosses
    /// only with its own authority held; every other driver runs on its
    /// carrier's.
    pub fn lane_authority(&self) -> LaneAuthority {
        if self.business_stage() == BusinessStage::OwnAuthority {
            LaneAuthority::for_own_authority(
                carrier_base(&self.carrier_key),
                self.border_authority.held(),
            )
        } else {
            LaneAuthority::for_carrier(&self.carrier_key)
        }
    }

    /// "Canadian authority" for a US-based driver, "US authority" for a
    /// Canadian-based one.
    pub fn border_authority_noun(&self) -> &'static str {
        authority_noun(self.base_country())
    }

    /// Approve a pending application once the career clock reaches its hour.
    /// Called where a background check clears and before a board is built
    /// from a saved profile. Returns the approval line the one time it fires;
    /// `queue_repeat` also queues it for the next terminal, as a credential
    /// grant heard in delivery chatter is.
    pub fn approve_border_authority_if_due(&mut self, queue_repeat: bool) -> Option<String> {
        let BorderAuthority::Pending { ready_at_h } = self.border_authority else {
            return None;
        };
        if self.game_hours < ready_at_h {
            return None;
        }
        self.apply_border_authority_event(BorderAuthorityEvent::Approve)?;
        let base = self.base_country();
        if queue_repeat {
            self.career
                .unacknowledged_grants
                .push(format!("{GRANT_KEY_PREFIX}{}", base.to_ascii_lowercase()));
        }
        Some(approval_line(base))
    }

    /// Pay the fee and file the application. The caller checks
    /// [`border_authority_eligibility`] first. Returns the cash left, or
    /// `None` when the application could not be filed (nothing changed).
    pub fn apply_for_border_authority(&mut self) -> Option<f64> {
        if !border_authority_eligibility(self).0 {
            return None;
        }
        let ready_at_h = self.game_hours + BORDER_AUTHORITY_WAIT_DAYS * HOURS_PER_DAY;
        self.apply_border_authority_event(BorderAuthorityEvent::Apply { ready_at_h })?;
        self.spend(BORDER_AUTHORITY_FEE);
        Some(self.money())
    }

    /// The spoken day a pending application is approved, empty otherwise.
    pub fn border_authority_day_text(&self) -> String {
        match self.border_authority {
            BorderAuthority::Pending { ready_at_h } => {
                enforcement::calendar_day_text(self, ready_at_h)
            }
            _ => String::new(),
        }
    }
}

/// Whether this driver may apply for the other country's authority, and
/// what the application still needs, in the order the locked row speaks
/// them: the fee, a CDL not suspended, a record a carrier would not hold
/// back.
pub fn border_authority_eligibility(profile: &Profile) -> (bool, Vec<String>) {
    if profile.business_stage() != BusinessStage::OwnAuthority
        || profile.border_authority != BorderAuthority::NotHeld
    {
        return (false, Vec::new());
    }
    let mut reasons = Vec::new();
    if profile.money() < BORDER_AUTHORITY_FEE {
        reasons.push(format!(
            "Have {} dollars for the application.",
            fmt_grouped(BORDER_AUTHORITY_FEE, 0)
        ));
    }
    let game_hours = profile.game_hours;
    let record = &profile.driving_record;
    // Whole lines, so each is translated. A lifetime disqualification has no
    // day to name; the dated cases say the verb the record lines use.
    let licence = profile.home_words().licence();
    if record.lifetime_disqualified {
        reasons.push(match licence {
            Some(licence) => format!("Your {licence} is disqualified for life."),
            None => "Your CDL is disqualified for life.".to_string(),
        });
    } else if record.suspended(game_hours) {
        let clears = enforcement::clears_text(profile);
        let disqualified = enforcement::status_verb(record) == "disqualified";
        reasons.push(match (licence, disqualified) {
            (Some(licence), true) => format!("Your {licence} is disqualified until {clears}."),
            (Some(licence), false) => format!("Your {licence} is suspended until {clears}."),
            (None, true) => format!("Your CDL is disqualified until {clears}."),
            (None, false) => format!("Your CDL is suspended until {clears}."),
        });
    }
    if enforcement::record_over_review_floor(&profile.driving_record, game_hours) {
        reasons.push(format!(
            "Your record holds the application back until {}.",
            enforcement::record_review_clears_text(profile)
        ));
    }
    (reasons.is_empty(), reasons)
}
