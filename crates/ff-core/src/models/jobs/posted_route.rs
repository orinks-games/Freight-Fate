//! The road a load is posted on: the one dispatch sends it by default.
//!
//! The board posts a load's miles from this road, and every board readout
//! that plans the drive (trip hours, sleeps, the deadline fit, the roads
//! named in the details) plans it on the same road. A placarded load that
//! a tunnel or bridge turns away is posted on its legal road, and twin or
//! turnpike trailers on the first lane they may run. Read on the open road
//! instead, the board said hours for a road the truck never takes.

use std::collections::HashMap;

use once_cell::sync::Lazy;
use parking_lot::Mutex;

use crate::data::lcv_turnpikes::{cargo_requires_lcv_turnpike, filter_lcv_turnpike_routes};
use crate::data::national_network::{cargo_requires_national_network, filter_staa_doubles_routes};
use crate::data::world::World;
use crate::data::world_models::{CrossingLoad, Route};

use super::Job;

/// Posted roads that cost more than the cached open-road search: a legal
/// road around a refusing crossing, or a lane picked from the options.
/// Keyed by world, the two ends and the load as the crossings judge it.
type PostedCache = HashMap<(usize, String, String, String), Option<Route>>;
static POSTED_CACHE: Lazy<Mutex<PostedCache>> = Lazy::new(|| Mutex::new(HashMap::new()));

/// The road dispatch sends `cargo_key` from `origin` to `to` by default,
/// before construction or weather re-rank the options: the first of the
/// options the pickup screen offers. None when it offers none.
pub fn posted_route(
    world: &World,
    origin: &str,
    to: &str,
    cargo_key: &str,
    load: &CrossingLoad,
) -> Option<Route> {
    let doubles = cargo_requires_national_network(cargo_key);
    let turnpike = cargo_requires_lcv_turnpike(cargo_key);
    if !load.regulated() && !doubles && !turnpike {
        return world.supported_route(origin, to, None).ok().flatten();
    }
    let key = (
        world as *const World as usize,
        world.resolve_city_key(origin),
        world.resolve_city_key(to),
        // A lane for twins or turnpike doubles is the same whatever the
        // load weighs; only a regulated load's legal road turns on it.
        if load.regulated() {
            format!("{cargo_key}|{load:?}")
        } else {
            cargo_key.to_string()
        },
    );
    if let Some(cached) = POSTED_CACHE.lock().get(&key) {
        return cached.clone();
    }
    let route = if !doubles && !turnpike {
        world.legal_route(origin, to, load).ok().flatten()
    } else {
        let options = if load.regulated() {
            world.legal_route_options(origin, to, 3, load)
        } else {
            world.supported_route_options(origin, to, 3)
        }
        .unwrap_or_default();
        let lanes = if doubles {
            filter_staa_doubles_routes(&options)
        } else {
            filter_lcv_turnpike_routes(&options)
        };
        lanes.into_iter().next()
    };
    POSTED_CACHE.lock().insert(key, route.clone());
    route
}

impl Job {
    /// The road this load is posted on, from its origin to `to` (its
    /// destination, or the ferry port while the crossing is ahead); see
    /// [`posted_route`]. A repositioning move runs the open road.
    pub fn posted_route_to(&self, world: &World, to: &str) -> Option<Route> {
        if self.bobtail {
            return world.supported_route(&self.origin, to, None).ok().flatten();
        }
        posted_route(
            world,
            &self.origin,
            to,
            self.cargo.key,
            &self.crossing_load(),
        )
    }

    /// [`Self::posted_route_to`] the destination.
    pub fn posted_route(&self, world: &World) -> Option<Route> {
        self.posted_route_to(world, &self.destination)
    }
}
