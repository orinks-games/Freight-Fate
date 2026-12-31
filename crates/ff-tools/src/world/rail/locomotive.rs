//! The second reader: Locomotive's `ff-rail-export` 1.0.0
//! (`orinks-games/freight-fate-rail`, `docs/ff-rail-export.md`), turned
//! into the same [`Export`] the first reader makes, so `rail-layer` matches
//! it to the legs by the same rule.
//!
//! The export is built from OpenStreetMap through Overture Maps (ODbL). It
//! differs from `rail-road-export/1` in four ways, and each is handled here
//! the way `docs/train-activity-design.md` ("Reading Locomotive's export")
//! says:
//!
//! - A crossing's road has a name and a class but no route number and no
//!   OpenStreetMap way. And "level" is not proof: Locomotive found 10 of 711
//!   "level" records in Philadelphia at a bridge, a tunnel or a difference
//!   in level. So no Locomotive crossing blocks a road by itself
//!   ([`Crossing::may_block`] is false); a second source must say at grade.
//!   It still marks the place as level, so no separation is derived there.
//!   `road.ref` and `road.osm_way_ids` are read when a later version gives
//!   them. In the United States the federal inventory's crossings are
//!   linked onto Locomotive's track ([`add_federal`]), and only a federal
//!   "At Grade" record that names the leg's road blocks it.
//! - A "level" record inside a `bridges` or `tunnels` part of its own track
//!   becomes a separation, derived, and the table lists it as a conflict.
//! - Traffic from map tags is assumed. Where the federal rail layer has the
//!   same line, its traffic wins, and the disagreement is listed.
//! - There are no over and under records. `rail-layer` derives them: where
//!   the leg's line crosses a segment's line with no level crossing there,
//!   the two are separated ([`Export::derive_separations`]). The segment's
//!   `bridges` and `tunnels` parts say which is on top.
//! - `unknown`, `heritage` and `out_of_use` lines carry no trains here.
//! - Each track is its own segment. `rail-layer` joins parallel tracks into
//!   one stretch beside the road.
//!
//! Unknown fields are ignored: a minor version may add them.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::Path;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::export::{
    Access, Confidence, Crossing, CrossingIds, Export, MapSide, Position, RecordSource, Refused,
    Road, Segment, SpeedPair, Structure, Traffic, Usage,
};
use super::geom::{dist, nearest_on, Plane};
use super::loco_v13;
use crate::util::Result;
use crate::world::layers::Grid;

/// The schema name this reader knows, and the major version.
pub const SCHEMA: &str = "ff-rail-export";
pub const MAJOR: &str = "1";
/// The credit the export's licence asks for.
pub const CREDIT: &str = "© OpenStreetMap contributors, Overture Maps Foundation";
/// Road classes no truck drives: their crossings are left out.
const NOT_FOR_TRUCKS: &[&str] = &[
    "footway",
    "path",
    "cycleway",
    "bridleway",
    "steps",
    "pedestrian",
    "track",
];
/// A federal crossing record this close to a Locomotive crossing is the
/// same crossing, and replaces it.
pub(super) const SAME_CROSSING_M: f64 = 30.0;
/// The export's own group distance: crossings of one road within 20 m.
const SAME_GROUP_M: f64 = 20.0;
/// How far a federal record may lie from Locomotive's track and still be
/// linked to it: the same tolerance as the matching rule.
pub(super) const LINK_M: f64 = 60.0;
/// A federal line within this of a Locomotive track, heading the same way,
/// is the same line. Track centres of one corridor lie 4 to 5 m apart and
/// the federal lines are drawn to within about 10 m.
pub(super) const SAME_LINE_M: f64 = 20.0;
pub(super) const SAME_LINE_DEG: f64 = 20.0;
/// A "level" record this close inside a bridge or tunnel part counts as on
/// it: the export simplifies track to about 3 m.
const ON_STRUCTURE_M: f64 = 5.0;

#[derive(Debug, Clone, Deserialize)]
struct Manifest {
    schema: String,
    schema_version: String,
    #[serde(default)]
    build_time: String,
    #[serde(default)]
    licence: String,
    #[serde(default)]
    credit: String,
    #[serde(default)]
    sources: Vec<ManifestSource>,
    tiles: Vec<Tile>,
}

#[derive(Debug, Clone, Deserialize)]
struct ManifestSource {
    name: String,
    #[serde(default)]
    version: String,
}

#[derive(Debug, Clone, Deserialize)]
struct Tile {
    path: String,
    tile: String,
    kind: String,
    sha256: String,
}

#[derive(Debug, Clone, Deserialize)]
struct Track {
    track: String,
    #[serde(default)]
    service: Option<String>,
    #[serde(default)]
    usage: Option<String>,
    #[serde(default)]
    gauge_mm: Option<f64>,
    #[serde(default)]
    electrification: Option<String>,
    #[serde(default)]
    maxspeed_kmh: Option<f64>,
    #[serde(default)]
    operator: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    segment_ids: Vec<String>,
    #[serde(default)]
    track_count: Option<u32>,
    #[serde(default)]
    along_track: bool,
    /// 1.1: `in_use`, `disused`, `abandoned`, `razed`, `construction`,
    /// `proposed`. Anything but `in_use` carries no trains.
    #[serde(default)]
    state: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct Activity {
    traffic: String,
    #[serde(default)]
    basis: String,
    /// `high` or `medium` with evidence, `low` when tagged.
    #[serde(default)]
    confidence: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct LocoSegment {
    id: String,
    segment_id: String,
    #[serde(default)]
    country: Option<String>,
    geometry: Vec<[f64; 2]>,
    #[serde(default)]
    bridges: Vec<[f64; 2]>,
    #[serde(default)]
    tunnels: Vec<[f64; 2]>,
    rail: Track,
    activity: Activity,
}

#[derive(Debug, Clone, Deserialize)]
struct LocoRoad {
    #[serde(default)]
    class: String,
    #[serde(default)]
    name: Option<String>,
    /// 1.3.0: the route numbers in the ways' `ref` tags, a list.
    #[serde(default, rename = "ref", deserialize_with = "loco_v13::str_or_list")]
    reference: Vec<String>,
    /// 1.3.0: the route relations over the road.
    #[serde(default, deserialize_with = "loco_v13::null_list")]
    routes: Vec<loco_v13::RouteRel>,
    /// 1.3.0: the OpenStreetMap ways of `segment_id` at the crossing.
    #[serde(default, deserialize_with = "loco_v13::null_list")]
    osm_way_ids: Vec<i64>,
    /// 1.3.0: the ways of the other roads at the point.
    #[serde(default, deserialize_with = "loco_v13::null_list")]
    other_osm_way_ids: Vec<i64>,
}

#[derive(Debug, Clone, Deserialize)]
struct LocoCrossing {
    id: String,
    kind: String,
    /// 1.1, with `kind` `tunnel`: `rail`, `road` or `both`.
    #[serde(default)]
    in_tunnel: Option<String>,
    lat: f64,
    lon: f64,
    road: LocoRoad,
    rail: Track,
    /// 1.2.0: a level record on a motorway or trunk that may be a mapping
    /// mistake.
    #[serde(default)]
    suspect: bool,
    #[serde(default)]
    group: Option<String>,
    /// 1.3.0, level crossings: the OpenStreetMap node, its warning-device
    /// tags and its crossing numbers.
    #[serde(default)]
    osm_node_id: Option<i64>,
    #[serde(default)]
    warning_tags: Option<BTreeMap<String, serde_json::Value>>,
    #[serde(default)]
    number_tags: Option<BTreeMap<String, serde_json::Value>>,
}

/// What the reader did, for the report.
#[derive(Debug, Clone, Default)]
pub struct Report {
    pub segments: usize,
    pub crossings: usize,
    /// Segments by their traffic word as the export gives it.
    pub traffic: HashMap<String, usize>,
    /// Segments whose traffic word this reader does not know, by word:
    /// read as no trains.
    pub unread_traffic: HashMap<String, usize>,
    /// Level records the export marks `suspect` (1.2.0): listed as
    /// conflicts.
    pub suspect: usize,
    /// Crossings left out, by reason.
    pub left_out: HashMap<String, usize>,
    /// Crossings that may block a road (the road carries a route number or
    /// an OpenStreetMap way).
    pub may_block: usize,
    /// Crossing records by `kind`.
    pub kinds: HashMap<String, usize>,
    /// "level" records within 20 m of a separation record (or in its
    /// group): `(level id, separation id)`. Neither blocks.
    pub level_vs_separation: Vec<(String, String)>,
    /// "level" records found on a bridge or in a tunnel of their own track,
    /// made separations: `(id, rail_over)`.
    pub level_on_structure: Vec<(String, bool, f64, f64)>,
    /// Those of them with a federal record within 60 m, by its position.
    pub level_on_structure_federal: HashMap<String, usize>,
    /// Segments the federal rail layer has too.
    pub federal_lines: usize,
    /// Where its traffic disagrees: `(segment, ours, federal, federal id,
    /// which won)`.
    pub traffic_disagrees: Vec<(String, String, String, String, &'static str)>,
    pub federal_linked: usize,
    /// Federal records outside the squares the map export holds whole,
    /// kept on their own lines.
    pub federal_outside_segments: usize,
    pub federal_outside_crossings: usize,
    pub federal_unlinked: usize,
    pub federal_replaced: usize,
    /// `unknown` lines given trains because a federal record on them counts
    /// trains.
    pub raised_by_federal: usize,
    /// Tracks no federal row counts and no federal line in service runs
    /// with: no trains, on Locomotive's word alone.
    pub locomotive_alone: usize,
    /// 1.3.0: level crossings with a DOT number, with a warning the tags
    /// settle, and with an OpenStreetMap node.
    pub dot_numbers: usize,
    pub warning_tagged: usize,
    pub osm_nodes: usize,
    /// Federal rows linked to a map level crossing, by DOT number and by
    /// place.
    pub linked_by_number: usize,
    pub linked_by_place: usize,
    /// `(federal id, map id, federal warning, map warning)` where both are
    /// known and differ: the federal one is kept.
    pub warning_disagrees: Vec<(String, String, String, String)>,
    pub credit: String,
    pub source: String,
}

/// Whether `dir` holds an `ff-rail-export` manifest.
pub fn is_locomotive(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("manifest.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("schema").and_then(|s| s.as_str()).map(String::from))
        .is_some_and(|s| s == SCHEMA)
}

fn read_tile(dir: &Path, tile: &Tile) -> Result<String> {
    if tile.path.contains("..") || tile.path.starts_with('/') || tile.path.contains('\\') {
        return Err(format!(
            "tile {}: path {:?} leaves the export",
            tile.tile, tile.path
        ));
    }
    let path = dir.join(&tile.path);
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let sha = hex::encode(Sha256::digest(&bytes));
    if !sha.eq_ignore_ascii_case(&tile.sha256) {
        return Err(format!(
            "tile {}: {} has SHA-256 {sha}, the manifest says {}",
            tile.tile, tile.path, tile.sha256
        ));
    }
    let mut text = String::new();
    flate2::read::GzDecoder::new(bytes.as_slice())
        .read_to_string(&mut text)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(text)
}

/// The traffic words this reader knows (1.2.0).
pub const KNOWN_TRAFFIC: &[&str] = &[
    "freight",
    "shared",
    "passenger",
    "heritage",
    "not_operating",
    "out_of_use",
    "unknown",
];

fn traffic_of(activity: &str, track: &str, state: Option<&str>) -> Traffic {
    if track == "out_of_use" || state.is_some_and(|s| s != "in_use") {
        return Traffic::OutOfUse;
    }
    match activity {
        "freight" => Traffic::Freight,
        "shared" => Traffic::Shared,
        "passenger" => Traffic::PassengerOnly,
        // 1.2.0: a cited document says no trains run.
        "out_of_use" | "not_operating" => Traffic::OutOfUse,
        // `unknown` must never be shown as active, and heritage lines run
        // too seldom to stop a truck.
        "unknown" | "heritage" => Traffic::Uncertain,
        // A word a later minor version adds: no trains, and the federal
        // layer cannot raise it (it is kept as out of use), so a new word
        // can neither fail the read nor run trains by accident. Counted in
        // `Report::unread_traffic`.
        _ => Traffic::OutOfUse,
    }
}

fn usage_of(r: &Track) -> Usage {
    if r.track == "service" {
        return match r.service.as_deref() {
            Some("spur") | None => Usage::Industrial,
            _ => Usage::Yard,
        };
    }
    match r.usage.as_deref() {
        Some("main") => Usage::Main,
        Some("industrial") => Usage::Industrial,
        // `branch`, `other` and no usage at all: the light running line.
        _ => Usage::Branch,
    }
}

/// Whether a point lies on a bridge (`Some(true)`) or in a tunnel
/// (`Some(false)`) of a segment's line.
fn on_structure(seg: &Segment, lat: f64, lon: f64) -> Option<bool> {
    if seg.structures.is_empty() {
        return None;
    }
    let pts: Vec<(f64, f64)> = seg.line.iter().map(|p| (p[0], p[1])).collect();
    let plane = Plane::around(&pts);
    let xy: Vec<(f64, f64)> = pts.iter().map(|p| plane.xy(p.0, p.1)).collect();
    let (_, i, t, _) = nearest_on(&xy, plane.xy(lat, lon));
    let along: f64 = xy[..=i].windows(2).map(|w| dist(w[0], w[1])).sum::<f64>()
        + if i + 1 < xy.len() {
            t * dist(xy[i], xy[i + 1])
        } else {
            0.0
        };
    seg.structures
        .iter()
        .find(|st| along >= st.from_m - ON_STRUCTURE_M && along <= st.to_m + ON_STRUCTURE_M)
        .map(|st| st.kind == "bridge")
}

fn length_m(line: &[[f64; 2]]) -> f64 {
    let pts: Vec<(f64, f64)> = line.iter().map(|p| (p[0], p[1])).collect();
    let plane = Plane::around(&pts);
    let xy: Vec<(f64, f64)> = pts.iter().map(|p| plane.xy(p.0, p.1)).collect();
    xy.windows(2).map(|w| dist(w[0], w[1])).sum()
}

/// Read an `ff-rail-export` folder into the trucking map's form.
pub fn read_locomotive(dir: &Path) -> Result<(Export, Report)> {
    let path = dir.join("manifest.json");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let manifest: Manifest = serde_json::from_str(&text)
        .map_err(|e| format!("{}: not an ff-rail-export manifest: {e}", path.display()))?;
    if manifest.schema != SCHEMA {
        return Err(format!(
            "{}: schema {:?} is not {SCHEMA}",
            path.display(),
            manifest.schema
        ));
    }
    if manifest.schema_version.split('.').next() != Some(MAJOR) {
        return Err(format!(
            "{}: {SCHEMA} version {} is not one this reader knows ({MAJOR}.x)",
            path.display(),
            manifest.schema_version
        ));
    }
    let release = manifest
        .sources
        .iter()
        .map(|s| format!("{} {}", s.name, s.version))
        .collect::<Vec<_>>()
        .join("; ");
    let verified = manifest
        .build_time
        .get(..10)
        .unwrap_or_default()
        .to_string();
    let licence = if manifest.licence.is_empty() {
        "ODbL-1.0".to_string()
    } else {
        manifest.licence.clone()
    };
    let source = |id: &str| RecordSource {
        key: SCHEMA.to_string(),
        id: id.to_string(),
        release: manifest.schema_version.clone(),
    };
    let mut out = Export::default();
    let mut report = Report {
        credit: if manifest.credit.is_empty() {
            CREDIT.to_string()
        } else {
            manifest.credit.clone()
        },
        source: format!("{SCHEMA} {}: {release}", manifest.schema_version),
        ..Report::default()
    };
    // Overture segment id to the records it was divided into.
    let mut by_overture: HashMap<String, Vec<usize>> = HashMap::new();
    let refuse = |out: &mut Export, tile: &str, n: usize, id: String, reason: String| {
        out.refused.push(Refused {
            region: tile.to_string(),
            line: n + 1,
            id,
            reason,
        })
    };
    for tile in manifest.tiles.iter().filter(|t| t.kind == "segments") {
        let text = read_tile(dir, tile)?;
        for (n, line) in text
            .lines()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty())
        {
            let s: LocoSegment = match serde_json::from_str(line) {
                Ok(s) => s,
                Err(e) => {
                    refuse(&mut out, &tile.tile, n, String::new(), format!("{e}"));
                    continue;
                }
            };
            if s.geometry.len() < 2 || out.segment_index.contains_key(&s.id) {
                refuse(&mut out, &tile.tile, n, s.id, "short or repeated".into());
                continue;
            }
            *report
                .traffic
                .entry(s.activity.traffic.clone())
                .or_default() += 1;
            if !KNOWN_TRAFFIC.contains(&s.activity.traffic.as_str()) {
                *report
                    .unread_traffic
                    .entry(s.activity.traffic.clone())
                    .or_default() += 1;
            }
            // The trucking map keeps lines as [lat, lon].
            let line: Vec<[f64; 2]> = s.geometry.iter().map(|p| [p[1], p[0]]).collect();
            let len = length_m(&line);
            let parts = |list: &[[f64; 2]], kind: &str| -> Vec<Structure> {
                list.iter()
                    .map(|p| Structure {
                        kind: kind.to_string(),
                        from_m: p[0] * len,
                        to_m: p[1] * len,
                    })
                    .collect()
            };
            let mut structures = parts(&s.bridges, "bridge");
            structures.extend(parts(&s.tunnels, "tunnel"));
            let seg = Segment {
                id: s.id.clone(),
                region: tile.tile.clone(),
                country: s.country.clone().unwrap_or_default(),
                line,
                traffic: traffic_of(&s.activity.traffic, &s.rail.track, s.rail.state.as_deref()),
                usage: usage_of(&s.rail),
                tracks: 1,
                operator: s.rail.operator.clone(),
                name: s.rail.name.clone(),
                passenger: Vec::new(),
                electrification: s.rail.electrification.clone(),
                gauge_mm: s.rail.gauge_mm,
                max_speed_kmh: s.rail.maxspeed_kmh.map(|v| SpeedPair {
                    freight: Some(v),
                    passenger: None,
                }),
                trains_per_day: None,
                traffic_conflict: None,
                structures,
                source: source(&s.segment_id),
                verified: verified.clone(),
                confidence: Confidence::Read,
                licence: licence.clone(),
                // A mapper's tag is assumed. Evidence is assumed too for now
                // (director, 2026-12-30): Locomotive's own recheck found
                // operator-wide evidence marking unused track as verified.
                traffic_kind: Confidence::Assumed,
                traffic_confidence: (s.activity.basis == "evidence")
                    .then(|| s.activity.confidence.clone())
                    .flatten(),
                freight_stated: false,
                heritage: (s.activity.traffic == "heritage")
                    .then(|| "locomotive_traffic_heritage".to_string()),
            };
            by_overture
                .entry(s.segment_id)
                .or_default()
                .push(out.segments.len());
            out.segment_index.insert(seg.id.clone(), out.segments.len());
            out.segments.push(seg);
        }
        if !out.regions.contains(&tile.tile) {
            out.regions.push(tile.tile.clone());
        }
    }
    report.segments = out.segments.len();
    out.covered = manifest
        .tiles
        .iter()
        .filter(|t| t.kind == "crossings")
        .filter_map(|t| super::export::tile_corner(&t.tile))
        .collect();
    let mut read: Vec<(String, Vec<LocoCrossing>)> = Vec::new();
    for tile in manifest.tiles.iter().filter(|t| t.kind == "crossings") {
        let text = read_tile(dir, tile)?;
        let mut list = Vec::new();
        for (n, line) in text
            .lines()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty())
        {
            match serde_json::from_str::<LocoCrossing>(line) {
                Ok(c) => list.push(c),
                Err(e) => refuse(&mut out, &tile.tile, n, String::new(), format!("{e}")),
            }
        }
        read.push((tile.tile.clone(), list));
    }
    // Warning tags are read over the whole group.
    let group_tags = loco_v13::merge_group_tags(read.iter().flat_map(|(_, l)| l).map(|c| {
        (
            c.group.clone().unwrap_or_else(|| c.id.clone()),
            loco_v13::tag_map(&c.warning_tags),
        )
    }));
    for (tile_name, list) in read {
        struct Named {
            tile: String,
        }
        let tile = Named { tile: tile_name };
        for c in list {
            *report.kinds.entry(c.kind.clone()).or_default() += 1;
            // What the record itself says about which is on top.
            let said: Option<(Position, Confidence, Option<String>)> = match c.kind.as_str() {
                "level" => None,
                "rail_over" => Some((Position::RailOver, Confidence::Read, None)),
                "road_over" => Some((Position::RailUnder, Confidence::Read, None)),
                "tunnel" => Some(match c.in_tunnel.as_deref() {
                    // The track in a tunnel runs under the road; a road in
                    // a tunnel (an underpass) runs under the track.
                    Some("rail") => (Position::RailUnder, Confidence::Read, None),
                    Some("road") => (Position::RailOver, Confidence::Read, None),
                    _ => (
                        Position::RailUnder,
                        Confidence::Assumed,
                        Some("both in tunnels: which is on top assumed".to_string()),
                    ),
                }),
                // Not proof that road and track are apart (the export's own
                // words): a separation with which-on-top assumed, which
                // never blocks and never overrules a level record.
                "separated_unknown" => Some((
                    Position::RailUnder,
                    Confidence::Assumed,
                    Some("separated_unknown: which is on top assumed".to_string()),
                )),
                _ => {
                    *report
                        .left_out
                        .entry(format!("kind {}", c.kind))
                        .or_default() += 1;
                    continue;
                }
            };
            let skip = if NOT_FOR_TRUCKS.contains(&c.road.class.as_str()) {
                Some(format!("road class {}", c.road.class))
            } else if said.is_none() && c.rail.along_track {
                Some("road runs along the track".to_string())
            } else {
                None
            };
            if let Some(why) = skip {
                *report.left_out.entry(why).or_default() += 1;
                continue;
            }
            // The record of the crossing's own track nearest the point.
            let here = |i: &usize| {
                let s = &out.segments[*i];
                let pts: Vec<(f64, f64)> = s.line.iter().map(|p| (p[0], p[1])).collect();
                let plane = Plane::around(&pts);
                let xy: Vec<(f64, f64)> = pts.iter().map(|p| plane.xy(p.0, p.1)).collect();
                nearest_on(&xy, plane.xy(c.lat, c.lon)).0
            };
            let best = c
                .rail
                .segment_ids
                .iter()
                .filter_map(|id| by_overture.get(id))
                .flatten()
                .map(|i| (here(i), *i))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let Some((_, si)) = best else {
                *report
                    .left_out
                    .entry("its track is not in the export".into())
                    .or_default() += 1;
                continue;
            };
            // A route number or way would name the road, but a second
            // source must still say at grade.
            let group = c.group.clone().unwrap_or_else(|| c.id.clone());
            let warning = group_tags.get(&group).and_then(loco_v13::warning_level);
            let dot = loco_v13::dot_of(&loco_v13::tag_map(&c.number_tags));
            report.dot_numbers += usize::from(dot.is_some());
            report.warning_tagged += usize::from(warning.is_some());
            report.osm_nodes += usize::from(c.osm_node_id.is_some());
            let road_ref = loco_v13::ref_text(&c.road.reference, &c.road.routes);
            let mut osm_ways = c.road.osm_way_ids.clone();
            osm_ways.extend(c.road.other_osm_way_ids.iter().copied());
            let names_road = road_ref.is_some() || !osm_ways.is_empty();
            report.may_block += usize::from(names_road);
            let structure = if said.is_none() {
                on_structure(&out.segments[si], c.lat, c.lon)
            } else {
                None
            };
            let (position, confidence, note) = match (said, structure) {
                (Some(said), _) => said,
                (None, Some(over)) => {
                    report
                        .level_on_structure
                        .push((c.id.clone(), over, c.lat, c.lon));
                    (
                        if over {
                            Position::RailOver
                        } else {
                            Position::RailUnder
                        },
                        Confidence::Derived,
                        Some(format!(
                            "conflict: the export says level, and its track is {} here",
                            if over { "on a bridge" } else { "in a tunnel" }
                        )),
                    )
                }
                (None, None) if c.suspect => {
                    report.suspect += 1;
                    (
                        Position::AtGrade,
                        Confidence::Read,
                        Some(
                            "conflict: the export marks this level crossing suspect (a \
                             motorway or trunk); nothing blocks here unless a federal record \
                             names the leg's road"
                                .to_string(),
                        ),
                    )
                }
                (None, None) => (Position::AtGrade, Confidence::Read, None),
            };
            if let Some(t) = c.rail.track_count.filter(|&t| t > 1) {
                let s = &mut out.segments[si];
                s.tracks = s.tracks.max(t);
            }
            out.crossings.push(Crossing {
                id: c.id.clone(),
                region: tile.tile.clone(),
                lat: c.lat,
                lon: c.lon,
                segment: out.segments[si].id.clone(),
                at_m: 0.0,
                position,
                access: Access::Public,
                purpose: None,
                road: Road {
                    name: c.road.name.clone(),
                    reference: road_ref,
                    class: Some(c.road.class.clone()),
                    osm_way: c.road.osm_way_ids.first().copied(),
                    osm_ways,
                },
                warning: Vec::new(),
                horn: None,
                trains_per_day: None,
                max_speed_kmh: c.rail.maxspeed_kmh,
                main_tracks: None,
                ids: CrossingIds {
                    fra: dot.clone(),
                    tc: None,
                    osm_node: c.osm_node_id,
                },
                source: source(&c.id),
                verified: verified.clone(),
                confidence,
                licence: licence.clone(),
                may_block: false,
                freight_service: false,
                note,
                map: None,
            });
            // Its own map facts, for linking a federal row to it.
            let me = out.crossings.len() - 1;
            let road = out.crossings[me].road.clone();
            let segment = out.crossings[me].segment.clone();
            out.crossings[me].map = Some(MapSide {
                id: c.id.clone(),
                segment,
                road,
                warning,
                osm_node: c.osm_node_id,
                at: (c.lat, c.lon),
                by_number: false,
            });
        }
    }
    report.crossings = out.crossings.len();
    // A level record and a separation record at one place: the export
    // contradicts itself, so neither blocks (no Locomotive record does) and
    // the place is listed. `separated_unknown` proves nothing either way.
    let seps: Vec<&Crossing> = out
        .crossings
        .iter()
        .filter(|c| c.position != Position::AtGrade && c.confidence == Confidence::Read)
        .collect();
    let mut grid = Grid::new(0.001);
    for (i, c) in seps.iter().enumerate() {
        grid.insert_point(c.lat, c.lon, i as u32);
    }
    for c in out
        .crossings
        .iter()
        .filter(|c| c.position == Position::AtGrade)
    {
        let plane = Plane::around(&[(c.lat, c.lon)]);
        let here = plane.xy(c.lat, c.lon);
        let hit = grid
            .along(&[(c.lat, c.lon), (c.lat, c.lon)], 1)
            .into_iter()
            .map(|i| seps[i as usize])
            .find(|s| dist(here, plane.xy(s.lat, s.lon)) <= SAME_GROUP_M);
        if let Some(s) = hit {
            report
                .level_vs_separation
                .push((c.id.clone(), s.id.clone()));
        }
    }
    out.crossings.sort_by(|a, b| a.id.cmp(&b.id));
    out.derive_separations = true;
    Ok((out, report))
}
