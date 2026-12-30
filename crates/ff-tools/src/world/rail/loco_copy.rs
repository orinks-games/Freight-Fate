//! `cargo tools rail-locomotive-copy`: store the squares of Locomotive's
//! export that the map uses in `data/rail_export/locomotive/`, trimmed by the
//! federal layers' rule so the repository stays small.
//!
//! A segment is kept whole when its line comes within
//! [`super::sample::TRIM_M`] of a trucking leg; its line is not cut, because
//! its bridges and tunnels are fractions of the whole line. A crossing is
//! kept with its track: when it lies within that reach, or names a kept
//! segment (a crossing's track count raises its segment's); and every
//! segment a kept crossing names is kept. Each
//! kept record is the export's own line of text, unchanged; the tiles are
//! gzipped with no time in the header, so the same input gives the same
//! bytes. The manifest is the export's own, with the tiles' counts and
//! digests rewritten, the evidence cut to the keys the kept records name,
//! and a `kept_by_freight_fate` section that records the rows before and
//! after.

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde_json::{json, Value as J};
use sha2::{Digest, Sha256};

use super::export::tile_corner;
use super::geom::{nearest_on, Plane};
use super::sample::TRIM_M;
use crate::cli::{Args, Spec};
use crate::util::{self, Result};
use crate::world::layers::{Grid, Run};

/// Whether any of a track's points lies within the trim distance of a leg.
type NearLeg<'a> = dyn Fn(&[(f64, f64)]) -> bool + 'a;

const USAGE: &str =
    "usage: rail-locomotive-copy --from EXPORT_DIR --squares N39_W075,N40_W075 [--out DIR]";

/// Where the trimmed copy lives.
pub fn default_copy() -> PathBuf {
    util::repo_root()
        .join("data")
        .join("rail_export")
        .join("locomotive")
}

pub fn main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &["from", "squares", "out"],
            flags: &[],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let Some(from) = args.path("from") else {
        return Err(format!("--from is required\n{USAGE}"));
    };
    let squares: Vec<String> = args
        .string("squares", "")
        .split(',')
        .map(|x| x.trim().to_ascii_uppercase())
        .filter(|x| !x.is_empty())
        .collect();
    let corners: Vec<(i32, i32)> = squares.iter().filter_map(|t| tile_corner(t)).collect();
    if corners.is_empty() || corners.len() != squares.len() {
        return Err(format!("--squares names no square, or a bad one\n{USAGE}"));
    }
    let out = args.path("out").unwrap_or_else(default_copy);

    let run = Run::load()?;
    let roads: Vec<Vec<(f64, f64)>> = run.archive.values().map(|l| l.points.clone()).collect();
    let mut grid = Grid::new(0.02);
    for (i, r) in roads.iter().enumerate() {
        grid.insert_line(r, i as u32);
    }
    let near = |pts: &[(f64, f64)]| near_a_leg(&roads, &grid, pts);
    let report = copy(&from, &corners, &out, &near)?;
    println!(
        "{}: kept {} of {} segments and {} of {} crossings within {TRIM_M:.0} m of a leg; \
         {} bytes in {} tiles",
        out.display(),
        report.kept.0,
        report.read.0,
        report.kept.1,
        report.read.1,
        report.bytes,
        report.tiles
    );
    Ok(0)
}

#[derive(Debug, Default)]
pub struct CopyReport {
    /// (segments, crossings) read.
    pub read: (usize, usize),
    /// (segments, crossings) kept.
    pub kept: (usize, usize),
    pub bytes: usize,
    pub tiles: usize,
}

fn near_a_leg(roads: &[Vec<(f64, f64)>], grid: &Grid, pts: &[(f64, f64)]) -> bool {
    let pts: Vec<(f64, f64)> = if pts.len() == 1 {
        vec![pts[0], pts[0]]
    } else {
        pts.to_vec()
    };
    let plane = Plane::around(&pts);
    let mine: Vec<(f64, f64)> = pts.iter().map(|p| plane.xy(p.0, p.1)).collect();
    for ri in grid.along(&pts, 1) {
        let road: Vec<(f64, f64)> = roads[ri as usize]
            .iter()
            .map(|p| plane.xy(p.0, p.1))
            .collect();
        if mine.iter().any(|p| nearest_on(&road, *p).0 <= TRIM_M)
            || road.iter().any(|p| nearest_on(&mine, *p).0 <= TRIM_M)
        {
            return true;
        }
    }
    false
}

/// The (lat, lon) points of a record: a segment's `geometry` (lon, lat
/// pairs) or a crossing's `lat` and `lon`.
fn points_of(v: &J) -> Vec<(f64, f64)> {
    if let Some(g) = v.get("geometry").and_then(J::as_array) {
        return g
            .iter()
            .filter_map(|p| Some((p.get(1)?.as_f64()?, p.get(0)?.as_f64()?)))
            .collect();
    }
    match (
        v.get("lat").and_then(J::as_f64),
        v.get("lon").and_then(J::as_f64),
    ) {
        (Some(a), Some(b)) => vec![(a, b)],
        _ => Vec::new(),
    }
}

fn gunzip(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut text = String::new();
    flate2::read::GzDecoder::new(bytes.as_slice())
        .read_to_string(&mut text)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(text)
}

/// Gzip with a fixed header: no name, no time.
pub fn gzip_fixed(text: &str) -> Result<Vec<u8>> {
    let mut gz = flate2::GzBuilder::new()
        .mtime(0)
        .write(Vec::new(), flate2::Compression::best());
    gz.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    gz.finish().map_err(|e| e.to_string())
}

/// Copy the crossing tiles of `corners`, and the segment tiles within one
/// square of them, keeping the records `near` accepts.
pub fn copy(from: &Path, corners: &[(i32, i32)], out: &Path, near: &NearLeg) -> Result<CopyReport> {
    let mpath = from.join("manifest.json");
    let mut manifest: J = serde_json::from_str(
        &std::fs::read_to_string(&mpath).map_err(|e| format!("{}: {e}", mpath.display()))?,
    )
    .map_err(|e| format!("{}: {e}", mpath.display()))?;
    let tiles = manifest
        .get("tiles")
        .and_then(J::as_array)
        .cloned()
        .ok_or("the manifest lists no tiles")?;
    let wanted = |t: &J| -> bool {
        let Some(c) = t.get("tile").and_then(J::as_str).and_then(tile_corner) else {
            return false;
        };
        match t.get("kind").and_then(J::as_str) {
            Some("crossings") => corners.contains(&c),
            Some("segments") => corners
                .iter()
                .any(|k| (k.0 - c.0).abs() <= 1 && (k.1 - c.1).abs() <= 1),
            _ => false,
        }
    };
    let mut report = CopyReport::default();
    let mut evidence: BTreeSet<String> = BTreeSet::new();
    let _ = std::fs::remove_dir_all(out);
    // Read every wanted tile, then settle which tracks are kept: a track
    // (all pieces of one segment id) near a leg, and every track a kept
    // crossing names, until nothing more joins. A crossing is kept near a
    // leg or on a kept track, so each kept track keeps all its crossings
    // and the track counts they carry.
    struct Read {
        tile: J,
        rel: String,
        segments: bool,
        records: Vec<(String, J)>,
    }
    let mut read: Vec<Read> = Vec::new();
    for t in tiles.iter().filter(|t| wanted(t)) {
        let rel = t
            .get("path")
            .and_then(J::as_str)
            .ok_or("a tile has no path")?
            .to_string();
        let segments = t.get("kind").and_then(J::as_str) == Some("segments");
        let text = gunzip(&from.join(&rel))?;
        let mut records = Vec::new();
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let v: J = serde_json::from_str(line).map_err(|e| format!("{rel}: {e}"))?;
            if segments {
                report.read.0 += 1;
            } else {
                report.read.1 += 1;
            }
            records.push((line.to_string(), v));
        }
        read.push(Read {
            tile: t.clone(),
            rel,
            segments,
            records,
        });
    }
    let track_of = |v: &J| -> String {
        v.get("segment_id")
            .and_then(J::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let tracks_named = |v: &J| -> Vec<String> {
        v.pointer("/rail/segment_ids")
            .and_then(J::as_array)
            .into_iter()
            .flatten()
            .filter_map(J::as_str)
            .map(String::from)
            .collect()
    };
    let mut tracks: BTreeSet<String> = BTreeSet::new();
    let mut near_crossings: BTreeSet<(usize, usize)> = BTreeSet::new();
    for (ti, r) in read.iter().enumerate() {
        for (ri, (_, v)) in r.records.iter().enumerate() {
            if near(&points_of(v)) {
                if r.segments {
                    tracks.insert(track_of(v));
                } else {
                    near_crossings.insert((ti, ri));
                }
            }
        }
    }
    let mut kept_crossings: BTreeSet<(usize, usize)>;
    loop {
        kept_crossings = near_crossings.clone();
        let mut more = tracks.clone();
        for (ti, r) in read.iter().enumerate().filter(|(_, r)| !r.segments) {
            for (ri, (_, v)) in r.records.iter().enumerate() {
                let named = tracks_named(v);
                if near_crossings.contains(&(ti, ri)) || named.iter().any(|id| tracks.contains(id))
                {
                    kept_crossings.insert((ti, ri));
                    more.extend(named);
                }
            }
        }
        if more.len() == tracks.len() {
            break;
        }
        tracks = more;
    }
    let mut kept_tiles = Vec::new();
    for (ti, r) in read.iter().enumerate() {
        let mut keep = String::new();
        let mut records = 0;
        for (ri, (line, v)) in r.records.iter().enumerate() {
            let kept = if r.segments {
                tracks.contains(&track_of(v))
            } else {
                kept_crossings.contains(&(ti, ri))
            };
            if !kept {
                continue;
            }
            if r.segments {
                report.kept.0 += 1;
            } else {
                report.kept.1 += 1;
            }
            for k in v
                .pointer("/activity/evidence")
                .and_then(J::as_array)
                .into_iter()
                .flatten()
                .filter_map(J::as_str)
            {
                evidence.insert(k.to_string());
            }
            keep.push_str(line);
            keep.push('\n');
            records += 1;
        }
        let bytes = gzip_fixed(&keep)?;
        let dest = out.join(&r.rel);
        if let Some(d) = dest.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::write(&dest, &bytes).map_err(|e| format!("{}: {e}", dest.display()))?;
        let mut t = r.tile.clone();
        t["records"] = json!(records);
        t["bytes"] = json!(bytes.len());
        t["sha256"] = json!(format!("{:x}", Sha256::digest(&bytes)));
        report.bytes += bytes.len();
        report.tiles += 1;
        kept_tiles.push(t);
    }
    if let Some(ev) = manifest.get_mut("evidence").and_then(J::as_object_mut) {
        ev.retain(|k, _| evidence.contains(k));
    }
    let squares: Vec<String> = corners
        .iter()
        .map(|(la, lo)| {
            format!(
                "{}{:02}_{}{:03}",
                if *la < 0 { 'S' } else { 'N' },
                la.abs(),
                if *lo < 0 { 'W' } else { 'E' },
                lo.abs()
            )
        })
        .collect();
    manifest["tiles"] = J::Array(kept_tiles);
    manifest["kept_by_freight_fate"] = json!({
        "note": "The crossing squares the trucking map reads whole, and the segment tiles \
            within one square of them, from Locomotive's export. Each kept record is the \
            export's own line, unchanged; the tiles' counts and digests here are for the \
            trimmed files, and the evidence is cut to the keys the kept records name.",
        "squares": squares,
        "rule": format!("a segment is kept whole when its line comes within {TRIM_M:.0} m of a \
            trucking leg (its bridges and tunnels are fractions of the whole line, so it is not \
            cut); a crossing is kept when its point is within {TRIM_M:.0} m of one or it names a \
            kept segment, and every segment a kept crossing names is kept"),
        "rows_read": {"segments": report.read.0, "crossings": report.read.1},
        "rows_kept": {"segments": report.kept.0, "crossings": report.kept.1},
        "command": format!(
            "cargo tools rail-locomotive-copy --from <export>/data/export/ff-rail/v1/sample --squares {}",
            squares.join(",")
        ),
        "checked_by": "cargo tools rail-layer --check",
    });
    let text = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())? + "\n";
    util::write_text(&out.join("manifest.json"), &text)?;
    Ok(report)
}
