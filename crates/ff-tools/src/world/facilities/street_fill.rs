//! The limit the router times each street edge at: the one the stored
//! segment will give the game. A segment's limit is decided for its whole
//! street ([`street_chain::street_limit`]): the reading where `maxspeed` is
//! tagged on at least half its miles, else the statute in town or outside,
//! else the old fill. A path is not known while it is searched, so each
//! street is judged here by its miles in the graph, by the same rule.
//!
//! DERIVED, and an estimate of the segment's limit, not a copy: a segment is
//! the part of a street one chain drives, and its tagged share can differ
//! from the street's in the whole graph. The bake's report counts the chains
//! where the router's price and the stored chain's disagree.

use std::collections::HashMap;
use std::sync::Arc;

use ff_core::pyfmt::round_py_n;

use super::router::RouteGraph;
use super::segments::{add_speed, resolve_speed, JUNCTION_LINK};
use super::street_chain::{street_limit, LimitTable, StretchPlace};
use super::town::TownJudge;

/// One street's tagged miles by limit, and its miles in all.
#[derive(Default)]
struct StreetMiles {
    speed_miles: Vec<(f64, f64)>,
    miles: f64,
}

/// Whether each edge's midpoint is in town, by node pair, for one state:
/// the graphs of one city's sites overlap, and the boundary test is the
/// slow part of a fill.
#[derive(Default)]
pub struct TownCache {
    state: String,
    in_town: HashMap<(i64, i64), bool>,
}

/// Fill `g.fill_mph` with the limit the game will drive on every public
/// edge but a junction link, which takes the street it leaves.
pub fn fill_limits(
    g: &mut RouteGraph,
    judge: &dyn TownJudge,
    limits: &LimitTable,
    state: &str,
    cache: &mut TownCache,
) {
    if cache.state != state {
        cache.state = state.to_string();
        cache.in_town.clear();
    }
    let mut streets: HashMap<Arc<str>, StreetMiles> = HashMap::new();
    let mut pairs: Vec<(i64, i64, Arc<str>, f64)> = Vec::new();
    for (&from, edges) in &g.edges {
        for edge in edges {
            // Each road once, whichever ways it may be driven.
            let both = g
                .edges
                .get(&edge.to)
                .is_some_and(|back| back.iter().any(|e| e.to == from));
            if (both && from > edge.to) || edge.road.as_ref() == JUNCTION_LINK {
                continue;
            }
            let street = streets.entry(Arc::clone(&edge.road)).or_default();
            street.miles += edge.miles;
            if let Some(mph) = edge.mph {
                add_speed(&mut street.speed_miles, mph, edge.miles);
            }
            pairs.push((from, edge.to, Arc::clone(&edge.road), edge.miles));
        }
    }
    let mut fill = HashMap::with_capacity(pairs.len());
    for (a, b, road, miles) in pairs {
        let street = &streets[&road];
        let read_mi: f64 = street.speed_miles.iter().map(|(_, mi)| mi).sum();
        let fallback_mph = resolve_speed(&street.speed_miles, &road);
        let mut place = StretchPlace {
            read_mph: (read_mi > 0.0 && read_mi * 2.0 >= street.miles).then_some(fallback_mph),
            // A service way lies at the chain's ends, past the driveway.
            past_driveway: g.service.contains(&(a, b)),
            fallback_mph,
            ..StretchPlace::default()
        };
        if place.read_mph.is_none() && !place.past_driveway {
            let (Some(pa), Some(pb)) = (g.nodes.get(&a), g.nodes.get(&b)) else {
                continue;
            };
            let lat = round_py_n((pa.0 + pb.0) / 2.0, 4);
            let lon = round_py_n((pa.1 + pb.1) / 2.0, 4);
            let in_town = *cache
                .in_town
                .entry((a.min(b), a.max(b)))
                .or_insert_with(|| judge.in_town_in(state, lat, lon));
            if in_town {
                place.town_mi = miles;
            } else {
                place.rural_mi = miles;
                if g.major.contains(&(a, b)) {
                    place.major_mi = miles;
                }
            }
        }
        fill.insert((a.min(b), a.max(b)), street_limit(&place, limits, state).0);
    }
    g.fill_mph = fill;
}
