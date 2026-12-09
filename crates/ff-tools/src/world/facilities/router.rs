//! The street router behind facility chains: surface roads out of a clipped
//! extract as a graph, a bounded shortest-path search from the city context
//! (or a ramp terminal) to a facility endpoint, and a reason when there is
//! no path. Ported from the router in the Python `build_local_geometry.py`;
//! the rules, constants and failure codes are that tool's.
//!
//! One [`RoadNet`] is prepared from the run's clip; each target then takes
//! its own [`RouteGraph`] of the ways touching its box, so a search can never
//! wander into another city's streets.

use std::cmp::{Ordering, Reverse};
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::sync::Arc;

use ff_core::pyfmt::round_py_n;

use super::approaches_record::RouteFailure;
use super::clip::{BBox, Clip};
use super::common::{clean_text, haversine_mi};
use super::screen::{tag, TagList};
use super::segments::{
    collapse_segments, RawEdge, Segment, JUNCTION_LINK, UNNAMED_SERVICE, UNNAMED_STREET,
};
use super::street_chain::{control_of, ControlKind, Facing};
use super::yard_roads::{bans_trucks, is_blocking_barrier, is_yard_road, yard_road_path};
use crate::world::osm::bake::way_reading_in;

/// How far an endpoint may stand from the nearest road node.
pub const TARGET_SNAP_RADIUS_MI: f64 = 0.75;
/// How far the city context may stand from the nearest road node.
pub const CITY_SNAP_RADIUS_MI: f64 = 1.25;
/// A target's graph reaches this far past its start and end points.
pub const GRAPH_PAD_MI: f64 = 1.5;

/// Surface roads a truck can be routed over. Motorways and their ramps stay
/// out on purpose: a local chain is the streets between the yard and the
/// highway, and the highway itself is the leg. `trunk` and the `*_link`
/// connectors are in because a town's main street is often the US or
/// provincial highway, classed `trunk` at grade.
pub const ROUTABLE_HIGHWAYS: [&str; 12] = [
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
    "service",
    "living_street",
];
const LINK_CLASSES: [&str; 4] = [
    "trunk_link",
    "primary_link",
    "secondary_link",
    "tertiary_link",
];
/// The classes whose namelessness is honest rather than a data gap.
const SERVICE_CLASSES: [&str; 2] = ["service", "living_street"];
/// The stand-in for a numbered highway where a rural statute sets its own
/// default.
const MAJOR_HIGHWAYS: [&str; 6] = [
    "trunk",
    "trunk_link",
    "primary",
    "primary_link",
    "secondary",
    "secondary_link",
];
/// READ from OSM `service=*`: service ways a combination cannot be routed
/// through (a queue lane, the lane between parked cars, a fire lane, a
/// busway, a boat ramp). `driveway`, `alley`, `yard` and an untagged service
/// way stay routable: those are how a yard and a dock are reached.
const UNROUTABLE_SERVICE: [&str; 8] = [
    "drive-through",
    "drive_through",
    "drive-thru",
    "drive_thru",
    "parking_aisle",
    "emergency_access",
    "bus",
    "slipway",
];
/// READ from OSM `access=*`: values that say the way is closed to a truck
/// that has not been let in. `customers`, `delivery`, `destination`,
/// `permissive`, `designated` and `official` stay routable: a truck bound for
/// the site is the traffic those name.
const CLOSED_ACCESS: [&str; 9] = [
    "private",
    "no",
    "military",
    "permit",
    "residents",
    "employees",
    "emergency",
    "agricultural",
    "forestry",
];

/// What a public way is called in a chain, or `None` when the router does
/// not use it. A link is spoken only by a real name (its `ref` is as often
/// an exit number), else it is [`JUNCTION_LINK`]; a road with a name and a
/// different ref reads "{name} ({ref})"; a road with neither is described by
/// its class.
pub fn road_label(tags: &TagList) -> Option<String> {
    let get = |key: &str| tag(tags, key).unwrap_or("");
    let highway = get("highway");
    if !ROUTABLE_HIGHWAYS.contains(&highway) {
        return None;
    }
    if UNROUTABLE_SERVICE.contains(&get("service").trim().to_lowercase().as_str()) {
        return None;
    }
    // `private` ways come back in only as a facility's own yard road.
    if CLOSED_ACCESS.contains(&get("access").trim().to_lowercase().as_str()) {
        return None;
    }
    if get("motorroad") == "yes" {
        return None;
    }
    let name = clean_text(get("name"));
    if LINK_CLASSES.contains(&highway) {
        return Some(if name.is_empty() {
            JUNCTION_LINK.to_string()
        } else {
            name
        });
    }
    let route_ref = clean_text(get("ref"));
    Some(match (name.is_empty(), route_ref.is_empty()) {
        // "FM 3183 (FM 3183)" is one fact said twice.
        (false, false) if name.to_lowercase() != route_ref.to_lowercase() => {
            format!("{name} ({route_ref})")
        }
        (false, _) => name,
        (true, false) => route_ref,
        (true, true) if SERVICE_CLASSES.contains(&highway) => UNNAMED_SERVICE.to_string(),
        (true, true) => UNNAMED_STREET.to_string(),
    })
}

/// A distance that orders, for the search heaps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Miles(pub f64);

impl Eq for Miles {}

impl PartialOrd for Miles {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Miles {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.total_cmp(&other.0)
    }
}

/// One direction of a public road between two nodes.
#[derive(Clone, Debug)]
pub struct Edge {
    pub to: i64,
    pub miles: f64,
    pub road: Arc<str>,
    /// The way's posted limit, or `None` where the map tags none.
    pub mph: Option<f64>,
}

/// The roads around one target.
#[derive(Debug, Default)]
pub struct RouteGraph {
    pub nodes: HashMap<i64, (f64, f64)>,
    pub edges: HashMap<i64, Vec<Edge>>,
    /// Private ways live apart from `nodes` and `edges`, so the public
    /// search and the public snap cannot see them.
    pub yard_nodes: HashMap<i64, (f64, f64)>,
    pub yard_edges: HashMap<i64, Vec<(i64, f64)>>,
    /// Public edges signed against trucks, both directions.
    pub no_truck: HashSet<(i64, i64)>,
    /// Blocking barrier nodes (gates, bollards).
    pub barriers: HashSet<i64>,
    /// Whether the public search honours the two above. The yard-road
    /// fallback always does.
    pub truck_legal: bool,
    /// For the street detail: edges in their way's node order, edges on
    /// `highway=service` ways and on major roads (both directions), and the
    /// number of non-service way ends meeting at each node.
    pub forward: HashSet<(i64, i64)>,
    pub service: HashSet<(i64, i64)>,
    pub major: HashSet<(i64, i64)>,
    pub street_deg: HashMap<i64, u32>,
    /// The signal, stop and give-way nodes on this graph's roads.
    pub controls: HashMap<i64, (ControlKind, Facing)>,
}

impl RouteGraph {
    pub fn add_edge(&mut self, a: i64, b: i64, road: &Arc<str>, miles: f64, mph: Option<f64>) {
        for (from, to) in [(a, b), (b, a)] {
            self.edges.entry(from).or_default().push(Edge {
                to,
                miles,
                road: Arc::clone(road),
                mph,
            });
        }
    }

    pub fn add_yard_edge(&mut self, a: i64, b: i64, miles: f64) {
        self.yard_edges.entry(a).or_default().push((b, miles));
        self.yard_edges.entry(b).or_default().push((a, miles));
    }
}

/// How a [`RoadNet`] reads its clip.
#[derive(Clone, Copy, Debug)]
pub struct GraphOpts {
    /// Honour truck signs and barriers on public roads.
    pub truck_legal: bool,
    /// Also read `access=private` ways, truck signs and barrier nodes, so a
    /// target the public roads do not reach may be reached over its own road.
    pub yard_roads: bool,
    /// A bare `maxspeed` number is km/h (Canada), not mph.
    pub bare_kmh: bool,
}

/// One usable way of the clip, read once for every target.
struct NetWay {
    /// The spoken label of a public way; `None` for a yard road.
    road: Option<Arc<str>>,
    no_truck: bool,
    service: bool,
    major: bool,
    mph: Option<f64>,
    /// Node, position, and whether the clip dropped nodes just before it.
    pts: Vec<(i64, f64, f64, bool)>,
    bbox: BBox,
}

/// Every routable way of a clip, indexed by 0.1 degree cell.
pub struct RoadNet {
    ways: Vec<NetWay>,
    cells: HashMap<(i32, i32), Vec<u32>>,
    barriers: HashSet<i64>,
    controls: HashMap<i64, (ControlKind, Facing)>,
    truck_legal: bool,
}

fn cell_of(v: f64) -> i32 {
    (v * 10.0).floor() as i32
}

impl RoadNet {
    pub fn new(clip: &Clip, opts: GraphOpts) -> Self {
        let mut net = RoadNet {
            ways: Vec::new(),
            cells: HashMap::new(),
            barriers: HashSet::new(),
            controls: clip
                .node_tags
                .iter()
                .filter_map(|(id, tags)| control_of(tags).map(|found| (*id, found)))
                .collect(),
            truck_legal: opts.truck_legal,
        };
        if opts.yard_roads {
            net.barriers = clip
                .node_tags
                .iter()
                .filter(|(_, tags)| is_blocking_barrier(tags))
                .map(|(id, _)| *id)
                .collect();
        }
        for way in &clip.ways {
            let road = road_label(&way.tags);
            let private =
                road.is_none() && opts.yard_roads && is_yard_road(&way.tags, &ROUTABLE_HIGHWAYS);
            if road.is_none() && !private {
                continue;
            }
            let mut pts = Vec::with_capacity(way.refs.len());
            let mut broken = false;
            for (i, node) in way.refs.iter().enumerate() {
                match clip.nodes.get(node) {
                    Some(&(lat, lon)) => {
                        pts.push((*node, lat, lon, broken || way.gaps.contains(&i)));
                        broken = false;
                    }
                    None => broken = true,
                }
            }
            if pts.len() < 2 {
                continue;
            }
            let mut bbox = BBox {
                s: f64::INFINITY,
                w: f64::INFINITY,
                n: f64::NEG_INFINITY,
                e: f64::NEG_INFINITY,
            };
            let idx = net.ways.len() as u32;
            for &(_, lat, lon, _) in &pts {
                bbox.s = bbox.s.min(lat);
                bbox.n = bbox.n.max(lat);
                bbox.w = bbox.w.min(lon);
                bbox.e = bbox.e.max(lon);
                let at = net.cells.entry((cell_of(lat), cell_of(lon))).or_default();
                if at.last() != Some(&idx) {
                    at.push(idx);
                }
            }
            let highway = tag(&way.tags, "highway").unwrap_or("");
            net.ways.push(NetWay {
                no_truck: opts.yard_roads && road.is_some() && bans_trucks(&way.tags),
                road: road.map(Arc::from),
                service: highway == "service",
                major: MAJOR_HIGHWAYS.contains(&highway),
                mph: way_reading_in(
                    tag(&way.tags, "maxspeed"),
                    tag(&way.tags, "maxspeed:hgv"),
                    opts.bare_kmh,
                )
                .map(|(mph, _, _)| mph),
                pts,
                bbox,
            });
        }
        net
    }

    /// The graph of every way touching `bbox`, in way order.
    pub fn graph(&self, bbox: &BBox) -> RouteGraph {
        let mut picked: Vec<u32> = Vec::new();
        for la in cell_of(bbox.s)..=cell_of(bbox.n) {
            for lo in cell_of(bbox.w)..=cell_of(bbox.e) {
                picked.extend(self.cells.get(&(la, lo)).into_iter().flatten());
            }
        }
        picked.sort_unstable();
        picked.dedup();
        let mut g = RouteGraph {
            truck_legal: self.truck_legal,
            ..RouteGraph::default()
        };
        for idx in picked {
            let way = &self.ways[idx as usize];
            let b = &way.bbox;
            if b.n < bbox.s || bbox.n < b.s || b.e < bbox.w || bbox.e < b.w {
                continue;
            }
            let mut prev: Option<(i64, f64, f64)> = None;
            for &(node, lat, lon, after_gap) in &way.pts {
                match &way.road {
                    Some(_) => g.nodes.insert(node, (lat, lon)),
                    None => g.yard_nodes.insert(node, (lat, lon)),
                };
                if let Some((from, plat, plon)) = prev.filter(|_| !after_gap) {
                    let miles = haversine_mi(plat, plon, lat, lon);
                    if miles > 0.0 {
                        match &way.road {
                            Some(road) => g.add_public_edge(from, node, road, miles, way),
                            None => g.add_yard_edge(from, node, miles),
                        }
                    }
                }
                prev = Some((node, lat, lon));
            }
        }
        g.barriers = self
            .barriers
            .iter()
            .copied()
            .filter(|n| g.nodes.contains_key(n) || g.yard_nodes.contains_key(n))
            .collect();
        g.controls = self
            .controls
            .iter()
            .filter(|(n, _)| g.nodes.contains_key(n))
            .map(|(n, found)| (*n, *found))
            .collect();
        g
    }
}

impl RouteGraph {
    fn add_public_edge(&mut self, a: i64, b: i64, road: &Arc<str>, miles: f64, way: &NetWay) {
        self.add_edge(a, b, road, miles, way.mph);
        let both = [(a, b), (b, a)];
        if way.no_truck {
            self.no_truck.extend(both);
        }
        self.forward.insert((a, b));
        if way.major {
            self.major.extend(both);
        }
        if way.service {
            self.service.extend(both);
        } else {
            *self.street_deg.entry(a).or_default() += 1;
            *self.street_deg.entry(b).or_default() += 1;
        }
    }
}

/// The box a target's graph is cut to: its start, its end and any extra
/// starts (ramp terminals), padded by [`GRAPH_PAD_MI`]. The longitude pad
/// uses a floor of 20 miles per degree, as the Python tool did.
pub fn target_bounds(start: (f64, f64), end: (f64, f64), extra: &[(f64, f64)]) -> BBox {
    let lat_pad = GRAPH_PAD_MI / 69.0;
    let lon_pad = GRAPH_PAD_MI / (69.0 * end.0.to_radians().cos()).max(20.0);
    let mut b = BBox {
        s: start.0.min(end.0),
        w: start.1.min(end.1),
        n: start.0.max(end.0),
        e: start.1.max(end.1),
    };
    for &(lat, lon) in extra {
        b.s = b.s.min(lat);
        b.n = b.n.max(lat);
        b.w = b.w.min(lon);
        b.e = b.e.max(lon);
    }
    BBox {
        s: b.s - lat_pad,
        w: b.w - lon_pad,
        n: b.n + lat_pad,
        e: b.e + lon_pad,
    }
}

/// Where a search starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Start {
    /// The nearest road node to a point (the city context).
    Near(f64, f64),
    /// One node (a ramp terminal), which must be on the graph: a terminal on
    /// a road this graph does not carry is a failure, never a snap to some
    /// other road.
    Terminal(i64),
}

/// What kind of way an edge of a path runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeKind {
    Street,
    Service,
    Private,
}

/// A path through the graph, node by node.
#[derive(Clone, Debug, PartialEq)]
pub struct RoutePath {
    pub nodes: Vec<i64>,
    pub coords: Vec<(f64, f64)>,
    pub edges: Vec<RawEdge>,
    pub kinds: Vec<EdgeKind>,
    /// Miles of the facility's own private road at the target end, spoken as
    /// "a service road". Zero for a public path.
    pub yard_miles: f64,
}

/// A path and the streets it is spoken as.
#[derive(Clone, Debug, PartialEq)]
pub struct Routed {
    pub segments: Vec<Segment>,
    pub total_miles: f64,
    pub path: RoutePath,
}

/// The search gives up past this many miles: 1.8 times the expected road
/// miles, never under 3.
fn budget(approach_miles: f64) -> f64 {
    (approach_miles * 1.8).max(3.0)
}

pub(super) fn nearest(nodes: &HashMap<i64, (f64, f64)>, lat: f64, lon: f64) -> Option<(i64, f64)> {
    nodes
        .iter()
        .map(|(&id, &(nlat, nlon))| (Miles(haversine_mi(lat, lon, nlat, nlon)), id))
        .min()
        .map(|(Miles(miles), id)| (id, miles))
}

/// Is there any path at all, however long? `barriers` and `no_truck` say
/// which of the two rules to honour, so the same question asked three ways
/// tells which rule closed the route.
fn connected(g: &RouteGraph, start: i64, end: i64, barriers: bool, no_truck: bool) -> bool {
    let honour_barriers = barriers && g.truck_legal;
    let honour_no_truck = no_truck && g.truck_legal;
    let mut seen = HashSet::from([start]);
    let mut stack = vec![start];
    while let Some(node) = stack.pop() {
        if node == end {
            return true; // arriving at a gate is fine; driving through is not
        }
        if honour_barriers && g.barriers.contains(&node) {
            continue;
        }
        for edge in g.edges.get(&node).into_iter().flatten() {
            if !(honour_no_truck && g.no_truck.contains(&(node, edge.to))) && seen.insert(edge.to) {
                stack.push(edge.to);
            }
        }
    }
    false
}

/// Which rule closed the route: the truck sign (a fact), the gate (a guess,
/// as often a farm gate standing open as a locked one), or neither. The sign
/// is reported first: where both apply, it is the one that settles it.
fn why_disconnected(g: &RouteGraph, start: i64, end: i64) -> RouteFailure {
    if connected(g, start, end, true, false) {
        RouteFailure::TruckBanned
    } else if connected(g, start, end, false, true) {
        RouteFailure::Gated
    } else {
        RouteFailure::Disconnected
    }
}

/// The shortest path from `start` to the road node nearest `end`: over
/// public roads, or failing that with the facility's own private road as its
/// last stretch. `approach_miles` is the expected road distance, which sizes
/// the search.
pub fn shortest(
    g: &RouteGraph,
    start: Start,
    end: (f64, f64),
    approach_miles: f64,
) -> Result<RoutePath, RouteFailure> {
    if g.nodes.is_empty() {
        return Err(RouteFailure::NoStartRoad);
    }
    let (start_ref, start_dist) = match start {
        Start::Terminal(node) if g.nodes.contains_key(&node) => (node, 0.0),
        Start::Terminal(_) => return Err(RouteFailure::TerminalOffGraph),
        Start::Near(lat, lon) => nearest(&g.nodes, lat, lon).ok_or(RouteFailure::NoStartRoad)?,
    };
    let (end_ref, end_dist) = nearest(&g.nodes, end.0, end.1).ok_or(RouteFailure::NoStartRoad)?;
    if start_dist > CITY_SNAP_RADIUS_MI {
        return Err(RouteFailure::NoStartRoad);
    }
    if end_dist > TARGET_SNAP_RADIUS_MI {
        return Err(RouteFailure::NoTargetRoad);
    }
    let limit = budget(approach_miles);
    let mut dist: HashMap<i64, f64> = HashMap::from([(start_ref, 0.0)]);
    let mut prev: HashMap<i64, (i64, &Edge)> = HashMap::new();
    let mut heap = BinaryHeap::from([Reverse((Miles(0.0), start_ref))]);
    while let Some(Reverse((Miles(miles), node))) = heap.pop() {
        if node == end_ref {
            break;
        }
        if miles > dist.get(&node).copied().unwrap_or(f64::INFINITY) || miles > limit {
            continue;
        }
        // A gate is reached and never driven through, so a barrier on the
        // facility's own snap node still lets the chain arrive there.
        if g.truck_legal && g.barriers.contains(&node) {
            continue;
        }
        for edge in g.edges.get(&node).into_iter().flatten() {
            if g.truck_legal && g.no_truck.contains(&(node, edge.to)) {
                continue;
            }
            let nd = miles + edge.miles;
            if nd < dist.get(&edge.to).copied().unwrap_or(f64::INFINITY) {
                dist.insert(edge.to, nd);
                prev.insert(edge.to, (node, edge));
                heap.push(Reverse((Miles(nd), edge.to)));
            }
        }
    }
    if !dist.contains_key(&end_ref) {
        if connected(g, start_ref, end_ref, true, true) {
            return Err(RouteFailure::OverBudget);
        }
        if !g.yard_edges.is_empty() {
            return yard_road_route(g, start_ref, end);
        }
        return Err(why_disconnected(g, start_ref, end_ref));
    }
    let mut nodes = vec![end_ref];
    let mut labels: Vec<(&Arc<str>, Option<f64>)> = Vec::new();
    let mut node = end_ref;
    while node != start_ref {
        let (before, edge) = prev[&node];
        labels.push((&edge.road, edge.mph));
        nodes.push(before);
        node = before;
    }
    nodes.reverse();
    labels.reverse();
    let coords: Vec<(f64, f64)> = nodes.iter().map(|n| g.nodes[n]).collect();
    let edges = labels
        .iter()
        .enumerate()
        .map(|(i, (road, mph))| RawEdge {
            road: road.to_string(),
            miles: haversine_mi(coords[i].0, coords[i].1, coords[i + 1].0, coords[i + 1].1),
            mph: *mph,
        })
        .collect();
    let kinds = nodes
        .windows(2)
        .map(|pair| public_kind(g, pair[0], pair[1]))
        .collect();
    Ok(RoutePath {
        nodes,
        coords,
        edges,
        kinds,
        yard_miles: 0.0,
    })
}

fn public_kind(g: &RouteGraph, a: i64, b: i64) -> EdgeKind {
    if g.service.contains(&(a, b)) {
        EdgeKind::Service
    } else {
        EdgeKind::Street
    }
}

/// The fallback for a target the public roads do not reach: a path whose
/// last link is the target's own private road (the rule is in
/// `yard_roads.rs`). The target is snapped again, to the nearest node of any
/// road, public or private: the yard's own road is the road the endpoint
/// stands on. Nothing is read from a private way but its geometry.
fn yard_road_route(
    g: &RouteGraph,
    start_ref: i64,
    end: (f64, f64),
) -> Result<RoutePath, RouteFailure> {
    let mut every_node = g.yard_nodes.clone();
    every_node.extend(g.nodes.iter().map(|(&id, &at)| (id, at)));
    let (end_ref, end_dist) =
        nearest(&every_node, end.0, end.1).ok_or(RouteFailure::NoTargetRoad)?;
    if end_dist > TARGET_SNAP_RADIUS_MI {
        return Err(RouteFailure::NoTargetRoad);
    }
    let (nodes, in_yard) =
        yard_road_path(g, start_ref, end_ref).ok_or(RouteFailure::Disconnected)?;
    let coords: Vec<(f64, f64)> = nodes.iter().map(|n| every_node[n]).collect();
    let mut edges = Vec::with_capacity(in_yard.len());
    let mut kinds = Vec::with_capacity(in_yard.len());
    let mut yard_miles = 0.0;
    for (i, &yard) in in_yard.iter().enumerate() {
        let miles = haversine_mi(coords[i].0, coords[i].1, coords[i + 1].0, coords[i + 1].1);
        if yard {
            yard_miles += miles;
            edges.push(RawEdge {
                road: UNNAMED_SERVICE.to_string(),
                miles,
                mph: None,
            });
            kinds.push(EdgeKind::Private);
            continue;
        }
        // The public edge this step used: the shortest one between the pair.
        let used = g
            .edges
            .get(&nodes[i])
            .into_iter()
            .flatten()
            .filter(|edge| edge.to == nodes[i + 1])
            .min_by(|a, b| a.miles.total_cmp(&b.miles))
            .ok_or(RouteFailure::Disconnected)?;
        edges.push(RawEdge {
            road: used.road.to_string(),
            miles,
            mph: used.mph,
        });
        kinds.push(public_kind(g, nodes[i], nodes[i + 1]));
    }
    Ok(RoutePath {
        nodes,
        coords,
        edges,
        kinds,
        yard_miles: round_py_n(yard_miles, 2),
    })
}

/// [`shortest`], worded: the path's streets as spoken segments. A path whose
/// spoken total runs past the search budget is refused as over budget.
pub fn route(
    g: &RouteGraph,
    start: Start,
    end: (f64, f64),
    approach_miles: f64,
    max_segments: Option<usize>,
) -> Result<Routed, RouteFailure> {
    let path = shortest(g, start, end, approach_miles)?;
    let segments = collapse_segments(&path.edges, Some(&path.coords), max_segments);
    if segments.is_empty() {
        return Err(RouteFailure::Disconnected);
    }
    let total_miles = round_py_n(segments.iter().map(|s| s.miles).sum(), 2);
    if total_miles > budget(approach_miles) {
        return Err(RouteFailure::OverBudget);
    }
    Ok(Routed {
        segments,
        total_miles,
        path,
    })
}
