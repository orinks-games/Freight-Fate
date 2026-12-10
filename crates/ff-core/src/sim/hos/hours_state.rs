//! What limits the driver next: one value every hours readout words itself
//! from.
//!
//! [`HosClock::hours_state`] works the answer out once from the clock, the
//! mode and the road ahead. C, Alt A, Alt S, Alt D, the summary, the
//! logbook and the countdown all say it with the same sentences
//! ([`HoursLeft::left_sentence`], [`HoursLimit::spent_sentence`]), so the
//! keys never disagree (director ruling, 2026-12-09).
//!
//! The clocks keep counting as before. Only the words change.

use super::clock::HosClock;
use super::{is_non_enforced, limits, SafeParkingGrace};

/// The limit that binds next. `WorkDay` covers every limit that the nightly
/// rest clears and that is not driving: the US 14-hour window, Alaska's 20
/// hours on duty, and both Canadian limits. They all end in the same rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoursLimit {
    Break,
    Driving,
    WorkDay,
    Weekly,
}

impl HoursLimit {
    /// The clock's own limit kind ("break", "drive", "duty", "shift",
    /// "cycle") as the player hears it.
    pub fn from_kind(kind: &str) -> Self {
        match kind {
            "break" => HoursLimit::Break,
            "drive" => HoursLimit::Driving,
            "cycle" => HoursLimit::Weekly,
            _ => HoursLimit::WorkDay,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            HoursLimit::Break => "break",
            HoursLimit::Driving => "driving",
            HoursLimit::WorkDay => "work_day",
            HoursLimit::Weekly => "weekly",
        }
    }

    /// The two sentences for a spent limit: "Out of driving hours. Take a
    /// 10-hour rest." The first alone is the quiet form.
    pub fn spent_sentence(self, owed: HoursOwed) -> String {
        match self {
            HoursLimit::Break => {
                "30-minute break overdue. Take it at the next rest stop.".to_string()
            }
            HoursLimit::Driving => format!("Out of driving hours. Take {}.", owed.noun()),
            HoursLimit::WorkDay => format!("Your work day is over. Take {}.", owed.noun()),
            HoursLimit::Weekly => format!("Weekly hours used up. Take {}.", owed.noun()),
        }
    }

    /// The first sentence of [`Self::spent_sentence`], for quiet speech.
    pub fn spent_lead(self) -> &'static str {
        match self {
            HoursLimit::Break => "30-minute break overdue.",
            HoursLimit::Driving => "Out of driving hours.",
            HoursLimit::WorkDay => "Your work day is over.",
            HoursLimit::Weekly => "Weekly hours used up.",
        }
    }
}

/// What clears the binding limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoursOwed {
    Break,
    Rest { hours: i64 },
    Restart { hours: i64 },
}

impl HoursOwed {
    /// "a 10-hour rest", "an 8-hour rest", "a 34-hour restart", "a 30-minute
    /// break".
    pub fn noun(self) -> String {
        match self {
            HoursOwed::Break => "a 30-minute break".to_string(),
            // Whole phrases, one per article, so a translation finds the
            // number in a hole of its own and the words in the template.
            HoursOwed::Rest { hours } if takes_an(hours) => format!("an {hours}-hour rest"),
            HoursOwed::Rest { hours } => format!("a {hours}-hour rest"),
            HoursOwed::Restart { hours } if takes_an(hours) => format!("an {hours}-hour restart"),
            HoursOwed::Restart { hours } => format!("a {hours}-hour restart"),
        }
    }

    pub fn key(self) -> String {
        match self {
            HoursOwed::Break => "break".to_string(),
            HoursOwed::Rest { hours } => format!("rest_{hours}"),
            HoursOwed::Restart { hours } => format!("restart_{hours}"),
        }
    }
}

/// "an" before a number said with a vowel sound (8, 11, 18, 80), else "a".
fn takes_an(hours: i64) -> bool {
    matches!(hours, 8 | 11 | 18 | 80..=89)
}

/// One limit with time still on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoursLeft {
    pub limit: HoursLimit,
    pub left_min: f64,
    pub owed: HoursOwed,
}

impl HoursLeft {
    /// "3 hours 20 minutes of driving left. Then a 10-hour rest." The first
    /// sentence alone is the quiet form ([`Self::left_lead`]).
    pub fn left_sentence(&self) -> String {
        match self.owed {
            HoursOwed::Break => self.left_lead(),
            owed => format!("{} Then {}.", self.left_lead(), owed.noun()),
        }
    }

    pub fn left_lead(&self) -> String {
        let t = hours_text(self.left_min);
        match self.limit {
            HoursLimit::Break => format!("30-minute break due in {t}."),
            HoursLimit::Driving => format!("{t} of driving left."),
            HoursLimit::WorkDay => format!("{t} left in your work day."),
            HoursLimit::Weekly => format!("Weekly hours: {t} left."),
        }
    }
}

/// What limits the driver next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HoursState {
    /// Hours of service are off.
    NotEnforced,
    /// A personal road trip, off duty: the clock does not run against the
    /// driver. The clock cannot see the trip, so the game sets this one.
    Paused,
    /// Time is left. When the break binds, `after_break` is the limit that
    /// ends the day after it.
    CanDrive {
        next: HoursLeft,
        after_break: Option<HoursLeft>,
    },
    /// A limit is spent. `grace` is safe-parking grace: the driver may
    /// still roll to the nearest rest stop. With the break spent,
    /// `after_break` is the driving left once it is taken.
    OutOfHours {
        limit: HoursLimit,
        owed: HoursOwed,
        grace: bool,
        after_break: Option<HoursLeft>,
    },
}

impl HoursState {
    pub fn key(&self) -> &'static str {
        match self {
            HoursState::NotEnforced => "not_enforced",
            HoursState::Paused => "paused",
            HoursState::CanDrive { .. } => "can_drive",
            HoursState::OutOfHours { .. } => "out_of_hours",
        }
    }

    /// The agent server's status line: `hours=can_drive limit=driving
    /// left=200 owed=rest_10`.
    pub fn status_text(&self) -> String {
        match self {
            HoursState::NotEnforced | HoursState::Paused => format!("hours={}", self.key()),
            HoursState::CanDrive { next, .. } => format!(
                "hours=can_drive limit={} left={:.0} owed={}",
                next.limit.key(),
                next.left_min.max(0.0),
                next.owed.key()
            ),
            HoursState::OutOfHours {
                limit, owed, grace, ..
            } => format!(
                "hours=out_of_hours limit={} owed={} grace={grace}",
                limit.key(),
                owed.key()
            ),
        }
    }
}

/// A time left as an hours readout says it: hours and minutes, rounded down
/// to 5 minutes so time left is never over-stated; whole minutes under 10
/// (director ruling Q1, 2026-12-09). Never "0 minutes": anything left under
/// a minute is "1 minute", since a spent limit has its own sentence.
pub fn hours_text(minutes: f64) -> String {
    let minutes = if minutes.is_finite() {
        minutes.max(0.0)
    } else {
        0.0
    };
    let whole = minutes.floor() as i64;
    if whole < 10 {
        let whole = whole.max(1);
        return if whole == 1 {
            "1 minute".to_string()
        } else {
            format!("{whole} minutes")
        };
    }
    let rounded = whole - whole % 5;
    let (h, m) = (rounded / 60, rounded % 60);
    // Whole phrases with the numbers in holes of their own, so a translation
    // finds each in the catalog in one step.
    match (h, m) {
        (1, 0) => "1 hour".to_string(),
        (h, 0) => format!("{h} hours"),
        (0, m) => format!("{m} minutes"),
        (1, m) => format!("1 hour {m} minutes"),
        (h, m) => format!("{h} hours {m} minutes"),
    }
}

impl HosClock {
    /// What limits the driver next, under `mode`, with the road ahead
    /// staying in Canada or not. On a Canadian road that enters the United
    /// States the nearer of the two rule sets' limits binds (ruling Q3).
    pub fn hours_state(&self, mode: &str, road_ahead_stays_in_canada: bool) -> HoursState {
        if is_non_enforced(mode) || limits(mode).is_none() {
            return HoursState::NotEnforced;
        }
        let rest = HoursOwed::Rest {
            hours: self.full_night(road_ahead_stays_in_canada).hours(),
        };
        let restart = HoursOwed::Restart {
            hours: (self.restart_threshold_min() / 60.0).round() as i64,
        };
        let owed_for = |limit: HoursLimit| match limit {
            HoursLimit::Break => HoursOwed::Break,
            HoursLimit::Driving | HoursLimit::WorkDay => rest,
            HoursLimit::Weekly => restart,
        };
        let statuses = self.statuses_ahead(mode, road_ahead_stays_in_canada);
        let blown = |limit: HoursLimit| {
            statuses
                .iter()
                .any(|s| HoursLimit::from_kind(s.kind) == limit && s.remaining_min <= 0.0)
        };
        // A sleep limit: the nearest one the nightly rest or the restart
        // clears, the break left out.
        let nearest_sleep = || {
            statuses
                .iter()
                .filter(|s| s.kind != "break")
                .min_by(|a, b| a.remaining_min.total_cmp(&b.remaining_min))
                .map(|s| {
                    let limit = HoursLimit::from_kind(s.kind);
                    HoursLeft {
                        limit,
                        left_min: s.remaining_min,
                        owed: owed_for(limit),
                    }
                })
        };
        let grace = self.safe_parking_grace == SafeParkingGrace::Active;
        // Weekly hours used up lead: the nightly rest does not clear them.
        for limit in [HoursLimit::Weekly, HoursLimit::Driving, HoursLimit::WorkDay] {
            if blown(limit) {
                return HoursState::OutOfHours {
                    limit,
                    owed: owed_for(limit),
                    grace,
                    after_break: None,
                };
            }
        }
        if blown(HoursLimit::Break) {
            return HoursState::OutOfHours {
                limit: HoursLimit::Break,
                owed: HoursOwed::Break,
                grace,
                after_break: nearest_sleep(),
            };
        }
        let Some(nearest) = statuses
            .iter()
            .min_by(|a, b| a.remaining_min.total_cmp(&b.remaining_min))
        else {
            return HoursState::NotEnforced;
        };
        let limit = HoursLimit::from_kind(nearest.kind);
        let next = HoursLeft {
            limit,
            left_min: nearest.remaining_min,
            owed: owed_for(limit),
        };
        let after_break = if limit == HoursLimit::Break {
            nearest_sleep()
        } else {
            None
        };
        HoursState::CanDrive { next, after_break }
    }

    /// "Weekly hours: 16 hours left. A 34-hour restart resets them." under
    /// the full rules, when a day or less is left and another limit binds
    /// first; None otherwise.
    pub fn weekly_note(&self, mode: &str, state: &HoursState) -> Option<String> {
        let binds_weekly = matches!(
            state,
            HoursState::CanDrive {
                next: HoursLeft {
                    limit: HoursLimit::Weekly,
                    ..
                },
                ..
            } | HoursState::OutOfHours {
                limit: HoursLimit::Weekly,
                ..
            }
        );
        if binds_weekly || !matches!(state, HoursState::CanDrive { .. }) {
            return None;
        }
        let left = self
            .cycle_remaining_min(mode)
            .filter(|left| *left <= super::CYCLE_SPEAK_MIN && *left > 0.0)?;
        let hours = (self.restart_threshold_min() / 60.0).round() as i64;
        Some(format!(
            "Weekly hours: {} left. A {hours}-hour restart resets them.",
            hours_text(left),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_text_rounds_down_to_five_minutes() {
        let cases = [
            (0.0, "1 minute"),
            (0.4, "1 minute"),
            (1.0, "1 minute"),
            (7.9, "7 minutes"),
            (10.0, "10 minutes"),
            (14.9, "10 minutes"),
            (45.0, "45 minutes"),
            (60.0, "1 hour"),
            (64.0, "1 hour"),
            (65.0, "1 hour 5 minutes"),
            (200.0, "3 hours 20 minutes"),
            (660.0, "11 hours"),
            (16.0 * 60.0 + 2.0, "16 hours"),
        ];
        for (minutes, said) in cases {
            assert_eq!(hours_text(minutes), said, "{minutes} minutes");
        }
    }

    #[test]
    fn the_rest_takes_its_article() {
        assert_eq!(HoursOwed::Rest { hours: 8 }.noun(), "an 8-hour rest");
        assert_eq!(HoursOwed::Rest { hours: 10 }.noun(), "a 10-hour rest");
        assert_eq!(HoursOwed::Restart { hours: 34 }.noun(), "a 34-hour restart");
        assert_eq!(HoursOwed::Restart { hours: 36 }.noun(), "a 36-hour restart");
    }

    #[test]
    fn one_sentence_per_limit() {
        let rest = HoursOwed::Rest { hours: 10 };
        let left = |limit, owed| HoursLeft {
            limit,
            left_min: 200.0,
            owed,
        };
        assert_eq!(
            left(HoursLimit::Break, HoursOwed::Break).left_sentence(),
            "30-minute break due in 3 hours 20 minutes."
        );
        assert_eq!(
            left(HoursLimit::Driving, rest).left_sentence(),
            "3 hours 20 minutes of driving left. Then a 10-hour rest."
        );
        assert_eq!(
            left(HoursLimit::WorkDay, HoursOwed::Rest { hours: 8 }).left_sentence(),
            "3 hours 20 minutes left in your work day. Then an 8-hour rest."
        );
        assert_eq!(
            left(HoursLimit::Weekly, HoursOwed::Restart { hours: 34 }).left_sentence(),
            "Weekly hours: 3 hours 20 minutes left. Then a 34-hour restart."
        );
        assert_eq!(
            HoursLimit::Driving.spent_sentence(rest),
            "Out of driving hours. Take a 10-hour rest."
        );
        assert_eq!(
            HoursLimit::WorkDay.spent_sentence(rest),
            "Your work day is over. Take a 10-hour rest."
        );
        assert_eq!(
            HoursLimit::Weekly.spent_sentence(HoursOwed::Restart { hours: 34 }),
            "Weekly hours used up. Take a 34-hour restart."
        );
        assert_eq!(
            HoursLimit::Break.spent_sentence(HoursOwed::Break),
            "30-minute break overdue. Take it at the next rest stop."
        );
    }
}
