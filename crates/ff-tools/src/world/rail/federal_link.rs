//! Linking the federal layers onto Locomotive's track: their lines'
//! traffic, and their crossings, each paired with the map's own level
//! crossing where there is one (see [`add_federal`]).

use std::collections::{HashMap, HashSet};

use super::export::{Confidence, Crossing, Export, Position, Segment, Traffic};
use super::geom::{crossing_angle, dist, heading, nearest_on, Plane};
use super::locomotive::{Report, LINK_M, SAME_CROSSING_M, SAME_LINE_DEG, SAME_LINE_M};
use crate::world::layers::Grid;

/// The reason a Locomotive line runs no trains: no federal row counts it and
/// it runs with no federal line in service, so only Locomotive's traffic
/// word says trains run (director, 2026-12-30, after Locomotive's 1.4.0
/// warned that much of its "verified" freight rests on an operator's
/// statement about its whole network).
pub const LOCOMOTIVE_ALONE: &str = "locomotive_traffic_alone";

/// Bring in what the federal layers know, from a `rail-road-export/1`
/// folder built from them (`rail-export-sample`):
///
/// - Its lines: where a federal line runs with a Locomotive track, the
///   federal traffic, usage and train counts win, and each disagreement of
///   traffic is listed.
/// - Its crossings: each is linked to the nearest Locomotive track within
///   60 m and replaces any Locomotive crossing at the same place. Only these
///   may block a road.
pub fn add_federal(into: &mut Export, federal: &Export, report: &mut Report) {
    let fed_grid = grid_of(&federal.segments);
    // Which federal line each track runs with, and the federal lines a
    // track calls heritage: every track of such a line is heritage too, so
    // a spur beside a heritage line that takes the federal traffic runs no
    // trains either.
    let mut runs_with: Vec<(usize, usize)> = Vec::new();
    // Tracks the federal layer speaks for: a federal line in service runs
    // with it (the class count, assumed, where no row counts the line), or
    // a federal row on it counts trains.
    let mut federal_basis: HashSet<usize> = HashSet::new();
    let mut heritage_lines: HashMap<usize, String> = HashMap::new();
    for (si, seg) in into.segments.iter_mut().enumerate() {
        let Some(fi) = same_line(seg, federal, &fed_grid) else {
            continue;
        };
        runs_with.push((si, fi));
        if federal.segments[fi].traffic.carries_trains() {
            federal_basis.insert(si);
        }
        if let Some(h) = &seg.heritage {
            heritage_lines.entry(fi).or_insert_with(|| h.clone());
        }
        let f = &federal.segments[fi];
        report.federal_lines += 1;
        // A federal line is a corridor's centre; a track the map calls out
        // of use beside it is an old track of that corridor, not the line.
        let keep_ours = seg.traffic == Traffic::OutOfUse;
        if f.traffic != seg.traffic {
            report.traffic_disagrees.push((
                seg.id.clone(),
                seg.traffic.name().to_string(),
                f.traffic.name().to_string(),
                f.id.clone(),
                if keep_ours {
                    "kept: the track is out of use"
                } else {
                    "federal"
                },
            ));
        }
        if keep_ours {
            continue;
        }
        seg.traffic = f.traffic;
        seg.traffic_kind = f.traffic_kind;
        seg.usage = f.usage;
        seg.tracks = seg.tracks.max(f.tracks);
        if f.trains_per_day.is_some() {
            seg.trains_per_day = f.trains_per_day.clone();
        }
        if seg.operator.is_none() {
            seg.operator = f.operator.clone();
        }
    }
    for (si, fi) in runs_with {
        let seg = &mut into.segments[si];
        if seg.heritage.is_none() {
            seg.heritage = heritage_lines.get(&fi).cloned();
        }
    }

    let grid = grid_of(&into.segments);
    let links: Vec<Option<(f64, usize)>> = federal
        .crossings
        .iter()
        .map(|c| nearest(&into.segments, &grid, c.lat, c.lon))
        .collect();
    let mut added: Vec<Crossing> = Vec::new();
    // Outside the squares the map export holds whole, the federal records
    // stand on their own lines, as in a federal-only run.
    let covered = into.covered.clone();
    let inside = |lat: f64, lon: f64| {
        covered.is_empty() || covered.contains(&(lat.floor() as i32, lon.floor() as i32))
    };
    let mut outside: Vec<Crossing> = Vec::new();
    for (c, link) in federal.crossings.iter().zip(links) {
        if !inside(c.lat, c.lon) {
            outside.push(c.clone());
            continue;
        }
        let Some((_, si)) = link.filter(|(d, _)| *d <= LINK_M) else {
            report.federal_unlinked += 1;
            continue;
        };
        report.federal_linked += 1;
        let mut c = c.clone();
        c.segment = into.segments[si].id.clone();
        let fed_trains = c
            .trains_per_day
            .as_ref()
            .is_some_and(|t| t.day.unwrap_or(0.0) + t.night.unwrap_or(0.0) > 0.0);
        if fed_trains {
            federal_basis.insert(si);
        }
        let seg = &mut into.segments[si];
        if c.position == Position::AtGrade && fed_trains && seg.traffic == Traffic::Uncertain {
            seg.traffic = Traffic::Freight;
            seg.traffic_kind = Confidence::Derived;
            report.raised_by_federal += 1;
        }
        if let Some(t) = c.main_tracks.filter(|&t| t > 0) {
            seg.tracks = seg.tracks.max(t);
        }
        added.push(c);
    }
    // What the inventory says at each "level" record found on a structure.
    for (_, _, lat, lon) in &report.level_on_structure {
        let plane = Plane::around(&[(*lat, *lon)]);
        let here = plane.xy(*lat, *lon);
        let word = federal
            .crossings
            .iter()
            .map(|f| (dist(here, plane.xy(f.lat, f.lon)), f.position.name()))
            .filter(|(d, _)| *d <= LINK_M)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or("no federal record", |(_, w)| w);
        *report
            .level_on_structure_federal
            .entry(word.to_string())
            .or_default() += 1;
    }
    // Each federal row's own level crossing in the map: by the DOT number
    // in the map's tags where one is mapped, else the nearest level record
    // within SAME_CROSSING_M. The pair is the crossing's two sources.
    let level: Vec<usize> = (0..into.crossings.len())
        .filter(|&i| {
            into.crossings[i].position == Position::AtGrade && into.crossings[i].map.is_some()
        })
        .collect();
    let by_dot: HashMap<&str, usize> = level
        .iter()
        .filter_map(|&i| Some((into.crossings[i].ids.fra.as_deref()?, i)))
        .collect();
    let mut linked: HashSet<String> = HashSet::new();
    for fc in added.iter_mut() {
        let dot = fc.id.strip_prefix("fra:").unwrap_or_default();
        let plane = Plane::around(&[(fc.lat, fc.lon)]);
        let here = plane.xy(fc.lat, fc.lon);
        let (hit, by_number) = match by_dot.get(dot) {
            Some(&i) => (Some(i), true),
            None => (
                level
                    .iter()
                    .map(|&i| {
                        let l = &into.crossings[i];
                        (dist(here, plane.xy(l.lat, l.lon)), i)
                    })
                    .filter(|(d, _)| *d <= SAME_CROSSING_M)
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, i)| i),
                false,
            ),
        };
        let Some(i) = hit else {
            continue;
        };
        let mut side = into.crossings[i].map.clone().unwrap_or_default();
        side.by_number = by_number;
        if by_number {
            report.linked_by_number += 1;
        } else {
            report.linked_by_place += 1;
        }
        let ours = federal_warning(fc);
        if let Some(w) = side.warning.filter(|w| *w != ours) {
            report
                .warning_disagrees
                .push((fc.id.clone(), side.id.clone(), ours.into(), w.into()));
        }
        linked.insert(side.id.clone());
        // The map's level crossing is on a heritage track: the federal row
        // is that track's crossing, whatever carrying track lies nearer.
        let theirs = &into.crossings[i].segment;
        if let Some(&ti) = into.segment_index.get(theirs) {
            if into.segments[ti].heritage.is_some() {
                fc.segment = theirs.clone();
            }
        }
        // The map's level crossing's own track is the row's track too.
        let counts = fc
            .trains_per_day
            .as_ref()
            .is_some_and(|t| t.day.unwrap_or(0.0) + t.night.unwrap_or(0.0) > 0.0);
        if let Some(&ti) = into.segment_index.get(&into.crossings[i].segment) {
            if counts {
                federal_basis.insert(ti);
            }
        }
        fc.map = Some(side);
    }
    // A track the federal layer does not speak for runs no trains on
    // Locomotive's word alone.
    for (si, seg) in into.segments.iter_mut().enumerate() {
        if !federal_basis.contains(&si) && seg.traffic.carries_trains() && seg.heritage.is_none() {
            seg.heritage = Some(LOCOMOTIVE_ALONE.to_string());
            report.locomotive_alone += 1;
        }
    }
    let before = into.crossings.len();
    // A federal record replaces a Locomotive level record at its place;
    // a Locomotive separation record stays, to be judged against it.
    into.crossings.retain(|lc| {
        if lc.position != Position::AtGrade {
            return true;
        }
        if linked.contains(&lc.id) {
            return false;
        }
        let plane = Plane::around(&[(lc.lat, lc.lon)]);
        let here = plane.xy(lc.lat, lc.lon);
        !added
            .iter()
            .any(|fc| dist(here, plane.xy(fc.lat, fc.lon)) <= SAME_CROSSING_M)
    });
    report.federal_replaced = before - into.crossings.len();
    into.crossings.extend(added);
    if !into.covered.is_empty() {
        for s in &federal.segments {
            let mid = s.line[s.line.len() / 2];
            if into.covers(mid[0], mid[1]) || into.segment_index.contains_key(&s.id) {
                continue;
            }
            into.segment_index.insert(s.id.clone(), into.segments.len());
            into.segments.push(s.clone());
            report.federal_outside_segments += 1;
        }
        // A crossing whose own line lies inside is linked to the map's
        // track near it instead, or left out.
        let grid = grid_of(&into.segments);
        for mut c in outside {
            if !into.segment_index.contains_key(&c.segment) {
                match nearest(&into.segments, &grid, c.lat, c.lon) {
                    Some((d, si)) if d <= LINK_M => c.segment = into.segments[si].id.clone(),
                    _ => {
                        report.federal_unlinked += 1;
                        continue;
                    }
                }
            }
            report.federal_outside_crossings += 1;
            into.crossings.push(c);
        }
        for r in &federal.regions {
            if !into.regions.contains(r) {
                into.regions.push(r.clone());
            }
        }
    }
    into.crossings.sort_by(|a, b| a.id.cmp(&b.id));
}

/// A federal row's warning in the words of [`loco_v13::warning_level`].
fn federal_warning(c: &Crossing) -> &'static str {
    let has = |w: &str| c.warning.iter().any(|x| x == w);
    if has("gates") {
        "gates"
    } else if has("lights") || has("bell") {
        "lights"
    } else {
        "passive"
    }
}

fn grid_of(segments: &[Segment]) -> Grid {
    let mut grid = Grid::new(0.01);
    for (i, s) in segments.iter().enumerate() {
        let pts: Vec<(f64, f64)> = s.line.iter().map(|p| (p[0], p[1])).collect();
        grid.insert_line(&pts, i as u32);
    }
    grid
}

/// The segment a point belongs to: `(metres, index)`. A track trains run
/// on within [`LINK_M`] wins over a nearer one out of use, so a federal
/// record on a main line is not linked to an old track beside it; with no
/// running track in reach, the nearest track of any kind.
fn nearest(segments: &[Segment], grid: &Grid, lat: f64, lon: f64) -> Option<(f64, usize)> {
    let plane = Plane::around(&[(lat, lon)]);
    let p = plane.xy(lat, lon);
    let all: Vec<(f64, usize)> = grid
        .along(&[(lat, lon), (lat, lon)], 1)
        .into_iter()
        .map(|i| {
            let xy: Vec<(f64, f64)> = segments[i as usize]
                .line
                .iter()
                .map(|q| plane.xy(q[0], q[1]))
                .collect();
            (nearest_on(&xy, p).0, i as usize)
        })
        .collect();
    let by = |a: &&(f64, usize), b: &&(f64, usize)| a.0.total_cmp(&b.0);
    all.iter()
        .filter(|(d, i)| *d <= LINK_M && segments[*i].traffic.carries_trains())
        .min_by(by)
        .or_else(|| all.iter().min_by(by))
        .copied()
}

/// The federal line that runs with a track: the one nearest most of the
/// track's points, within [`SAME_LINE_M`] and [`SAME_LINE_DEG`].
fn same_line(seg: &Segment, federal: &Export, grid: &Grid) -> Option<usize> {
    let pts: Vec<(f64, f64)> = seg.line.iter().map(|p| (p[0], p[1])).collect();
    let plane = Plane::around(&pts);
    let xy: Vec<(f64, f64)> = pts.iter().map(|p| plane.xy(p.0, p.1)).collect();
    let cands = grid.along(&pts, 0);
    if cands.is_empty() {
        return None;
    }
    let lines: Vec<(usize, Vec<(f64, f64)>)> = cands
        .iter()
        .map(|&i| {
            let f = &federal.segments[i as usize];
            (
                i as usize,
                f.line.iter().map(|q| plane.xy(q[0], q[1])).collect(),
            )
        })
        .collect();
    let mut votes: HashMap<usize, usize> = HashMap::new();
    let mut asked = 0usize;
    for k in 0..xy.len().saturating_sub(1) {
        let (a, b) = (xy[k], xy[k + 1]);
        if dist(a, b) < 1.0 {
            continue;
        }
        asked += 1;
        let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let ours = heading(a, b);
        let best = lines
            .iter()
            .filter(|(_, l)| l.len() >= 2)
            .filter_map(|(i, l)| {
                let (d, j, _, _) = nearest_on(l, mid);
                let angle = crossing_angle(ours, heading(l[j], l[j + 1]));
                (d <= SAME_LINE_M && !(SAME_LINE_DEG..=180.0 - SAME_LINE_DEG).contains(&angle))
                    .then_some((d, *i))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, i)) = best {
            *votes.entry(i).or_default() += 1;
        }
    }
    votes
        .into_iter()
        .filter(|(_, n)| 2 * n > asked)
        .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
        .map(|(i, _)| i)
}
