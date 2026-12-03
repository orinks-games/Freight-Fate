//! Where a carrier's trucks belong, and whether a truck is away from it.
//!
//! A carrier's home states come from the road map alone. Take the road
//! graph with only the legs whose two ends are in the carrier's base
//! country. Every city in a connected part of that graph that holds one of
//! the carrier's terminals is home ground, and so is every terminal's own
//! state. Today that makes the 48 states and DC home to every lower 48
//! carrier, Alaska home to the carriers based there, and all of Canada home
//! to a Canadian carrier. A carrier with no terminals (a driver on their own
//! authority has no carrier) has no home states.
//!
//! A truck is away when it stands in its carrier's base country, in a state
//! that is not a home state. A truck in the other country is not away: the
//! lane law decides that board. For a truck that is away, a load back is a
//! load whose destination is in a home state, and dispatch offers it first
//! (`dispatch_fit`). Design: `docs/dispatch-realism-design.md`, section
//! "Dispatch steers a truck back to its carrier's roads (2026-12-03)".

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::data::world::World;
use crate::models::carriers::Carrier;

#[cfg(test)]
mod tests;

/// A carrier's home ground: its base country and the state codes in it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HomeStates {
    pub country: String,
    pub states: HashSet<String>,
}

impl HomeStates {
    /// Whether a truck at a place in `country` and `state` is away.
    pub fn away_at(&self, country: &str, state: &str) -> bool {
        !self.states.is_empty()
            && country.eq_ignore_ascii_case(&self.country)
            && !self.states.contains(&state.to_ascii_uppercase())
    }

    /// Whether a place is home ground.
    pub fn holds(&self, country: &str, state: &str) -> bool {
        country.eq_ignore_ascii_case(&self.country)
            && self.states.contains(&state.to_ascii_uppercase())
    }
}

/// The derivation on any graph, so a test can hand it a small one.
///
/// `place` answers a city key's country and state code, `None` for a key
/// that is not a city. `edges` are the legs' two ends.
pub fn derive_home_states<'a>(
    place: impl Fn(&str) -> Option<(&'a str, &'a str)>,
    edges: impl IntoIterator<Item = (&'a str, &'a str)>,
    terminals: &[String],
    country: &str,
) -> HomeStates {
    let in_country = |key: &str| place(key).is_some_and(|(c, _)| c.eq_ignore_ascii_case(country));
    let mut adjacency: HashMap<&str, Vec<&str>> = HashMap::new();
    for (a, b) in edges {
        if in_country(a) && in_country(b) {
            adjacency.entry(a).or_default().push(b);
            adjacency.entry(b).or_default().push(a);
        }
    }
    let mut states = HashSet::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for terminal in terminals {
        let Some((terminal_country, terminal_state)) = place(terminal) else {
            continue;
        };
        states.insert(terminal_state.to_ascii_uppercase());
        if !terminal_country.eq_ignore_ascii_case(country) {
            continue;
        }
        let mut stack = vec![terminal.as_str()];
        while let Some(city) = stack.pop() {
            if !seen.insert(city) {
                continue;
            }
            if let Some((_, state)) = place(city) {
                states.insert(state.to_ascii_uppercase());
            }
            if let Some(next) = adjacency.get(city) {
                stack.extend(next.iter().copied().filter(|n| !seen.contains(n)));
            }
        }
    }
    HomeStates {
        country: country.to_ascii_uppercase(),
        states,
    }
}

/// The carrier's home states on this world, derived once per world and
/// carrier.
pub fn home_states(world: &World, carrier: &Carrier) -> Arc<HomeStates> {
    world.memo_home_states(&carrier.key, || {
        derive_home_states(
            |key| {
                world
                    .cities
                    .get(key)
                    .map(|c| (c.country.as_str(), c.state_code.as_str()))
            },
            world
                .legs
                .iter()
                .map(|leg| (leg.a.as_str(), leg.b.as_str())),
            &carrier.terminal_city_keys,
            carrier.home_country(),
        )
    })
}

/// Whether a truck of this carrier standing in `city` is away from its
/// carrier's roads. `false` for a city that is not on the map.
pub fn truck_is_away(world: &World, carrier: &Carrier, city: &str) -> bool {
    let key = world.resolve_city_key(city);
    world
        .cities
        .get(&key)
        .is_some_and(|c| home_states(world, carrier).away_at(&c.country, &c.state_code))
}

/// Whether a load to `destination` takes this carrier's truck standing in
/// `here` back to its carrier's roads: the truck is away, and the load
/// ends in a home state. Always `false` when the truck is not away.
pub fn is_load_back(world: &World, carrier: &Carrier, here: &str, destination: &str) -> bool {
    if !truck_is_away(world, carrier, here) {
        return false;
    }
    let key = world.resolve_city_key(destination);
    world
        .cities
        .get(&key)
        .is_some_and(|c| home_states(world, carrier).holds(&c.country, &c.state_code))
}
