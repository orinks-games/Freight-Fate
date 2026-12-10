//! The hours-of-service countdown spoken while driving: which marks have
//! been crossed, and the one line a crossing earns.

use super::clock::{HosClock, HosLimit};
use super::hours_state::{HoursLeft, HoursLimit, HoursOwed};
use super::WARNING_THRESHOLDS_MIN;
use crate::pyfmt::fmt_f;

/// One hours notice spoken while driving. `urgent` marks a spent limit,
/// which interrupts speech; a countdown does not.
#[derive(Clone, Debug, PartialEq)]
pub struct HoursNotice {
    pub text: String,
    pub urgent: bool,
}

impl PartialEq<&str> for HoursNotice {
    fn eq(&self, other: &&str) -> bool {
        self.text == *other
    }
}

impl std::ops::Deref for HoursNotice {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

/// What clears a limit of `kind` under the rules in force, for the
/// countdown's "Then a 10-hour rest."
fn owed_for(clock: &HosClock, limit: HoursLimit) -> HoursOwed {
    match limit {
        HoursLimit::Break => HoursOwed::Break,
        HoursLimit::Weekly => HoursOwed::Restart {
            hours: (clock.restart_threshold_min() / 60.0).round() as i64,
        },
        HoursLimit::Driving | HoursLimit::WorkDay => HoursOwed::Rest {
            hours: clock.full_night(true).hours(),
        },
    }
}

impl HosClock {
    /// Speak the countdown again after a rest that did NOT reset the shift.
    ///
    /// Warnings fire once per threshold per shift -- correct while driving,
    /// but a long non-qualifying sleep (a pending sleeper split) left the
    /// marks in place, so the driver woke to silence and drove straight
    /// into a window violation with no countdown (owner, 2026-07-24).
    pub fn re_arm_warnings(&mut self) {
        self.warned.retain(|w| {
            !(w.starts_with("drive:")
                || w.starts_with("duty:")
                || w.starts_with("shift:")
                || w.starts_with("break:"))
        });
    }

    /// Newly crossed warning messages; each threshold fires once.
    ///
    /// Call this every frame while driving. Crossing several thresholds at
    /// once (a long menu action, say) speaks only the most urgent one, but
    /// marks them all so nothing fires late.
    pub fn check_warnings(&mut self, mode: &str) -> Vec<HoursNotice> {
        self.check_warnings_with(mode, &WARNING_THRESHOLDS_MIN, |_| false)
    }

    /// Whether a countdown mark in `marks` has been reached and not yet
    /// spent: the cheap question to ask before working out whether the
    /// drive fits.
    pub fn mark_due(&self, mode: &str, marks: &[f64]) -> bool {
        self.statuses(mode).iter().any(|s| {
            s.remaining_min > 0.0
                && marks.iter().any(|t| {
                    s.remaining_min <= *t
                        && !self
                            .warned
                            .contains(&format!("{}:{}", s.kind, fmt_f(*t, 0)))
                })
        })
    }

    /// [`Self::check_warnings`] speaking only at `marks` (a driving mode's
    /// own, out of [`WARNING_THRESHOLDS_MIN`]), and silent for a limit the
    /// drive will finish inside: `fits` answers that for the limit as it
    /// stands. A mark passed in silence is spent all the same. A violation
    /// always speaks.
    pub fn check_warnings_with(
        &mut self,
        mode: &str,
        marks: &[f64],
        mut fits: impl FnMut(&HosLimit) -> bool,
    ) -> Vec<HoursNotice> {
        let mut candidates: Vec<(i32, f64, HoursNotice)> = Vec::new();
        // Driving time and the duty window both end in the same 10-hour
        // sleep, so one countdown covers them: the nearer limit speaks, and
        // each mark it crosses is spent for the other too. Two countdowns
        // gave a long run six notices on the way to one sleep (player
        // report, 2026-10-17).
        let statuses = self.statuses(mode);
        let sleep_owner = statuses
            .iter()
            .filter(|s| s.kind == "drive" || s.kind == "duty")
            .fold(None::<&HosLimit>, |best, s| match best {
                Some(b) if b.remaining_min <= s.remaining_min => Some(b),
                _ => Some(s),
            })
            .map(|s| s.kind);
        for HosLimit {
            kind,
            remaining_min: rem,
            due,
        } in statuses
        {
            let limit_said = HoursLimit::from_kind(kind);
            let owed = owed_for(self, limit_said);
            if rem <= 0.0 {
                if self.safe_parking_grace == super::SafeParkingGrace::Active {
                    continue;
                }
                let key = format!("{kind}:violation");
                if !self.warned.contains(&key) {
                    self.warned.push(key);
                    for t in WARNING_THRESHOLDS_MIN {
                        // swallow the lead-up ones
                        let k = format!("{kind}:{}", fmt_f(t, 0));
                        if !self.warned.contains(&k) {
                            self.warned.push(k);
                        }
                    }
                    let priority = match kind {
                        "drive" => 0,
                        "duty" => 1,
                        "shift" => 1,
                        "break" => 2,
                        "cycle" => 3,
                        _ => 9,
                    };
                    candidates.push((
                        priority,
                        rem,
                        HoursNotice {
                            text: format!(
                                "{} Driving on risks fines at inspections.",
                                limit_said.spent_sentence(owed)
                            ),
                            urgent: true,
                        },
                    ));
                }
                continue;
            }
            let shares_sleep = kind == "drive" || kind == "duty";
            if shares_sleep && sleep_owner != Some(kind) {
                continue;
            }
            let crossed: Vec<f64> = marks
                .iter()
                .copied()
                .filter(|t| rem <= *t && !self.warned.contains(&format!("{kind}:{}", fmt_f(*t, 0))))
                .collect();
            if !crossed.is_empty() {
                let spent = if shares_sleep {
                    vec!["drive", "duty"]
                } else {
                    vec![kind]
                };
                for t in &crossed {
                    for spent_kind in &spent {
                        let key = format!("{spent_kind}:{}", fmt_f(*t, 0));
                        if !self.warned.contains(&key) {
                            self.warned.push(key);
                        }
                    }
                }
                let limit = HosLimit {
                    kind,
                    remaining_min: rem,
                    due,
                };
                if fits(&limit) {
                    continue;
                }
                // Named by the nearest mark the clock has actually reached, so
                // a jump past a driving mode's own mark still says how much
                // is left.
                let smallest = WARNING_THRESHOLDS_MIN
                    .iter()
                    .copied()
                    .chain(crossed.iter().copied())
                    .filter(|t| rem <= *t)
                    .fold(f64::INFINITY, f64::min);
                let said = HoursLeft {
                    limit: limit_said,
                    left_min: smallest,
                    owed,
                };
                candidates.push((
                    10,
                    rem,
                    HoursNotice {
                        text: said.left_sentence(),
                        urgent: false,
                    },
                ));
            }
        }
        if candidates.is_empty() {
            return Vec::new();
        }
        // Python's min over (priority, remaining) tuples: the first on a tie.
        let mut best = 0;
        for i in 1..candidates.len() {
            let (p, r, _) = &candidates[i];
            let (bp, br, _) = &candidates[best];
            if p < bp || (p == bp && r < br) {
                best = i;
            }
        }
        vec![candidates.swap_remove(best).2]
    }
}
