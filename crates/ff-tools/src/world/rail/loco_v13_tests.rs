//! Locomotive's export 1.3.0 read for the trucking map: road ways and
//! numbers, DOT-number links, warning tags and evidence traffic, on the
//! synthetic road of `locomotive_tests.rs` (latitude 0.5, "Synthetic
//! Highway 1", which here follows OpenStreetMap way 77).

use serde_json::json;

use super::export::{read_region, Confidence, Export};
use super::federal_link::add_federal;
use super::locomotive::read_locomotive;
use super::locomotive_tests::{across, level, road, write_export};
use super::matching::{match_leg, Index, LegRail};
use super::roads::RoadAt;

fn on_way_77(_: f64) -> RoadAt {
    let mut r = RoadAt::default();
    r.add_name("Synthetic Highway 1");
    r.ways.insert(77);
    r
}

/// A 1.3.0 level crossing at `lon` whose road is made of `ways`, named
/// `name`, with `numbers` and `warning` tags.
fn level_13(
    id: &str,
    lon: f64,
    ways: &[i64],
    name: &str,
    numbers: serde_json::Value,
    warning: serde_json::Value,
) -> serde_json::Value {
    let mut v = level(id, lon, "x", "primary");
    v["road"]["name"] = json!(name);
    v["road"]["ref"] = json!(null);
    v["road"]["routes"] = json!(null);
    v["road"]["osm_way_ids"] = json!(ways);
    v["road"]["other_osm_way_ids"] = json!(null);
    v["osm_node_id"] = json!(5000);
    v["number_tags"] = numbers;
    v["warning_tags"] = warning;
    v
}

fn federal_at(lat: f64, lon: f64, id: &str, name: &str) -> Export {
    let mut f = Export::default();
    let text = json!({"t":"crossing","id":id,"region":"US-ZZ","lat":lat,"lon":lon,"segment":"n1",
        "at_m":0,"position":"at_grade","access":"public","purpose":"highway",
        "road":{"name":name,"ref":null,"class":null,"osm_way":null},
        "warning":["gates"],"horn":"sounded",
        "trains_per_day":{"day":4,"night":2,"kind":"read","source":"FRA"},
        "source":{"key":"fra","id":id},"verified":"2026-10-09","confidence":"read",
        "licence":"public-domain"})
    .to_string();
    read_region("US-ZZ", &text, &mut f);
    assert!(f.refused.is_empty(), "{:?}", f.refused);
    f
}

fn run(
    crossing: serde_json::Value,
    federal: Option<Export>,
) -> (LegRail, super::locomotive::Report) {
    let dir = tempfile::tempdir().unwrap();
    write_export(
        dir.path(),
        "1.3.0",
        &[across("x", 0.51, "freight")],
        &[crossing],
    );
    let (mut e, mut report) = read_locomotive(dir.path()).unwrap();
    assert!(e.refused.is_empty(), "{:?}", e.refused);
    if let Some(f) = federal {
        add_federal(&mut e, &f, &mut report);
    }
    (match_leg(&Index::new(&e), &road(), &on_way_77), report)
}

fn reason<'a>(out: &'a LegRail, id: &str) -> (&'a str, &'a str) {
    let r = out
        .rows
        .iter()
        .find(|r| r.id == id)
        .unwrap_or_else(|| panic!("{id}: {:#?}", out.rows));
    (r.verdict, r.reason.as_str())
}

#[test]
fn the_maps_level_crossing_on_the_legs_way_is_listed_and_never_blocks_alone() {
    let c = level_13("a", 0.51, &[77], "Main Street", json!(null), json!(null));
    let (out, _) = run(c, None);
    assert!(out.crossings.is_empty());
    let (verdict, why) = reason(&out, "ovc:a");
    assert_eq!(verdict, "left off");
    assert!(why.contains("on the leg's road (way 77)"), "{why}");
}

#[test]
fn a_dot_number_links_the_federal_row_to_the_maps_crossing_and_both_block() {
    // The federal row stands 40 m from the map's node: too far to link by
    // place (30 m), linked by its number.
    let c = level_13(
        "a",
        0.51,
        &[77],
        "Main Street",
        json!({"ref:fra_crossing": "000001A"}),
        json!(null),
    );
    let fed = federal_at(
        0.5 + 40.0 / 111_319.5,
        0.51,
        "fra:000001A",
        "SYNTHETIC HIGHWAY 1",
    );
    let (out, report) = run(c, Some(fed));
    assert_eq!(report.linked_by_number, 1);
    assert_eq!(out.crossings.len(), 1, "{:#?}", out.rows);
    assert!(
        out.crossings[0].matched.contains("ovc:a by way 77"),
        "{}",
        out.crossings[0].matched
    );
}

#[test]
fn a_pair_that_names_different_roads_blocks_nothing_and_is_listed() {
    let c = level_13("a", 0.51, &[99], "Other Road", json!(null), json!(null));
    let fed = federal_at(0.5, 0.51, "fra:000002B", "SYNTHETIC HIGHWAY 1");
    let (out, report) = run(c, Some(fed));
    assert_eq!(report.linked_by_place, 1);
    assert!(out.crossings.is_empty());
    let (verdict, why) = reason(&out, "fra:000002B");
    assert_eq!(verdict, "conflict");
    assert!(why.contains("disagree on the road"), "{why}");
}

#[test]
fn where_the_tags_and_the_federal_row_disagree_the_federal_warning_is_kept() {
    let c = level_13(
        "a",
        0.51,
        &[77],
        "Synthetic Highway 1",
        json!(null),
        json!({"crossing:barrier": "no", "crossing:light": "no"}),
    );
    let fed = federal_at(0.5, 0.51, "fra:000003C", "SYNTHETIC HIGHWAY 1");
    let (out, report) = run(c, Some(fed));
    assert_eq!(report.warning_disagrees.len(), 1);
    assert_eq!(out.crossings.len(), 1);
    assert_eq!(out.crossings[0].warning, "gates");
}

#[test]
fn evidence_traffic_is_assumed_for_now() {
    let mut seg = across("x", 0.51, "freight");
    seg["activity"]["basis"] = json!("evidence");
    seg["activity"]["confidence"] = json!("high");
    let dir = tempfile::tempdir().unwrap();
    write_export(dir.path(), "1.3.0", &[seg], &[]);
    let (e, _) = read_locomotive(dir.path()).unwrap();
    assert_eq!(e.segments[0].traffic_kind, Confidence::Assumed);
}
