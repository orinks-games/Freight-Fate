//! A second source for whether trains still run on a track: OpenStreetMap's
//! `railway` tag where a record's track was looked at.
//!
//! The federal layers can be out of date: NTAD calls the Nebraska, Kansas
//! and Colorado Railway's Wallace subdivision part of the network (`NET`
//! `M`), and the FRA inventory counts a train a day at its crossings, while
//! OpenStreetMap tags the track `railway=disused`. The rule (director,
//! 2026-12-30): a line that any source calls disused, abandoned or out of use
//! carries no trains, and its crossings never block. The record stays in the
//! layer, its line marked `out_of_use` with the reading named in
//! `conflict=`, and the load screen drops it, so the rule can be re-judged.
//!
//! Readings are kept in `data/rail_export/osm-railway.json.gz`, keyed by the
//! place asked about, so a run with no network reads the same answer. They
//! come from the OpenStreetMap API (`/api/0.6/map.json`, about 70 m square
//! around the place), ODbL.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::geom::{dist, nearest_on, Plane};
use super::matching::{CrossingOut, LegRail, LineOut};
pub use super::osm_cut::Ask;
use crate::util::{self, Result};

/// `railway` values of track that trains run on.
const RUNNING: &[&str] = &["rail", "light_rail", "narrow_gauge"];
/// `railway` values of track no train runs on.
const STOPPED: &[&str] = &[
    "disused",
    "abandoned",
    "razed",
    "dismantled",
    "construction",
    "proposed",
    "preserved",
];
/// A way this close to the place asked about is its track. The federal
/// lines are drawn to within about 10 m.
const SAME_TRACK_M: f64 = 25.0;
/// Half the side of the square asked for, in degrees of latitude.
const HALF_DEG: f64 = 0.000_35;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    pub way: i64,
    pub railway: String,
    /// Metres from the place asked about.
    pub m: f64,
    /// The way's tag that makes it a heritage or tourist line,
    /// `usage_tourism` or `railway_preserved`: no simulated trains run on it
    /// (director's rule, 2026-12-30).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heritage: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Readings {
    pub source: String,
    pub licence: String,
    /// The day the newest reading was taken.
    pub read: String,
    /// What each track reading looked at: 1, the `railway` tag; 2, also
    /// `usage=tourism` and `railway:preserved=yes`. A fetch re-reads every
    /// place read at a lower level.
    #[serde(default)]
    pub tags: u32,
    /// `"<lat>,<lon>"` to the track's reading, or `null` where no railway
    /// way lies within 25 m.
    pub points: BTreeMap<String, Option<Reading>>,
    /// `"<lat>,<lon>"` of a Transport Canada crossing to the metres from it
    /// to the nearest `railway=level_crossing` node, or `null` where none
    /// lies within [`LEVEL_CROSSING_M`].
    #[serde(default)]
    pub level_crossings: BTreeMap<String, Option<f64>>,
    /// `"<lat>,<lon>"` of a record by the other carriageway of a divided
    /// road to every `railway=level_crossing` node within
    /// [`CARRIAGEWAY_RECORD_M`] of it, `[lat, lon]`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub level_nodes: BTreeMap<String, Vec<[f64; 2]>>,
    /// The same places to the railway ways through those level crossing
    /// nodes, each as `[lat, lon]` points: the map's track, which a leg's
    /// line must cross for a node to place a crossing.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub level_tracks: BTreeMap<String, Vec<Vec<[f64; 2]>>>,
    /// `"<lat>,<lon>"` of a national inventory row to the `[ref, name]` of
    /// every road way through a `railway=level_crossing` node within
    /// [`LEVEL_CROSSING_M`] of it: which roads the map says cross the track
    /// there (director, 2026-12-30, the motorway rule). Read from a planet
    /// cut's `crossroads.osm.pbf` only.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub level_node_roads: BTreeMap<String, Vec<[String; 2]>>,
    /// The same rows to each of those level crossing nodes, its place and
    /// the `[ref, name]` of the road ways through it: the map's own word on
    /// which road crosses there (director, 2026-12-30, the road rule's map
    /// test). Read from a planet cut only.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub level_node_ways: BTreeMap<String, Vec<NodeWays>>,
    /// Each leg to the roads its archived line follows at the level
    /// crossings it passes, where they add a ref or name its own ways do
    /// not give (`follow.rs`; director, 2026-12-30). DERIVED from the
    /// leg's line and a planet cut's `roads-near.osm.pbf`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub leg_follows: BTreeMap<String, super::follow::Follows>,
}

/// One level crossing node and the road ways through it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NodeWays {
    pub at: [f64; 2],
    pub roads: Vec<[String; 2]>,
    /// Each road way's points within 300 m of the node, in the order of
    /// `roads`; empty where the cut holds no road points. Never kept: no
    /// rule reads it, only the follow distance a run with the cut and
    /// `RAIL_NODE_TRACE` prints for the batch reports.
    #[serde(skip)]
    pub road_lines: Vec<Vec<[f64; 2]>>,
    /// The railway ways through the node, within [`NODE_TRACK_REACH_M`] of
    /// it: the map's own track, which the leg's line must cross.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracks: Vec<Vec<[f64; 2]>>,
    /// What each track's own tags say, in the order of `tracks`: empty, or
    /// the screen (`osm_railway_disused`, `osm_usage_tourism`, ...).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub track_screens: Vec<String>,
}

/// How far either side of a node its road ways are read (not kept).
pub const NODE_WAY_REACH_M: f64 = 300.0;
/// How far either side of a node its tracks are kept. The leg's line meets
/// the track at about its distance from the node over the sine of the
/// angle; with the leg's line within 30 m of the node, 150 m covers every
/// angle above 12 degrees. Measured: the stored legs are the same at 150 m
/// as at 300 m.
pub const NODE_TRACK_REACH_M: f64 = 150.0;

/// The director's reach (2026-12-30): a record blocks the other
/// carriageway only through a level crossing node this close to it.
pub const CARRIAGEWAY_RECORD_M: f64 = 150.0;
/// A level crossing node this close to a carriageway's line is on that
/// carriageway. CALIBRATED on the four divided-highway records the rule
/// reaches in NE, KS and SK (tc:1322, tc:17694, tc:47561, tc:12603): nodes
/// on the leg's own carriageway lie 2.0, 6.4, 15.4 and 21.0 m from the
/// leg's line (the archived line is simplified), nodes on the other
/// carriageway 46.8, 61.3 and 81.9 m. 30 m falls in that gap.
pub const ON_CARRIAGEWAY_M: f64 = 30.0;
/// And this close to where the carriageway crosses the record's track, so
/// it is that track's crossing: the crossing tolerance, since the federal
/// line is drawn 30 to 46 m off the real track at those three places.
pub const SAME_TRACK_CROSSING_M: f64 = 60.0;

/// A Canadian crossing blocks only where OpenStreetMap has a level crossing
/// this close to the inventory's row (director's rule, 2026-12-30).
pub const LEVEL_CROSSING_M: f64 = 60.0;
/// Half the side of the box asked for around a crossing: a little more
/// than [`LEVEL_CROSSING_M`].
const LEVEL_HALF_DEG: f64 = 0.000_6;

pub fn default_path() -> PathBuf {
    util::repo_root()
        .join("data")
        .join("rail_export")
        .join("osm-railway.json.gz")
}

pub fn key(p: (f64, f64)) -> String {
    format!("{:.5},{:.5}", p.0, p.1)
}

/// The readings, gunzipped when the name ends in `.gz` (the kept file is
/// gzipped since batch 2: the shapes through each level crossing made it
/// 5 MB as text).
pub fn load(path: &Path) -> Readings {
    super::way_tags::read_kept(path)
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save(path: &Path, r: &Readings) -> Result<()> {
    let text = if path.extension().is_some_and(|e| e == "gz") {
        serde_json::to_string(r)
    } else {
        serde_json::to_string_pretty(r)
    }
    .map_err(|e| e.to_string())?;
    super::way_tags::write_kept(path, &(text + "\n"))
}

/// A heritage reading as OpenStreetMap writes the tag.
pub fn heritage_tag(h: &str) -> &'static str {
    match h {
        "usage_tourism" => "usage=tourism",
        "railway_preserved" => "railway:preserved=yes",
        _ => "a heritage tag",
    }
}

/// The tags a track reading looks at now (see [`Readings::tags`]).
pub const TAGS_READ: u32 = 2;

/// Ask OpenStreetMap about every place not yet read, or read before the
/// readings looked at [`TAGS_READ`]. Returns how many were asked.
pub fn fetch(ask: &Ask, places: &[(f64, f64)], into: &mut Readings, today: &str) -> Result<usize> {
    let mut asked = 0;
    let again = into.tags < TAGS_READ;
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for &p in places {
        let k = key(p);
        if !seen.insert(k.clone()) || (!again && into.points.contains_key(&k)) {
            continue;
        }
        let dlon = HALF_DEG / p.0.to_radians().cos().max(0.05);
        let v = ask.answer(p.0 - HALF_DEG, p.1 - dlon, p.0 + HALF_DEG, p.1 + dlon)?;
        into.points.insert(k, read_place(&v, p));
        asked += 1;
        if asked % 50 == 0 {
            println!("  {asked} places asked");
        }
        ask.pause();
    }
    if asked > 0 {
        into.read = today.to_string();
    }
    into.tags = TAGS_READ;
    into.source = format!(
        "{}, the railway tag of the nearest track \
                   way within 25 m of each place, and whether that way is tagged usage=tourism \
                   or railway:preserved=yes; a running track within 25 m wins over a stopped \
                   one",
        ask.name()
    );
    into.licence = "ODbL-1.0, © OpenStreetMap contributors".into();
    Ok(asked)
}

/// Ask OpenStreetMap for the level crossings near every Transport Canada
/// crossing not yet read. Returns how many were asked.
pub fn fetch_level_crossings(
    ask: &Ask,
    places: &[(f64, f64)],
    into: &mut Readings,
    today: &str,
) -> Result<usize> {
    let mut asked = 0;
    for &p in places {
        let k = key(p);
        if into.level_crossings.contains_key(&k) {
            continue;
        }
        let dlon = LEVEL_HALF_DEG / p.0.to_radians().cos().max(0.05);
        let v = ask.answer(
            p.0 - LEVEL_HALF_DEG,
            p.1 - dlon,
            p.0 + LEVEL_HALF_DEG,
            p.1 + dlon,
        )?;
        into.level_crossings
            .insert(k.clone(), read_level_crossing(&v, p));
        into.points.entry(k).or_insert_with(|| read_place(&v, p));
        asked += 1;
        ask.pause();
    }
    if asked > 0 {
        into.read = today.to_string();
    }
    Ok(asked)
}

/// Ask OpenStreetMap for the level crossing nodes within
/// [`CARRIAGEWAY_RECORD_M`] of each place not yet read.
pub fn fetch_level_nodes(
    ask: &Ask,
    places: &[(f64, f64)],
    into: &mut Readings,
    today: &str,
) -> Result<usize> {
    let half = CARRIAGEWAY_RECORD_M / 111_000.0 * 1.1;
    let mut asked = 0;
    for &p in places {
        let k = key(p);
        if into.level_nodes.contains_key(&k) && into.level_tracks.contains_key(&k) {
            continue;
        }
        let dlon = half / p.0.to_radians().cos().max(0.05);
        let v = ask.answer(p.0 - half, p.1 - dlon, p.0 + half, p.1 + dlon)?;
        into.level_tracks.insert(k.clone(), read_level_tracks(&v));
        into.level_nodes.insert(k, read_level_nodes(&v, p));
        asked += 1;
        ask.pause();
    }
    if asked > 0 {
        into.read = today.to_string();
    }
    Ok(asked)
}

/// The railway ways through the answer's level crossing nodes, as the
/// points the answer holds.
fn read_level_tracks(v: &serde_json::Value) -> Vec<Vec<[f64; 2]>> {
    let elements = v
        .get("elements")
        .and_then(|e| e.as_array())
        .cloned()
        .unwrap_or_default();
    let mut nodes: BTreeMap<i64, [f64; 2]> = BTreeMap::new();
    let mut level: BTreeSet<i64> = BTreeSet::new();
    for e in elements.iter().filter(|e| e["type"] == "node") {
        if let (Some(id), Some(lat), Some(lon)) =
            (e["id"].as_i64(), e["lat"].as_f64(), e["lon"].as_f64())
        {
            nodes.insert(id, [lat, lon]);
            if e["tags"]["railway"] == "level_crossing" {
                level.insert(id);
            }
        }
    }
    let mut out: Vec<Vec<[f64; 2]>> = elements
        .iter()
        .filter(|e| e["type"] == "way" && e["tags"]["railway"].is_string())
        .filter_map(|w| {
            let refs: Vec<i64> = w["nodes"]
                .as_array()?
                .iter()
                .filter_map(|n| n.as_i64())
                .collect();
            refs.iter().any(|r| level.contains(r)).then(|| {
                refs.iter()
                    .filter_map(|r| nodes.get(r).copied())
                    .collect::<Vec<_>>()
            })
        })
        .filter(|l| l.len() >= 2)
        .collect();
    out.sort_by(|a, b| {
        a[0][0]
            .total_cmp(&b[0][0])
            .then(a[0][1].total_cmp(&b[0][1]))
    });
    out
}

fn read_level_nodes(v: &serde_json::Value, p: (f64, f64)) -> Vec<[f64; 2]> {
    let plane = Plane::around(&[p]);
    let here = plane.xy(p.0, p.1);
    let mut out: Vec<[f64; 2]> = v
        .get("elements")
        .and_then(|e| e.as_array())
        .into_iter()
        .flatten()
        .filter(|e| e["type"] == "node" && e["tags"]["railway"] == "level_crossing")
        .filter_map(|e| Some([e["lat"].as_f64()?, e["lon"].as_f64()?]))
        .filter(|q| dist(plane.xy(q[0], q[1]), here) <= CARRIAGEWAY_RECORD_M)
        .collect();
    out.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    out
}

/// A level crossing node this close to a record that names the leg's road
/// is the record's crossing, wherever the federal track is drawn
/// (director and reviewer, 2026-12-30: at tc:12603 the node is 3 m from
/// the record and NARN's line meets the road 72 m away).
pub const NODE_AT_RECORD_M: f64 = 60.0;

/// How far the measured distance from a level crossing node to where the
/// leg's line crosses the map's track may differ from what the line's
/// offset and the crossing angle explain, `on / sin(angle)` (director and
/// reviewer, 2026-12-30: the bound follows the angle, not a flat reach).
/// CALIBRATED on every node the rules weighed in the six first regions:
/// the two accepted (fra:586688W, tc:12603) fit within 2 m; the nearest
/// rejected (fra:912964W) misses by 107 m. Thin evidence: re-measure with
/// each batch (`RAIL_NODE_TRACE=1`).
pub const NODE_FIT_TOL_M: f64 = 15.0;

/// Measured distance minus what the offset and angle explain: 0 where the
/// map's track runs straight through the node to the leg's line.
pub fn node_fit_m(on_m: f64, to_hit_m: f64, angle_deg: f64) -> f64 {
    let s = angle_deg.to_radians().sin().abs().max(0.02);
    to_hit_m - on_m / s
}

/// Print every node a rule weighed, accepted or not, when
/// `RAIL_NODE_TRACE` is set: how the tolerance was chosen.
pub fn trace_node(rule: &str, id: &str, on: f64, to_hit: f64, angle: f64) {
    if std::env::var_os("RAIL_NODE_TRACE").is_some() {
        println!(
            "NODETRACE\t{rule}\t{id}\t{on:.1}\t{to_hit:.1}\t{angle:.1}\t{:.1}",
            node_fit_m(on, to_hit, angle)
        );
    }
}

/// The record's own crossing, read from OpenStreetMap: a level crossing
/// node within [`ON_CARRIAGEWAY_M`] of the leg's line and
/// [`NODE_AT_RECORD_M`] of the record, with the federal track's meeting
/// point within [`CARRIAGEWAY_RECORD_M`] of it. Returns `(leg mile nearest
/// the node, metres from the line, metres from the record)`.
/// Where a map node places a federal row, and the three numbers the
/// reviewer judges it by.
struct NodePlace {
    /// The leg's mile at the crossing of the map's track.
    mile: f64,
    /// Metres from the node to the leg's line.
    on: f64,
    /// Metres from the node to the record.
    from_rec: f64,
    /// Metres from the node to where the leg's line crosses the track.
    to_hit: f64,
    /// Degrees between the leg's line and the track there.
    angle: f64,
}

fn node_at_record(
    nodes: &[[f64; 2]],
    tracks: &[Vec<[f64; 2]>],
    c: &CrossingOut,
) -> Option<NodePlace> {
    let plane = Plane::around(&c.near_road);
    let line: Vec<(f64, f64)> = c.near_road.iter().map(|q| plane.xy(q.0, q.1)).collect();
    if line.len() < 2 {
        return None;
    }
    let at = plane.xy(c.cross_at.0, c.cross_at.1);
    let rec = plane.xy(c.line.probe.0, c.line.probe.1);
    let mi = &c.near_road_mi;
    // Where the leg's own line crosses the map's track (director,
    // 2026-12-30: nearness is never enough).
    let mut crossings: Vec<((f64, f64), f64, f64)> = Vec::new();
    for track in tracks {
        let t: Vec<(f64, f64)> = track.iter().map(|q| plane.xy(q[0], q[1])).collect();
        for j in 1..t.len() {
            for i in 1..line.len() {
                if let Some((u, _)) =
                    super::geom::seg_intersect(line[i - 1], line[i], t[j - 1], t[j])
                {
                    let xy = (
                        line[i - 1].0 + u * (line[i].0 - line[i - 1].0),
                        line[i - 1].1 + u * (line[i].1 - line[i - 1].1),
                    );
                    let angle = super::geom::crossing_angle(
                        super::geom::heading(line[i - 1], line[i]),
                        super::geom::heading(t[j - 1], t[j]),
                    );
                    crossings.push((xy, mi[i - 1] + u * (mi[i] - mi[i - 1]), angle));
                }
            }
        }
    }
    nodes
        .iter()
        .filter_map(|q| {
            let xy = plane.xy(q[0], q[1]);
            let (on, _, _, _) = nearest_on(&line, xy);
            let from_rec = dist(xy, rec);
            let ok = on <= ON_CARRIAGEWAY_M
                && from_rec <= NODE_AT_RECORD_M
                && dist(xy, at) <= CARRIAGEWAY_RECORD_M;
            if !ok {
                return None;
            }
            let (to_hit, _, angle) = crossings
                .iter()
                .map(|(p, m, a)| (dist(*p, xy), *m, *a))
                .min_by(|a, b| {
                    node_fit_m(on, a.0, a.2)
                        .abs()
                        .total_cmp(&node_fit_m(on, b.0, b.2).abs())
                })?;
            trace_node("osm", &c.id, on, to_hit, angle);
            if node_fit_m(on, to_hit, angle).abs() > NODE_FIT_TOL_M {
                return None;
            }
            // The stop is the node's own place on the leg's line, not the
            // intersection: at tc:12603 that is nearer the real crossing.
            let (_, i, t, _) = nearest_on(&line, xy);
            let mile = mi[i] + t * (mi.get(i + 1).copied().unwrap_or(mi[i]) - mi[i]);
            Some(NodePlace {
                mile,
                on,
                from_rec,
                to_hit,
                angle,
            })
        })
        .min_by(|a, b| a.from_rec.total_cmp(&b.from_rec))
}

/// The level crossing node on this carriageway, at its crossing of the
/// record's track: `(metres from the carriageway, metres from that
/// crossing)` of the nearest such node.
fn node_on_carriageway(nodes: &[[f64; 2]], c: &CrossingOut) -> Option<(f64, f64)> {
    let plane = Plane::around(&c.near_road);
    let line: Vec<(f64, f64)> = c.near_road.iter().map(|q| plane.xy(q.0, q.1)).collect();
    let at = plane.xy(c.cross_at.0, c.cross_at.1);
    nodes
        .iter()
        .map(|q| {
            let xy = plane.xy(q[0], q[1]);
            (nearest_on(&line, xy).0, dist(xy, at))
        })
        .filter(|(on, near)| *on <= ON_CARRIAGEWAY_M && *near <= SAME_TRACK_CROSSING_M)
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Metres to the nearest `railway=level_crossing` node within
/// [`LEVEL_CROSSING_M`].
fn read_level_crossing(v: &serde_json::Value, p: (f64, f64)) -> Option<f64> {
    let plane = Plane::around(&[p]);
    let here = plane.xy(p.0, p.1);
    v.get("elements")?
        .as_array()?
        .iter()
        .filter(|e| e["type"] == "node" && e["tags"]["railway"] == "level_crossing")
        .filter_map(|e| Some(dist(plane.xy(e["lat"].as_f64()?, e["lon"].as_f64()?), here)))
        .filter(|m| *m <= LEVEL_CROSSING_M)
        .min_by(f64::total_cmp)
        .map(|m| (m * 10.0).round() / 10.0)
}

/// The Transport Canada crossings a leg would block at.
/// A national inventory's row at grade blocks only where OpenStreetMap has
/// a level crossing within [`LEVEL_CROSSING_M`] of it: Transport Canada's
/// rows since 2026-12-30, the FRA's since brief 04 (director, 2026-12-30).
pub fn needs_level_node(id: &str) -> bool {
    id.starts_with("tc:") || id.starts_with("fra:")
}

pub fn tc_places(r: &LegRail) -> Vec<(f64, f64)> {
    r.crossings
        .iter()
        .filter(|c| needs_level_node(&c.id))
        .map(|c| c.line.probe)
        .collect()
}

/// Where a record by the other carriageway would block this one: the
/// record, around which the level crossing nodes are read.
pub fn carriageway_places(r: &LegRail) -> Vec<(f64, f64)> {
    r.crossings
        .iter()
        .filter(|c| c.other_carriageway)
        .map(|c| c.line.probe)
        .collect()
}

/// Keep a record by the other carriageway of a divided road only where it
/// blocks that carriageway (a kept crossing on another leg) and
/// OpenStreetMap has a level crossing node on this one, at its crossing of
/// the record's track, within [`CARRIAGEWAY_RECORD_M`] of the record
/// (director's rule, 2026-12-30). Two sources still: the record and the
/// map.
pub fn confirm_other_carriageways(results: &mut BTreeMap<String, LegRail>, readings: &Readings) {
    let blocking: BTreeSet<String> = results
        .values()
        .flat_map(|r| r.crossings.iter())
        .filter(|c| !c.other_carriageway)
        .map(|c| c.id.clone())
        .collect();
    for r in results.values_mut() {
        let mut notes: Vec<(String, String)> = Vec::new();
        r.crossings.retain_mut(|c| {
            if !c.other_carriageway {
                return true;
            }
            let nodes = readings.level_nodes.get(&key(c.line.probe));
            let reading = nodes.map(|n| node_on_carriageway(n, c));
            // The other carriageway's rule first: where it holds, the
            // crossing stays where this carriageway meets the track.
            // Only where the map shows the road divided here (director,
            // 2026-12-30): two one-way ways of one road.
            let carriageway = !c.drawn_off
                && c.divided
                && blocking.contains(&c.id)
                && matches!(reading, Some(Some(_)));
            if !carriageway {
                // The track drawn off, not the road: the map's node at the
                // record places the crossing.
                let tracks = readings
                    .level_tracks
                    .get(&key(c.line.probe))
                    .map_or(&[][..], |t| &t[..]);
                if let Some(p) = nodes.and_then(|n| node_at_record(n, tracks, c)) {
                    c.at_mi = (p.mile * 100.0).round() / 100.0;
                    let derived = format!(
                        "position derived from the OpenStreetMap level crossing {:.0} m from \
                         the record and {:.0} m from the leg's line: the leg's line crosses the \
                         map's track {:.0} m from the node, at {:.0} degrees, since the federal \
                         track is drawn off here",
                        p.from_rec, p.on, p.to_hit, p.angle
                    );
                    c.matched = format!("{}; {derived}", c.matched);
                    notes.push((c.id.clone(), format!("{derived}|{:.2}", c.at_mi)));
                    return true;
                }
            }
            let why = if c.drawn_off {
                format!(
                    "the federal track is drawn off, and the leg's line does not cross the map's \
                     track through a level crossing within {NODE_AT_RECORD_M:.0} m of the record"
                )
            } else if !blocking.contains(&c.id) {
                "by the other carriageway, and it blocks neither".to_string()
            } else if !c.divided {
                "by the other carriageway, but the map shows no divided road here, and the leg's \
                 line does not cross the map's track by the record"
                    .to_string()
            } else {
                match reading {
                    None => "OpenStreetMap not read here yet (pass --fetch-osm-railway)".into(),
                    Some(Some((on, near))) => {
                        c.matched = format!(
                            "{}; it blocks the other carriageway, and OpenStreetMap has a level \
                             crossing on this one, {on:.0} m from its line and {near:.0} m from \
                             where it meets the record's track (read)",
                            c.matched
                        );
                        return true;
                    }
                    Some(None) => format!(
                        "by the other carriageway; OpenStreetMap has no level crossing on this \
                         one within {CARRIAGEWAY_RECORD_M:.0} m of the record"
                    ),
                }
            };
            notes.push((c.id.clone(), why));
            false
        });
        for (id, why) in notes {
            if let Some((note, mi)) = why.rsplit_once('|') {
                if let Some(row) = r.rows.iter_mut().find(|row| row.id == id) {
                    // The record is placed by the map's node, not as the
                    // other carriageway's.
                    let matched = row.reason.split("; by the other carriageway").next();
                    row.reason = format!("{}; {note}", matched.unwrap_or_default());
                    row.at_mi = mi.parse().unwrap_or(row.at_mi);
                }
                continue;
            }
            if let Some(row) = r
                .rows
                .iter_mut()
                .find(|row| row.id == id && row.verdict == "crossing")
            {
                row.verdict = "left off";
                row.reason = why;
            }
        }
    }
}

/// Take off every Transport Canada crossing that OpenStreetMap does not
/// show as a level crossing within [`LEVEL_CROSSING_M`]. Returns `(record
/// id, reason)` for each.
pub fn screen_level_crossings(r: &mut LegRail, readings: &Readings) -> Vec<(String, String)> {
    let mut out = Vec::new();
    r.crossings.retain(|c| {
        if !needs_level_node(&c.id) {
            return true;
        }
        // A federal row on track that blocks no road anyway (no trains, or
        // a reading that stops them in `apply`) stays as it is, a kept
        // conflict: the rule decides blocking, and it cannot block.
        if c.id.starts_with("fra:") && !would_carry(&c.line, readings) {
            return true;
        }
        match readings.level_crossings.get(&key(c.line.probe)) {
            Some(Some(_)) => true,
            Some(None) => {
                out.push((
                    c.id.clone(),
                    format!("OpenStreetMap has no level crossing within {LEVEL_CROSSING_M:.0} m"),
                ));
                false
            }
            None => {
                out.push((
                    c.id.clone(),
                    "OpenStreetMap not read here yet (pass --fetch-osm-railway)".into(),
                ));
                false
            }
        }
    });
    out
}

/// The track at a place, from one map answer.
fn read_place(v: &serde_json::Value, p: (f64, f64)) -> Option<Reading> {
    let elements = v.get("elements")?.as_array()?;
    let mut nodes: BTreeMap<i64, (f64, f64)> = BTreeMap::new();
    for e in elements.iter().filter(|e| e["type"] == "node") {
        if let (Some(id), Some(lat), Some(lon)) =
            (e["id"].as_i64(), e["lat"].as_f64(), e["lon"].as_f64())
        {
            nodes.insert(id, (lat, lon));
        }
    }
    let plane = Plane::around(&[p]);
    let here = plane.xy(p.0, p.1);
    let mut best: Option<(bool, Reading)> = None;
    for w in elements.iter().filter(|e| e["type"] == "way") {
        let Some(tag) = w["tags"]["railway"].as_str() else {
            continue;
        };
        let running = RUNNING.contains(&tag);
        if !running && !STOPPED.contains(&tag) {
            continue;
        }
        let xy: Vec<(f64, f64)> = w["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|n| n.as_i64().and_then(|n| nodes.get(&n)))
            .map(|q| plane.xy(q.0, q.1))
            .collect();
        if xy.is_empty() {
            continue;
        }
        let m = if xy.len() == 1 {
            dist(xy[0], here)
        } else {
            nearest_on(&xy, here).0
        };
        if m > SAME_TRACK_M {
            continue;
        }
        let heritage = if w["tags"]["usage"] == "tourism" {
            Some("usage_tourism".to_string())
        } else if w["tags"]["railway:preserved"] == "yes" {
            Some("railway_preserved".to_string())
        } else {
            None
        };
        let reading = Reading {
            way: w["id"].as_i64().unwrap_or_default(),
            railway: tag.to_string(),
            m: (m * 10.0).round() / 10.0,
            heritage,
        };
        // A running track within reach wins: a disused spur beside a main
        // line says nothing about the main line.
        let better = match &best {
            None => true,
            Some((r, b)) => (running && !r) || (running == *r && reading.m < b.m),
        };
        if better {
            best = Some((running, reading));
        }
    }
    best.map(|(_, r)| r)
}

/// Every place a leg's records were looked at.
pub fn places(r: &LegRail) -> Vec<(f64, f64)> {
    lines(r)
        .filter(|l| carries(l) && !on_map_track(l))
        .map(|l| l.probe)
        .filter(|p| *p != (0.0, 0.0))
        .collect()
}

/// A line on Locomotive's own track (`ovs:`): the export already carries
/// the map's word on whether it runs, so it needs no reading of ours.
fn on_map_track(l: &LineOut) -> bool {
    l.segment.starts_with("ovs:")
}

/// What Locomotive's export (1.3.0) already says in place of our own
/// OpenStreetMap reads: the level crossing nodes it names (each record
/// stands within 1 m of its node), around each Transport Canada crossing
/// and each record by the other carriageway, and how many track readings
/// its own track spares.
#[derive(Debug, Default)]
pub struct FromExport {
    pub level_crossings: BTreeMap<String, Option<f64>>,
    pub level_nodes: BTreeMap<String, Vec<[f64; 2]>>,
    pub track_places: usize,
}

pub fn from_export(
    results: &BTreeMap<String, LegRail>,
    export: &super::export::Export,
) -> FromExport {
    let mut nodes: Vec<(f64, f64)> = export
        .crossings
        .iter()
        .filter(|c| c.position == super::export::Position::AtGrade)
        .filter_map(|c| {
            let m = c.map.as_ref()?;
            m.osm_node.map(|_| m.at)
        })
        .collect();
    nodes.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    nodes.dedup();
    let mut out = FromExport::default();
    if nodes.is_empty() {
        return out;
    }
    let near = |p: (f64, f64), reach: f64| -> Vec<(f64, [f64; 2])> {
        let plane = Plane::around(&[p]);
        let here = plane.xy(p.0, p.1);
        let dlat = reach / 111_000.0 * 1.2;
        nodes
            .iter()
            .filter(|q| (q.0 - p.0).abs() <= dlat && (q.1 - p.1).abs() <= dlat * 2.5)
            .map(|q| (dist(plane.xy(q.0, q.1), here), [q.0, q.1]))
            .filter(|(d, _)| *d <= reach)
            .collect()
    };
    for r in results.values() {
        out.track_places += lines(r)
            .filter(|l| carries(l) && on_map_track(l) && l.probe != (0.0, 0.0))
            .count();
        for p in tc_places(r) {
            let best = near(p, LEVEL_CROSSING_M)
                .into_iter()
                .map(|(d, _)| (d * 10.0).round() / 10.0)
                .min_by(f64::total_cmp);
            if best.is_some() {
                out.level_crossings.insert(key(p), best);
            }
        }
        for p in carriageway_places(r) {
            let list: Vec<[f64; 2]> = near(p, CARRIAGEWAY_RECORD_M)
                .into_iter()
                .map(|(_, q)| q)
                .collect();
            if !list.is_empty() {
                out.level_nodes.insert(key(p), list);
            }
        }
    }
    out
}

fn lines(r: &LegRail) -> impl Iterator<Item = &LineOut> {
    r.crossings
        .iter()
        .map(|c| &c.line)
        .chain(r.separations.iter().map(|s| &s.line))
        .chain(r.beside.iter().map(|b| &b.line))
}

/// Whether a line's crossing blocks: it carries trains, and counts some.
pub fn carries_trains(l: &LineOut) -> bool {
    carries(l) && l.day + l.night > 0.0
}

fn carries(l: &LineOut) -> bool {
    matches!(l.traffic, "freight" | "shared" | "passenger_only")
}

/// Whether a line still carries trains once [`apply`] has read its track.
fn would_carry(l: &LineOut, readings: &Readings) -> bool {
    carries(l)
        && match readings.points.get(&key(l.probe)) {
            Some(Some(r)) => r.heritage.is_none() && RUNNING.contains(&r.railway.as_str()),
            _ => true,
        }
}

/// Mark every line a reading calls stopped. Returns `(record id, reason)`
/// for each.
pub fn apply(r: &mut LegRail, readings: &Readings) -> Vec<(String, String)> {
    let mut changed = Vec::new();
    let mut mark = |id: &str, line: &mut LineOut| {
        if !carries(line) {
            return;
        }
        let Some(Some(reading)) = readings.points.get(&key(line.probe)) else {
            return;
        };
        if let Some(h) = &reading.heritage {
            line.traffic = "out_of_use";
            line.conflict = Some(format!("osm_way_{}_{h}", reading.way));
            changed.push((
                id.to_string(),
                format!(
                    "OpenStreetMap tags the track {} (way {}): a heritage or tourist line, so \
                     no simulated trains run",
                    heritage_tag(h),
                    reading.way
                ),
            ));
            return;
        }
        if RUNNING.contains(&reading.railway.as_str()) {
            return;
        }
        line.traffic = "out_of_use";
        line.conflict = Some(format!(
            "osm_way_{}_railway_{}",
            reading.way, reading.railway
        ));
        changed.push((
            id.to_string(),
            format!(
                "OpenStreetMap calls the track {} (way {}), so no trains run",
                reading.railway, reading.way
            ),
        ));
    };
    for c in &mut r.crossings {
        mark(&c.id, &mut c.line);
    }
    for s in &mut r.separations {
        mark(&s.id, &mut s.line);
    }
    for b in &mut r.beside {
        let id = b.line.segment.clone();
        mark(&id, &mut b.line);
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn answer() -> serde_json::Value {
        json!({"elements": [
            {"type": "node", "id": 1, "lat": 0.4999, "lon": 0.5},
            {"type": "node", "id": 2, "lat": 0.5001, "lon": 0.5},
            {"type": "node", "id": 3, "lat": 0.4999, "lon": 0.50015},
            {"type": "node", "id": 4, "lat": 0.5001, "lon": 0.50015},
            {"type": "way", "id": 10, "nodes": [1, 2], "tags": {"railway": "disused"}},
            {"type": "way", "id": 11, "nodes": [3, 4], "tags": {"railway": "rail"}},
            {"type": "way", "id": 12, "nodes": [1, 3], "tags": {"railway": "platform"}}
        ]})
    }

    #[test]
    fn the_nearest_level_crossing_node_within_60_m_is_read() {
        let v = json!({"elements": [
            {"type": "node", "id": 1, "lat": 0.5003, "lon": 0.5, "tags": {"railway": "level_crossing"}},
            {"type": "node", "id": 2, "lat": 0.5001, "lon": 0.5, "tags": {"railway": "crossing"}},
            {"type": "node", "id": 3, "lat": 0.5007, "lon": 0.5, "tags": {"railway": "level_crossing"}}
        ]});
        let m = read_level_crossing(&v, (0.5, 0.5)).unwrap();
        assert!((m - 33.4).abs() < 0.5, "{m}");
        assert!(read_level_crossing(&v, (0.4990, 0.5)).is_none());
    }

    #[test]
    fn a_track_tagged_for_tourism_is_a_heritage_line_and_runs_no_trains() {
        let mut v = answer();
        v["elements"][5]["tags"]["usage"] = json!("tourism");
        let r = read_place(&v, (0.5, 0.50015)).unwrap();
        assert_eq!((r.way, r.heritage.as_deref()), (11, Some("usage_tourism")));
        let mut readings = Readings::default();
        readings.points.insert(key((0.5, 0.50015)), Some(r));
        let mut line = LineOut {
            segment: "narn:1".into(),
            traffic: "freight",
            traffic_kind: super::super::export::Confidence::Read,
            traffic_confidence: None,
            tracks: 1,
            day: 2.0,
            night: 0.0,
            trains_kind: super::super::export::Confidence::Read,
            passenger: None,
            passenger_kind: super::super::export::Confidence::Read,
            split_kind: None,
            traffic_conflict: None,
            speed_mph: 20.0,
            speed_kind: super::super::export::Confidence::Read,
            operator: String::new(),
            probe: (0.5, 0.50015),
            conflict: None,
            track: String::new(),
        };
        let mut leg = LegRail::default();
        leg.beside.push(super::super::matching::BesideOut {
            from_mi: 0.0,
            to_mi: 1.0,
            left: true,
            offset_ft: 100.0,
            line: line.clone(),
            side_crossings: Vec::new(),
        });
        let changed = apply(&mut leg, &readings);
        assert_eq!(changed.len(), 1);
        line = leg.beside[0].line.clone();
        assert_eq!(line.traffic, "out_of_use");
        assert_eq!(line.conflict.as_deref(), Some("osm_way_11_usage_tourism"));
    }

    #[test]
    fn a_running_track_within_reach_wins_over_a_nearer_disused_one() {
        let r = read_place(&answer(), (0.5, 0.5)).unwrap();
        assert_eq!((r.way, r.railway.as_str()), (11, "rail"));
        let mut v = answer();
        v["elements"].as_array_mut().unwrap().remove(5);
        let r = read_place(&v, (0.5, 0.5)).unwrap();
        assert_eq!((r.way, r.railway.as_str()), (10, "disused"));
        assert!(read_place(&v, (0.51, 0.5)).is_none(), "nothing within 25 m");
    }
}
