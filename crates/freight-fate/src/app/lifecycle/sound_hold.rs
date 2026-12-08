use ff_core::app_lifecycle::AppEvent;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SoundHold {
    Free,
    Session,
    Call,
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SoundEvent {
    SessionBegan,
    SessionEnded,
    CallBegan,
    CallEnded,
    BecameActive,
}

impl SoundHold {
    pub(super) fn held(self) -> bool {
        self != Self::Free
    }

    pub(super) fn next(self, event: SoundEvent) -> (Self, Option<AppEvent>) {
        use SoundEvent::*;
        use SoundHold::*;
        let next = match (self, event) {
            (Free, SessionBegan) => Session,
            (Free, CallBegan) | (Both, SessionEnded | BecameActive) => Call,
            (Session, CallBegan) | (Call, SessionBegan) => Both,
            (Session, SessionEnded | BecameActive) | (Call | Both, CallEnded) => Free,
            _ => self,
        };
        let notification = match (self.held(), next.held(), event) {
            (false, true, _) => Some(AppEvent::AudioInterruptionBegan),
            // Becoming active already runs the game's audio recovery.
            (true, false, BecameActive) => None,
            (true, false, _) | (false, false, SessionEnded) => {
                Some(AppEvent::AudioInterruptionEnded)
            }
            _ => None,
        };
        (next, notification)
    }
}

#[cfg(test)]
mod tests {
    use super::{AppEvent::*, SoundEvent::*, SoundHold::*};

    #[test]
    fn a_session_interruption_mutes_until_ended_or_foregrounded() {
        assert_eq!(
            Free.next(SessionBegan),
            (Session, Some(AudioInterruptionBegan))
        );
        assert_eq!(Session.next(SessionBegan), (Session, None));
        assert_eq!(
            Session.next(SessionEnded),
            (Free, Some(AudioInterruptionEnded))
        );
        assert_eq!(Session.next(BecameActive), (Free, None));
        assert_eq!(
            Free.next(SessionEnded),
            (Free, Some(AudioInterruptionEnded))
        );
    }

    #[test]
    fn a_call_without_a_session_notification_mutes_until_the_last_call_ends() {
        assert_eq!(Free.next(CallBegan), (Call, Some(AudioInterruptionBegan)));
        assert_eq!(Call.next(CallBegan), (Call, None));
        assert_eq!(Call.next(BecameActive), (Call, None));
        assert_eq!(Call.next(CallEnded), (Free, Some(AudioInterruptionEnded)));
    }

    #[test]
    fn session_recovery_does_not_release_an_ongoing_call() {
        assert_eq!(Call.next(SessionBegan), (Both, None));
        assert_eq!(Session.next(CallBegan), (Both, None));
        assert_eq!(Both.next(SessionEnded), (Call, None));
        assert_eq!(Both.next(BecameActive), (Call, None));
    }

    #[test]
    fn the_last_call_ending_recovers_without_a_session_end_or_foreground_event() {
        assert_eq!(Both.next(CallEnded), (Free, Some(AudioInterruptionEnded)));
    }
}
