//! Which way the route is on, for `osm-lanes`: the rules that pick the one
//! road way a lane sample reads, out of every road way beside the route.
//!
//! The false one-lane audit (2026-12-09, `osm-lanes-audit`) traced the old
//! matcher's one-lane Interstate readings to ramps read as the road (the
//! older Overpass bake matched link classes), the opposite carriageway, a
//! crossing or parallel street, and carpool or truck-banned roadways. So a
//! way is read only when all of these hold:
//!
//! - **A truck may drive it.** A way closed by its own tags is skipped:
//!   `hgv=no`; `access`, `motor_vehicle` or `motorcar` of `no` or `private`
//!   unless `hgv` is `yes` or `designated`; `hov=designated` (a carpool
//!   roadway); `bus` or `psv` of `designated` on a way closed to other
//!   motor vehicles. `hov:lanes` on a mainline is a lane of an open road
//!   and is not a reason to skip it. A reversible roadway
//!   (`oneway=reversible`, an express roadway whose direction changes by the
//!   clock) is skipped too: the route cannot count on it running its way.
//! - **It runs the route's way.** A one-way road (`oneway=yes`, `true`, `1`,
//!   `-1`, or a motorway or motorway link with no `oneway=no`, which OSM
//!   reads as one-way) is skipped when drawn more than 90 degrees from the
//!   route's direction: the opposite carriageway. Any way more than 45
//!   degrees off the route's line, whichever way it is drawn, is a crossing
//!   road. 90 is the boundary between same and opposite, 45 between along
//!   and across; neither is tuned.
//! - **It stays beside the route.** Every point 50 m apart along the route,
//!   200 m either side of the sample (the stretch the sample stands for:
//!   samples are 402 m apart), whose nearest point on the way is not one of
//!   the way's two ends, lies within the 90 m corridor. 90 m is the furthest
//!   the archived line may stray from its road (`reroute::shape`), so a way
//!   the route follows is never further. A crossing road or a ramp that
//!   leaves the route fails it.
//!
//! Of the ways that pass, a main road class wins over a link (a link is read
//! only where the route follows it and no main road), then a way carrying
//! one of the leg's route numbers, then the smallest mean distance over the
//! stretch. The winner's `lanes` gives the sample; a winner with no usable
//! `lanes` tag gives a gap, never a neighbour's count.

use std::collections::{HashMap, HashSet};

use super::features::{tag, Tags};
use super::lanes::{digit_groups, LaneValue, MATCH_CORRIDOR_M};
use crate::world::osm::geo::{self, Cell, LegLine};

/// The main road classes, in no order of preference.
pub const MAIN_CLASSES: &[&str] = &["motorway", "trunk", "primary", "secondary", "tertiary"];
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

/// A one-way road drawn further than this from the route runs the other way.
pub const OPPOSITE_DEG: f64 = 90.0;
/// A way crossing the route's line at more than this runs across it.
pub const CROSSING_DEG: f64 = 45.0;
/// Points along the route, either side of a sample, a way must stay beside.
pub const FOLLOW_STEP_M: f64 = 50.0;
pub const FOLLOW_REACH_M: f64 = 200.0;

/// The way's drawing order against its traffic: `Some(true)` one-way as
/// drawn, `Some(false)` one-way against the drawing (`oneway=-1`), `None`
/// two-way.
pub fn one_way(tags: &Tags) -> Option<bool> {
    let ow = tag(tags, "oneway").map(|v| v.trim().to_lowercase());
    match ow.as_deref() {
        Some("yes" | "true" | "1") => Some(true),
        Some("-1" | "reverse") => Some(false),
        Some("no" | "false" | "0") => None,
        _ => matches!(tag(tags, "highway"), Some("motorway" | "motorway_link")).then_some(true),
    }
}

/// Whether the way's own tags close it to a truck. The rule is in the
/// module docs.
pub fn closed_to_trucks(tags: &Tags) -> bool {
    let val = |k: &str| tag(tags, k).map(|v| v.trim().to_lowercase());
    let is = |k: &str, vals: &[&str]| val(k).is_some_and(|v| vals.contains(&v.as_str()));
    if is("hgv", &["no"]) {
        return true;
    }
    if is("hgv", &["yes", "designated"]) {
        return false;
    }
    let closed = is("access", &["no", "private"])
        || is("motor_vehicle", &["no", "private"])
        || is("motorcar", &["no", "private"]);
    if closed {
        return true;
    }
    is("hov", &["designated"]) || is("bus", &["only"]) || is("psv", &["only"])
}

/// One road way beside some leg.
pub struct RoadWay {
    pub id: i64,
    pub link: bool,
    /// The class's place in [`MAIN_CLASSES`], a link taking its road's:
    /// 0 for a motorway, 4 for a tertiary road.
    pub rank: usize,
    /// The way passes a `barrier=toll_booth` or `highway=toll_gantry` node: a
    /// booth roadway at a toll plaza, whose `lanes` count the booth lane, not
    /// the road's lanes.
    pub booth: bool,
    pub one_way: Option<bool>,
    pub route_ref: String,
    /// The way is a frontage or service road: tagged `frontage_road=yes`, or
    /// named after one ("Frontage Road", "Service Road", "South Interstate
    /// 20").
    pub frontage: bool,
    /// `None` when the way has no usable `lanes` tag.
    pub value: Option<LaneValue>,
    pub coords: Vec<(f64, f64)>,
}

impl RoadWay {
    /// The way as `osm-lanes` reads it, or `None` when it is not a road a
    /// truck may drive.
    pub fn from_tags(id: i64, tags: &Tags, coords: Vec<(f64, f64)>) -> Option<Self> {
        let class = tag(tags, "highway")?;
        let reversible = tag(tags, "oneway").is_some_and(|v| v.trim() == "reversible");
        if !ROAD_CLASSES.contains(&class)
            || closed_to_trucks(tags)
            || reversible
            || coords.len() < 2
        {
            return None;
        }
        Some(Self {
            id,
            link: !MAIN_CLASSES.contains(&class),
            rank: MAIN_CLASSES
                .iter()
                .position(|c| class.trim_end_matches("_link") == *c)
                .unwrap_or(MAIN_CLASSES.len()),
            booth: false,
            one_way: one_way(tags),
            route_ref: tag(tags, "ref").unwrap_or("").trim().to_string(),
            frontage: is_frontage(tags),
            value: super::lanes::lanes_from_tags(tags),
            coords,
        })
    }
}

/// Words in a road's name that make it a frontage road.
const FRONTAGE_NAME_WORDS: &[&str] = &["frontage", "service road", "interstate"];

fn is_frontage(tags: &Tags) -> bool {
    tag(tags, "frontage_road").is_some_and(|v| v.trim() == "yes")
        || tag(tags, "name").is_some_and(|n| {
            let n = n.to_lowercase();
            FRONTAGE_NAME_WORDS.iter().any(|w| n.contains(w))
        })
}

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

/// The nearest segment of `coords` to the point: `(distance m, segment,
/// whether the foot is one of the way's two ends)`.
pub fn nearest_on(coords: &[(f64, f64)], p: (f64, f64), coslat: f64) -> (f64, usize, bool) {
    let mut best = (f64::INFINITY, 0, false);
    let last = coords.len().saturating_sub(2);
    for (i, pair) in coords.windows(2).enumerate() {
        let d = geo::seg_dist_m(p.0, p.1, pair[0], pair[1], coslat);
        if d < best.0 {
            let t = foot_t(p, pair[0], pair[1], coslat);
            let at_end = (i == 0 && t <= 0.0) || (i == last && t >= 1.0);
            best = (d, i, at_end);
        }
    }
    best
}

/// Why a way beside the sample was not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Read,
    Opposite,
    Crossing,
    LeavesRoute,
}

/// What the matcher made of one way at one sample.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub way: u32,
    pub dist_m: f64,
    /// Drawn direction against the route's, 0 to 180.
    pub angle: f64,
    pub mean_m: f64,
    pub verdict: Verdict,
    /// Whether the way is drawn against the route (its `lanes:forward` is
    /// the leg's backward side).
    pub against: bool,
}

/// Road ways bucketed by the fine grid of `osm::geo`, kept only where a leg runs.
pub struct RoadIndex {
    pub ways: Vec<RoadWay>,
    grid: HashMap<Cell, Vec<(u32, u32)>>,
}

impl RoadIndex {
    pub fn build(ways: Vec<RoadWay>, wanted: &HashSet<Cell>) -> Self {
        let mut index = RoadIndex {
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

    pub fn len(&self) -> usize {
        self.ways.len()
    }

    /// Every way within the corridor of `p`, nearest segment each, in
    /// way-id order.
    fn near(&self, p: (f64, f64), coslat: f64) -> Vec<(u32, f64, usize)> {
        let mut best: HashMap<u32, (f64, usize)> = HashMap::new();
        for c in geo::around(geo::cell(p.0, p.1)) {
            for &(wi, si) in self.grid.get(&c).into_iter().flatten() {
                let coords = &self.ways[wi as usize].coords;
                let si = si as usize;
                let d = geo::seg_dist_m(p.0, p.1, coords[si], coords[si + 1], coslat);
                if d <= MATCH_CORRIDOR_M {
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

    /// Judge every way beside the sample `at_m` metres along `line`.
    pub fn candidates(&self, line: &LegLine, at_m: f64, coslat: f64) -> Vec<Candidate> {
        let p = point_at_m(line, at_m);
        let route_brg = bearing(
            point_at_m(line, at_m - 100.0),
            point_at_m(line, at_m + 100.0),
        );
        let steps = (2.0 * FOLLOW_REACH_M / FOLLOW_STEP_M).round() as usize;
        let follow: Vec<(f64, f64)> = (0..=steps)
            .map(|k| point_at_m(line, at_m - FOLLOW_REACH_M + k as f64 * FOLLOW_STEP_M))
            .collect();
        self.near(p, coslat)
            .into_iter()
            .map(|(wi, d, si)| {
                let way = &self.ways[wi as usize];
                let drawn = bearing(way.coords[si], way.coords[si + 1]);
                let along = angle_between(drawn, route_brg);
                let (angle, against) = match way.one_way {
                    Some(false) => (180.0 - along, along <= OPPOSITE_DEG),
                    _ => (along, along > OPPOSITE_DEG),
                };
                let across = along.min(180.0 - along);
                let mut sum = 0.0;
                let mut n = 0;
                let mut leaves = false;
                for &q in &follow {
                    let (dq, _, at_end) = nearest_on(&way.coords, q, coslat);
                    if at_end {
                        continue;
                    }
                    if dq > MATCH_CORRIDOR_M {
                        leaves = true;
                    }
                    sum += dq;
                    n += 1;
                }
                let verdict = if way.one_way.is_some() && angle > OPPOSITE_DEG {
                    Verdict::Opposite
                } else if across > CROSSING_DEG {
                    Verdict::Crossing
                } else if leaves {
                    Verdict::LeavesRoute
                } else {
                    Verdict::Read
                };
                Candidate {
                    way: wi,
                    dist_m: d,
                    angle,
                    mean_m: if n > 0 { sum / n as f64 } else { d },
                    verdict,
                    against,
                }
            })
            .collect()
    }

    /// The way the route is on at the sample, among `cands`: main class over
    /// link, the higher road class, the leg's route number, then the nearest
    /// over the stretch. A truck route keeps to the higher class where two
    /// roads run side by side within the corridor, and the leg's label can
    /// name the lower one (a "US-40" leg that runs on I-70 beside the old
    /// US 40); a frontage road beside an Interstate loses the same way.
    ///
    /// No way is read (a gap) when the pick is a frontage road of a lower
    /// class than the opposite carriageway of a road carrying one of the
    /// leg's route numbers beside the sample: the route's own carriageway is
    /// outside the corridor and the archived line has strayed onto a
    /// frontage road, whose count is not the road's. Big Spring to Abilene
    /// read a frontage road named "South Interstate 20" as I-20's one lane,
    /// with the eastbound carriageway outside the corridor and the westbound
    /// one 30 m off (2026-12-14). A ramp is still read: the line on a ramp
    /// is the route leaving its road (Chillicothe to Cincinnati, onto SR 435).
    pub fn pick<'a>(&self, cands: &'a [Candidate], shield: &[&str]) -> Option<&'a Candidate> {
        let best = cands
            .iter()
            .filter(|c| c.verdict == Verdict::Read)
            .min_by(|a, b| {
                let key = |c: &Candidate| {
                    let w = &self.ways[c.way as usize];
                    (w.link, w.rank, !ref_matches(&w.route_ref, shield))
                };
                key(a)
                    .cmp(&key(b))
                    .then(a.mean_m.total_cmp(&b.mean_m))
                    .then(
                        self.ways[a.way as usize]
                            .id
                            .cmp(&self.ways[b.way as usize].id),
                    )
            })?;
        let picked = &self.ways[best.way as usize];
        if picked.link || !picked.frontage || ref_matches(&picked.route_ref, shield) {
            return Some(best);
        }
        let outranked = cands
            .iter()
            .filter(|c| c.verdict == Verdict::Opposite)
            .any(|c| {
                let w = &self.ways[c.way as usize];
                !w.link && w.rank < picked.rank && ref_matches(&w.route_ref, shield)
            });
        (!outranked).then_some(best)
    }

    /// The main road carrying one of the leg's route numbers beside the
    /// sample, running the route's way, nearest first, whether or not the
    /// route stays beside it over the stretch.
    pub fn mainline_beside<'a>(
        &self,
        cands: &'a [Candidate],
        shield: &[&str],
    ) -> Option<&'a Candidate> {
        cands
            .iter()
            .filter(|c| matches!(c.verdict, Verdict::Read | Verdict::LeavesRoute))
            .filter(|c| {
                let w = &self.ways[c.way as usize];
                !w.link && ref_matches(&w.route_ref, shield)
            })
            .min_by(|a, b| a.dist_m.total_cmp(&b.dist_m))
    }

    /// The way's lane value in the leg's direction, and its id; `None` when
    /// it has no usable `lanes` tag.
    pub fn read(&self, c: &Candidate) -> Option<(LaneValue, i64)> {
        let way = &self.ways[c.way as usize];
        let v = way.value.as_ref()?;
        let v = if c.against { v.reversed() } else { v.clone() };
        Some((v, way.id))
    }

    pub fn way(&self, c: &Candidate) -> &RoadWay {
        &self.ways[c.way as usize]
    }
}

pub fn ref_matches(route_ref: &str, shield: &[&str]) -> bool {
    !shield.is_empty() && digit_groups(route_ref).iter().any(|d| shield.contains(d))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAT0: f64 = 32.4;
    const LON0: f64 = -100.0;

    fn tags(pairs: &[(&str, &str)]) -> Tags {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn east(m: f64) -> f64 {
        LON0 + m / (111_320.0 * LAT0.to_radians().cos())
    }

    fn mi_lat(mi: f64) -> f64 {
        LAT0 + mi / 69.09
    }

    /// A way from mile `from` to mile `to` (drawn in that order), `m`
    /// metres east of a route running north.
    fn way_at(id: i64, pairs: &[(&str, &str)], from: f64, to: f64, m: f64) -> RoadWay {
        RoadWay::from_tags(
            id,
            &tags(pairs),
            vec![(mi_lat(from), east(m)), (mi_lat(to), east(m))],
        )
        .unwrap()
    }

    /// The id of the way read at mile 5 of a 10-mile route running north.
    fn picked(ways: Vec<RoadWay>, shield: &[&str]) -> Option<i64> {
        let line = LegLine::new((0..=100).map(|i| (mi_lat(i as f64 / 10.0), LON0)).collect());
        let cells = geo::corridor_cells(std::iter::once(&line));
        let index = RoadIndex::build(ways, &cells);
        let coslat = LAT0.to_radians().cos();
        let cands = index.candidates(&line, 5.0 * geo::M_PER_MI, coslat);
        index.pick(&cands, shield).map(|c| index.way(c).id)
    }

    const OURS: &[(&str, &str)] = &[
        ("highway", "motorway"),
        ("lanes", "2"),
        ("oneway", "yes"),
        ("ref", "I 20;US 84"),
    ];
    const FRONTAGE: &[(&str, &str)] = &[
        ("highway", "tertiary"),
        ("lanes", "2"),
        ("name", "South Interstate 20"),
    ];

    /// Big Spring to Abilene, miles 62.4 to 63.6 (2026-12-14): the line on
    /// the south frontage road, I-20's eastbound carriageway outside the
    /// corridor and the westbound one 30 m off.
    #[test]
    fn a_frontage_road_beside_the_legs_road_is_a_gap() {
        let westbound = way_at(2, OURS, 10.0, 0.0, -30.0);
        let frontage = way_at(3, FRONTAGE, 0.0, 10.0, 2.0);
        assert_eq!(picked(vec![westbound, frontage], &["20"]), None);
        // Our own carriageway in the corridor is read, as before.
        let eastbound = way_at(1, OURS, 0.0, 10.0, -60.0);
        let westbound = way_at(2, OURS, 10.0, 0.0, -30.0);
        let frontage = way_at(3, FRONTAGE, 0.0, 10.0, 2.0);
        assert_eq!(
            picked(vec![eastbound, westbound, frontage], &["20"]),
            Some(1)
        );
        // A ramp beside the leg's road is read: the route is leaving it.
        let ramp = [
            ("highway", "motorway_link"),
            ("lanes", "1"),
            ("oneway", "yes"),
        ];
        let westbound = way_at(2, OURS, 10.0, 0.0, -30.0);
        assert_eq!(
            picked(vec![westbound, way_at(4, &ramp, 0.0, 10.0, 2.0)], &["20"]),
            Some(4)
        );
        // A road of the leg's number running the leg's way beside a lower
        // road leaves the lower one read, as before: only the opposite
        // carriageway says our own is out of reach.
        let alongside = way_at(5, OURS, 0.0, 10.0, -30.0);
        let frontage = way_at(3, FRONTAGE, 0.0, 10.0, 2.0);
        assert_eq!(picked(vec![alongside, frontage], &["20"]), Some(5));
        // A town street beside the opposite carriageway is read, as before.
        let street = [
            ("highway", "secondary"),
            ("lanes", "4"),
            ("name", "Main Street"),
        ];
        let westbound = way_at(2, OURS, 10.0, 0.0, -30.0);
        assert_eq!(
            picked(vec![westbound, way_at(6, &street, 0.0, 10.0, 2.0)], &["20"]),
            Some(6)
        );
        // With no road of the leg's number beside it, the frontage is read.
        let frontage = way_at(3, FRONTAGE, 0.0, 10.0, 2.0);
        assert_eq!(picked(vec![frontage], &["20"]), Some(3));
    }
}
