use std::collections::HashSet;

use super::*;
use crate::pyjson::{self, Options};
use crate::world::corrections::ledger::parse_limit_ledger;

/// A 20-mile leg running east along latitude 40, as the bake tests use.
fn leg_line() -> LegLine {
    let points = (0..=200)
        .map(|i| (40.0, -100.0 + f64::from(i) * 0.0019))
        .collect();
    LegLine::new(points)
}

fn leg_json(crossings: &str) -> Value {
    let miles = leg_line().length_m() / crate::world::osm::geo::M_PER_MI;
    pyjson::loads(&format!(
        r#"{{"from": "a", "to": "b", "miles": {miles}, "corridor": {{"state_crossings": [{crossings}]}}}}"#
    ))
    .unwrap()
}

fn miles() -> f64 {
    leg_json("").get("miles").and_then(Value::as_f64).unwrap()
}

/// One record over `[from, to)`, with its ends placed on the test road.
fn record(from: f64, to: f64, extra: &str) -> LimitRecord {
    let line = leg_line();
    let (s, e) = (line.point_at(from, miles()), line.point_at(to, miles()));
    let text = format!(
        r#"{{"leg": "a:b", "from_mi": {from:?}, "to_mi": {to:?}, "start": [{}, {}], "end": [{}, {}], "mph": 65, "hgv": false, "kind": "read", "agency": "State DOT", "dataset": "Speed zones", "url": "https://example.org/zones", "date_read": "2026-12-09", "replaced": [{{"at_mi": {from:?}, "mph": 25}}], "origin": "audit", "verdict": "corrected"{extra}}}"#,
        s.0, s.1, e.0, e.1
    );
    let text = if extra.contains("\"mph\"") {
        text.replacen("\"mph\": 65, ", "", 1)
    } else {
        text
    };
    let text = if extra.contains("\"hgv\"") {
        text.replacen("\"hgv\": false, ", "", 1)
    } else {
        text
    };
    parse_limit_ledger(&text).unwrap().remove(0)
}

fn rows(postings: &[(f64, Option<i64>, bool)]) -> Vec<Value> {
    postings
        .iter()
        .map(|(at, mph, hgv)| {
            let mut o = Object::new();
            o.insert("at_mi", Value::Float(*at));
            match mph {
                Some(m) => {
                    o.insert("mph", Value::Int(i128::from(*m)));
                    o.insert("source", Value::Str("OpenStreetMap maxspeed tags".into()));
                    o.insert("hgv", Value::Bool(*hgv));
                }
                None => o.insert("mph", Value::Null),
            }
            Value::Object(o)
        })
        .collect()
}

fn steps(rows: &[Value]) -> Vec<(f64, Option<i64>)> {
    rows.iter().map(|r| (at(r), mph_of(r))).collect()
}

fn text(rows: &[Value]) -> String {
    rows.iter()
        .map(|r| pyjson::dumps(r, &Options::compact()))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_span_reads_the_record_and_the_road_after_it_resumes() {
    let before = rows(&[
        (0.0, Some(35), false),
        (2.0, Some(65), false),
        (8.0, Some(25), false),
        (11.0, Some(45), false),
        (14.0, Some(65), false),
    ]);
    let rec = record(8.0, 12.0, "");
    let after = apply(&before, &rec, miles(), RowShape::World);
    // The 25 and the 45 that began inside are gone; at 12 the 45 that was
    // in force there resumes until the 65 at 14.
    assert_eq!(
        steps(&after),
        vec![
            (0.0, Some(35)),
            (2.0, Some(65)),
            (8.0, Some(65)),
            (12.0, Some(45)),
            (14.0, Some(65)),
        ]
    );
    let src = after[2].get("source").map(Value::py_str).unwrap();
    assert_eq!(
        src, "Agency read: State DOT, Speed zones, read 2026-12-09.",
        "one plain sentence naming the agency, dataset and date"
    );
    assert!((miles_changed(&before, &rec, miles()) - 4.0).abs() < 1e-9);
}

#[test]
fn applying_twice_gives_the_same_bytes() {
    let before = rows(&[
        (0.0, Some(35), false),
        (5.0, Some(25), false),
        (6.0, None, false),
        (9.0, Some(55), false),
    ]);
    let rec = record(5.0, 7.5, "");
    let once = apply(&before, &rec, miles(), RowShape::World);
    let twice = apply(&once, &rec, miles(), RowShape::World);
    assert_eq!(text(&once), text(&twice));
    // The gap that was in force at 7.5 resumes there.
    assert_eq!(
        steps(&once),
        vec![
            (0.0, Some(35)),
            (5.0, Some(65)),
            (7.5, None),
            (9.0, Some(55))
        ]
    );
    assert_eq!(miles_changed(&once, &rec, miles()), 0.0);
    let id = "a:b";
    let play = apply(&once, &rec, miles(), RowShape::Gameplay(id));
    // The gameplay rows come back from their file with sorted keys; a row
    // the step writes must compare equal to its own read-back.
    let back: Vec<Value> = play
        .iter()
        .map(|r| pyjson::loads(&pyjson::dumps(r, &Options::compact().sorted())).unwrap())
        .collect();
    assert_eq!(apply(&back, &rec, miles(), RowShape::Gameplay(id)), back);
    assert_eq!(
        text(&play),
        text(&apply(&play, &rec, miles(), RowShape::Gameplay(id)))
    );
}

#[test]
fn a_span_at_either_leg_end() {
    let before = rows(&[(0.0, Some(25), false), (3.0, Some(65), false)]);
    // From mile 0: the street posting is replaced and the 65 resumes at 3.
    let start = record(0.0, 2.0, "");
    assert_eq!(
        steps(&apply(&before, &start, miles(), RowShape::World)),
        vec![(0.0, Some(65)), (2.0, Some(25)), (3.0, Some(65))]
    );
    // To the leg's end: nothing to resume.
    let end = record(15.0, miles(), "");
    assert_eq!(
        steps(&apply(&before, &end, miles(), RowShape::World)),
        vec![(0.0, Some(25)), (3.0, Some(65)), (15.0, Some(65))]
    );
    // Before the first posting the road past the span goes back to the
    // game's unposted rule, not the record's value.
    let late = rows(&[(10.0, Some(45), false)]);
    assert_eq!(
        steps(&apply(&late, &start, miles(), RowShape::World)),
        vec![(0.0, Some(65)), (2.0, None), (10.0, Some(45))]
    );
}

#[test]
fn a_car_value_never_covers_a_truck_limit() {
    let truck = rows(&[(0.0, Some(55), true), (10.0, Some(65), false)]);
    let car = record(4.0, 8.0, "");
    let err = truck_guard(&truck, &car).expect("refused");
    assert!(err.contains("truck limit 55"), "{err}");
    // Starting inside the span counts too.
    let inside = rows(&[(0.0, Some(45), false), (5.0, Some(55), true)]);
    assert!(truck_guard(&inside, &car).is_some());
    // A truck record may replace a truck posting.
    let truck_rec = record(4.0, 8.0, r#", "hgv": true"#);
    assert!(truck_guard(&truck, &truck_rec).is_none());
    // A truck posting that ends where the span starts is not covered.
    let before = rows(&[(0.0, Some(55), true), (4.0, Some(25), false)]);
    assert!(truck_guard(&before, &car).is_none());
}

#[test]
fn a_misplaced_span_is_refused() {
    let canadian = HashSet::new();
    let leg = leg_json("");
    let good = record(4.0, 8.0, "");
    assert!(check_on_leg(&good, &leg, Some(&leg_line()), &canadian).is_empty());
    // Move the end about 0.2 miles along the road: some 320 m off.
    let mut bad = good.clone();
    bad.span.end = leg_line().point_at(8.2, miles());
    let errors = check_on_leg(&bad, &leg, Some(&leg_line()), &canadian);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("`end` is"), "{errors:?}");
    // A leg with no road to measure against is refused too.
    assert!(!check_on_leg(&good, &leg, None, &canadian).is_empty());
    // And a span past the leg's end.
    let mut long = good.clone();
    long.span.to_mi = miles() + 1.0;
    long.span.end = leg_line().point_at(miles(), miles());
    let errors = check_on_leg(&long, &leg, Some(&leg_line()), &canadian);
    assert!(
        errors.iter().any(|e| e.contains("past the leg's end")),
        "{errors:?}"
    );
}

#[test]
fn a_canadian_span_carries_its_kmh() {
    let canadian: HashSet<String> = ["Ontario".to_string()].into_iter().collect();
    let ontario = leg_json(r#"{"at_mi": 0.0, "from_state": "Ontario", "state": "Ontario"}"#);
    let line = leg_line();
    let mph_only = record(4.0, 8.0, "");
    let errors = check_on_leg(&mph_only, &ontario, Some(&line), &canadian);
    assert!(
        errors.iter().any(|e| e.contains("needs `kmh`")),
        "{errors:?}"
    );
    let signed = record(4.0, 8.0, r#", "mph": 55, "kmh": 90"#);
    assert!(check_on_leg(&signed, &ontario, Some(&line), &canadian).is_empty());
    // The sign's number rides on the posting, as the bake writes it.
    let after = apply(
        &rows(&[(0.0, Some(50), false)]),
        &signed,
        miles(),
        RowShape::World,
    );
    assert_eq!(
        pyjson::dumps(&after[1], &Options::compact()),
        r#"{"at_mi": 4.0, "mph": 55, "kmh": 90, "source": "Agency read: State DOT, Speed zones, read 2026-12-09.", "hgv": false}"#
    );
    // And km/h on a US span is refused.
    let us = leg_json("");
    let errors = check_on_leg(&signed, &us, Some(&line), &canadian);
    assert!(
        errors
            .iter()
            .any(|e| e.contains("only for a span in Canada")),
        "{errors:?}"
    );
}

#[test]
fn a_rejected_record_keeps_our_value_over_a_re_read() {
    let rec = record(4.0, 8.0, "").span.clone();
    let mut rejected = record(4.0, 8.0, "");
    rejected.span = SpanRecord {
        verdict: super::super::ledger::Verdict::Rejected,
        ..rec
    };
    // A fresh read that came back with the refused 25.
    let fresh = rows(&[
        (0.0, Some(65), false),
        (4.0, Some(25), false),
        (8.0, Some(65), false),
    ]);
    assert_eq!(
        agreement(&fresh, &rejected),
        Agreement::Disagrees(vec![(Some(25), false)])
    );
    assert_eq!(replaced_values(&rejected), vec![(Some(25), false)]);
    let after = apply(&fresh, &rejected, miles(), RowShape::World);
    assert_eq!(
        steps(&after),
        vec![(0.0, Some(65)), (4.0, Some(65)), (8.0, Some(65))]
    );
    assert_eq!(agreement(&after, &rejected), Agreement::Agrees);
}

#[test]
fn an_assumed_record_says_so_in_its_source() {
    let mut rec = record(4.0, 8.0, "");
    rec.span.kind = Kind::Assumed;
    rec.span.agency = "Arizona Revised Statutes 28-702.04".into();
    rec.span.dataset = String::new();
    rec.span.date_read = "2026-12-09".into();
    assert_eq!(
        source_of(&rec.span),
        "Assumed (statute default): Arizona Revised Statutes 28-702.04, read 2026-12-09."
    );
}

#[test]
fn a_derived_record_says_so_in_its_source() {
    let mut rec = record(4.0, 8.0, "");
    rec.span.kind = Kind::Derived;
    rec.span.agency = "Colorado Department of Transportation (CDOT)".into();
    rec.span.dataset = "Highways layer reads 65 mph here; OpenStreetMap, edited 2026, reads 55. \
                        The lower of the two stands"
        .into();
    rec.span.date_read = "2026-12-09".into();
    let source = source_of(&rec.span);
    assert!(source.starts_with(DERIVED_PREFIX), "{source}");
    assert_eq!(
        source,
        "Derived (lower of two sources): Colorado Department of Transportation (CDOT), \
         Highways layer reads 65 mph here; OpenStreetMap, edited 2026, reads 55. The lower of \
         the two stands, read 2026-12-09."
    );
    // Not an agency reading: the loader does not treat it as one.
    assert!(!source.starts_with(READ_PREFIX));
}

#[test]
fn agreement_compares_the_truck_flag_too() {
    let rec = record(4.0, 8.0, "");
    // The right number as a truck limit is not the pinned car value.
    let truck = rows(&[(0.0, Some(65), true)]);
    assert_eq!(
        agreement(&truck, &rec),
        Agreement::Disagrees(vec![(Some(65), true)])
    );
    let car = rows(&[(0.0, Some(65), false)]);
    assert_eq!(agreement(&car, &rec), Agreement::Agrees);
}

#[test]
fn a_confirmed_record_rewrites_the_source_and_leaves_the_number() {
    let before = rows(&[
        (0.0, Some(35), false),
        (2.0, Some(65), false),
        (5.0, Some(65), false),
        (10.0, Some(55), false),
    ]);
    let mut rec = record(3.0, 8.0, "");
    rec.span.verdict = super::super::ledger::Verdict::Confirmed;
    assert_eq!(miles_changed(&before, &rec, miles()), 0.0);
    let after = apply(&before, &rec, miles(), RowShape::World);
    // The same number all the way; the agency's reading from 3 to 8.
    assert_eq!(
        steps(&after),
        vec![
            (0.0, Some(35)),
            (2.0, Some(65)),
            (3.0, Some(65)),
            (8.0, Some(65)),
            (10.0, Some(55)),
        ]
    );
    let source = |i: usize| after[i].get("source").map(Value::py_str).unwrap();
    assert!(source(2).starts_with(READ_PREFIX), "{}", source(2));
    assert!(source(3).starts_with("OpenStreetMap"), "{}", source(3));
    // Applying it again changes nothing.
    assert_eq!(
        text(&after),
        text(&apply(&after, &rec, miles(), RowShape::World))
    );
}

#[test]
fn a_reviewed_truck_limit_stands_inside_a_car_record() {
    // A 20 truck limit from 5 to 6 and a 65 truck limit from 7, inside a
    // car record over 3 to 9; the read around them is 45.
    let before = rows(&[
        (0.0, Some(45), false),
        (5.0, Some(20), true),
        (6.0, Some(45), false),
        (7.0, Some(65), true),
        (8.5, Some(45), false),
        (12.0, Some(55), false),
    ]);
    let rec = record(3.0, 9.0, r#", "mph": 55, "truck_limit_stands": true"#);
    assert!(rec.truck_limit_stands);
    assert!(truck_guard(&before, &rec).is_none());
    // Without the flag the same record is still refused.
    let plain = record(3.0, 9.0, r#", "mph": 55"#);
    assert!(!plain.truck_limit_stands);
    assert!(truck_guard(&before, &plain).is_some());
    let after = apply(&before, &rec, miles(), RowShape::World);
    let hgv = |i: usize| hgv_of(&after[i]);
    assert_eq!(
        steps(&after),
        vec![
            (0.0, Some(45)),
            (3.0, Some(55)),
            (5.0, Some(20)),
            (6.0, Some(55)),
            (7.0, Some(65)),
            (8.5, Some(55)),
            (9.0, Some(45)),
            (12.0, Some(55)),
        ]
    );
    assert!(hgv(2) && hgv(4) && !hgv(1) && !hgv(3) && !hgv(5));
    assert!(after[2]
        .get("source")
        .map(Value::py_str)
        .unwrap()
        .starts_with("OpenStreetMap"));
    // Changed miles are the car parts that did not read 55: 3-5, 6-7, 8.5-9.
    assert!((miles_changed(&before, &rec, miles()) - 3.5).abs() < 1e-9);
    assert_eq!(
        truck_limits_standing(&before, &rec),
        vec![(20, 5.0, 6.0), (65, 7.0, 8.5)]
    );
    // Applying again changes nothing; the car parts now agree.
    assert_eq!(
        text(&after),
        text(&apply(&after, &rec, miles(), RowShape::World))
    );
    assert_eq!(miles_changed(&after, &rec, miles()), 0.0);
    assert_eq!(agreement(&after, &rec), Agreement::Agrees);
}

#[test]
fn a_truck_limit_in_force_at_the_span_start_stands_too() {
    let before = rows(&[(0.0, Some(20), true), (4.0, Some(45), false)]);
    let rec = record(2.0, 6.0, r#", "mph": 55, "truck_limit_stands": true"#);
    let after = apply(&before, &rec, miles(), RowShape::World);
    assert_eq!(
        steps(&after),
        vec![(0.0, Some(20)), (4.0, Some(55)), (6.0, Some(45))]
    );
}

#[test]
fn a_confirmed_record_with_a_standing_truck_limit_verifies() {
    let before = rows(&[
        (0.0, Some(45), false),
        (5.0, Some(20), true),
        (6.0, Some(45), false),
    ]);
    let mut rec = record(3.0, 8.0, r#", "mph": 45, "truck_limit_stands": true"#);
    rec.span.verdict = super::super::ledger::Verdict::Confirmed;
    assert_eq!(miles_changed(&before, &rec, miles()), 0.0);
    assert_eq!(agreement(&before, &rec), Agreement::Agrees);
    let after = apply(&before, &rec, miles(), RowShape::World);
    assert_eq!(
        text(&after),
        text(&apply(&after, &rec, miles(), RowShape::World))
    );
    assert_eq!(
        steps(&after),
        vec![
            (0.0, Some(45)),
            (3.0, Some(45)),
            (5.0, Some(20)),
            (6.0, Some(45)),
            (8.0, Some(45))
        ]
    );
}

#[test]
fn a_span_on_unposted_miles_writes_the_first_posting() {
    // Nothing posted before the 65 at mile 3.
    let before = rows(&[(3.0, Some(65), false), (10.0, Some(55), false)]);
    let forty = record(1.0, 2.0, r#", "mph": 40"#);
    let fifty_five = record(2.0, 3.0, r#", "mph": 55"#);
    // Each ends at a posting or where the other starts.
    assert_eq!(unposted_end(&before, &forty, miles(), &[1.0, 2.0]), None);
    assert_eq!(
        unposted_end(&before, &fifty_five, miles(), &[1.0, 2.0]),
        None
    );
    // Alone, the 40 would end on unposted miles.
    let alone = unposted_end(&before, &forty, miles(), &[1.0]).unwrap();
    assert!(alone.contains("ends at mile 2"), "{alone}");
    let after = apply(&before, &forty, miles(), RowShape::World);
    let after = apply(&after, &fifty_five, miles(), RowShape::World);
    assert_eq!(
        steps(&after),
        vec![
            (1.0, Some(40)),
            (2.0, Some(55)),
            (3.0, Some(65)),
            (10.0, Some(55)),
        ]
    );
    // A coverage gap's own row is a row: a span may end where one starts.
    let gap = rows(&[(0.0, Some(35), false), (2.0, None, false)]);
    assert_eq!(unposted_end(&gap, &forty, miles(), &[1.0]), None);
    // Miles 0 to 1 stay unposted, and applying again changes nothing.
    let again = apply(&after, &forty, miles(), RowShape::World);
    let again = apply(&again, &fifty_five, miles(), RowShape::World);
    assert_eq!(text(&after), text(&again));
}
