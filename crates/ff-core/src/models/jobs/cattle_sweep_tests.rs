//! Every cattle pair the board can draw, on its real route: each run it
//! books arrives inside the 28-hour limit after one full 10-hour rest, and
//! none is booked for a team.

use super::*;
use crate::data::world::get_world;
use crate::sim::livestock::{
    cattle_run, livestock_lane_ok, CattleKind, CATTLE_RUN_MARGIN_H, CATTLE_RUN_REST_H, LIMIT_HOURS,
    LIVESTOCK_CARGO_KEY,
};
use crate::sim::trip_route_helpers::haversine_distance_mi;

#[test]
#[cfg_attr(
    not(feature = "slow-tests"),
    ignore = "routes every cattle pair on the map; cargo test-all runs it"
)]
fn every_booked_cattle_run_survives_one_rest_and_needs_no_team() {
    let world = get_world();
    let mut booked = 0;
    for origin_city in world.cities.values() {
        for origin in &origin_city.locations {
            if !matches!(origin.facility_type.as_str(), "sale_barn" | "feed_yard") {
                continue;
            }
            let kind = CattleKind::for_origin(&origin.facility_type);
            for dest_city in world.cities.values() {
                if dest_city.key == origin_city.key {
                    continue;
                }
                for dest in &dest_city.locations {
                    if !livestock_lane_ok(&origin.facility_type, &dest.facility_type)
                        || !dest.receives.iter().any(|k| k == LIVESTOCK_CARGO_KEY)
                    {
                        continue;
                    }
                    let Some(route) = world
                        .supported_route(&origin_city.key, &dest_city.key, None)
                        .ok()
                        .flatten()
                    else {
                        continue;
                    };
                    let drive_h = route_drive_hours(Some(&route), 0.0, Some(world));
                    let air = haversine_distance_mi(origin.lat, origin.lon, dest.lat, dest.lon);
                    let run = cattle_run(kind, drive_h, air);
                    if !run.fits {
                        continue;
                    }
                    booked += 1;
                    let pair = format!("{} to {}", origin_city.key, dest_city.key);
                    assert!(
                        run.total_h + CATTLE_RUN_REST_H + CATTLE_RUN_MARGIN_H <= LIMIT_HOURS,
                        "{pair}: {run:?}"
                    );
                    assert!(!run.team, "{pair} books a team: {run:?}");
                }
            }
        }
    }
    assert!(booked > 100, "only {booked} cattle pairs fit");
}
