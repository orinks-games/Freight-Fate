//! The transition table of [`LiveCheck`].

use super::*;

fn failed(at: f64, reason: &str) -> CheckEnd {
    CheckEnd::Failed {
        at,
        retry_at: at + RETRY_AFTER_S,
        reason: reason.to_string(),
        stale_noted: false,
    }
}

fn fail(now: f64, reason: &str) -> CheckEvent {
    CheckEvent::Failed {
        now,
        reason: reason.to_string(),
        server_wait_s: None,
    }
}

#[test]
fn transition_table() {
    use CheckEnd as E;
    use CheckEvent as Ev;
    use CheckNote as N;
    use LiveCheck::{Idle, Running};
    let rows: Vec<(LiveCheck, CheckEvent, LiveCheck, CheckNote)> = vec![
        (Idle(E::None), Ev::Start, Running(E::None), N::Quiet),
        (Running(E::None), Ev::Answered, Idle(E::Answered), N::Quiet),
        (
            Running(E::None),
            fail(10.0, "x"),
            Idle(failed(10.0, "x")),
            N::NewFailure,
        ),
        // The same reason again is the same stretch: logged once.
        (
            Running(failed(10.0, "x")),
            fail(80.0, "x"),
            Idle(failed(80.0, "x")),
            N::Quiet,
        ),
        (
            Running(failed(10.0, "x")),
            fail(80.0, "y"),
            Idle(failed(80.0, "y")),
            N::NewFailure,
        ),
        (
            Running(failed(10.0, "x")),
            Ev::Answered,
            Idle(E::Answered),
            N::Quiet,
        ),
        (
            Running(E::Answered),
            Ev::Held,
            Idle(E::Held),
            N::StaleStarted,
        ),
        (Running(E::Held), Ev::Held, Idle(E::Held), N::Quiet),
        (
            Running(E::Held),
            Ev::TooOld { now: 5.0 },
            Idle(E::TooOld { at: 5.0 }),
            N::Quiet,
        ),
        (
            Running(E::Answered),
            Ev::TooOld { now: 5.0 },
            Idle(E::TooOld { at: 5.0 }),
            N::StaleStarted,
        ),
        // A failure after a stale stretch is news; the stretch stays noted.
        (
            Running(E::TooOld { at: 5.0 }),
            fail(70.0, "x"),
            Idle(CheckEnd::Failed {
                at: 70.0,
                retry_at: 70.0 + RETRY_AFTER_S,
                reason: "x".to_string(),
                stale_noted: true,
            }),
            N::NewFailure,
        ),
        (
            Idle(failed(10.0, "x")),
            Ev::ServedByAnother,
            Idle(E::Answered),
            N::Quiet,
        ),
        (Idle(E::Answered), Ev::Start, Running(E::Answered), N::Quiet),
    ];
    for (from, event, to, note) in rows {
        let label = format!("{from:?} + {event:?}");
        assert_eq!(from.next(event), (to, note), "{label}");
    }
}

#[test]
fn a_failed_check_waits_the_retry_or_the_servers_pause() {
    let (plain, _) = LiveCheck::default().next(fail(100.0, "x"));
    assert!(!plain.may_start(100.0 + RETRY_AFTER_S - 1.0));
    assert!(plain.may_start(100.0 + RETRY_AFTER_S));

    let asked = |wait: f64| {
        LiveCheck::default()
            .next(CheckEvent::Failed {
                now: 0.0,
                reason: "x".to_string(),
                server_wait_s: Some(wait),
            })
            .0
    };
    // Longer than the usual retry: honoured.
    assert!(!asked(300.0).may_start(299.0));
    assert!(asked(300.0).may_start(300.0));
    // Shorter: the usual retry still applies.
    assert!(!asked(5.0).may_start(30.0));
    // Past the cap: capped.
    assert!(asked(86_400.0).may_start(SERVER_WAIT_CAP_S));
}

#[test]
fn failed_is_said_only_between_checks() {
    let (failed, _) = LiveCheck::default().next(fail(1.0, "x"));
    assert!(failed.refresh_failed());
    let (running, _) = failed.next(CheckEvent::Start);
    assert!(!running.refresh_failed());
    assert!(running.running());
    assert_eq!(running.last().failed_at(), Some(1.0));
    assert!(!running.may_start(1_000.0));
}

#[test]
fn keys_name_every_state() {
    let keys: Vec<&str> = [
        LiveCheck::Idle(CheckEnd::None),
        LiveCheck::Running(CheckEnd::None),
        LiveCheck::Running(CheckEnd::Answered),
        LiveCheck::Idle(CheckEnd::Answered),
        LiveCheck::Idle(CheckEnd::Held),
        LiveCheck::Idle(CheckEnd::TooOld { at: 0.0 }),
        LiveCheck::Idle(failed(0.0, "x")),
    ]
    .iter()
    .map(LiveCheck::key)
    .collect();
    assert_eq!(
        keys,
        [
            "untried",
            "first_check",
            "rechecking",
            "answered",
            "held",
            "too_old",
            "failed"
        ]
    );
}
