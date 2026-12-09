//! Water between the road and a town, from the water areas, the coastline
//! and the road bridges in an OpenStreetMap extract.
//!
//! A town across wide water is not near the road, however short the
//! straight line: Hope, Alaska is under five miles from the Seward Highway
//! across Turnagain Arm and about eighty by road. The test has two halves.
//! The straight line from the road's nearest point to the town crosses
//! water at least [`MIN_SPAN_MI`] wide, and no road bridge or tunnel over
//! that same water lies within [`CROSSING_MI`] of where the line crosses
//! it. A river town with its bridge beside the road keeps its name.
//!
//! The water is read as edges, never as assembled polygons: the coastline
//! ways, the outlines of closed water ways and the member ways of water
//! multipolygons. A town sits on land, so walking the line from the town
//! back to the road, each edge of one body of water it crosses toggles
//! between land and water. A cut extract leaves a lake or the sea open at
//! its edge, but the edges near the line are all there, so the count holds.
//! A ferry is not a road and never joins the two sides.

use std::collections::HashMap;
use std::path::PathBuf;

use super::features::{self, tag, Select};
use crate::util::Result;
use crate::world::osm::geo::{haversine_m, M_PER_MI};

/// Narrower water than this, measured along the line, does not separate a
/// town from the road. See ROADMAP for the calibration.
pub const MIN_SPAN_MI: f64 = 0.25;
/// A road bridge or tunnel over the same water this close to where the
/// line crosses it joins the two sides.
pub const CROSSING_MI: f64 = 3.0;

/// Edges are filed in a grid of this many degrees.
const CELL_DEG: f64 = 0.05;
/// A bridge end this close to the water's edge is over that water.
const TOUCH_M: f64 = 25.0;

/// `(lat, lon)`.
type Pt = (f64, f64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Sea,
    Bay,
    Lake,
    River,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Sea => "sea",
            Kind::Bay => "bay",
            Kind::Lake => "lake",
            Kind::River => "river",
        }
    }
}

/// The kind of water an element's tags describe, if any. The coastline is
/// the sea's edge; a bay or strait is sea under another name.
pub fn water_kind(t: &[(&str, &str)]) -> Option<Kind> {
    let has = |k: &str| t.iter().find(|(tk, _)| *tk == k).map(|(_, v)| *v);
    if has("natural") == Some("coastline") {
        return Some(Kind::Sea);
    }
    if matches!(has("natural"), Some("bay" | "strait")) {
        return Some(Kind::Bay);
    }
    if has("waterway") == Some("riverbank") {
        return Some(Kind::River);
    }
    if has("waterway") == Some("dock") {
        return Some(Kind::Lake);
    }
    let water = has("water");
    if has("natural") != Some("water") && water.is_none() {
        return None;
    }
    Some(match water {
        Some(
            "river" | "canal" | "oxbow" | "stream" | "tidal" | "rapids" | "lock" | "ditch"
            | "drain" | "tidal_channel" | "moat",
        ) => Kind::River,
        Some("lagoon" | "bay" | "harbour" | "sea" | "strait" | "cove" | "fjord" | "sound") => {
            Kind::Bay
        }
        _ => Kind::Lake,
    })
}

/// Road classes a truck or a car can drive.
const DRIVEN: &[&str] = &[
    "motorway",
    "motorway_link",
    "trunk",
    "trunk_link",
    "primary",
    "primary_link",
    "secondary",
    "secondary_link",
    "tertiary",
    "tertiary_link",
    "unclassified",
    "residential",
    "living_street",
    "service",
    "road",
];

/// Whether a way is a driven road on a bridge or in a tunnel.
pub fn is_crossing(t: &[(&str, &str)]) -> bool {
    let has = |k: &str| t.iter().find(|(tk, _)| *tk == k).map(|(_, v)| *v);
    let on = |k: &str, off: &[&str]| has(k).is_some_and(|v| !off.contains(&v));
    has("highway").is_some_and(|h| DRIVEN.contains(&h))
        && (on("bridge", &["no"]) || on("tunnel", &["no", "building_passage"]))
}

#[derive(Debug, Clone)]
pub struct Body {
    pub kind: Kind,
    pub name: String,
}

#[derive(Debug, Clone, Copy)]
struct Edge {
    a: Pt,
    b: Pt,
    body: u32,
}

#[derive(Debug, Clone)]
struct Crossing {
    coords: Vec<Pt>,
    bodies: Vec<u32>,
}

/// One stretch of the line that lies over water.
#[derive(Debug, Clone)]
pub struct Span {
    pub kind: Kind,
    pub name: String,
    /// Miles of the line over this water.
    pub span_mi: f64,
    /// Miles from the middle of the stretch to the nearest road bridge or
    /// tunnel over the same water; `None` past twice [`CROSSING_MI`].
    pub crossing_mi: Option<f64>,
}

impl Span {
    /// Whether this water keeps the town from the road.
    pub fn separates(&self) -> bool {
        self.span_mi >= MIN_SPAN_MI && self.crossing_mi.is_none_or(|d| d > CROSSING_MI)
    }
}

#[derive(Default)]
pub struct Water {
    pub bodies: Vec<Body>,
    edges: Vec<Edge>,
    edge_cells: HashMap<(i64, i64), Vec<u32>>,
    crossings: Vec<Crossing>,
    crossing_cells: HashMap<(i64, i64), Vec<u32>>,
}

fn cell(p: Pt) -> (i64, i64) {
    (
        (p.0 / CELL_DEG).floor() as i64,
        (p.1 / CELL_DEG).floor() as i64,
    )
}

/// The cells a segment passes through, walked in half-cell steps.
fn cells_of(a: Pt, b: Pt) -> Vec<(i64, i64)> {
    let span = ((b.0 - a.0).abs().max((b.1 - a.1).abs()) / (CELL_DEG / 2.0)).ceil();
    let steps = (span as usize).max(1);
    let mut out: Vec<(i64, i64)> = (0..=steps)
        .map(|s| {
            let t = s as f64 / steps as f64;
            cell((a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1)))
        })
        .collect();
    out.dedup();
    out
}

/// Where segment `p`–`q` crosses segment `a`–`b`, as a fraction along
/// `p`–`q`, in flat degrees (a crossing is the same in any affine frame).
fn cross_t(p: Pt, q: Pt, a: Pt, b: Pt) -> Option<f64> {
    let r = (q.0 - p.0, q.1 - p.1);
    let s = (b.0 - a.0, b.1 - a.1);
    let den = r.0 * s.1 - r.1 * s.0;
    if den == 0.0 {
        return None;
    }
    let w = (a.0 - p.0, a.1 - p.1);
    let t = (w.0 * s.1 - w.1 * s.0) / den;
    let u = (w.0 * r.1 - w.1 * r.0) / den;
    ((0.0..1.0).contains(&t) && (0.0..1.0).contains(&u)).then_some(t)
}

/// Miles from `p` to the nearest point of segment `a`–`b` (the foot found in
/// flat degrees with longitude scaled to the latitude, then measured).
fn seg_mi(p: Pt, a: Pt, b: Pt) -> f64 {
    let k = p.0.to_radians().cos();
    let (dx, dy) = ((b.1 - a.1) * k, b.0 - a.0);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 {
        0.0
    } else {
        ((((p.1 - a.1) * k) * dx + (p.0 - a.0) * dy) / len2).clamp(0.0, 1.0)
    };
    let foot = (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1));
    haversine_m(p.0, p.1, foot.0, foot.1) / M_PER_MI
}

impl Water {
    /// Water from `bodies` (each a kind, a name and its ways' points) and
    /// road crossings (each a bridge or tunnel way's points).
    pub fn from_parts(bodies: Vec<(Kind, String, Vec<Vec<Pt>>)>, crossings: Vec<Vec<Pt>>) -> Self {
        let mut w = Water::default();
        for (kind, name, ways) in bodies {
            let id = w.bodies.len() as u32;
            w.bodies.push(Body { kind, name });
            for way in ways {
                for pair in way.windows(2) {
                    let e = w.edges.len() as u32;
                    w.edges.push(Edge {
                        a: pair[0],
                        b: pair[1],
                        body: id,
                    });
                    for c in cells_of(pair[0], pair[1]) {
                        w.edge_cells.entry(c).or_default().push(e);
                    }
                }
            }
        }
        for coords in crossings {
            let bodies = w.bodies_under(&coords);
            if bodies.is_empty() {
                continue;
            }
            let id = w.crossings.len() as u32;
            for pair in coords.windows(2) {
                for c in cells_of(pair[0], pair[1]) {
                    let slot = w.crossing_cells.entry(c).or_default();
                    if slot.last() != Some(&id) {
                        slot.push(id);
                    }
                }
            }
            w.crossings.push(Crossing { coords, bodies });
        }
        w
    }

    /// The bodies of water a road way crosses or ends at the edge of.
    fn bodies_under(&self, coords: &[Pt]) -> Vec<u32> {
        let mut out = Vec::new();
        for pair in coords.windows(2) {
            for c in cells_of(pair[0], pair[1]) {
                for &e in self.edge_cells.get(&c).into_iter().flatten() {
                    let edge = self.edges[e as usize];
                    let meets = cross_t(pair[0], pair[1], edge.a, edge.b).is_some()
                        || [pair[0], pair[1]]
                            .iter()
                            .any(|&p| seg_mi(p, edge.a, edge.b) * M_PER_MI <= TOUCH_M);
                    if meets && !out.contains(&edge.body) {
                        out.push(edge.body);
                    }
                }
            }
        }
        out
    }

    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }

    pub fn crossing_count(&self) -> usize {
        self.crossings.len()
    }

    /// Read the water and the road crossings from extracts holding the
    /// water tags (`natural=water|coastline|bay|strait`, `water=*`,
    /// `waterway=riverbank|dock`) and the driven highways on a bridge or in
    /// a tunnel.
    pub fn read(paths: &[PathBuf]) -> Result<Self> {
        let way = |t: &[(&str, &str)]| water_kind(t).is_some() || is_crossing(t);
        let relation = |t: &[(&str, &str)]| {
            let has = |k: &str| t.iter().find(|(tk, _)| *tk == k).map(|(_, v)| *v);
            matches!(has("type"), Some("multipolygon")) && water_kind(t).is_some()
        };
        let found = features::read(
            paths,
            &Select {
                node: None,
                way: Some(&way),
                relation: Some(&relation),
            },
        )?;
        let mut sea: Vec<Vec<Pt>> = Vec::new();
        let mut bodies: Vec<(Kind, String, Vec<Vec<Pt>>)> = Vec::new();
        let mut crossings = Vec::new();
        for w in found.ways {
            let t: Vec<(&str, &str)> = w
                .tags
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            if is_crossing(&t) {
                crossings.push(w.coords.clone());
            }
            match water_kind(&t) {
                Some(Kind::Sea) => sea.push(w.coords),
                Some(kind) if w.coords.len() > 3 && w.coords.first() == w.coords.last() => {
                    let name = tag(&w.tags, "name").unwrap_or("").to_string();
                    bodies.push((kind, name, vec![w.coords]));
                }
                _ => {}
            }
        }
        for r in found.relations {
            let t: Vec<(&str, &str)> = r
                .tags
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            let Some(kind) = water_kind(&t) else { continue };
            let name = tag(&r.tags, "name").unwrap_or("").to_string();
            bodies.push((kind, name, r.members.into_iter().map(|(_, c)| c).collect()));
        }
        if !sea.is_empty() {
            bodies.push((Kind::Sea, String::new(), sea));
        }
        Ok(Self::from_parts(bodies, crossings))
    }

    /// The stretches of the straight line from `road` to `place` that lie
    /// over water, widest first.
    pub fn spans(&self, road: Pt, place: Pt) -> Vec<Span> {
        let mut hits: HashMap<u32, Vec<f64>> = HashMap::new();
        let mut seen: Vec<u32> = Vec::new();
        for c in cells_of(road, place) {
            for &e in self.edge_cells.get(&c).into_iter().flatten() {
                if seen.contains(&e) {
                    continue;
                }
                seen.push(e);
                let edge = self.edges[e as usize];
                if let Some(t) = cross_t(road, place, edge.a, edge.b) {
                    hits.entry(edge.body).or_default().push(t);
                }
            }
        }
        let line_mi = haversine_m(road.0, road.1, place.0, place.1) / M_PER_MI;
        let mut out = Vec::new();
        for (body, mut ts) in hits {
            // The town is on land: walk from its end, toggling at each edge.
            ts.sort_by(|a, b| b.total_cmp(a));
            for pair in ts.chunks(2) {
                let (hi, lo) = (pair[0], pair.get(1).copied().unwrap_or(0.0));
                let span_mi = (hi - lo) * line_mi;
                let t = (hi + lo) / 2.0;
                let mid = (
                    road.0 + t * (place.0 - road.0),
                    road.1 + t * (place.1 - road.1),
                );
                let b = &self.bodies[body as usize];
                out.push(Span {
                    kind: b.kind,
                    name: b.name.clone(),
                    span_mi,
                    crossing_mi: self.nearest_crossing(body, mid),
                });
            }
        }
        out.sort_by(|a, b| b.span_mi.total_cmp(&a.span_mi));
        out
    }

    /// The water that keeps `place` from the road at `road`, if any.
    pub fn separating(&self, road: Pt, place: Pt) -> Option<Span> {
        self.spans(road, place).into_iter().find(Span::separates)
    }

    /// Miles from `p` to the nearest road bridge or tunnel over `body`,
    /// searched out to twice [`CROSSING_MI`].
    fn nearest_crossing(&self, body: u32, p: Pt) -> Option<f64> {
        let reach_mi = 2.0 * CROSSING_MI;
        let dlat = reach_mi / 69.0;
        let dlon = dlat / p.0.to_radians().cos().max(0.05);
        let (lo, hi) = (
            cell((p.0 - dlat, p.1 - dlon)),
            cell((p.0 + dlat, p.1 + dlon)),
        );
        let mut best: Option<f64> = None;
        let mut seen: Vec<u32> = Vec::new();
        for y in lo.0..=hi.0 {
            for x in lo.1..=hi.1 {
                for &i in self.crossing_cells.get(&(y, x)).into_iter().flatten() {
                    if seen.contains(&i) {
                        continue;
                    }
                    seen.push(i);
                    let c = &self.crossings[i as usize];
                    if !c.bodies.contains(&body) {
                        continue;
                    }
                    let d = c
                        .coords
                        .windows(2)
                        .map(|s| seg_mi(p, s[0], s[1]))
                        .fold(f64::INFINITY, f64::min);
                    if d <= reach_mi && best.is_none_or(|b| d < b) {
                        best = Some(d);
                    }
                }
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A river 0.01 degree (about 0.7 mile) wide running north and south at
    /// longitude -100, from latitude 40 to 41.
    fn river() -> (Kind, String, Vec<Vec<Pt>>) {
        let ring = vec![
            (40.0, -100.005),
            (41.0, -100.005),
            (41.0, -99.995),
            (40.0, -99.995),
            (40.0, -100.005),
        ];
        (Kind::River, "Wide River".into(), vec![ring])
    }

    #[test]
    fn a_town_across_water_with_no_bridge_is_separated() {
        let w = Water::from_parts(vec![river()], vec![]);
        let s = w
            .separating((40.5, -100.05), (40.5, -99.95))
            .expect("separated");
        assert_eq!(s.kind, Kind::River);
        assert!((s.span_mi - 0.53).abs() < 0.02, "{}", s.span_mi);
        assert_eq!(s.crossing_mi, None);
    }

    #[test]
    fn a_bridge_close_by_joins_the_two_sides() {
        let bridge = vec![(40.52, -100.006), (40.52, -99.994)];
        let w = Water::from_parts(vec![river()], vec![bridge]);
        let spans = w.spans((40.5, -100.05), (40.5, -99.95));
        assert_eq!(spans.len(), 1);
        assert!(spans[0].crossing_mi.is_some_and(|d| d < 1.5));
        assert!(w.separating((40.5, -100.05), (40.5, -99.95)).is_none());
    }

    #[test]
    fn a_bridge_over_other_water_does_not_count() {
        let pond = vec![
            (40.6, -100.2),
            (40.61, -100.2),
            (40.61, -100.19),
            (40.6, -100.19),
            (40.6, -100.2),
        ];
        let bridge = vec![(40.605, -100.21), (40.605, -100.18)];
        let w = Water::from_parts(
            vec![river(), (Kind::Lake, "Pond".into(), vec![pond])],
            vec![bridge],
        );
        assert!(w.separating((40.5, -100.05), (40.5, -99.95)).is_some());
    }

    #[test]
    fn a_town_on_the_same_bank_is_not_separated() {
        let w = Water::from_parts(vec![river()], vec![]);
        assert!(w.spans((40.5, -100.05), (40.6, -100.02)).is_empty());
    }

    #[test]
    fn narrow_water_does_not_separate() {
        let creek = vec![
            (40.0, -100.0005),
            (41.0, -100.0005),
            (41.0, -99.9995),
            (40.0, -99.9995),
            (40.0, -100.0005),
        ];
        let w = Water::from_parts(vec![(Kind::River, String::new(), vec![creek])], vec![]);
        let spans = w.spans((40.5, -100.05), (40.5, -99.95));
        assert_eq!(spans.len(), 1);
        assert!(w.separating((40.5, -100.05), (40.5, -99.95)).is_none());
    }

    #[test]
    fn a_road_on_a_bridge_counts_from_the_town_end() {
        // The road's nearest point is out on its own bridge over the river:
        // the line leaves the water once, at the town's bank.
        let bridge = vec![(40.5, -100.006), (40.5, -99.994)];
        let w = Water::from_parts(vec![river()], vec![bridge]);
        let spans = w.spans((40.5, -100.0), (40.5, -99.95));
        assert_eq!(spans.len(), 1);
        assert!(spans[0].crossing_mi.is_some_and(|d| d < 0.1));
    }

    #[test]
    fn the_coastline_is_read_as_the_sea() {
        assert_eq!(water_kind(&[("natural", "coastline")]), Some(Kind::Sea));
        assert_eq!(
            water_kind(&[("natural", "water"), ("water", "river")]),
            Some(Kind::River)
        );
        assert_eq!(water_kind(&[("natural", "water")]), Some(Kind::Lake));
        assert_eq!(water_kind(&[("waterway", "riverbank")]), Some(Kind::River));
        assert_eq!(water_kind(&[("highway", "primary")]), None);
        assert!(is_crossing(&[("highway", "primary"), ("bridge", "yes")]));
        assert!(!is_crossing(&[("highway", "footway"), ("bridge", "yes")]));
        assert!(!is_crossing(&[("highway", "primary"), ("bridge", "no")]));
        assert!(is_crossing(&[("highway", "trunk"), ("tunnel", "yes")]));
    }
}
