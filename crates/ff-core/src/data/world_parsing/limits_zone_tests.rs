//! The dwell filter's rules for agency readings: a run goes on through
//! same-number neighbours, an agency reading explains a town speed, and a
//! town's short agency steps read as one zone. The real cases are the rows
//! in `data/world_source/legs/` at the ledger rebuild of 2026-12-09.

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
    // KDOT's 65 for 1.95 miles is under the 2.17-mile bar alone, but the
    // map's own 65 carries on past the ledger span.
    let kept = dwell_filter_speed_limits(
        &[
            osm(0.0, 80.0),
            agency(10.0, 65.0),
            osm(11.95, 65.0),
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
        &[osm(0.0, 80.0), agency(10.0, 65.0), osm(11.95, 80.0)],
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
    let mut truck = osm(11.95, 65.0);
    truck.hgv = true;
    let kept = dwell_filter_speed_limits(
        &[osm(0.0, 80.0), agency(10.0, 65.0), truck, osm(13.0, 80.0)],
        30.0,
        &[],
    );
    assert!(!kept.iter().any(|s| s.at_mi == 10.0));
}

#[test]
fn an_agency_reading_explains_a_town_speed() {
    // Half a mile of 35 after a 65 with no village nearby: three real
    // seconds of a 35 is 0.44 miles, six is 0.89.
    let town = |s: SpeedLimitSample| {
        dwell_filter_speed_limits(&[osm(0.0, 65.0), s, osm(10.5, 65.0)], 30.0, &[])
    };
    assert_eq!(
        read(&town(agency(10.0, 35.0))),
        vec![(0.0, Some(65.0)), (10.0, Some(35.0)), (10.5, Some(65.0))]
    );
    // OpenStreetMap's 35 needs a place to explain it, as before.
    assert_eq!(town(osm(10.0, 35.0)).len(), 1);
    // A statute default is not a reading of a sign.
    assert_eq!(town(row(10.0, Some(35.0), ASSUMED)).len(), 1);
    // An agency step above town speed takes the full bar: a 50 needs 1.67
    // miles.
    let kept = dwell_filter_speed_limits(
        &[osm(0.0, 65.0), agency(10.0, 50.0), osm(11.0, 65.0)],
        30.0,
        &[],
    );
    assert_eq!(kept.len(), 1);
    // A rise to a town speed is not a town's doing.
    let kept = dwell_filter_speed_limits(
        &[osm(0.0, 25.0), agency(10.0, 35.0), osm(10.5, 25.0)],
        30.0,
        &[],
    );
    assert_eq!(kept.len(), 1);
}

#[test]
fn a_towns_short_agency_steps_read_as_one_zone() {
    // 70, 50, 35, 30 into a town. The 70 and the 50 are above town speed
    // and judged alone; the 35 (0.3 mi, 2.0 real seconds) and the 30 (0.3
    // mi, 2.6 s) each fail the three-second bar, together they pass it.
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
        vec![(0.0, Some(75.0)), (11.9, Some(30.0)), (12.5, Some(75.0))]
    );
    assert_eq!(
        kept[1].source,
        format!(
            "Derived: agency zones of 35 and 30 mph, each too short to read alone, \
             read as one zone at 30. First: {AGENCY}"
        )
    );
    assert!(kept[1].source.starts_with(DERIVED_ZONE_PREFIX));
    assert!(!kept[1].hgv);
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
fn a_zone_is_not_joined_across_a_truck_posting_or_a_step_above_town_speed() {
    let mut truck = agency(11.9, 35.0);
    truck.hgv = true;
    let kept = dwell_filter_speed_limits(
        &[osm(0.0, 75.0), truck, agency(12.2, 30.0), osm(12.5, 75.0)],
        30.0,
        &[],
    );
    assert_eq!(read(&kept), vec![(0.0, Some(75.0))]);
    let kept = dwell_filter_speed_limits(
        &[
            osm(0.0, 75.0),
            agency(11.9, 35.0),
            agency(12.2, 50.0),
            agency(12.5, 30.0),
            osm(12.8, 75.0),
        ],
        30.0,
        &[],
    );
    assert_eq!(read(&kept), vec![(0.0, Some(75.0))]);
}

#[test]
fn an_openstreetmap_chain_of_short_town_speeds_is_still_dropped() {
    // The same steps as the agency town, read from OpenStreetMap beside a
    // village: each fails the place bar alone, and they are not joined.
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
    // Miles 31.7 to 39.4, with the rows either side. The tree is unposted
    // from 2.1 and again from 39.4: the map's 65 does not follow KDOT's 65
    // at 37.45, a gap does, so the run cannot go on through it, and the 1.95
    // miles are under the 65's bar. La Crosse's 20 reads to the gap.
    let rows = [
        osm(0.3, 35.0),
        gap(2.1),
        osm(31.7, 30.0),
        agency(31.95, 45.0),
        agency(32.05, 55.0),
        agency(32.35, 65.0),
        agency(35.25, 55.0),
        agency(35.55, 45.0),
        osm(35.75, 30.0),
        agency(35.95, 20.0),
        osm(36.45, 30.0),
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
            (35.95, Some(20.0)),
            (39.4, None),
            (59.3, Some(35.0)),
        ]
    );
}

#[test]
fn lampasas_to_stephenville_into_hamilton() {
    // Miles 38.9 to 45.5 of US-281. TxDOT's 30 at 45.15 holds 0.35 miles,
    // just over three real seconds, so it reads alone; the 35 before it is
    // a run of one (2.0 s) and the 70, 60 and 50 are above town speed.
    let rows = [
        osm(33.0, 75.0),
        osm(37.1, 70.0),
        agency(38.9, 75.0),
        agency(42.65, 70.0),
        agency(44.25, 60.0),
        agency(44.55, 50.0),
        osm(44.65, 40.0),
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
            (45.15, Some(30.0)),
            (45.5, Some(35.0)),
            (48.5, Some(75.0)),
        ]
    );
}

#[test]
fn enid_to_oklahoma_city_around_mile_20_5() {
    // ODOT's 25 for 0.2 mile sits between two OpenStreetMap 35s, so it is
    // a run of one (2.4 s) and goes; ODOT's 45 for 0.8 mile lowers the 65
    // to a town speed and holds past the three-second bar (0.69 mi).
    let rows = [
        osm(11.5, 65.0),
        osm(19.7, 55.0),
        agency(20.0, 45.0),
        osm(20.05, 35.0),
        agency(20.55, 25.0),
        osm(20.75, 35.0),
        agency(21.15, 45.0),
        agency(21.95, 55.0),
        agency(22.25, 65.0),
    ];
    let kept = dwell_filter_speed_limits(&rows, 84.0, &[]);
    assert_eq!(
        read(&kept),
        vec![(11.5, Some(65.0)), (21.15, Some(45.0)), (22.25, Some(65.0))]
    );
}
