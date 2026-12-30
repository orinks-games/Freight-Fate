//! The Locomotive reader against a hand-made `ff-rail-export` 1.0.0: one
//! record of each kind the reader must handle, around the same synthetic
//! road as `tests.rs` (latitude 0.5, longitude 0.50 to 0.60, named
//! "Synthetic Highway 1").

use std::io::Write;
use std::path::Path;

use serde_json::json;
use sha2::{Digest, Sha256};

use super::export::{read_region, Confidence, Export, Position, Traffic};
use super::locomotive::{add_federal, read_locomotive, Report};
use super::matching::{match_leg, Index};
use super::roads::RoadAt;
use crate::world::layers::Route;
use crate::world::osm::geo::{LegLine, M_PER_MI};

fn track(id: &str, line: Vec<[f64; 2]>, traffic: &str, usage: &str) -> serde_json::Value {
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
fn across(id: &str, lon: f64, traffic: &str) -> serde_json::Value {
    track(id, vec![[0.49, lon], [0.51, lon]], traffic, "main")
}

fn level(id: &str, lon: f64, seg: &str, class: &str) -> serde_json::Value {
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

fn write_export(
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

fn road() -> Route {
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
            ("a:ovs:f", false, Confidence::Assumed),
            ("d:ovs:ob", true, Confidence::Derived),
        ],
        "{:#?}",
        out.rows
    );
    assert!(out.rows.iter().any(|r| r.reason.starts_with("conflict")));
    assert!(out.unexplained.is_empty());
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
    // The line the federal layer named now has a derived separation.
    assert!(out.separations.iter().any(|s| s.id == "a:ovs:u"));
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
