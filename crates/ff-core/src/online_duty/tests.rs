use super::DutyState::*;
use super::*;

const T: DutyTimes = DutyTimes {
    grace_s: OFF_DUTY_GRACE_S,
    idle_s: IDLE_SIGNOFF_S,
    hold_s: PAUSE_HOLD_S,
};

fn changed(report: Report) -> DutyEvent {
    DutyEvent::Report {
        report,
        line_changed: true,
    }
}

const HAUL: DutyEvent = DutyEvent::Report {
    report: Report::Hauling,
    line_changed: false,
};
const PAUSE: DutyEvent = DutyEvent::Report {
    report: Report::PauseMenu,
    line_changed: false,
};
const TERMINAL: DutyEvent = DutyEvent::Report {
    report: Report::Terminal,
    line_changed: false,
};
const NOTHING: DutyEvent = DutyEvent::Report {
    report: Report::Nothing,
    line_changed: false,
};

/// A machine in `state` with every clock started at `t`.
fn at(state: DutyState, t: f64) -> OnlineDuty {
    OnlineDuty {
        state,
        life_t: t,
        pause_t: t,
        terminal_t: t,
        leaving_t: t,
        leaving_from: On,
    }
}

fn leaving(from: DutyState, t: f64) -> OnlineDuty {
    OnlineDuty {
        leaving_from: from,
        ..at(Leaving, t)
    }
}

/// Run `events` from `duty`, one second apart, collecting every tell.
fn run(mut duty: OnlineDuty, events: &[(f64, DutyEvent)]) -> (OnlineDuty, Vec<Tell>) {
    let mut tells = Vec::new();
    for &(now, event) in events {
        let (next, tell) = duty.next(event, now, T);
        duty = next;
        if tell != Tell::Nothing {
            tells.push(tell);
        }
    }
    (duty, tells)
}

#[test]
fn transition_table() {
    use Tell::{List, ListNow, Nothing as Quiet, SignOff};
    let idle = IDLE_SIGNOFF_S;
    let hold = PAUSE_HOLD_S;
    let grace = OFF_DUTY_GRACE_S;
    // (from, event, when, to, told)
    let rows: Vec<(OnlineDuty, DutyEvent, f64, DutyState, Tell)> = vec![
        (at(Off, 0.0), HAUL, 1.0, On, List),
        (at(Off, 0.0), TERMINAL, 1.0, Off, Quiet),
        (at(Off, 0.0), PAUSE, 1.0, Off, Quiet),
        (at(Off, 0.0), NOTHING, 1.0, Off, Quiet),
        (at(On, 0.0), DutyEvent::SignOfLife, 1.0, On, Quiet),
        (at(On, 0.0), changed(Report::Hauling), 1.0, On, Quiet),
        (at(On, 0.0), DutyEvent::Tick, idle, Away, SignOff),
        (at(On, 0.0), PAUSE, 1.0, PauseHeld, Quiet),
        (at(PauseHeld, 0.0), HAUL, hold - 1.0, On, Quiet),
        (at(PauseHeld, 0.0), DutyEvent::Tick, hold, Paused, List),
        (at(On, 0.0), DutyEvent::Background, 1.0, Paused, ListNow),
        (
            at(PauseHeld, 0.0),
            DutyEvent::Background,
            1.0,
            Paused,
            ListNow,
        ),
        (at(Paused, 0.0), HAUL, 100.0, On, List),
        (at(Paused, 0.0), DutyEvent::Tick, idle, Away, SignOff),
        (at(On, 0.0), TERMINAL, 1.0, AtTerminal, List),
        (at(PauseHeld, 0.0), TERMINAL, 1.0, AtTerminal, List),
        (at(Paused, 0.0), TERMINAL, 100.0, AtTerminal, List),
        (at(AtTerminal, 0.0), HAUL, 1.0, On, List),
        (at(AtTerminal, 0.0), DutyEvent::Tick, idle, Away, SignOff),
        (at(On, 0.0), NOTHING, 1.0, Leaving, Quiet),
        (at(PauseHeld, 0.0), NOTHING, 1.0, Leaving, Quiet),
        (at(Paused, 0.0), NOTHING, 100.0, Leaving, Quiet),
        (at(AtTerminal, 0.0), NOTHING, 1.0, Leaving, Quiet),
        (leaving(On, 0.0), HAUL, grace - 1.0, On, Quiet),
        (
            leaving(PauseHeld, 0.0),
            PAUSE,
            grace - 1.0,
            PauseHeld,
            Quiet,
        ),
        (leaving(Paused, 0.0), PAUSE, grace - 1.0, Paused, Quiet),
        (
            leaving(AtTerminal, 0.0),
            TERMINAL,
            grace - 1.0,
            AtTerminal,
            Quiet,
        ),
        (leaving(AtTerminal, 0.0), HAUL, grace - 1.0, On, List),
        (leaving(On, 0.0), TERMINAL, grace - 1.0, AtTerminal, List),
        (leaving(On, 0.0), PAUSE, grace - 1.0, PauseHeld, Quiet),
        (leaving(On, 0.0), DutyEvent::Tick, grace, Off, SignOff),
        (at(Away, 0.0), DutyEvent::SignOfLife, 1.0, On, List),
        (at(Away, 0.0), changed(Report::Hauling), 1.0, On, List),
        (at(Away, 0.0), HAUL, 1.0, Away, Quiet),
        (at(Away, 0.0), PAUSE, 1.0, Away, Quiet),
        (at(Away, 0.0), TERMINAL, 1.0, Away, Quiet),
        (at(Away, 0.0), NOTHING, 1.0, Off, Quiet),
        (at(On, 0.0), DutyEvent::Close, 1.0, Off, SignOff),
        (at(PauseHeld, 0.0), DutyEvent::Close, 1.0, Off, SignOff),
        (at(Paused, 0.0), DutyEvent::Close, 1.0, Off, SignOff),
        (at(AtTerminal, 0.0), DutyEvent::Close, 1.0, Off, SignOff),
        (leaving(On, 0.0), DutyEvent::Close, 1.0, Off, SignOff),
        (at(Away, 0.0), DutyEvent::Close, 1.0, Off, Quiet),
        (at(Off, 0.0), DutyEvent::Close, 1.0, Off, Quiet),
    ];
    for (i, (from, event, now, to, told)) in rows.into_iter().enumerate() {
        let (next, tell) = from.next(event, now, T);
        assert_eq!(
            (next.state, tell),
            (to, told),
            "row {i}: {:?} on {event:?} at {now}",
            from.state
        );
    }
}

#[test]
fn a_rolling_truck_with_an_unchanged_line_never_goes_away() {
    let mut duty = at(Off, 0.0);
    let mut tells = Vec::new();
    let mut t = 0.0;
    while t < 2.0 * 3600.0 {
        for event in [HAUL, DutyEvent::SignOfLife] {
            let (next, tell) = duty.next(event, t, T);
            duty = next;
            tells.push(tell);
        }
        t += 1.0;
    }
    assert_eq!(duty.state, On);
    assert_eq!(
        tells.iter().filter(|t| **t != Tell::Nothing).count(),
        1,
        "only the listing at the start"
    );
}

#[test]
fn a_parked_truck_goes_away_at_half_an_hour() {
    let (duty, tells) = run(at(Off, 0.0), &[(0.0, HAUL), (IDLE_SIGNOFF_S - 1.0, HAUL)]);
    assert_eq!(duty.state, On);
    assert_eq!(tells, vec![Tell::List]);
    let (duty, tell) = duty.next(HAUL, IDLE_SIGNOFF_S, T);
    assert_eq!((duty.state, tell), (Away, Tell::SignOff));
}

#[test]
fn five_quick_pauses_inside_a_minute_tell_the_site_nothing() {
    let mut events = vec![(0.0, HAUL)];
    for i in 0..5 {
        let t = 1.0 + f64::from(i) * 10.0;
        events.push((t, PAUSE));
        events.push((t + 5.0, HAUL));
    }
    let (duty, tells) = run(at(Off, 0.0), &events);
    assert_eq!(duty.state, On);
    assert_eq!(tells, vec![Tell::List], "only the first listing");
}

#[test]
fn a_pause_from_away_does_not_list() {
    let (duty, tells) = run(
        at(Away, 0.0),
        &[
            (1.0, PAUSE),
            (PAUSE_HOLD_S * 3.0, PAUSE),
            (IDLE_SIGNOFF_S * 2.0, PAUSE),
        ],
    );
    assert_eq!(duty.state, Away);
    assert!(tells.is_empty());
    // The truck moving again lists the driver.
    let (duty, tell) = duty.next(DutyEvent::SignOfLife, IDLE_SIGNOFF_S * 2.0 + 1.0, T);
    assert_eq!((duty.state, tell), (On, Tell::List));
}

#[test]
fn the_background_from_pause_held_lists_at_once() {
    let (duty, _) = run(at(Off, 0.0), &[(0.0, HAUL), (10.0, PAUSE)]);
    assert_eq!(duty.state, PauseHeld);
    let (duty, tell) = duty.next(DutyEvent::Background, 12.0, T);
    assert_eq!((duty.state, tell), (Paused, Tell::ListNow));
    assert_eq!(duty.listing(), Listing::Paused);
    // The pause began when the menu opened, not when the app left.
    assert_eq!(duty.pause_t, 10.0);
}

#[test]
fn deliver_stand_at_the_terminal_and_take_the_next_load_without_a_sign_off() {
    let (duty, tells) = run(
        at(Off, 0.0),
        &[
            (0.0, HAUL),
            (600.0, changed(Report::Hauling)),
            (601.0, TERMINAL),
            (601.0 + 240.0, TERMINAL),
            (602.0 + 240.0, HAUL),
        ],
    );
    assert_eq!(duty.state, On);
    assert!(!tells.contains(&Tell::SignOff), "{tells:?}");
    assert_eq!(tells, vec![Tell::List, Tell::List, Tell::List]);
}

#[test]
fn a_career_loaded_straight_to_the_terminal_stays_off() {
    let (duty, tells) = run(
        at(Off, 0.0),
        &[(0.0, TERMINAL), (IDLE_SIGNOFF_S * 2.0, TERMINAL)],
    );
    assert_eq!(duty.state, Off);
    assert!(tells.is_empty());
}

#[test]
fn quitting_to_the_main_menu_signs_off_after_the_grace() {
    let (duty, tells) = run(
        at(Off, 0.0),
        &[
            (0.0, HAUL),
            (5.0, NOTHING),
            (5.0 + OFF_DUTY_GRACE_S - 1.0, NOTHING),
        ],
    );
    assert_eq!(duty.state, Leaving);
    assert_eq!(duty.listing(), Listing::Hauling, "still listed unchanged");
    assert_eq!(tells, vec![Tell::List]);
    let (duty, tell) = duty.next(NOTHING, 5.0 + OFF_DUTY_GRACE_S, T);
    assert_eq!((duty.state, tell), (Off, Tell::SignOff));
}

#[test]
fn a_long_pause_left_open_ages_off_once() {
    let (duty, tells) = run(
        at(Off, 0.0),
        &[
            (0.0, HAUL),
            (10.0, PAUSE),
            (10.0 + PAUSE_HOLD_S, PAUSE),
            (10.0 + IDLE_SIGNOFF_S, PAUSE),
            (20.0 + IDLE_SIGNOFF_S, PAUSE),
        ],
    );
    assert_eq!(duty.state, Away);
    assert_eq!(tells, vec![Tell::List, Tell::List, Tell::SignOff]);
}

#[test]
fn a_clock_set_past_both_windows_moves_through_both() {
    let mut duty = at(PauseHeld, 0.0);
    duty.set_clocks(100.0, None, Some(IDLE_SIGNOFF_S + 1.0), None);
    let (duty, tell) = duty.next(DutyEvent::Tick, 100.0, T);
    assert_eq!((duty.state, tell), (Away, Tell::SignOff));
}

#[test]
fn listing_and_beats_follow_the_state() {
    assert_eq!(at(On, 0.0).listing(), Listing::Hauling);
    assert!(at(On, 0.0).beats());
    assert_eq!(at(PauseHeld, 0.0).listing(), Listing::Hauling);
    assert!(at(PauseHeld, 0.0).beats());
    assert_eq!(at(Paused, 0.0).listing(), Listing::Paused);
    assert!(!at(Paused, 0.0).beats());
    assert_eq!(at(AtTerminal, 0.0).listing(), Listing::Terminal);
    assert!(at(AtTerminal, 0.0).beats());
    assert_eq!(leaving(Paused, 0.0).listing(), Listing::Paused);
    assert_eq!(at(Away, 0.0).listing(), Listing::None);
    assert_eq!(at(Off, 0.0).listing(), Listing::None);
}

#[test]
fn until_clock_names_the_next_window() {
    assert_eq!(
        at(On, 0.0).until_clock(100.0, T),
        Some(IDLE_SIGNOFF_S - 100.0)
    );
    assert_eq!(
        at(PauseHeld, 0.0).until_clock(10.0, T),
        Some(PAUSE_HOLD_S - 10.0)
    );
    assert_eq!(
        leaving(On, 0.0).until_clock(5.0, T),
        Some(OFF_DUTY_GRACE_S - 5.0)
    );
    assert_eq!(at(Away, 0.0).until_clock(5.0, T), None);
    assert_eq!(at(Off, 0.0).until_clock(5.0, T), None);
}

#[test]
fn every_state_has_a_distinct_key() {
    let keys: Vec<&str> = [Off, On, PauseHeld, Paused, AtTerminal, Leaving, Away]
        .iter()
        .map(|s| s.key())
        .collect();
    let mut unique = keys.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), keys.len());
}
