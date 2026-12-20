//! Tests of [`super`]: the speed limit sampler and its rules.

use super::super::geo::corridor_cells;
use super::*;

fn parse_maxspeed(raw: &str) -> Option<f64> {
    parse_maxspeed_in(raw, false)
}

fn way_limit(maxspeed: Option<&str>, hgv: Option<&str>) -> Option<(f64, bool)> {
    way_limit_in(maxspeed, hgv, false)
}

#[test]
fn maxspeed_values_read_as_python_read_them() {
    assert_eq!(parse_maxspeed("55 mph"), Some(55.0));
    assert_eq!(parse_maxspeed("55"), Some(55.0));
    assert_eq!(parse_maxspeed("100 km/h"), Some(60.0));
    assert_eq!(parse_maxspeed("signals"), None);
    assert_eq!(parse_maxspeed("none; 45 mph"), Some(45.0));
    // 52.5 rounds half to even: 50, as Python's round() does.
    assert_eq!(parse_maxspeed("52.5 mph"), Some(50.0));
    assert_eq!(parse_maxspeed("57.5 mph"), Some(60.0));
    assert_eq!(parse_maxspeed("90 mph"), Some(85.0));
    assert_eq!(parse_maxspeed_in("90", true), Some(55.0));
    assert_eq!(parse_maxspeed_in("50 mph", true), Some(50.0));
    assert_eq!(
        way_limit(Some("70 mph"), Some("65 mph")),
        Some((65.0, true))
    );
    assert_eq!(
        way_limit(Some("70 mph"), Some("signals")),
        Some((70.0, false))
    );
}

fn way(id: i64, route_ref: &str, mph: f64, lat: f64, lon0: f64, lon1: f64) -> OsmWay {
    OsmWay {
        id,
        route_ref: route_ref.to_string(),
        name: String::new(),
        mph: Some(mph),
        hgv: false,
        ca_mph: Some(mph),
        ca_hgv: false,
        ca_kmh: None,
        coords: vec![(lat, lon0), (lat, lon1)],
    }
}

/// A 20-mile east-west leg along latitude 40.
fn leg_line() -> LegLine {
    let points = (0..=200)
        .map(|i| (40.0, -100.0 + f64::from(i) * 0.0019))
        .collect();
    LegLine::new(points)
}

fn bake(ways: Vec<OsmWay>, highway: &str) -> Vec<Sample> {
    bake_in(ways, highway, "")
}

/// Bake the test leg with these `state_crossings` (JSON array body).
fn bake_in(ways: Vec<OsmWay>, highway: &str, crossings: &str) -> Vec<Sample> {
    let line = leg_line();
    let index = WayIndex::build(ways, &corridor_cells(std::iter::once(&line)));
    let miles = line.length_m() / M_PER_MI;
    let leg = crate::pyjson::loads(&format!(
        r#"{{"miles": {miles}, "corridor": {{"state_crossings": [{crossings}]}}}}"#
    ))
    .unwrap();
    let canadian = ["Yukon".to_string(), "British Columbia".to_string()]
        .into_iter()
        .collect();
    let regions = LegRegions::of(&leg, &line, &canadian);
    bake_leg(highway, &line, miles, &index, &regions)
}

/// A way whose bare "90" reads 85 mph in the US and 55 in Canada.
fn bare_ninety(id: i64, lon0: f64, lon1: f64) -> OsmWay {
    OsmWay {
        ca_mph: Some(55.0),
        ca_kmh: Some(90),
        ..way(id, "1", 85.0, 40.0, lon0, lon1)
    }
}

#[test]
fn a_bare_number_is_kmh_in_canada() {
    let yukon = r#"{"at_mi": 0.0, "from_state": "Yukon", "state": "Yukon"}"#;
    let samples = bake_in(vec![bare_ninety(1, -100.1, -99.5)], "AK-2", yukon);
    assert_eq!(samples.len(), 1, "{samples:?}");
    assert_eq!(samples[0].mph, Some(55));
    // The sign's own number is kept beside its rounded conversion.
    assert_eq!(samples[0].kmh, Some(90));
    assert!(samples[0].assumed.is_none());
}

#[test]
fn a_kmh_reading_keeps_the_number_on_the_sign() {
    assert_eq!(read_maxspeed("100", true), Some((60.0, Some(100))));
    assert_eq!(read_maxspeed("70 km/h", false), Some((45.0, Some(70))));
    assert_eq!(read_maxspeed("55 mph", true), Some((55.0, None)));
    assert_eq!(read_maxspeed("55", false), Some((55.0, None)));
    assert_eq!(
        way_reading_in(Some("100"), Some("90"), true),
        Some((55.0, true, Some(90)))
    );
}

#[test]
fn alaska_with_no_posted_way_takes_the_55_default() {
    let alaska = r#"{"at_mi": 0.0, "from_state": "Alaska", "state": "Alaska"}"#;
    let samples = bake_in(Vec::new(), "AK-2", alaska);
    assert_eq!(samples.len(), 1, "{samples:?}");
    assert_eq!((samples[0].at_mi, samples[0].mph), (0.0, Some(55)));
    assert!(samples[0].assumed.is_some());
}

#[test]
fn british_columbia_with_no_posted_way_stays_a_gap() {
    // An untagged Hart Highway is a posted road OpenStreetMap is silent
    // on, not an unposted one: no statutory default is filled in.
    let bc = r#"{"at_mi": 0.0, "from_state": "British Columbia", "state": "British Columbia"}"#;
    assert!(bake_in(Vec::new(), "Alaska Highway", bc).is_empty());
}

#[test]
fn yukon_has_no_fixed_default_so_an_unposted_road_stays_a_gap() {
    let yukon = r#"{"at_mi": 0.0, "from_state": "Yukon", "state": "Yukon"}"#;
    assert!(bake_in(Vec::new(), "Alaska Highway", yukon).is_empty());
}

#[test]
fn a_limit_that_changes_at_the_border_starts_at_the_border() {
    // Alaska's 65 to mile ~9.7, a bare Yukon "90" from ~10.3; the line
    // between them at mile 10.
    let border = r#"{"at_mi": 10.0, "from_state": "Alaska", "state": "Yukon"}"#;
    let samples = bake_in(
        vec![
            way(1, "AK 2", 65.0, 40.0, -100.01, -99.815),
            bare_ninety(2, -99.805, -99.5),
        ],
        "AK-2",
        border,
    );
    let posted: Vec<(f64, Option<i64>)> = samples.iter().map(|s| (s.at_mi, s.mph)).collect();
    assert_eq!(posted, vec![(0.0, Some(65)), (10.0, Some(55))]);
}

#[test]
fn the_legs_own_route_wins_over_a_nearer_road() {
    // A 35 street hugging the route and the interstate 60 m off it.
    let samples = bake(
        vec![
            way(1, "", 35.0, 40.0001, -100.1, -99.5),
            way(2, "I 80", 70.0, 40.00055, -100.1, -99.5),
        ],
        "I-80",
    );
    assert_eq!(samples.len(), 1);
    assert_eq!(samples[0].mph, Some(70));
    assert_eq!(samples[0].at_mi, 0.0);
}

/// Degrees of longitude per mile at latitude 40.
fn lon_per_mi() -> f64 {
    M_PER_MI / (EARTH_M_PER_DEG * 40f64.to_radians().cos())
}

const EARTH_M_PER_DEG: f64 = 6_371_000.0 * std::f64::consts::PI / 180.0;

/// Longitude of a mile along the two-point line.
fn lon_at(mile: f64) -> f64 {
    -100.0 + mile * lon_per_mi()
}

/// Bake a leg whose stored line is only its two ends, 10 miles apart:
/// the shape of a straight rural road in the archive.
fn bake_straight(ways: Vec<OsmWay>, highway: &str) -> Vec<Sample> {
    let line = LegLine::new(vec![(40.0, -100.0), (40.0, lon_at(10.0))]);
    let index = WayIndex::build(ways, &corridor_cells(std::iter::once(&line)));
    let miles = line.length_m() / M_PER_MI;
    let leg = crate::pyjson::loads(&format!(r#"{{"miles": {miles}, "corridor": {{}}}}"#)).unwrap();
    let regions = LegRegions::of(&leg, &line, &std::collections::HashSet::new());
    bake_leg(highway, &line, miles, &index, &regions)
}

fn postings(samples: &[Sample]) -> Vec<(f64, Option<i64>)> {
    samples.iter().map(|s| (s.at_mi, s.mph)).collect()
}

#[test]
fn a_long_segment_is_read_every_sample_step() {
    // Dense points, then a 10 mile hop, then dense again.
    let mut points: Vec<(f64, f64)> = (0..20)
        .map(|i| (40.0, lon_at(0.05 * f64::from(i))))
        .collect();
    points.extend((0..20).map(|i| (40.0, lon_at(11.0 + 0.05 * f64::from(i)))));
    let line = LegLine::new(points);
    let at: Vec<f64> = sample_points(&line).iter().map(|p| p.0).collect();
    assert_eq!(at.first(), Some(&0.0));
    assert_eq!(at.last(), line.cum_m.last());
    let (hop_start, hop_end) = (line.cum_m[19], line.cum_m[20]);
    assert!(at.contains(&hop_end), "the hop's end point is read");
    for w in at.windows(2) {
        assert!(w[1] > w[0], "{at:?}");
        // Between dense points a reading waits for the next point past
        // the step, as it always has; across the hop it never waits.
        let limit = if w[0] >= hop_start && w[1] <= hop_end {
            SAMPLE_M + 1e-6
        } else {
            2.0 * SAMPLE_M
        };
        assert!(w[1] - w[0] <= limit, "{w:?} in {at:?}");
    }
    // Where the points are dense, the stored points are what is read.
    let on_points = at.iter().filter(|m| line.cum_m.contains(m)).count();
    assert!(on_points >= 6, "{at:?}");
}

#[test]
fn a_limit_change_inside_a_long_segment_lands_where_the_way_changes() {
    // A 30 town way on the first mile, then 65 on the rest; the stored
    // line has no point between its two ends.
    let samples = bake_straight(
        vec![
            way(1, "US 6", 30.0, 40.0, lon_at(-0.1), lon_at(1.0)),
            way(2, "US 6", 65.0, 40.0, lon_at(1.0), lon_at(10.1)),
        ],
        "US-6",
    );
    let posted = postings(&samples);
    assert_eq!(posted.first(), Some(&(0.0, Some(30))), "{posted:?}");
    let rise = posted.iter().find(|p| p.1 == Some(65));
    assert!(
        rise.is_some_and(|p| (p.0 - 1.0).abs() <= SAMPLE_M / M_PER_MI + 0.05),
        "the 65 starts at mile 1, not at the next point: {posted:?}"
    );
}

#[test]
fn a_short_zone_inside_a_long_segment_is_read() {
    // A half-mile 30 zone in the middle of a 65 road, no point near it.
    let samples = bake_straight(
        vec![
            way(1, "US 6", 65.0, 40.0, lon_at(-0.1), lon_at(5.0)),
            way(2, "US 6", 30.0, 40.0, lon_at(5.0), lon_at(5.5)),
            way(3, "US 6", 65.0, 40.0, lon_at(5.5), lon_at(10.1)),
        ],
        "US-6",
    );
    let posted = postings(&samples);
    let zone = posted.iter().position(|p| p.1 == Some(30));
    assert!(
        zone.is_some_and(|i| posted[i].0 >= 4.9 && posted[i].0 <= 5.6),
        "{posted:?}"
    );
    let after = zone.and_then(|i| posted.get(i + 1));
    assert!(
        after.is_some_and(|p| p.1 == Some(65) && p.0 <= 5.9),
        "{posted:?}"
    );
}

#[test]
fn a_sample_between_points_still_prefers_the_legs_own_route() {
    // US 6 runs 60 m off the stored line: 65 to mile 5, 55 after. An
    // unnumbered 35 street hugs the line from mile 3 to mile 7.
    let samples = bake_straight(
        vec![
            way(1, "", 35.0, 40.0001, lon_at(3.0), lon_at(7.0)),
            way(2, "US 6", 65.0, 40.00055, lon_at(-0.1), lon_at(5.0)),
            way(3, "US 6", 55.0, 40.00055, lon_at(5.0), lon_at(10.1)),
        ],
        "US-6",
    );
    let posted = postings(&samples);
    assert!(posted.iter().all(|p| p.1 != Some(35)), "{posted:?}");
    assert_eq!(posted.first(), Some(&(0.0, Some(65))), "{posted:?}");
    let drop = posted.iter().find(|p| p.1 == Some(55));
    assert!(
        drop.is_some_and(|p| (p.0 - 5.0).abs() <= SAMPLE_M / M_PER_MI + 0.05),
        "{posted:?}"
    );
}

fn named(name: &str, w: OsmWay) -> OsmWay {
    OsmWay {
        name: name.to_string(),
        ..w
    }
}

#[test]
fn a_chord_past_a_crossing_road_does_not_read_it() {
    // US 6 bows 330 m north of the stored chord in the middle; a 35
    // state road crosses the chord there. Only the stored ends are on
    // US 6.
    let mut us6 = way(1, "US 6", 65.0, 40.0, lon_at(-0.1), lon_at(10.1));
    us6.coords = vec![
        (40.0, lon_at(-0.1)),
        (40.0, lon_at(0.5)),
        (40.003, lon_at(5.0)),
        (40.0, lon_at(9.5)),
        (40.0, lon_at(10.1)),
    ];
    let mut crossing = way(2, "SR 9", 35.0, 40.0, 0.0, 0.0);
    crossing.coords = vec![(39.99, lon_at(5.0)), (40.01, lon_at(5.0))];
    let samples = bake_straight(vec![us6, crossing], "US-6");
    let posted = postings(&samples);
    assert_eq!(posted, vec![(0.0, Some(65))], "{posted:?}");
}

#[test]
fn a_segment_between_two_roads_reads_neither_between_them() {
    // The leg leaves a 55 state road for a 45 one; a 25 county road
    // lies on the chord between them. Neither carries the leg's number,
    // and each is a road only one end is on, so between the two points
    // nothing is read and the 45 starts at the far point (director's
    // ruling, 2026-12-09).
    let samples = bake_straight(
        vec![
            way(1, "SR 20", 55.0, 40.0, lon_at(-0.1), lon_at(4.0)),
            way(2, "CR 99", 25.0, 40.0, lon_at(4.0), lon_at(6.0)),
            way(3, "SR 30", 45.0, 40.0, lon_at(6.0), lon_at(10.1)),
        ],
        "US-6",
    );
    let posted = postings(&samples);
    assert_eq!(
        posted,
        vec![(0.0, Some(55)), (10.0, Some(45))],
        "{posted:?}"
    );
    // A road with no number matches by name: when both ends are on the
    // same street, another piece of it is read; another street is not.
    let samples = bake_straight(
        vec![
            named(
                "Main Street",
                way(1, "", 55.0, 40.0, lon_at(-0.1), lon_at(4.0)),
            ),
            named(
                "Main Street",
                way(2, "", 30.0, 40.0, lon_at(4.0), lon_at(6.0)),
            ),
            named(
                "Oak Street",
                way(3, "", 20.0, 40.0, lon_at(6.0), lon_at(7.0)),
            ),
            named(
                "Main Street",
                way(4, "", 55.0, 40.0, lon_at(7.0), lon_at(10.1)),
            ),
        ],
        "US-6",
    );
    let posted = postings(&samples);
    assert!(posted.iter().any(|p| p.1 == Some(30)), "{posted:?}");
    assert!(posted.iter().all(|p| p.1 != Some(20)), "{posted:?}");
}

#[test]
fn between_two_ends_on_the_legs_route_only_the_route_is_read() {
    // An I-70 leg on the I-70 and US 40 overlap at both ends; US 40 leaves
    // the freeway for a 50 mph stretch close beside the chord.
    let samples = bake_straight(
        vec![
            way(1, "I 70;US 40", 65.0, 40.0, lon_at(-0.1), lon_at(3.0)),
            way(2, "US 40", 50.0, 40.0003, lon_at(3.0), lon_at(7.0)),
            way(3, "I 70", 65.0, 40.0012, lon_at(3.0), lon_at(7.0)),
            way(4, "I 70;US 40", 65.0, 40.0, lon_at(7.0), lon_at(10.1)),
        ],
        "I-70",
    );
    let posted = postings(&samples);
    assert_eq!(posted, vec![(0.0, Some(65))], "{posted:?}");
}

#[test]
fn between_two_unread_ends_only_the_legs_own_route_is_read() {
    let own = bake_straight(
        vec![way(1, "US 6", 65.0, 40.0, lon_at(3.0), lon_at(7.0))],
        "US-6",
    );
    assert_eq!(
        own.iter().filter_map(|s| s.mph).collect::<Vec<_>>(),
        [65],
        "{own:?}"
    );
    let other = bake_straight(
        vec![way(1, "SR 9", 65.0, 40.0, lon_at(3.0), lon_at(7.0))],
        "US-6",
    );
    assert!(other.is_empty(), "{other:?}");
}

#[test]
fn a_long_untagged_run_becomes_a_gap_and_a_short_one_does_not() {
    // Posted from mile 0 to ~5 and again from ~15; nothing between.
    let samples = bake(
        vec![
            way(1, "US 6", 55.0, 40.0, -100.01, -99.906),
            way(2, "US 6", 55.0, 40.0, -99.72, -99.5),
        ],
        "US-6",
    );
    assert_eq!(samples.len(), 3, "{samples:?}");
    assert_eq!(samples[1].mph, None);
    assert!(samples[1].at_mi > 4.0 && samples[1].at_mi < 6.0);
    assert_eq!(samples[2].mph, Some(55));
}

#[test]
fn a_street_beside_the_interstate_is_not_its_limit() {
    // A 30 frontage road 60 m off a 70 mph I-80 that has no other way.
    let samples = bake(
        vec![
            way(1, "", 30.0, 40.0, -100.1, -99.5),
            way(2, "I 80", 70.0, 40.00055, -100.1, -99.5),
        ],
        "I-80",
    );
    assert!(samples.iter().all(|s| s.mph != Some(30)), "{samples:?}");
}

#[test]
fn an_unposted_interstate_still_marks_the_frontage_road() {
    let mut interstate = way(2, "I 80", 70.0, 40.00055, -100.1, -99.5);
    interstate.mph = None;
    let samples = bake(
        vec![way(1, "", 30.0, 40.0, -100.1, -99.5), interstate],
        "I-80",
    );
    assert!(samples.iter().all(|s| s.mph != Some(30)), "{samples:?}");
}

#[test]
fn town_streets_on_an_interstate_leg_keep_their_postings() {
    // The leg starts on a 30 town street with no Interstate in reach.
    let samples = bake(vec![way(1, "", 30.0, 40.0, -100.1, -99.5)], "I-80");
    assert_eq!(samples.first().and_then(|s| s.mph), Some(30), "{samples:?}");
    let combined = bake(vec![way(1, "", 30.0, 40.0, -100.1, -99.5)], "MS-7 / I-55");
    assert_eq!(combined.first().and_then(|s| s.mph), Some(30));
}

#[test]
fn interstate_numbers_come_from_every_part_of_the_label() {
    assert_eq!(interstate_numbers("I-55 / MS-7"), vec!["55"]);
    assert_eq!(interstate_numbers("US-61 / I-55"), vec!["55"]);
    assert_eq!(interstate_numbers("I-80"), vec!["80"]);
    assert!(interstate_numbers("US-60").is_empty());
}

#[test]
fn a_combined_label_keeps_town_limits_off_its_interstate() {
    // The first half is I-55 at 70; the second half is a town street at
    // 30 with no interstate in the corridor.
    let ways = vec![
        way(1, "I 55", 70.0, 40.0, -100.1, -99.81),
        way(2, "", 30.0, 40.0, -99.81, -99.5),
    ];
    let samples = bake(ways.clone(), "I-55 / MS-7");
    let mph: Vec<_> = samples.iter().map(|s| s.mph).collect();
    assert_eq!(mph, [Some(70), Some(30)], "{samples:?}");
    // A whole-interstate label still refuses the street mid-leg, and
    // keeps it only in the town reach at the leg's end (dev PR 811).
    let samples = bake(ways, "I-55");
    let mph: Vec<_> = samples.iter().map(|s| s.mph).collect();
    assert_eq!(mph, [Some(70), Some(30)], "{samples:?}");
    let total = leg_line().length_m() / M_PER_MI;
    assert!(
        samples[1].at_mi >= total - TOWN_REACH_MI - 0.5,
        "{samples:?}"
    );
}

#[test]
fn a_combined_label_keeps_the_floor_beside_its_interstate() {
    // A 30 mph frontage road nearer the line than I-89, which posts no
    // limit: on the interstate stretch the street reading is refused.
    let frontage = way(1, "", 30.0, 40.0, -100.1, -99.5);
    let mut interstate = way(2, "I 89", 65.0, 40.0005, -100.1, -99.5);
    interstate.mph = None;
    interstate.ca_mph = None;
    let samples = bake(vec![frontage, interstate], "US-4 / I-89");
    assert!(samples.is_empty(), "{samples:?}");
}

#[test]
fn interstate_means_every_road_in_the_label() {
    assert!(is_interstate("I-80"));
    assert!(is_interstate("I-95 / I-295"));
    assert!(!is_interstate("I-55 / MS-7"));
    assert!(!is_interstate("RI-138 / I-95"));
    assert!(!is_interstate("US-60"));
    assert_eq!(interstate_numbers("RI-138 / I-95"), ["95"]);
    assert!(ref_carries_interstate("US 51;I 55", &["55"]));
    assert!(!ref_carries_interstate("MS 55", &["55"]));
}

#[test]
fn repair_drops_a_town_anchor_the_road_contradicts() {
    let s = |at_mi, mph| Sample {
        at_mi,
        mph: Some(mph),
        hgv: false,
        assumed: None,
        kmh: None,
    };
    let mut samples = vec![s(0.0, 25), s(22.0, 65)];
    assert_eq!(repair("US-60", 40.0, &mut samples), 1);
    assert_eq!(samples, vec![s(22.0, 65)]);
    let mut town = vec![s(0.0, 25), s(2.0, 65)];
    assert_eq!(repair("US-60", 40.0, &mut town), 0);
    // The floor ran in bake_leg; what it kept on an Interstate leg stays.
    let mut interstate = vec![s(0.0, 30), s(3.0, 70)];
    assert_eq!(repair("I-55", 40.0, &mut interstate), 0);
    // A combined label is not an interstate leg: its town limits stay.
    let mut mixed = vec![s(0.0, 70), s(50.0, 55), s(58.7, 30)];
    assert_eq!(repair("I-55 / MS-7", 59.0, &mut mixed), 0);
}

#[test]
fn world_rows_keep_the_existing_key_order() {
    let rows = world_rows(
        &[
            Sample {
                at_mi: 0.0,
                mph: Some(65),
                hgv: true,
                assumed: None,
                kmh: None,
            },
            Sample {
                at_mi: 3.0,
                mph: Some(60),
                hgv: false,
                assumed: None,
                kmh: Some(100),
            },
            Sample {
                at_mi: 6.5,
                mph: None,
                hgv: false,
                assumed: None,
                kmh: None,
            },
            Sample {
                at_mi: 9.0,
                mph: Some(55),
                hgv: false,
                assumed: Some("assumed"),
                kmh: None,
            },
        ],
        "src",
    );
    let text: Vec<String> = rows
        .iter()
        .map(|r| crate::pyjson::dumps(r, &crate::pyjson::Options::compact()))
        .collect();
    assert_eq!(
        text,
        vec![
            r#"{"at_mi": 0.0, "mph": 65, "source": "src", "hgv": true}"#,
            r#"{"at_mi": 3.0, "mph": 60, "kmh": 100, "source": "src", "hgv": false}"#,
            r#"{"at_mi": 6.5, "mph": null}"#,
            r#"{"at_mi": 9.0, "mph": 55, "source": "assumed", "hgv": false}"#,
        ]
    );
}
