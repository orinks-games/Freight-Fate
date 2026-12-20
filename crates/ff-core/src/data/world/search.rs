//! The route search: one Dijkstra over the leg graph, run to a single city
//! for a route, or out to every city for a dispatch board.
//!
//! A board in a new city needs a supported route to every city on the map.
//! One search per destination repeats the same work hundreds of times, so
//! [`World::warm_supported_routes_from`] runs the search once from the
//! origin and keeps every route it finds. The routes are the same ones the
//! single searches return: a search that stops when it reaches its city has
//! popped and relaxed exactly what the full search had by then, in the same
//! order, so the path it keeps is the same path.

use std::cell::Cell;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::sync::Arc;

use super::{OrdF64, Penalties, World, DETOUR_TIE_BREAK_MILES, TRUCK_ADVISORY_COST_MULT};
use crate::data::world_models::{Leg, Route};

/// Each reached city's parent and the leg that reaches it from there.
type Tree = HashMap<String, (String, Arc<Leg>)>;

thread_local! {
    /// Route searches run on this thread, every world together.
    static SEARCHES: Cell<usize> = const { Cell::new(0) };
}

/// How many route searches this thread has run. A test reads it before and
/// after a screen opens to hold that screen to a budget, and tests running
/// beside it on other threads do not move it: a board that went back to
/// one search per city on the map would run thousands.
pub fn route_searches_run() -> usize {
    SEARCHES.with(Cell::get)
}

impl World {
    /// The Dijkstra behind [`Self::shortest_route`], for resolved keys of
    /// known cities; `within` keeps the search on legs inside one country.
    pub(super) fn search(
        &self,
        start: &str,
        end: &str,
        penalties: Option<&Penalties>,
        require_metadata: bool,
        within: Option<&str>,
    ) -> Option<Route> {
        let tree = self.search_tree(start, Some(end), penalties, require_metadata, within);
        route_in_tree(&tree, start, end)
    }

    /// The search's tree from `start`. With an `end`, it stops when that
    /// city is reached; without one it reaches every city it can.
    fn search_tree(
        &self,
        start: &str,
        end: Option<&str>,
        penalties: Option<&Penalties>,
        require_metadata: bool,
        within: Option<&str>,
    ) -> Tree {
        SEARCHES.with(|n| n.set(n.get() + 1));
        let start = start.to_string();
        let has_penalties = penalties.is_some_and(|p| !p.is_empty());
        let mut dist: HashMap<String, f64> = HashMap::new();
        dist.insert(start.clone(), 0.0);
        let mut prev: Tree = HashMap::new();
        let mut heap: BinaryHeap<Reverse<(OrdF64, String)>> = BinaryHeap::new();
        heap.push(Reverse((OrdF64(0.0), start)));
        let mut visited: HashSet<String> = HashSet::new();
        while let Some(Reverse((OrdF64(d), city))) = heap.pop() {
            if !visited.insert(city.clone()) {
                continue;
            }
            if end == Some(city.as_str()) {
                break;
            }
            let Some(legs) = self.adjacency.get(&city) else {
                continue;
            };
            for leg in legs {
                if require_metadata && !self.leg_metadata_complete(leg) {
                    continue;
                }
                if within.is_some_and(|country| !self.leg_within(leg, country)) {
                    continue;
                }
                let nxt = leg.other(&city);
                // A leg's reverse record is the same road the other way; a
                // detour leg is a different road, so it neither hides nor is
                // hidden by the leg it bypasses.
                let has_forward_leg = leg.detour_for.is_empty()
                    && legs.iter().any(|candidate| {
                        candidate.detour_for.is_empty()
                            && candidate.a.as_str() == city
                            && candidate.b.as_str() == nxt
                            && (!require_metadata || self.leg_metadata_complete(candidate))
                    });
                if leg.a.as_str() != city && has_forward_leg {
                    continue;
                }
                let mut cost = if has_penalties {
                    leg.miles
                        * penalties
                            .and_then(|p| p.get(&leg.id))
                            .copied()
                            .unwrap_or(1.0)
                } else {
                    leg.miles
                };
                if !leg.detour_for.is_empty() {
                    cost += DETOUR_TIE_BREAK_MILES;
                }
                if !leg.truck_advisory.is_empty() {
                    // Strong avoidance, never refusal. Calibrated against the
                    // decision real carriers make at Red Mountain Pass: they
                    // accept the ~1.7x-distance detour through Cortez and
                    // Moab rather than run a warned pass, so the multiplier
                    // only has to clear that ratio for the detour to win
                    // wherever one exists; 2.5 clears it with margin. A pair
                    // of towns whose ONLY road is the warned one still
                    // routes -- the advisory is a warning, not a wall.
                    cost *= TRUCK_ADVISORY_COST_MULT;
                }
                let nd = d + cost;
                if nd < dist.get(nxt).copied().unwrap_or(f64::INFINITY) {
                    dist.insert(nxt.to_string(), nd);
                    prev.insert(nxt.to_string(), (city.clone(), Arc::clone(leg)));
                    heap.push(Reverse((OrdF64(nd), nxt.to_string())));
                }
            }
        }
        prev
    }

    /// The supported route from `start` to every other city on the map
    /// (None where no road reaches), from two searches instead of one per
    /// city: the search inside the start's own country, and the search
    /// across both. Each is the route [`Self::supported_route`] finds on its
    /// own (see the module note). Empty for a city not on the map.
    pub fn supported_routes_from(&self, start: &str) -> Vec<(String, Option<Route>)> {
        let start = self.resolve_city_key(start);
        self.routes_from(&start, |_| true)
    }

    /// Fill the supported-route cache from `start` to every city with
    /// [`Self::supported_routes_from`], so a board that asks afterwards
    /// finds every answer waiting. Pairs already cached are left as they
    /// are.
    pub fn warm_supported_routes_from(&self, start: &str) {
        let start = self.resolve_city_key(start);
        let cached: HashSet<String> = {
            let cache = self.supported_route_cache.lock();
            self.cities
                .keys()
                .filter(|end| cache.contains_key(&(start.clone(), (*end).clone())))
                .cloned()
                .collect()
        };
        if cached.len() + 1 >= self.cities.len() {
            return;
        }
        let routes = self.routes_from(&start, |end| !cached.contains(end));
        let mut cache = self.supported_route_cache.lock();
        for (end, route) in routes {
            cache.entry((start.clone(), end)).or_insert(route);
        }
    }

    /// The routes from a resolved `start` to every other city `wanted`.
    fn routes_from(
        &self,
        start: &str,
        wanted: impl Fn(&str) -> bool,
    ) -> Vec<(String, Option<Route>)> {
        let Some(origin) = self.cities.get(start) else {
            return Vec::new();
        };
        let country = origin.country.as_str();
        let home = self.search_tree(start, None, None, true, Some(country));
        let open = self.search_tree(start, None, None, true, None);
        self.cities
            .iter()
            .filter(|(end, _)| end.as_str() != start && wanted(end))
            .map(|(end, city)| {
                let route = (city.country == country)
                    .then(|| route_in_tree(&home, start, end))
                    .flatten()
                    .or_else(|| route_in_tree(&open, start, end));
                (end.clone(), route)
            })
            .collect()
    }
}

/// The route to `end` in a search tree from `start`, or None when the
/// search never reached it.
fn route_in_tree(tree: &Tree, start: &str, end: &str) -> Option<Route> {
    if !tree.contains_key(end) && start != end {
        return None;
    }
    let mut cities = vec![end.to_string()];
    let mut legs: Vec<Arc<Leg>> = Vec::new();
    let mut cur = end;
    while cur != start {
        let (parent, leg) = tree.get(cur).expect("every reached city has a parent");
        legs.push(Arc::clone(leg));
        cities.push(parent.clone());
        cur = parent;
    }
    cities.reverse();
    legs.reverse();
    Some(Route::new(cities, legs))
}
