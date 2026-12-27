//! Where one place's live weather checks stand, as one state machine.
//!
//! The provider used to spread this over four collections that travelled
//! together: when the place last failed, whether a check was in flight,
//! whether a stale stretch had been logged, and the failure last logged.
//! [`LiveCheck`] holds the same facts for one request key, and
//! [`LiveCheck::next`] is the only place they change. The rules are the
//! ones the provider always had, with one addition: a server that asked
//! for a long pause is not asked again before it ends.

use super::retry::SERVER_WAIT_CAP_S;
use super::RETRY_AFTER_S;

/// How the last finished check for a place ended.
#[derive(Debug, Clone, PartialEq)]
pub enum CheckEnd {
    /// No check has finished for this place.
    None,
    /// A usable observation landed in the cache.
    Answered,
    /// The newest observation was past the live age but inside the outage
    /// hold; it serves as last-known live weather. The stale stretch is
    /// logged.
    Held,
    /// The service answered with an observation too old to stand for now,
    /// at this time on the provider's clock. The stale stretch is logged.
    TooOld { at: f64 },
    /// The check failed after its retries.
    Failed {
        /// When, on the provider's clock.
        at: f64,
        /// No new check before this.
        retry_at: f64,
        /// The reason, as logged.
        reason: String,
        /// Whether a stale stretch was already logged before the failure,
        /// so a stale reading after it is not logged again.
        stale_noted: bool,
    },
}

impl CheckEnd {
    /// When the place last failed (a too-old reading counts), if it did.
    pub fn failed_at(&self) -> Option<f64> {
        match self {
            CheckEnd::TooOld { at } | CheckEnd::Failed { at, .. } => Some(*at),
            _ => None,
        }
    }

    fn stale_noted(&self) -> bool {
        match self {
            CheckEnd::Held | CheckEnd::TooOld { .. } => true,
            CheckEnd::Failed { stale_noted, .. } => *stale_noted,
            _ => false,
        }
    }
}

/// One place's live weather check: idle or running, and how the last one
/// ended.
#[derive(Debug, Clone, PartialEq)]
pub enum LiveCheck {
    /// No check running.
    Idle(CheckEnd),
    /// A check is running; the last one ended so.
    Running(CheckEnd),
}

impl Default for LiveCheck {
    fn default() -> Self {
        LiveCheck::Idle(CheckEnd::None)
    }
}

/// What moves a [`LiveCheck`].
#[derive(Debug, Clone, PartialEq)]
pub enum CheckEvent {
    /// A check started.
    Start,
    /// The check cached a usable observation.
    Answered,
    /// The check cached an old observation inside the outage hold.
    Held,
    /// The service answered with an observation too old to use.
    TooOld { now: f64 },
    /// The check failed after its retries. `server_wait_s` is a pause the
    /// server asked for that the check did not wait out.
    Failed {
        now: f64,
        reason: String,
        server_wait_s: Option<f64>,
    },
    /// Another key for the same place has a fresh observation; this key
    /// serves it.
    ServedByAnother,
}

/// What a transition asks the provider to log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckNote {
    /// Nothing new to log.
    Quiet,
    /// The first note of a stale stretch.
    StaleStarted,
    /// A failure with a reason not logged in this stretch.
    NewFailure,
}

impl LiveCheck {
    /// The state after `event`, and what to log about it.
    pub fn next(&self, event: CheckEvent) -> (LiveCheck, CheckNote) {
        let last = self.last().clone();
        match event {
            CheckEvent::Start => (LiveCheck::Running(last), CheckNote::Quiet),
            CheckEvent::Answered | CheckEvent::ServedByAnother => {
                (LiveCheck::Idle(CheckEnd::Answered), CheckNote::Quiet)
            }
            CheckEvent::Held => {
                let note = if last.stale_noted() {
                    CheckNote::Quiet
                } else {
                    CheckNote::StaleStarted
                };
                (LiveCheck::Idle(CheckEnd::Held), note)
            }
            CheckEvent::TooOld { now } => {
                let note = if last.stale_noted() {
                    CheckNote::Quiet
                } else {
                    CheckNote::StaleStarted
                };
                (LiveCheck::Idle(CheckEnd::TooOld { at: now }), note)
            }
            CheckEvent::Failed {
                now,
                reason,
                server_wait_s,
            } => {
                let repeat =
                    matches!(&last, CheckEnd::Failed { reason: old, .. } if *old == reason);
                let wait = server_wait_s
                    .map_or(RETRY_AFTER_S, |asked| asked.min(SERVER_WAIT_CAP_S))
                    .max(RETRY_AFTER_S);
                let state = LiveCheck::Idle(CheckEnd::Failed {
                    at: now,
                    retry_at: now + wait,
                    reason,
                    stale_noted: last.stale_noted(),
                });
                let note = if repeat {
                    CheckNote::Quiet
                } else {
                    CheckNote::NewFailure
                };
                (state, note)
            }
        }
    }

    /// How the last finished check ended.
    pub fn last(&self) -> &CheckEnd {
        match self {
            LiveCheck::Idle(end) | LiveCheck::Running(end) => end,
        }
    }

    pub fn running(&self) -> bool {
        matches!(self, LiveCheck::Running(_))
    }

    /// Whether the last finished check failed and no check is running:
    /// the moment "The latest live weather check failed" is true.
    pub fn refresh_failed(&self) -> bool {
        matches!(self, LiveCheck::Idle(end) if end.failed_at().is_some())
    }

    /// Whether a new check may start at `now`.
    pub fn may_start(&self, now: f64) -> bool {
        match self {
            LiveCheck::Running(_) => false,
            LiveCheck::Idle(CheckEnd::TooOld { at }) => now - at >= RETRY_AFTER_S,
            LiveCheck::Idle(CheckEnd::Failed { retry_at, .. }) => now >= *retry_at,
            LiveCheck::Idle(_) => true,
        }
    }

    /// A short name for the agent server's status line.
    pub fn key(&self) -> &'static str {
        match self {
            LiveCheck::Idle(CheckEnd::None) => "untried",
            LiveCheck::Running(CheckEnd::None) => "first_check",
            LiveCheck::Running(_) => "rechecking",
            LiveCheck::Idle(CheckEnd::Answered) => "answered",
            LiveCheck::Idle(CheckEnd::Held) => "held",
            LiveCheck::Idle(CheckEnd::TooOld { .. }) => "too_old",
            LiveCheck::Idle(CheckEnd::Failed { .. }) => "failed",
        }
    }
}

#[cfg(test)]
mod tests;
