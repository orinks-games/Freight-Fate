//! The driver's approach to one customs booth. Warnings belong to the
//! current drive session. The receipt for a completed stop survives a save.

use super::trip::Trip;
use super::trip_models::BorderBooth;

pub const REMINDER_MI: f64 = 0.5;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum BoothApproach {
    #[default]
    Ahead,
    Noticed,
    Reminded,
    Stopped,
    Ran,
    Cleared,
}

#[derive(Clone, Copy, Debug)]
pub enum BoothEvent {
    Approach { ahead_mi: f64, notice_mi: f64 },
    SpeechPaused,
    Stop,
    Run,
    Clear,
}

impl BoothApproach {
    pub fn next(self, event: BoothEvent) -> Self {
        use BoothApproach::*;
        use BoothEvent::*;
        match (self, event) {
            (Ahead | Noticed, Approach { ahead_mi, .. })
                if ahead_mi > 0.0 && ahead_mi <= REMINDER_MI =>
            {
                Reminded
            }
            (
                Ahead,
                Approach {
                    ahead_mi,
                    notice_mi,
                },
            ) if ahead_mi > REMINDER_MI && ahead_mi <= notice_mi => Noticed,
            (Ahead | Noticed | Reminded, Run) => Ran,
            (Reminded, SpeechPaused) => Noticed,
            (Noticed, SpeechPaused) => Ahead,
            (Ahead | Noticed | Reminded | Ran, Stop) => Stopped,
            (Stopped, Clear) => Cleared,
            _ => self,
        }
    }

    pub fn approaching(self) -> bool {
        matches!(self, Self::Ahead | Self::Noticed | Self::Reminded)
    }

    pub fn awaiting_clearance(self) -> bool {
        matches!(self, Self::Stopped | Self::Ran)
    }
}

impl Trip {
    /// The nearest booth yet to be reached, in road order.
    pub fn next_booth_index(&self) -> Option<usize> {
        self.border_booths
            .iter()
            .enumerate()
            .filter(|(_, b)| b.at_mi >= self.position_mi && b.approach.approaching())
            .min_by(|(_, a), (_, b)| a.at_mi.total_cmp(&b.at_mi))
            .map(|(index, _)| index)
    }

    /// Update the booth on the route, even when the stop or the officer's
    /// menu holds a copy of it.
    pub fn update_booth(&mut self, booth: &BorderBooth, event: BoothEvent) {
        if let Some(current) = self.border_booths.iter_mut().find(|b| b.key == booth.key) {
            current.approach = current.approach.next(event);
        }
    }

    /// Give the driver actual braking time after the reminder. This is
    /// derived from the same state as the speech, including on resume.
    pub fn border_reminder_hold_mi(&self) -> Option<f64> {
        self.border_booths
            .iter()
            .find(|b| b.approach == BoothApproach::Reminded && self.position_mi < b.at_mi)
            .map(|b| b.at_mi)
    }
}

#[cfg(test)]
mod tests {
    use super::{BoothApproach::*, BoothEvent::*};

    #[test]
    fn customs_approach_transitions() {
        let approach = |ahead_mi| Approach {
            ahead_mi,
            notice_mi: 2.0,
        };
        for (before, event, expected) in [
            (Ahead, approach(2.1), Ahead),
            (Ahead, approach(2.0), Noticed),
            (Noticed, approach(0.6), Noticed),
            (Noticed, approach(0.5), Reminded),
            (Ahead, approach(0.1), Reminded),
            (Reminded, approach(0.1), Reminded),
            (Reminded, SpeechPaused, Noticed),
            (Noticed, SpeechPaused, Ahead),
            (Cleared, SpeechPaused, Cleared),
            (Ahead, approach(0.0), Ahead),
            (Ahead, Stop, Stopped),
            (Reminded, Stop, Stopped),
            (Reminded, Run, Ran),
            (Ran, Stop, Stopped),
            (Stopped, Clear, Cleared),
            (Cleared, approach(0.01), Cleared),
            (Cleared, Run, Cleared),
        ] {
            assert_eq!(before.next(event), expected, "{before:?} + {event:?}");
        }
    }
}
