//! The `--find river` finder: a bridge over a river, where the water under
//! the truck plays (`ff_core::sim::outside::Water`).
//!
//! The miles are the drive's own (`Trip::river_crossing_miles`), so the mile
//! the tool promises is the mile the water starts at. Rivers are not ranked:
//! one bridge sounds like the next, so the first on the route comes first.

use ff_core::sim::trip::Trip;

use super::{Hit, DEFAULT_LEAD_MI};

/// Every water crossing on the route, named from its landmark, at the mile
/// the truck reaches the water.
pub fn river_hits(trip: &mut Trip, origin: &str, destination: &str) -> Vec<Hit> {
    let total = trip.total_miles();
    let named: Vec<(f64, String)> = trip
        .rivers
        .iter()
        .filter(|r| (0.0..total).contains(&r.at_mi))
        .map(|r| (r.at_mi, format!("{}: {}", r.kind, r.name)))
        .collect();
    named
        .into_iter()
        .map(|(at, name)| {
            let (limit, _) = trip.speed_limit_at((at - DEFAULT_LEAD_MI).max(0.0));
            Hit {
                origin: origin.to_string(),
                destination: destination.to_string(),
                at_mi: at,
                total_mi: total,
                magnitude: 0.0,
                run_mi: 0.0,
                limit_mph: limit,
                label: name,
                trip_seed: None,
                origin_location: None,
            }
        })
        .collect()
}
