//! Which map road the leg's archived line follows at each level crossing
//! it passes (director, 2026-12-30, the reviewer's batch 2 misses).
//!
//! A leg's way list comes from its lane segments, and a way with no
//! `lanes` tag leaves a gap there, often the short piece at a crossing. The
//! archive holds the leg's line as points only, with no way ids. So the
//! road at a crossing is DERIVED from the line and the map's road ways:
//!
//! * the place is every `railway=level_crossing` node within
//!   [`NODE_LINE_M`] of the leg's line;
//! * the leg's line is sampled every [`STEP_M`] for [`REACH_M`] either
//!   side of the node's foot on it;
//! * a sample follows a road way when the way lies within [`LINE_M`] of
//!   it and runs within [`PARALLEL_DEG`] of its heading, so a road that
//!   only crosses the leg counts for nothing;
//! * a road (its `[ref, name]`) the line follows for at least [`MIN_M`]
//!   is a road the leg drives there. Service, path and frontage ways never
//!   count: the road rule never matches them.
//!
//! The result is kept in the readings file (`osm_state.rs`,
//! `leg_follows`), and only where it adds a ref or name the leg's own ways
//! do not give, so `rail-layer --check` runs offline.

use std::collections::{BTreeMap, HashMap};

use super::geom::{heading, Plane};
use super::osm_cut::{Cut, NearRoad};
use super::roads::is_frontage;
use crate::world::layers::Route;

/// A level crossing node this close to the leg's line is a place to read.
/// CALIBRATED (director, 2026-12-30, batch 3 calibration): every row the
/// follow makes block has a node naming its road within 12.3 m of the
/// line, so 15 m moves no verdict, and the two I-25 frontage nodes that
/// must stay off sit at 16.8 and 24.2 m. The map test keeps its own 30 m
/// (`weak.rs`).
pub const NODE_LINE_M: f64 = 15.0;
/// How far either side of the node the line is read.
pub const REACH_M: f64 = 100.0;
/// Sample spacing along the line.
pub const STEP_M: f64 = 5.0;
/// A way this close to a sample is the road under it. The leg's line is a
/// route over the map's own ways, resampled, so it lies on the centre line
/// of the road it drives; 15 m holds a four-lane road's half width plus
/// the resampling.
pub const LINE_M: f64 = 15.0;
/// A way runs with the line when their headings agree within this. The
/// beside rule's bound (`matching.rs`, `PARALLEL_MAX_DEG`).
pub const PARALLEL_DEG: f64 = 30.0;
/// The shortest follow that names a road. CALIBRATED (director,
/// 2026-12-30, batch 3 calibration): the two shortest real follows are
/// the Vineland pair (Elmer and Wood Streets) at 40 m, the next is 65 m,
/// and any bound from 45 to 65 m would drop only Vineland. Over 4,070
/// nodes where the way list names the road, 40 m names the same road at
/// 82.7 in 100 against 83.3 at 20 m and 79.7 at 100 m.
pub const MIN_M: f64 = 40.0;
/// A follow names the leg's road within this of its mile.
pub const PLACE_MI: f64 = 0.05;
/// Way types that are never the road a crossing names.
const NEVER: &[&str] = &[
    "service",
    "footway",
    "path",
    "cycleway",
    "pedestrian",
    "steps",
    "track",
    "bridleway",
    "construction",
    "proposed",
    "platform",
    "corridor",
];

/// One leg's follows: the mile of each level crossing node it passes and
/// every road its line follows there, `[ref, name]` with the metres
/// followed (director, 2026-12-30: the length goes into the reason, so a
/// later reader can re-judge the match without the planet cut).
pub type Follows = Vec<FollowPlace>;

/// One place of [`Follows`].
pub type FollowPlace = (f64, Vec<([String; 2], f64)>);

/// What the line does near one node, for the calibration trace: each road
/// it runs on, with the metres followed and the mean distance from the
/// line's samples to the way.
pub type Measured = BTreeMap<[String; 2], (f64, f64)>;

/// The near roads, indexed by place.
pub struct RoadIndex {
    roads: Vec<NearRoad>,
    cells: HashMap<(i32, i32), Vec<(u32, u32)>>,
    by_id: HashMap<i64, u32>,
}

const CELL_DEG: f64 = 0.002;

fn cell(lat: f64, lon: f64) -> (i32, i32) {
    (
        (lat / CELL_DEG).floor() as i32,
        (lon / CELL_DEG).floor() as i32,
    )
}

impl RoadIndex {
    pub fn new(roads: Vec<NearRoad>) -> Self {
        let mut cells: HashMap<(i32, i32), Vec<(u32, u32)>> = HashMap::new();
        for (i, r) in roads.iter().enumerate() {
            // Frontage ways are indexed for `across.rs`; the follow itself
            // skips them (`under`).
            if NEVER.contains(&r.highway.as_str()) {
                continue;
            }
            for j in 1..r.pts.len() {
                let (a, b) = (r.pts[j - 1], r.pts[j]);
                let (c0, c1) = (cell(a.0, a.1), cell(b.0, b.1));
                for y in c0.0.min(c1.0)..=c0.0.max(c1.0) {
                    for x in c0.1.min(c1.1)..=c0.1.max(c1.1) {
                        cells.entry((y, x)).or_default().push((i as u32, j as u32));
                    }
                }
            }
        }
        let by_id = roads
            .iter()
            .enumerate()
            .map(|(i, r)| (r.id, i as u32))
            .collect();
        Self {
            roads,
            cells,
            by_id,
        }
    }

    /// The way with this OpenStreetMap id, where the cut holds it.
    pub fn by_id(&self, id: i64) -> Option<u32> {
        self.by_id.get(&id).copied()
    }

    /// The road a point of the line follows, heading `h` degrees in
    /// `plane`: the nearest way piece within [`LINE_M`] that runs with it.
    fn under(&self, plane: &Plane, at: (f64, f64), h: f64) -> Option<(&[String; 2], f64)> {
        self.with_line(plane, at, h)
            .into_iter()
            .filter(|(i, _)| {
                let r = &self.roads[*i as usize];
                !is_frontage(&r.road[0]) && !is_frontage(&r.road[1]) && !r.private()
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, d)| (&self.roads[i as usize].road, d))
    }

    /// Every way, frontage roads included, with a piece within [`LINE_M`]
    /// of a point of the line that runs with it: the way's index and its
    /// nearest piece's distance.
    pub fn with_line(&self, plane: &Plane, at: (f64, f64), h: f64) -> Vec<(u32, f64)> {
        let p = plane.xy(at.0, at.1);
        let mut best: HashMap<u32, f64> = HashMap::new();
        let (cy, cx) = cell(at.0, at.1);
        let near = (cy - 1..=cy + 1).flat_map(|y| (cx - 1..=cx + 1).map(move |x| (y, x)));
        for &(i, j) in near.flat_map(|k| self.cells.get(&k).into_iter().flatten()) {
            let r = &self.roads[i as usize];
            let (a, b) = (r.pts[j as usize - 1], r.pts[j as usize]);
            let (a, b) = (plane.xy(a.0, a.1), plane.xy(b.0, b.1));
            let d = super::geom::nearest_on(&[a, b], p).0;
            let turn = (heading(a, b) - h).rem_euclid(180.0);
            let turn = turn.min(180.0 - turn);
            if d <= LINE_M && turn <= PARALLEL_DEG {
                let e = best.entry(i).or_insert(f64::INFINITY);
                *e = e.min(d);
            }
        }
        let mut out: Vec<(u32, f64)> = best.into_iter().collect();
        out.sort_by_key(|a| a.0);
        out
    }

    /// The way at index `i`.
    pub fn road(&self, i: u32) -> &NearRoad {
        &self.roads[i as usize]
    }

    /// A smaller index of only the ways with this `highway` tag.
    pub fn only_highway(&self, highway: &str) -> Self {
        Self::new(
            self.roads
                .iter()
                .filter(|r| r.highway == highway)
                .cloned()
                .collect(),
        )
    }

    /// A smaller index of only the ways `keep` holds.
    pub fn only(&self, keep: &dyn Fn(i64) -> bool) -> Self {
        Self::new(self.roads.iter().filter(|r| keep(r.id)).cloned().collect())
    }

    /// The indexed ways within `m` metres of `at`, as indices.
    pub fn near(&self, at: (f64, f64), m: f64) -> Vec<u32> {
        let (cy, cx) = cell(at.0, at.1);
        let mut seen: Vec<u32> = Vec::new();
        for y in cy - 1..=cy + 1 {
            for x in cx - 3..=cx + 3 {
                for &(i, _) in self.cells.get(&(y, x)).into_iter().flatten() {
                    seen.push(i);
                }
            }
        }
        seen.sort_unstable();
        seen.dedup();
        seen.retain(|&i| self.lies_within(i, at, m));
        seen
    }

    /// Whether way `i` itself lies within `m` metres of `at`.
    pub fn lies_within(&self, i: u32, at: (f64, f64), m: f64) -> bool {
        let plane = Plane::around(&[at]);
        let here = plane.xy(at.0, at.1);
        let pts: Vec<(f64, f64)> = self.roads[i as usize]
            .pts
            .iter()
            .map(|q| plane.xy(q.0, q.1))
            .collect();
        !pts.is_empty() && super::geom::nearest_on(&pts, here).0 <= m
    }

    /// The ids of the indexed ways that lie within `m` metres of `at`
    /// (at most about 200 m: the cells around it).
    pub fn ways_near(&self, at: (f64, f64), m: f64) -> Vec<i64> {
        let mut ids: Vec<i64> = self
            .near(at, m)
            .into_iter()
            .map(|i| self.roads[i as usize].id)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }
}

/// The point of the route at mile `mi`, and its heading in `plane`.
pub fn at_mile(route: &Route, plane: &Plane, mi: f64) -> Option<((f64, f64), f64)> {
    let i = route
        .cum_mi
        .partition_point(|&m| m < mi)
        .clamp(1, route.points.len() - 1);
    let (m0, m1) = (route.cum_mi[i - 1], route.cum_mi[i]);
    let (a, b) = (route.points[i - 1], route.points[i]);
    if m1 <= m0 {
        return None;
    }
    let t = ((mi - m0) / (m1 - m0)).clamp(0.0, 1.0);
    let p = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    Some((p, heading(plane.xy(a.0, a.1), plane.xy(b.0, b.1))))
}

/// Every road the leg's line runs on within [`REACH_M`] of mile `at_mi`:
/// metres followed and mean distance from the line.
pub fn measure(route: &Route, plane: &Plane, index: &RoadIndex, at_mi: f64) -> Measured {
    let m_per_mi = 1609.344;
    let total = route.total_mi();
    let mut sum: BTreeMap<[String; 2], (f64, f64)> = BTreeMap::new();
    let steps = (REACH_M / STEP_M) as i64;
    for k in -steps..=steps {
        let mi = at_mi + k as f64 * STEP_M / m_per_mi;
        if mi < 0.0 || mi > total {
            continue;
        }
        let Some((p, h)) = at_mile(route, plane, mi) else {
            continue;
        };
        if let Some((road, d)) = index.under(plane, p, h) {
            let e = sum.entry(road.clone()).or_default();
            e.0 += STEP_M;
            e.1 += d;
        }
    }
    sum.into_iter()
        .map(|(r, (len, dsum))| (r, (len, dsum / (len / STEP_M))))
        .collect()
}

/// The roads the leg's line follows for at least `min_m` within
/// [`REACH_M`] of mile `at_mi`, with the metres followed.
pub fn followed_at(
    route: &Route,
    plane: &Plane,
    index: &RoadIndex,
    at_mi: f64,
    min_m: f64,
) -> Vec<([String; 2], f64)> {
    measure(route, plane, index, at_mi)
        .into_iter()
        .filter(|(r, (m, _))| *m >= min_m && !(r[0].is_empty() && r[1].is_empty()))
        .map(|(r, (m, _))| (r, m))
        .collect()
}

/// The level crossing nodes within `reach_m` of the leg's line: the leg's
/// mile at each, its distance from the line in metres, and the node.
pub fn places(route: &Route, cut: &Cut, reach_m: f64) -> Vec<(f64, f64, i64)> {
    if route.points.len() < 2 {
        return Vec::new();
    }
    let plane = Plane::around(&route.points);
    let m_per_mi = 1609.344;
    // Samples no further apart than the bound, so no node is skipped.
    let mut nodes: Vec<i64> = Vec::new();
    let total = route.total_mi();
    let step_mi = reach_m / m_per_mi;
    let mut mi = 0.0;
    while mi <= total {
        if let Some((p, _)) = at_mile(route, &plane, mi) {
            nodes.extend(cut.level_crossings_near(p.0, p.1, reach_m * 1.5));
        }
        mi += step_mi;
    }
    nodes.sort_unstable();
    nodes.dedup();
    let mut out = Vec::new();
    for n in nodes {
        let Some((lat, lon)) = cut.node(n) else {
            continue;
        };
        let (at_mi, off_mi, ..) = route.project(lat, lon);
        if off_mi * m_per_mi <= reach_m {
            out.push((at_mi, off_mi * m_per_mi, n));
        }
    }
    out
}

/// Every level crossing node the leg's line passes, and the roads its line
/// follows there.
pub fn follows(route: &Route, cut: &Cut, index: &RoadIndex) -> Follows {
    let plane = Plane::around(&route.points);
    let mut out: Follows = Vec::new();
    for (at_mi, _, _) in places(route, cut, NODE_LINE_M) {
        let roads = followed_at(route, &plane, index, at_mi, MIN_M);
        if !roads.is_empty() {
            out.push(((at_mi * 100.0).round() / 100.0, roads));
        }
    }
    out.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then_with(|| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
    });
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn road(r: &str, n: &str, hw: &str, pts: &[(f64, f64)]) -> NearRoad {
        NearRoad {
            road: [r.into(), n.into()],
            highway: hw.into(),
            pts: pts.to_vec(),
            id: 0,
            nodes: Vec::new(),
            level: String::new(),
            access: String::new(),
        }
    }

    #[test]
    fn a_private_way_is_closed_unless_trucks_may_use_it() {
        use super::super::osm_cut::closed;
        assert!(closed("access=private"));
        assert!(closed("access=no"));
        assert!(!closed("access=private;hgv=destination"));
        assert!(!closed("access=no;motor_vehicle=yes"));
        assert!(!closed("access=permissive"));
        assert!(!closed(""));
    }

    /// A leg driving north on IL 251 through a junction with a cross
    /// street, a frontage road 10 m off and a parallel street 40 m off:
    /// only the road it drives is followed.
    #[test]
    fn only_the_road_under_the_line_is_followed() {
        let (lat0, lon0) = (42.0_f64, -89.0_f64);
        let dlon = |m: f64| m / (111_320.0 * lat0.to_radians().cos());
        let dlat = |m: f64| m / 110_574.0;
        let index = RoadIndex::new(vec![
            road(
                "IL 251",
                "Kishwaukee Street",
                "primary",
                &[(lat0 - dlat(300.0), lon0), (lat0 + dlat(300.0), lon0)],
            ),
            road(
                "",
                "Broadway",
                "tertiary",
                &[(lat0, lon0 - dlon(300.0)), (lat0, lon0 + dlon(300.0))],
            ),
            road(
                "",
                "East Frontage Road",
                "secondary",
                &[
                    (lat0 - dlat(300.0), lon0 + dlon(10.0)),
                    (lat0 + dlat(300.0), lon0 + dlon(10.0)),
                ],
            ),
            road(
                "",
                "Railroad Avenue",
                "residential",
                &[
                    (lat0 - dlat(300.0), lon0 + dlon(40.0)),
                    (lat0 + dlat(300.0), lon0 + dlon(40.0)),
                ],
            ),
        ]);
        let points: Vec<(f64, f64)> = (0..=6)
            .map(|i| (lat0 + dlat(-300.0 + 100.0 * i as f64), lon0))
            .collect();
        let cum_mi: Vec<f64> = (0..=6).map(|i| 100.0 * i as f64 / 1609.344).collect();
        let route = Route { points, cum_mi };
        let plane = Plane::around(&route.points);
        let got: Vec<[String; 2]> = followed_at(&route, &plane, &index, 300.0 / 1609.344, MIN_M)
            .into_iter()
            .map(|r| r.0)
            .collect();
        assert_eq!(
            got,
            vec![["IL 251".to_string(), "Kishwaukee Street".to_string()]]
        );
    }

    /// A leg that turns onto the crossing street 30 m before the node
    /// follows both roads, each for more than the shortest follow.
    #[test]
    fn a_turn_at_the_crossing_follows_both_roads() {
        let (lat0, lon0) = (42.0_f64, -89.0_f64);
        let dlon = |m: f64| m / (111_320.0 * lat0.to_radians().cos());
        let dlat = |m: f64| m / 110_574.0;
        let index = RoadIndex::new(vec![
            road(
                "US 23",
                "",
                "trunk",
                &[(lat0 - dlat(300.0), lon0), (lat0, lon0)],
            ),
            road(
                "SR 4",
                "North Main Street",
                "primary",
                &[(lat0, lon0), (lat0, lon0 + dlon(300.0))],
            ),
        ]);
        let points = vec![
            (lat0 - dlat(300.0), lon0),
            (lat0, lon0),
            (lat0, lon0 + dlon(300.0)),
        ];
        let cum_mi = vec![0.0, 300.0 / 1609.344, 600.0 / 1609.344];
        let route = Route { points, cum_mi };
        let plane = Plane::around(&route.points);
        let got = followed_at(&route, &plane, &index, 330.0 / 1609.344, MIN_M);
        assert_eq!(got.len(), 2, "{got:?}");
    }
}
