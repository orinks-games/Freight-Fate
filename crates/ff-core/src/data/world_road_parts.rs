//! The road graph's connected parts: which towns a road joins, and the
//! mainland. A town in another part is across the water: an island with
//! roads of its own (Newfoundland, Vancouver Island) or a town no road
//! reaches (Juneau). The ferry board, the hiring rule and the agent server
//! ask here; nothing else derives it.

use std::collections::HashMap;

use super::World;

/// The road graph's connected parts (`World::road_part`).
#[derive(Debug, Default)]
pub(super) struct RoadParts {
    part_of: HashMap<String, usize>,
    mainland: Option<usize>,
}

impl World {
    /// The connected parts of the road graph: each city's part, and the
    /// part with the most cities, the mainland. Derived once per world.
    fn road_parts(&self) -> &RoadParts {
        self.road_parts_memo.get_or_init(|| {
            let mut part_of: HashMap<String, usize> = HashMap::new();
            let mut sizes: Vec<usize> = Vec::new();
            for start in self.cities.keys() {
                if part_of.contains_key(start) {
                    continue;
                }
                let part = sizes.len();
                let mut size = 0;
                let mut stack = vec![start.clone()];
                part_of.insert(start.clone(), part);
                while let Some(city) = stack.pop() {
                    size += 1;
                    for leg in self.adjacency.get(&city).into_iter().flatten() {
                        for next in [&leg.a, &leg.b] {
                            if !part_of.contains_key(next) && self.cities.contains_key(next) {
                                part_of.insert(next.clone(), part);
                                stack.push(next.clone());
                            }
                        }
                    }
                }
                sizes.push(size);
            }
            // The first largest part, in the map's city order, is the
            // mainland.
            let mainland = sizes
                .iter()
                .enumerate()
                .fold(None, |best: Option<(usize, usize)>, (i, &n)| match best {
                    Some((_, m)) if m >= n => best,
                    _ => Some((i, n)),
                })
                .map(|(i, _)| i);
            RoadParts { part_of, mainland }
        })
    }

    /// Which connected part of the road graph a city is in; `None` for a
    /// city not on the map. Two cities in different parts have no road
    /// between them: an island and the mainland, or a town no road reaches.
    pub fn road_part(&self, city: &str) -> Option<usize> {
        self.road_parts()
            .part_of
            .get(&self.resolve_city_key(city))
            .copied()
    }

    /// Whether a road joins two cities: both on the map, in one road part.
    pub fn same_road_part(&self, a: &str, b: &str) -> bool {
        matches!((self.road_part(a), self.road_part(b)), (Some(x), Some(y)) if x == y)
    }

    /// Whether a city is on the mainland: the road part with the most
    /// cities. An island with roads of its own (Newfoundland) and a town no
    /// road reaches (Juneau) are not.
    pub fn on_mainland(&self, city: &str) -> bool {
        let parts = self.road_parts();
        parts.mainland.is_some() && self.road_part(city) == parts.mainland
    }
}
