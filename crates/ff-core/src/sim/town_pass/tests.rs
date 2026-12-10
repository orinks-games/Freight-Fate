use super::*;

fn road(postings: &[(f64, f64)]) -> impl Fn(f64) -> (Reading, bool) {
    let postings = postings.to_vec();
    move |m: f64| {
        let mph = postings
            .iter()
            .rfind(|(at, _)| *at <= m + 1e-9)
            .map_or(70.0, |(_, mph)| *mph);
        (Reading::Road(mph), false)
    }
}

#[test]
fn the_state_moves_only_through_next() {
    use TownPass::*;
    use TownPassEvent::DrivingMode;
    // (start, event, end)
    let table = [
        (Posted, DrivingMode(20.0), Posted),
        (Posted, DrivingMode(1.0), Posted),
        (Held, DrivingMode(10.0), Held),
        (Held, DrivingMode(1.0), RealTime),
        (RealTime, DrivingMode(1.0), RealTime),
        (RealTime, DrivingMode(20.0), Held),
    ];
    for (from, event, to) in table {
        assert_eq!(from.next(event), to, "{from:?} on {event:?}");
    }
    assert_eq!(TownPass::new(TownsOnHighway::Hold, 10.0), Held);
    assert_eq!(TownPass::new(TownsOnHighway::Hold, 20.0), Held);
    assert_eq!(TownPass::new(TownsOnHighway::Hold, 1.0), RealTime);
    assert_eq!(TownPass::new(TownsOnHighway::Slow, 20.0), Posted);
    assert!(Held.holds() && !Posted.holds() && !RealTime.holds());
    assert_eq!(TownPass::default(), Posted);
}

#[test]
fn the_setting_round_trips_its_tags() {
    for tag in TOWNS_ON_HIGHWAY_MODES {
        let mode = TownsOnHighway::from_tag(tag).expect(tag);
        assert_eq!(mode.as_str(), tag);
        assert_eq!(mode.next().next(), mode);
    }
    assert_eq!(TownsOnHighway::default(), TownsOnHighway::Hold);
    assert_eq!(TownsOnHighway::from_tag("fast"), None);
}

#[test]
fn a_town_between_two_highway_limits_is_a_run_held_at_the_lower() {
    let got = town_runs(0.0, 60.0, &road(&[(0.0, 65.0), (20.0, 35.0), (21.5, 55.0)]));
    assert_eq!(got.len(), 1, "{got:?}");
    let run = &got[0];
    assert!((run.from_mi - 20.0).abs() < 0.002 && (run.to_mi - 21.5).abs() < 0.002);
    assert_eq!(run.lowest_mph, 35.0);
    assert_eq!(run.held.map(|h| h.0), Some(55.0));
}

#[test]
fn a_posted_50_or_a_run_at_a_leg_end_is_no_town_run() {
    assert!(town_runs(0.0, 60.0, &road(&[(0.0, 65.0), (20.0, 50.0), (21.5, 65.0)])).is_empty());
    assert!(town_runs(0.0, 60.0, &road(&[(0.0, 30.0), (2.0, 65.0)])).is_empty());
    assert!(town_runs(0.0, 60.0, &road(&[(0.0, 65.0), (58.0, 30.0)])).is_empty());
}

#[test]
fn a_neighbour_under_50_leaves_the_run() {
    let got = town_runs(0.0, 60.0, &road(&[(0.0, 45.0), (20.0, 35.0), (21.0, 65.0)]));
    // 45 then 35 is one run touching the leg's start.
    assert!(got.is_empty(), "{got:?}");
    let read = |m: f64| {
        if m < 10.0 {
            (Reading::Held(45.0), false)
        } else if m < 11.0 {
            (Reading::Road(30.0), false)
        } else {
            (Reading::Road(65.0), false)
        }
    };
    let got = town_runs(0.0, 60.0, &read);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].held, None);
}

#[test]
fn canada_draws_the_line_at_70_kmh() {
    let kmh = |k: f64| k / MILES_TO_KM;
    let read = move |m: f64| {
        let mph = if (20.0..22.0).contains(&m) {
            kmh(50.0)
        } else if m >= 22.0 {
            kmh(70.0)
        } else {
            kmh(90.0)
        };
        (Reading::Road(mph), true)
    };
    let got = town_runs(0.0, 60.0, &read);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!((got[0].held.expect("held").0 - kmh(70.0)).abs() < 1e-9);
    // 70 km/h itself is the highway's own zone.
    let read = move |m: f64| {
        let k = if (20.0..22.0).contains(&m) {
            70.0
        } else {
            90.0
        };
        (Reading::Road(kmh(k)), true)
    };
    assert!(town_runs(0.0, 60.0, &read).is_empty());
}

#[test]
fn the_real_seconds_follow_the_clock() {
    // A mile at 30 at 20x: the clock at 30 mph runs at paced_time_scale.
    let s = real_seconds_inside(0.0, 1.0, 20.0, &|_| 30.0);
    let want = 3600.0 / 30.0 / paced_time_scale(20.0, 30.0);
    assert!((s - want).abs() < 1e-6, "{s} {want}");
    // Relaxed takes longer than Standard over the same town.
    assert!(real_seconds_inside(0.0, 1.0, 10.0, &|_| 30.0) > s);
    assert!(short_enough(59.9) && !short_enough(60.0));
}
