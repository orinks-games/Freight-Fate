//! The ferry foundation: several operators in one file, fares in an
//! operator's own currency and shape, timetables as day-pattern calendars,
//! and a freight rule per operator or route. The Alaska file's own cases
//! are in `sim::ferry`'s tests.

use super::*;
use crate::data::world::get_world;
use crate::models::enforcement::CAD_PER_USD;

const SOURCE: &str =
    r#""source_url": "https://example.org/", "access_date": "2026-12-09", "kind": "read""#;

/// A two-operator file: a US operator with weekly sailings and banded
/// fares, and a Canadian one with a day-pattern calendar, a per-metre fare
/// with the driver included, a surcharge and its own freight rule.
fn two_operators() -> String {
    format!(
        r#"{{
  "tractor_length_ft": {{"day_cab": 20, "sleeper": 26, {SOURCE}}},
  "loaded_length_ft": {{"value": 69.0, {SOURCE}}},
  "operators": [
    {{
      "operator": "Test Ferries", {SOURCE}, "currency": "USD",
      "ports": [
        {{"code": "AAA", "city": "a", "terminal": "A Terminal", {SOURCE}}},
        {{"code": "BBB", "city": "b", "terminal": "B Terminal", {SOURCE}}}
      ],
      "load_limits": {{
        "max_trailer_ft": {{"value": 48, {SOURCE}}},
        "max_gross_lb": {{"value": 70000, {SOURCE}}}
      }},
      "routes": [
        {{"from": "AAA", "to": "BBB", "check_in_minutes": 60, "check_in": {{{SOURCE}}},
          "fare": {{"driver": 50, "bands": [{{"up_to_ft": 30, "amount": 300}}, {{"up_to_ft": 70, "amount": 900}}], {SOURCE}}},
          "sailings": [{{"valid_from": "2026-01-01", "valid_to": "2026-12-31",
            "weekdays": ["Monday", "Thursday"], "departs": "08:00", "crossing_minutes": 120,
            "vehicle_limit": {{"max_length_ft": 75, {SOURCE}}}, {SOURCE}}}]}},
        {{"from": "BBB", "to": "AAA", "check_in_minutes": 60, "check_in": {{{SOURCE}}},
          "fare": {{"driver": 50, "bands": [{{"up_to_ft": 70, "amount": 900}}], {SOURCE}}},
          "sailings": [{{"valid_from": "2026-01-01", "valid_to": "2026-12-31",
            "weekdays": ["Tuesday", "Friday"], "departs": "08:00", "crossing_minutes": 120,
            "vehicle_limit": {{"max_length_ft": 75, {SOURCE}}}, {SOURCE}}}]}}
      ]
    }},
    {{
      "operator": "Canadian Test Ferries", {SOURCE}, "currency": "CAD",
      "freight": "all_but_placarded",
      "ports": [
        {{"code": "CCC", "city": "c", "terminal": "C Terminal", {SOURCE}}},
        {{"code": "DDD", "city": "d", "terminal": "D Terminal", {SOURCE}}}
      ],
      "load_limits": {{
        "max_trailer_ft": {{"value": 53, {SOURCE}}},
        "max_gross_lb": {{"value": 140000, {SOURCE}}}
      }},
      "routes": [
        {{"from": "CCC", "to": "DDD", "check_in_minutes": 30, "check_in": {{{SOURCE}}},
          "fare": {{"driver_included": true,
            "length_rate": {{"base": 23.60, "per_unit": 23.10, "unit": "m", "up_to": 24}},
            "surcharge_percent": {{"value": 5, {SOURCE}}}, {SOURCE}}},
          "day_patterns": [
            {{"name": "winter", "departs": ["06:00", "14:00"], "crossing_minutes": 135,
              "vehicle_limit": {{"max_length_ft": 80, {SOURCE}}}, {SOURCE}}},
            {{"name": "summer", "departs": ["06:00", "10:00", "14:00", "18:00"], "crossing_minutes": 135,
              "vehicle_limit": {{"max_length_ft": 80, {SOURCE}}}, {SOURCE}}}
          ],
          "calendar": [
            {{"from": "2026-12-25", "to": "2026-12-25", "pattern": "winter",
              "source_url": "https://example.org/", "access_date": "2026-12-09", "kind": "assumed",
              "note": "No timetable for the holiday; the winter day is assumed."}},
            {{"from": "2026-06-01", "to": "2026-09-30", "pattern": "summer", {SOURCE}}},
            {{"from": "2026-01-01", "to": "2026-12-31", "pattern": "winter", {SOURCE}}}
          ]}},
        {{"from": "DDD", "to": "CCC", "check_in_minutes": 30, "check_in": {{{SOURCE}}},
          "freight": "road_list",
          "fare": {{"driver": 21, "length_rate": {{"base": 0, "per_unit": 8, "unit": "ft"}}, {SOURCE}}},
          "sailings": [{{"valid_from": "2026-01-01", "valid_to": "2026-12-31",
            "weekdays": ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"],
            "departs": "09:00", "crossing_minutes": 400,
            "vehicle_limit": {{"max_length_ft": 80, {SOURCE}}}, {SOURCE}}}]}}
      ]
    }}
  ]
}}"#
    )
}

fn parsed() -> FerryData {
    parse_ferries(&two_operators()).expect("the two-operator file loads")
}

fn day(date: &str) -> CalendarDay {
    CalendarDay::on_2026(NaiveDate::parse_from_str(date, "%Y-%m-%d").unwrap())
}

#[test]
fn every_operators_ports_and_routes_load_into_one_list_each() {
    let data = parsed();
    assert_eq!(data.operators.len(), 2);
    assert_eq!(data.ports.len(), 4);
    assert_eq!(data.routes.len(), 4);
    let cross = data.route("CCC", "DDD").unwrap();
    assert_eq!(data.operator_of(cross).operator, "Canadian Test Ferries");
    assert_eq!(data.port("DDD").unwrap().operator, 1);
    assert_eq!(cross.currency, Currency::Cad);
    assert_eq!(data.route("AAA", "BBB").unwrap().currency, Currency::Usd);
}

#[test]
fn a_canadian_fare_is_spoken_in_its_own_currency_and_paid_in_us_dollars() {
    let data = parsed();
    let route = data.route("CCC", "DDD").unwrap();
    // 69 feet is 21.0312 m: 23.60 + 23.10 x 21.0312, plus 5 percent, the
    // driver included.
    let cad = route.fare_local(69.0).unwrap();
    let expected = (23.60 + 23.10 * 69.0 * 0.3048) * 1.05;
    assert!((cad - expected).abs() < 1e-9, "{cad}");
    let usd = route.fare_usd(69.0).unwrap();
    assert!((usd - cad / CAD_PER_USD).abs() < 1e-9, "{usd}");
    // Past the rate's 24 metres there is no fare.
    assert!(route.fare_local(80.0).is_none());
    // A per-foot rate with a separate driver charge.
    let back = data.route("DDD", "CCC").unwrap();
    assert!((back.fare_local(69.0).unwrap() - (8.0 * 69.0 + 21.0)).abs() < 1e-9);
    // The US operator's bands are unchanged: dollars in, dollars out.
    let us = data.route("AAA", "BBB").unwrap();
    assert_eq!(us.fare_usd(26.0), Some(350.0));
    assert_eq!(us.fare_usd(69.0), Some(950.0));
}

#[test]
fn a_calendar_gives_each_day_its_patterns_departures_and_the_first_entry_wins() {
    let data = parsed();
    let route = data.route("CCC", "DDD").unwrap();
    let times = |date: &str| -> Vec<u32> {
        route
            .departures_on(day(date))
            .iter()
            .map(|d| d.departs_minute)
            .collect()
    };
    assert_eq!(times("2026-07-15"), vec![360, 600, 840, 1080]);
    assert_eq!(times("2026-02-02"), vec![360, 840]);
    // Christmas is listed before the year-long winter run, with its own kind.
    assert_eq!(times("2026-12-25"), vec![360, 840]);
    assert_eq!(route.calendar[0].source.kind, ValueKind::Assumed);
    assert_eq!(FerryData::shortest_crossing_minutes(route, 69.0), Some(135));
}

#[test]
fn the_freight_rule_is_the_operators_unless_the_route_names_its_own() {
    let data = parsed();
    let rule = |from: &str, to: &str| data.route_freight(data.route(from, to).unwrap());
    assert_eq!(rule("AAA", "BBB").rule, FreightRule::RoadList);
    assert_eq!(rule("CCC", "DDD").rule, FreightRule::AllButPlacarded);
    assert_eq!(rule("DDD", "CCC").rule, FreightRule::RoadList);
    assert_eq!(rule("CCC", "DDD").max_trailer_ft, 53.0);
    assert_eq!(
        data.max_gross_lb(data.route("AAA", "BBB").unwrap()),
        70_000.0
    );
}

#[test]
fn a_broken_operator_block_fails_naming_what_is_wrong() {
    let broken = |edit: &dyn Fn(&mut serde_json::Value)| -> String {
        let mut value: serde_json::Value = serde_json::from_str(&two_operators()).unwrap();
        edit(&mut value);
        parse_ferries(&value.to_string()).unwrap_err().to_string()
    };
    let err = broken(&|v| v["operators"][1]["ports"][0]["code"] = "AAA".into());
    assert!(err.contains("port AAA is listed twice"), "{err}");
    let err = broken(&|v| v["operators"][1]["routes"][0]["to"] = "BBB".into());
    assert!(err.contains("its operator does not list"), "{err}");
    let err = broken(&|v| v["operators"][1]["routes"][0]["fare"]["driver_included"] = false.into());
    assert!(err.contains("needs a driver fare"), "{err}");
    let err =
        broken(&|v| v["operators"][1]["routes"][0]["calendar"][1]["pattern"] = "spring".into());
    assert!(err.contains("names day pattern spring"), "{err}");
    let err = broken(&|v| {
        v["operators"][1]["routes"][0]["fare"]["bands"] =
            serde_json::json!([{"up_to_ft": 70, "amount": 900}])
    });
    assert!(err.contains("both a length rate and length bands"), "{err}");
    let err = broken(&|v| v["operators"][1]["currency"] = "EUR".into());
    assert!(err.contains("unknown variant"), "{err}");
}

#[test]
fn the_shipped_file_keeps_the_alaska_marine_highway_as_it_was() {
    let data = super::ferries().expect("ferries.json loads");
    let amhs = &data.operators[0];
    assert_eq!(amhs.operator, "Alaska Marine Highway");
    assert_eq!(amhs.currency, Currency::Usd);
    assert_eq!(amhs.freight, FreightRule::RoadList);
    assert!(!amhs.border_loads);
    assert_eq!(data.loaded_length_ft(), 69.0);
    for route in data.routes.iter().filter(|r| r.operator == 0) {
        assert_eq!(data.route_freight(route).max_trailer_ft, 48.0);
        assert_eq!(data.max_gross_lb(route), 70_000.0);
        assert!(route.calendar.is_empty() && route.freight.is_none());
    }
}

#[test]
fn every_map_town_is_on_the_mainland_but_the_towns_no_road_reaches() {
    let world = get_world();
    let data = super::ferries().expect("ferries.json loads");
    let off: Vec<&String> = world
        .cities
        .keys()
        .filter(|key| !world.on_mainland(key))
        .collect();
    for key in &off {
        assert!(
            data.ferry_only(world, key) || data.port_in(key).is_some() || {
                // An island's towns: in a part some ferry port shares.
                data.ports
                    .iter()
                    .any(|p| world.same_road_part(&p.city, key))
            },
            "{key} is cut off from the mainland and no ship reaches it"
        );
    }
    assert!(world.on_mainland("anchorage_ak_us"));
    assert!(world.on_mainland("toronto_on_ca"));
    assert!(!world.on_mainland("juneau_ak_us"));
    assert!(!world.same_road_part("juneau_ak_us", "ketchikan_ak_us"));
    assert!(world.same_road_part("haines_ak_us", "bellingham_wa_us"));
}
