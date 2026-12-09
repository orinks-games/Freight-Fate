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

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use super::features::{self, tag, Select};
use crate::util::Result;
use crate::world::osm::geo::{haversine_m, M_PER_MI};

/// Narrower water than this, measured along the line, does not separate a
/// town from the road. See ROADMAP for the calibration.
pub const MIN_SPAN_MI: f64 = 0.25;
/// How far past the road and the town a way across the water is looked
/// for: a bridge or the end of a lake inside this margin joins the two
/// sides.
pub const CROSSING_MI: f64 = 4.0;

/// A bridge or tunnel shorter than this, end to end, counts only where it
/// spans its water bank to bank, and never for the sea: the culvert-sized
/// bridges at every creek mouth on a coast would otherwise count as ways
/// across the sea.
pub const MIN_CROSSING_M: f64 = 100.0;
/// A water whose box is no wider than this, corner to corner, is taken to
/// lie whole in the extract, so a point can be tested for being inside it.
const SMALL_WATER_MI: f64 = 10.0;
/// The grid the way round the end of a water is searched on, in metres.
const ROUND_CELL_M: f64 = 50.0;
/// How far to look for a crossing; the report shows distances out to here.
const SEARCH_MI: f64 = 15.0;
/// Edges are filed in a grid of this many degrees.
const CELL_DEG: f64 = 0.05;
/// A flood from the road that fills no more squares than this (2.5 square
/// kilometres) is a pond the road point was drawn inside.
const POND_SQUARES: usize = 1000;
/// How many grid squares a bridge end may step outward to reach land.
const LAND_STEPS: i64 = 8;
/// A road point this close to a bridge is on it.
const ON_BRIDGE_M: f64 = 100.0;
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
    /// Its edges, `edges[first..end]`.
    first: u32,
    end: u32,
    /// `(min_lat, min_lon, max_lat, max_lon)`.
    bbox: (f64, f64, f64, f64),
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
    structure: u32,
}

/// A bridge or tunnel as a whole: its length and the points where it meets
/// the road on land.
#[derive(Debug, Clone, Default)]
struct Structure {
    length_m: f64,
    ends: Vec<Pt>,
    centre: Pt,
}

/// One stretch of the line that lies over water.
#[derive(Debug, Clone)]
pub struct Span {
    pub kind: Kind,
    pub name: String,
    /// Miles of the line over this water.
    pub span_mi: f64,
    /// Miles from the middle of the stretch to the nearest road bridge or
    /// tunnel over the same water; `None` past fifteen miles.
    pub crossing_mi: Option<f64>,
    /// Whether the road reaches the town round the end of this water or
    /// over a bridge, within [`CROSSING_MI`] of the line.
    pub way_across: bool,
}

impl Span {
    /// Whether this water keeps the town from the road. Both tests must
    /// agree: the land flood finds no way across, and no bridge over the
    /// same water lies within [`CROSSING_MI`] of the stretch. The flood
    /// alone misses a bridge whose ends it cannot place on its grid; the
    /// distance alone counts a bridge that only reaches an island.
    pub fn separates(&self) -> bool {
        self.span_mi >= MIN_SPAN_MI
            && !self.way_across
            && self.crossing_mi.is_none_or(|d| d > CROSSING_MI)
    }
}

#[derive(Default)]
pub struct Water {
    pub bodies: Vec<Body>,
    edges: Vec<Edge>,
    edge_cells: HashMap<(i64, i64), Vec<u32>>,
    crossings: Vec<Crossing>,
    structures: Vec<Structure>,
    crossing_cells: HashMap<(i64, i64), Vec<u32>>,
    /// Each body's connected water: bodies that share a point are one
    /// water (a river mapped in pieces, a bay that opens onto the sea).
    water_of: Vec<u32>,
}

fn find(parent: &mut [u32], mut x: u32) -> u32 {
    while parent[x as usize] != x {
        let up = parent[parent[x as usize] as usize];
        parent[x as usize] = up;
        x = up;
    }
    x
}

fn point_key(p: Pt) -> (i64, i64) {
    ((p.0 * 1e7).round() as i64, (p.1 * 1e7).round() as i64)
}

/// The whole structure each way belongs to: bridge and tunnel ways that
/// meet end to end are one structure (a long bridge is often mapped as
/// several ways, one per span or carriageway joint). Gives each way's
/// structure number, and each structure's length in metres and loose ends.
fn structures(ways: &[Vec<Pt>]) -> (Vec<u32>, Vec<Structure>) {
    let mut parent: Vec<u32> = (0..ways.len() as u32).collect();
    let mut ends: HashMap<(i64, i64), u32> = HashMap::new();
    for (i, w) in ways.iter().enumerate() {
        for p in [w.first(), w.last()].into_iter().flatten() {
            let here = *ends.entry(point_key(*p)).or_insert(i as u32);
            let (a, b) = (find(&mut parent, here), find(&mut parent, i as u32));
            if a != b {
                parent[a.max(b) as usize] = a.min(b);
            }
        }
    }
    let mut number: HashMap<u32, u32> = HashMap::new();
    let mut out: Vec<Structure> = Vec::new();
    let mut uses: Vec<HashMap<(i64, i64), (Pt, u32)>> = Vec::new();
    let mut of_way = Vec::with_capacity(ways.len());
    for (i, w) in ways.iter().enumerate() {
        let root = find(&mut parent, i as u32);
        let id = *number.entry(root).or_insert_with(|| {
            out.push(Structure::default());
            uses.push(HashMap::new());
            out.len() as u32 - 1
        });
        of_way.push(id);
        let st = &mut out[id as usize];
        st.length_m += w
            .windows(2)
            .map(|s| haversine_m(s[0].0, s[0].1, s[1].0, s[1].1))
            .sum::<f64>();
        for p in [w.first(), w.last()].into_iter().flatten() {
            uses[id as usize].entry(point_key(*p)).or_insert((*p, 0)).1 += 1;
        }
    }
    for (st, used) in out.iter_mut().zip(uses) {
        st.ends = used
            .into_values()
            .filter(|&(_, n)| n == 1)
            .map(|(p, _)| p)
            .collect();
        st.ends
            .sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let n = st.ends.len().max(1) as f64;
        st.centre = st
            .ends
            .iter()
            .fold((0.0, 0.0), |c, p| (c.0 + p.0 / n, c.1 + p.1 / n));
    }
    (of_way, out)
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
            let first = w.edges.len() as u32;
            let bbox = ways
                .iter()
                .flatten()
                .fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |b, p| {
                    (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1))
                });
            for way in &ways {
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
            let end = w.edges.len() as u32;
            w.bodies.push(Body {
                kind,
                name,
                first,
                end,
                bbox,
            });
        }
        w.join_waters();
        let (of_way, structures) = structures(&crossings);
        for (coords, structure) in crossings.into_iter().zip(of_way) {
            let bodies = if structures[structure as usize].length_m < MIN_CROSSING_M {
                w.bodies_spanned(&coords)
            } else {
                w.bodies_under(&coords)
            };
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
            w.crossings.push(Crossing {
                coords,
                bodies,
                structure,
            });
        }
        w.structures = structures;
        w
    }

    /// Join bodies that share a point into one water.
    fn join_waters(&mut self) {
        let mut parent: Vec<u32> = (0..self.bodies.len() as u32).collect();
        for (&c, list) in &self.edge_cells {
            let mut first: HashMap<(i64, i64), u32> = HashMap::new();
            for &e in list {
                let edge = self.edges[e as usize];
                for p in [edge.a, edge.b] {
                    if cell(p) != c {
                        continue;
                    }
                    let here = *first.entry(point_key(p)).or_insert(edge.body);
                    if here != edge.body {
                        let (a, b) = (find(&mut parent, here), find(&mut parent, edge.body));
                        if a != b {
                            parent[a.max(b) as usize] = a.min(b);
                        }
                    }
                }
            }
        }
        self.water_of = (0..self.bodies.len() as u32)
            .map(|b| find(&mut parent, b))
            .collect();
    }

    /// Whether the road at `from` reaches the town at `to` without a boat:
    /// over land round the end of `water` (a lake's end, the head of a
    /// cove), or over a road bridge or tunnel. The edges of the water are
    /// drawn as walls on a grid of [`ROUND_CELL_M`] squares that reaches
    /// [`CROSSING_MI`] past both ends; each bridge joins the squares at its
    /// two ends; and the land is flooded from the road to see whether it
    /// reaches the town. A bridge out to an island joins the island and no
    /// more.
    fn way_across(&self, water: u32, from: Pt, to: Pt) -> bool {
        let centre = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
        let k = centre.0.to_radians().cos().max(0.05);
        let m_per_deg = M_PER_MI * 69.09;
        let reach_mi = haversine_m(from.0, from.1, to.0, to.1) / M_PER_MI / 2.0 + CROSSING_MI;
        let half = (reach_mi * M_PER_MI / ROUND_CELL_M).ceil() as i64;
        let n = (2 * half + 1) as usize;
        let to_cell = |p: Pt| -> (i64, i64) {
            let x = ((p.1 - centre.1) * k * m_per_deg / ROUND_CELL_M).round() as i64 + half;
            let y = ((p.0 - centre.0) * m_per_deg / ROUND_CELL_M).round() as i64 + half;
            (x, y)
        };
        let inside = |(x, y): (i64, i64)| x >= 0 && y >= 0 && x < n as i64 && y < n as i64;
        let mut wall = vec![false; n * n];
        let dlat = reach_mi / 69.09;
        let dlon = dlat / k;
        let (lo, hi) = (
            cell((centre.0 - dlat, centre.1 - dlon)),
            cell((centre.0 + dlat, centre.1 + dlon)),
        );
        // An edge filed under two cells is drawn twice; that does no harm.
        for y in lo.0..=hi.0 {
            for x in lo.1..=hi.1 {
                for &e in self.edge_cells.get(&(y, x)).into_iter().flatten() {
                    let edge = self.edges[e as usize];
                    if self.water_of[edge.body as usize] != water {
                        continue;
                    }
                    let (a, b) = (to_cell(edge.a), to_cell(edge.b));
                    let steps = ((b.0 - a.0).abs().max((b.1 - a.1).abs()) * 2).max(1);
                    let mut last = a;
                    for s in 0..=steps {
                        let t = s as f64 / steps as f64;
                        let p = (
                            edge.a.0 + t * (edge.b.0 - edge.a.0),
                            edge.a.1 + t * (edge.b.1 - edge.a.1),
                        );
                        let c = to_cell(p);
                        // A diagonal step also fills the corner square, so
                        // the flood cannot slip between two wall squares.
                        for q in [c, (last.0, c.1)] {
                            if inside(q) {
                                wall[q.1 as usize * n + q.0 as usize] = true;
                            }
                        }
                        last = c;
                    }
                }
            }
        }
        // A point drawn onto a wall moves to the nearest open square.
        let open = |p: Pt| -> Option<(i64, i64)> {
            let c = to_cell(p);
            (0..=2i64).find_map(|r| {
                (-r..=r)
                    .flat_map(|dy| (-r..=r).map(move |dx| (c.0 + dx, c.1 + dy)))
                    .find(|&q| inside(q) && !wall[q.1 as usize * n + q.0 as usize])
            })
        };
        let (Some(start), Some(goal)) = (open(from), open(to)) else {
            return false;
        };
        let index = |c: (i64, i64)| c.1 as usize * n + c.0 as usize;
        let mut links: HashMap<usize, Vec<(i64, i64)>> = HashMap::new();
        let mut starts = vec![start];
        let mut structures_seen: HashSet<u32> = HashSet::new();
        let mut seen: HashSet<u32> = HashSet::new();
        for y in lo.0..=hi.0 {
            for x in lo.1..=hi.1 {
                for &i in self.crossing_cells.get(&(y, x)).into_iter().flatten() {
                    if !seen.insert(i) {
                        continue;
                    }
                    let crossing = &self.crossings[i as usize];
                    let on_it = crossing
                        .coords
                        .windows(2)
                        .any(|s| seg_mi(from, s[0], s[1]) * M_PER_MI <= ON_BRIDGE_M);
                    if !structures_seen.insert(crossing.structure) && !on_it {
                        continue;
                    }
                    let st = &self.structures[crossing.structure as usize];
                    // Each end steps outward, away from the middle of the
                    // structure, up to [`LAND_STEPS`] squares, and every open
                    // square on the way counts as its landing: a bridge over a
                    // river narrower than a square lands on its own bank, and
                    // an end drawn into a sliver between two mapped shores
                    // still reaches the land beyond.
                    let land = |p: Pt| -> Vec<(i64, i64)> {
                        let c = st.centre;
                        let (dy, dx) = ((p.0 - c.0) * m_per_deg, (p.1 - c.1) * k * m_per_deg);
                        let len = dy.hypot(dx).max(1.0);
                        (0..=LAND_STEPS)
                            .filter_map(|step| {
                                let d = step as f64 * ROUND_CELL_M / len;
                                let q = to_cell((p.0 + d * (p.0 - c.0), p.1 + d * (p.1 - c.1)));
                                (inside(q) && !wall[index(q)]).then_some(q)
                            })
                            .collect()
                    };
                    let landed: Vec<(i64, i64)> = st.ends.iter().flat_map(|&p| land(p)).collect();
                    // A road on this bridge starts from all of its ends.
                    if on_it {
                        starts.extend(landed.iter().copied());
                    }
                    if let Some((&hub, rest)) = landed.split_first() {
                        for &c in rest {
                            links.entry(index(hub)).or_default().push(c);
                            links.entry(index(c)).or_default().push(hub);
                        }
                    }
                }
            }
        }
        let mut seen_cell = vec![false; n * n];
        for &c in &starts {
            seen_cell[index(c)] = true;
        }
        let mut queue = std::collections::VecDeque::from(starts);
        // A road point drawn inside a pond (a causeway, a loose route line)
        // floods only the pond; it then starts again from the nearest land
        // outside it.
        for _ in 0..3 {
            let mut flooded = 0usize;
            while let Some((x, y)) = queue.pop_front() {
                if (x, y) == goal {
                    return true;
                }
                flooded += 1;
                let over = links.get(&index((x, y))).into_iter().flatten().copied();
                let next = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .map(|(dx, dy)| (x + dx, y + dy))
                    .into_iter()
                    .filter(|&c| inside(c) && !wall[index(c)]);
                for c in next.chain(over) {
                    if !seen_cell[index(c)] {
                        seen_cell[index(c)] = true;
                        queue.push_back(c);
                    }
                }
            }
            if flooded > POND_SQUARES {
                break;
            }
            let outside = (1..=LAND_STEPS * 2).find_map(|r| {
                (-r..=r)
                    .flat_map(|dy| (-r..=r).map(move |dx| (start.0 + dx, start.1 + dy)))
                    .find(|&q| inside(q) && !wall[index(q)] && !seen_cell[index(q)])
            });
            let Some(c) = outside else { break };
            seen_cell[index(c)] = true;
            queue.push_back(c);
        }
        false
    }

    /// The waters a short road way spans bank to bank: it crosses their
    /// edges at least twice. A short bridge over a narrow river or the neck of
    /// a lake is a way across it; one that only touches a lake shore is not.
    /// The sea and its bays are left out, because the coastline runs up every
    /// tidal creek and a creek-mouth bridge is no way across a bay.
    fn bodies_spanned(&self, coords: &[Pt]) -> Vec<u32> {
        let mut hits: HashMap<u32, (u32, u32)> = HashMap::new();
        let mut seen: HashSet<u32> = HashSet::new();
        for pair in coords.windows(2) {
            seen.clear();
            for c in cells_of(pair[0], pair[1]) {
                for &e in self.edge_cells.get(&c).into_iter().flatten() {
                    if !seen.insert(e) {
                        continue;
                    }
                    let edge = self.edges[e as usize];
                    if cross_t(pair[0], pair[1], edge.a, edge.b).is_some() {
                        let water = self.water_of[edge.body as usize];
                        hits.entry(water).or_insert((edge.body, 0)).1 += 1;
                    }
                }
            }
        }
        hits.into_values()
            .filter(|&(body, n)| {
                n >= 2 && !matches!(self.bodies[body as usize].kind, Kind::Sea | Kind::Bay)
            })
            .map(|(body, _)| body)
            .collect()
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
        if self.in_small_water(place) {
            return Vec::new();
        }
        let mut hits: HashMap<u32, Vec<f64>> = HashMap::new();
        let mut seen: HashSet<u32> = HashSet::new();
        for c in cells_of(road, place) {
            for &e in self.edge_cells.get(&c).into_iter().flatten() {
                if !seen.insert(e) {
                    continue;
                }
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
            let water = self.water_of[body as usize];
            for pair in ts.chunks(2) {
                let (hi, lo) = (pair[0], pair.get(1).copied().unwrap_or(0.0));
                let span_mi = (hi - lo) * line_mi;
                let t = (hi + lo) / 2.0;
                let mid = (
                    road.0 + t * (place.0 - road.0),
                    road.1 + t * (place.1 - road.1),
                );
                let b = &self.bodies[body as usize];
                let worth = span_mi >= MIN_SPAN_MI;
                out.push(Span {
                    kind: b.kind,
                    name: b.name.clone(),
                    span_mi,
                    crossing_mi: worth.then(|| self.nearest_crossing(water, mid)).flatten(),
                    way_across: worth && self.way_across(water, road, place),
                });
            }
        }
        out.sort_by(|a, b| b.span_mi.total_cmp(&a.span_mi));
        out
    }

    /// Whether `p` lies inside a lake small enough for the extract to hold
    /// all of it. A place point mapped out on its own lake (Woodmoor,
    /// Colorado; Lake Chaffee, Connecticut) would turn the count inside out,
    /// so such a place is not judged.
    fn in_small_water(&self, p: Pt) -> bool {
        let reach = (SMALL_WATER_MI / 69.0 / CELL_DEG).ceil() as i64;
        let home = cell(p);
        let mut bodies: HashSet<u32> = HashSet::new();
        for dx in 0..=reach {
            for &e in self
                .edge_cells
                .get(&(home.0, home.1 + dx))
                .into_iter()
                .flatten()
            {
                bodies.insert(self.edges[e as usize].body);
            }
        }
        bodies.into_iter().any(|b| {
            let body = &self.bodies[b as usize];
            let (y0, x0, y1, x1) = body.bbox;
            let inside_box = p.0 >= y0 && p.0 <= y1 && p.1 >= x0 && p.1 <= x1;
            let small = haversine_m(y0, x0, y1, x1) / M_PER_MI <= SMALL_WATER_MI;
            if !inside_box || !small || body.kind == Kind::Sea {
                return false;
            }
            let crossings = self.edges[body.first as usize..body.end as usize]
                .iter()
                .filter(|e| {
                    (e.a.0 > p.0) != (e.b.0 > p.0)
                        && e.a.1 + (p.0 - e.a.0) * (e.b.1 - e.a.1) / (e.b.0 - e.a.0) > p.1
                })
                .count();
            crossings % 2 == 1
        })
    }

    /// The water that keeps `place` from the road at `road`, if any.
    pub fn separating(&self, road: Pt, place: Pt) -> Option<Span> {
        self.spans(road, place).into_iter().find(Span::separates)
    }

    /// Miles from `p` to the nearest road bridge or tunnel over `body`,
    /// searched out to fifteen miles.
    fn nearest_crossing(&self, water: u32, p: Pt) -> Option<f64> {
        let reach_mi = SEARCH_MI;
        let dlat = reach_mi / 69.0;
        let dlon = dlat / p.0.to_radians().cos().max(0.05);
        let (lo, hi) = (
            cell((p.0 - dlat, p.1 - dlon)),
            cell((p.0 + dlat, p.1 + dlon)),
        );
        let mut best: Option<f64> = None;
        let mut seen: HashSet<u32> = HashSet::new();
        for y in lo.0..=hi.0 {
            for x in lo.1..=hi.1 {
                for &i in self.crossing_cells.get(&(y, x)).into_iter().flatten() {
                    if !seen.insert(i) {
                        continue;
                    }
                    let c = &self.crossings[i as usize];
                    if !c.bodies.iter().any(|&b| self.water_of[b as usize] == water) {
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
    fn a_creek_bridge_at_the_shore_is_not_a_way_across() {
        // A 40 m bridge whose end sits on the river's bank, as a creek
        // bridge at a river mouth does.
        let creek = vec![(40.52, -100.0055), (40.52, -100.0050)];
        let w = Water::from_parts(vec![river()], vec![creek]);
        assert!(w.separating((40.5, -100.05), (40.5, -99.95)).is_some());
        // Two ways that meet end to end over the water are one bridge.
        let halves = vec![
            vec![(40.52, -100.006), (40.52, -100.0)],
            vec![(40.52, -100.0), (40.52, -99.994)],
        ];
        let w = Water::from_parts(vec![river()], halves);
        assert!(w.separating((40.5, -100.05), (40.5, -99.95)).is_none());
    }

    #[test]
    fn a_short_bridge_over_the_river_into_a_lake_is_a_way_across() {
        // A lake fed by a river 50 m wide; a 68 m bridge crosses the river
        // 3.5 miles from the town's line.
        let lake = vec![
            (40.0, -100.005),
            (40.5, -100.005),
            (40.5, -100.0003),
            (40.5, -99.9997),
            (40.5, -99.995),
            (40.0, -99.995),
            (40.0, -100.005),
        ];
        let feed = vec![
            (40.5, -100.0003),
            (41.0, -100.0003),
            (41.0, -99.9997),
            (40.5, -99.9997),
            (40.5, -100.0003),
        ];
        let bodies = || {
            vec![
                (Kind::Lake, "Long Lake".to_string(), vec![lake.clone()]),
                (Kind::River, "Feed River".to_string(), vec![feed.clone()]),
            ]
        };
        let (road, town) = ((40.46, -100.05), (40.46, -99.95));
        let alone = Water::from_parts(bodies(), Vec::new());
        assert!(alone.separating(road, town).is_some());
        let bridge = vec![(40.51, -100.0004), (40.51, -99.9996)];
        let bridged = Water::from_parts(bodies(), vec![bridge]);
        assert!(bridged.separating(road, town).is_none());
    }

    #[test]
    fn a_bridge_out_to_an_island_is_no_way_across_but_keeps_the_name() {
        let (kind, name, mut rings) = river();
        rings.push(vec![
            (40.49, -100.002),
            (40.51, -100.002),
            (40.51, -99.998),
            (40.49, -99.998),
            (40.49, -100.002),
        ]);
        let to_island = vec![(40.5, -100.006), (40.5, -100.0015)];
        let w = Water::from_parts(vec![(kind, name, rings)], vec![to_island]);
        let (road, town) = ((40.48, -100.05), (40.48, -99.95));
        assert!(w.spans(road, town).iter().all(|s| !s.way_across));
        // The bridge is close, so the town is kept: the map errs towards
        // naming a town over dropping one.
        assert!(w.separating(road, town).is_none());
    }

    #[test]
    fn a_road_point_drawn_in_a_pond_starts_from_the_land_round_it() {
        // A pond about 170 m across under the road point, and a lake between
        // the road and the town that the road can go round.
        let pond = vec![
            (40.499, -100.051),
            (40.501, -100.051),
            (40.501, -100.049),
            (40.499, -100.049),
            (40.499, -100.051),
        ];
        let lake = vec![
            (40.49, -100.01),
            (40.51, -100.01),
            (40.51, -99.99),
            (40.49, -99.99),
            (40.49, -100.01),
        ];
        // Mapped as one water, the pond is walled in the same flood.
        let w = Water::from_parts(
            vec![(Kind::Lake, "Round Lake".into(), vec![pond, lake])],
            Vec::new(),
        );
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
    fn a_lake_the_road_can_go_round_does_not_separate() {
        // A lake two miles across: the far shore is a short drive round.
        let lake = vec![
            (40.49, -100.02),
            (40.51, -100.02),
            (40.51, -99.98),
            (40.49, -99.98),
            (40.49, -100.02),
        ];
        let w = Water::from_parts(vec![(Kind::Lake, "Round Lake".into(), vec![lake])], vec![]);
        let spans = w.spans((40.5, -100.05), (40.5, -99.95));
        assert_eq!(spans.len(), 1);
        assert!(spans[0].way_across);
        assert!(w.separating((40.5, -100.05), (40.5, -99.95)).is_none());
    }

    #[test]
    fn a_bridge_counts_for_a_river_mapped_in_pieces() {
        // Two pieces of one river meet under the bridge; the line crosses
        // the southern piece.
        let piece = |lo: f64, hi: f64| {
            vec![
                (lo, -100.005),
                (hi, -100.005),
                (hi, -99.995),
                (lo, -99.995),
                (lo, -100.005),
            ]
        };
        let bridge = vec![(40.6, -100.006), (40.6, -99.994)];
        let w = Water::from_parts(
            vec![
                (Kind::River, String::new(), vec![piece(40.0, 40.6)]),
                (Kind::River, String::new(), vec![piece(40.6, 41.0)]),
            ],
            vec![bridge],
        );
        // Only the northern piece's edges meet the bridge, yet it counts.
        let spans = w.spans((40.57, -100.05), (40.57, -99.95));
        assert!(spans[0].crossing_mi.is_some_and(|d| d < 2.5));
        assert!(w.separating((40.57, -100.05), (40.57, -99.95)).is_none());
    }

    #[test]
    fn a_place_mapped_out_on_its_own_lake_is_not_judged() {
        let lake = vec![
            (40.49, -100.02),
            (40.51, -100.02),
            (40.51, -99.98),
            (40.49, -99.98),
            (40.49, -100.02),
        ];
        let w = Water::from_parts(vec![(Kind::Lake, "Town Lake".into(), vec![lake])], vec![]);
        assert!(w.spans((40.5, -100.05), (40.5, -100.0)).is_empty());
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
        // The town along the far bank is reached over the road's own bridge.
        let far = (40.52, -99.95);
        assert!(w.separating((40.5, -100.0), far).is_none());
        // With no bridge under the road, the same line keeps them apart.
        let alone = Water::from_parts(vec![river()], Vec::new());
        assert!(alone.separating((40.5, -100.0), far).is_some());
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
