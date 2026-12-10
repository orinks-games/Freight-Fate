//! A facility's own private road, as the last link of its street chain.
//!
//! Owner ruling, 2026-09-17. A truck reaches a dock over the yard's own road,
//! and OpenStreetMap tags that road `access=private`: closed to the public,
//! not to the truck with a load for that dock. The rule is a fallback, asked
//! only after the public-road search found nothing; a facility with a public
//! path keeps it.
//!
//! What may be used, and what kind of fact each rule rests on:
//!
//! * READ: a way is a yard road when it is a routable surface class and
//!   carries `access=private` ([`is_yard_road`]).
//! * READ, stays refused: `access=no`, `access=military` or any `military`
//!   tag, `motor_vehicle`/`vehicle`/`hgv`/`goods` = `no`,
//!   `service=emergency_access`, `motorroad=yes`, and motorways, which are
//!   never in the graph.
//! * READ, stays refused on the public part: a public way signed against
//!   trucks ([`bans_trucks`]), and a barrier node met on a PUBLIC way. A gate
//!   on the yard's own private stretch, or where the private road meets the
//!   street, is the yard's gate and is fine.
//! * DERIVED: a gate within [`BRIDGE_GATE_RADIUS_FT`] of a movable bridge
//!   on a public road is that bridge's traffic gate, which closes only while
//!   the span is raised, so it does not close the street
//!   ([`is_bridge_traffic_gate`]). Chicago tags each river bascule bridge's
//!   gates as `barrier=lift_gate` nodes on the approach.
//! * DERIVED: the private stretch is ONLY AT THE FACILITY END. The search
//!   grows outward from the endpoint over private ways and stops at the first
//!   node the city context reaches over public roads. The public search never
//!   sees a private way, so no chain can cut through another site.
//! * DERIVED: the stretch is not a street. Every edge of it is spoken as
//!   "a service road", never a name or ref from a private way's tags.
//! * ASSUMED: a military site is recognised only by tags on the way itself.
//!   The endpoint screen, which refuses military endpoints, keeps the rest out.
//!
//! Ported from the Python `yard_roads.py`; pure graph code, no map reader.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use super::router::{Miles, RouteGraph};
use super::screen::{tag, TagList};

/// Node barriers a vehicle drives over or through without being stopped.
/// READ from the OSM barrier documentation: every other `barrier` value on a
/// way node (gate, lift_gate, bollard, block, chain and the like) closes it.
const PASSABLE_BARRIERS: [&str; 6] = [
    "cattle_grid",
    "toll_booth",
    "entrance",
    "kerb",
    "height_restrictor",
    "bump_gate",
];
/// A node's own access tags can open its barrier to traffic.
const OPEN_ACCESS: [&str; 5] = ["yes", "permissive", "designated", "destination", "delivery"];
const TRUCK_KEYS: [&str; 4] = ["motor_vehicle", "vehicle", "hgv", "goods"];

/// READ: the way is signed closed to motor vehicles or to trucks.
pub fn bans_trucks(tags: &TagList) -> bool {
    TRUCK_KEYS.iter().any(|key| tag(tags, key) == Some("no"))
}

/// READ: a private surface road a truck bound for the site may use.
pub fn is_yard_road(tags: &TagList, routable_highways: &[&str]) -> bool {
    if !routable_highways.contains(&tag(tags, "highway").unwrap_or("")) {
        return false;
    }
    if tag(tags, "access") != Some("private") {
        return false;
    }
    if tag(tags, "motorroad") == Some("yes") || tag(tags, "service") == Some("emergency_access") {
        return false;
    }
    if tag(tags, "military").is_some() || tag(tags, "landuse") == Some("military") {
        return false;
    }
    !bans_trucks(tags)
}

/// How far from a movable bridge's own nodes its traffic gates stand.
/// Calibrated on Chicago's 2026-11-30 map: the Grand Avenue, Clark Street and
/// LaSalle Street bridge gates sit 29 to 45 ft from the bridge way; 150 ft
/// keeps a margin and stays well inside a city block (330 ft or more).
pub const BRIDGE_GATE_RADIUS_FT: f64 = 150.0;
/// The gate kinds a movable bridge's traffic gate is tagged as.
const BRIDGE_GATE_KINDS: [&str; 2] = ["lift_gate", "gate"];

/// READ: the way is a movable bridge (`bridge=movable`, or any
/// `bridge:movable=*` kind).
pub fn is_movable_bridge(tags: &TagList) -> bool {
    tag(tags, "bridge") == Some("movable") || tag(tags, "bridge:movable").is_some()
}

/// DERIVED: a gate node `gap_ft` from the nearest movable bridge node, on a
/// public road, is the bridge's traffic gate. It closes only while the span
/// is raised, so the street stays open to the truck.
pub fn is_bridge_traffic_gate(tags: &TagList, on_public_road: bool, gap_ft: f64) -> bool {
    on_public_road
        && gap_ft <= BRIDGE_GATE_RADIUS_FT
        && BRIDGE_GATE_KINDS.contains(&tag(tags, "barrier").unwrap_or(""))
        && !tag(tags, "access").is_some_and(|v| v != "yes")
}

/// READ: a node that stops a vehicle on the way it sits on.
pub fn is_blocking_barrier(tags: &TagList) -> bool {
    let barrier = tag(tags, "barrier").unwrap_or("");
    if barrier.is_empty() || PASSABLE_BARRIERS.contains(&barrier) {
        return false;
    }
    !["access"]
        .iter()
        .chain(TRUCK_KEYS.iter())
        .any(|key| tag(tags, key).is_some_and(|v| OPEN_ACCESS.contains(&v)))
}

/// A search state: the node, and whether it was reached over a private edge.
type State = (i64, bool);

/// The shortest path from the city context to the endpoint whose private
/// ways form one stretch at the endpoint, or `None`. Returns the node refs
/// in travel order and, per edge, whether it belongs to the yard stretch.
pub fn yard_road_path(g: &RouteGraph, start: i64, end: i64) -> Option<(Vec<i64>, Vec<bool>)> {
    // 1. Everything the city context reaches over PUBLIC roads. A barrier
    //    node is reached but never driven through, and a no-truck edge is
    //    not used.
    let mut pub_dist: HashMap<i64, f64> = HashMap::from([(start, 0.0)]);
    let mut pub_prev: HashMap<i64, i64> = HashMap::new();
    let mut heap = BinaryHeap::from([Reverse((Miles(0.0), start))]);
    while let Some(Reverse((Miles(miles), node))) = heap.pop() {
        if miles > pub_dist.get(&node).copied().unwrap_or(f64::INFINITY)
            || g.barriers.contains(&node)
        {
            continue;
        }
        for edge in g.edges.get(&node).into_iter().flatten() {
            if g.no_truck.contains(&(node, edge.to)) {
                continue;
            }
            let nd = miles + edge.miles;
            if nd < pub_dist.get(&edge.to).copied().unwrap_or(f64::INFINITY) {
                pub_dist.insert(edge.to, nd);
                pub_prev.insert(edge.to, node);
                heap.push(Reverse((Miles(nd), edge.to)));
            }
        }
    }
    if pub_dist.contains_key(&end) {
        return None; // a public path exists; this rule has nothing to add
    }

    // 2. Grow outward from the endpoint. A barrier node may be crossed
    //    private to public (the yard's gate) but never public to public (a
    //    gate on a public way). A node the public search reached is an exit
    //    and is never grown past, which keeps the private ways in one
    //    stretch at this end.
    let first: State = (end, true);
    let mut yard_dist: HashMap<State, f64> = HashMap::from([(first, 0.0)]);
    let mut yard_prev: HashMap<State, State> = HashMap::new();
    let mut exits: Vec<(Miles, State)> = Vec::new();
    let mut yard_heap = BinaryHeap::from([Reverse((Miles(0.0), end, true))]);
    while let Some(Reverse((Miles(miles), node, by_private))) = yard_heap.pop() {
        let state = (node, by_private);
        if miles > yard_dist.get(&state).copied().unwrap_or(f64::INFINITY) {
            continue;
        }
        let private_steps = g
            .yard_edges
            .get(&node)
            .into_iter()
            .flatten()
            .map(|&(to, m)| (to, m, true));
        let public_steps = g
            .edges
            .get(&node)
            .into_iter()
            .flatten()
            .filter(|edge| !g.no_truck.contains(&(node, edge.to)))
            .map(|edge| (edge.to, edge.miles, false));
        for (nxt, edge_miles, private) in private_steps.chain(public_steps) {
            if g.barriers.contains(&node) && !by_private && !private {
                continue;
            }
            let nxt_state = (nxt, private);
            let nd = miles + edge_miles;
            if nd >= yard_dist.get(&nxt_state).copied().unwrap_or(f64::INFINITY) {
                continue;
            }
            if let Some(public_miles) = pub_dist.get(&nxt) {
                if g.barriers.contains(&nxt) && !private {
                    continue; // public, gate, public
                }
                yard_dist.insert(nxt_state, nd);
                yard_prev.insert(nxt_state, state);
                exits.push((Miles(nd + public_miles), nxt_state));
                continue;
            }
            yard_dist.insert(nxt_state, nd);
            yard_prev.insert(nxt_state, state);
            yard_heap.push(Reverse((Miles(nd), nxt, private)));
        }
    }
    let (_, exit_state) = exits.into_iter().min()?;

    // 3. Stitch: city context to the exit over public roads, exit to the
    //    endpoint over the yard stretch.
    let mut public_nodes = vec![exit_state.0];
    while let Some(&last) = public_nodes.last() {
        if last == start {
            break;
        }
        public_nodes.push(*pub_prev.get(&last)?);
    }
    public_nodes.reverse();
    let mut yard_nodes = Vec::new();
    let mut used_private = false;
    let mut state = exit_state;
    while state != first {
        used_private = used_private || state.1;
        state = *yard_prev.get(&state)?;
        yard_nodes.push(state.0);
    }
    if !used_private {
        return None;
    }
    let mut flags = vec![false; public_nodes.len() - 1];
    flags.extend(std::iter::repeat_n(true, yard_nodes.len()));
    public_nodes.extend(yard_nodes);
    Some((public_nodes, flags))
}
