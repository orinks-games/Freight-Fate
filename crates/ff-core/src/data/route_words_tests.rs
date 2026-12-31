use super::*;

#[test]
fn each_code_is_said_as_the_local_sign_says_it() {
    let table = [
        // A US state code, in its own state.
        ("OR", "OR 99", Some("Oregon 99")),
        ("OR", "OR-99E", Some("Oregon 99E")),
        ("ME", "ME 9", Some("Maine 9")),
        ("NY", "NY 17", Some("New York 17")),
        // In a bordering state or province.
        ("WA", "OR 14", Some("Oregon 14")),
        ("ON", "NY 12", Some("New York 12")),
        // Not next door: left as read.
        ("TX", "OR 99", None),
        ("FL", "ME 9", None),
        // State Route, State Road, State Highway.
        ("OH", "SR 17", Some("State Route 17")),
        ("CA", "SR-17", Some("State Route 17")),
        ("FL", "SR 17", Some("State Road 17")),
        ("IN", "SR 37", Some("State Road 37")),
        ("TX", "SH 6", Some("State Highway 6")),
        // County Route in New York and New Jersey, County Road elsewhere.
        ("NJ", "CR 12", Some("County Route 12")),
        ("NY", "CR 12", Some("County Route 12")),
        ("WI", "CR 12", Some("County Road 12")),
        // Michigan's M and Kansas's K take their dash, only there.
        ("MI", "M 85", Some("M-85")),
        ("KS", "K 10", Some("K-10")),
        ("OH", "M 85", None),
        // Kept codes stay byte for byte.
        ("OR", "US 20", None),
        ("OR", "I 5", None),
        ("TX", "FM 1960", None),
        ("TX", "RM 620", None),
        ("QC", "A 20", None),
        ("PR", "PR 52", None),
        // Provinces: their own word, with provincial_route's number rules.
        ("NB", "NB 144", Some("Route 144")),
        ("NS", "NS 102", Some("Highway 102")),
        ("NS", "NS 2", Some("Trunk 2")),
        ("NS", "NS 333", Some("Route 333")),
        ("MB", "PTH 16", Some("Highway 16")),
        ("MB", "PR 200", Some("Provincial Road 200")),
        ("ON", "RR 55", Some("Regional Road 55")),
        ("ON", "Hwy 401", Some("Highway 401")),
        ("QC", "Hwy 117", Some("Route 117")),
        ("YT", "YK 2", Some("Highway 2")),
        // Trans-Canada, Yellowhead and Crowsnest take the province's word.
        ("NB", "TCH 1", Some("Route 1")),
        ("BC", "TCH 1", Some("Highway 1")),
        ("AB", "YH 16", Some("Highway 16")),
        ("BC", "CN 3", Some("Highway 3")),
        // A direction after the number stays.
        ("NB", "NB 144 North", Some("Route 144 North")),
        // Not a ref at all.
        ("OR", "Main Street", None),
        ("ON", "37", None),
    ];
    for (state, chunk, spoken) in table {
        assert_eq!(
            spoken_route(state, chunk).as_deref(),
            spoken,
            "{state}: {chunk}"
        );
    }
}

#[test]
fn each_banner_word_is_spelled_out() {
    let table = [
        ("I 40 Bus", "I 40 Business"),
        ("US 20 Alt", "US 20 Alternate"),
        ("US 2 Byp", "US 2 Bypass"),
        ("US 30 Trk", "US 30 Truck"),
        ("I 70 Conn", "I 70 Connector"),
    ];
    for (chunk, spoken) in table {
        assert_eq!(
            spoken_route("MO", chunk).as_deref(),
            Some(spoken),
            "{chunk}"
        );
    }
    assert_eq!(
        spoken_route("OR", "OR 99 Bus").as_deref(),
        Some("Oregon 99 Business")
    );
    // Any other word after the number stays as read.
    assert_eq!(spoken_route("MO", "US 50 Spur"), None);
}

#[test]
fn a_ref_the_street_name_says_is_said_once() {
    let table = [
        ("OH", "State Route 17", "SR 17", Some("")),
        ("OR", "Highway 99", "OR 99", Some("")),
        ("OR", "Main Street", "OR 99", Some("Oregon 99")),
        ("YT", "Klondike Highway", "YK 2", Some("Highway 2")),
        (
            "OR",
            "Main Street",
            "US 20; OR 99",
            Some("US 20; Oregon 99"),
        ),
        ("OR", "Main Street", "US 20;OR 99", Some("US 20;Oregon 99")),
        ("OR", "Main Street", "US 20", None),
    ];
    for (state, name, refs, spoken) in table {
        assert_eq!(
            spoken_refs_in_parentheses(state, name, refs).as_deref(),
            spoken,
            "{state}: {name} ({refs})"
        );
    }
}

#[test]
fn exits_and_leg_names() {
    assert_eq!(
        spoken_via("Oregon", "OR 99;US 20 Bus"),
        "Oregon 99;US 20 Business"
    );
    assert_eq!(spoken_via("OR", "Salem"), "Salem");
    assert_eq!(spoken_via("", "OR 99"), "OR 99");
    // A Canadian Hwy takes the province's word only inside one province.
    assert_eq!(spoken_leg_highway("ON", true, "Hwy 401"), "Highway 401");
    assert_eq!(spoken_leg_highway("QC", true, "Hwy 117"), "Route 117");
    assert_eq!(spoken_leg_highway("QC", false, "Hwy 117"), "Highway 117");
    assert_eq!(
        spoken_leg_highway("OR", true, "I-5 / OR-58"),
        "I-5 / Oregon 58"
    );
    assert_eq!(
        spoken_road("eugene_or_us", "salem_or_us", "Main Street (OR 99)"),
        "Main Street (Oregon 99)"
    );
    assert_eq!(
        spoken_road("eugene_or_us", "salem_or_us", "Seward Highway"),
        "Seward Highway"
    );
}

#[test]
fn the_state_table_matches_the_world_geography() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/world_data/geo.json"
    );
    let geo: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("geo.json")).expect("json");
    let states = geo["countries"]["US"]["states"]
        .as_object()
        .expect("US states");
    assert_eq!(states.len(), US_STATES.len());
    for (code, name) in US_STATES {
        assert_eq!(states[*code].as_str(), Some(*name), "{code}");
    }
}

#[test]
fn departure_guidance_uses_the_local_end_of_an_itinerary() {
    use crate::data::world_models::Leg;
    let road = "Hwy 11 / SR 9 / SR 546 / SR 539";
    let leg = |a, b, name| Leg::new(a, b, 34.0, name, "hills", vec![]);
    let bc = "abbotsford_bc_ca";
    let wa = "bellingham_wa_us";
    let south = leg(bc, wa, road);
    assert_eq!(
        south.departure_landmark(),
        "the junction for Highway 11 south toward the U.S. border"
    );
    assert_eq!(south.highway, road);
    assert_eq!(
        leg(wa, bc, road).departure_target(),
        Some("Guide Meridian north toward Lynden")
    );
    assert_eq!(
        leg(
            "moncton_nb_ca",
            "summerside_pe_ca",
            "Route 1A / Route 1 / Route 16 / Route 15"
        )
        .departure_target(),
        Some("Route 15 east")
    );
    for name in ["I-90 / I-94", "Hwy 1 / Trans-Canada Highway", "Hwy 11"] {
        let original = leg(bc, wa, name);
        assert_eq!(
            original.departure_landmark(),
            format!("the {} on-ramp", original.spoken_highway())
        );
    }
}

#[test]
fn numbered_street_changes_the_voice_only() {
    use crate::data::world_models::Leg;
    let leg = Leg::local(
        "medford_or_us",
        0.5,
        "E 4th St",
        "Turn left onto E 4th St.",
        15.0,
    );
    assert_eq!(leg.spoken_highway(), "East Fourth Street");
    assert_eq!(leg.spoken_local_cue(), "Turn left onto East Fourth Street.");
    assert_eq!(leg.highway, "E 4th St");
    assert_eq!(leg.local_cue, "Turn left onto E 4th St.");
    assert_eq!(
        numbered_street("W 3rd St").as_deref(),
        Some("West Third Street")
    );
    for label in [
        "E Street",
        "St George",
        "E 4th St (OR 99)",
        "US-4",
        "E 4 St",
        "W 1st St NE",
    ] {
        assert_eq!(numbered_street(label), None);
    }
}
