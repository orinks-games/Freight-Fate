//! Stretches where a line with trains runs beside the road.

use std::collections::HashMap;

use super::export::{Access, Position, Usage};
use super::geom::{crossing_angle, heading, nearest_on};
use super::matching::*;

fn median(v: &mut [f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// Stretches where a line with trains runs beside the road.
pub(super) fn beside(
    index: &Index,
    road: &Road,
    seg_lines: &HashMap<usize, Vec<(f64, f64)>>,
    own: &[(usize, f64)],
) -> Vec<BesideOut> {
    let export = index.export;
    let total = road.route.total_mi();
    // Sorted, so a tie between two equally near lines always goes the same
    // way: the map's order, not the hash map's, picks the line.
    let mut usable: Vec<usize> = seg_lines
        .keys()
        .copied()
        .filter(|&i| {
            let s = &export.segments[i];
            s.traffic.carries_trains() && matches!(s.usage, Usage::Main | Usage::Branch)
        })
        .collect();
    usable.sort_unstable();
    if usable.is_empty() {
        return Vec::new();
    }
    // One sample: the nearest usable line, its distance and side.
    struct Hit {
        mile: f64,
        seg: usize,
        key: String,
        off: f64,
        left: bool,
        /// Parallel tracks within [`TRACK_GROUP_M`] of the nearest.
        tracks: u32,
        foot: (f64, f64),
    }
    let steps = (total / SAMPLE_MI).floor() as usize;
    let mut hits: Vec<Option<Hit>> = Vec::with_capacity(steps + 1);
    let mut piece = 0usize;
    for k in 0..=steps {
        let mile = k as f64 * SAMPLE_MI;
        let cum = &road.route.cum_mi;
        while piece + 2 < cum.len() && cum[piece + 1] < mile {
            piece += 1;
        }
        let (a, b) = (road.xy[piece], road.xy[piece + 1]);
        let span = cum[piece + 1] - cum[piece];
        let t = if span > 0.0 {
            ((mile - cum[piece]) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let p = (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1));
        let mut best: Option<(f64, usize, (f64, f64))> = None;
        let mut near: Vec<f64> = Vec::new();
        let road_heading = heading(a, b);
        for &si in &usable {
            let line = &seg_lines[&si];
            let (d, i, t, foot) = nearest_on(line, p);
            if d > BESIDE_MAX_M || line.len() < 2 {
                continue;
            }
            // Nearest at the line's very end means the track lies ahead or
            // behind, not beside.
            let at_end = (i == 0 && t <= 0.0) || (i + 2 == line.len() && t >= 1.0);
            if at_end && d > TRACK_GROUP_M {
                continue;
            }
            // Beside means running with the road, not across it.
            let angle = crossing_angle(road_heading, heading(line[i], line[i + 1]));
            if (PARALLEL_MAX_DEG..=180.0 - PARALLEL_MAX_DEG).contains(&angle) {
                continue;
            }
            near.push(d);
            if best.is_none_or(|(bd, _, _)| d < bd) {
                best = Some((d, si, foot));
            }
        }
        hits.push(best.map(|(off, seg, foot)| {
            // Two pieces of one track meet at the same distance: count a
            // track only where it is more than 2 m from the last.
            let mut ds: Vec<f64> = near
                .iter()
                .copied()
                .filter(|&d| d - off <= TRACK_GROUP_M)
                .collect();
            ds.sort_by(f64::total_cmp);
            let mut tracks = 0u32;
            let mut prev = f64::NEG_INFINITY;
            for d in ds {
                if d - prev > 2.0 {
                    tracks += 1;
                    prev = d;
                }
            }
            let dir = (b.0 - a.0, b.1 - a.1);
            let to = (foot.0 - p.0, foot.1 - p.1);
            Hit {
                mile,
                seg,
                key: line_key(&export.segments[seg]),
                off,
                left: dir.0 * to.1 - dir.1 * to.0 > 0.0,
                tracks,
                foot,
            }
        }));
    }
    // Runs of one line on one side; a two-sample gap is bridged. A sample
    // on another track of the same corridor (within TRACK_GROUP_M of the
    // last sample's distance) continues the run.
    let mut out = Vec::new();
    let mut k = 0;
    while k < hits.len() {
        let Some(h0) = &hits[k] else {
            k += 1;
            continue;
        };
        let left = h0.left;
        let mut keys: Vec<&str> = vec![h0.key.as_str()];
        let mut members: Vec<&Hit> = vec![h0];
        let mut last = k;
        let mut j = k + 1;
        while j < hits.len() && j - last <= 3 {
            if let Some(h) = &hits[j] {
                let prev = members[members.len() - 1];
                let same =
                    keys.contains(&h.key.as_str()) || (h.off - prev.off).abs() <= TRACK_GROUP_M;
                if same && h.left == left {
                    if !keys.contains(&h.key.as_str()) {
                        keys.push(h.key.as_str());
                    }
                    members.push(h);
                    last = j;
                }
            }
            j += 1;
        }
        k = last + 1;
        let from_mi = members[0].mile;
        let to_mi = members[members.len() - 1].mile;
        if to_mi - from_mi < BESIDE_MIN_MI {
            continue;
        }
        let mut offs: Vec<f64> = members.iter().map(|h| h.off).collect();
        let offset_m = median(&mut offs);
        let mut count: HashMap<usize, usize> = HashMap::new();
        for h in &members {
            *count.entry(h.seg).or_default() += 1;
        }
        let main_seg = count
            .iter()
            .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)))
            .map(|(s, _)| *s)
            .unwrap_or(members[0].seg);
        let seg = &export.segments[main_seg];
        let mut line = line_facts(seg, None);
        let mid = members[members.len() / 2].foot;
        line.probe = road.plane.latlon(mid.0, mid.1);
        let mut counted: Vec<f64> = members.iter().map(|h| f64::from(h.tracks)).collect();
        line.tracks = line.tracks.max(median(&mut counted) as u32);
        // Public crossings at grade on this line, level with the stretch.
        let mut sides: Vec<SideOut> = Vec::new();
        let mut segs_in_run: Vec<usize> = count.keys().copied().collect();
        segs_in_run.sort_unstable();
        for &si in seg_lines.keys() {
            if !keys.contains(&line_key(&export.segments[si]).as_str()) {
                continue;
            }
            let Some(list) = index.by_segment.get(export.segments[si].id.as_str()) else {
                continue;
            };
            for &ci in list {
                let c = &export.crossings[ci];
                if c.position != Position::AtGrade || c.access != Access::Public {
                    continue;
                }
                if own.iter().any(|(o, _)| *o == ci) {
                    continue;
                }
                let (off_m, mile, _) = road.project(road.plane.xy(c.lat, c.lon));
                if off_m > SIDE_CROSSING_MAX_M || mile < from_mi || mile > to_mi {
                    continue;
                }
                sides.push(SideOut {
                    at_mi: (mile * 100.0).round() / 100.0,
                    id: c.id.clone(),
                    warning: warning_of(c),
                    horn: horn_of(c),
                });
            }
        }
        sides.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi).then(a.id.cmp(&b.id)));
        sides.dedup_by(|a, b| a.id == b.id);
        out.push(BesideOut {
            from_mi: (from_mi * 100.0).round() / 100.0,
            to_mi: (to_mi * 100.0).round() / 100.0,
            left,
            offset_ft: (offset_m / 0.3048).round(),
            line,
            side_crossings: sides,
        });
    }
    out
}
