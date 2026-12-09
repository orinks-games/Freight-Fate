//! Matching published counts to a leg's archived road.
//!
//! Every source arrives as [`Count`]s: a section of road (or one counting
//! station) with its two-way AADT and the route number the agency files it
//! under. A section is walked in steps of at most [`DENSIFY_M`] so a long
//! straight section weighs as much as its length, and each step that lies
//! within [`SNAP_M`] of the road, running the road's way (within
//! [`ALIGN_DEG`]), is a vote for the count at that leg mile. A crossing road
//! touches the leg at one point and runs across it, so it casts no vote; a
//! parallel road of another number is kept out by the route filter. A
//! station has no direction, so it votes along its own stretch: halfway to
//! the next station on the leg, at most [`STATION_REACH_MI`] each way.
//!
//! The votes become a step profile the way `hpms-traffic` builds one: the
//! median of every 5-mile window that has [`MIN_WINDOW_VOTES`], rounded to
//! the nearest 500, a lone deep dip between agreeing neighbours carried
//! across.

use std::collections::{HashMap, HashSet};

use crate::world::layers::hpms::traffic::{lane_floor, Step, AADT_ROUND, LONE_DIP_RATIO};
use crate::world::layers::{round, Route};
use crate::world::osm::geo::haversine_m;

pub const DENSIFY_M: f64 = 200.0;
pub const SNAP_M: f64 = 120.0;
pub const STATION_SNAP_M: f64 = 150.0;
pub const ALIGN_DEG: f64 = 30.0;
pub const STATION_REACH_MI: f64 = 15.0;
pub const WINDOW_MI: f64 = 5.0;
pub const MIN_WINDOW_VOTES: usize = 4;
const GRID_DEG: f64 = 0.02;

/// Which agency published a count. Each names its own source note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Agency {
    Ontario,
    Quebec,
    NewBrunswick,
    PrinceEdwardIsland,
    Hpms,
}

impl Agency {
    /// The province (or "United States") whose roads the agency counts.
    pub fn region(self) -> &'static str {
        match self {
            Agency::Ontario => "Ontario",
            Agency::Quebec => "Quebec",
            Agency::NewBrunswick => "New Brunswick",
            Agency::PrinceEdwardIsland => "Prince Edward Island",
            Agency::Hpms => "United States",
        }
    }
}

/// One published count.
#[derive(Debug, Clone)]
pub struct Count {
    pub agency: Agency,
    /// Two-way annual average daily traffic.
    pub aadt: f64,
    /// The year the count is for.
    pub year: i32,
    /// The route number as filed ("401", "QEW", "1A"), when the agency gives one.
    pub route: Option<String>,
    /// `(lat, lon)`; one vertex for a counting station.
    pub vertices: Vec<(f64, f64)>,
}

impl Count {
    pub fn is_station(&self) -> bool {
        self.vertices.len() == 1
    }
}

/// The route numbers a leg's highway label names, upper-cased: "Hwy 401 /
/// A-20" gives {"401", "20"}, "QEW / Gardiner Expressway" gives {"QEW"}.
/// `None` when some part of the label names no number (a bridge, an
/// expressway the province does not number), since then the leg drives a
/// road no route filter could admit; "Trans-Canada Highway" is no such part,
/// because it always rides a numbered route that the label names beside it.
pub fn leg_routes(highway: &str) -> Option<HashSet<String>> {
    let mut out = HashSet::new();
    for part in highway.split('/') {
        let part = part.trim();
        if part.is_empty() || part.eq_ignore_ascii_case("Trans-Canada Highway") {
            continue;
        }
        if part.eq_ignore_ascii_case("QEW") {
            out.insert("QEW".to_string());
            continue;
        }
        let number = part
            .rsplit(|c: char| c == ' ' || c == '-')
            .next()
            .filter(|n| n.chars().next().is_some_and(|c| c.is_ascii_digit()))?;
        out.insert(normalise_route(number));
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// "0133" -> "133", "11b" -> "11B".
pub fn normalise_route(number: &str) -> String {
    let trimmed = number.trim().trim_start_matches('0');
    let trimmed = if trimmed.is_empty() { "0" } else { trimmed };
    trimmed.to_ascii_uppercase()
}

/// Whether a count's route passes the leg's filter. A count with no route
/// number passes only when the leg has no filter either.
fn route_ok(count: &Count, routes: Option<&HashSet<String>>) -> bool {
    match (routes, &count.route) {
        (None, _) => true,
        (Some(set), Some(route)) => set.contains(route),
        (Some(_), None) => false,
    }
}

/// Points every `step_m` along a polyline, its own vertices included.
pub fn densify(line: &[(f64, f64)], step_m: f64) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for pair in line.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let d = haversine_m(a.0, a.1, b.0, b.1);
        let n = ((d / step_m).ceil() as usize).max(1);
        for i in 0..n {
            let t = i as f64 / n as f64;
            out.push((a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1)));
        }
    }
    if let Some(last) = line.last() {
        out.push(*last);
    }
    out
}

/// Compass bearing of a short step, in degrees, on a flat local frame.
fn bearing(a: (f64, f64), b: (f64, f64)) -> f64 {
    let coslat = ((a.0 + b.0) / 2.0).to_radians().cos();
    let dy = b.0 - a.0;
    let dx = (b.1 - a.1) * coslat;
    dx.atan2(dy).to_degrees()
}

/// The smaller angle between two undirected lines, 0 to 90.
pub fn line_angle(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(180.0);
    d.min(180.0 - d)
}

/// The road's vertices on a grid, for nearest lookups.
struct RoadIndex<'a> {
    route: &'a Route,
    grid: HashMap<(i64, i64), Vec<usize>>,
}

impl<'a> RoadIndex<'a> {
    fn new(route: &'a Route) -> Self {
        let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (i, p) in densify_indexed(route).into_iter() {
            grid.entry(key(p.0, p.1)).or_default().push(i);
        }
        Self { route, grid }
    }

    /// `(distance m, leg mile, road bearing)` of the nearest road segment.
    fn nearest(&self, lat: f64, lon: f64) -> Option<(f64, f64, f64)> {
        let (cy, cx) = key(lat, lon);
        let mut seen: HashSet<usize> = HashSet::new();
        let mut best: Option<(f64, f64, f64)> = None;
        let coslat = lat.to_radians().cos();
        for dy in -1..=1 {
            for dx in -1..=1 {
                for &i in self.grid.get(&(cy + dy, cx + dx)).into_iter().flatten() {
                    if !seen.insert(i) || i + 1 >= self.route.points.len() {
                        continue;
                    }
                    let (a, b) = (self.route.points[i], self.route.points[i + 1]);
                    let (ax, ay) = (a.1 * coslat, a.0);
                    let (bx, by) = (b.1 * coslat, b.0);
                    let (px, py) = (lon * coslat, lat);
                    let (vx, vy) = (bx - ax, by - ay);
                    let len2 = vx * vx + vy * vy;
                    let t = if len2 == 0.0 {
                        0.0
                    } else {
                        (((px - ax) * vx + (py - ay) * vy) / len2).clamp(0.0, 1.0)
                    };
                    let foot = (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1));
                    let d = haversine_m(lat, lon, foot.0, foot.1);
                    if best.is_none_or(|(bd, _, _)| d < bd) {
                        let mile = self.route.cum_mi[i]
                            + t * (self.route.cum_mi[i + 1] - self.route.cum_mi[i]);
                        best = Some((d, mile, bearing(a, b)));
                    }
                }
            }
        }
        best
    }
}

fn key(lat: f64, lon: f64) -> (i64, i64) {
    (
        (lat / GRID_DEG).floor() as i64,
        (lon / GRID_DEG).floor() as i64,
    )
}

/// Every road segment filed under each grid cell it passes through.
fn densify_indexed(route: &Route) -> Vec<(usize, (f64, f64))> {
    let mut out = Vec::new();
    for i in 0..route.points.len().saturating_sub(1) {
        let (a, b) = (route.points[i], route.points[i + 1]);
        let span = ((b.0 - a.0).abs().max((b.1 - a.1).abs()) / (GRID_DEG / 2.0)).ceil();
        let steps = (span as usize).max(1);
        for s in 0..=steps {
            let t = s as f64 / steps as f64;
            out.push((i, (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1))));
        }
    }
    out
}

/// One vote: a count at a leg mile.
#[derive(Debug, Clone, Copy)]
pub struct Vote {
    pub at_mi: f64,
    pub aadt: f64,
    pub agency: Agency,
    pub year: i32,
}

/// Every vote the counts cast on this road.
pub fn votes(counts: &[Count], route: &Route, routes: Option<&HashSet<String>>) -> Vec<Vote> {
    let index = RoadIndex::new(route);
    let mut out = Vec::new();
    let mut stations: Vec<Vote> = Vec::new();
    for count in counts {
        if count.aadt <= 0.0 || !route_ok(count, routes) {
            continue;
        }
        if count.is_station() {
            let (lat, lon) = count.vertices[0];
            if let Some((d, mile, _)) = index.nearest(lat, lon) {
                if d <= STATION_SNAP_M {
                    stations.push(Vote {
                        at_mi: mile,
                        aadt: count.aadt,
                        agency: count.agency,
                        year: count.year,
                    });
                }
            }
            continue;
        }
        let points = densify(&count.vertices, DENSIFY_M);
        for (i, &(lat, lon)) in points.iter().enumerate() {
            let (a, b) = if i + 1 < points.len() {
                (points[i], points[i + 1])
            } else if i > 0 {
                (points[i - 1], points[i])
            } else {
                continue;
            };
            if a == b {
                continue;
            }
            let Some((d, mile, road)) = index.nearest(lat, lon) else {
                continue;
            };
            if d <= SNAP_M && line_angle(bearing(a, b), road) <= ALIGN_DEG {
                out.push(Vote {
                    at_mi: mile,
                    aadt: count.aadt,
                    agency: count.agency,
                    year: count.year,
                });
            }
        }
    }
    out.extend(station_votes(stations, route.total_mi()));
    out
}

/// A station's count laid along its stretch: votes every 0.1 mile from
/// halfway to the station before it to halfway to the one after, at most
/// [`STATION_REACH_MI`] each way, so it weighs like a section.
fn station_votes(mut stations: Vec<Vote>, leg_mi: f64) -> Vec<Vote> {
    stations.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi));
    let mut out = Vec::new();
    for (i, s) in stations.iter().enumerate() {
        let lo = if i == 0 {
            0.0
        } else {
            (stations[i - 1].at_mi + s.at_mi) / 2.0
        }
        .max(s.at_mi - STATION_REACH_MI);
        let hi = if i + 1 == stations.len() {
            leg_mi
        } else {
            (stations[i + 1].at_mi + s.at_mi) / 2.0
        }
        .min(s.at_mi + STATION_REACH_MI);
        let mut m = lo;
        while m <= hi {
            out.push(Vote { at_mi: m, ..*s });
            m += 0.1;
        }
    }
    out
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

/// The step profile from the votes; `lanes_at` gives the lanes each way the
/// leg's own lane record shows at a mile, floored at what the volume needs.
pub fn assemble(
    votes: &[Vote],
    leg_miles: f64,
    divided: bool,
    lanes_at: impl Fn(f64) -> i64,
) -> Vec<Step> {
    if votes.is_empty() {
        return Vec::new();
    }
    let mut picked: Vec<(f64, f64)> = Vec::new();
    let mut mile = 0.0;
    while mile <= leg_miles + 1e-9 {
        let mut window: Vec<f64> = votes
            .iter()
            .filter(|v| (v.at_mi - mile).abs() <= WINDOW_MI)
            .map(|v| v.aadt)
            .collect();
        if window.len() >= MIN_WINDOW_VOTES {
            picked.push((round(leg_miles.min(mile), 1), median(&mut window)));
        }
        mile += WINDOW_MI;
    }
    for i in 1..picked.len().saturating_sub(1) {
        let (prev, next) = (picked[i - 1].1, picked[i + 1].1);
        let lo = prev.min(next);
        if picked[i].1 < LONE_DIP_RATIO * lo && prev.max(next) <= 2.0 * lo {
            picked[i].1 = prev;
        }
    }
    let mut profile: Vec<Step> = Vec::new();
    for (at_mi, aadt) in picked {
        let rounded = (aadt / AADT_ROUND).round_ties_even() * AADT_ROUND;
        if rounded < AADT_ROUND {
            continue;
        }
        let lanes = lanes_at(at_mi).max(lane_floor(rounded, divided)).max(1);
        if profile
            .last()
            .is_some_and(|p| p.aadt == rounded && p.lanes == lanes)
        {
            continue;
        }
        profile.push(Step {
            at_mi,
            aadt: rounded,
            lanes,
        });
    }
    profile
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::osm::geo::LegLine;

    fn count(route: &str, aadt: f64, vertices: Vec<(f64, f64)>) -> Count {
        Count {
            agency: Agency::Ontario,
            aadt,
            year: 2019,
            route: Some(route.into()),
            vertices,
        }
    }

    #[test]
    fn leg_labels_give_their_route_numbers() {
        let set = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<HashSet<_>>();
        assert_eq!(leg_routes("Hwy 401 / A-20"), Some(set(&["401", "20"])));
        assert_eq!(leg_routes("QEW / Hwy 420"), Some(set(&["QEW", "420"])));
        assert_eq!(
            leg_routes("Route 2 / Trans-Canada Highway"),
            Some(set(&["2"]))
        );
        assert_eq!(leg_routes("Route 1A / Route 1"), Some(set(&["1A", "1"])));
        assert_eq!(leg_routes("QEW / Gardiner Expressway"), None);
        assert_eq!(leg_routes("Klondike Highway"), None);
        assert_eq!(normalise_route("0133"), "133");
    }

    #[test]
    fn a_parallel_section_votes_and_a_crossing_one_does_not() {
        // A 20-mile road due north.
        let line = LegLine::new(vec![(45.0, -79.0), (45.29, -79.0)]);
        let route = Route::new(&line, 20.0);
        let along = count("11", 12_000.0, vec![(45.0, -79.0005), (45.29, -79.0005)]);
        let across = count("11", 90_000.0, vec![(45.1, -79.05), (45.1, -78.95)]);
        let other = count("69", 50_000.0, vec![(45.0, -79.0005), (45.29, -79.0005)]);
        let routes = leg_routes("Hwy 11");
        let v = votes(&[along, across, other], &route, routes.as_ref());
        assert!(v.len() > 100, "{}", v.len());
        assert!(v.iter().all(|v| v.aadt == 12_000.0));
        let profile = assemble(&v, 20.0, false, |_| 1);
        assert_eq!(profile.len(), 1);
        assert_eq!(profile[0].aadt, 12_000.0);
        assert_eq!(profile[0].lanes, 1);
    }

    #[test]
    fn a_station_covers_halfway_to_its_neighbour() {
        let line = LegLine::new(vec![(45.0, -66.0), (45.58, -66.0)]);
        let route = Route::new(&line, 40.0);
        let a = count("2", 8_000.0, vec![(45.07, -66.0)]);
        let b = count("2", 20_000.0, vec![(45.5, -66.0)]);
        let v = votes(&[a, b], &route, leg_routes("Route 2").as_ref());
        let profile = assemble(&v, 40.0, true, |_| 2);
        assert_eq!(profile.first().map(|s| s.aadt), Some(8_000.0));
        assert_eq!(profile.last().map(|s| s.aadt), Some(20_000.0));
        assert!(profile.iter().all(|s| s.lanes == 2));
    }

    #[test]
    fn angles_ignore_direction() {
        assert_eq!(line_angle(10.0, 190.0), 0.0);
        assert_eq!(line_angle(0.0, 90.0), 90.0);
        assert!((line_angle(-170.0, 175.0) - 15.0).abs() < 1e-9);
    }
}
