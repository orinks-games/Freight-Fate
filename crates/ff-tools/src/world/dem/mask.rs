//! Bridges and tunnels: where the ground is not the road.
//!
//! An elevation model reads the valley floor under a bridge and the
//! mountain over a tunnel. The OpenStreetMap ways tagged `bridge` or
//! `tunnel` (any value but `no`; avalanche sheds included) mark those
//! stretches, and a reading on one is replaced by the straight line
//! between the readings either side, which is what a deck or a bore does.
//! A point is on a structure when a structure way runs within
//! [`NEAR_M`] of it in the road's own direction (within [`HEADING_DEG`]),
//! so an overpass crossing the road does not mask it.

use std::path::PathBuf;

use super::super::layers::features::{self, Select};
use super::super::layers::Grid;
use super::super::osm::geo::{haversine_m, seg_dist_m};
use crate::util::Result;

/// How far from a structure way a road point still counts as on it: half
/// a carriageway pair plus the archive's quantization.
pub const NEAR_M: f64 = 25.0;
/// How far the structure's direction may differ from the road's.
pub const HEADING_DEG: f64 = 30.0;
const ROAD_CLASSES: &[&str] = &[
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
    "unclassified",
    "residential",
];

pub struct Structures {
    /// `(lat, lon)` lines, and whether each is a tunnel.
    lines: Vec<(Vec<(f64, f64)>, bool)>,
    grid: Grid,
}

fn is_structure(t: &[(&str, &str)]) -> bool {
    let get = |k: &str| t.iter().find(|(key, _)| *key == k).map(|(_, v)| *v);
    let road = get("highway").is_some_and(|h| ROAD_CLASSES.contains(&h));
    let on = |k: &str| get(k).is_some_and(|v| v != "no");
    road && (on("bridge") || on("tunnel"))
}

impl Structures {
    pub fn read(pbfs: &[PathBuf]) -> Result<Self> {
        let select = Select {
            node: None,
            way: Some(&is_structure),
            relation: None,
        };
        let found = features::read(pbfs, &select)?;
        Ok(Self::from_lines(
            found
                .ways
                .into_iter()
                .map(|w| {
                    let tunnel = features::tag(&w.tags, "tunnel").is_some_and(|v| v != "no");
                    (w.coords, tunnel)
                })
                .collect(),
        ))
    }

    pub fn from_lines(lines: Vec<(Vec<(f64, f64)>, bool)>) -> Self {
        let mut grid = Grid::new(0.01);
        for (i, (coords, _)) in lines.iter().enumerate() {
            grid.insert_line(coords, i as u32);
        }
        Self { lines, grid }
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    /// For each `(lat, lon)` road point: 1 on a bridge, 2 in a tunnel, 0
    /// on the ground.
    pub fn mask(&self, road: &[(f64, f64)]) -> Vec<u8> {
        let mut out = vec![0u8; road.len()];
        if self.grid.along(road, 1).is_empty() {
            return out;
        }
        for (i, &(lat, lon)) in road.iter().enumerate() {
            let near = self.grid.along(&[(lat, lon), (lat, lon)], 1);
            let a = road[i.saturating_sub(1)];
            let b = road[(i + 1).min(road.len() - 1)];
            let road_heading = heading(a, b);
            let coslat = lat.to_radians().cos();
            for &k in &near {
                let (coords, tunnel) = &self.lines[k as usize];
                let hit = coords.windows(2).any(|s| {
                    seg_dist_m(lat, lon, s[0], s[1], coslat) <= NEAR_M
                        && haversine_m(s[0].0, s[0].1, s[1].0, s[1].1) > 0.5
                        && axis_diff(heading(s[0], s[1]), road_heading) <= HEADING_DEG
                });
                if hit {
                    out[i] = if *tunnel { 2 } else { 1 };
                    break;
                }
            }
        }
        out
    }
}

/// Compass bearing of the step `a` to `b`, `(lat, lon)` points.
pub(super) fn heading(a: (f64, f64), b: (f64, f64)) -> f64 {
    let dx = (b.1 - a.1) * a.0.to_radians().cos();
    let dy = b.0 - a.0;
    dx.atan2(dy).to_degrees()
}

/// The angle between two lines, ignoring which way each runs (0 to 90).
pub(super) fn axis_diff(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(180.0);
    d.min(180.0 - d)
}

/// Heights with every structure reading replaced by the straight line
/// between the ground readings either side, by distance along the road.
pub fn bridge_over(heights: &[f64], mask: &[u8], cum_m: &[f64]) -> Vec<f64> {
    let mut out = heights.to_vec();
    let n = heights.len();
    let mut i = 0;
    while i < n {
        if mask[i] == 0 {
            i += 1;
            continue;
        }
        let start = i;
        while i < n && mask[i] != 0 {
            i += 1;
        }
        let before = start.checked_sub(1);
        let after = (i < n).then_some(i);
        for k in start..i {
            out[k] = match (before, after) {
                (Some(a), Some(b)) => {
                    let t = (cum_m[k] - cum_m[a]) / (cum_m[b] - cum_m[a]).max(1e-9);
                    heights[a] + t * (heights[b] - heights[a])
                }
                (Some(a), None) => heights[a],
                (None, Some(b)) => heights[b],
                (None, None) => heights[k],
            };
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bridge_along_the_road_masks_it_and_an_overpass_does_not() {
        // Road runs north along lon -100; a bridge along it from 45.000 to
        // 45.002, an overpass crossing east-west at 45.005.
        let road: Vec<(f64, f64)> = (0..=10)
            .map(|i| (45.0 + i as f64 * 0.001, -100.0))
            .collect();
        let s = Structures::from_lines(vec![
            (vec![(45.0, -100.0), (45.002, -100.0)], false),
            (vec![(45.005, -100.001), (45.005, -99.999)], false),
        ]);
        let m = s.mask(&road);
        assert_eq!(&m[..4], &[1, 1, 1, 0]);
        assert_eq!(m[5], 0);
    }

    #[test]
    fn a_masked_dip_becomes_a_straight_deck() {
        let h = [100.0, 100.0, 20.0, 20.0, 110.0, 110.0];
        let mask = [0, 0, 1, 1, 0, 0];
        let cum = [0.0, 10.0, 20.0, 30.0, 40.0, 50.0];
        let out = bridge_over(&h, &mask, &cum);
        let want = [100.0, 100.0, 103.333, 106.667, 110.0, 110.0];
        assert!(
            out.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.01),
            "{out:?}"
        );
    }
}
