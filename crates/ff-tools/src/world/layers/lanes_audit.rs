//! `osm-lanes-audit`: every quarter-mile sample `osm-lanes` takes, with each
//! road way within the match corridor, so a reading can be traced to the way
//! that gave it. A diagnostic: it writes two JSON-lines files and changes no
//! map data.
//!
//! `samples.jsonl` has one row per sample: the leg, the leg mile, the
//! route's bearing there, and each way within 90 m with its distance, the
//! difference between its drawn bearing and the route's, and its distance
//! from points 50 m apart along the route either side of the sample (`-1`
//! where the nearest point of the way is one of its ends). `ways.jsonl` has
//! each such way once, with its tags.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::io::Write as _;

use super::features::{self, Select, Way};
use super::{highway, leg_id, leg_miles, pbf_paths, Only, Run};
use crate::cli::{Args, Spec};
use crate::pyjson::Value;
use crate::util::Result;
use crate::world::osm::geo::{self, Cell, LegLine, M_PER_MI};

const USAGE: &str =
    "usage: osm-lanes-audit --pbf FILE [--only from:to;...] [--all-legs] [--step-m M] --out DIR";

/// Every road class a truck route can run on, ramps included.
pub const ROAD_CLASSES: &[&str] = &[
    "motorway",
    "trunk",
    "primary",
    "secondary",
    "tertiary",
    "motorway_link",
    "trunk_link",
    "primary_link",
    "secondary_link",
    "tertiary_link",
];

/// Points along the route, either side of a sample, where a way's distance
/// is measured.
const FOLLOW_STEP_M: f64 = 50.0;
const FOLLOW_REACH_M: f64 = 200.0;

/// The point `at_m` metres along the line.
pub fn point_at_m(line: &LegLine, at_m: f64) -> (f64, f64) {
    let at = at_m.clamp(0.0, line.length_m());
    let i = line.cum_m.partition_point(|&m| m < at).max(1);
    if i >= line.points.len() {
        return *line.points.last().unwrap_or(&(0.0, 0.0));
    }
    let (a, b) = (line.points[i - 1], line.points[i]);
    let span = line.cum_m[i] - line.cum_m[i - 1];
    let t = if span > 0.0 {
        (at - line.cum_m[i - 1]) / span
    } else {
        0.0
    };
    (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1))
}

/// Compass bearing from `a` to `b`, degrees.
pub fn bearing(a: (f64, f64), b: (f64, f64)) -> f64 {
    let coslat = ((a.0 + b.0) / 2.0).to_radians().cos();
    let dx = (b.1 - a.1) * coslat;
    let dy = b.0 - a.0;
    (dx.atan2(dy).to_degrees() + 360.0) % 360.0
}

/// The smallest angle between two bearings, 0 to 180.
pub fn angle_between(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

/// The nearest segment of `coords` to the point: `(distance m, segment,
/// whether the foot is one of the way's two ends)`.
pub fn nearest_on(coords: &[(f64, f64)], p: (f64, f64), coslat: f64) -> (f64, usize, bool) {
    let mut best = (f64::INFINITY, 0, false);
    let last = coords.len().saturating_sub(2);
    for (i, pair) in coords.windows(2).enumerate() {
        let d = geo::seg_dist_m(p.0, p.1, pair[0], pair[1], coslat);
        if d < best.0 {
            let at_start = i == 0 && foot_t(p, pair[0], pair[1], coslat) <= 0.0;
            let at_end = i == last && foot_t(p, pair[0], pair[1], coslat) >= 1.0;
            best = (d, i, at_start || at_end);
        }
    }
    best
}

fn foot_t(p: (f64, f64), a: (f64, f64), b: (f64, f64), coslat: f64) -> f64 {
    let (ax, ay) = (a.1 * coslat, a.0);
    let (bx, by) = (b.1 * coslat, b.0);
    let (px, py) = (p.1 * coslat, p.0);
    let (dx, dy) = (bx - ax, by - ay);
    let seg2 = dx * dx + dy * dy;
    if seg2 <= 0.0 {
        return 0.0;
    }
    ((px - ax) * dx + (py - ay) * dy) / seg2
}

struct Index<'a> {
    ways: Vec<&'a Way>,
    grid: HashMap<Cell, Vec<(u32, u32)>>,
}

impl<'a> Index<'a> {
    fn build(ways: &'a [Way], wanted: &std::collections::HashSet<Cell>) -> Self {
        let mut index = Index {
            ways: Vec::new(),
            grid: HashMap::new(),
        };
        for way in ways {
            let wi = index.ways.len() as u32;
            let mut kept = false;
            for (si, pair) in way.coords.windows(2).enumerate() {
                let mut seen: Vec<Cell> = Vec::new();
                for c in geo::segment_cells(pair[0], pair[1]) {
                    if !seen.contains(&c) && wanted.contains(&c) {
                        seen.push(c);
                        index.grid.entry(c).or_default().push((wi, si as u32));
                        kept = true;
                    }
                }
            }
            if kept {
                index.ways.push(way);
            }
        }
        index
    }

    fn near(&self, p: (f64, f64), tol: f64, coslat: f64) -> Vec<(u32, f64, usize)> {
        let mut best: HashMap<u32, (f64, usize)> = HashMap::new();
        for c in geo::around(geo::cell(p.0, p.1)) {
            for &(wi, si) in self.grid.get(&c).into_iter().flatten() {
                let coords = &self.ways[wi as usize].coords;
                let si = si as usize;
                let d = geo::seg_dist_m(p.0, p.1, coords[si], coords[si + 1], coslat);
                if d <= tol {
                    let slot = best.entry(wi).or_insert((f64::INFINITY, 0));
                    if d < slot.0 {
                        *slot = (d, si);
                    }
                }
            }
        }
        let mut out: Vec<(u32, f64, usize)> =
            best.into_iter().map(|(w, (d, s))| (w, d, s)).collect();
        out.sort_by_key(|r| self.ways[r.0 as usize].id);
        out
    }
}

pub fn main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &["pbf", "only", "out", "step-m"],
            flags: &["all-legs"],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let pbfs = pbf_paths(&args, USAGE)?;
    let out_dir = std::path::PathBuf::from(
        args.value("out")
            .ok_or_else(|| format!("--out is required\n{USAGE}"))?,
    );
    std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    let only = Only::parse(&args);
    let all_legs = args.flag("all-legs");
    let step_m: f64 = args
        .value("step-m")
        .map(str::parse)
        .transpose()
        .map_err(|e| format!("--step-m: {e}"))?
        .unwrap_or(super::lanes::SAMPLE_STEP_M);
    let run = Run::load()?;
    let legs: Vec<&Value> = run
        .world
        .get("legs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|leg| only.wants(&leg_id(leg)))
        .filter(|leg| {
            all_legs || only.is_some() || highway(leg).trim().to_uppercase().starts_with("I-")
        })
        .collect();
    let lines: Vec<&LegLine> = legs
        .iter()
        .filter_map(|l| run.archive.get(&leg_id(l)))
        .collect();
    let keep = |t: &[(&str, &str)]| {
        t.iter()
            .any(|(k, v)| *k == "highway" && ROAD_CLASSES.contains(v))
    };
    let found = features::read(
        &pbfs,
        &Select {
            node: None,
            way: Some(&keep),
            relation: None,
        },
    )?;
    let cells = geo::corridor_cells(lines.iter().copied());
    let index = Index::build(&found.ways, &cells);
    println!("{} road ways along {} legs", index.ways.len(), legs.len());

    let file = |name: &str| {
        std::fs::File::create(out_dir.join(name))
            .map(std::io::BufWriter::new)
            .map_err(|e| e.to_string())
    };
    let mut samples = file("samples.jsonl")?;
    let mut used: BTreeSet<u32> = BTreeSet::new();
    for leg in &legs {
        let id = leg_id(leg);
        let Some(line) = run.archive.get(&id) else {
            continue;
        };
        let miles = leg_miles(leg);
        let raw_mi = line.length_m() / M_PER_MI;
        let scale = if miles > 0.0 && raw_mi > 0.0 {
            miles / raw_mi
        } else {
            1.0
        };
        let mean_lat = line.points.iter().map(|p| p.0).sum::<f64>() / line.points.len() as f64;
        let coslat = mean_lat.to_radians().cos();
        let total_m = line.length_m();
        let steps = (total_m / step_m).ceil() as usize;
        for k in 0..=steps {
            let at = (k as f64 * step_m).min(total_m);
            let p = point_at_m(line, at);
            let route_brg = bearing(point_at_m(line, at - 100.0), point_at_m(line, at + 100.0));
            let mut row = String::new();
            let _ = write!(
                row,
                "{{\"leg\":\"{id}\",\"hw\":\"{}\",\"mi\":{:.2},\"lat\":{:.5},\"lon\":{:.5},\"brg\":{:.0},\"c\":[",
                highway(leg),
                at / M_PER_MI * scale,
                p.0,
                p.1,
                route_brg
            );
            let mut first = true;
            for (wi, d, si) in index.near(p, super::lanes::MATCH_CORRIDOR_M, coslat) {
                used.insert(wi);
                let way = index.ways[wi as usize];
                let wb = bearing(way.coords[si], way.coords[si + 1]);
                let mut follow = String::new();
                let mut off = -FOLLOW_REACH_M;
                while off <= FOLLOW_REACH_M + 1e-6 {
                    let q = point_at_m(line, at + off);
                    let (dq, _, at_end) = nearest_on(&way.coords, q, coslat);
                    if !follow.is_empty() {
                        follow.push(',');
                    }
                    if at_end {
                        follow.push_str("-1");
                    } else {
                        let _ = write!(follow, "{:.0}", dq);
                    }
                    off += FOLLOW_STEP_M;
                }
                if !first {
                    row.push(',');
                }
                first = false;
                let _ = write!(
                    row,
                    "{{\"w\":{},\"d\":{:.0},\"a\":{:.0},\"f\":[{follow}]}}",
                    way.id,
                    d,
                    angle_between(wb, route_brg)
                );
            }
            row.push_str("]}\n");
            samples
                .write_all(row.as_bytes())
                .map_err(|e| e.to_string())?;
        }
    }
    let mut ways = file("ways.jsonl")?;
    for wi in used {
        let way = index.ways[wi as usize];
        let tags: serde_json::Map<String, serde_json::Value> = way
            .tags
            .iter()
            .map(|(k, v)| (k.clone(), serde_json::Value::String(v.clone())))
            .collect();
        let first = way.coords.first().copied().unwrap_or_default();
        let last = way.coords.last().copied().unwrap_or_default();
        let len: f64 = way
            .coords
            .windows(2)
            .map(|p| geo::haversine_m(p[0].0, p[0].1, p[1].0, p[1].1))
            .sum();
        let row = serde_json::json!({
            "w": way.id, "tags": tags, "len_m": len.round(),
            "a": [first.0, first.1], "b": [last.0, last.1],
        });
        writeln!(ways, "{row}").map_err(|e| e.to_string())?;
    }
    samples.flush().map_err(|e| e.to_string())?;
    ways.flush().map_err(|e| e.to_string())?;
    println!("wrote {}", out_dir.display());
    Ok(0)
}
