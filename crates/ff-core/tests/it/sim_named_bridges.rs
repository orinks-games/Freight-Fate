//! Named bridges on a trip: where they sit, which names are spoken, the
//! joints and water at the bridge's real length.

use ff_core::data::world::get_world;
use ff_core::sim::bridges::BridgeCrossing;
use ff_core::sim::road_texture::joints::SpanOrigin;
use ff_core::sim::trip::{Trip, TripOptions};
use ff_core::sim::trip_models::TripEventKind;
use ff_core::sim::vehicle::TruckState;
use ff_core::sim::weather::{WeatherKind, WeatherSystem};

fn trip(origin: &str, destination: &str) -> Trip {
    let world = get_world();
    let route = world
        .supported_route(origin, destination, None)
        .expect("the world routes")
        .expect("the corridor is supported");
    let mut weather = WeatherSystem::new("great_lakes", Some(1), None, None, true);
    weather.current = WeatherKind::Clear;
    Trip::new(
        route,
        TruckState::default(),
        weather,
        TripOptions {
            seed: Some(1),
            world: Some(world),
            ..Default::default()
        },
    )
}

/// Drive the bridge state over `from..to` in tenth-mile steps and return
/// every bridge line said.
fn lines_between(trip: &mut Trip, from: f64, to: f64) -> Vec<String> {
    let mut said = Vec::new();
    let mut at = from;
    while at < to {
        trip.position_mi = at;
        trip.check_bridges();
        for event in std::mem::take(&mut trip.events) {
            if event.kind == TripEventKind::Landmark
                && event.data.category.as_deref() == Some("bridge")
            {
                said.push(event.text().to_string());
            }
        }
        at += 0.1;
    }
    said
}

#[test]
fn the_confederation_bridge_is_named_once_driving_onto_the_island() {
    let mut east = trip("Moncton", "Charlottetown");
    let bridge = east
        .bridges
        .iter()
        .find(|b| b.name == "Confederation Bridge")
        .expect("the bridge is on the route")
        .clone();
    assert!(bridge.water);
    assert!((bridge.length_mi() - 8.0).abs() < 0.2, "{bridge:?}");
    let said = lines_between(&mut east, bridge.from_mi - 1.0, bridge.to_mi + 1.0);
    assert_eq!(said, vec!["Crossing the Confederation Bridge.".to_string()]);
    assert!(matches!(
        east.bridge_state(),
        BridgeCrossing::RoadAfter { .. }
    ));

    let spans = east.bridge_joint_spans();
    assert!(
        spans.iter().any(|s| s.origin == SpanOrigin::NamedBridge
            && (s.from_mi - bridge.from_mi).abs() < 1e-6
            && (s.to_mi - bridge.to_mi).abs() < 1e-6),
        "{spans:?}"
    );
}

#[test]
fn a_toll_that_names_the_bridge_leaves_the_bridge_line_out() {
    // Leaving the island the Borden-Carleton plaza says the bridge's name.
    let west = trip("Charlottetown", "Moncton");
    let bridge = west
        .bridges
        .iter()
        .find(|b| b.name == "Confederation Bridge")
        .expect("the bridge is on the route");
    assert!(bridge.line.is_none(), "{bridge:?}");
}

#[test]
fn the_river_line_gives_way_to_the_bridge_over_it() {
    let east = trip("Port Huron", "Sarnia");
    let bridge = east
        .bridges
        .iter()
        .find(|b| b.name == "Blue Water Bridge")
        .expect("the bridge is on the route")
        .clone();
    assert!(
        !east
            .landmarks
            .iter()
            .any(|c| c.category == "river" && bridge.from_mi <= c.at_mi && c.at_mi < bridge.to_mi),
        "{:?}",
        east.landmarks
    );
    // The layer measured only the US end (0.1 of 1.1 miles), so the joints
    // sit at the bridge's own ends.
    let spans = east.bridge_joint_spans();
    let inside: Vec<_> = spans
        .iter()
        .filter(|s| s.from_mi < bridge.to_mi && bridge.from_mi < s.to_mi)
        .collect();
    assert_eq!(inside.len(), 1, "{inside:?}");
    assert_eq!(inside[0].origin, SpanOrigin::NamedBridge);
    // The water still plays under it.
    assert!(east
        .river_crossing_miles()
        .iter()
        .any(|&at| bridge.from_mi - 0.5 <= at && at <= bridge.to_mi + 0.5));
}

#[test]
fn every_border_bridge_is_named_in_both_directions() {
    // Brief 2 of the 2.0 finish (2026-12-11): each border bridge says its
    // name, by its own line or by the toll line that names it, both ways.
    let crossings = [
        ("fort_erie_on_ca", "buffalo_ny_us", "Peace Bridge"),
        (
            "cornwall_on_ca",
            "massena_ny_us",
            "Seaway International Bridge",
        ),
        (
            "prescott_on_ca",
            "ogdensburg_ny_us",
            "Ogdensburg-Prescott International Bridge",
        ),
        (
            "fort_frances_on_ca",
            "international_falls_mn_us",
            "Fort Frances-International Falls International Bridge",
        ),
        ("sarnia_on_ca", "port_huron_mi_us", "Blue Water Bridge"),
        (
            "sault_ste_marie_on_ca",
            "sault_ste_marie_mi_us",
            "Sault Ste. Marie International Bridge",
        ),
    ];
    let mut silent = Vec::new();
    for (a, b, name) in crossings {
        for (origin, destination) in [(a, b), (b, a)] {
            let mut t = trip(origin, destination);
            let Some(bridge) = t.bridges.iter().find(|x| x.name == name).cloned() else {
                silent.push(format!("{origin} to {destination}: no {name} on the route"));
                continue;
            };
            let said = lines_between(&mut t, bridge.from_mi - 0.5, bridge.to_mi + 0.5);
            let toll_names_it = t.route.legs.iter().enumerate().any(|(i, leg)| {
                let forward = t.route.cities[i] == leg.a;
                leg.toll_events().iter().any(|toll| {
                    toll.applies_to_direction(forward)
                        && toll.name.to_lowercase().contains(&name.to_lowercase())
                })
            });
            if said.is_empty() && !toll_names_it {
                silent.push(format!("{origin} to {destination}: {name} {bridge:?}"));
            }
        }
    }
    assert!(silent.is_empty(), "{silent:#?}");
}
