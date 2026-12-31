//! The rail export reader: schema `rail-road-export/1`
//! (`docs/rail-road-export-proposal.md`).
//!
//! An export is a folder holding `manifest.json` and one JSON Lines file per
//! region. The reader refuses a manifest whose schema it does not know and
//! skips a region whose status is `draft`. A `synthetic` region is read only
//! when the caller asks for it (the tests do; the map never does). Every
//! region file's SHA-256 must match the manifest.
//!
//! A record that breaks the schema is not fatal: it is set aside in
//! [`Export::refused`] with the reason, and the rest of the region is read.

use std::collections::HashMap;
use std::path::Path;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::util::Result;

/// The one schema this reader knows.
pub const SCHEMA: &str = "rail-road-export/1";

/// The manifest. Every field the schema names is read, though only some
/// decide anything here; the rest are kept for reports.
#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct Manifest {
    pub schema: String,
    #[serde(default)]
    pub generated: String,
    #[serde(default)]
    pub synthetic: bool,
    #[serde(default)]
    pub note: String,
    pub regions: Vec<RegionEntry>,
    #[serde(default)]
    pub sources: Vec<SourceEntry>,
    #[serde(default)]
    pub attribution: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct RegionEntry {
    pub id: String,
    pub file: String,
    pub sha256: String,
    pub status: String,
    #[serde(default)]
    pub segments: usize,
    #[serde(default)]
    pub crossings: usize,
    #[serde(default)]
    pub verified: String,
    #[serde(default)]
    pub note: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize)]
pub struct SourceEntry {
    pub key: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub release: String,
    #[serde(default)]
    pub licence: String,
    #[serde(default)]
    pub url: String,
}

/// Where a record came from.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct RecordSource {
    pub key: String,
    #[serde(default, deserialize_with = "string_or_number")]
    pub id: String,
    #[serde(default)]
    pub release: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Traffic {
    Freight,
    Shared,
    PassengerOnly,
    Uncertain,
    OutOfUse,
}

impl Traffic {
    /// Whether trains run on it: the only lines the trucking map attaches.
    pub fn carries_trains(self) -> bool {
        matches!(self, Self::Freight | Self::Shared | Self::PassengerOnly)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Freight => "freight",
            Self::Shared => "shared",
            Self::PassengerOnly => "passenger_only",
            Self::Uncertain => "uncertain",
            Self::OutOfUse => "out_of_use",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Usage {
    Main,
    Branch,
    Industrial,
    Yard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    Read,
    Derived,
    Assumed,
}

impl Confidence {
    pub fn name(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Derived => "derived",
            Self::Assumed => "assumed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TrainsPerDay {
    #[serde(default)]
    pub day: Option<f64>,
    #[serde(default)]
    pub night: Option<f64>,
    #[serde(default)]
    pub switching: Option<f64>,
    /// Of the day's trains, how many carry passengers. Only on a line the
    /// federal rail layer marks with passenger service.
    #[serde(default)]
    pub passenger: Option<f64>,
    /// How the passenger figure is known, where it differs from `kind`.
    #[serde(default)]
    pub passenger_kind: Option<Confidence>,
    /// How the day and night split is known, where it differs from `kind`
    /// (a passenger figure is for the whole day).
    #[serde(default)]
    pub split_kind: Option<Confidence>,
    pub kind: Confidence,
    #[serde(default)]
    pub source: String,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct SpeedPair {
    #[serde(default)]
    pub freight: Option<f64>,
    #[serde(default)]
    pub passenger: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Structure {
    pub kind: String,
    pub from_m: f64,
    pub to_m: f64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Segment {
    pub id: String,
    pub region: String,
    #[serde(default)]
    pub country: String,
    pub line: Vec<[f64; 2]>,
    pub traffic: Traffic,
    pub usage: Usage,
    pub tracks: u32,
    #[serde(default)]
    pub operator: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub passenger: Vec<String>,
    #[serde(default)]
    pub electrification: Option<String>,
    #[serde(default)]
    pub gauge_mm: Option<f64>,
    #[serde(default)]
    pub max_speed_kmh: Option<SpeedPair>,
    #[serde(default)]
    pub trains_per_day: Option<TrainsPerDay>,
    #[serde(default)]
    pub structures: Vec<Structure>,
    pub source: RecordSource,
    pub verified: String,
    pub confidence: Confidence,
    pub licence: String,
    /// How the traffic word is known. A map tag is assumed (Locomotive's
    /// export); the federal layer is read.
    #[serde(default = "read")]
    pub traffic_kind: Confidence,
    /// How sure a cited source is (`high`, `medium`), where one is.
    #[serde(default)]
    pub traffic_confidence: Option<String>,
    /// A source calls this a heritage or tourist line, named as the
    /// conflict it writes (`locomotive_traffic_heritage`): no simulated
    /// trains run on it, whatever traffic another source gives (director's
    /// rule, 2026-12-30). Also `locomotive_traffic_alone`: a Locomotive
    /// track the federal layer does not speak for. Not part of
    /// `rail-road-export/1`.
    #[serde(default)]
    pub heritage: Option<String>,
    /// A federal row on this piece states Freight service
    /// (`tourist::spread` sets it): its trains are not all tourist trains.
    #[serde(skip)]
    pub freight_stated: bool,
    /// The traffic word another source gave before the counts set it
    /// (`narn_shared`). Not part of `rail-road-export/1`.
    #[serde(default)]
    pub traffic_conflict: Option<String>,
}

fn read() -> Confidence {
    Confidence::Read
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Position {
    AtGrade,
    RailOver,
    RailUnder,
}

impl Position {
    pub fn name(self) -> &'static str {
        match self {
            Self::AtGrade => "at_grade",
            Self::RailOver => "rail_over",
            Self::RailUnder => "rail_under",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    Public,
    Private,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Road {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, rename = "ref")]
    pub reference: Option<String>,
    #[serde(default)]
    pub class: Option<String>,
    #[serde(default)]
    pub osm_way: Option<i64>,
    /// Every OpenStreetMap way of the road at the crossing (Locomotive's
    /// `osm_way_ids` and `other_osm_way_ids`, 1.3.0).
    #[serde(default)]
    pub osm_ways: Vec<i64>,
}

impl Road {
    pub fn is_named(&self) -> bool {
        let filled = |s: &Option<String>| s.as_deref().is_some_and(|s| !s.trim().is_empty());
        filled(&self.name) || filled(&self.reference) || self.osm_way.is_some()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct CrossingIds {
    #[serde(default)]
    pub fra: Option<String>,
    #[serde(default)]
    pub tc: Option<String>,
    #[serde(default)]
    pub osm_node: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Crossing {
    pub id: String,
    #[serde(default)]
    pub region: String,
    pub lat: f64,
    pub lon: f64,
    pub segment: String,
    pub at_m: f64,
    pub position: Position,
    pub access: Access,
    #[serde(default)]
    pub purpose: Option<String>,
    pub road: Road,
    #[serde(default)]
    pub warning: Vec<String>,
    #[serde(default)]
    pub horn: Option<String>,
    #[serde(default)]
    pub trains_per_day: Option<TrainsPerDay>,
    #[serde(default)]
    pub max_speed_kmh: Option<f64>,
    #[serde(default)]
    pub main_tracks: Option<u32>,
    #[serde(default)]
    pub ids: CrossingIds,
    pub source: RecordSource,
    pub verified: String,
    pub confidence: Confidence,
    pub licence: String,
    /// The federal inventory's newest revision states Freight among the
    /// row's types of train service (`fra_passenger::freight_service`).
    #[serde(default)]
    pub freight_service: bool,
    /// Whether this record may block a road. A record that names its road
    /// only by name (Locomotive's export) may not: it marks the place as
    /// level and no more.
    #[serde(default = "yes")]
    pub may_block: bool,
    /// Why the reader changed the record, for the table: a "level" record
    /// found on a bridge or in a tunnel of its own track.
    #[serde(default)]
    pub note: Option<String>,
    /// The map's level crossing linked to this federal row (Locomotive's
    /// export 1.3.0): its road and what its tags say. Not stored.
    #[serde(skip)]
    pub map: Option<MapSide>,
}

/// A Locomotive level crossing as the second source of a federal row.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MapSide {
    pub id: String,
    pub road: Road,
    /// `gates`, `lights` or `passive` from its group's warning tags, or
    /// none where the tags leave it open.
    pub warning: Option<&'static str>,
    pub osm_node: Option<i64>,
    /// The map's track the crossing is on.
    pub segment: String,
    /// Where it stands, `(lat, lon)`: within 1 m of its node.
    pub at: (f64, f64),
    /// Linked by the DOT number in its tags, not by place.
    pub by_number: bool,
}

impl MapSide {
    /// Whether the map says which road this is: ways or a route number.
    pub fn names_road(&self) -> bool {
        !self.road.osm_ways.is_empty()
            || self
                .road
                .reference
                .as_deref()
                .is_some_and(|r| !r.trim().is_empty())
    }
}

fn yes() -> bool {
    true
}

/// The warning words the schema names.
pub const WARNINGS: &[&str] = &["gates", "lights", "bell", "crossbucks", "stop_sign"];
/// The horn words the schema names.
pub const HORNS: &[&str] = &["sounded", "quiet_zone", "unknown"];

/// A record set aside, with where it was and why.
#[derive(Debug, Clone, PartialEq)]
pub struct Refused {
    pub region: String,
    pub line: usize,
    pub id: String,
    pub reason: String,
}

/// A region the reader did not take, and why.
#[derive(Debug, Clone, PartialEq)]
pub struct Skipped {
    pub region: String,
    pub status: String,
}

/// Everything read from one export.
#[derive(Debug, Clone, Default)]
pub struct Export {
    pub manifest: Option<Manifest>,
    pub segments: Vec<Segment>,
    pub crossings: Vec<Crossing>,
    /// Segment id to its index in `segments`.
    pub segment_index: HashMap<String, usize>,
    pub regions: Vec<String>,
    pub skipped: Vec<Skipped>,
    pub refused: Vec<Refused>,
    /// The export has no over or under records, so a place where the lines
    /// cross with no level crossing is a separation, derived.
    pub derive_separations: bool,
    /// The one-degree squares whose crossings this export holds whole
    /// (Locomotive's crossing tiles), as their south-west corners. Empty for
    /// a federal export.
    pub covered: Vec<(i32, i32)>,
}

impl Export {
    /// Whether a point lies in one of [`Export::covered`]'s squares.
    pub fn covers(&self, lat: f64, lon: f64) -> bool {
        let (la, lo) = (lat.floor() as i32, lon.floor() as i32);
        self.covered.contains(&(la, lo))
    }
}

/// A tile name, `N39_W075`, as the south-west corner of its square.
pub fn tile_corner(name: &str) -> Option<(i32, i32)> {
    let (a, b) = name.split_once('_')?;
    let lat: i32 = a.get(1..)?.parse().ok()?;
    let lon: i32 = b.get(1..)?.parse().ok()?;
    let lat = if a.starts_with('S') { -lat } else { lat };
    let lon = if b.starts_with('W') { -lon } else { lon };
    Some((lat, lon))
}

/// How to read an export.
#[derive(Debug, Clone, Copy, Default)]
pub struct ReadOptions {
    /// Take `synthetic` regions (tests only).
    pub allow_synthetic: bool,
}

/// Read every region of the export in `dir` that the status rule takes.
pub fn read_export(dir: &Path, options: ReadOptions) -> Result<Export> {
    // Gzipped in the committed layout since the size plan (director,
    // 2026-12-30); a plain manifest.json is read too (the fixtures).
    let gz = dir.join("manifest.json.gz");
    let manifest_path = if gz.is_file() {
        gz
    } else {
        dir.join("manifest.json")
    };
    let text = super::way_tags::read_kept(&manifest_path)
        .ok_or_else(|| format!("{}: cannot be read", manifest_path.display()))?;
    let manifest: Manifest = serde_json::from_str(&text).map_err(|e| {
        format!(
            "{}: not a rail export manifest: {e}",
            manifest_path.display()
        )
    })?;
    if manifest.schema != SCHEMA {
        return Err(format!(
            "{}: schema {:?} is not one this reader knows ({SCHEMA})",
            manifest_path.display(),
            manifest.schema
        ));
    }
    let mut out = Export::default();
    for region in &manifest.regions {
        let takes = match region.status.as_str() {
            "verified" | "partial" => true,
            "synthetic" => options.allow_synthetic && manifest.synthetic,
            "draft" => false,
            other => {
                return Err(format!(
                    "region {}: status {other:?} is not verified, partial, draft or synthetic",
                    region.id
                ))
            }
        };
        if !takes {
            out.skipped.push(Skipped {
                region: region.id.clone(),
                status: region.status.clone(),
            });
            continue;
        }
        if region.file.contains("..") || region.file.contains('/') || region.file.contains('\\') {
            return Err(format!(
                "region {}: file {:?} is not a plain name",
                region.id, region.file
            ));
        }
        let path = dir.join(&region.file);
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let sha = hex::encode(Sha256::digest(&bytes));
        if !sha.eq_ignore_ascii_case(&region.sha256) {
            return Err(format!(
                "region {}: {} has SHA-256 {sha}, the manifest says {}",
                region.id, region.file, region.sha256
            ));
        }
        // A `.gz` region file is gzip-compressed JSONL; the SHA-256 is of
        // the file as stored.
        let text = if region.file.ends_with(".gz") {
            let mut t = String::new();
            std::io::Read::read_to_string(
                &mut flate2::read::GzDecoder::new(bytes.as_slice()),
                &mut t,
            )
            .map_err(|e| format!("{}: {e}", path.display()))?;
            t
        } else {
            String::from_utf8(bytes).map_err(|e| format!("{}: {e}", path.display()))?
        };
        read_region(&region.id, &text, &mut out);
        out.regions.push(region.id.clone());
    }
    link_crossings(&mut out);
    out.manifest = Some(manifest);
    Ok(out)
}

/// One region file's records into `out`.
pub fn read_region(region: &str, text: &str, out: &mut Export) {
    for (n, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let refuse = |out: &mut Export, id: String, reason: String| {
            out.refused.push(Refused {
                region: region.to_string(),
                line: n + 1,
                id,
                reason,
            })
        };
        let raw: serde_json::Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => {
                refuse(out, String::new(), format!("not JSON: {e}"));
                continue;
            }
        };
        let id = raw
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        match raw.get("t").and_then(|v| v.as_str()) {
            Some("segment") => match serde_json::from_value::<Segment>(raw) {
                Ok(s) => match check_segment(&s) {
                    Ok(()) => {
                        if out.segment_index.contains_key(&s.id) {
                            refuse(out, id, "a second segment with this id".into());
                        } else {
                            out.segment_index.insert(s.id.clone(), out.segments.len());
                            out.segments.push(s);
                        }
                    }
                    Err(reason) => refuse(out, id, reason),
                },
                Err(e) => refuse(out, id, format!("segment: {e}")),
            },
            Some("crossing") => match serde_json::from_value::<Crossing>(raw) {
                Ok(c) => match check_crossing(&c) {
                    Ok(()) => out.crossings.push(c),
                    Err(reason) => refuse(out, id, reason),
                },
                Err(e) => refuse(out, id, format!("crossing: {e}")),
            },
            other => refuse(
                out,
                id,
                format!("record type {other:?} is not segment or crossing"),
            ),
        }
    }
}

fn check_lat_lon(lat: f64, lon: f64) -> bool {
    lat.is_finite()
        && lon.is_finite()
        && (-90.0..=90.0).contains(&lat)
        && (-180.0..=180.0).contains(&lon)
}

fn check_segment(s: &Segment) -> std::result::Result<(), String> {
    if s.id.trim().is_empty() {
        return Err("segment with no id".into());
    }
    if s.line.len() < 2 {
        return Err("segment line has fewer than two points".into());
    }
    if !s.line.iter().all(|p| check_lat_lon(p[0], p[1])) {
        return Err("segment line has a point that is not a latitude and longitude".into());
    }
    if let Some(t) = &s.trains_per_day {
        let bad = |v: Option<f64>| v.is_some_and(|x| !x.is_finite() || x < 0.0);
        if bad(t.day) || bad(t.night) || bad(t.switching) {
            return Err("trains_per_day holds a negative or non-finite count".into());
        }
    }
    Ok(())
}

fn check_crossing(c: &Crossing) -> std::result::Result<(), String> {
    if c.id.trim().is_empty() {
        return Err("crossing with no id".into());
    }
    if !check_lat_lon(c.lat, c.lon) || (c.lat == 0.0 && c.lon == 0.0) {
        return Err("crossing point is not a real latitude and longitude".into());
    }
    if !c.road.is_named() {
        return Err("road has no ref, name or osm_way".into());
    }
    if let Some(w) = c.warning.iter().find(|w| !WARNINGS.contains(&w.as_str())) {
        return Err(format!("warning {w:?} is not one the schema names"));
    }
    if let Some(h) = c.horn.as_deref().filter(|h| !HORNS.contains(h)) {
        return Err(format!("horn {h:?} is not sounded, quiet_zone or unknown"));
    }
    if !c.at_m.is_finite() || c.at_m < 0.0 {
        return Err("at_m is not a distance along the segment".into());
    }
    Ok(())
}

/// Set aside a crossing whose segment is not in the export.
fn link_crossings(out: &mut Export) {
    let mut kept = Vec::with_capacity(out.crossings.len());
    for c in std::mem::take(&mut out.crossings) {
        if out.segment_index.contains_key(&c.segment) {
            kept.push(c);
        } else {
            out.refused.push(Refused {
                region: c.region.clone(),
                line: 0,
                id: c.id.clone(),
                reason: format!("segment {:?} is not in the export", c.segment),
            });
        }
    }
    kept.sort_by(|a, b| a.id.cmp(&b.id));
    out.crossings = kept;
}

fn string_or_number<'de, D>(d: D) -> std::result::Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let v = serde_json::Value::deserialize(d)?;
    Ok(match v {
        serde_json::Value::String(s) => s,
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn fixture_dir() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/rail-road-export/v1")
    }

    #[test]
    fn the_synthetic_fixture_reads_whole() {
        let e = read_export(
            &fixture_dir(),
            ReadOptions {
                allow_synthetic: true,
            },
        )
        .unwrap();
        assert_eq!(e.segments.len(), 7);
        // zz-syn-x3 names no road at all, which the schema does not allow.
        assert_eq!(e.crossings.len(), 7);
        assert_eq!(e.refused.len(), 1, "{:?}", e.refused);
        assert_eq!(e.refused[0].id, "zz-syn-x3");
        assert_eq!(e.regions, vec!["ZZ-SYN".to_string()]);
    }

    #[test]
    fn the_committed_sample_reads_whole() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/rail_export");
        let e = read_export(&dir, ReadOptions::default()).unwrap();
        assert_eq!(
            e.regions,
            vec![
                "CA-AB", "CA-BC", "CA-MB", "CA-NB", "CA-NS", "CA-NT", "CA-ON", "CA-PE", "CA-QC",
                "CA-SK", "CA-YT", "US-AK", "US-AL", "US-AR", "US-AZ", "US-CA", "US-CO", "US-CT",
                "US-DC", "US-DE", "US-FL", "US-GA", "US-IA", "US-ID", "US-IL", "US-IN", "US-KS",
                "US-KY", "US-LA", "US-MA", "US-MD", "US-ME", "US-MI", "US-MN", "US-MO", "US-MS",
                "US-MT", "US-NC", "US-ND", "US-NE", "US-NH", "US-NJ", "US-NM", "US-NV", "US-NY",
                "US-OH", "US-OK", "US-OR", "US-PA", "US-RI", "US-SC", "US-SD", "US-TN", "US-TX",
                "US-UT", "US-VA", "US-VT", "US-WA", "US-WI", "US-WV", "US-WY"
            ]
        );
        // A federal row that names no road at all (fra:413953G in Oklahoma,
        // fra:696848L in Michigan, fra:720088M in North Carolina) is refused
        // by the reader, not dropped by
        // the sampler: the screen stays where it can be re-judged.
        let other: Vec<_> = e
            .refused
            .iter()
            .filter(|r| r.reason != "road has no ref, name or osm_way")
            .collect();
        assert!(other.is_empty(), "{:?}", &other[..other.len().min(5)]);
        let ids: Vec<&str> = e.refused.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(
            ids,
            ["fra:696848L", "fra:720088M", "fra:413953G"],
            "{:?}",
            e.refused
        );
        assert!(e.segments.len() > 1000 && e.crossings.len() > 1000);
    }

    #[test]
    fn a_synthetic_region_is_skipped_unless_asked_for() {
        let e = read_export(&fixture_dir(), ReadOptions::default()).unwrap();
        assert!(e.segments.is_empty() && e.crossings.is_empty());
        assert_eq!(e.skipped[0].status, "synthetic");
    }

    fn scratch(manifest: &str, region: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let sha = hex::encode(Sha256::digest(region.as_bytes()));
        std::fs::write(dir.path().join("R.jsonl"), region).unwrap();
        std::fs::write(
            dir.path().join("manifest.json"),
            manifest.replace("SHA", &sha),
        )
        .unwrap();
        dir
    }

    const SEG: &str = r#"{"t":"segment","id":"s","region":"R","line":[[1,1],[1,2]],"traffic":"freight","usage":"main","tracks":1,"source":{"key":"k","id":"1"},"verified":"2026-12-30","confidence":"read","licence":"public-domain"}"#;

    #[test]
    fn an_unknown_schema_is_refused() {
        let m = r#"{"schema":"rail-road-export/2","regions":[]}"#;
        let dir = scratch(m, "");
        let err = read_export(dir.path(), ReadOptions::default()).unwrap_err();
        assert!(err.contains("rail-road-export/2"), "{err}");
    }

    #[test]
    fn a_gzip_region_file_is_read_and_checked_as_stored() {
        let dir = tempfile::tempdir().unwrap();
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        std::io::Write::write_all(&mut gz, SEG.as_bytes()).unwrap();
        let bytes = gz.finish().unwrap();
        std::fs::write(dir.path().join("R.jsonl.gz"), &bytes).unwrap();
        let m = format!(
            r#"{{"schema":"rail-road-export/1","regions":[{{"id":"R","file":"R.jsonl.gz","sha256":"{}","status":"partial"}}]}}"#,
            hex::encode(Sha256::digest(&bytes))
        );
        std::fs::write(dir.path().join("manifest.json"), m).unwrap();
        let e = read_export(dir.path(), ReadOptions::default()).unwrap();
        assert_eq!(e.segments.len(), 1);
    }

    #[test]
    fn a_draft_region_is_not_read() {
        let m = r#"{"schema":"rail-road-export/1","regions":[{"id":"R","file":"R.jsonl","sha256":"SHA","status":"draft"}]}"#;
        let dir = scratch(m, SEG);
        let e = read_export(dir.path(), ReadOptions::default()).unwrap();
        assert!(e.segments.is_empty());
        assert_eq!(e.skipped[0].status, "draft");
    }

    #[test]
    fn a_changed_file_fails_its_checksum() {
        let m = r#"{"schema":"rail-road-export/1","regions":[{"id":"R","file":"R.jsonl","sha256":"00","status":"partial"}]}"#;
        let dir = scratch(m, SEG);
        assert!(read_export(dir.path(), ReadOptions::default())
            .unwrap_err()
            .contains("SHA-256"));
    }

    #[test]
    fn bad_records_are_set_aside_with_a_reason() {
        let m = r#"{"schema":"rail-road-export/1","regions":[{"id":"R","file":"R.jsonl","sha256":"SHA","status":"partial"}]}"#;
        let unnamed = r#"{"t":"crossing","id":"x1","lat":1,"lon":1.5,"segment":"s","at_m":5,"position":"at_grade","access":"public","road":{"ref":"","name":""},"source":{"key":"k"},"verified":"d","confidence":"read","licence":"p"}"#;
        let orphan = r#"{"t":"crossing","id":"x2","lat":1,"lon":1.5,"segment":"nope","at_m":5,"position":"at_grade","access":"public","road":{"ref":"US 1"},"source":{"key":"k"},"verified":"d","confidence":"read","licence":"p"}"#;
        let odd = r#"{"t":"crossing","id":"x3","lat":1,"lon":1.5,"segment":"s","at_m":5,"position":"level","access":"public","road":{"ref":"US 1"},"source":{"key":"k"},"verified":"d","confidence":"read","licence":"p"}"#;
        let text = [SEG, unnamed, orphan, odd].join("\n");
        let dir = scratch(m, &text);
        let e = read_export(dir.path(), ReadOptions::default()).unwrap();
        assert_eq!(e.segments.len(), 1);
        assert!(e.crossings.is_empty());
        let reasons: Vec<&str> = e.refused.iter().map(|r| r.reason.as_str()).collect();
        assert_eq!(reasons.len(), 3, "{reasons:?}");
        assert!(reasons
            .iter()
            .any(|r| r.contains("no ref, name or osm_way")));
        assert!(reasons.iter().any(|r| r.contains("not in the export")));
        assert!(reasons.iter().any(|r| r.contains("crossing:")));
    }
}
