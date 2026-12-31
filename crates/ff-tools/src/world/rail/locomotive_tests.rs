//! The Locomotive reader against a hand-made `ff-rail-export` 1.0.0: one
//! record of each kind the reader must handle, around the same synthetic
//! road as `tests.rs` (latitude 0.5, longitude 0.50 to 0.60, named
//! "Synthetic Highway 1").

use std::io::Write;
use std::path::Path;

use serde_json::json;
use sha2::{Digest, Sha256};

use super::export::{read_region, Confidence, Export, Position, Traffic};
use super::federal_link::add_federal;
use super::locomotive::{read_locomotive, Report};
use super::matching::{match_leg, Index};
use super::roads::RoadAt;
use crate::world::layers::Route;
use crate::world::osm::geo::{LegLine, M_PER_MI};

pub(super) fn track(
    id: &str,
    line: Vec<[f64; 2]>,
    traffic: &str,
    usage: &str,
) -> serde_json::Value {
    json!({
        "id": format!("ovs:{id}"),
        "segment_id": id,
        "span": [0.0, 1.0],
        "length_m": 0.0,
        // [lon, lat], as the export writes it.
        "geometry": line.iter().map(|p| [p[1], p[0]]).collect::<Vec<_>>(),
        "bridges": [],
        "tunnels": [],
        "country": "ZZ",
        "rail": {
            "track": if traffic == "out_of_use" { "out_of_use" } else { "line" },
            "state": "in_use", "service": null, "usage": usage, "gauge_mm": 1435,
            "electrification": "none", "voltage": null, "maxspeed_kmh": 80,
            "operator": "SYN", "name": null, "ref": null
        },
        "activity": {
            "traffic": traffic, "basis": "tagged", "confidence": "low",
            "evidence": [], "checked": null, "train_route": false
        },
        // A field this reader does not know: a minor version may add one.
        "future_field": {"anything": 1}
    })
}

/// A track crossing the road from south to north at `lon`.
pub(super) fn across(id: &str, lon: f64, traffic: &str) -> serde_json::Value {
    track(id, vec![[0.49, lon], [0.51, lon]], traffic, "main")
}

pub(super) fn level(id: &str, lon: f64, seg: &str, class: &str) -> serde_json::Value {
    json!({
        "id": format!("ovc:{id}"), "group": format!("ovc:{id}"), "kind": "level",
        "lat": 0.5, "lon": lon, "country": "ZZ",
        "road": {"segment_id": "r", "other_segment_ids": [], "class": class,
                 "name": "Synthetic Highway 1"},
        "rail": {"segment_ids": [seg], "track_count": 1, "along_track": false,
                 "track": "line", "state": "in_use", "service": null, "usage": "main",
                 "gauge_mm": 1435, "electrification": "none", "voltage": null,
                 "maxspeed_kmh": 80, "operator": "SYN", "name": null, "ref": null},
        "activity": {"traffic": "freight", "basis": "tagged", "confidence": "low",
                     "evidence": [], "checked": null, "train_route": false}
    })
}

fn gz(lines: &[serde_json::Value]) -> Vec<u8> {
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    for l in lines {
        writeln!(e, "{l}").unwrap();
    }
    e.finish().unwrap()
}

pub(super) fn write_export(
    dir: &Path,
    version: &str,
    segments: &[serde_json::Value],
    crossings: &[serde_json::Value],
) {
    std::fs::create_dir_all(dir.join("segments")).unwrap();
    std::fs::create_dir_all(dir.join("crossings")).unwrap();
    let mut tiles = Vec::new();
    for (kind, recs) in [("segments", segments), ("crossings", crossings)] {
        let bytes = gz(recs);
        let path = format!("{kind}/N00_E000.jsonl.gz");
        std::fs::write(dir.join(&path), &bytes).unwrap();
        tiles.push(json!({
            "path": path, "tile": "N00_E000", "kind": kind, "records": recs.len(),
            "bytes": bytes.len(), "sha256": hex::encode(Sha256::digest(&bytes)),
            "bbox": [0.0, 0.0, 1.0, 1.0]
        }));
    }
    let manifest = json!({
        "schema": "ff-rail-export", "schema_version": version,
        "build_time": "2026-12-30T00:00:00Z", "licence": "ODbL-1.0",
        "credit": "© OpenStreetMap contributors, Overture Maps Foundation",
        "sources": [{"name": "synthetic", "version": "1"}], "tiles": tiles
    });
    std::fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
}

fn sample() -> (
    tempfile::TempDir,
    Vec<serde_json::Value>,
    Vec<serde_json::Value>,
) {
    let mut bridge = across("b", 0.52, "freight");
    bridge["bridges"] = json!([[0.4, 0.6]]);
    let mut tunnel = across("t", 0.53, "freight");
    tunnel["tunnels"] = json!([[0.4, 0.6]]);
    let mut open_bridge = across("ob", 0.55, "freight");
    open_bridge["bridges"] = json!([[0.45, 0.55]]);
    let segments = vec![
        across("x", 0.51, "freight"),
        bridge,
        tunnel,
        across("f", 0.54, "freight"),
        open_bridge,
        across("u", 0.56, "unknown"),
        across("h", 0.565, "heritage"),
        // Two tracks of one line beside the road, about 33 and 38 m north.
        track(
            "d1",
            vec![[0.5003, 0.57], [0.5003, 0.60]],
            "freight",
            "main",
        ),
        track(
            "d2",
            vec![[0.50034, 0.57], [0.50034, 0.60]],
            "freight",
            "main",
        ),
    ];
    let crossings = vec![
        level("x", 0.51, "x", "primary"),
        level("b", 0.52, "b", "primary"),
        level("t", 0.53, "t", "primary"),
        level("f", 0.54, "f", "footway"),
    ];
    let dir = tempfile::tempdir().unwrap();
    write_export(dir.path(), "1.0.0", &segments, &crossings);
    (dir, segments, crossings)
}

pub(super) fn road() -> Route {
    let pts: Vec<(f64, f64)> = (0..=100).map(|i| (0.5, 0.50 + i as f64 * 0.001)).collect();
    let line = LegLine::new(pts);
    let miles = line.length_m() / M_PER_MI;
    Route::new(&line, miles)
}

fn highway_one(_: f64) -> RoadAt {
    let mut r = RoadAt::default();
    r.add_name("Synthetic Highway 1");
    r
}

fn mile(lon: f64) -> f64 {
    (lon - 0.50) * 111_319.5 / M_PER_MI
}

#[test]
fn each_kind_of_record_is_read_the_way_the_design_says() {
    let (dir, _, _) = sample();
    let (export, report) = read_locomotive(dir.path()).unwrap();
    assert_eq!(report.segments, 9);
    assert_eq!(report.crossings, 3, "the footway crossing is left out");
    assert_eq!(report.left_out.get("road class footway"), Some(&1));
    assert_eq!(report.may_block, 0);
    assert_eq!(report.level_on_structure.len(), 2);
    let by_id = |id: &str| export.crossings.iter().find(|c| c.id == id).unwrap();
    assert_eq!(by_id("ovc:x").position, Position::AtGrade);
    assert!(!by_id("ovc:x").may_block);
    assert_eq!(by_id("ovc:b").position, Position::RailOver);
    assert_eq!(by_id("ovc:b").confidence, Confidence::Derived);
    assert_eq!(by_id("ovc:t").position, Position::RailUnder);
    let seg = |id: &str| &export.segments[export.segment_index[id]];
    assert_eq!(seg("ovs:u").traffic, Traffic::Uncertain);
    assert_eq!(seg("ovs:h").traffic, Traffic::Uncertain);
    assert_eq!(seg("ovs:x").traffic_kind, Confidence::Assumed, "a map tag");
    assert_eq!(seg("ovs:x").line[0], [0.49, 0.51], "kept as [lat, lon]");

    let index = Index::new(&export);
    let out = match_leg(&index, &road(), &highway_one);
    assert!(
        out.crossings.is_empty(),
        "no Locomotive record blocks: {:#?}",
        out.crossings
    );
    let row = out.rows.iter().find(|r| r.id == "ovc:x").unwrap();
    assert_eq!(row.verdict, "left off");
    let seps: Vec<(&str, bool, Confidence)> = out
        .separations
        .iter()
        .map(|s| (s.id.as_str(), s.rail_over, s.kind))
        .collect();
    assert_eq!(
        seps,
        vec![
            ("ovc:b", true, Confidence::Derived),
            ("ovc:t", false, Confidence::Derived),
            ("d:ovs:ob", true, Confidence::Derived),
        ],
        "{:#?}",
        out.rows
    );
    assert!(out.rows.iter().any(|r| r.reason.starts_with("conflict")));
    // No guess where nothing says how: the footway's track is listed.
    let unexplained: Vec<&str> = out.unexplained.iter().map(|u| u.segment.as_str()).collect();
    assert_eq!(unexplained, vec!["ovs:f"]);
    assert!((out.separations[0].at_mi - mile(0.52)).abs() < 0.02);
    // The two tracks are one stretch beside the road.
    assert_eq!(out.beside.len(), 1, "{:#?}", out.beside);
    let b = &out.beside[0];
    assert!(b.left);
    assert_eq!(b.line.tracks, 2);
    assert!(
        (b.from_mi - mile(0.57)).abs() < 0.1 && (b.to_mi - mile(0.60)).abs() < 0.1,
        "{b:#?} {} {}",
        mile(0.57),
        mile(0.60)
    );
    assert!((b.offset_ft * 0.3048 - 33.0).abs() < 3.0);
}

fn federal() -> Export {
    let mut f = Export::default();
    let text = [
        // The federal inventory names the road at the level crossing.
        json!({"t":"crossing","id":"fra:1","region":"US-ZZ","lat":0.50002,"lon":0.51,"segment":"n1",
               "at_m":0,"position":"at_grade","access":"public","purpose":"highway",
               "road":{"name":"SYNTHETIC HIGHWAY 1","ref":null,"class":null,"osm_way":null},
               "warning":["gates"],"horn":"sounded",
               "trains_per_day":{"day":4,"night":2,"kind":"read","source":"FRA"},
               "source":{"key":"fra","id":"1"},"verified":"2026-10-09","confidence":"read",
               "licence":"public-domain"}),
        // The federal line under the unknown track carries freight.
        json!({"t":"segment","id":"narn:2","region":"US-ZZ","line":[[0.49,0.56001],[0.51,0.56001]],
               "traffic":"freight","usage":"branch","tracks":1,"source":{"key":"narn","id":"2"},
               "verified":"2026-10-19","confidence":"read","licence":"public-domain"}),
    ]
    .iter()
    .map(|v| v.to_string())
    .collect::<Vec<_>>()
    .join("\n");
    read_region("US-ZZ", &text, &mut f);
    assert!(f.refused.is_empty(), "{:?}", f.refused);
    f
}

#[test]
fn a_federal_record_naming_the_road_blocks_and_the_federal_line_wins() {
    let (dir, _, _) = sample();
    let (mut export, mut report): (Export, Report) = read_locomotive(dir.path()).unwrap();
    add_federal(&mut export, &federal(), &mut report);
    assert_eq!(report.federal_linked, 1);
    assert_eq!(
        report.federal_replaced, 1,
        "the Locomotive record at the same place"
    );
    assert_eq!(report.traffic_disagrees.len(), 1);
    assert_eq!(report.traffic_disagrees[0].0, "ovs:u");
    let u = &export.segments[export.segment_index["ovs:u"]];
    assert_eq!(
        (u.traffic, u.traffic_kind),
        (Traffic::Freight, Confidence::Read)
    );

    let index = Index::new(&export);
    let out = match_leg(&index, &road(), &highway_one);
    let ids: Vec<&str> = out.crossings.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, vec!["fra:1"], "{:#?}", out.rows);
    assert_eq!(out.crossings[0].warning, "gates");
    // The line the federal layer named now carries trains; with no bridge
    // or tunnel and no record, nothing is guessed there: it is listed.
    assert!(out.unexplained.iter().any(|u| u.segment == "ovs:u"));
    assert!(!out.separations.iter().any(|s| s.id.ends_with("ovs:u")));
}

#[test]
fn another_major_version_and_a_changed_file_are_refused() {
    let (dir, segments, crossings) = sample();
    write_export(dir.path(), "2.0.0", &segments, &crossings);
    let err = read_locomotive(dir.path()).unwrap_err();
    assert!(err.contains("2.0.0"), "{err}");

    write_export(dir.path(), "1.1.0", &segments, &crossings);
    assert!(read_locomotive(dir.path()).is_ok(), "a minor version reads");
    std::fs::write(
        dir.path().join("segments/N00_E000.jsonl.gz"),
        gz(&segments[..2]),
    )
    .unwrap();
    let err = read_locomotive(dir.path()).unwrap_err();
    assert!(err.contains("SHA-256"), "{err}");
}

/// A crossing record of 1.1.0's other kinds, on the track `seg` at `lon`.
fn separated(
    id: &str,
    lon: f64,
    seg: &str,
    kind: &str,
    in_tunnel: Option<&str>,
) -> serde_json::Value {
    let mut c = level(id, lon, seg, "primary");
    c["id"] = json!(format!("ovx:{id}"));
    c["group"] = c["id"].clone();
    c["kind"] = json!(kind);
    if let Some(t) = in_tunnel {
        c["in_tunnel"] = json!(t);
    }
    c
}

/// 1.1.0: a record of each separation kind, a disused track, a line whose
/// traffic a cited document gives, and a crossing whose track is not in
/// the export.
fn sample_1_1() -> tempfile::TempDir {
    let mut disused = across("dis", 0.58, "freight");
    disused["rail"]["state"] = json!("disused");
    let mut evidence = across("ev", 0.59, "freight");
    evidence["activity"]["basis"] = json!("evidence");
    evidence["activity"]["confidence"] = json!("high");
    let segments = vec![
        across("ro", 0.51, "freight"),
        across("rd", 0.52, "freight"),
        across("tr", 0.53, "freight"),
        across("tw", 0.54, "freight"),
        across("su", 0.55, "freight"),
        across("lv", 0.56, "freight"),
        disused,
        evidence,
    ];
    let mut missing = level("gone", 0.595, "not-in-the-sample", "primary");
    missing["rail"]["segment_ids"] = json!(["not-in-the-sample"]);
    let crossings = vec![
        separated("ro", 0.51, "ro", "rail_over", None),
        separated("rd", 0.52, "rd", "road_over", None),
        separated("tr", 0.53, "tr", "tunnel", Some("rail")),
        separated("tw", 0.54, "tw", "tunnel", Some("road")),
        separated("su", 0.55, "su", "separated_unknown", None),
        // A level record and a rail_over record at one place.
        level("lv", 0.56, "lv", "primary"),
        separated("lvo", 0.56002, "lv", "rail_over", None),
        missing,
    ];
    let dir = tempfile::tempdir().unwrap();
    write_export(dir.path(), "1.1.0", &segments, &crossings);
    dir
}

#[test]
fn version_1_1_separation_kinds_are_read_and_never_block() {
    let dir = sample_1_1();
    let (export, report) = read_locomotive(dir.path()).unwrap();
    assert_eq!(
        report.left_out.get("its track is not in the export"),
        Some(&1),
        "a crossing whose segment is absent is skipped and counted"
    );
    assert_eq!(
        report.level_vs_separation,
        vec![("ovc:lv".to_string(), "ovx:lvo".to_string())]
    );
    let seg = |id: &str| &export.segments[export.segment_index[id]];
    assert_eq!(
        seg("ovs:dis").traffic,
        Traffic::OutOfUse,
        "rail.state disused"
    );
    // Evidence is assumed for now (director, 2026-12-30), its confidence
    // still kept.
    assert_eq!(seg("ovs:ev").traffic_kind, Confidence::Assumed);
    assert_eq!(seg("ovs:ev").traffic_confidence.as_deref(), Some("high"));
    assert_eq!(seg("ovs:ro").traffic_kind, Confidence::Assumed, "tagged");

    let index = Index::new(&export);
    let out = match_leg(&index, &road(), &highway_one);
    assert!(out.crossings.is_empty());
    let seps: Vec<(&str, bool, Confidence)> = out
        .separations
        .iter()
        .map(|s| (s.id.as_str(), s.rail_over, s.kind))
        .collect();
    assert_eq!(
        seps,
        vec![
            ("ovx:ro", true, Confidence::Read),
            ("ovx:rd", false, Confidence::Read),
            ("ovx:tr", false, Confidence::Read),
            ("ovx:tw", true, Confidence::Read),
            ("ovx:su", false, Confidence::Assumed),
            ("ovx:lvo", true, Confidence::Read),
        ],
        "{:#?}",
        out.rows
    );
    // No separation is derived where a record already says how.
    assert!(!out.separations.iter().any(|s| s.id.ends_with("ovs:ro")));
    // And none is guessed where nothing does.
    assert!(out.unexplained.iter().any(|u| u.segment == "ovs:ev"));
}

fn federal_at(lon: f64, id: &str) -> Export {
    let mut f = Export::default();
    let line = json!({"t":"crossing","id":id,"region":"US-ZZ","lat":0.5,"lon":lon,"segment":"n1",
        "at_m":0,"position":"at_grade","access":"public","purpose":"highway",
        "road":{"name":"SYNTHETIC HIGHWAY 1","ref":null,"class":null,"osm_way":null},
        "warning":["gates"],"horn":"sounded",
        "trains_per_day":{"day":4,"night":2,"kind":"read","source":"FRA"},
        "source":{"key":"fra","id":"1"},"verified":"2026-10-09","confidence":"read",
        "licence":"public-domain"});
    read_region("US-ZZ", &line.to_string(), &mut f);
    f
}

#[test]
fn a_federal_crossing_beside_a_read_separation_blocks_nothing_but_separated_unknown_proves_nothing()
{
    for (lon, id, blocks) in [
        (0.51, "fra:ro", false),
        (0.55, "fra:su", true),
        (0.58, "fra:dis", false),
    ] {
        let dir = sample_1_1();
        let (mut export, mut report) = read_locomotive(dir.path()).unwrap();
        add_federal(&mut export, &federal_at(lon, id), &mut report);
        let index = Index::new(&export);
        let out = match_leg(&index, &road(), &highway_one);
        let attached = out.crossings.iter().any(|c| c.id == id);
        assert_eq!(attached, blocks, "{id}: {:#?}", out.rows);
        if lon == 0.51 {
            let row = out.rows.iter().find(|r| r.id == id).unwrap();
            assert_eq!(row.verdict, "conflict", "{row:?}");
        }
        if lon == 0.58 {
            let row = out.rows.iter().find(|r| r.id == id).unwrap();
            assert_eq!(row.reason, "line is out_of_use", "{row:?}");
        }
    }
}

#[test]
fn where_the_federal_inventory_and_the_export_disagree_with_no_third_reading_it_is_assumed() {
    let dir = sample_1_1();
    let (mut export, mut report) = read_locomotive(dir.path()).unwrap();
    let mut fed = Export::default();
    // The export says road_over at 0.52; the inventory says the track is over.
    let line = federal_at(0.52, "fra:rr").crossings[0].clone();
    let mut over = line;
    over.position = Position::RailOver;
    fed.crossings.push(over);
    add_federal(&mut export, &fed, &mut report);
    let index = Index::new(&export);
    let out = match_leg(&index, &road(), &highway_one);
    let here: Vec<(&str, bool)> = out
        .separations
        .iter()
        .filter(|s| (s.at_mi - mile(0.52)).abs() < 0.05)
        .map(|s| (s.id.as_str(), s.rail_over))
        .collect();
    assert_eq!(here, vec![("fra:rr", true)]);
    let kept = out.separations.iter().find(|s| s.id == "fra:rr").unwrap();
    assert_eq!(kept.kind, Confidence::Assumed);
    let row = out.rows.iter().find(|r| r.id == "ovx:rd").unwrap();
    assert_eq!(row.verdict, "conflict", "{row:?}");
}

/// 1.2.0: `not_operating`, a traffic word no version has yet, `gauges_mm`,
/// and `suspect` level records, one alone and one beside a rail_over
/// record.
fn sample_1_2() -> tempfile::TempDir {
    let mut dual = across("sp", 0.54, "freight");
    dual["rail"]["gauges_mm"] = json!([1435, 1000]);
    let segments = vec![
        across("no", 0.51, "not_operating"),
        across("new", 0.52, "teleporting"),
        dual,
        across("sps", 0.56, "freight"),
    ];
    let mut alone = level("sp", 0.54, "sp", "trunk");
    alone["suspect"] = json!(true);
    let mut beside = level("sps", 0.56, "sps", "motorway");
    beside["suspect"] = json!(true);
    let crossings = vec![
        alone,
        beside,
        separated("spo", 0.56002, "sps", "rail_over", None),
    ];
    let dir = tempfile::tempdir().unwrap();
    write_export(dir.path(), "1.2.0", &segments, &crossings);
    dir
}

#[test]
fn version_1_2_new_traffic_words_carry_no_trains_and_suspect_level_records_never_block() {
    let dir = sample_1_2();
    let (export, report) = read_locomotive(dir.path()).unwrap();
    assert!(export.refused.is_empty(), "{:?}", export.refused);
    let seg = |id: &str| &export.segments[export.segment_index[id]];
    assert_eq!(seg("ovs:no").traffic, Traffic::OutOfUse, "not_operating");
    assert_eq!(
        seg("ovs:new").traffic,
        Traffic::OutOfUse,
        "a word this reader does not know"
    );
    assert_eq!(report.unread_traffic.get("teleporting"), Some(&1));
    assert!(!report.unread_traffic.contains_key("not_operating"));
    assert_eq!(seg("ovs:sp").gauge_mm, Some(1435.0), "gauges_mm is ignored");
    assert_eq!(report.suspect, 2);

    let out = match_leg(&Index::new(&export), &road(), &highway_one);
    assert!(out.crossings.is_empty());
    let row = out.rows.iter().find(|r| r.id == "ovc:sp").unwrap();
    assert_eq!(row.verdict, "conflict", "{row:?}");
    // A suspect level record does not stop the separation beside it.
    assert!(out
        .separations
        .iter()
        .any(|s| s.id == "ovx:spo" && s.rail_over));

    // A federal record at the same place blocks only when it names the
    // leg's road.
    for (road_name, blocks) in [("SYNTHETIC HIGHWAY 1", true), ("ECK ROAD", false)] {
        let (mut export, mut report) = read_locomotive(dir.path()).unwrap();
        let mut fed = federal_at(0.54, "fra:sp");
        fed.crossings[0].road.name = Some(road_name.to_string());
        add_federal(&mut export, &fed, &mut report);
        let out = match_leg(&Index::new(&export), &road(), &highway_one);
        // A row the text does not place is only kept for the map's test,
        // which `rail-layer` settles after its reading (`weak.rs`).
        assert_eq!(
            out.crossings
                .iter()
                .any(|c| c.id == "fra:sp" && c.weak.is_none()),
            blocks,
            "{road_name}: {:#?}",
            out.rows
        );
    }
}

/// Locomotive's 1.5 will move freight known only from an operator's
/// statement about its whole network to a new, not yet named status. Until
/// this reader names it, an unknown traffic word or track state runs no
/// trains and does not fail the read (director, 2026-12-30).
#[test]
fn an_unknown_status_word_runs_no_trains_and_does_not_fail_the_read() {
    let mut state = across("st", 0.53, "freight");
    state["rail"]["state"] = json!("unconfirmed_operator_wide");
    let mut basis = across("ba", 0.55, "freight");
    basis["activity"]["basis"] = json!("operator_statement");
    basis["activity"]["confidence"] = json!("unconfirmed");
    let segments = vec![across("tw", 0.51, "freight_unconfirmed"), state, basis];
    let dir = tempfile::tempdir().unwrap();
    write_export(dir.path(), "1.3.0", &segments, &[]);
    let (export, report) = read_locomotive(dir.path()).unwrap();
    let seg = |id: &str| &export.segments[export.segment_index[id]];
    assert_eq!(seg("ovs:tw").traffic, Traffic::OutOfUse);
    assert_eq!(report.unread_traffic.get("freight_unconfirmed"), Some(&1));
    assert_eq!(seg("ovs:st").traffic, Traffic::OutOfUse);
    // A basis or confidence word it does not know is no evidence: the
    // traffic word stands, its count kind stays assumed.
    assert_eq!(seg("ovs:ba").traffic, Traffic::Freight);
    assert_eq!(seg("ovs:ba").traffic_kind, Confidence::Assumed);
}

/// A Locomotive track runs trains only where the federal layer speaks for
/// it (director, 2026-12-30): a federal row counts it, or a federal line in
/// service runs with it. Otherwise no trains, whatever Locomotive's
/// traffic word says, and the reason is named.
#[test]
fn a_locomotive_track_runs_no_trains_on_its_own_word() {
    let segments = vec![
        across("alone", 0.52, "freight"),
        across("counted", 0.56, "freight"),
        across("withfed", 0.58, "freight"),
    ];
    let dir = tempfile::tempdir().unwrap();
    write_export(dir.path(), "1.3.0", &segments, &[]);
    let (mut export, mut report) = read_locomotive(dir.path()).unwrap();
    let mut fed = federal_at(0.56, "fra:c");
    let line = json!({"t":"segment","id":"narn:1","region":"US-ZZ",
        "line":[[0.49,0.58],[0.51,0.58]],"traffic":"freight","usage":"main","tracks":1,
        "source":{"key":"narn","id":"1"},"verified":"2026-10-09","confidence":"read",
        "licence":"public-domain"});
    read_region("US-ZZ", &line.to_string(), &mut fed);
    add_federal(&mut export, &fed, &mut report);
    let seg = |id: &str| &export.segments[export.segment_index[id]];
    assert_eq!(
        seg("ovs:alone").heritage.as_deref(),
        Some(super::federal_link::LOCOMOTIVE_ALONE)
    );
    assert_eq!(seg("ovs:counted").heritage, None);
    assert_eq!(seg("ovs:withfed").heritage, None);
    assert_eq!(report.locomotive_alone, 1);
}
