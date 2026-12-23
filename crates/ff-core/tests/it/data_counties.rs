//! The county runs along each leg, which Alt+5 reads.

use crate::data_support::world;
use ff_core::data::counties::county_at;

/// The legs with an archived route, in either direction: the county layer
/// is derived from that route, so a leg without one has nothing to place a
/// county line on. Canadian miles read Statistics Canada's census
/// divisions, kept even where the division is not spoken.
fn archived_routes() -> std::collections::HashSet<String> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/world_data");
    let mut legs = std::collections::HashSet::new();
    let shards = ["us", "ca"]
        .iter()
        .flat_map(|country| std::fs::read_dir(root.join(country).join("geometry")))
        .flatten();
    for entry in shards {
        let text = std::fs::read_to_string(entry.expect("an archive file").path())
            .expect("an archive shard");
        for line in text.lines().filter(|l| !l.starts_with("{\"meta\"")) {
            let Ok(row) = serde_json::from_str::<serde_json::Value>(line) else {
                continue;
            };
            if let Some(leg) = row.get("leg").and_then(|v| v.as_str()) {
                legs.insert(leg.to_string());
            }
        }
    }
    legs
}

#[test]
fn every_leg_names_a_county_from_its_start() {
    let world = world();
    let routes = archived_routes();
    let mut bare = Vec::new();
    for leg in &world.legs {
        let archived = routes.contains(&format!("{}:{}", leg.a, leg.b))
            || routes.contains(&format!("{}:{}", leg.b, leg.a));
        if !archived {
            continue;
        }
        let runs = leg.counties();
        if runs.first().is_none_or(|run| run.at_mi != 0.0) {
            bare.push(format!("{} to {}", leg.a, leg.b));
        }
    }
    assert!(bare.is_empty(), "legs without a county at mile 0: {bare:?}");
}

#[test]
fn aurora_to_milwaukee_crosses_lake_county_before_the_state_line() {
    // I-294 and I-94 north of Chicago: Cook, then Lake, then Kenosha just
    // past the Wisconsin line.
    let world = world();
    let leg = world
        .legs
        .iter()
        .find(|leg| leg.a == "aurora_il_us" && leg.b == "milwaukee_wi_us")
        .expect("the Aurora to Milwaukee leg");
    assert_eq!(county_at(leg.counties(), 30.0), "Cook County");
    assert_eq!(county_at(leg.counties(), 60.0), "Lake County");
    let line = leg.state_crossings()[0].at_mi;
    assert_eq!(county_at(leg.counties(), line - 0.5), "Lake County");
    assert_eq!(county_at(leg.counties(), line + 0.5), "Kenosha County");
}

#[test]
fn whatcom_county_stops_at_the_border_in_both_directions() {
    use ff_core::sim::trip_models::leg_county_at;

    let world = world();
    let wa = "bellingham_wa_us";
    let bc = "abbotsford_bc_ca";
    for (a, b) in [(wa, bc), (bc, wa)] {
        let leg = world.legs.iter().find(|l| l.a == a && l.b == b).unwrap();
        let line = leg.state_crossings()[0].at_mi;
        let (before, after) = if a == wa {
            ("Whatcom County", "")
        } else {
            ("", "Whatcom County")
        };
        assert_eq!(leg_county_at(leg, 0.0), before);
        assert_eq!(leg_county_at(leg, line - 0.01), before);
        assert_eq!(leg_county_at(leg, line), after);
        assert_eq!(leg_county_at(leg, leg.miles), after);
    }
}

#[test]
fn the_canadian_side_of_bellingham_to_abbotsford_names_its_regional_district() {
    use ff_core::data::counties::LocalArea;
    use ff_core::sim::trip_models::leg_local_area_at;

    let world = world();
    let wa = "bellingham_wa_us";
    let bc = "abbotsford_bc_ca";
    let fraser = LocalArea::Named("the Fraser Valley Regional District");
    let whatcom = LocalArea::Named("Whatcom County");
    for (a, b) in [(wa, bc), (bc, wa)] {
        let leg = world.legs.iter().find(|l| l.a == a && l.b == b).unwrap();
        let line = leg.state_crossings()[0].at_mi;
        let (before, after) = if a == wa {
            (whatcom, fraser)
        } else {
            (fraser, whatcom)
        };
        assert_eq!(leg_local_area_at(leg, 0.0), before, "{a} to {b}");
        assert_eq!(leg_local_area_at(leg, line - 0.2), before, "{a} to {b}");
        assert_eq!(leg_local_area_at(leg, line + 0.2), after, "{a} to {b}");
        assert_eq!(leg_local_area_at(leg, leg.miles), after, "{a} to {b}");
    }
}

/// What a city's streets answer: the area most of its legs leave through,
/// so a city on a line never names its neighbour.
#[test]
fn canadian_cities_name_their_own_area_on_city_streets() {
    use ff_core::data::counties::{city_local_area, province_of};
    use ff_core::sim::trip_models::leg_local_area_at;

    let world = world();
    let city_area = |key: &str| {
        let province = province_of(&world.cities[key].state);
        let answers = world.neighbors(key).iter().filter_map(|leg| {
            let offset = if leg.a == key {
                0.0
            } else if leg.b == key {
                leg.miles
            } else {
                return None;
            };
            Some(leg_local_area_at(leg, offset))
        });
        city_local_area(answers, province).line()
    };
    for (city, line) in [
        (
            "kamloops_bc_ca",
            "In the Thompson-Nicola Regional District.",
        ),
        ("calgary_ab_ca", "In the City of Calgary."),
        ("toronto_on_ca", "In the City of Toronto."),
        (
            "drummondville_qc_ca",
            "In the Drummond Regional County Municipality.",
        ),
        ("halifax_ns_ca", "In Halifax County."),
        ("whitehorse_yt_ca", "Yukon has no counties."),
        ("saskatoon_sk_ca", "In the City of Saskatoon."),
        ("kingston_on_ca", "In the City of Kingston."),
    ] {
        assert_eq!(city_area(city), line, "{city}");
    }
}

/// The shipped map: no run refused by the load screen, every Canadian run
/// names its province, and no US run sits on a leg that stays in Canada.
#[test]
fn the_load_screen_refuses_no_shipped_run() {
    let world = world();
    let mut refused = Vec::new();
    for leg in &world.legs {
        for run in leg.counties() {
            if let Some(why) = run.rejected {
                refused.push(format!("{} to {} at {}: {why}", leg.a, leg.b, run.at_mi));
            }
        }
    }
    assert!(refused.is_empty(), "{refused:?}");
}
