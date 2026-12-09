use std::collections::{BTreeMap, HashMap, HashSet};

use super::*;
use crate::world::osm::geo::M_PER_MI;

/// A 20-mile leg `a:b` running east along latitude 40.
fn leg_line() -> LegLine {
    let points = (0..=200)
        .map(|i| (40.0, -100.0 + f64::from(i) * 0.0019))
        .collect();
    LegLine::new(points)
}

fn miles() -> f64 {
    leg_line().length_m() / M_PER_MI
}

/// The leg with these postings `(at_mi, mph, hgv)`.
fn leg(postings: &[(f64, i64, bool)]) -> Value {
    let rows: Vec<String> = postings
        .iter()
        .map(|(at, mph, hgv)| {
            format!(
                r#"{{"at_mi": {at:?}, "mph": {mph}, "source": "OpenStreetMap maxspeed tags", "hgv": {hgv}}}"#
            )
        })
        .collect();
    pyjson::loads(&format!(
        r#"{{"from": "a", "to": "b", "miles": {}, "corridor": {{"speed_limits": [{}]}}}}"#,
        miles(),
        rows.join(", ")
    ))
    .unwrap()
}

struct Fixture {
    legs: BTreeMap<String, Value>,
    lines: HashMap<String, LegLine>,
    gameplay: BTreeMap<String, Vec<Value>>,
    canadian: HashSet<String>,
}

impl Fixture {
    fn new(postings: &[(f64, i64, bool)]) -> Self {
        Self {
            legs: [("a:b".to_string(), leg(postings))].into(),
            lines: [("a:b".to_string(), leg_line())].into(),
            gameplay: BTreeMap::new(),
            canadian: HashSet::new(),
        }
    }

    fn view(&self) -> MapView<'_> {
        MapView {
            legs: &self.legs,
            lines: &self.lines,
            gameplay: &self.gameplay,
            canadian: &self.canadian,
        }
    }
}

const TOWN: &[(f64, i64, bool)] = &[
    (0.0, 35, false),
    (2.0, 65, false),
    (8.0, 25, false),
    (11.0, 45, false),
    (14.0, 55, false),
];

fn candidate(leg: &str, from: f64, to: f64, extra: &str) -> String {
    format!(
        r#"{{"leg": "{leg}", "from_mi": {from:?}, "to_mi": {to:?}, "mph": 65, "hgv": false, "kind": "read", "agency": "State DOT", "dataset": "Speed zones", "url": "https://example.org/zones", "date_read": "2026-12-09", "origin": "audit"{extra}}}"#
    )
}

#[test]
fn a_draft_fills_its_ends_what_it_replaced_and_its_verdict() {
    let f = Fixture::new(TOWN);
    let got = draft(&candidate("a:b", 8.0, 12.0, ""), &[], &f.view()).unwrap();
    assert!(got.refused.is_empty(), "{:?}", got.refused);
    let d = &got.drafted[0];
    let (s, e) = (
        leg_line().point_at(8.0, miles()),
        leg_line().point_at(12.0, miles()),
    );
    assert!(
        (d.record.span.start.1 - s.1).abs() < 1e-5,
        "{:?}",
        d.record.span.start
    );
    assert!(
        (d.record.span.end.1 - e.1).abs() < 1e-5,
        "{:?}",
        d.record.span.end
    );
    let replaced: Vec<(f64, Option<i64>)> = d
        .record
        .span
        .replaced
        .iter()
        .map(|r| {
            (
                r.get("at_mi").and_then(Value::as_f64).unwrap(),
                r.get("mph").and_then(Value::as_i64),
            )
        })
        .collect();
    assert_eq!(replaced, vec![(8.0, Some(25)), (11.0, Some(45))]);
    // Each replaced posting is copied as it stood, source and all.
    assert_eq!(
        d.record.span.replaced[0].get("source").map(Value::py_str),
        Some("OpenStreetMap maxspeed tags".to_string())
    );
    assert_eq!(d.record.span.verdict, ledger::Verdict::Corrected);
    assert!((d.miles - 4.0).abs() < 1e-9);
}

#[test]
fn a_reversed_leg_is_refused_and_named() {
    let f = Fixture::new(TOWN);
    let got = draft(&candidate("b:a", 8.0, 12.0, ""), &[], &f.view()).unwrap();
    assert!(got.drafted.is_empty());
    assert!(
        got.refused[0].contains("stores this leg as a:b"),
        "{:?}",
        got.refused
    );
}

#[test]
fn two_candidates_that_overlap_keep_the_first() {
    let f = Fixture::new(TOWN);
    let text = format!(
        "{}\n{}\n",
        candidate("a:b", 8.0, 12.0, ""),
        candidate("a:b", 10.0, 13.0, "")
    );
    let got = draft(&text, &[], &f.view()).unwrap();
    assert_eq!(got.drafted.len(), 1);
    assert!(got.refused[0].contains("overlaps"), "{:?}", got.refused);
}

#[test]
fn a_car_value_over_a_truck_posting_is_refused() {
    let f = Fixture::new(&[(0.0, 35, false), (2.0, 55, true), (9.0, 65, false)]);
    let got = draft(&candidate("a:b", 4.0, 6.0, ""), &[], &f.view()).unwrap();
    assert!(got.drafted.is_empty());
    assert!(
        got.refused[0].contains("truck limit 55"),
        "{:?}",
        got.refused
    );
}

#[test]
fn a_span_that_changes_no_mile_is_refused_and_the_rest_drafted() {
    let f = Fixture::new(TOWN);
    let text = format!(
        "{}\n{}\n",
        candidate("a:b", 3.0, 5.0, ""),
        candidate("a:b", 8.0, 12.0, "")
    );
    let got = draft(&text, &[], &f.view()).unwrap();
    assert_eq!(got.read, 2);
    assert_eq!(got.drafted.len(), 1);
    assert!(
        got.refused[0].contains("nothing would change"),
        "{:?}",
        got.refused
    );
}

#[test]
fn a_candidate_that_carries_what_a_draft_fills_is_refused() {
    let f = Fixture::new(TOWN);
    let got = draft(
        &candidate("a:b", 8.0, 12.0, r#", "verdict": "corrected""#),
        &[],
        &f.view(),
    )
    .unwrap();
    assert!(got.refused[0].contains("verdict"), "{:?}", got.refused);
    // And a read candidate without its source is refused with the reason.
    let bare = candidate("a:b", 8.0, 12.0, "").replace(r#""agency": "State DOT", "#, "");
    let got = draft(&bare, &[], &f.view()).unwrap();
    assert!(
        got.refused[0].contains("needs `agency`"),
        "{:?}",
        got.refused
    );
}

#[test]
fn the_whole_ledger_is_sorted_and_loads_back() {
    let f = Fixture::new(TOWN);
    // An existing record later on the same leg, and one on a later leg.
    let later = draft(&candidate("a:b", 15.0, 18.0, ""), &[], &f.view()).unwrap();
    let existing_text = format!(
        "{}\n{}\n",
        dump(&later.drafted[0].raw).replace("\"a:b\"", "\"c:d\""),
        dump(&later.drafted[0].raw)
    );
    let existing = ledger::parse_limit_ledger(&ledger_text(&existing_text, &[]).unwrap()).unwrap();
    let got = draft(&candidate("a:b", 8.0, 12.0, ""), &existing, &f.view()).unwrap();
    assert!(got.refused.is_empty(), "{:?}", got.refused);
    let text = ledger_text(&existing_text, &got.drafted).unwrap();
    let back = ledger::parse_limit_ledger(&text).unwrap();
    let order: Vec<(String, f64)> = back
        .iter()
        .map(|r| (r.span.leg.clone(), r.span.from_mi))
        .collect();
    assert_eq!(
        order,
        vec![
            ("a:b".to_string(), 8.0),
            ("a:b".to_string(), 15.0),
            ("c:d".to_string(), 15.0)
        ]
    );
    // A candidate over an existing record is refused.
    let got = draft(&candidate("a:b", 16.0, 19.0, ""), &existing, &f.view()).unwrap();
    assert!(got.refused[0].contains("overlaps"), "{:?}", got.refused);
}

#[test]
fn a_confirmed_candidate_is_drafted_where_the_map_reads_its_number() {
    let f = Fixture::new(TOWN);
    let confirmed = r#", "verdict": "confirmed""#;
    let got = draft(&candidate("a:b", 2.5, 7.5, confirmed), &[], &f.view()).unwrap();
    assert!(got.refused.is_empty(), "{:?}", got.refused);
    let d = &got.drafted[0];
    assert_eq!(d.record.span.verdict, ledger::Verdict::Confirmed);
    assert_eq!(
        d.raw.get("verdict").and_then(Value::as_str),
        Some("confirmed")
    );
    assert!((d.miles - 5.0).abs() < 1e-9, "{}", d.miles);
    assert_eq!(d.record.span.replaced.len(), 1);
    let said = summary(&got);
    assert!(
        said.contains("0.0 miles would change")
            && said.contains("1 confirmed spans, 5.0 miles, change no number"),
        "{said}"
    );
    // A confirmed span loads back from the whole ledger.
    let text = ledger_text("", &got.drafted).unwrap();
    assert_eq!(ledger::parse_limit_ledger(&text).unwrap().len(), 1);
}

#[test]
fn a_confirmed_candidate_that_would_change_a_number_is_refused() {
    let f = Fixture::new(TOWN);
    let confirmed = r#", "verdict": "confirmed""#;
    // 65 over 2 to 8, then the 25: the span would change miles 8 to 9.
    let got = draft(&candidate("a:b", 2.5, 9.0, confirmed), &[], &f.view()).unwrap();
    assert!(got.drafted.is_empty());
    assert!(
        got.refused[0].contains("a confirmed span changes no number"),
        "{:?}",
        got.refused
    );
    // A truck value over the map's car 65 changes the posting too.
    let truck = candidate("a:b", 2.5, 7.5, confirmed).replace(r#""hgv": false"#, r#""hgv": true"#);
    let got = draft(&truck, &[], &f.view()).unwrap();
    assert!(got.drafted.is_empty(), "{:?}", got.drafted.len());
    // Only an agency reading confirms a number.
    let assumed =
        candidate("a:b", 2.5, 7.5, confirmed).replace(r#""kind": "read""#, r#""kind": "assumed""#);
    let got = draft(&assumed, &[], &f.view()).unwrap();
    assert!(
        got.refused[0].contains("must be \"read\""),
        "{:?}",
        got.refused
    );
    // A candidate may not ask for any other verdict.
    let got = draft(
        &candidate("a:b", 8.0, 12.0, r#", "verdict": "rejected""#),
        &[],
        &f.view(),
    )
    .unwrap();
    assert!(got.refused[0].contains("verdict"), "{:?}", got.refused);
}
