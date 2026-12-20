use super::*;

use crate::data::world::get_world;
use crate::models::carriers::{carrier, carrier_catalog};

fn place(key: &str) -> Option<(&'static str, &'static str)> {
    Some(match key {
        "a" | "b" | "c" => ("US", ["WA", "OR", "ID"]["abc".find(key)?]),
        "x" | "y" => ("US", "AK"),
        "lone" => ("US", "AK"),
        "v" => ("CA", "BC"),
        _ => return None,
    })
}

const EDGES: [(&str, &str); 4] = [("a", "b"), ("b", "c"), ("x", "y"), ("c", "v")];

fn derived(terminals: &[&str], country: &str) -> Vec<String> {
    let terminals: Vec<String> = terminals.iter().map(|t| t.to_string()).collect();
    let mut states: Vec<String> = derive_home_states(place, EDGES, &terminals, country)
        .states
        .into_iter()
        .collect();
    states.sort();
    states
}

#[test]
fn home_is_every_state_in_the_parts_holding_a_terminal() {
    // A leg into Canada does not join the parts: only legs with both ends
    // in the base country count.
    assert_eq!(derived(&["a"], "US"), ["ID", "OR", "WA"]);
    assert_eq!(derived(&["x"], "US"), ["AK"]);
    assert_eq!(derived(&["a", "y"], "US"), ["AK", "ID", "OR", "WA"]);
    // A terminal no road reaches is home for its own state only.
    assert_eq!(derived(&["lone"], "US"), ["AK"]);
    // A terminal outside the base country names its state and no part.
    assert_eq!(derived(&["v"], "US"), ["BC"]);
    // No terminals, no home.
    assert!(derived(&[], "US").is_empty());
}

#[test]
fn away_is_in_the_base_country_outside_home() {
    let home = derive_home_states(place, EDGES, &["a".to_string()], "US");
    assert!(home.away_at("US", "AK"));
    assert!(!home.away_at("US", "WA"));
    assert!(!home.away_at("CA", "BC"), "the other country is not away");
    assert!(home.holds("us", "wa"));
    assert!(!home.holds("US", "AK"));
    assert!(
        !HomeStates::default().away_at("US", "AK"),
        "no home, never away"
    );
}

fn sorted(states: &HashSet<String>) -> Vec<String> {
    let mut v: Vec<String> = states.iter().cloned().collect();
    v.sort();
    v
}

#[test]
fn todays_map_gives_the_lower_48_and_alaska() {
    let world = get_world();
    let northstar = carrier("northstar").expect("Northstar");
    let home = home_states(world, northstar);
    assert_eq!(home.country, "US");
    assert_eq!(home.states.len(), 49, "{:?}", sorted(&home.states));
    assert!(home.states.contains("DC"));
    assert!(!home.states.contains("AK"));
    let chatanika = carrier("chatanika_freight").expect("Chatanika");
    assert_eq!(sorted(&home_states(world, chatanika).states), ["AK"]);
    let canadian = carrier("longspur_transport").expect("Longspur");
    let home = home_states(world, canadian);
    assert_eq!(home.country, "CA");
    assert!(home.states.contains("ON") && home.states.contains("YT"));
}

#[test]
fn a_truck_is_away_only_off_its_carriers_road_part() {
    // A lower 48 carrier's truck in Alaska, an Alaska carrier's truck in the
    // lower 48, and a Canadian carrier's truck on the island of
    // Newfoundland, which no carrier's terminal shares a road with. A truck
    // in another country is never away by this rule. Home is kept by state,
    // so Vancouver Island, in British Columbia with the mainland terminals,
    // is not away: dispatch's reposition by ferry is the way off it.
    let world = get_world();
    for c in carrier_catalog().values() {
        let home = home_states(world, c);
        let alaskan = home.states.len() == 1 && home.states.contains("AK");
        for city in world.cities.values() {
            let away = truck_is_away(world, c, &city.key);
            let island = city.country == "CA"
                && !world.on_mainland(&city.key)
                && !home.states.contains(&city.state_code);
            let expected = city.country == c.home_country()
                && match city.country.as_str() {
                    "US" => (city.state_code == "AK") != alaskan,
                    _ => island,
                };
            assert_eq!(away, expected, "{} in {}", c.key, city.key);
        }
    }
}

#[test]
fn a_load_back_ends_in_a_home_state_from_away() {
    let world = get_world();
    let northstar = carrier("northstar").expect("Northstar");
    assert!(is_load_back(
        world,
        northstar,
        "anchorage_ak_us",
        "seattle_wa_us"
    ));
    assert!(is_load_back(
        world,
        northstar,
        "juneau_ak_us",
        "bellingham_wa_us"
    ));
    assert!(!is_load_back(
        world,
        northstar,
        "anchorage_ak_us",
        "fairbanks_ak_us"
    ));
    assert!(!is_load_back(
        world,
        northstar,
        "anchorage_ak_us",
        "whitehorse_yt_ca"
    ));
    // At home nothing is a load back.
    assert!(!is_load_back(
        world,
        northstar,
        "seattle_wa_us",
        "chicago_il_us"
    ));
    let chatanika = carrier("chatanika_freight").expect("Chatanika");
    assert!(is_load_back(
        world,
        chatanika,
        "seattle_wa_us",
        "anchorage_ak_us"
    ));
    assert!(!is_load_back(
        world,
        chatanika,
        "anchorage_ak_us",
        "fairbanks_ak_us"
    ));
}
