//! The street router behind facility chains: surface roads out of a clipped
//! extract as a graph, a bounded shortest-path search from the city context
//! (or a ramp terminal) to a facility endpoint, and a reason when there is
//! no path. Ported from the router in the Python `build_local_geometry.py`;
//! the rules, constants and failure codes are that tool's.
//!
//! One [`RoadNet`] is prepared from the run's clip; each target then takes
//! its own [`RouteGraph`] of the ways touching its box, so a search can never
//! wander into another city's streets.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ff_core::pyfmt::round_py_n;

use super::approaches_record::RouteFailure;
use super::clip::{BBox, Clip};
use super::common::{clean_text, haversine_mi};
use super::screen::{tag, TagList};
use super::segments::{
    bearing_deg, collapse_segments, RawEdge, Segment, JUNCTION_LINK, TURN_LOOKOUT_MI,
    UNNAMED_SERVICE, UNNAMED_STREET,
};
use super::street_chain::{control_of, ControlKind, Facing};
use super::street_cost::fastest;
use super::street_names::expand_street_name;
use super::yard_roads::{
    bans_trucks, is_blocking_barrier, is_bridge_traffic_gate, is_movable_bridge, is_yard_road,
    yard_road_path,
};
use crate::world::layers::restrictions::{parse_maxheight_ft, parse_maxweight_tons};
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
/// READ from OSM `service=*`: a service way that is no through road. It may
/// lead into a yard at either end of a chain but is never driven between two
/// streets (director ruling 2026-12-10).
pub const NOT_THROUGH_SERVICE: [&str; 8] = [
    "driveway",
    "alley",
    "parking_aisle",
    "drive-through",
    "drive_through",
    "drive-thru",
    "drive_thru",
    "emergency_access",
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
    let name = expand_street_name(&clean_text(get("name")));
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
    /// The way's posted limit, or `None` where the map tags none. A limit
    /// signed in km/h is its exact conversion, never rounded to 5 mph.
    pub mph: Option<f64>,
    /// READ from the way geometry: the heading leaving `from` and the
    /// heading arriving at `to`, each sampled [`TURN_LOOKOUT_MI`] along the
    /// way as `segments::turn_geometry` samples a corner. Degrees, 0 to 360.
    pub head_deg: f64,
    pub tail_deg: f64,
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
    /// The limit an untagged public edge is timed at, keyed by its node pair
    /// (lower id first): the statute in town or outside, filled by the
    /// caller that knows the town boundaries. See `street_cost.rs`.
    pub fill_mph: HashMap<(i64, i64), f64>,
    /// Public edges on ways tagged `hgv=designated`, both directions.
    pub designated: HashSet<(i64, i64)>,
    /// Public edges on `highway=residential` ways, both directions.
    pub residential: HashSet<(i64, i64)>,
    /// Public service edges whose `service=*` says they are no through road
    /// ([`NOT_THROUGH_SERVICE`]), both directions: never driven between two
    /// streets.
    pub not_through: HashSet<(i64, i64)>,
    /// Public edges on `junction=roundabout` or `circular` ways, in the
    /// direction they are driven.
    pub roundabout: HashSet<(i64, i64)>,
    /// Public edges driven against their way's `oneway`: never routed.
    pub against_oneway: usize,
    /// Every edge turned around ([`super::outbound::reversed`]): a path
    /// found here is driven backwards, so each corner falls on the other hand.
    pub mirrored: bool,
}

impl RouteGraph {
    /// Both directions of an edge whose geometry is not known: every corner
    /// on it reads as straight.
    pub fn add_edge(&mut self, a: i64, b: i64, road: &Arc<str>, miles: f64, mph: Option<f64>) {
        for (from, to) in [(a, b), (b, a)] {
            self.add_directed(from, to, road, miles, mph, (0.0, 0.0));
        }
    }

    /// One direction of an edge, with its (head, tail) headings.
    pub fn add_directed(
        &mut self,
        from: i64,
        to: i64,
        road: &Arc<str>,
        miles: f64,
        mph: Option<f64>,
        (head_deg, tail_deg): (f64, f64),
    ) {
        self.edges.entry(from).or_default().push(Edge {
            to,
            miles,
            road: Arc::clone(road),
            mph,
            head_deg,
            tail_deg,
        });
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
    /// READ: `oneway` (and a roundabout's implied one): which way the way
    /// may be driven.
    oneway: Oneway,
    designated: bool,
    residential: bool,
    not_through: bool,
    roundabout: bool,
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
        // The nodes of every public movable span, then every node of a public
        // way that is one or touches one: where a bridge's gates stand.
        let span_nodes: HashSet<i64> = clip
            .ways
            .iter()
            .filter(|way| is_movable_bridge(&way.tags) && road_label(&way.tags).is_some())
            .flat_map(|way| way.refs.iter().copied())
            .collect();
        let mut bridge_nodes: HashSet<i64> = HashSet::new();
        for way in &clip.ways {
            let road = road_label(&way.tags);
            if road.is_some() && way.refs.iter().any(|n| span_nodes.contains(n)) {
                bridge_nodes.extend(way.refs.iter().copied());
            }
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
                no_truck: opts.yard_roads
                    && road.is_some()
                    && (bans_trucks(&way.tags) || too_low_or_light(&way.tags)),
                oneway: oneway_of(&way.tags),
                designated: tag(&way.tags, "hgv") == Some("designated"),
                residential: highway == "residential",
                roundabout: matches!(tag(&way.tags, "junction"), Some("roundabout" | "circular")),
                not_through: highway == "service"
                    && NOT_THROUGH_SERVICE.contains(
                        &tag(&way.tags, "service")
                            .unwrap_or("")
                            .trim()
                            .to_lowercase()
                            .as_str(),
                    ),
                road: road.map(Arc::from),
                service: highway == "service",
                major: MAJOR_HIGHWAYS.contains(&highway),
                mph: way_reading_in(
                    tag(&way.tags, "maxspeed"),
                    tag(&way.tags, "maxspeed:hgv"),
                    opts.bare_kmh,
                )
                .map(|(mph, _, kmh)| exact_mph(mph, kmh)),
                pts,
                bbox,
            });
        }
        net.barriers.retain(|id| {
            clip.node_tags
                .get(id)
                .is_none_or(|tags| !is_bridge_traffic_gate(tags, bridge_nodes.contains(id)))
        });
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
            for (i, &(node, lat, lon, after_gap)) in way.pts.iter().enumerate() {
                match &way.road {
                    Some(_) => g.nodes.insert(node, (lat, lon)),
                    None => g.yard_nodes.insert(node, (lat, lon)),
                };
                if i == 0 || after_gap {
                    continue;
                }
                let (from, plat, plon, _) = way.pts[i - 1];
                let miles = haversine_mi(plat, plon, lat, lon);
                if miles > 0.0 {
                    match &way.road {
                        Some(road) => g.add_public_edge(i - 1, road, miles, way),
                        None => g.add_yard_edge(from, node, miles),
                    }
                }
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
    /// The public edge from `way.pts[i]` to `way.pts[i + 1]`, in each
    /// direction its `oneway` allows.
    fn add_public_edge(&mut self, i: usize, road: &Arc<str>, miles: f64, way: &NetWay) {
        let (a, alat, alon, _) = way.pts[i];
        let (b, blat, blon, _) = way.pts[i + 1];
        let ahead = point_on_way(&way.pts, i, true);
        let behind = point_on_way(&way.pts, i + 1, false);
        if way.oneway != Oneway::Backward {
            let headings = (
                bearing_deg((alat, alon), ahead),
                bearing_deg(behind, (blat, blon)),
            );
            self.add_directed(a, b, road, miles, way.mph, headings);
        } else {
            self.against_oneway += 1;
        }
        if way.oneway != Oneway::Forward {
            let headings = (
                bearing_deg((blat, blon), behind),
                bearing_deg(ahead, (alat, alon)),
            );
            self.add_directed(b, a, road, miles, way.mph, headings);
        } else {
            self.against_oneway += 1;
        }
        let both = [(a, b), (b, a)];
        if way.no_truck {
            self.no_truck.extend(both);
        }
        if way.designated {
            self.designated.extend(both);
        }
        if way.residential {
            self.residential.extend(both);
        }
        if way.not_through {
            self.not_through.extend(both);
        }
        if way.roundabout {
            self.roundabout.extend(both);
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

/// Which way a way may be driven.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Oneway {
    Both,
    Forward,
    Backward,
}

/// READ from OSM `oneway=*`; a roundabout is one way unless tagged
/// otherwise.
fn oneway_of(tags: &TagList) -> Oneway {
    match tag(tags, "oneway").map(|v| v.trim().to_lowercase()) {
        Some(v) if ["yes", "true", "1"].contains(&v.as_str()) => Oneway::Forward,
        Some(v) if ["-1", "reverse"].contains(&v.as_str()) => Oneway::Backward,
        Some(_) => Oneway::Both,
        None if matches!(tag(tags, "junction"), Some("roundabout" | "circular")) => Oneway::Forward,
        None => Oneway::Both,
    }
}

/// The height of the game's truck, 13 ft 6 in, and the bottom of the band a
/// tag in that range is read as the dimension law rather than a structure
/// (`layers::restrictions::LEGAL_HEIGHT_FT`, 13.44 to 13.5 ft).
const TRUCK_HEIGHT_FLOOR_FT: f64 = 13.44;
/// The game's truck at its legal gross, 80,000 lb, in short tons.
const TRUCK_GROSS_TONS: f64 = ff_core::sim::vehicle::LEGAL_GVW_LB / 2000.0;

/// READ: the way is signed lower or lighter than the truck: `maxheight`
/// under 13 ft 6 in, or `maxweight` (or `maxweight:hgv`) under 40 tons.
fn too_low_or_light(tags: &TagList) -> bool {
    let low = tag(tags, "maxheight")
        .and_then(parse_maxheight_ft)
        .is_some_and(|ft| ft < TRUCK_HEIGHT_FLOOR_FT);
    let light = ["maxweight", "maxweight:hgv"].iter().any(|key| {
        tag(tags, key)
            .and_then(parse_maxweight_tons)
            .is_some_and(|tons| tons < TRUCK_GROSS_TONS)
    });
    low || light
}

/// A limit signed in km/h as its exact conversion, to the hundredth (the
/// way `data/street_limits.json` holds 50 km/h as 31.07): the reader rounds
/// every limit to 5 mph, which turns a 50 km/h sign into 48.
fn exact_mph(rounded_mph: f64, kmh: Option<i64>) -> f64 {
    match kmh {
        Some(kmh) => round_py_n(kmh as f64 / KMH_PER_MPH, 2),
        None => rounded_mph,
    }
}
const KMH_PER_MPH: f64 = 1.609_344;

/// The point about [`TURN_LOOKOUT_MI`] along a way from `pts[start]`, never
/// across a gap the clip left.
fn point_on_way(pts: &[(i64, f64, f64, bool)], start: usize, forward: bool) -> (f64, f64) {
    let mut total = 0.0;
    let mut i = start;
    loop {
        let j = if forward {
            if i + 1 >= pts.len() || pts[i + 1].3 {
                break;
            }
            i + 1
        } else {
            if i == 0 || pts[i].3 {
                break;
            }
            i - 1
        };
        total += haversine_mi(pts[i].1, pts[i].2, pts[j].1, pts[j].2);
        i = j;
        if total >= TURN_LOOKOUT_MI {
            break;
        }
    }
    (pts[i].1, pts[i].2)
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
pub(super) fn budget(approach_miles: f64) -> f64 {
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

/// The fastest path for the truck (`street_cost.rs`: limits, corners, one-way
/// streets and the truck's signs) from `start` to the road node nearest
/// `end`: over public roads, or failing that with the facility's own private
/// road as its last stretch. `approach_miles` is the expected road distance, which sizes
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
    let steps = if start_ref == end_ref {
        Some(Vec::new())
    } else {
        fastest(g, start_ref, end_ref, limit)
    };
    let Some(steps) = steps else {
        if connected(g, start_ref, end_ref, true, true) {
            return Err(RouteFailure::OverBudget);
        }
        let failure = if g.yard_edges.is_empty() {
            why_disconnected(g, start_ref, end_ref)
        } else {
            match yard_road_route(g, start_ref, end) {
                Ok(path) => return Ok(path),
                Err(failure) => failure,
            }
        };
        // Only a one-way trap is snapped again: start and end meet once
        // one-way streets are ignored. An endpoint cut off by a way closed
        // to the truck, or on an island of its own, stays disconnected.
        if failure == RouteFailure::Disconnected && meet_ignoring_oneway(g, start_ref, end_ref) {
            if let Some(path) = reachable_snap(g, start_ref, end, limit) {
                return Ok(path);
            }
            if let Start::Near(lat, lon) = start {
                if let Some(path) = start_snap_reaching(g, (lat, lon), end_ref, limit) {
                    return Ok(path);
                }
            }
        }
        return Err(failure);
    };
    Ok(path_of(g, start_ref, &steps))
}

/// The fallback for an endpoint whose nearest road node the truck cannot
/// reach on legal streets: a one-way piece entered only from a motorway
/// ramp, a private way or a parking aisle, or a road island inside the site.
/// The endpoint is snapped again, to the nearest node the truck can reach
/// from `start_ref` (one-way streets, gates and truck signs honoured), within
/// the same radius. The chain then ends at that node; the row says how far
/// it stands from the endpoint (`end_resnapped`).
fn reachable_snap(
    g: &RouteGraph,
    start_ref: i64,
    end: (f64, f64),
    limit: f64,
) -> Option<RoutePath> {
    // The node must be one the truck can reach and also leave again for the
    // start, or the departure fails where the arrival worked.
    let there = legal_reach(g, start_ref, true);
    let back = legal_reach(g, start_ref, false);
    let both: HashMap<i64, (f64, f64)> = there
        .intersection(&back)
        .filter_map(|n| g.nodes.get(n).map(|at| (*n, *at)))
        .collect();
    let (snap, dist) = nearest(&both, end.0, end.1)?;
    if dist > TARGET_SNAP_RADIUS_MI || snap == start_ref {
        return None;
    }
    let steps = fastest(g, start_ref, snap, limit)?;
    Some(path_of(g, start_ref, &steps))
}

/// The nodes the truck can legally reach from `root` (`forward`), or that
/// can legally reach it: one-way streets, gates and truck signs honoured. A
/// gate is arrived at but not driven through.
fn legal_reach(g: &RouteGraph, root: i64, forward: bool) -> HashSet<i64> {
    let honour = g.truck_legal;
    let mut step: HashMap<i64, Vec<i64>> = HashMap::new();
    for (from, edges) in &g.edges {
        for edge in edges {
            if honour && g.no_truck.contains(&(*from, edge.to)) {
                continue;
            }
            let (a, b) = if forward {
                (*from, edge.to)
            } else {
                (edge.to, *from)
            };
            step.entry(a).or_default().push(b);
        }
    }
    let mut seen = HashSet::from([root]);
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if honour && node != root && g.barriers.contains(&node) {
            continue;
        }
        for &next in step.get(&node).into_iter().flatten() {
            if seen.insert(next) {
                stack.push(next);
            }
        }
    }
    if honour {
        seen.retain(|n| *n == root || !g.barriers.contains(n));
    }
    seen
}

/// Whether `a` and `b` share a component of the public graph with every
/// edge taken both ways.
fn meet_ignoring_oneway(g: &RouteGraph, a: i64, b: i64) -> bool {
    let mut both: HashMap<i64, Vec<i64>> = HashMap::new();
    for (from, edges) in &g.edges {
        for edge in edges {
            both.entry(*from).or_default().push(edge.to);
            both.entry(edge.to).or_default().push(*from);
        }
    }
    let mut seen = HashSet::from([a]);
    let mut stack = vec![a];
    while let Some(n) = stack.pop() {
        if n == b {
            return true;
        }
        for &m in both.get(&n).into_iter().flatten() {
            if seen.insert(m) {
                stack.push(m);
            }
        }
    }
    false
}

/// The start-side twin of [`reachable_snap`]: a town centre snapped onto a
/// one-way stub the truck cannot leave is snapped again, to the nearest node
/// (within the town radius) from which `end_ref` can be reached legally.
fn start_snap_reaching(
    g: &RouteGraph,
    centre: (f64, f64),
    end_ref: i64,
    limit: f64,
) -> Option<RoutePath> {
    // The start must reach the site, and the departure must get back to it.
    let to_site = legal_reach(g, end_ref, false);
    let from_site = legal_reach(g, end_ref, true);
    let both: HashMap<i64, (f64, f64)> = to_site
        .intersection(&from_site)
        .filter_map(|n| g.nodes.get(n).map(|at| (*n, *at)))
        .collect();
    let (start_ref, dist) = nearest(&both, centre.0, centre.1)?;
    if dist > CITY_SNAP_RADIUS_MI || start_ref == end_ref {
        return None;
    }
    let steps = fastest(g, start_ref, end_ref, limit)?;
    Some(path_of(g, start_ref, &steps))
}

/// The fastest public path from `start_ref` to exactly `end_ref`, within the
/// budget of `approach_miles`: no snapping, and no yard-road fallback.
pub fn fastest_between(
    g: &RouteGraph,
    start_ref: i64,
    end_ref: i64,
    approach_miles: f64,
) -> Option<RoutePath> {
    if !g.nodes.contains_key(&start_ref) || !g.nodes.contains_key(&end_ref) {
        return None;
    }
    let steps = if start_ref == end_ref {
        Vec::new()
    } else {
        fastest(g, start_ref, end_ref, budget(approach_miles))?
    };
    Some(path_of(g, start_ref, &steps))
}

fn path_of(g: &RouteGraph, start_ref: i64, steps: &[(i64, Edge)]) -> RoutePath {
    let mut nodes = vec![start_ref];
    nodes.extend(steps.iter().map(|(_, edge)| edge.to));
    let labels: Vec<(&Arc<str>, Option<f64>)> = steps
        .iter()
        .map(|(_, edge)| (&edge.road, edge.mph))
        .collect();
    let coords: Vec<(f64, f64)> = nodes.iter().map(|n| g.nodes[n]).collect();
    let edges = labels
        .iter()
        .enumerate()
        .map(|(i, (road, mph))| RawEdge {
            road: road.to_string(),
            miles: haversine_mi(coords[i].0, coords[i].1, coords[i + 1].0, coords[i + 1].1),
            mph: *mph,
            roundabout: g.roundabout.contains(&(nodes[i], nodes[i + 1])),
        })
        .collect();
    let kinds = nodes
        .windows(2)
        .map(|pair| public_kind(g, pair[0], pair[1]))
        .collect();
    RoutePath {
        nodes,
        coords,
        edges,
        kinds,
        yard_miles: 0.0,
    }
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
                roundabout: false,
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
            roundabout: g.roundabout.contains(&(nodes[i], nodes[i + 1])),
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

/// A diagnostic of the tool, for `FF_DISCONNECT_TRACE`: why a target the
/// router calls disconnected is cut off. The start's and the end's snaps, the
/// size of each one's component on the graph with one-way streets ignored,
/// whether the two meet once one-way streets are ignored, and the end
/// component's nodes when it is small. Nothing in the bake reads it.
pub fn disconnect_diag(g: &RouteGraph, start: Start, end: (f64, f64)) -> String {
    let start_snap = match start {
        Start::Terminal(node) => Some((node, 0.0)),
        Start::Near(lat, lon) => nearest(&g.nodes, lat, lon),
    };
    let end_snap = nearest(&g.nodes, end.0, end.1);
    let (Some((s, s_mi)), Some((e, e_mi))) = (start_snap, end_snap) else {
        return "{\"snap\": \"none\"}".into();
    };
    let mut both: HashMap<i64, Vec<i64>> = HashMap::new();
    for (from, edges) in &g.edges {
        for edge in edges {
            both.entry(*from).or_default().push(edge.to);
            both.entry(edge.to).or_default().push(*from);
        }
    }
    for (from, edges) in &g.yard_edges {
        for (to, _) in edges {
            both.entry(*from).or_default().push(*to);
            both.entry(*to).or_default().push(*from);
        }
    }
    let component = |root: i64| {
        let mut seen = HashSet::from([root]);
        let mut stack = vec![root];
        while let Some(n) = stack.pop() {
            for &m in both.get(&n).into_iter().flatten() {
                if seen.insert(m) {
                    stack.push(m);
                }
            }
        }
        seen
    };
    let end_comp = component(e);
    let start_comp_len = component(s).len();
    let meet = end_comp.contains(&s);
    let directed_from_start = {
        let mut seen = HashSet::from([s]);
        let mut stack = vec![s];
        while let Some(n) = stack.pop() {
            for edge in g.edges.get(&n).into_iter().flatten() {
                if seen.insert(edge.to) {
                    stack.push(edge.to);
                }
            }
        }
        seen.len()
    };
    let reach_nodes: HashMap<i64, (f64, f64)> = {
        let mut seen = HashSet::from([s]);
        let mut stack = vec![s];
        while let Some(n) = stack.pop() {
            if g.truck_legal && g.barriers.contains(&n) && n != s {
                continue;
            }
            for edge in g.edges.get(&n).into_iter().flatten() {
                if !(g.truck_legal && g.no_truck.contains(&(n, edge.to))) && seen.insert(edge.to) {
                    stack.push(edge.to);
                }
            }
        }
        seen.iter()
            .filter_map(|n| g.nodes.get(n).map(|at| (*n, *at)))
            .collect()
    };
    let nearest_reachable_mi = nearest(&reach_nodes, end.0, end.1).map_or(-1.0, |(_, d)| d);
    let mut small: Vec<i64> = if end_comp.len() <= 400 {
        end_comp.iter().copied().collect()
    } else {
        Vec::new()
    };
    small.sort_unstable();
    let ids: Vec<String> = small.iter().map(i64::to_string).collect();
    let (elat, elon) = g.nodes[&e];
    format!(
        "{{\"start\": {s}, \"start_snap_mi\": {s_mi:.3}, \"end\": {e}, \"end_lat\": {elat}, \
         \"end_lon\": {elon}, \"end_snap_mi\": {e_mi:.3}, \"start_component\": {start_comp_len}, \
         \"end_component\": {}, \"meet_ignoring_oneway\": {meet}, \"reached_from_start\": \
         {directed_from_start}, \"nearest_reachable_mi\": {nearest_reachable_mi:.3}, \
         \"yard_nodes\": {}, \"end_component_nodes\": [{}]}}",
        end_comp.len(),
        g.yard_nodes.len(),
        ids.join(", ")
    )
}
