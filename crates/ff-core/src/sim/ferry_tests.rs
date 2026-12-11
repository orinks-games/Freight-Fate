use super::*;
use crate::data::ferries::{ferries, parse_ferries, FERRIES_FILE};
use crate::data::world::get_world;
use crate::sim::timezones::{ALASKA, PACIFIC};
use chrono::NaiveDate;

fn data() -> &'static FerryData {
    ferries().expect("ferries.json loads")
}

fn route(from: &str, to: &str) -> &'static FerryRoute {
    data()
        .routes
        .iter()
        .find(|r| r.from == from && r.to == to)
        .unwrap_or_else(|| panic!("route {from} to {to}"))
}

/// Career hours (calendar shift 0) for a 2026 date and a local wall-clock
/// hour in `zone`, on the career's third lap of the year. A lap moves the
/// weekdays on by one (365 days is 52 weeks and a day), and on this lap the
/// career calendar names every day as 2026 does, so these cases read the
/// operator's own timetable.
fn at(date: &str, hour: f64, zone: TimeZone) -> f64 {
    at_lap(date, hour, zone, 3)
}

fn at_lap(date: &str, hour: f64, zone: TimeZone, lap: u32) -> f64 {
    let d = NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap();
    let ordinal = f64::from(d.ordinal());
    let local = (ordinal - 80.0 + 365.0 * f64::from(lap)) * 24.0 + hour;
    local - zone.offset_h
}

fn sailing(from: &str, to: &str, now: f64) -> Sailing {
    sailing_on(from, to, now, FerryClock::CAREER)
}

fn sailing_on(from: &str, to: &str, now: f64, clock: FerryClock) -> Sailing {
    let zone = port_zone(get_world(), data(), from);
    next_sailing(route(from, to), zone, now, clock, 26.0).expect("a sailing")
}

fn local(h: f64, zone: TimeZone) -> (NaiveDate, f64) {
    let date = calendar_date(to_local(h, zone));
    (
        date.with_year(2026).unwrap(),
        to_local(h, zone).rem_euclid(24.0),
    )
}

fn sample() -> Sailing {
    Sailing {
        from: "BEL".into(),
        to: "HNS".into(),
        check_in_by_h: 10.0,
        departs_h: 13.0,
        arrives_h: 80.0,
    }
}

#[test]
fn transition_table() {
    use FerryEvent as E;
    use FerryPassage as S;
    let s = sample();
    let other = Sailing {
        departs_h: 200.0,
        ..sample()
    };
    let states = [
        S::None,
        S::Booked(s.clone()),
        S::Waiting(s.clone()),
        S::Aboard(s.clone()),
        S::Landed(s.clone()),
        S::Missed(s.clone()),
    ];
    let events = || {
        vec![
            E::Book(s.clone()),
            E::ReachDock(9.0),
            E::ReachDock(11.0),
            E::Sail,
            E::Dock,
            E::LeaveTerminal,
            E::Rebook(other.clone()),
            E::Cancel,
        ]
    };
    for state in &states {
        for event in events() {
            let expected = match (state, &event) {
                (S::None, E::Book(x)) => Some(S::Booked(x.clone())),
                (S::Booked(x), E::ReachDock(t)) if *t <= 10.0 => Some(S::Waiting(x.clone())),
                (S::Booked(x), E::ReachDock(_)) => Some(S::Missed(x.clone())),
                (S::Waiting(x), E::Sail) => Some(S::Aboard(x.clone())),
                (S::Aboard(x), E::Dock) => Some(S::Landed(x.clone())),
                (S::Landed(_), E::LeaveTerminal) => Some(S::None),
                (S::Missed(_), E::Rebook(x)) => Some(S::Booked(x.clone())),
                (S::Booked(_) | S::Missed(_), E::Cancel) => Some(S::None),
                _ => None,
            };
            assert_eq!(
                state.next(event.clone()),
                expected,
                "{} on {event:?}",
                state.key()
            );
        }
    }
}

#[test]
fn the_menu_page_moves_between_list_and_confirm() {
    let list = FerryMenuPage::Sailings;
    let confirm = list.next(FerryMenuEvent::Review("HNS".into())).unwrap();
    assert_eq!(confirm, FerryMenuPage::Confirm("HNS".into()));
    assert_eq!(
        confirm.next(FerryMenuEvent::Back),
        Some(FerryMenuPage::Sailings)
    );
    assert_eq!(list.next(FerryMenuEvent::Back), None);
    assert_eq!(confirm.next(FerryMenuEvent::Review("SGY".into())), None);
}

#[test]
fn the_file_loads_and_every_port_is_a_map_city() {
    let data = data();
    assert_eq!(data.operators[0].operator, "Alaska Marine Highway");
    assert_eq!(data.routes.len(), 28);
    let world = get_world();
    data.validate_cities(|key| world.cities.contains_key(key))
        .expect("ports are map cities");
}

#[test]
fn a_broken_copy_fails_naming_the_route() {
    let text = crate::data::data_resources::read_data_text(FERRIES_FILE).unwrap();
    let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
    value["operators"][0]["routes"][0]["sailings"][0]["departs"] = "25:00".into();
    let err = parse_ferries(&value.to_string()).unwrap_err().to_string();
    assert!(err.contains("route BEL to HNS"), "{err}");

    let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
    value["operators"][0]["routes"][2]["fare"]["source_url"] = "".into();
    let err = parse_ferries(&value.to_string()).unwrap_err().to_string();
    assert!(err.contains("route BEL to SGY fare"), "{err}");

    // A route that stops sailing for a month with no note.
    let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
    for pattern in [2, 3] {
        value["operators"][0]["routes"][0]["sailings"][pattern]["valid_to"] = "2026-06-30".into();
    }
    let err = parse_ferries(&value.to_string()).unwrap_err().to_string();
    assert!(err.contains("route BEL to HNS has no sailing"), "{err}");

    let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
    value["operators"][0]["ports"][0]["city"] = "nowhere_wa_us".into();
    let data = parse_ferries(&value.to_string()).unwrap();
    let world = get_world();
    let err = data
        .validate_cities(|key| world.cities.contains_key(key))
        .unwrap_err()
        .to_string();
    assert!(err.contains("port BEL"), "{err}");
}

#[test]
fn the_bellingham_cutoff_is_three_hours_before_sailing() {
    // Friday 10 July 2026; the ship sails at 6 PM Pacific.
    let before = sailing("BEL", "HNS", at("2026-07-10", 14.9, PACIFIC));
    assert_eq!(
        local(before.departs_h, PACIFIC),
        (NaiveDate::from_ymd_opt(2026, 7, 10).unwrap(), 18.0)
    );
    let after = sailing("BEL", "HNS", at("2026-07-10", 15.1, PACIFIC));
    assert_eq!(
        local(after.departs_h, PACIFIC).0,
        NaiveDate::from_ymd_opt(2026, 7, 17).unwrap()
    );
    assert!((before.check_in_by_h - (before.departs_h - 3.0)).abs() < 1e-9);
}

#[test]
fn the_arrival_is_on_the_far_port_clock() {
    // 3 July is a direct week (the summer graph's week of 11 May).
    let s = sailing("BEL", "SGY", at("2026-07-03", 8.0, PACIFIC));
    let (date, hour) = local(s.arrives_h, ALASKA);
    assert_eq!(date.weekday(), chrono::Weekday::Mon);
    assert!((12.0..15.0).contains(&hour), "{hour}");
    let (_, departs) = local(s.departs_h, PACIFIC);
    assert_eq!(departs, 18.0);
}

#[test]
fn the_week_with_no_bellingham_ship_names_december() {
    let s = sailing("BEL", "HNS", at("2026-11-26", 9.0, PACIFIC));
    assert_eq!(
        local(s.departs_h, PACIFIC).0,
        NaiveDate::from_ymd_opt(2026, 12, 4).unwrap()
    );
    let now = at("2026-11-26", 9.0, PACIFIC);
    let clock = FerryClock::CAREER;
    assert_eq!(
        day_text(clock, s.departs_h, now, PACIFIC),
        "Friday December 4"
    );
    assert_eq!(
        day_text(
            clock,
            sailing("BEL", "HNS", at("2026-07-08", 9.0, PACIFIC)).departs_h,
            at("2026-07-08", 9.0, PACIFIC),
            PACIFIC
        ),
        "Friday"
    );
}

#[test]
fn whittier_waits_out_the_aurora_overhaul() {
    // Valdez in October: the next crossing is after the overhaul, which
    // the calendar finds by wrapping into January. The next lap names each
    // date a weekday later, and the week of the operator's first sailing
    // (Sunday 18 January) is the game's week from Monday 19 January.
    let now = at("2026-10-05", 9.0, ALASKA);
    let s = sailing("VDZ", "WTR", now);
    let (date, _) = local(s.departs_h, ALASKA);
    assert_eq!(date, NaiveDate::from_ymd_opt(2026, 1, 24).unwrap());
    assert_eq!(
        day_text(FerryClock::CAREER, s.departs_h, now, ALASKA),
        "Sunday January 24"
    );
    // A summer Monday sails the same day.
    let s = sailing("WTR", "VDZ", at("2026-07-06", 9.0, ALASKA));
    assert_eq!(
        local(s.departs_h, ALASKA).0,
        NaiveDate::from_ymd_opt(2026, 7, 6).unwrap()
    );
}

#[test]
fn the_season_change_moves_the_lynn_canal_days() {
    // Thursday 30 April: winter has no Thursday day boat; Friday 1 May
    // is summer's, at summer's time.
    let s = sailing("HNS", "SGY", at("2026-04-30", 13.0, ALASKA));
    assert_eq!(
        local(s.departs_h, ALASKA),
        (NaiveDate::from_ymd_opt(2026, 5, 1).unwrap(), 12.25)
    );
}

#[test]
fn the_year_end_wraps_into_the_same_timetable() {
    // After the last Friday of 2026 the calendar comes round to January,
    // a weekday later on the next lap: 1 January is the game's Friday.
    let now = at("2026-12-26", 9.0, PACIFIC);
    let s = sailing("BEL", "HNS", now);
    let (date, _) = local(s.departs_h, PACIFIC);
    assert_eq!(date, NaiveDate::from_ymd_opt(2026, 1, 1).unwrap());
    assert!(s.departs_h > now);
    assert_eq!(
        day_text(FerryClock::CAREER, s.departs_h, now, PACIFIC),
        "Friday"
    );
}

#[test]
fn the_fare_follows_the_cab_or_the_published_loaded_length() {
    let data = data();
    let day = truck_length_ft(data, "box_day_cab_starter", false);
    let lengths = &data.tractor_length_ft;
    let sleeper = truck_length_ft(data, "no_such_truck", false);
    assert_eq!(sleeper, lengths.sleeper);
    assert!(day == lengths.day_cab || day == lengths.sleeper);
    // Under a load the truck is the published tractor with a 48-foot
    // semitrailer, never the two lengths added end to end.
    let with_trailer = truck_length_ft(data, "no_such_truck", true);
    assert_eq!(with_trailer, 69.0);
    assert!(with_trailer < lengths.sleeper + 48.0);
    let r = route("BEL", "HNS");
    assert!(fare_for(r, with_trailer).unwrap() > fare_for(r, sleeper).unwrap());
}

#[test]
fn spans_read_in_days_past_a_day() {
    assert_eq!(span_text(75.0), "1 hour 15 minutes");
    assert_eq!(span_text(24.0 * 60.0), "1 day");
    assert_eq!(span_text(69.0 * 60.0 + 20.0), "2 days 21 hours");
}

fn traveller(city: &str) -> Profile {
    let mut p = Profile::named_in("Ferry", city);
    p.set_money(6_000.0);
    p.game_hours = at("2026-07-10", 9.0, PACIFIC);
    p
}

#[test]
fn the_long_crossing_lands_the_career_in_alaska_rested() {
    let world = get_world();
    let mut p = traveller("bellingham_wa_us");
    p.hos.on_duty(600.0);
    p.fatigue = 60.0;
    p.dispatch_board_cache = Some(serde_json::json!({}));
    let s = sailing("BEL", "HNS", p.game_hours);
    let start = p.game_hours;
    let out = apply_passage(&mut p, world, data(), &s, 900.0).expect("passage");
    assert_eq!(p.money(), 5_100.0);
    assert_eq!(p.game_hours, s.arrives_h);
    assert_eq!(p.current_city, "haines_ak_us");
    assert_eq!(p.parked_facility, data().port("HNS").unwrap().terminal);
    assert_eq!(p.parked_at(world).name, p.parked_facility);
    assert!(p.dispatch_board_cache.is_none());
    assert_eq!(p.hos.rules, HosRules::Alaska);
    assert_eq!(out.rules_changed, Some(HosRules::Alaska));
    assert_eq!(out.zone_changed.map(|z| z.key), Some("alaska"));
    assert!(out.cycle_restarted);
    assert!(p.fatigue < 1.0, "{}", p.fatigue);
    let last = p.duty_log.segments.last().unwrap();
    assert_eq!(last.status, "off_duty");
    assert_eq!(last.note, FERRY_DUTY_NOTE);
    assert_eq!((last.start_hour, last.end_hour), (start, s.arrives_h));
    assert!((out.span_min - (s.arrives_h - start) * 60.0).abs() < 1e-6);
}

#[test]
fn the_short_crossing_does_not_restart_the_cycle() {
    let world = get_world();
    let mut p = traveller("haines_ak_us");
    p.game_hours = at("2026-07-10", 9.0, ALASKA);
    p.hos.set_rules(HosRules::Alaska);
    p.hos.on_duty(600.0);
    let s = sailing("HNS", "SGY", p.game_hours);
    let out = apply_passage(&mut p, world, data(), &s, 150.0).expect("passage");
    assert!(!out.cycle_restarted);
    assert_eq!(out.rules_changed, None);
    assert_eq!(out.zone_changed, None);
    assert_eq!(p.current_city, "skagway_ak_us");
}

/// Bellingham in July at what the game calls Friday 3 PM Pacific, on the
/// first lap, whose weekdays are not 2026's.
fn career_friday_3pm() -> f64 {
    (1..=31)
        .map(|d| at_lap(&format!("2026-07-{d:02}"), 15.0, PACIFIC, 1))
        .find(|h| crate::sim::season::weekday_name(to_local(*h, PACIFIC)) == "Friday")
        .expect("July has a Friday")
}

#[test]
fn the_ship_sails_on_the_day_the_game_calls_friday() {
    let now = career_friday_3pm();
    let clock = FerryClock::CAREER;
    let s = sailing_on("BEL", "SGY", now, clock);
    assert_eq!(
        day_and_time_text(clock, s.departs_h, now, PACIFIC),
        "Friday 6 PM"
    );
    let span = s.arrives_h - now;
    assert!(
        (span - (3.0 + s.crossing_minutes() / 60.0)).abs() < 1e-9,
        "{span}"
    );
    // The docking day is the one the rest of the game names.
    assert_eq!(
        day_text(clock, s.arrives_h, s.arrives_h, ALASKA),
        crate::sim::season::weekday_name(s.arrives_h)
    );
}

#[test]
fn a_live_calendar_sails_on_the_real_friday() {
    // Friday 10 July 2026, 3 PM Pacific (6 PM Eastern), with the career
    // clock somewhere else entirely.
    let real = NaiveDate::from_ymd_opt(2026, 7, 10)
        .unwrap()
        .and_hms_opt(18, 0, 0)
        .unwrap();
    let now = career_friday_3pm() + 1_000.0;
    let clock = FerryClock {
        shift_h: crate::sim::season::real_clock_game_hours(Some(real)) - now,
        live_now: Some(real),
    };
    let s = sailing_on("BEL", "SGY", now, clock);
    let now_cal = now + clock.shift_h;
    assert_eq!(
        day_and_time_text(clock, s.departs_h + clock.shift_h, now_cal, PACIFIC),
        "Friday 6 PM"
    );
    let span = s.arrives_h - now;
    assert!(
        (span - (3.0 + s.crossing_minutes() / 60.0)).abs() < 1e-9,
        "{span}"
    );
    let docked = s.arrives_h + clock.shift_h;
    assert_eq!(
        day_text(clock, docked, docked, ALASKA),
        crate::sim::season::real_weekday_name(docked, Some(real))
    );
}

#[test]
fn a_second_lap_still_agrees_with_the_game_weekday() {
    let clock = FerryClock::CAREER;
    let now = career_friday_3pm() + 365.0 * 24.0;
    let s = sailing_on("BEL", "HNS", now, clock);
    assert_eq!(
        day_text(clock, s.departs_h, now, PACIFIC),
        crate::sim::season::weekday_name(s.departs_h)
    );
    assert_eq!(day_text(clock, s.departs_h, now, PACIFIC), "Friday");
}

#[test]
fn every_week_has_one_bellingham_ship_each_way_on_any_weekday_alignment() {
    let jan_1 = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    for (from, to) in [
        ("BEL", "HNS"),
        ("HNS", "BEL"),
        ("BEL", "SGY"),
        ("SGY", "BEL"),
    ] {
        let r = route(from, to);
        for shift in 0..7_i64 {
            // Thursday 1 January moved on `shift` days.
            let first = (3 + shift) % 7;
            let mut weeks: std::collections::BTreeMap<i64, (usize, bool)> = Default::default();
            for i in 0..730_i64 {
                let weekday = Weekday::try_from(((first + i) % 7) as u8).unwrap();
                let day = CalendarDay {
                    date: jan_1 + chrono::Duration::days(i % 365),
                    weekday,
                };
                let week = weeks.entry((i + first) / 7).or_default();
                week.0 += r.departures_on(day).len();
                week.1 |= r.cancelled_on(day);
            }
            for (week, (count, broken)) in weeks {
                // The first and last weeks are cut by the two laps' ends.
                if week == 0 || week == (729 + first) / 7 {
                    continue;
                }
                if broken {
                    assert!(count <= 1, "{from} to {to}, shift {shift}, week {week}");
                } else {
                    assert_eq!(count, 1, "{from} to {to}, shift {shift}, week {week}");
                }
            }
        }
    }
}

#[test]
fn a_crossing_over_five_hours_under_canadian_rules_is_sleeper_berth() {
    // (rules at boarding, crossing minutes, logged as)
    let rows = [
        (HosRules::Us, 3_000.0, PassageDuty::OffDuty),
        (HosRules::Alaska, 3_000.0, PassageDuty::OffDuty),
        (HosRules::CanadaSouth60, 300.0, PassageDuty::OffDuty),
        (HosRules::CanadaSouth60, 301.0, PassageDuty::SleeperBerth),
        (HosRules::CanadaNorth60, 420.0, PassageDuty::SleeperBerth),
        (HosRules::CanadaSouth60, 135.0, PassageDuty::OffDuty),
    ];
    for (rules, minutes, expected) in rows {
        assert_eq!(
            passage_duty_status(rules, minutes),
            expected,
            "{rules:?} {minutes}"
        );
    }
    assert_eq!(PassageDuty::SleeperBerth.key(), "sleeper_berth");
    assert_eq!(PassageDuty::OffDuty.key(), "off_duty");
}

#[test]
fn a_passage_is_logged_by_the_rules_where_it_boards() {
    // North Sydney is in Nova Scotia: the 7-hour Marine Atlantic crossing
    // is sleeper berth whatever the logbook last ran under. Bellingham is
    // in Washington: its passage stays off duty.
    let world = get_world();
    let clock = FerryClock::CAREER;
    let nsy = sailing_on("NSY", "PAB", 0.0, clock);
    assert!(boarding_rules(world, data(), &nsy).is_canadian());
    assert_eq!(sailing_duty(world, data(), &nsy), PassageDuty::SleeperBerth);
    let bel = sailing_on("BEL", "HNS", 0.0, clock);
    assert_eq!(boarding_rules(world, data(), &bel), HosRules::Us);
    assert_eq!(sailing_duty(world, data(), &bel), PassageDuty::OffDuty);
}

/// Tsawwassen to Duke Point keeps its published local times on British
/// Columbia's year-round clock. `before` is the old UTC-8 clock, read the
/// same way; the timetable is local, so only the Eastern hour moves.
#[test]
fn tsawwassen_sailings_keep_their_local_times_on_the_new_clock() {
    use crate::sim::timezones::BC_PACIFIC;
    let zone = port_zone(get_world(), data(), "TSA");
    assert_eq!(zone, BC_PACIFIC);
    let now = at("2026-01-15", 6.0, zone);
    let after = next_sailing(route("TSA", "DUK"), zone, now, FerryClock::CAREER, 26.0).unwrap();
    let before_now = at("2026-01-15", 6.0, PACIFIC);
    let before = next_sailing(
        route("TSA", "DUK"),
        PACIFIC,
        before_now,
        FerryClock::CAREER,
        26.0,
    )
    .unwrap();
    let text =
        |s: &Sailing, z: TimeZone, n: f64| day_and_time_text(FerryClock::CAREER, s.departs_h, n, z);
    println!(
        "Tsawwassen to Duke Point, 6 AM January 15: before {} (Eastern hour {:.2}), after {} (Eastern hour {:.2})",
        text(&before, PACIFIC, before_now),
        before.departs_h.rem_euclid(24.0),
        text(&after, zone, now),
        after.departs_h.rem_euclid(24.0),
    );
    assert_eq!(text(&before, PACIFIC, before_now), text(&after, zone, now));
    assert_eq!(after.departs_h - now, before.departs_h - before_now);
}
