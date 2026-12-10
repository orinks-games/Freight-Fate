//! The spoken hours readouts: C, Alt A, Alt S, Alt D, the summary, the
//! logbook list and the stop details note.
//!
//! Each one words [`HosClock::hours_state`] with the shared sentences of
//! `hours_state`, so they never disagree. Under Relaxed none of them names
//! on-duty time, the work day or weekly hours: Relaxed enforces neither
//! (Orinks, 2026-12-09).

use super::clock::HosClock;
use super::hours_state::{hours_text, HoursLeft, HoursLimit, HoursOwed, HoursState};
use super::{cycle_limit, enforces_shift_window, limits, HosRules, SafeParkingGrace};

/// Said when hours of service are off.
pub const HOURS_OFF: &str = "Hours of service off.";

/// Said under safe-parking grace (ruling Q5).
pub const GRACE_LINE: &str = "You may drive to the nearest rest stop to park.";

impl HosClock {
    /// The rule-set lead outside the lower 48: "Canadian hours rules."
    fn rules_lead(&self) -> Option<&'static str> {
        match self.rules {
            HosRules::Us => None,
            HosRules::Alaska => Some("Alaska hours rules."),
            HosRules::CanadaSouth60 => Some("Canadian hours rules."),
            HosRules::CanadaNorth60 => Some("North of 60 hours rules."),
        }
    }

    /// The lead for an answer on the road ahead: the US rules where their
    /// counts decide on a Canadian road into the United States, so a
    /// 30-minute break or a 10-hour rest is never said under a Canadian
    /// lead (ruling Q3).
    fn rules_lead_ahead(
        &self,
        mode: &str,
        state: &HoursState,
        road_ahead_stays_in_canada: bool,
    ) -> Option<&'static str> {
        self.us_lead(mode, state, road_ahead_stays_in_canada)
            .or(self.rules_lead())
    }

    /// "US hours rules." where the US counts decide `state` on a Canadian
    /// road into the United States; the keys that name no rule set
    /// otherwise lead with it then.
    fn us_lead(
        &self,
        mode: &str,
        state: &HoursState,
        road_ahead_stays_in_canada: bool,
    ) -> Option<&'static str> {
        (self.rules.is_canadian() && !road_ahead_stays_in_canada && self.us_binds(mode, state))
            .then_some("US hours rules.")
    }

    /// Whether the US counts decide `state`: the break is a US rule, and
    /// otherwise the nearer of the two sets' limits wins.
    fn us_binds(&self, mode: &str, state: &HoursState) -> bool {
        let limit = match state {
            HoursState::CanDrive { next, .. } => next.limit,
            HoursState::OutOfHours { limit, .. } => *limit,
            _ => return false,
        };
        if limit == HoursLimit::Break {
            return true;
        }
        let least = |limits: Vec<super::clock::HosLimit>| {
            limits
                .into_iter()
                .map(|l| l.remaining_min)
                .fold(f64::INFINITY, f64::min)
        };
        least(self.us_statuses(mode)) < least(self.statuses(mode))
    }

    /// A split rest under way, where it is spoken: under US and Alaska
    /// rules, and under Canadian rules once the road ahead enters the
    /// United States, since the split is a US rule.
    fn split_said(&self, road_ahead_stays_in_canada: bool) -> Option<&'static str> {
        if self.rules.is_canadian() && road_ahead_stays_in_canada {
            None
        } else {
            self.split_pending_summary()
        }
    }

    /// A split rest under way where it is spoken on its own: under US and
    /// Alaska rules. Under Canadian rules the split is a US rule, said only
    /// when the road ahead enters the United States.
    pub fn split_pending_spoken(&self) -> Option<&'static str> {
        self.split_said(true)
    }

    /// The answer to "what ends my day", in full: the sentences Alt D and
    /// the summary share. `place` adds where a restart can be taken.
    fn state_sentences(&self, mode: &str, state: &HoursState, place: bool) -> Vec<String> {
        let mut out = Vec::new();
        match state {
            HoursState::NotEnforced => out.push(HOURS_OFF.to_string()),
            HoursState::Paused => {
                out.push("Personal road trip, hours of service paused.".to_string())
            }
            HoursState::CanDrive { next, after_break } => {
                out.push(next.left_sentence());
                if let Some(after) = after_break {
                    out.push(after.left_sentence());
                }
            }
            HoursState::OutOfHours {
                limit,
                owed,
                grace,
                after_break,
            } => {
                let mut spent = limit.spent_sentence(*owed);
                if let (true, HoursLimit::Weekly, HoursOwed::Restart { hours }) =
                    (place, *limit, *owed)
                {
                    spent = format!(
                        "Weekly hours used up. Take a {hours}-hour restart at a terminal or a \
                         stop with parking."
                    );
                }
                out.push(spent);
                if let Some(after) = after_break {
                    out.push(after.left_sentence());
                }
                if *grace {
                    out.push(GRACE_LINE.to_string());
                }
            }
        }
        if let Some(note) = self.weekly_note(mode, state) {
            out.push(note);
        }
        out
    }

    /// The whole picture, for the Tab report, the status menu, the ELD app,
    /// the dispatch call and the career stats: Alt D's answer, with the
    /// rule-set lead outside the lower 48 and a split rest under way.
    pub fn summary(&self, mode: &str) -> String {
        self.summary_ahead(mode, true)
    }

    /// [`Self::summary`] with the road ahead: on a Canadian road that
    /// enters the United States the nearer limit of the two rule sets
    /// binds (ruling Q3).
    pub fn summary_ahead(&self, mode: &str, road_ahead_stays_in_canada: bool) -> String {
        let state = self.hours_state(mode, road_ahead_stays_in_canada);
        let mut parts = Vec::new();
        if !matches!(state, HoursState::NotEnforced) {
            parts.extend(
                self.rules_lead_ahead(mode, &state, road_ahead_stays_in_canada)
                    .map(str::to_string),
            );
        }
        parts.extend(self.state_sentences(mode, &state, true));
        if !matches!(state, HoursState::NotEnforced) {
            parts.extend(
                self.split_said(road_ahead_stays_in_canada)
                    .map(str::to_string),
            );
        }
        parts.join(" ")
    }

    /// C: the nearest limit, after the clock and the deadline. Standard
    /// speech says both sentences, quiet the first alone.
    pub fn clock_clause(
        &self,
        mode: &str,
        road_ahead_stays_in_canada: bool,
        terse: bool,
    ) -> String {
        let state = self.hours_state(mode, road_ahead_stays_in_canada);
        let clause = match &state {
            HoursState::NotEnforced | HoursState::Paused => return String::new(),
            HoursState::CanDrive { next, .. } => {
                if terse {
                    next.left_lead()
                } else {
                    next.left_sentence()
                }
            }
            HoursState::OutOfHours { limit, owed, .. } => {
                if terse {
                    limit.spent_lead().to_string()
                } else {
                    limit.spent_sentence(*owed)
                }
            }
        };
        match self.us_lead(mode, &state, road_ahead_stays_in_canada) {
            Some(lead) if !terse => format!("{lead} {clause}"),
            _ => clause,
        }
    }

    /// Alt D: what ends this day, and what clears it.
    pub fn drive_time_summary(
        &self,
        mode: &str,
        road_ahead_stays_in_canada: bool,
        terse: bool,
    ) -> String {
        let state = self.hours_state(mode, road_ahead_stays_in_canada);
        if terse {
            let mut out = match &state {
                HoursState::NotEnforced => HOURS_OFF.to_string(),
                HoursState::Paused => "Personal road trip, hours of service paused.".to_string(),
                HoursState::CanDrive { next, .. } => next.left_lead(),
                HoursState::OutOfHours { limit, .. } => limit.spent_lead().to_string(),
            };
            if let Some(note) = self.weekly_note(mode, &state) {
                out = format!("{out} {note}");
            }
            return out;
        }
        let mut parts: Vec<String> = self
            .us_lead(mode, &state, road_ahead_stays_in_canada)
            .map(str::to_string)
            .into_iter()
            .collect();
        parts.extend(self.state_sentences(mode, &state, true));
        if matches!(state, HoursState::CanDrive { .. }) {
            parts.extend(
                self.split_said(road_ahead_stays_in_canada)
                    .map(str::to_string),
            );
        }
        parts.join(" ")
    }

    /// Alt S: the 30-minute break.
    pub fn break_summary(
        &self,
        mode: &str,
        road_ahead_stays_in_canada: bool,
        terse: bool,
    ) -> String {
        let text = self.break_summary_here(mode, road_ahead_stays_in_canada, terse);
        let state = self.hours_state(mode, road_ahead_stays_in_canada);
        match self.us_lead(mode, &state, road_ahead_stays_in_canada) {
            Some(lead) if !terse => format!("{lead} {text}"),
            _ => text,
        }
    }

    fn break_summary_here(
        &self,
        mode: &str,
        road_ahead_stays_in_canada: bool,
        terse: bool,
    ) -> String {
        let state = self.hours_state(mode, road_ahead_stays_in_canada);
        match state {
            HoursState::NotEnforced => return HOURS_OFF.to_string(),
            HoursState::Paused => {
                return "Personal road trip, hours of service paused.".to_string()
            }
            HoursState::OutOfHours { limit, owed, .. } => {
                return if terse {
                    limit.spent_lead().to_string()
                } else {
                    limit.spent_sentence(owed)
                };
            }
            HoursState::CanDrive { .. } => {}
        }
        let us_break =
            self.rules == HosRules::Us || (self.rules.is_canadian() && !road_ahead_stays_in_canada);
        if !us_break {
            return match self.rules {
                HosRules::Alaska => {
                    "No 30-minute break is required under Alaska hours rules.".to_string()
                }
                _ => "No 30-minute break is required under Canadian hours rules.".to_string(),
            };
        }
        if self.break_waived {
            return "No 30-minute break is required with cattle aboard.".to_string();
        }
        let HoursState::CanDrive { next, .. } = state else {
            unreachable!("handled above")
        };
        if next.limit == HoursLimit::Break {
            return next.left_lead();
        }
        format!("No break needed before {}.", next.owed.noun_possessive())
    }

    /// Alt A: what is behind you. Driven time since the last rest; under
    /// the full rules also how long the work day has run (ruling Q7).
    pub fn wheel_time_summary(&self, mode: &str, terse: bool) -> String {
        self.wheel_time_summary_ahead(mode, true, terse)
    }

    /// [`Self::wheel_time_summary`] with the road ahead: where the US
    /// counts decide on a Canadian road into the United States, the US
    /// time driven, led "US hours rules.", so it agrees with C and Alt D.
    pub fn wheel_time_summary_ahead(
        &self,
        mode: &str,
        road_ahead_stays_in_canada: bool,
        terse: bool,
    ) -> String {
        let state = self.hours_state(mode, road_ahead_stays_in_canada);
        let us_lead = self.us_lead(mode, &state, road_ahead_stays_in_canada);
        let (driven_min, day_min) = match self.non_us_limits().filter(|_| us_lead.is_none()) {
            Some(rule) => (
                rule.drive_used,
                rule.shift_limit.map_or(rule.duty_used, |_| rule.shift_used),
            ),
            None => (self.driving_min, self.duty_min),
        };
        let lead = if driven_min <= 0.0 {
            "No driving since your last rest.".to_string()
        } else if terse || enforces_shift_window(mode) {
            format!("{} driven.", hours_text(driven_min))
        } else {
            format!("{} driven since your last rest.", hours_text(driven_min))
        };
        let mut parts: Vec<String> = us_lead.map(str::to_string).into_iter().collect();
        parts.push(lead);
        match state {
            HoursState::NotEnforced => parts.push(HOURS_OFF.to_string()),
            HoursState::OutOfHours { limit, grace, .. } => {
                parts.push(limit.spent_lead().to_string());
                if grace && !terse {
                    parts.push(GRACE_LINE.to_string());
                }
            }
            HoursState::CanDrive { .. } | HoursState::Paused => {
                if !terse && enforces_shift_window(mode) && day_min > 0.0 {
                    parts.push(format!(
                        "Your work day started {} ago.",
                        hours_text(day_min)
                    ));
                }
            }
        }
        parts.join(" ")
    }

    /// The logbook's list, one limit per line. Under the full rules it
    /// always reads the work day and weekly hours (ruling Q6). Enforcement
    /// off and a spent limit stay one line each.
    pub fn summary_lines(&self, mode: &str) -> Vec<String> {
        let state = self.hours_state(mode, true);
        if matches!(
            state,
            HoursState::NotEnforced | HoursState::OutOfHours { .. }
        ) {
            return vec![self.summary(mode)];
        }
        let mut lines: Vec<String> = self.rules_lead().map(str::to_string).into_iter().collect();
        let (drive_left, day_left) = match self.non_us_limits() {
            Some(rule) => (
                rule.drive_limit - rule.drive_used,
                match rule.shift_limit {
                    Some(shift) => (shift - rule.shift_used).min(rule.duty_limit - rule.duty_used),
                    None => rule.duty_limit - rule.duty_used,
                },
            ),
            None => {
                let (drive_limit, duty_limit, _) = limits(mode).expect("enforced");
                (drive_limit - self.driving_min, duty_limit - self.duty_min)
            }
        };
        lines.push(format!("Driving left: {}.", hours_text(drive_left)));
        if self.rules == HosRules::Us && !self.break_waived {
            let (_, _, break_after) = limits(mode).expect("enforced");
            let break_left = break_after - self.since_break_min;
            lines.push(if break_left <= 0.0 {
                "30-minute break overdue.".to_string()
            } else {
                format!("30-minute break due in {}.", hours_text(break_left))
            });
        }
        if enforces_shift_window(mode) {
            lines.push(format!("Work day ends in {}.", hours_text(day_left)));
        }
        if let (Some(limit), Some(left)) =
            (self.cycle_limit_hours(mode), self.cycle_remaining_min(mode))
        {
            let used = self.cycle_used_min_within(self.cycle_window_min());
            lines.push(format!(
                "Weekly hours: {} of {limit} hours used, {} left.",
                whole_hours_text(used),
                hours_text(left.max(0.0)),
            ));
        }
        lines.extend(self.split_said(true).map(str::to_string));
        if self.safe_parking_grace == SafeParkingGrace::Active {
            lines.push(GRACE_LINE.to_string());
        }
        lines
    }

    /// The weekly limit in whole hours under the full rules (70 or 80).
    fn cycle_limit_hours(&self, mode: &str) -> Option<i64> {
        cycle_limit(mode)?;
        let limit_min = match self.non_us_limits() {
            Some(rule) => rule.cycle_limit,
            None => super::CYCLE_LIMIT_MIN,
        };
        Some((limit_min / 60.0).round() as i64)
    }

    /// The stop details note: whether the driver would reach the stop
    /// before the limit that matters, or how long after it. Empty with
    /// enforcement off or a limit spent.
    pub fn arrival_note(&self, mode: &str, eta_min: f64) -> String {
        let HoursState::CanDrive { next, .. } = self.hours_state(mode, true) else {
            return String::new();
        };
        let HoursLeft {
            limit, left_min, ..
        } = next;
        let (before, after) = match limit {
            HoursLimit::Break => (
                "your 30-minute break is due",
                "Your 30-minute break comes due",
            ),
            HoursLimit::Driving => ("your driving hours run out", "Your driving hours run out"),
            HoursLimit::WorkDay => ("your work day ends", "Your work day ends"),
            HoursLimit::Weekly => ("your weekly hours run out", "Your weekly hours run out"),
        };
        if eta_min < left_min {
            return format!(" You would arrive before {before}.");
        }
        format!(
            " {after} about {} before you would reach it.",
            hours_text(eta_min - left_min)
        )
    }
}

impl HoursOwed {
    /// "your 10-hour rest", for "No break needed before ...".
    pub fn noun_possessive(self) -> String {
        match self {
            HoursOwed::Break => "your 30-minute break".to_string(),
            HoursOwed::Rest { hours } => format!("your {hours}-hour rest"),
            HoursOwed::Restart { hours } => format!("your {hours}-hour restart"),
        }
    }
}

/// "54" for whole hours used, else the readout form: "54 of 70 hours used"
/// reads better than "54 hours of 70 hours used".
fn whole_hours_text(minutes: f64) -> String {
    let text = hours_text(minutes.max(0.0));
    match text.strip_suffix(" hours") {
        Some(whole) if !whole.contains(' ') => whole.to_string(),
        _ => match text.as_str() {
            "1 hour" => "1".to_string(),
            _ if minutes < 1.0 => "0".to_string(),
            _ => text,
        },
    }
}
