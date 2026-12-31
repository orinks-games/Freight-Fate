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

/// A crossing at grade blocks only on its own row's count or one derived
/// from counted rows on its line: a line's assumed count (no row counts
/// it) gives a crossing with no count of its own no trains. A row that says
/// 0 and 0 keeps its 0.
#[test]
fn an_assumed_line_count_never_makes_a_crossing_block() {
    use super::export::{read_region, Export};
    use super::matching::line_facts;
    let mut e = Export::default();
    let text = [
        serde_json::json!({"t":"segment","id":"narn:1","region":"US-ZZ",
            "line":[[0.49,0.51],[0.51,0.51]],"traffic":"freight","usage":"main","tracks":2,
            "trains_per_day":{"day":9,"night":9,"kind":"assumed","passenger":null,
                "source":"no at-grade row counts this line; assumed for a main line: test"},
            "source":{"key":"narn","id":"1"},"verified":"2026-10-19","confidence":"derived",
            "licence":"public-domain"}),
        serde_json::json!({"t":"crossing","id":"fra:1","region":"US-ZZ","lat":0.5,"lon":0.51,
            "segment":"narn:1","at_m":0,"position":"at_grade","access":"public",
            "purpose":"highway","road":{"name":"X","ref":null,"class":null,"osm_way":null},
            "warning":["gates"],"horn":"sounded","trains_per_day":null,
            "source":{"key":"fra","id":"1"},"verified":"2026-10-09","confidence":"read",
            "licence":"public-domain"}),
        serde_json::json!({"t":"crossing","id":"fra:2","region":"US-ZZ","lat":0.5,"lon":0.51,
            "segment":"narn:1","at_m":0,"position":"rail_over","access":"public",
            "purpose":"highway","road":{"name":"X","ref":null,"class":null,"osm_way":null},
            "warning":[],"horn":"sounded","trains_per_day":null,
            "source":{"key":"fra","id":"2"},"verified":"2026-10-09","confidence":"read",
            "licence":"public-domain"}),
        serde_json::json!({"t":"crossing","id":"fra:3","region":"US-ZZ","lat":0.5,"lon":0.51,
            "segment":"narn:1","at_m":0,"position":"at_grade","access":"public",
            "purpose":"highway","road":{"name":"X","ref":null,"class":null,"osm_way":null},
            "warning":["gates"],"horn":"sounded",
            "trains_per_day":{"day":0,"night":0,"kind":"read","source":"FRA"},
            "source":{"key":"fra","id":"3"},"verified":"2026-10-09","confidence":"read",
            "licence":"public-domain"}),
    ]
    .iter()
    .map(|v| v.to_string())
    .collect::<Vec<_>>()
    .join("\n");
    read_region("US-ZZ", &text, &mut e);
    assert!(e.refused.is_empty(), "{:?}", e.refused);
    let seg = &e.segments[0];
    let at = |id: &str| e.crossings.iter().find(|c| c.id == id).unwrap();
    let grade = line_facts(seg, Some(at("fra:1")));
    assert_eq!((grade.day, grade.night), (0.0, 0.0), "{grade:?}");
    let over = line_facts(seg, Some(at("fra:2")));
    assert_eq!((over.day, over.night), (9.0, 9.0), "heard over the road");
    let zero = line_facts(seg, Some(at("fra:3")));
    assert_eq!(
        (zero.day, zero.night, zero.trains_kind.name()),
        (0.0, 0.0, "read")
    );
}

#[test]
fn a_silent_separated_row_and_the_assumed_table() {
    use super::sample::{assumed_counts, silent_count, ASSUMED_COUNTS};
    assert!(silent_count("RR Over", 0.0, 0.0));
    assert!(
        !silent_count("At Grade", 0.0, 0.0),
        "a 0 at grade is a reading"
    );
    assert!(!silent_count("RR Under", 3.0, 4.0));
    // The passenger class sets through trains only.
    assert_eq!(
        assumed_counts("main", &["intercity", "commuter"]).0,
        "passenger"
    );
    assert_eq!(assumed_counts("main", &["tourist"]).0, "main");
    assert_eq!(assumed_counts("branch", &[]).3, None);
    for row in ASSUMED_COUNTS {
        assert!(
            row.4.contains("median"),
            "{}: every figure has a source",
            row.0
        );
        // No class assumes passenger trains: they run only where FRA
        // reads them.
        assert_eq!(row.3, None, "{}", row.0);
    }
}

/// FRA counts passenger trains inside its through count. Where a row's
/// passenger figure is above its through count, the passenger figure is
/// the total, split assumed; the traffic word then follows the counts and
/// names the word NARN gave.
#[test]
fn passenger_trains_set_the_total_and_the_traffic_word() {
    use super::export::{read_region, Export};
    use super::matching::line_facts;
    let row = |id: &str, day: f64, night: f64, passenger: f64| {
        serde_json::json!({"t":"crossing","id":id,"region":"US-ZZ","lat":0.5,"lon":0.51,
            "segment":"narn:1","at_m":0,"position":"at_grade","access":"public",
            "purpose":"highway","road":{"name":"X","ref":null,"class":null,"osm_way":null},
            "warning":["gates"],"horn":"sounded",
            "trains_per_day":{"day":day,"night":night,"passenger":passenger,"kind":"read",
                "source":"FRA crossing inventory"},
            "source":{"key":"fra","id":id},"verified":"2026-10-09","confidence":"read",
            "licence":"public-domain"})
    };
    let mut e = Export::default();
    let text = [
        serde_json::json!({"t":"segment","id":"narn:1","region":"US-ZZ",
            "line":[[0.49,0.51],[0.51,0.51]],"traffic":"freight","usage":"main","tracks":2,
            "source":{"key":"narn","id":"1"},"verified":"2026-10-19","confidence":"derived",
            "licence":"public-domain"}),
        row("fra:1", 3.0, 1.0, 8.0),
        row("fra:2", 3.0, 1.0, 2.0),
    ]
    .iter()
    .map(|v| v.to_string())
    .collect::<Vec<_>>()
    .join("\n");
    read_region("US-ZZ", &text, &mut e);
    assert!(e.refused.is_empty(), "{:?}", e.refused);
    let seg = &e.segments[0];
    let at = |id: &str| e.crossings.iter().find(|c| c.id == id).unwrap();
    let above = line_facts(seg, Some(at("fra:1")));
    assert_eq!((above.day, above.night), (4.0, 4.0));
    assert_eq!(above.split_kind.map(|k| k.name()), Some("assumed"));
    assert_eq!(above.traffic, "passenger_only");
    assert_eq!(above.traffic_conflict.as_deref(), Some("narn_freight"));
    let inside = line_facts(seg, Some(at("fra:2")));
    assert_eq!((inside.day, inside.night), (3.0, 1.0));
    assert_eq!(inside.split_kind, None);
    assert_eq!(inside.traffic, "shared");
}

/// A map node places a crossing only where the leg's offset from it and
/// the crossing angle explain how far along the line meets the track:
/// tc:12603 (15 m off, 14 degrees, 62 m) fits; fra:912964W (13.5 m off,
/// 17 degrees, 160 m) does not.
#[test]
fn the_node_allowance_follows_the_crossing_angle() {
    use super::osm_state::{node_fit_m, NODE_FIT_TOL_M};
    assert!(node_fit_m(15.4, 61.7, 14.1).abs() <= NODE_FIT_TOL_M);
    assert!(node_fit_m(0.6, 1.5, 95.0).abs() <= NODE_FIT_TOL_M);
    assert!(node_fit_m(13.5, 160.3, 17.4).abs() > NODE_FIT_TOL_M);
    // Square to the track, 60 m off the node: 60 + d would let it in.
    assert!(node_fit_m(5.0, 60.0, 90.0).abs() > NODE_FIT_TOL_M);
}

#[test]
fn a_separation_names_the_row_road_only_by_a_shared_part() {
    use super::settle::names_same_road;
    // Barnstable: a farm road bridge says nothing about Hyannis Road.
    assert!(!names_same_road(
        "HINCKLEY'S FARMRD",
        "LOCAL / HYANNIS-BARNSTABLE  ROAD"
    ));
    assert!(names_same_road("US 50 / PICCADILLY ST", "FAP 50 / US 50"));
    assert!(names_same_road("CITY / Main Street", "LS / MAIN ST"));
    assert!(names_same_road("SR4423 / STATE ST", "CITY ST / N STATE ST"));
    // Placeholders name nothing.
    assert!(!names_same_road("TBD / LOCAL", "TBD / LOCAL"));
}
