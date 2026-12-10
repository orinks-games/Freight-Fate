//! Where a leg's road is over a water area, and whether it goes shore to
//! shore or only grazes one shore.
//!
//! The road is sampled every [`STEP_M`] metres. A sample is over an area
//! when it lies inside an odd number of the area's rings (even-odd, so an
//! island ring inside a lake is land). Consecutive samples over the area
//! make a run.
//!
//! The shore test: where the run enters and leaves the water, find the
//! nearest point on the area's outline, and measure the shorter way round
//! the outline between the two. A road that crosses a lake enters on one
//! shore and leaves on the other, so the way round is far longer than the
//! road over the water. A road that runs along a shore, and clips the
//! mapped edge, enters and leaves on the same stretch of shore, so the way
//! round is about as long as the run. [`ShoreRun::shore_ratio`] is the way
//! round over the run; entering on one ring and leaving on another (a lake
//! and its island) is a crossing, and reads as infinite.

use super::super::landmarks::Ring;
use crate::world::osm::geo::{haversine_m, M_PER_MI};

/// Sample spacing along the road.
pub const STEP_M: f64 = 20.0;

/// One water area's outline.
pub struct Area {
    pub rings: Vec<Vec<(f64, f64)>>,
    banded: Vec<Ring>,
    /// Cumulative metres along each ring, vertex by vertex.
    ring_cum: Vec<Vec<f64>>,
    pub bounds: (f64, f64, f64, f64),
}

impl Area {
    pub fn new(rings: Vec<Vec<(f64, f64)>>) -> Self {
        let rings: Vec<Vec<(f64, f64)>> = rings.into_iter().filter(|r| r.len() >= 4).collect();
        let banded: Vec<Ring> = rings.iter().map(|r| Ring::new(r)).collect();
        let mut bounds = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for r in &banded {
            let b = r.bounds();
            bounds = (
                bounds.0.min(b.0),
                bounds.1.min(b.1),
                bounds.2.max(b.2),
                bounds.3.max(b.3),
            );
        }
        let ring_cum = rings
            .iter()
            .map(|r| {
                let mut cum = Vec::with_capacity(r.len());
                let mut total = 0.0;
                cum.push(0.0);
                for w in r.windows(2) {
                    total += haversine_m(w[0].0, w[0].1, w[1].0, w[1].1);
                    cum.push(total);
                }
                cum
            })
            .collect();
        Self {
            rings,
            banded,
            ring_cum,
            bounds,
        }
    }

    /// The rings' area, in square degrees of latitude with longitude
    /// scaled to it: for ranking areas against each other, not a survey.
    pub fn size(&self) -> f64 {
        self.rings
            .iter()
            .map(|r| {
                let k = r[0].0.to_radians().cos();
                let twice: f64 = r
                    .windows(2)
                    .map(|w| (w[0].1 * k) * w[1].0 - (w[1].1 * k) * w[0].0)
                    .sum();
                (twice / 2.0).abs()
            })
            .sum()
    }

    pub fn is_empty(&self) -> bool {
        self.rings.is_empty()
    }

    pub fn contains(&self, lat: f64, lon: f64) -> bool {
        let b = self.bounds;
        if lat < b.0 || lat > b.2 || lon < b.1 || lon > b.3 {
            return false;
        }
        self.banded.iter().filter(|r| r.contains(lat, lon)).count() % 2 == 1
    }

    /// The ring, and the metres along it, of the outline point nearest
    /// `(lat, lon)`.
    pub fn nearest_on_outline(&self, lat: f64, lon: f64) -> (usize, f64) {
        let coslat = lat.to_radians().cos();
        let mut best = (f64::INFINITY, 0usize, 0.0);
        for (ri, ring) in self.rings.iter().enumerate() {
            for (i, w) in ring.windows(2).enumerate() {
                let (a, b) = (w[0], w[1]);
                // Equirectangular metres around the point.
                let to_xy =
                    |p: (f64, f64)| ((p.1 - lon) * coslat * 111_320.0, (p.0 - lat) * 110_540.0);
                let (ax, ay) = to_xy(a);
                let (bx, by) = to_xy(b);
                let (dx, dy) = (bx - ax, by - ay);
                let len2 = dx * dx + dy * dy;
                let t = if len2 == 0.0 {
                    0.0
                } else {
                    (-(ax * dx + ay * dy) / len2).clamp(0.0, 1.0)
                };
                let (qx, qy) = (ax + t * dx, ay + t * dy);
                let d = (qx * qx + qy * qy).sqrt();
                if d < best.0 {
                    let along = self.ring_cum[ri][i]
                        + t * (self.ring_cum[ri][i + 1] - self.ring_cum[ri][i]);
                    best = (d, ri, along);
                }
            }
        }
        (best.1, best.2)
    }

    /// The shorter way round the outline between two outline points, in
    /// metres; infinite when they lie on different rings.
    pub fn way_round(&self, a: (usize, f64), b: (usize, f64)) -> f64 {
        if a.0 != b.0 {
            return f64::INFINITY;
        }
        let total = self.ring_cum[a.0].last().copied().unwrap_or(0.0);
        let d = (a.1 - b.1).abs();
        d.min(total - d)
    }
}

/// One road sample: leg mile and position.
#[derive(Debug, Clone, Copy)]
pub struct Sample {
    pub mi: f64,
    pub lat: f64,
    pub lon: f64,
}

/// The road sampled every [`STEP_M`], with each sample's route segment.
pub fn sample_route(points: &[(f64, f64)], cum_mi: &[f64]) -> Vec<Sample> {
    let mut out = Vec::new();
    for i in 1..points.len() {
        let (a, b) = (points[i - 1], points[i]);
        let seg_m = haversine_m(a.0, a.1, b.0, b.1);
        let steps = ((seg_m / STEP_M).ceil() as usize).max(1);
        for s in 0..steps {
            let t = s as f64 / steps as f64;
            out.push(Sample {
                mi: cum_mi[i - 1] + t * (cum_mi[i] - cum_mi[i - 1]),
                lat: a.0 + t * (b.0 - a.0),
                lon: a.1 + t * (b.1 - a.1),
            });
        }
    }
    if let (Some(&p), Some(&m)) = (points.last(), cum_mi.last()) {
        out.push(Sample {
            mi: m,
            lat: p.0,
            lon: p.1,
        });
    }
    out
}

/// A stretch of road over one area.
#[derive(Debug, Clone, Copy)]
pub struct ShoreRun {
    pub from_mi: f64,
    pub to_mi: f64,
    pub enter: (f64, f64),
    /// The way round the outline between where the road enters and leaves,
    /// over the road's length on the water.
    pub shore_ratio: f64,
}

/// Every run of `samples` over `area`, in mile order. Runs of the same area
/// closer than `merge_gap_mi` (a causeway's island, a pier) are one run.
pub fn runs_over(area: &Area, samples: &[Sample], merge_gap_mi: f64) -> Vec<ShoreRun> {
    let b = area.bounds;
    let pad = 0.001;
    let mut raw: Vec<(usize, usize)> = Vec::new();
    let mut open: Option<usize> = None;
    for (i, s) in samples.iter().enumerate() {
        let maybe =
            s.lat >= b.0 - pad && s.lat <= b.2 + pad && s.lon >= b.1 - pad && s.lon <= b.3 + pad;
        let inside = maybe && area.contains(s.lat, s.lon);
        match (inside, open) {
            (true, None) => open = Some(i),
            (false, Some(start)) => {
                raw.push((start, i - 1));
                open = None;
            }
            _ => {}
        }
    }
    if let Some(start) = open {
        raw.push((start, samples.len() - 1));
    }
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for r in raw {
        if let Some(last) = merged.last_mut() {
            if samples[r.0].mi - samples[last.1].mi <= merge_gap_mi {
                last.1 = r.1;
                continue;
            }
        }
        merged.push(r);
    }
    merged
        .into_iter()
        .map(|(a, z)| {
            // The shore lies half a step outside the first and last samples.
            let half = STEP_M / 2.0 / M_PER_MI;
            let from_mi = (samples[a].mi - half).max(0.0);
            let to_mi = samples[z].mi + if z + 1 < samples.len() { half } else { 0.0 };
            let (ea, za) = (samples[a], samples[z]);
            let len_m = (to_mi - from_mi) * M_PER_MI;
            let enter = area.nearest_on_outline(ea.lat, ea.lon);
            let leave = area.nearest_on_outline(za.lat, za.lon);
            let shore_ratio = area.way_round(enter, leave) / len_m.max(1.0);
            ShoreRun {
                from_mi,
                to_mi,
                enter: (ea.lat, ea.lon),
                shore_ratio,
            }
        })
        .collect()
}

/// How far to each side of the road the wet test looks.
pub const SIDE_M: f64 = 60.0;

/// The share of samples from `from_mi` to `to_mi` with water on both sides:
/// the points [`SIDE_M`] left and right of the road each lie inside one of
/// `areas`. A road over a lake, or on a causeway across it, has water on
/// both sides; a road along the shore has land on one. This holds where
/// the outline cannot: a bay closed off along the bridge itself (the road
/// then runs along the outline, with the bay on one side and the next
/// water on the other).
pub fn both_sides_wet(areas: &[&Area], samples: &[Sample], from_mi: f64, to_mi: f64) -> f64 {
    let wet = |lat: f64, lon: f64| areas.iter().any(|a| a.contains(lat, lon));
    let (mut yes, mut all) = (0usize, 0usize);
    for k in 0..samples.len() {
        let s = samples[k];
        if s.mi < from_mi || s.mi > to_mi {
            continue;
        }
        let a = samples[k.saturating_sub(1)];
        let b = samples[(k + 1).min(samples.len() - 1)];
        let coslat = s.lat.to_radians().cos();
        let (dx, dy) = (
            (b.lon - a.lon) * coslat * 111_320.0,
            (b.lat - a.lat) * 110_540.0,
        );
        let len = (dx * dx + dy * dy).sqrt();
        if len == 0.0 {
            continue;
        }
        // Unit normal, back to degrees.
        let (nx, ny) = (-dy / len * SIDE_M, dx / len * SIDE_M);
        let (dlon, dlat) = (nx / (coslat * 111_320.0), ny / 110_540.0);
        all += 1;
        if wet(s.lat + dlat, s.lon + dlon) && wet(s.lat - dlat, s.lon - dlon) {
            yes += 1;
        }
    }
    if all == 0 {
        0.0
    } else {
        yes as f64 / all as f64
    }
}

/// Where the road crosses a line, every time: leg miles and position.
pub fn line_crossings(
    points: &[(f64, f64)],
    cum_mi: &[f64],
    line: &[(f64, f64)],
) -> Vec<(f64, f64, f64)> {
    let mut out = Vec::new();
    for j in 1..line.len() {
        let ((cy, cx), (dy, dx)) = (line[j - 1], line[j]);
        let (lo_y, hi_y) = (cy.min(dy), cy.max(dy));
        let (lo_x, hi_x) = (cx.min(dx), cx.max(dx));
        for i in 1..points.len() {
            let ((ay, ax), (by, bx)) = (points[i - 1], points[i]);
            if ay.max(by) < lo_y || ay.min(by) > hi_y || ax.max(bx) < lo_x || ax.min(bx) > hi_x {
                continue;
            }
            let (rx, ry) = (bx - ax, by - ay);
            let (sx, sy) = (dx - cx, dy - cy);
            let den = rx * sy - ry * sx;
            if den.abs() < 1e-12 {
                continue;
            }
            let (qx, qy) = (cx - ax, cy - ay);
            let t = (qx * sy - qy * sx) / den;
            let u = (qx * ry - qy * rx) / den;
            if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
                let at = cum_mi[i - 1] + t * (cum_mi[i] - cum_mi[i - 1]);
                out.push((at, ay + t * ry, ax + t * rx));
            }
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    // A line through a road vertex meets both segments there.
    out.dedup_by(|b, a| (b.0 - a.0).abs() < 0.001);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(lat0: f64, lon0: f64, lat1: f64, lon1: f64) -> Vec<(f64, f64)> {
        vec![
            (lat0, lon0),
            (lat0, lon1),
            (lat1, lon1),
            (lat1, lon0),
            (lat0, lon0),
        ]
    }

    fn road(lon: f64, lat0: f64, lat1: f64) -> (Vec<(f64, f64)>, Vec<f64>) {
        let pts: Vec<(f64, f64)> = (0..=100)
            .map(|i| (lat0 + (lat1 - lat0) * i as f64 / 100.0, lon))
            .collect();
        let mut cum = vec![0.0];
        for w in pts.windows(2) {
            let d = haversine_m(w[0].0, w[0].1, w[1].0, w[1].1) / M_PER_MI;
            cum.push(cum.last().unwrap() + d);
        }
        (pts, cum)
    }

    #[test]
    fn a_road_across_a_lake_is_shore_to_shore() {
        // A lake 0.1 degree tall and 0.2 wide; the road crosses it north-south.
        let lake = Area::new(vec![square(30.0, -90.1, 30.1, -89.9)]);
        let (pts, cum) = road(-90.0, 29.95, 30.15);
        let runs = runs_over(&lake, &sample_route(&pts, &cum), 0.5);
        assert_eq!(runs.len(), 1);
        let r = runs[0];
        assert!(
            (r.to_mi - r.from_mi - 6.9).abs() < 0.1,
            "{}",
            r.to_mi - r.from_mi
        );
        assert!(r.shore_ratio > 2.0, "{}", r.shore_ratio);
    }

    #[test]
    fn a_road_along_a_shore_only_grazes_it() {
        // The road runs north just inside the lake's west edge for a while:
        // the lake's outline bulges over it.
        let lake = Area::new(vec![vec![
            (30.0, -90.0),
            (30.0, -89.8),
            (30.1, -89.8),
            (30.1, -90.0),
            (30.06, -90.0),
            (30.05, -90.0006),
            (30.04, -90.0),
            (30.0, -90.0),
        ]]);
        let (pts, cum) = road(-90.0003, 29.95, 30.15);
        let runs = runs_over(&lake, &sample_route(&pts, &cum), 0.5);
        assert_eq!(runs.len(), 1);
        assert!(runs[0].shore_ratio < 1.5, "{}", runs[0].shore_ratio);
    }

    #[test]
    fn an_island_splits_the_water_and_the_gap_joins_it_again() {
        let lake = Area::new(vec![
            square(30.0, -90.1, 30.1, -89.9),
            square(30.04, -90.01, 30.05, -89.99),
        ]);
        let (pts, cum) = road(-90.0, 29.95, 30.15);
        let samples = sample_route(&pts, &cum);
        assert_eq!(runs_over(&lake, &samples, 0.1).len(), 2);
        let joined = runs_over(&lake, &samples, 1.0);
        assert_eq!(joined.len(), 1);
        assert!(joined[0].shore_ratio > 2.0);
    }

    #[test]
    fn every_crossing_of_a_line_is_found_in_mile_order() {
        let (pts, cum) = road(-90.0, 29.95, 30.15);
        let line = vec![(30.0, -90.1), (30.0, -89.9), (30.1, -89.9), (30.1, -90.1)];
        let hits = line_crossings(&pts, &cum, &line);
        assert_eq!(hits.len(), 2);
        assert!(hits[0].0 < hits[1].0);
    }
}
