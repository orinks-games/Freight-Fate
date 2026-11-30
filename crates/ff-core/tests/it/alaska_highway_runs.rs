//! Loads out of Alaska (2026-11-30): the seafood and heavy-haul sites at
//! Anchorage and Fairbanks ship south by road, and Chatanika Freight Lines,
//! the Alaska regional, runs the highway out of Alaska and brings its
//! drivers home (`Carrier::lane_cap_mi`). Knik Arm Cartage does not change.

use ff_core::data::world::World;
use ff_core::models::carriers::{carrier, LaneEnd};
use ff_core::models::jobs::{Job, JobBoard, OfferOptions};

use crate::data_support::world;

const HELD: &[&str] = &[
    "refrigerated",
    "heavy_haul",
    "high_value",
    "hazmat",
    "doubles_triples",
    "tanker",
];

fn board(world: &World, city: &str, seed: i64, level: i64, carrier_key: &str) -> Vec<Job> {
    JobBoard::seeded(world, seed).offers(
        city,
        HELD,
        OfferOptions {
            count: 8,
            level,
            carrier_key: Some(carrier_key),
            ..Default::default()
        },
    )
}

fn in_alaska(world: &World, key: &str) -> bool {
    let city = &world.cities[key];
    city.country == "US" && city.state_code == "AK"
}

const AK: LaneEnd<'static> = LaneEnd {
    country: "US",
    state_code: "AK",
};
const WA: LaneEnd<'static> = LaneEnd {
    country: "US",
    state_code: "WA",
};
const YT: LaneEnd<'static> = LaneEnd {
    country: "CA",
    state_code: "YT",
};
const BC: LaneEnd<'static> = LaneEnd {
    country: "CA",
    state_code: "BC",
};

#[test]
fn the_highway_rule_table() {
    // (carrier, origin, destination, level, miles, dispatched)
    let rows: &[(&str, LaneEnd, LaneEnd, i64, f64, bool)] = &[
        // Inside Alaska the run band holds at every level.
        ("chatanika_freight", AK, AK, 1, 290.0, true),
        ("chatanika_freight", AK, AK, 20, 600.0, true),
        ("chatanika_freight", AK, AK, 20, 640.0, false),
        // A run out of Alaska takes the level's cap alone.
        ("chatanika_freight", AK, YT, 2, 590.0, false),
        ("chatanika_freight", AK, YT, 3, 590.0, true),
        ("chatanika_freight", AK, YT, 3, 706.0, false),
        ("chatanika_freight", AK, YT, 4, 706.0, true),
        ("chatanika_freight", AK, WA, 12, 2407.0, false),
        ("chatanika_freight", AK, WA, 16, 2441.0, true),
        // And so does the run home.
        ("chatanika_freight", YT, AK, 4, 706.0, true),
        ("chatanika_freight", WA, AK, 16, 2441.0, true),
        ("chatanika_freight", WA, AK, 12, 2441.0, false),
        // Away from Alaska it posts nothing that does not go home.
        ("chatanika_freight", YT, BC, 20, 300.0, false),
        ("chatanika_freight", WA, WA, 20, 30.0, false),
        ("chatanika_freight", YT, WA, 20, 1400.0, false),
        // Knik Arm Cartage keeps its band everywhere.
        ("knik_arm_cartage", AK, AK, 20, 150.0, true),
        ("knik_arm_cartage", AK, AK, 20, 151.0, false),
        ("knik_arm_cartage", AK, YT, 20, 140.0, true),
        ("knik_arm_cartage", AK, YT, 20, 706.0, false),
        // A national is untouched: the tighter of level and band.
        ("northstar", WA, WA, 1, 300.0, true),
        ("northstar", WA, AK, 20, 2441.0, true),
        ("northstar", YT, BC, 20, 300.0, true),
    ];
    for &(key, origin, destination, level, miles, dispatched) in rows {
        let c = carrier(key).expect("a catalog carrier");
        let cap = c.lane_cap_mi(JobBoard::distance_cap(level), origin, destination);
        let allowed = cap.is_some_and(|cap| miles <= cap);
        assert_eq!(
            allowed, dispatched,
            "{key} {}->{} level {level} {miles} mi (cap {cap:?})",
            origin.state_code, destination.state_code
        );
    }
}

#[test]
fn a_level_12_driver_sees_a_load_leave_alaska_and_knik_arm_never_does() {
    let world = world();
    for (key, cities) in [
        (
            "roadstead_owner_operator",
            &["anchorage_ak_us", "fairbanks_ak_us"][..],
        ),
        (
            "chatanika_freight",
            &["anchorage_ak_us", "fairbanks_ak_us"][..],
        ),
    ] {
        for city in cities {
            let out: Vec<Job> = (0..40)
                .flat_map(|seed| board(world, city, seed, 12, key))
                .filter(|job| !in_alaska(world, &job.destination))
                .collect();
            assert!(!out.is_empty(), "{key} at {city}: 40 boards, nothing out");
            for job in &out {
                assert!(
                    ["food", "refrigerated", "machinery", "steel", "construction"]
                        .contains(&job.cargo.key),
                    "{key} at {city}: {} to {} from {}",
                    job.cargo.key,
                    job.destination,
                    job.origin_location
                );
            }
        }
    }
    for level in [1, 8, 12, 20] {
        for seed in 0..40 {
            for job in board(world, "anchorage_ak_us", seed, level, "knik_arm_cartage") {
                assert!(
                    in_alaska(world, &job.destination),
                    "Knik Arm level {level}: {} to {}",
                    job.cargo.key,
                    job.destination
                );
            }
        }
    }
}

#[test]
fn a_chatanika_driver_away_from_alaska_is_offered_only_the_way_home() {
    let world = world();
    for (city, level) in [("whitehorse_yt_ca", 4), ("tacoma_wa_us", 16)] {
        for seed in 0..40 {
            let jobs = board(world, city, seed, level, "chatanika_freight");
            assert!(
                jobs.iter().any(|job| in_alaska(world, &job.destination)),
                "{city} level {level} seed {seed}: no load to Alaska"
            );
            for job in &jobs {
                assert!(
                    in_alaska(world, &job.destination),
                    "{city} level {level} seed {seed}: a load to {}",
                    job.destination
                );
            }
        }
    }
}

#[test]
fn a_chatanika_load_inside_alaska_still_stops_at_600_miles() {
    let world = world();
    for city in ["anchorage_ak_us", "fairbanks_ak_us", "kenai_ak_us"] {
        for seed in 0..40 {
            for job in board(world, city, seed, 20, "chatanika_freight") {
                if in_alaska(world, &job.destination) {
                    assert!(
                        job.distance_mi <= 600.0 + 1e-6,
                        "{city} seed {seed}: {} mi to {}",
                        job.distance_mi,
                        job.destination
                    );
                }
            }
        }
    }
}

#[test]
fn haines_gives_a_level_1_driver_a_board() {
    let world = world();
    for key in ["chatanika_freight", "roadstead_owner_operator"] {
        let posted = (0..20)
            .filter(|seed| {
                !JobBoard::seeded(world, *seed)
                    .offers(
                        "haines_ak_us",
                        &[] as &[&str],
                        OfferOptions {
                            count: 8,
                            level: 1,
                            carrier_key: Some(key),
                            ..Default::default()
                        },
                    )
                    .is_empty()
            })
            .count();
        assert_eq!(posted, 20, "{key}: Haines boards with a load at level 1");
    }
}

#[test]
fn the_chatanika_start_says_it_leaves_alaska_and_knik_arm_does_not() {
    let settings = ff_core::settings::Settings::default();
    let chatanika = carrier("chatanika_freight").expect("chatanika");
    let summary = ff_core::models::start_options::carrier_summary_in(chatanika, &settings);
    assert!(
        summary.ends_with("Longer runs leave Alaska by road as your level rises."),
        "{summary}"
    );
    let knik = carrier("knik_arm_cartage").expect("knik arm");
    let summary = ff_core::models::start_options::carrier_summary_in(knik, &settings);
    assert!(!summary.contains("Alaska by road"), "{summary}");
}
