//! A site's departure chain, routed out of the site.
//!
//! The game used to drive a departure as the arrival chain reversed. Once
//! arrivals keep to one-way streets, a reversed chain drives every one-way
//! block of it the wrong way: 54 of the 61 default chains of the ten-city
//! pilot (2026-12-10). A departure is now routed on its own, from the site to
//! the node the arrival chain starts from, and stored beside it.
//!
//! The search runs on the graph with every edge turned around
//! ([`reversed`]), from the arrival's start node to the site, so it reuses
//! the arrival's snap, yard-road fallback and budget unchanged; the path it
//! finds is then driven backwards. Each turn is costed on the hand the truck
//! really takes it (`RouteGraph::mirrored`), and the spoken chain, its
//! corners, limits and controls are read off the real graph along the
//! outbound path, so a stop sign facing the departing truck is the one it
//! hears.

use std::collections::HashMap;

use super::common::haversine_mi;
use super::router::{budget, fastest_between, Edge, EdgeKind, RouteGraph, RoutePath};
use super::segments::{collapse_segments_from, RawEdge, Segment};

/// The graph with every public edge turned around. Its headings are the
/// real ones plus 180 degrees, so a corner reads the same angle on the
/// other hand; edges keep their way order for a deterministic search.
pub fn reversed(g: &RouteGraph) -> RouteGraph {
    let mut edges: HashMap<i64, Vec<Edge>> = HashMap::new();
    let mut from_nodes: Vec<&i64> = g.edges.keys().collect();
    from_nodes.sort_unstable();
    for &from in from_nodes {
        for edge in &g.edges[&from] {
            edges.entry(edge.to).or_default().push(Edge {
                to: from,
                miles: edge.miles,
                road: edge.road.clone(),
                mph: edge.mph,
                head_deg: (edge.tail_deg + 180.0).rem_euclid(360.0),
                tail_deg: (edge.head_deg + 180.0).rem_euclid(360.0),
            });
        }
    }
    RouteGraph {
        nodes: g.nodes.clone(),
        edges,
        yard_nodes: g.yard_nodes.clone(),
        yard_edges: g.yard_edges.clone(),
        no_truck: g.no_truck.clone(),
        barriers: g.barriers.clone(),
        truck_legal: g.truck_legal,
        forward: g.forward.iter().map(|&(a, b)| (b, a)).collect(),
        service: g.service.clone(),
        major: g.major.clone(),
        street_deg: g.street_deg.clone(),
        controls: g.controls.clone(),
        fill_mph: g.fill_mph.clone(),
        designated: g.designated.clone(),
        residential: g.residential.clone(),
        not_through: g.not_through.clone(),
        roundabout: g.roundabout.iter().map(|&(a, b)| (b, a)).collect(),
        against_oneway: g.against_oneway,
        mirrored: !g.mirrored,
    }
}

/// The departure from where `arrival` ends to where it starts, routed on
/// `turned` (the [`reversed`] graph of `g`), as the real path on `g` and its
/// spoken segments. `None` where no legal path leaves the site.
///
/// The departure leaves from the arrival's own last node, never from a
/// fresh snap of the site: a site the arrival reached over its own private
/// road is left by that road, and the public search ends exactly at the node
/// where the arrival came off the street.
pub fn departure_path(
    g: &RouteGraph,
    turned: &RouteGraph,
    arrival: &RoutePath,
    approach_miles: f64,
    max_segments: Option<usize>,
) -> Option<(RoutePath, Vec<Segment>)> {
    let start = *arrival.nodes.first()?;
    // The arrival's trailing run of private yard edges, left the way it came.
    let yard = arrival
        .kinds
        .iter()
        .rev()
        .take_while(|kind| **kind == EdgeKind::Private)
        .count();
    let street_end = arrival.nodes[arrival.nodes.len() - 1 - yard];
    let back = fastest_between(turned, start, street_end, approach_miles)?;
    let public = driven_backwards(g, &back)?;
    let path = if yard == 0 {
        public
    } else {
        let tail = arrival.nodes.len() - 1 - yard;
        let mut nodes: Vec<i64> = arrival.nodes[tail..].iter().rev().copied().collect();
        let mut coords: Vec<(f64, f64)> = arrival.coords[tail..].iter().rev().copied().collect();
        let mut edges: Vec<RawEdge> = arrival.edges[tail..].iter().rev().cloned().collect();
        let mut kinds = vec![EdgeKind::Private; yard];
        nodes.extend(public.nodes.iter().skip(1));
        coords.extend(public.coords.iter().skip(1));
        edges.extend(public.edges);
        kinds.extend(public.kinds);
        RoutePath {
            nodes,
            coords,
            edges,
            kinds,
            yard_miles: arrival.yard_miles,
        }
    };
    if path.edges.iter().map(|e| e.miles).sum::<f64>() > budget(approach_miles) {
        return None;
    }
    let mut segments = collapse_segments_from(&path.edges, Some(&path.coords), None, yard == 0);
    // A departure runs from the site outward, so a long one keeps its FIRST
    // streets: the ones the truck drives out of the yard. (An arrival keeps
    // its last ones for the same reason.)
    if let Some(max) = max_segments {
        segments.truncate(max);
    }
    (!segments.is_empty()).then_some((path, segments))
}

/// `path`, found on the turned-around graph, as the truck drives it on `g`.
fn driven_backwards(g: &RouteGraph, path: &RoutePath) -> Option<RoutePath> {
    let nodes: Vec<i64> = path.nodes.iter().rev().copied().collect();
    let coords: Vec<(f64, f64)> = path.coords.iter().rev().copied().collect();
    let kinds: Vec<EdgeKind> = path.kinds.iter().rev().copied().collect();
    let mut edges = Vec::with_capacity(kinds.len());
    for (i, pair) in nodes.windows(2).enumerate() {
        let miles = haversine_mi(coords[i].0, coords[i].1, coords[i + 1].0, coords[i + 1].1);
        let raw = match kinds[i] {
            EdgeKind::Private => RawEdge {
                road: path.edges[path.edges.len() - 1 - i].road.clone(),
                miles,
                mph: None,
                roundabout: false,
            },
            _ => {
                // The real edge the truck drives: the shortest between the pair.
                let edge = g
                    .edges
                    .get(&pair[0])?
                    .iter()
                    .filter(|edge| edge.to == pair[1])
                    .min_by(|a, b| a.miles.total_cmp(&b.miles))?;
                RawEdge {
                    road: edge.road.to_string(),
                    miles,
                    mph: edge.mph,
                    roundabout: g.roundabout.contains(&(pair[0], pair[1])),
                }
            }
        };
        edges.push(raw);
    }
    Some(RoutePath {
        nodes,
        coords,
        edges,
        kinds,
        yard_miles: path.yard_miles,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::world::facilities::router::{route, Start};

    /// First Street runs one way, east, from the city (1) to the site (3);
    /// Second Street loops back north of it both ways (3-4-5-1).
    fn one_way_town() -> RouteGraph {
        let mut g = RouteGraph {
            truck_legal: true,
            ..RouteGraph::default()
        };
        for (id, lat, lon) in [
            (1, 41.0, -87.00),
            (2, 41.0, -86.99),
            (3, 41.0, -86.98),
            (4, 41.005, -86.98),
            (5, 41.005, -87.00),
        ] {
            g.nodes.insert(id, (lat, lon));
        }
        let first: Arc<str> = Arc::from("First Street");
        let second: Arc<str> = Arc::from("Second Street");
        let mi = |a: i64, b: i64, g: &RouteGraph| {
            let (p, q) = (g.nodes[&a], g.nodes[&b]);
            haversine_mi(p.0, p.1, q.0, q.1)
        };
        for (a, b) in [(1, 2), (2, 3)] {
            let miles = mi(a, b, &g);
            g.add_directed(a, b, &first, miles, Some(25.0), (90.0, 90.0));
        }
        for (a, b) in [(3, 4), (4, 5), (5, 1)] {
            let miles = mi(a, b, &g);
            g.add_edge(a, b, &second, miles, Some(25.0));
        }
        g
    }

    #[test]
    fn a_departure_keeps_to_one_way_streets() {
        let g = one_way_town();
        let site = g.nodes[&3];
        let arrival = route(&g, Start::Terminal(1), site, 3.0, None).unwrap();
        assert_eq!(arrival.path.nodes, vec![1, 2, 3]);

        let turned = reversed(&g);
        assert!(turned.mirrored);
        let (path, segments) = departure_path(&g, &turned, &arrival.path, 3.0, None).unwrap();
        // Reversed, the arrival would drive First Street west, against it.
        assert_eq!(path.nodes, vec![3, 4, 5, 1]);
        let roads: Vec<&str> = segments.iter().map(|s| s.road.as_str()).collect();
        assert_eq!(roads, vec!["Second Street"]);
    }

    #[test]
    fn a_departure_leaves_by_the_yard_road_the_arrival_came_in_on() {
        // The arrival came off First Street at 3 onto the site's own road to
        // 6. The departure starts at 6, not at a fresh snap of the site.
        let g = one_way_town();
        let yard = (41.0005, -86.98);
        let arrival = RoutePath {
            nodes: vec![1, 2, 3, 6],
            coords: vec![g.nodes[&1], g.nodes[&2], g.nodes[&3], yard],
            edges: vec![
                RawEdge {
                    road: "First Street".into(),
                    miles: 0.5,
                    mph: Some(25.0),
                    roundabout: false,
                },
                RawEdge {
                    road: "First Street".into(),
                    miles: 0.5,
                    mph: Some(25.0),
                    roundabout: false,
                },
                RawEdge {
                    road: "a service road".into(),
                    miles: 0.03,
                    mph: None,
                    roundabout: false,
                },
            ],
            kinds: vec![EdgeKind::Street, EdgeKind::Street, EdgeKind::Private],
            yard_miles: 0.03,
        };
        let turned = reversed(&g);
        let (path, segments) = departure_path(&g, &turned, &arrival, 3.0, None).unwrap();
        assert_eq!(path.nodes, vec![6, 3, 4, 5, 1]);
        assert_eq!(path.kinds[0], EdgeKind::Private);
        assert_eq!(path.yard_miles, 0.03);
        let roads: Vec<&str> = segments.iter().map(|s| s.road.as_str()).collect();
        assert_eq!(roads.first(), Some(&"a service road"));
        assert_eq!(roads.last(), Some(&"Second Street"));
        // Over the spoken cap, a departure keeps the streets nearest the
        // site, where the truck starts; the far end is dropped.
        let (_, capped) = departure_path(&g, &turned, &arrival, 3.0, Some(1)).unwrap();
        let capped: Vec<&str> = capped.iter().map(|s| s.road.as_str()).collect();
        assert_eq!(capped, vec!["a service road"]);
    }

    #[test]
    fn a_turned_graph_turns_back_to_the_original() {
        let g = one_way_town();
        let back = reversed(&reversed(&g));
        assert!(!back.mirrored);
        let pairs = |g: &RouteGraph| {
            let mut out: Vec<(i64, i64, u64, u64)> = g
                .edges
                .iter()
                .flat_map(|(from, edges)| {
                    edges
                        .iter()
                        .map(move |e| (*from, e.to, e.head_deg.to_bits(), e.tail_deg.to_bits()))
                })
                .collect();
            out.sort_unstable();
            out
        };
        assert_eq!(pairs(&back), pairs(&g));
    }
}
