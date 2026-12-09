//! Seasons on legs and stops, as the loader reads them and the route
//! search and the stop list use them (`ff_core::data::road_season`).

use serde_json::{json, Value};

use ff_core::data::road_season::{month_day_ordinal, SeasonState};
use ff_core::data::world::World;
use ff_core::sim::trip::Trip;

fn noon(month: u32, day: u32) -> f64 {
    let ordinal = month_day_ordinal((month, day)).expect("test date");
    (ordinal - 80.0).rem_euclid(365.0) * 24.0 + 12.0
}

fn summer_only() -> Value {
    json!({
        "edges": [{"on": "05-22", "to": "open"}, {"on": "09-15", "to": "closed"}],
        "source": "fixture",
        "kind": "derived",
        "years": "2023-2026"
    })
}

fn city(lat: f64, lon: f64) -> Value {
    json!({
        "state": "Yukon", "region": "pacific_northwest", "lat": lat, "lon": lon,
        "locations": [{"name": "Yard", "type": "terminal", "cargo": ["general"]}],
    })
}

/// A to B direct over a summer road (80 mi), or the long way by C (200).
fn fixture(season: Value, stop_season: Value) -> Value {
    json!({
        "cities": {"A": city(64.0, -139.0), "B": city(64.1, -141.0), "C": city(63.0, -140.0)},
        "legs": [
            {"from": "A", "to": "B", "miles": 80, "highway": "Top of the World Highway",
             "terrain": "mountain", "season": season,
             "stops": [{"name": "Summer Camp", "type": "public_rest_area", "at_mi": 40,
                        "source": "fixture", "actions": ["park"], "season": stop_season}]},
            {"from": "A", "to": "C", "miles": 100, "highway": "Hwy 1", "terrain": "flat"},
            {"from": "C", "to": "B", "miles": 100, "highway": "Hwy 2", "terrain": "flat"}
        ]
    })
}

fn world() -> World {
    World::from_value(fixture(json!({"road": summer_only()}), summer_only()))
        .expect("the fixture loads")
}

#[test]
fn a_leg_and_a_stop_carry_their_seasons() {
    let world = world();
    let leg = world.legs.iter().find(|l| l.miles == 80.0).expect("leg");
    let road = leg.season.road.as_ref().expect("road season");
    assert_eq!(road.phase_on(noon(7, 1)), SeasonState::Open);
    assert_eq!(road.phase_on(noon(1, 1)), SeasonState::Closed);
    let stop = leg.stops.first().expect("stop");
    assert!(stop
        .season
        .as_ref()
        .is_some_and(|s| !s.passable_on(noon(1, 1))));
}

#[test]
fn a_season_off_the_table_does_not_load() {
    let bad = json!({"road": {
        "edges": [{"on": "05-22", "to": "open"}, {"on": "09-15", "to": "ferry"}],
        "source": "fixture", "kind": "assumed"
    }});
    let err = World::from_value(fixture(bad, Value::Null)).expect_err("refused");
    assert!(err.to_string().contains("season"), "{err}");
    let no_years = json!({"road": {
        "edges": [{"on": "05-22", "to": "open"}, {"on": "09-15", "to": "closed"}],
        "source": "fixture", "kind": "derived"
    }});
    assert!(World::from_value(fixture(no_years, Value::Null)).is_err());
}

#[test]
fn a_closed_road_is_walled_out_of_the_route_search() {
    let world = world();
    let summer = world.season_walls(noon(7, 1), noon(7, 5));
    assert!(summer.is_empty());
    let winter = world.season_walls(noon(1, 1), noon(1, 5));
    assert_eq!(winter.len(), 1);
    let around = world
        .route_around_with("A", "B", &winter, None, false)
        .expect("the long way");
    assert_eq!(around.cities, ["A", "C", "B"]);
    let direct = world
        .route_around_with("A", "B", &summer, None, false)
        .expect("the direct road");
    assert_eq!(direct.cities, ["A", "B"]);
    // A span that runs into the closing is walled too.
    assert_eq!(world.season_walls(noon(9, 10), noon(9, 20)).len(), 1);
    assert!(!World::route_passable_through(
        &direct,
        noon(9, 10),
        noon(9, 20)
    ));
    assert!(World::route_passable_through(
        &direct,
        noon(7, 1),
        noon(7, 20)
    ));
}

#[test]
fn a_closed_stop_is_left_out_of_the_drive() {
    let world = world();
    let route = world.route_from_cities(&["A", "B"]).expect("route");
    let names = |hours| -> Vec<String> {
        Trip::route_stops_on(&route, false, Some(hours))
            .into_iter()
            .map(|s| s.name)
            .collect()
    };
    assert_eq!(names(noon(7, 1)), ["Summer Camp"]);
    assert!(names(noon(1, 1)).is_empty());
    assert_eq!(Trip::route_stops(&route, false).len(), 1);
}

/// D hangs off A by a summer road alone; E has the summer road and an
/// all-year one. The terminal's "Wait for the road out to open" row reads
/// `road_out_opens`, so it shows in D in winter and never in E.
#[test]
fn the_road_out_wait_shows_only_where_every_road_out_is_closed() {
    let mut value = fixture(json!({"road": summer_only()}), Value::Null);
    value["cities"]["D"] = city(64.5, -138.0);
    value["cities"]["E"] = city(63.5, -138.0);
    let legs = value["legs"].as_array_mut().expect("legs");
    legs.push(
        json!({"from": "A", "to": "D", "miles": 60, "highway": "Summer Rd",
                     "terrain": "flat", "season": {"road": summer_only()}}),
    );
    legs.push(
        json!({"from": "A", "to": "E", "miles": 60, "highway": "Summer Rd 2",
                     "terrain": "flat", "season": {"road": summer_only()}}),
    );
    legs.push(
        json!({"from": "C", "to": "E", "miles": 60, "highway": "Hwy 3",
                     "terrain": "flat"}),
    );
    let world = World::from_value(value).expect("the fixture loads");

    let opens = world
        .road_out_opens("D", noon(1, 10))
        .expect("D is shut in");
    // The first midnight the summer road is open: May 22, in the game year
    // after the January wait began (the calendar runs from the equinox).
    assert_eq!(opens, noon(5, 22) - 12.0 + 365.0 * 24.0);
    assert!(world.road_out_opens("D", noon(7, 1)).is_none());
    // Every winter day of the year in E keeps a road out.
    for day in 0..365 {
        let hours = f64::from(day) * 24.0 + 12.0;
        assert!(world.road_out_opens("E", hours).is_none(), "day {day}");
        assert!(world.road_out_opens("A", hours).is_none(), "day {day}");
    }
}
