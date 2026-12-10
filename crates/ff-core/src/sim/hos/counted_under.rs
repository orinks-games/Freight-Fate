//! Which hours rules the clock has been counting under, so a switch from
//! Relaxed to the full rules never puts the driver out of hours at once.
//!
//! Relaxed enforces driving hours and the break only, but the clock counts
//! the work day and the weekly ledger under every mode. A Relaxed driver
//! with a long week who switched to Realistic was out of weekly hours on
//! the next frame. The rule (director ruling, 2026-12-09): when a clock
//! that counted under Relaxed is first used under the full rules, the work
//! day and weekly hours start at that moment. Driving hours and the break
//! carry over, since Relaxed enforced them. Nothing is said.
//!
//! A save from before this field takes the mode in Settings at its first
//! load (`Unknown` to that mode, no reset): most alpha careers have been on
//! Relaxed since it became the default.

use super::clock::HosClock;
use super::cycle_limit;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CountedUnder {
    /// An older save: no record yet.
    #[default]
    Unknown,
    Relaxed,
    Full,
}

/// What the clock is used under: the mode in Settings when it is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CountedUnderEvent {
    UsedUnderRelaxed,
    UsedUnderFull,
}

impl CountedUnder {
    /// The next record, and whether the work day and weekly hours start
    /// over now.
    pub fn next(self, event: CountedUnderEvent) -> (Self, bool) {
        use CountedUnder as C;
        use CountedUnderEvent as E;
        match (self, event) {
            (C::Relaxed, E::UsedUnderFull) => (C::Full, true),
            (_, E::UsedUnderFull) => (C::Full, false),
            (_, E::UsedUnderRelaxed) => (C::Relaxed, false),
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            CountedUnder::Unknown => "unknown",
            CountedUnder::Relaxed => "relaxed",
            CountedUnder::Full => "realistic",
        }
    }

    pub fn from_key(key: Option<&str>) -> Self {
        match key {
            Some("relaxed") => CountedUnder::Relaxed,
            Some("realistic") => CountedUnder::Full,
            _ => CountedUnder::Unknown,
        }
    }
}

impl HosClock {
    /// Record the mode the clock is used under. Call it whenever the mode
    /// may have changed: each frame, at load, and from the settings row.
    /// Modes that enforce nothing leave the record as it is.
    pub fn observe_mode(&mut self, mode: &str) {
        let event = match mode {
            "realistic" => CountedUnderEvent::UsedUnderFull,
            "relaxed" => CountedUnderEvent::UsedUnderRelaxed,
            _ => return,
        };
        debug_assert_eq!(
            cycle_limit(mode).is_some(),
            event == CountedUnderEvent::UsedUnderFull
        );
        let (next, start_over) = self.counted_under.next(event);
        self.counted_under = next;
        if start_over {
            self.start_full_rules_fresh();
        }
    }

    /// The work day and weekly hours start now; driving hours and the
    /// break carry over.
    fn start_full_rules_fresh(&mut self) {
        self.duty_min = self.driving_min;
        self.shift_on_duty_min = self.driving_min;
        self.ca_on_duty_min = self.ca_driving_min;
        self.ca_elapsed_min = self.ca_driving_min;
        self.cycle_entries.clear();
        self.warned.retain(|key| {
            !["duty:", "shift:", "cycle:"]
                .iter()
                .any(|prefix| key.starts_with(prefix))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::CountedUnder as C;
    use super::CountedUnderEvent as E;
    use super::*;
    use crate::sim::hos::HosRules;

    #[test]
    fn transition_table() {
        let table = [
            (C::Unknown, E::UsedUnderRelaxed, C::Relaxed, false),
            (C::Unknown, E::UsedUnderFull, C::Full, false),
            (C::Relaxed, E::UsedUnderRelaxed, C::Relaxed, false),
            (C::Relaxed, E::UsedUnderFull, C::Full, true),
            (C::Full, E::UsedUnderFull, C::Full, false),
            (C::Full, E::UsedUnderRelaxed, C::Relaxed, false),
        ];
        for (from, event, to, reset) in table {
            assert_eq!(from.next(event), (to, reset), "{from:?} + {event:?}");
        }
        for state in [C::Unknown, C::Relaxed, C::Full] {
            assert_eq!(C::from_key(Some(state.key())), state);
        }
        assert_eq!(C::from_key(None), C::Unknown);
    }

    /// A long Relaxed week: 75 hours on the ledger and 15 hours since the
    /// last night, 6 of them driving.
    fn long_relaxed_week() -> HosClock {
        let mut c = HosClock::new();
        for _ in 0..7 {
            c.drive(9.0 * 60.0);
            c.on_duty(60.0);
            c.sleep();
        }
        c.drive(6.0 * 60.0);
        c.on_duty(9.0 * 60.0);
        c
    }

    #[test]
    fn a_realistic_career_with_no_field_keeps_its_weekly_hours() {
        let mut c = long_relaxed_week();
        let before = c.cycle_used_min();
        c.observe_mode("realistic");
        assert_eq!(c.counted_under, C::Full);
        assert_eq!(c.cycle_used_min(), before);
        assert!(c.in_violation("realistic"));
    }

    #[test]
    fn a_relaxed_career_with_no_field_switched_to_realistic_starts_fresh() {
        let mut c = long_relaxed_week();
        c.observe_mode("relaxed"); // the first load, under Relaxed
        assert!(!c.in_violation("relaxed"));
        c.observe_mode("realistic");
        assert!(!c.in_violation("realistic"), "{}", c.summary("realistic"));
        assert_eq!(c.cycle_used_min(), 0.0);
        assert_eq!(c.driving_min, 6.0 * 60.0, "driving hours carry over");
        assert_eq!(c.duty_min, 6.0 * 60.0);
        assert_eq!(
            c.summary("realistic"),
            "5 hours of driving left. Then a 10-hour rest."
        );
    }

    #[test]
    fn switching_back_and_forth() {
        let mut c = long_relaxed_week();
        c.observe_mode("realistic"); // an older save opened under Realistic
        assert!(c.in_violation("realistic"));
        c.observe_mode("relaxed");
        c.observe_mode("relaxed");
        assert_eq!(c.counted_under, C::Relaxed);
        c.observe_mode("realistic");
        assert!(!c.in_violation("realistic"));
        // Under the full rules from here, a second look changes nothing.
        c.drive(60.0);
        let used = c.cycle_used_min();
        c.observe_mode("realistic");
        assert_eq!(c.cycle_used_min(), used);
        // Off leaves the record alone.
        c.observe_mode("off");
        assert_eq!(c.counted_under, C::Full);
    }

    #[test]
    fn a_career_saved_mid_restart_resumes() {
        let mut c = HosClock::new();
        c.set_rules(HosRules::Us);
        c.drive(11.0 * 60.0);
        c.on_duty(60.0 * 60.0);
        c.observe_mode("realistic");
        c.sleeper(20.0 * 60.0);
        let left = c.restart_remaining_min();
        assert!(left > 0.0);
        let saved = HosClock::from_dict(&c.to_dict());
        assert_eq!(saved.counted_under, C::Full);
        let mut loaded = saved;
        loaded.observe_mode("realistic");
        assert_eq!(loaded.restart_remaining_min(), left);
        assert_eq!(loaded.cycle_used_min(), c.cycle_used_min());
        loaded.sleeper(left);
        assert!(loaded.restart_complete());
    }
}
