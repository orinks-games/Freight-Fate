//! The matching rule against the synthetic fixture: a road along latitude
//! 0.5 from longitude 0.50 to 0.60, named "Synthetic Highway 1", which the
//! fixture's records are written around.

use std::path::Path;

use super::export::{read_export, ReadOptions};
use super::matching::{match_leg, Index};
use super::roads::RoadAt;
use crate::world::layers::Route;
use crate::world::osm::geo::LegLine;

fn fixture() -> super::export::Export {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/rail-road-export/v1");
    read_export(
        &dir,
        ReadOptions {
            allow_synthetic: true,
        },
    )
    .unwrap()
}

fn synthetic_road() -> Route {
    let pts: Vec<(f64, f64)> = (0..=100).map(|i| (0.5, 0.50 + i as f64 * 0.001)).collect();
    let line = LegLine::new(pts);
    let miles = line.length_m() / crate::world::osm::geo::M_PER_MI;
    Route::new(&line, miles)
}

fn highway_one(_: f64) -> RoadAt {
    let mut r = RoadAt::default();
    r.add_name("Synthetic Highway 1");
    r
}

#[test]
fn the_fixture_attaches_each_case_once() {
    let export = fixture();
    let index = Index::new(&export);
    let route = synthetic_road();
    let out = match_leg(&index, &route, &highway_one);
    let ids = |v: Vec<&str>| v.into_iter().map(String::from).collect::<Vec<_>>();
    assert_eq!(
        out.crossings
            .iter()
            .map(|c| c.id.clone())
            .collect::<Vec<_>>(),
        ids(vec!["zz-syn-x1", "zz-syn-x8"]),
        "{:#?}",
        out.rows
    );
    let x8 = &out.crossings[1];
    assert_eq!(x8.horn, "quiet_zone");
    assert_eq!(x8.warning, "lights");
    assert_eq!(out.crossings[0].warning, "gates");
    assert!((out.crossings[0].angle_deg - 90.0).abs() < 1.0);
    let seps: Vec<(String, bool)> = out
        .separations
        .iter()
        .map(|s| (s.id.clone(), s.rail_over))
        .collect();
    assert_eq!(
        seps,
        vec![("zz-syn-x4".into(), true), ("zz-syn-x5".into(), false)]
    );
    // The out-of-use and uncertain lines carry no trains.
    let left = |id: &str| {
        out.rows
            .iter()
            .find(|r| r.id == id)
            .map(|r| r.reason.clone())
            .unwrap_or_default()
    };
    assert!(
        left("zz-syn-x6").contains("out_of_use"),
        "{}",
        left("zz-syn-x6")
    );
    assert!(
        left("zz-syn-x7").contains("uncertain"),
        "{}",
        left("zz-syn-x7")
    );
    // The branch 60 m north runs beside the road, with its public side
    // road crossing and not the private one.
    assert_eq!(out.beside.len(), 1, "{:#?}", out.beside);
    let b = &out.beside[0];
    assert!(b.left, "north of an eastbound road is on the left");
    assert!((b.offset_ft - 197.0).abs() < 10.0, "{}", b.offset_ft);
    assert!(b.to_mi - b.from_mi > 2.0);
    assert_eq!(
        b.side_crossings
            .iter()
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        vec!["zz-syn-x2"]
    );
    assert!(out.unexplained.is_empty(), "{:?}", out.unexplained);
}

#[test]
fn a_crossing_on_another_road_is_never_attached() {
    let export = fixture();
    let index = Index::new(&export);
    let route = synthetic_road();
    let other = |_: f64| {
        let mut r = RoadAt::default();
        r.add_name("Some Other Road");
        r
    };
    let out = match_leg(&index, &route, &other);
    assert!(out.crossings.is_empty());
    // Separations do not depend on the road's name.
    assert_eq!(out.separations.len(), 2);
}

#[test]
fn reversing_the_road_flips_the_side_only() {
    let export = fixture();
    let index = Index::new(&export);
    let fwd = synthetic_road();
    let mut pts = fwd.points.clone();
    pts.reverse();
    let line = LegLine::new(pts);
    let rev = Route::new(&line, fwd.total_mi());
    let a = match_leg(&index, &fwd, &highway_one);
    let b = match_leg(&index, &rev, &highway_one);
    assert_eq!(a.crossings.len(), b.crossings.len());
    assert!(!b.beside[0].left);
    let total = fwd.total_mi();
    assert!((a.crossings[0].at_mi - (total - b.crossings[1].at_mi)).abs() < 0.01);
}
