//! Read heights on the leg's own road, not on its archived line.
//!
//! The archived road is a sparse line. Where it cuts the inside of a bend,
//! a point on it can sit 40 to 80 m off the pavement, on a valley wall or
//! in a gully, and the model reads that ground as a hump or a pit the road
//! never has. A lidar check of 27 such humps (brief 4, 2026-12-11) found
//! every artifact came this way. So each 0.1-mile point is moved to the
//! nearest point of the leg's own road in OpenStreetMap before it is read.
//!
//! "The leg's own road" is a way that carries one of the leg's route
//! numbers or highway names ([`leg_keys`], [`way_keys`]), runs within
//! [`HEADING_DEG`] of the leg's direction, and on a one-way carriageway runs
//! the leg's way. Ramps, service roads and a parallel route with another
//! number are not it. A point with no such way within the snap limit keeps
//! its archived place and is counted.

use std::collections::HashSet;
use std::path::PathBuf;

use super::super::layers::features::{self, Select};
use super::super::layers::Grid;
use super::super::osm::geo::EARTH_R_M;
use super::mask::{axis_diff, heading};
use crate::util::Result;

/// How far a road way's direction may differ from the leg's at a point.
pub const HEADING_DEG: f64 = 30.0;
/// How far the search looks for the road, before the snap limit is
/// applied: the calibration reads distances out to here.
pub const SEARCH_M: f64 = 500.0;

const ROAD_CLASSES: &[&str] = &[
    "motorway",
    "trunk",
    "primary",
    "secondary",
    "tertiary",
    "unclassified",
];

/// Route prefixes that are a county or regional road, never a highway.
const NOT_A_HIGHWAY: &[&str] = &["CR", "RR", "COUNTY", "REGIONAL", "RD"];

/// The route numbers (`#5`, `#QEW`) and highway names (`n:alaska highway`)
/// in a leg's `highway` text, such as "Hwy 97 / Cariboo Highway".
pub fn leg_keys(highway: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in highway.split('/').flat_map(|p| p.split(" and ")) {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        let mut num = None;
        for prefix in [
            "Hwy ",
            "Highway ",
            "Route ",
            "Trunk ",
            "Autoroute ",
            "A-",
            "SR ",
            "I-",
            "US ",
            "NY-",
            "AK-",
        ] {
            if let Some(rest) = p.strip_prefix(prefix) {
                num = Some(rest.trim());
                break;
            }
        }
        if num.is_none() {
            // Any other state or province prefix: "US-11", "ME 11", "M-25".
            num = p.split_once(['-', ' ']).and_then(|(head, rest)| {
                let rest = rest.trim();
                (head.len() <= 4
                    && head.chars().all(|c| c.is_ascii_uppercase())
                    && !NOT_A_HIGHWAY.contains(&head)
                    && rest.starts_with(|c: char| c.is_ascii_digit()))
                .then_some(rest)
            });
        }
        match num {
            Some(n) if n.chars().any(|c| c.is_ascii_digit()) => {
                out.push(format!("#{}", n.to_ascii_uppercase()));
            }
            _ if p.len() <= 4 && p.chars().all(|c| c.is_ascii_uppercase()) => {
                out.push(format!("#{p}"));
            }
            _ => out.push(format!("n:{}", p.to_lowercase())),
        }
    }
    out
}

/// The same keys for an OpenStreetMap way: each `ref` (with a province or
/// state prefix such as "BC 5", "A-20" or "CN 3" taken off) and each name.
pub fn way_keys(tags: &[(&str, &str)]) -> Vec<String> {
    let get = |k: &str| tags.iter().find(|(key, _)| *key == k).map(|(_, v)| *v);
    let mut out = Vec::new();
    for r in get("ref").into_iter().flat_map(|r| r.split(';')) {
        let parts: Vec<&str> = r.split([' ', '-']).filter(|s| !s.is_empty()).collect();
        let key = match parts.as_slice() {
            [one] => Some(one.to_ascii_uppercase()),
            [first, rest @ ..]
                if first.len() <= 4
                    && first.chars().all(|c| c.is_ascii_alphabetic())
                    && !NOT_A_HIGHWAY.contains(&first.to_ascii_uppercase().as_str()) =>
            {
                Some(rest.concat().to_ascii_uppercase())
            }
            _ => None,
        };
        if let Some(k) = key {
            out.push(format!("#{k}"));
        }
    }
    for k in ["name", "official_name", "alt_name", "name:en"] {
        for n in get(k).into_iter().flat_map(|n| n.split(';')) {
            out.push(format!("n:{}", n.trim().to_lowercase()));
        }
    }
    out
}

/// A way as read: `(lat, lon)` line, its keys, and its one-way sense.
pub type WayRow = (Vec<(f64, f64)>, Vec<String>, i8);

struct RoadWay {
    coords: Vec<(f64, f64)>,
    keys: Vec<String>,
    /// 1 one-way forward, -1 one-way backward, 0 both ways.
    oneway: i8,
}

/// The road ways the legs could be on.
pub struct Roads {
    ways: Vec<RoadWay>,
    grid: Grid,
}

/// Where one point was read.
#[derive(Debug, Clone, Copy)]
pub struct Snap {
    /// `(lat, lon)` on the road.
    pub at: (f64, f64),
    /// How far the archived point was from it.
    pub dist_m: f64,
}

impl Roads {
    /// The ways of the road classes whose ref or name is one of `wanted`.
    pub fn read(pbfs: &[PathBuf], wanted: &HashSet<String>) -> Result<Self> {
        // The reader's filter type is `'static`; one small set per run.
        let wanted: &'static HashSet<String> = Box::leak(Box::new(wanted.clone()));
        let keep = move |t: &[(&str, &str)]| {
            let road = t
                .iter()
                .any(|(k, v)| *k == "highway" && ROAD_CLASSES.contains(v));
            road && way_keys(t).iter().any(|k| wanted.contains(k))
        };
        let select = Select {
            node: None,
            way: Some(&keep),
            relation: None,
        };
        let found = features::read(pbfs, &select)?;
        Ok(Self::from_ways(
            found
                .ways
                .into_iter()
                .map(|w| {
                    let tags: Vec<(&str, &str)> = w
                        .tags
                        .iter()
                        .map(|(k, v)| (k.as_str(), v.as_str()))
                        .collect();
                    let oneway = match features::tag(&w.tags, "oneway") {
                        Some("yes" | "true" | "1") => 1,
                        Some("-1" | "reverse") => -1,
                        _ if features::tag(&w.tags, "highway") == Some("motorway") => 1,
                        _ => 0,
                    };
                    (w.coords, way_keys(&tags), oneway)
                })
                .collect(),
        ))
    }

    pub fn from_ways(ways: Vec<WayRow>) -> Self {
        let mut grid = Grid::new(0.01);
        let ways: Vec<RoadWay> = ways
            .into_iter()
            .map(|(coords, keys, oneway)| RoadWay {
                coords,
                keys,
                oneway,
            })
            .collect();
        for (i, w) in ways.iter().enumerate() {
            grid.insert_line(&w.coords, i as u32);
        }
        Self { ways, grid }
    }

    pub fn len(&self) -> usize {
        self.ways.len()
    }

    /// For each `(lat, lon)` point of a leg, the nearest point of the leg's
    /// own road within [`SEARCH_M`], or `None`. The caller applies the snap
    /// limit, so the same pass serves the calibration.
    pub fn nearest(&self, road: &[(f64, f64)], keys: &[String]) -> Vec<Option<Snap>> {
        let mut out = vec![None; road.len()];
        if road.len() < 2 || keys.is_empty() {
            return out;
        }
        let near = self.grid.along(road, 1);
        let mine: Vec<&RoadWay> = near
            .iter()
            .map(|&k| &self.ways[k as usize])
            .filter(|w| w.keys.iter().any(|k| keys.contains(k)))
            .collect();
        if mine.is_empty() {
            return out;
        }
        for (i, &(lat, lon)) in road.iter().enumerate() {
            let a = road[i.saturating_sub(1)];
            let b = road[(i + 1).min(road.len() - 1)];
            let leg_heading = heading(a, b);
            let coslat = lat.to_radians().cos();
            let mut best: Option<Snap> = None;
            for w in &mine {
                for s in w.coords.windows(2) {
                    let (p, d) = nearest_on(lat, lon, s[0], s[1], coslat);
                    if d > SEARCH_M || best.is_some_and(|b| b.dist_m <= d) {
                        continue;
                    }
                    let h = heading(s[0], s[1]);
                    if axis_diff(h, leg_heading) > HEADING_DEG {
                        continue;
                    }
                    let along = dir_diff(h, leg_heading) <= 90.0;
                    let ok = match w.oneway {
                        1 => along,
                        -1 => !along,
                        _ => true,
                    };
                    if ok {
                        best = Some(Snap { at: p, dist_m: d });
                    }
                }
            }
            out[i] = best;
        }
        out
    }
}

/// The angle between two directions (0 to 180).
fn dir_diff(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

/// The nearest point of the segment `a`-`b` to `(lat, lon)`, and how far.
fn nearest_on(lat: f64, lon: f64, a: (f64, f64), b: (f64, f64), coslat: f64) -> ((f64, f64), f64) {
    let kx = EARTH_R_M * coslat * std::f64::consts::PI / 180.0;
    let ky = EARTH_R_M * std::f64::consts::PI / 180.0;
    let (ax, ay) = ((a.1 - lon) * kx, (a.0 - lat) * ky);
    let (bx, by) = ((b.1 - lon) * kx, (b.0 - lat) * ky);
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    let t = if len2 < 1e-9 {
        0.0
    } else {
        (-(ax * dx + ay * dy) / len2).clamp(0.0, 1.0)
    };
    let (px, py) = (ax + t * dx, ay + t * dy);
    ((lat + py / ky, lon + px / kx), px.hypot(py))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags<'a>(t: &'a [(&'a str, &'a str)]) -> Vec<String> {
        way_keys(t)
    }

    #[test]
    fn route_numbers_and_names_match_between_leg_and_way() {
        assert_eq!(
            leg_keys("Hwy 97 / Cariboo Highway"),
            vec!["#97", "n:cariboo highway"]
        );
        assert_eq!(leg_keys("A-20 / QEW"), vec!["#20", "#QEW"]);
        assert_eq!(leg_keys("Route 1A"), vec!["#1A"]);
        assert_eq!(leg_keys("Hwy 401 / I-81"), vec!["#401", "#81"]);
        // Lower-48 route numbers: "US-11" is ref "US 11", "ME 11" is "ME 11".
        assert_eq!(leg_keys("US-11 / NY-37"), vec!["#11", "#37"]);
        assert_eq!(leg_keys("ME 11 and M-25"), vec!["#11", "#25"]);
        assert_eq!(tags(&[("ref", "US 11")]), vec!["#11"]);
        // A county road on the leg side names no highway number either.
        assert_eq!(leg_keys("CR-3"), vec!["n:cr-3"]);
        let k = tags(&[("ref", "CN 3;BC 95"), ("name", "Crowsnest Highway")]);
        assert!(k.contains(&"#3".to_string()) && k.contains(&"#95".to_string()));
        assert!(k.contains(&"n:crowsnest highway".to_string()));
        assert_eq!(tags(&[("ref", "A-20")]), vec!["#20"]);
        assert_eq!(tags(&[("ref", "138")]), vec!["#138"]);
        // A county road 3 is not Highway 3.
        assert!(tags(&[("ref", "CR 3")]).is_empty());
    }

    #[test]
    fn a_point_moves_to_its_own_carriageway_and_not_to_another_route() {
        // The leg runs north along lon -100.0. Its northbound carriageway
        // is 30 m east, the southbound 30 m west; a parallel road with
        // another number is 10 m east of the line.
        let m = 1.0 / (EARTH_R_M * std::f64::consts::PI / 180.0 * 45f64.to_radians().cos());
        let north = vec![(44.99, -100.0 + 30.0 * m), (45.02, -100.0 + 30.0 * m)];
        let south = vec![(45.02, -100.0 - 30.0 * m), (44.99, -100.0 - 30.0 * m)];
        let other = vec![(44.99, -100.0 + 10.0 * m), (45.02, -100.0 + 10.0 * m)];
        let roads = Roads::from_ways(vec![
            (north, vec!["#5".into()], 1),
            (south, vec!["#5".into()], 1),
            (other, vec!["#7".into()], 0),
        ]);
        let leg: Vec<(f64, f64)> = (0..=10)
            .map(|i| (45.0 + i as f64 * 0.001, -100.0))
            .collect();
        let snaps = roads.nearest(&leg, &["#5".to_string()]);
        for s in &snaps {
            let s = s.expect("snapped");
            assert!((s.dist_m - 30.0).abs() < 0.5, "{s:?}");
            assert!(s.at.1 > -100.0, "took the wrong carriageway: {s:?}");
        }
        // Run the leg south: it takes the west carriageway.
        let back: Vec<(f64, f64)> = leg.iter().rev().copied().collect();
        let snaps = roads.nearest(&back, &["#5".to_string()]);
        assert!(snaps.iter().all(|s| s.unwrap().at.1 < -100.0));
        // A leg on route 9 finds nothing here.
        assert!(roads
            .nearest(&leg, &["#9".to_string()])
            .iter()
            .all(Option::is_none));
    }

    #[test]
    fn a_crossing_road_is_not_the_leg() {
        let roads = Roads::from_ways(vec![(
            vec![(45.005, -100.01), (45.005, -99.99)],
            vec!["#5".into()],
            0,
        )]);
        let leg: Vec<(f64, f64)> = (0..=10)
            .map(|i| (45.0 + i as f64 * 0.001, -100.0))
            .collect();
        assert!(roads
            .nearest(&leg, &["#5".to_string()])
            .iter()
            .all(Option::is_none));
    }
}
