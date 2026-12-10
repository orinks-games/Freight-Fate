//! The trip side of the facility-approach layer: the status line names the
//! dock, and a long synthetic approach steps its posted speeds down (the sim
//! half of `tests/test_facility_approaches.py`).

use crate::sim_support::*;
use ff_core::data::world_models::{CorridorDetail, Leg, Route, StateMileage};
use ff_core::sim::trip::{Trip, TripOptions};
use ff_core::sim::trip_models::TripEventKind;
use ff_core::sim::vehicle::TruckState;
use ff_core::sim::weather::WeatherSystem;

#[test]
fn test_facility_approach_status_names_the_dock_not_the_town() {
    // Owner playtest 2026-07-19: 14 miles of "toward Camp Verde" while
    // pulling out of Camp Verde for its own warehouse read as a wrong turn.
    let leg = Leg::new(
        "camp_verde_az_us",
        "camp_verde_az_us",
        14.0,
        "South Quarterhorse Lane",
        "flat",
        Vec::new(),
    )
    .with_detail(CorridorDetail {
        state_miles: vec![StateMileage::new("Arizona", 14.0)],
        ..Default::default()
    });
    let route = Route::from_legs(
        vec![
            "camp_verde_az_us".to_string(),
            "camp_verde_az_us".to_string(),
        ],
        vec![leg],
    );
    let trip = Trip::new(
        route,
        TruckState::default(),
        WeatherSystem::new("desert_southwest", Some(1), None, None, true),
        TripOptions {
            seed: Some(2),
            destination_label: "dry warehouse Camp Verde Dry Warehouse".to_string(),
            world: Some(world()),
            ..Default::default()
        },
    );
    let status = trip.progress_summary(true);
    assert!(
        status.contains("toward dry warehouse Camp Verde Dry Warehouse"),
        "{status}"
    );
    assert!(!status.contains("toward Camp Verde,"), "{status}");
    assert!(
        status.contains("Destination dry warehouse Camp Verde Dry Warehouse."),
        "{status}"
    );
}

#[test]
fn test_long_synthetic_approach_steps_down_45_25_15() {
    // Owner design 2026-07-24: a long local approach is an arterial before it
    // is an access road -- 45 wide out, 25 for the last two miles, 15 at the
    // gate. A blanket 25 for six-plus miles was a crawl no city posts.
    let w = world();
    // Madison Cold Storage became estimated-near-city @2.1 mi after far-pin
    // regeocode, and the 2026-09-16 route sweep gave Kenosha Dry Warehouse
    // a real 0.8-mile chain. Payson Quarry went with the 2026-09-20 stand-in
    // cut -- Payson has no surveyed freight site at all, so it holds one
    // company yard now. Port Saint Lucie is the same case this test needs: a
    // facility no sweep can route, whose 3.4-mile approach stays synthetic.
    let route = w
        .facility_approach_route(
            "port_saint_lucie_fl_us",
            "Port Saint Lucie Grocery Distribution Center",
        )
        .expect("the distribution centre has an approach route");
    assert!(route.miles() > 3.0); // long synthetic approach (clamped to Josh's band)
    let mut truck = TruckState::default();
    truck.transmission.automatic = true;
    truck.start_engine();
    let trip = Trip::new(
        route,
        truck,
        weather("great_lakes", 1),
        TripOptions {
            seed: Some(2),
            world: Some(w),
            ..Default::default()
        },
    );

    let reasons: Vec<(String, f64)> = trip
        .zones
        .iter()
        .map(|z| (z.reason.clone(), z.limit_mph))
        .collect();
    assert!(
        reasons.contains(&("facility approach".to_string(), 45.0)),
        "{reasons:?}"
    );
    assert!(
        reasons.contains(&("facility access road".to_string(), 25.0)),
        "{reasons:?}"
    );
    assert!(
        reasons.contains(&("facility gate".to_string(), 15.0)),
        "{reasons:?}"
    );
    let arterial = trip
        .zones
        .iter()
        .find(|z| z.reason == "facility approach")
        .expect("an arterial zone");
    let access = trip
        .zones
        .iter()
        .find(|z| z.reason == "facility access road")
        .expect("an access-road zone");
    assert_eq!(arterial.end_mi, access.start_mi); // steps down, never overlaps up
}

#[test]
fn test_a_relayed_pickup_turns_through_the_shippers_streets() {
    // A relayed load joins the corridor to the shipper's street chain as one
    // drive. Each street of the chain was called a highway change: seven
    // "Keep right for ... toward Indianapolis" lines into Indianapolis Dry
    // Warehouse, three of them left turns (owner drive, 2026-10-10).
    let world = world();
    let corridor = world
        .supported_route("anderson_in_us", "indianapolis_in_us", None)
        .unwrap()
        .expect("Anderson to Indianapolis is on the network");
    let approach = world
        .facility_approach_route("indianapolis_in_us", "Indianapolis Dry Warehouse")
        .unwrap();
    let route = corridor.then(&approach);
    let join = corridor.legs.len();
    let trip = Trip::new(
        route,
        TruckState::default(),
        WeatherSystem::new("great_lakes", Some(1), None, None, true),
        TripOptions {
            seed: Some(2),
            world: Some(world),
            ..Default::default()
        },
    );
    let on_streets: Vec<_> = trip
        .navigation_cues
        .iter()
        .filter(|cue| cue.at_mi >= trip.leg_starts[join] - 0.01)
        .collect();
    assert!(
        !on_streets.iter().any(|cue| cue.kind == "maneuver"),
        "{:?}",
        on_streets.iter().map(|c| &c.near_text).collect::<Vec<_>>()
    );
    let turns: Vec<(&str, &str)> = on_streets
        .iter()
        .filter(|cue| cue.kind == "local_turn")
        .map(|cue| (cue.near_text.as_str(), cue.direction.as_str()))
        .collect();
    // Re-baked 2026-12-10 by time at the wheel with one-way streets: from
    // the city centre round Monument Circle, east on Market Street and a mile
    // south on Pennsylvania Street (it threaded seven blocks by South
    // Meridian and Mechanic Street before, then West Street).
    assert_eq!(
        turns.first().map(|t| t.0),
        Some("Continue onto Monument Circle."),
        "{turns:?}"
    );
    assert!(
        turns.contains(&(
            "Turn right onto South Pennsylvania Street, then 1 mile on it.",
            "right"
        )),
        "{turns:?}"
    );
    assert_eq!(turns.len(), approach.legs.len(), "{turns:?}");

    // Reaching the city is not a passage through it toward itself.
    let mut trip = trip;
    trip.position_mi = trip.leg_starts[join] + 0.01;
    trip.events.clear();
    trip.check_cities();
    assert!(
        messages_of(&trip.events, TripEventKind::CityReached).is_empty(),
        "{:?}",
        trip.events
    );
}

#[test]
fn test_a_relayed_pickup_posts_street_zones_only_on_the_shippers_streets() {
    // Player report (2026-11-26): Point Comfort -> Victoria Dry Warehouse
    // relayed pickup on US-87. The corridor stays on its highway limit up to
    // the join, and the appended shipper street chain carries its own street
    // and yard zones from the join onward so cruise hands off to the speed
    // keeper and slows for corners.
    let world = world();
    let corridor = world
        .supported_route("point_comfort_tx_us", "victoria_tx_us", None)
        .unwrap()
        .expect("Point Comfort to Victoria is on the network");
    let approach = world
        .facility_approach_route("victoria_tx_us", "Victoria Dry Warehouse")
        .unwrap();
    let route = corridor.then(&approach);
    let join = corridor.legs.len();
    let mut trip = Trip::new(
        route,
        TruckState::default(),
        WeatherSystem::new("gulf_coast", Some(1), None, None, true),
        TripOptions {
            seed: Some(2),
            world: Some(world),
            local_state: "TX".to_string(),
            ..Default::default()
        },
    );
    let join_mi = trip.leg_starts[join];
    assert_eq!(trip.facility_approach_start_leg(), Some(join));
    assert_eq!(trip.facility_approach_start_mi(), Some(join_mi));
    assert!(!trip.on_facility_approach(join_mi - 0.5));
    assert!(trip.on_facility_approach(join_mi));

    // Still on US-87: highway limit, no street or destination-approach zone.
    let (hwy_limit, hwy_reason) = trip.speed_limit_at(join_mi - 1.0);
    assert!(
        hwy_limit >= 50.0,
        "expected highway limit before join, got {hwy_limit} ({hwy_reason:?})"
    );
    assert!(
        hwy_reason.is_none(),
        "unexpected zone before join: {hwy_reason:?}"
    );

    // On the shipper's streets: street zones start at the join and end at the yard.
    let (street_limit, street_reason) = trip.speed_limit_at(join_mi + 0.05);
    assert_eq!(street_reason.as_deref(), Some("facility access road"));
    assert!(
        street_limit <= 45.0,
        "expected city street limit on approach, got {street_limit}"
    );
    assert!(
        trip.zones
            .iter()
            .all(|z| z.reason != "destination approach"),
        "street-detail relayed pickup must not fall back to destination approach: {:?}",
        trip.zones
    );
}
