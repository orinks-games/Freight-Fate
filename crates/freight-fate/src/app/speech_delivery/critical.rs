//! A critical line still in the voice is not part of a stale backlog.
//!
//! A stale flush purges the event voice and hands back one line: the
//! pacer's newest `Important` or `Critical` line. A collision speaks
//! "Collision! Damage 14 percent." interrupting and queues the load report
//! behind it, and the load report takes that slot. A limit change arriving
//! a second later found the voice backed up past its wait and flushed. The
//! load report came back; the collision line, cut mid-sentence, did not,
//! so the driver never heard the damage total (reproduced on dev,
//! 2026-12-30; first seen after a train hit on the train branch).
//!
//! So while a critical line is still projected to be speaking or waiting,
//! a queued line goes in behind the voice instead of flushing it. Nothing
//! the voice holds is lost, and the line that would have flushed is said
//! after it. The window is the critical line's own length, measured the
//! way the pacer measures it, from the moment it is known to start.
//! Where the start is not known (a critical line queued behind others),
//! the window is counted from submission, which can only end it early:
//! the flush then behaves as it did before.

use crate::speech::EventPriority;

use super::GameContext;

impl GameContext {
    /// A line went to the voice, starting `start_in_s` from now: at once
    /// for an interrupting delivery, or after a handed-back line spoken
    /// ahead of it. Only a critical line opens the window.
    pub(super) fn note_critical_start(
        &mut self,
        text: &str,
        priority: EventPriority,
        start_in_s: f64,
    ) {
        if priority != EventPriority::Critical {
            return;
        }
        let now = self.event_pacer.now();
        let until = now + start_in_s + self.event_pacer.duration_s(text);
        self.critical_in_voice_until = self.critical_in_voice_until.max(until);
    }

    /// Whether a critical line is still projected to be in the voice.
    pub(super) fn critical_in_voice(&mut self) -> bool {
        let now = self.event_pacer.now();
        now < self.critical_in_voice_until
    }

    /// The voice was purged: whatever critical line it held is gone, or is
    /// handed back and noted again on its way back in.
    pub(super) fn forget_critical_in_voice(&mut self) {
        self.voice_watch.active_cargo = None;
        self.critical_in_voice_until = 0.0;
    }
}
