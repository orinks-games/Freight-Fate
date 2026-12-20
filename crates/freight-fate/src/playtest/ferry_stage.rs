//! A staged drive that ends at a ferry terminal under a load booked across
//! the water: `start_at`'s `ferry_to`. The drive is the road to the
//! departure port, the way dispatch hands it over; the receiver waits in
//! the crossing until the terminal screen boards the truck.

use ff_core::data::ferries::ferries;
use ff_core::models::jobs::ferry_lane::{book, route_carries_loads, FerryLoad};
use ff_core::sim::ferry::{fare_for, truck_length_ft, FerryPassage};

use crate::app::GameContext;
use crate::states::city::ferry::ferry_clock;
use crate::states::driving::DrivingState;

/// Book the staged load across the water to `receiver_city`: the drive's
/// own destination must be a ferry port, and a route from it must carry a
/// loaded truck to a port the receiver can be reached from by road.
pub fn stage_ferry_load(
    ctx: &mut GameContext,
    driving: &mut DrivingState,
    receiver_city: &str,
    late: bool,
) -> Result<String, String> {
    let data = ferries().ok_or("there is no ferry data")?;
    let world = ctx.world;
    let receiver_key = world.resolve_city_key(receiver_city);
    world
        .city(&receiver_key)
        .map_err(|_| format!("{receiver_city:?} is not a city on the map"))?;
    let port_city = world.resolve_city_key(&driving.job.destination);
    let depart = data
        .ports
        .iter()
        .find(|p| world.resolve_city_key(&p.city) == port_city)
        .ok_or_else(|| format!("{port_city} has no ferry port; stage a drive that ends at one"))?;
    let crossing = data
        .routes
        .iter()
        .filter(|r| r.from == depart.code && route_carries_loads(data, r))
        .filter_map(|r| {
            let arrive = data.port(&r.to)?;
            let from_port_mi = if world.resolve_city_key(&arrive.city) == receiver_key {
                0.0
            } else {
                world
                    .supported_route(&arrive.city, &receiver_key, None)
                    .ok()
                    .flatten()?
                    .miles()
            };
            Some((r, arrive, from_port_mi))
        })
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .ok_or_else(|| {
            format!(
                "no ferry from {} carries a load toward {receiver_key}",
                depart.code
            )
        })?;
    let (route, arrive, from_port_mi) = crossing;
    let cargo = driving.job.cargo.key;
    let receiver = world
        .city(&receiver_key)
        .map_err(|e| e.to_string())?
        .locations
        .iter()
        .find(|l| l.receives.iter().any(|c| c == cargo))
        .or_else(|| {
            world
                .city(&receiver_key)
                .ok()?
                .locations
                .iter()
                .find(|l| l.roles.iter().any(|r| r == "receiver"))
        })
        .cloned()
        .ok_or_else(|| format!("{receiver_key} has no receiver"))?;
    let to_port_mi = driving.trip.total_miles();
    let left_mi = (to_port_mi - driving.trip.position_mi).max(0.0);
    let mut load = FerryLoad {
        from: route.from.clone(),
        to: route.to.clone(),
        depart_city: depart.city.clone(),
        arrive_city: arrive.city.clone(),
        to_port_mi,
        from_port_mi,
        fare_usd: fare_for(route, truck_length_ft(data, "", true)).unwrap_or(0.0),
        after_road_h: from_port_mi / 45.0 + 2.0,
        to_port_h: left_mi / 50.0,
        passage: FerryPassage::None,
        final_stop: None,
        empty: false,
        to_port_cities: Vec::new(),
    };
    let now = driving.absolute_game_hour(ctx, None);
    let clock = ferry_clock(ctx);
    let (sailing, deadline) = if late {
        // The sailing the truck has just missed: the latest one booked from
        // an earlier hour whose check-in closed before now.
        (1..=24 * 21)
            .rev()
            .filter_map(|back| {
                book(
                    world,
                    data,
                    &load,
                    now - f64::from(back),
                    load.to_port_h,
                    clock,
                )
            })
            .filter(|(sailing, _)| sailing.check_in_by_h < now)
            .max_by(|a, b| a.0.check_in_by_h.total_cmp(&b.0.check_in_by_h))
    } else {
        book(world, data, &load, now, load.to_port_h, clock)
    }
    .ok_or("no sailing on the schedule from that port")?;
    load.passage = FerryPassage::Booked(sailing);
    let mut job = driving.job.clone();
    job.destination = receiver_key.clone();
    job.destination_location = receiver.name.clone();
    job.destination_type = receiver.facility_type.clone();
    job.destination_facility_id = receiver.id.clone();
    job.destination_locality = receiver.locality.clone();
    job.destination_spoken = world.spoken_city(&receiver_key, None);
    job.distance_mi = to_port_mi + from_port_mi;
    // The shipper pays the fare inside the load's pay, as the board prices it.
    job.pay += load.fare_usd;
    job.deadline_game_h = deadline;
    job.ferry = Some(load);
    driving.job = job.to_port_leg(world, data);
    Ok(format!(
        "Booked across the water from {} to {} for {} at {}.",
        depart.terminal, arrive.city, receiver.name, receiver_key
    ))
}
