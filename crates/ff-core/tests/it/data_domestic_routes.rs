//! A route between two cities of one country stays in that country when a
//! road that does exists; only a trip that starts or ends abroad, or has no
//! domestic road at all, crosses the border.

use crate::data_support::world;
use ff_core::data::world_models::Route;

/// The countries a route passes through, in order, each run named once.
fn countries(route: &Route) -> Vec<String> {
    let world = world();
    let mut runs: Vec<String> = Vec::new();
    for key in &route.cities {
        let country = &world.cities[key.as_str()].country;
        if runs.last() != Some(country) {
            runs.push(country.clone());
        }
    }
    runs
}

fn route(a: &str, b: &str) -> Route {
    world()
        .supported_route(a, b, None)
        .unwrap()
        .unwrap_or_else(|| panic!("no supported route from {a} to {b}"))
}

#[test]
fn us_to_us_loads_stay_out_of_ontario_where_a_us_road_exists() {
    for (a, b) in [
        ("detroit_mi_us", "buffalo_ny_us"),
        ("chicago_il_us", "buffalo_ny_us"),
        ("detroit_mi_us", "syracuse_ny_us"),
        ("cleveland_oh_us", "burlington_vt_us"),
    ] {
        let found = route(a, b);
        assert_eq!(countries(&found), ["US"], "{a} to {b}: {:?}", found.cities);
    }
}

#[test]
fn a_border_city_pair_still_crosses_once() {
    let found = route("detroit_mi_us", "windsor_on_ca");
    assert_eq!(found.cities, ["detroit_mi_us", "windsor_on_ca"]);
}

#[test]
fn alaska_still_runs_through_canada_when_no_us_road_exists() {
    let found = route("bellingham_wa_us", "fairbanks_ak_us");
    assert_eq!(countries(&found), ["US", "CA", "US"], "{:?}", found.cities);
}

#[test]
fn the_alternatives_keep_the_rule() {
    let options = world()
        .supported_route_options("detroit_mi_us", "buffalo_ny_us", 3)
        .unwrap();
    assert!(!options.is_empty());
    for option in &options {
        assert_eq!(countries(option), ["US"], "{:?}", option.cities);
    }
}

#[test]
fn canada_to_canada_stays_in_canada() {
    for (a, b) in [
        ("windsor_on_ca", "niagara_falls_on_ca"),
        ("sarnia_on_ca", "montreal_qc_ca"),
        ("saint_jean_sur_richelieu_qc_ca", "sherbrooke_qc_ca"),
    ] {
        let found = route(a, b);
        assert_eq!(countries(&found), ["CA"], "{a} to {b}: {:?}", found.cities);
    }
}

#[test]
fn the_new_alaska_cities_stay_in_alaska_unless_only_the_yukon_connects_them() {
    for (a, b) in [
        ("north_pole_ak_us", "nikiski_ak_us"),
        ("fort_knox_ak_us", "port_mackenzie_ak_us"),
        ("tok_ak_us", "anchorage_ak_us"),
    ] {
        let found = route(a, b);
        assert_eq!(countries(&found), ["US"], "{a} to {b}: {:?}", found.cities);
    }
    // Skagway and Haines reach the rest of Alaska only through the Yukon.
    for (a, b) in [
        ("skagway_ak_us", "haines_ak_us"),
        ("haines_ak_us", "fairbanks_ak_us"),
    ] {
        let found = route(a, b);
        assert_eq!(
            countries(&found),
            ["US", "CA", "US"],
            "{a} to {b}: {:?}",
            found.cities
        );
    }
}

/// The leg ids of a route, the whole of what makes two routes the same road.
fn leg_ids(route: Option<&Route>) -> Option<Vec<usize>> {
    route.map(|r| r.legs.iter().map(|leg| leg.id).collect())
}

/// A board's one search out to every city keeps the route each single
/// search finds: the same road to a same-country town, the fallback across
/// the border where no domestic road exists, and none where nothing reaches.
#[test]
fn the_search_out_to_every_city_finds_each_single_search_route() {
    let world = world();
    for origin in ["anchorage_ak_us", "toronto_on_ca", "bellingham_wa_us"] {
        let all: std::collections::HashMap<String, Option<Route>> =
            world.supported_routes_from(origin).into_iter().collect();
        assert_eq!(all.len() + 1, world.cities.len(), "{origin}");
        // Every seventh town, and every town in Alaska and the Yukon, where
        // the domestic search falls back across the border.
        let sample = world
            .city_names()
            .into_iter()
            .enumerate()
            .filter(|(i, key)| i % 7 == 0 || key.ends_with("_ak_us") || key.ends_with("_yt_ca"))
            .map(|(_, key)| key)
            .filter(|key| key != origin);
        for end in sample {
            let single = world.shortest_route(origin, &end, None, true).unwrap();
            assert_eq!(
                leg_ids(all[&end].as_ref()),
                leg_ids(single.as_ref()),
                "{origin} to {end}"
            );
        }
    }
}
