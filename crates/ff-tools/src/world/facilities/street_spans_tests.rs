use super::*;
use crate::world::facilities::router::EdgeKind;
use crate::world::facilities::street_chain::{LimitBasis, LimitSource, LimitTable};

/// A table where an in-town street with no posted limit is 25 mph.
fn table() -> LimitTable {
    LimitTable::from_json(&serde_json::json!({"limits": {"South Dakota": {
        "verified": true, "urban_mph": 25,
        "rural": {"verified": true, "highway_mph": 65, "local_mph": 55}
    }}}))
    .expect("a table")
}

fn town(miles: f64, reading: Option<f64>) -> SpanEdge {
    SpanEdge {
        miles,
        reading,
        in_town: true,
        major: false,
    }
}

fn spans_of(edges: &[SpanEdge]) -> (Vec<LimitSpan>, SpanCounts) {
    let mut counts = SpanCounts::default();
    let spans = street_spans(edges, &table(), "South Dakota", 25.0, &mut counts);
    (spans, counts)
}

/// (at_mi, mph, source) of each span.
fn shape(spans: &[LimitSpan]) -> Vec<(f64, f64, LimitSource)> {
    spans.iter().map(|s| (s.at_mi, s.mph, s.source)).collect()
}

#[test]
fn two_readings_on_one_street_keep_their_own_limits() {
    let (spans, _) = spans_of(&[town(0.3, Some(30.0)), town(0.4, Some(45.0))]);
    assert_eq!(
        shape(&spans),
        vec![
            (0.0, 30.0, LimitSource::Read),
            (0.3, 45.0, LimitSource::Read)
        ]
    );
}

#[test]
fn a_gap_between_equal_readings_takes_that_reading() {
    let (spans, _) = spans_of(&[
        town(0.2, Some(30.0)),
        town(0.1, None),
        town(0.2, Some(30.0)),
    ]);
    assert!(spans.iter().all(|s| s.mph == 30.0), "{spans:?}");
    let gap = spans
        .iter()
        .find(|s| s.source == LimitSource::Derived)
        .expect("the gap");
    assert_eq!(
        (gap.at_mi, gap.input),
        (0.2, Some(SpanInput::SameReadingBothSides))
    );
}

#[test]
fn a_gap_between_different_readings_takes_the_lower() {
    let (spans, _) = spans_of(&[
        town(0.2, Some(30.0)),
        town(0.1, None),
        town(0.2, Some(45.0)),
    ]);
    assert_eq!(
        shape(&spans),
        vec![
            (0.0, 30.0, LimitSource::Read),
            (0.2, 30.0, LimitSource::Derived),
            (0.3, 45.0, LimitSource::Read),
        ]
    );
    assert_eq!(spans[1].input, Some(SpanInput::LowerReadingBothSides));
}

#[test]
fn a_long_gap_at_the_end_of_a_street_takes_the_statute() {
    // 0.8 mile beside a 30 is past the 0.5-mile cutoff for 22 to 32 mph.
    let (spans, counts) = spans_of(&[town(0.8, None), town(0.3, Some(30.0))]);
    assert_eq!(
        (spans[0].mph, spans[0].source, spans[0].basis),
        (25.0, LimitSource::Statutory, Some(LimitBasis::Town))
    );
    assert_eq!((spans[1].at_mi, spans[1].mph), (0.8, 30.0));
    assert_eq!(
        (counts.end_gaps_to_reading, counts.end_gaps_to_statute),
        (0, 1)
    );
}

#[test]
fn a_short_reading_does_not_set_a_longer_end_gap() {
    // Sioux Falls, East Rice Street: 1.37 untagged miles, then 0.07 mile
    // tagged 45 at the gate. The gap is inside the 2-mile cutoff for 45 but
    // longer than the reading, so it keeps the town's 25, and the 0.07
    // mile of 45 is then a short stretch that takes the 25 beside it.
    let (spans, counts) = spans_of(&[town(1.37, None), town(0.07, Some(45.0))]);
    assert_eq!(
        shape(&spans),
        vec![
            (0.0, 25.0, LimitSource::Statutory),
            (1.37, 25.0, LimitSource::Derived)
        ]
    );
    assert_eq!(spans[1].input, Some(SpanInput::ShortStretch));
    assert_eq!(
        (
            counts.end_gaps_to_reading,
            counts.end_gaps_to_statute,
            counts.end_gaps_past_cutoff,
            counts.end_gaps_longer_than_reading
        ),
        (0, 1, 0, 1)
    );
}

#[test]
fn an_end_gap_counts_the_reading_across_a_filled_gap() {
    // 0.3 of 30, 0.05 untagged, 0.3 of 30: the reading beside the 0.5-mile
    // end gap runs 0.65 mile, so the gap takes it.
    let (spans, counts) = spans_of(&[
        town(0.3, Some(30.0)),
        town(0.05, None),
        town(0.3, Some(30.0)),
        town(0.5, None),
    ]);
    assert_eq!(
        spans.iter().map(|s| s.mph).collect::<Vec<_>>(),
        vec![30.0; spans.len()]
    );
    assert_eq!(
        spans.last().unwrap().input,
        Some(SpanInput::EndGapAdjacentReading)
    );
    assert_eq!(
        (counts.end_gaps_to_reading, counts.end_gaps_to_statute),
        (1, 0)
    );
}

#[test]
fn a_short_gap_at_the_end_of_a_street_takes_the_reading_beside_it() {
    // Columbus, Indiana: SR 46 posted 40 ends in a 0.22-mile untagged
    // sliver at the Jonesville junction, outside town (55 by statute).
    let rural = |miles: f64, reading: Option<f64>| SpanEdge {
        in_town: false,
        ..town(miles, reading)
    };
    let (spans, counts) = spans_of(&[rural(1.57, Some(40.0)), rural(0.22, None)]);
    assert_eq!(
        shape(&spans),
        vec![
            (0.0, 40.0, LimitSource::Read),
            (1.57, 40.0, LimitSource::Derived)
        ]
    );
    assert_eq!(spans[1].input, Some(SpanInput::EndGapAdjacentReading));
    assert_eq!(
        (counts.end_gaps_to_reading, counts.end_gaps_to_statute),
        (1, 0)
    );
    // A 15 carries a mile; past it the statute holds.
    assert_eq!(end_gap_cutoff_mi(15.0), 1.0);
    assert_eq!(end_gap_cutoff_mi(31.07), 2.0);
    assert_eq!(end_gap_cutoff_mi(45.0), 2.0);
    assert_eq!(end_gap_cutoff_mi(55.0), 2.0);
}

#[test]
fn a_run_under_420_feet_takes_the_lower_limit_beside_it() {
    let (spans, counts) = spans_of(&[
        town(0.5, Some(45.0)),
        town(0.03, Some(25.0)),
        town(0.5, Some(40.0)),
    ]);
    assert_eq!(counts.short_folded, 1);
    assert_eq!(spans[1].mph, 40.0);
    assert_eq!(spans[1].input, Some(SpanInput::ShortStretch));
}

#[test]
fn a_reading_on_a_junction_piece_is_not_the_streets() {
    let raw = |road: &str, roundabout: bool| RawEdge {
        road: road.to_string(),
        miles: 0.02,
        mph: Some(15.0),
        roundabout,
    };
    let street = "US-41/M-28 (US 41;M 28)";
    assert!(junction_piece(&raw(street, true), EdgeKind::Street, street));
    assert!(junction_piece(
        &raw(JUNCTION_LINK, false),
        EdgeKind::Street,
        street
    ));
    assert!(junction_piece(
        &raw("Pine Street", false),
        EdgeKind::Street,
        street
    ));
    assert!(junction_piece(
        &raw(street, false),
        EdgeKind::Service,
        street
    ));
    assert!(!junction_piece(
        &raw(street, false),
        EdgeKind::Street,
        street
    ));
    // One street under two compass words.
    assert!(!junction_piece(
        &raw("North Phillips Avenue", false),
        EdgeKind::Street,
        "South Phillips Avenue"
    ));
}

/// South Phillips Avenue in Sioux Falls, the exit 4 chain to the cross-dock,
/// edge by edge as the 2026-11-30 map has it: untagged for 1.29 miles, then
/// posted 15, 20 and 25. It was stored at 15 for all 3.05 miles.
#[test]
fn phillips_avenue_keeps_each_signed_stretch() {
    const EDGES: &[(f64, Option<f64>)] = &[
        (0.06174, None),
        (0.02004, None),
        (0.01668, None),
        (0.02637, None),
        (0.04425, None),
        (0.00327, None),
        (0.01091, None),
        (0.00503, None),
        (0.02447, None),
        (0.00709, None),
        (0.02018, None),
        (0.01146, None),
        (0.061, None),
        (0.06355, None),
        (0.06351, None),
        (0.06039, None),
        (0.0885, None),
        (0.03827, None),
        (0.03026, None),
        (0.0695, None),
        (0.06971, None),
        (0.06944, None),
        (0.06953, None),
        (0.06416, None),
        (0.00516, None),
        (0.06307, None),
        (0.0618, None),
        (0.06253, None),
        (0.06334, None),
        (0.01748, None),
        (0.01565, None),
        (0.0041, None),
        (0.02613, Some(15.0)),
        (0.00366, Some(15.0)),
        (0.03976, Some(15.0)),
        (0.00678, Some(15.0)),
        (0.0115, Some(15.0)),
        (0.05393, Some(15.0)),
        (0.00938, Some(15.0)),
        (0.02835, Some(15.0)),
        (0.02886, Some(15.0)),
        (0.00563, Some(15.0)),
        (0.00603, Some(15.0)),
        (0.00255, Some(15.0)),
        (0.00718, Some(15.0)),
        (0.02843, Some(15.0)),
        (0.01812, Some(15.0)),
        (0.00714, Some(15.0)),
        (0.03113, Some(15.0)),
        (0.01461, Some(15.0)),
        (0.002, Some(15.0)),
        (0.00681, Some(15.0)),
        (0.00131, Some(15.0)),
        (0.02696, Some(15.0)),
        (0.01234, Some(15.0)),
        (0.02767, Some(15.0)),
        (0.01411, Some(15.0)),
        (0.06558, Some(15.0)),
        (0.04098, Some(15.0)),
        (0.0148, Some(15.0)),
        (0.00629, Some(15.0)),
        (0.00713, Some(15.0)),
        (0.0134, Some(15.0)),
        (0.0167, Some(15.0)),
        (0.02682, Some(15.0)),
        (0.00556, Some(15.0)),
        (0.00547, Some(15.0)),
        (0.02848, Some(15.0)),
        (0.0349, Some(15.0)),
        (0.0059, Some(15.0)),
        (0.0729, Some(15.0)),
        (0.00647, Some(15.0)),
        (0.00704, Some(15.0)),
        (0.07718, Some(15.0)),
        (0.00593, Some(15.0)),
        (0.00617, Some(15.0)),
        (0.03765, Some(15.0)),
        (0.03998, Some(15.0)),
        (0.00697, Some(15.0)),
        (0.00589, Some(20.0)),
        (0.01287, Some(20.0)),
        (0.00745, Some(20.0)),
        (0.01248, Some(20.0)),
        (0.03212, Some(20.0)),
        (0.01111, Some(20.0)),
        (0.00883, Some(20.0)),
        (0.00846, Some(20.0)),
        (0.00653, Some(20.0)),
        (0.01043, Some(20.0)),
        (0.01175, Some(20.0)),
        (0.00571, Some(20.0)),
        (0.00521, Some(20.0)),
        (0.00881, Some(20.0)),
        (0.03347, Some(20.0)),
        (0.00898, Some(20.0)),
        (0.0161, Some(20.0)),
        (0.03147, Some(20.0)),
        (0.02723, Some(20.0)),
        (0.00573, Some(20.0)),
        (0.00533, Some(20.0)),
        (0.01636, Some(20.0)),
        (0.03822, Some(20.0)),
        (0.00798, Some(20.0)),
        (0.02263, Some(20.0)),
        (0.00705, Some(25.0)),
        (0.01803, Some(25.0)),
        (0.01282, Some(25.0)),
        (0.01366, Some(25.0)),
        (0.00765, Some(25.0)),
        (0.00505, Some(25.0)),
        (0.01007, Some(25.0)),
        (0.01834, Some(25.0)),
        (0.00628, Some(25.0)),
        (0.0827, Some(25.0)),
        (0.08485, Some(25.0)),
        (0.00568, Some(25.0)),
        (0.0061, Some(25.0)),
        (0.00338, Some(25.0)),
        (0.00325, Some(25.0)),
        (0.00291, Some(25.0)),
        (0.00273, Some(25.0)),
        (0.00305, Some(25.0)),
        (0.00262, Some(25.0)),
        (0.00304, Some(25.0)),
        (0.00264, Some(25.0)),
        (0.00271, Some(25.0)),
        (0.00258, Some(25.0)),
        (0.00261, Some(25.0)),
        (0.00251, Some(25.0)),
        (0.0022, Some(25.0)),
        (0.00228, Some(25.0)),
        (0.00229, Some(25.0)),
        (0.00243, Some(25.0)),
        (0.00351, Some(25.0)),
        (0.00424, Some(25.0)),
        (0.00238, Some(25.0)),
        (0.0029, Some(25.0)),
        (0.00428, Some(25.0)),
        (0.00371, Some(25.0)),
        (0.0048, Some(25.0)),
        (0.00422, Some(25.0)),
        (0.00458, Some(25.0)),
        (0.00562, Some(25.0)),
        (0.00665, Some(25.0)),
        (0.01748, Some(25.0)),
        (0.00353, Some(25.0)),
        (0.00382, Some(25.0)),
        (0.00438, Some(25.0)),
        (0.00869, Some(25.0)),
        (0.00419, Some(25.0)),
        (0.00676, Some(25.0)),
        (0.02229, Some(25.0)),
    ];
    let edges: Vec<SpanEdge> = EDGES.iter().map(|&(miles, mph)| town(miles, mph)).collect();
    let limits = LimitTable::load(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/street_limits.json"),
    )
    .expect("the street limits table");
    let mut counts = SpanCounts::default();
    let spans = street_spans(&edges, &limits, "South Dakota", 25.0, &mut counts);
    let mph: Vec<(f64, f64)> = spans.iter().map(|s| (s.at_mi, s.mph)).collect();
    assert_eq!(
        mph,
        vec![(0.0, 25.0), (1.29, 15.0), (2.25, 20.0), (2.61, 25.0)]
    );
    assert_eq!(spans[0].source, LimitSource::Statutory);
    assert!(spans[1..].iter().all(|s| s.source == LimitSource::Read));
}
