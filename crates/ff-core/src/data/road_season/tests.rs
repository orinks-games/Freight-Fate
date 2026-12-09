use super::*;

/// Calendar hours at noon on a month and day (the clock starts March 21).
fn noon(month: u32, day: u32) -> f64 {
    let ordinal = month_day_ordinal((month, day)).expect("test date");
    (ordinal - 80.0).rem_euclid(365.0) * 24.0 + 12.0
}

fn midnight(month: u32, day: u32) -> f64 {
    noon(month, day) - 12.0
}

fn edge(on: &str, to: SeasonState) -> SeasonEdge {
    SeasonEdge {
        on: on.to_string(),
        to,
    }
}

fn record(edges: Vec<SeasonEdge>) -> SeasonRecord {
    SeasonRecord {
        edges,
        source: "test".to_string(),
        kind: SeasonValueKind::Assumed,
        years: String::new(),
    }
}

fn summer_road() -> SeasonRecord {
    record(vec![
        edge("05-22", SeasonState::Open),
        edge("09-15", SeasonState::Closed),
    ])
}

fn river() -> SeasonRecord {
    record(vec![
        edge("04-28", SeasonState::BreakUp),
        edge("06-01", SeasonState::Ferry),
        edge("10-25", SeasonState::FreezeUp),
        edge("11-28", SeasonState::IceCrossing),
    ])
}

#[test]
fn the_transition_table() {
    use SeasonState::*;
    let table = [
        (Open, Closed),
        (Closed, Open),
        (Ferry, FreezeUp),
        (FreezeUp, IceCrossing),
        (IceCrossing, BreakUp),
        (BreakUp, Ferry),
    ];
    for (from, to) in table {
        assert_eq!(from.successor(), to, "{from:?}");
    }
    assert!(Open.passable() && Ferry.passable() && IceCrossing.passable());
    assert!(!Closed.passable() && !FreezeUp.passable() && !BreakUp.passable());
}

#[test]
fn a_day_moves_a_road_along_the_table() {
    let road = summer_road();
    let closed = SeasonState::Closed;
    assert_eq!(closed.next(&road, SeasonEvent::Day(noon(5, 21))), closed);
    let open = closed.next(&road, SeasonEvent::Day(midnight(5, 22)));
    assert_eq!(open, SeasonState::Open);
    assert_eq!(open.next(&road, SeasonEvent::Day(noon(9, 14))), open);
    assert_eq!(
        open.next(&road, SeasonEvent::Day(midnight(9, 15))),
        SeasonState::Closed
    );
}

#[test]
fn a_day_walks_a_river_through_all_four_phases() {
    let river = river();
    let mut state = SeasonState::Ferry.next(&river, SeasonEvent::Placed(noon(7, 1)));
    assert_eq!(state, SeasonState::Ferry);
    let steps = [
        ((10, 25), SeasonState::FreezeUp),
        ((11, 28), SeasonState::IceCrossing),
        ((4, 28), SeasonState::BreakUp),
        ((6, 1), SeasonState::Ferry),
    ];
    for ((m, d), want) in steps {
        state = state.next(&river, SeasonEvent::Day(noon(m, d)));
        assert_eq!(state, want, "{m}-{d}");
    }
}

#[test]
fn a_jump_over_several_edges_lands_on_the_phase_of_the_day() {
    let river = river();
    let state = SeasonState::Ferry.next(&river, SeasonEvent::Day(noon(1, 15)));
    assert_eq!(state, SeasonState::IceCrossing);
}

#[test]
fn placed_reads_the_phase_off_the_record_and_wraps_the_year() {
    let river = river();
    assert_eq!(
        SeasonState::Open.next(&river, SeasonEvent::Placed(noon(12, 31))),
        SeasonState::IceCrossing
    );
    assert_eq!(
        SeasonState::Open.next(&river, SeasonEvent::Placed(noon(1, 1))),
        SeasonState::IceCrossing
    );
    assert_eq!(summer_road().phase_on(noon(1, 1)), SeasonState::Closed);
}

#[test]
fn check_refuses_a_record_off_the_table() {
    assert!(summer_road().check("road").is_ok());
    assert!(river().check("river").is_ok());
    let bad = record(vec![
        edge("05-22", SeasonState::Open),
        edge("09-15", SeasonState::Open),
    ]);
    assert!(bad.check("bad").is_err());
    let skips = record(vec![
        edge("06-01", SeasonState::Ferry),
        edge("11-28", SeasonState::IceCrossing),
    ]);
    assert!(skips.check("skips").is_err());
    let out_of_order = record(vec![
        edge("09-15", SeasonState::Closed),
        edge("05-22", SeasonState::Open),
    ]);
    assert!(out_of_order.check("order").is_err());
    let mut derived = summer_road();
    derived.kind = SeasonValueKind::Derived;
    assert!(derived.check("derived").is_err());
}

#[test]
fn daily_hours_wait_until_opening_and_read_past_midnight() {
    let peel = DailyHours {
        opens: "09:15".to_string(),
        closes: "00:45".to_string(),
        zone: "mountain".to_string(),
        source: "test".to_string(),
        kind: SeasonValueKind::Read,
    };
    assert_eq!(peel.wait_minutes(12 * 60), 0);
    assert_eq!(peel.wait_minutes(30), 0);
    assert_eq!(peel.wait_minutes(60), 8 * 60 + 15);
    assert_eq!(peel.wait_minutes(9 * 60), 15);
    let port = DailyHours {
        opens: "08:00".to_string(),
        closes: "18:00".to_string(),
        zone: "mountain".to_string(),
        source: "test".to_string(),
        kind: SeasonValueKind::Read,
    };
    assert_eq!(port.wait_minutes(19 * 60), 13 * 60);
    assert_eq!(port.wait_minutes(17 * 60 + 59), 0);
}

#[test]
fn a_leg_passes_only_when_road_port_and_rivers_all_pass() {
    let leg = LegSeason {
        road: None,
        port: None,
        rivers: vec![RiverCrossingSeason {
            river: "Peel River".to_string(),
            name: "Peel River".to_string(),
            at_mi: 1.0,
            far_mi: None,
            far_mi: None,
            crossing_minutes: 5,
            crossing_source: "test".to_string(),
            ferry_hours: None,
            season: river(),
        }],
    };
    assert!(leg.passable_on(noon(7, 1)));
    assert!(!leg.passable_on(noon(11, 1)));
    assert!(leg.passable_on(noon(2, 1)));
    assert!(leg.passable_through(noon(7, 1), noon(10, 20)));
    assert!(!leg.passable_through(noon(10, 20), noon(10, 30)));
    assert!(LegSeason::default().passable_through(0.0, 9000.0));
}

#[test]
fn a_window_wraps_the_year_end() {
    let winter = SeasonWindow {
        from: (11, 1),
        to: (3, 1),
    };
    assert!(winter.contains(noon(12, 25), 0.0));
    assert!(winter.contains(noon(2, 1), 0.0));
    assert!(!winter.contains(noon(7, 1), 0.0));
    let spring = SeasonWindow {
        from: (4, 13),
        to: (5, 29),
    };
    assert!(!spring.contains(midnight(4, 13) + 7.9, 8.0));
    assert!(spring.contains(midnight(4, 13) + 8.0, 8.0));
    assert!(!spring.contains(midnight(5, 29) + 8.0, 8.0));
}

#[test]
fn a_ferry_all_year_is_one_edge_and_always_passes() {
    let tadoussac = record(vec![edge("01-01", SeasonState::Ferry)]);
    assert!(tadoussac.check("ferry").is_ok());
    for (m, d) in [(1, 1), (4, 30), (11, 15), (12, 31)] {
        assert_eq!(tadoussac.phase_on(noon(m, d)), SeasonState::Ferry);
    }
    assert_eq!(
        SeasonState::Ferry.next(&tadoussac, SeasonEvent::Day(noon(11, 1))),
        SeasonState::Ferry
    );
    let closed = record(vec![edge("01-01", SeasonState::Closed)]);
    assert!(closed.check("closed").is_err());
}

#[test]
fn a_trip_keeps_the_crossing_it_was_dispatched_on() {
    let peel = RiverCrossingSeason {
        river: "Peel River".to_string(),
        name: "Peel River".to_string(),
        at_mi: 1.0,
        far_mi: None,
        crossing_minutes: 5,
        crossing_source: "test".to_string(),
        ferry_hours: None,
        season: river(),
    };
    assert_eq!(peel.phase_for_trip(noon(7, 1), None), SeasonState::Ferry);
    assert_eq!(
        peel.phase_for_trip(noon(10, 26), Some(noon(10, 20))),
        SeasonState::Ferry
    );
    assert_eq!(peel.phase_for_trip(noon(5, 2), None), SeasonState::Ferry);
    assert_eq!(
        peel.phase_for_trip(noon(2, 1), None),
        SeasonState::IceCrossing
    );
}

#[test]
fn opening_times_are_spoken_on_the_twelve_hour_clock() {
    let hours = |opens: &str| DailyHours {
        opens: opens.to_string(),
        closes: "18:00".to_string(),
        zone: "alaska".to_string(),
        source: "test".to_string(),
        kind: SeasonValueKind::Read,
    };
    assert_eq!(hours("08:00").opens_spoken(), "8 AM");
    assert_eq!(hours("09:15").opens_spoken(), "9:15 AM");
    assert_eq!(hours("00:00").opens_spoken(), "12 AM");
    assert!(hours("08:00").check("port").is_ok());
}
