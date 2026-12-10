//! The dwell filter's rules for agency readings: a run goes on through
//! same-number neighbours, an agency reading takes the place bar at any
//! number, and short agency steps on one side of the last kept posting read
//! as one zone. The real cases are the rows in `data/world_source/legs/` at
//! the ledger rebuild with confirmed spans (2026-12-09, 547 spans).

use super::*;

const OSM: &str = "OpenStreetMap maxspeed tags on the corridor highway ways";
const AGENCY: &str = "Agency read: State DOT, Speed zones, read 2026-12-09.";
const ASSUMED: &str = "Assumed (statute default): State code, read 2026-12-09.";

fn row(at_mi: f64, mph: Option<f64>, source: &str) -> SpeedLimitSample {
    SpeedLimitSample {
        at_mi,
        mph,
        source: source.to_string(),
        hgv: false,
    }
}

fn osm(at_mi: f64, mph: f64) -> SpeedLimitSample {
    row(at_mi, Some(mph), OSM)
}

fn agency(at_mi: f64, mph: f64) -> SpeedLimitSample {
    row(at_mi, Some(mph), AGENCY)
}

fn gap(at_mi: f64) -> SpeedLimitSample {
    row(at_mi, None, "")
}

/// `(at_mi, mph)` of each kept posting.
fn read(kept: &[SpeedLimitSample]) -> Vec<(f64, Option<f64>)> {
    kept.iter().map(|s| (s.at_mi, s.mph)).collect()
}

#[test]
fn a_run_goes_on_through_neighbours_that_post_the_same_number() {
    // An agency 65 for 0.95 mile is under its 1.08-mile place bar alone,
    // but the map's own 65 carries on past the ledger span.
    let kept = dwell_filter_speed_limits(
        &[
            osm(0.0, 80.0),
            agency(10.0, 65.0),
            osm(10.95, 65.0),
            osm(15.0, 80.0),
        ],
        30.0,
        &[],
    );
    assert_eq!(
        read(&kept),
        vec![(0.0, Some(80.0)), (10.0, Some(65.0)), (15.0, Some(80.0))]
    );
    // The same 65 with a different number after it is still too short.
    let kept = dwell_filter_speed_limits(
        &[osm(0.0, 80.0), agency(10.0, 65.0), osm(10.95, 80.0)],
        30.0,
        &[],
    );
    assert_eq!(read(&kept), vec![(0.0, Some(80.0))]);
    // Whatever the source: two OpenStreetMap rows of one number are one run.
    let kept = dwell_filter_speed_limits(
        &[
            osm(0.0, 80.0),
            osm(10.0, 65.0),
            osm(11.5, 65.0),
            osm(15.0, 80.0),
        ],
        30.0,
        &[],
    );
    assert_eq!(kept.len(), 3);
    // A truck posting of the same number is a different posting.
    let mut truck = osm(10.95, 65.0);
    truck.hgv = true;
    let kept = dwell_filter_speed_limits(
        &[osm(0.0, 80.0), agency(10.0, 65.0), truck, osm(13.0, 80.0)],
        30.0,
        &[],
    );
    assert!(!kept.iter().any(|s| s.at_mi == 10.0));
}

#[test]
fn an_agency_reading_takes_the_place_bar_at_any_number() {
    // A mile of 50 after a 65: three real seconds of a 50 is 0.83 miles,
    // six is 1.67.
    let step = |s: SpeedLimitSample| {
        dwell_filter_speed_limits(&[osm(0.0, 65.0), s, osm(11.0, 65.0)], 30.0, &[])
    };
    assert_eq!(
        read(&step(agency(10.0, 50.0))),
        vec![(0.0, Some(65.0)), (10.0, Some(50.0)), (11.0, Some(65.0))]
    );
    // OpenStreetMap's 50 is still a way boundary until it holds six.
    assert_eq!(step(osm(10.0, 50.0)).len(), 1);
    // A statute default is not a reading of a sign.
    assert_eq!(step(row(10.0, Some(50.0), ASSUMED)).len(), 1);
    // A rise is as real as a drop: the agency's 55 out of a town holds a
    // mile, over its 0.92-mile place bar; OpenStreetMap's needs 1.83.
    let rise = |s: SpeedLimitSample| {
        dwell_filter_speed_limits(&[osm(0.0, 35.0), s, osm(11.0, 35.0)], 30.0, &[])
    };
    assert_eq!(rise(agency(10.0, 55.0)).len(), 3);
    assert_eq!(rise(osm(10.0, 55.0)).len(), 1);
    // A town speed from an agency, with no village beside it.
    assert_eq!(
        read(&dwell_filter_speed_limits(
            &[osm(0.0, 65.0), agency(10.0, 35.0), osm(10.5, 65.0)],
            30.0,
            &[]
        )),
        vec![(0.0, Some(65.0)), (10.0, Some(35.0)), (10.5, Some(65.0))]
    );
}

#[test]
fn short_agency_steps_below_the_kept_posting_read_as_one_zone() {
    // 70, 50, 35, 30 into a town. The 70 holds 1.6 miles, over its place
    // bar of 1.17, and reads alone. Below it the 50 (0.3 mi, 1.1 real
    // seconds), the 35 (2.0 s) and the 30 (2.6 s) each fail the place bar;
    // together they pass it.
    let kept = dwell_filter_speed_limits(
        &[
            osm(0.0, 75.0),
            agency(10.0, 70.0),
            agency(11.6, 50.0),
            agency(11.9, 35.0),
            agency(12.2, 30.0),
            osm(12.5, 75.0),
        ],
        30.0,
        &[],
    );
    assert_eq!(
        read(&kept),
        vec![
            (0.0, Some(75.0)),
            (10.0, Some(70.0)),
            (11.6, Some(30.0)),
            (12.5, Some(75.0))
        ]
    );
    assert_eq!(
        kept[2].source,
        format!(
            "Derived: agency zones of 50, 35 and 30 mph, each too short to read alone, \
             read as one zone at 30. First: {AGENCY}"
        )
    );
    assert!(kept[2].source.starts_with(DERIVED_ZONE_PREFIX));
    assert!(is_agency_read(&kept[2]));
    assert!(!kept[2].hgv);
    // Rows of one number add up as one member: 35 holds 0.15 + 0.25 miles
    // (2.7 s), 30 holds 0.2 (1.8 s), so the zone reads 35.
    let kept = dwell_filter_speed_limits(
        &[
            osm(0.0, 75.0),
            agency(11.9, 35.0),
            agency(12.05, 30.0),
            agency(12.25, 35.0),
            osm(12.5, 75.0),
        ],
        30.0,
        &[],
    );
    assert_eq!(kept[1].mph, Some(35.0));
    assert!(kept[1].source.contains("zones of 35 and 30 mph"));
    // Too little in all: 0.15 of a 35 and 0.15 of a 30 is 2.3 seconds.
    let kept = dwell_filter_speed_limits(
        &[
            osm(0.0, 75.0),
            agency(11.9, 35.0),
            agency(12.05, 30.0),
            osm(12.2, 75.0),
        ],
        30.0,
        &[],
    );
    assert_eq!(read(&kept), vec![(0.0, Some(75.0))]);
}

#[test]
fn short_agency_steps_above_the_kept_posting_read_as_one_zone() {
    // Out of a 35 town: a 45 for 0.3 mile (1.3 s) and a 55 for 0.6 (2.0 s)
    // each fail the place bar, and read as one zone at 55.
    let kept = dwell_filter_speed_limits(
        &[
            osm(0.0, 35.0),
            agency(10.0, 45.0),
            agency(10.3, 55.0),
            osm(10.9, 35.0),
        ],
        30.0,
        &[],
    );
    assert_eq!(
        read(&kept),
        vec![(0.0, Some(35.0)), (10.0, Some(55.0)), (10.9, Some(35.0))]
    );
}

#[test]
fn steps_down_then_up_are_two_runs() {
    // After a 45: a 35 and a 30 below it read as a zone at 30; then the 50
    // and the 55 are above that zone, and read as a second zone at 55.
    let kept = dwell_filter_speed_limits(
        &[
            osm(0.0, 45.0),
            agency(10.0, 35.0),
            agency(10.3, 30.0),
            agency(10.6, 50.0),
            agency(10.9, 55.0),
            osm(11.6, 45.0),
        ],
        30.0,
        &[],
    );
    assert_eq!(
        read(&kept),
        vec![
            (0.0, Some(45.0)),
            (10.0, Some(30.0)),
            (10.6, Some(55.0)),
            (11.6, Some(45.0))
        ]
    );
    assert!(kept[2].source.contains("zones of 50 and 55 mph"));
}

#[test]
fn a_zone_is_not_joined_across_a_truck_posting_or_a_gap() {
    let mut truck = agency(11.9, 35.0);
    truck.hgv = true;
    let kept = dwell_filter_speed_limits(
        &[osm(0.0, 75.0), truck, agency(12.2, 30.0), osm(12.5, 75.0)],
        30.0,
        &[],
    );
    assert_eq!(read(&kept), vec![(0.0, Some(75.0))]);
    // After an unposted stretch there is no side to be on: each step is
    // judged alone.
    let kept = dwell_filter_speed_limits(
        &[
            gap(0.0),
            agency(10.0, 35.0),
            agency(10.3, 30.0),
            osm(10.6, 55.0),
        ],
        30.0,
        &[],
    );
    assert_eq!(read(&kept), vec![(0.0, None), (10.6, Some(55.0))]);
}

#[test]
fn an_openstreetmap_chain_of_short_town_speeds_is_still_dropped() {
    // The same steps as the agency town, read from OpenStreetMap beside a
    // village: each fails its bar alone, and they are not joined.
    let kept = dwell_filter_speed_limits(
        &[
            osm(0.0, 75.0),
            osm(10.0, 70.0),
            osm(11.6, 50.0),
            osm(11.9, 35.0),
            osm(12.2, 30.0),
            osm(12.5, 75.0),
        ],
        30.0,
        &[12.0],
    );
    assert_eq!(read(&kept), vec![(0.0, Some(75.0))]);
}

#[test]
fn great_bend_to_hays_through_la_crosse() {
    // Miles 31.7 to 39.4, with the rows either side. KDOT's 55, 45 and 30
    // into La Crosse read as one zone at 30; the 20 reads alone; the 30, 45
    // and 55 out read as a zone at 30; KDOT's 65 at 37.45 holds 1.95 miles,
    // over its place bar of 1.08, and reads to the unposted stretch at 39.4.
    // The 30, 45 and 55 at 31.7 follow an unposted stretch, so they have no
    // side to be on, and each is too short alone.
    let rows = [
        osm(0.3, 35.0),
        gap(2.1),
        agency(31.7, 30.0),
        agency(31.95, 45.0),
        agency(32.05, 55.0),
        agency(32.35, 65.0),
        agency(35.25, 55.0),
        agency(35.55, 45.0),
        agency(35.75, 30.0),
        agency(35.95, 20.0),
        agency(36.45, 30.0),
        agency(36.75, 45.0),
        agency(37.05, 55.0),
        agency(37.45, 65.0),
        gap(39.4),
        osm(59.3, 35.0),
    ];
    // Rush Center and La Crosse, the villages beside the road.
    let kept = dwell_filter_speed_limits(&rows, 61.0, &[31.48, 35.75]);
    assert_eq!(
        read(&kept),
        vec![
            (0.3, Some(35.0)),
            (2.1, None),
            (32.35, Some(65.0)),
            (35.25, Some(30.0)),
            (35.95, Some(20.0)),
            (36.45, Some(30.0)),
            (37.45, Some(65.0)),
            (39.4, None),
            (59.3, Some(35.0)),
        ]
    );
}

#[test]
fn lampasas_to_stephenville_into_hamilton() {
    // Miles 38.9 to 45.5 of US-281. TxDOT's 70 holds 1.6 miles and reads
    // alone; the 60, 50, 40 and 35 below it read as one zone at 35 (the 35
    // holds 2.0 of their 4.4 real seconds); the 30 holds 0.35 miles, just
    // over its bar, and reads alone.
    let rows = [
        osm(33.0, 75.0),
        osm(37.1, 70.0),
        agency(38.9, 75.0),
        agency(42.65, 70.0),
        agency(44.25, 60.0),
        agency(44.55, 50.0),
        agency(44.65, 40.0),
        agency(44.85, 35.0),
        agency(45.15, 30.0),
        osm(45.5, 35.0),
        osm(48.5, 75.0),
    ];
    let kept = dwell_filter_speed_limits(&rows, 86.0, &[]);
    assert_eq!(
        read(&kept),
        vec![
            (33.0, Some(75.0)),
            (42.65, Some(70.0)),
            (44.25, Some(35.0)),
            (45.15, Some(30.0)),
            (45.5, Some(35.0)),
            (48.5, Some(75.0)),
        ]
    );
}

#[test]
fn enid_to_oklahoma_city_around_mile_20_5() {
    // ODOT reads 35 either side of its 25. The 35 at 20.05 holds half a
    // mile and reads alone; the 25 (0.2 mi, 2.4 s) is then a run of one
    // below it and goes. The 45 at 21.15 holds 0.8 miles, over its bar of
    // 0.69, and the 55 after it is a run of one (1.0 s).
    let rows = [
        osm(11.5, 65.0),
        osm(19.7, 55.0),
        agency(20.0, 45.0),
        agency(20.05, 35.0),
        agency(20.55, 25.0),
        agency(20.75, 35.0),
        agency(21.15, 45.0),
        agency(21.95, 55.0),
        agency(22.25, 65.0),
    ];
    let kept = dwell_filter_speed_limits(&rows, 84.0, &[]);
    assert_eq!(
        read(&kept),
        vec![
            (11.5, Some(65.0)),
            (20.05, Some(35.0)),
            (21.15, Some(45.0)),
            (22.25, Some(65.0))
        ]
    );
}

#[test]
fn a_derived_lower_of_two_posting_is_a_sign_like_an_agency_reading() {
    // Denver to Silverthorne on the 6th Avenue Freeway (stage 3): the map's
    // 30 from mile 0, then the ledger's derived 45 from 2.25 to 3.5 (1.25
    // mile, under the 1.38-mile bar an OpenStreetMap 45 needs), then the
    // agency's 55. Without the sign treatment the 45 is dropped and the 30
    // runs on to 3.5.
    let derived = "Derived (lower of two sources): Colorado Department of Transportation, \
                   Highways layer reads 55 mph here; OpenStreetMap, edited 2026, reads 45. The \
                   lower of the two stands, read 2026-12-09.";
    let samples = [
        osm(0.0, 30.0),
        row(2.25, Some(45.0), derived),
        agency(3.5, 55.0),
        agency(4.8, 65.0),
    ];
    let kept = dwell_filter_speed_limits(&samples, 30.0, &[]);
    assert_eq!(
        read(&kept),
        vec![
            (0.0, Some(30.0)),
            (2.25, Some(45.0)),
            (3.5, Some(55.0)),
            (4.8, Some(65.0))
        ]
    );
    // It is a sign, not an agency's own number.
    assert!(!is_agency_read(&kept[1]));
    // The same 45 read from OpenStreetMap alone is too short and folds.
    let mut osm_only = samples.clone();
    osm_only[1] = osm(2.25, 45.0);
    let kept = dwell_filter_speed_limits(&osm_only, 30.0, &[]);
    assert!(
        kept.iter().all(|s| s.mph != Some(45.0)),
        "{:?}",
        read(&kept)
    );
}
