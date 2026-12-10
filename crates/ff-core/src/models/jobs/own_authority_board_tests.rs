//! A driver on their own authority finds their own freight: their board
//! reads no carrier record, so the key they carry from their last carrier
//! changes nothing on it (director ruling, 2026-12-01).

use super::cross_border::{CarrierBase, LaneAuthority};
use super::*;
use crate::data::world::get_world;

const ALL: &[&str] = &[
    "refrigerated",
    "heavy_haul",
    "high_value",
    "hazmat",
    "doubles_triples",
    "tanker",
];

fn own_board(
    city: &str,
    seed: i64,
    level: i64,
    key: &str,
    base: CarrierBase,
    crosses: bool,
) -> Vec<Job> {
    JobBoard::seeded(get_world(), seed).offers(
        city,
        ALL,
        OfferOptions {
            count: 8,
            level,
            carrier_key: Some(key),
            direct_freight: true,
            lane_authority: Some(LaneAuthority::for_own_authority(base, crosses)),
            ..Default::default()
        },
    )
}

fn country(city: &str) -> String {
    get_world().city(city).expect("a map city").country.clone()
}

#[test]
fn an_independents_board_is_the_same_whichever_us_key_they_carry() {
    let keys = [
        "northstar",
        "des_plaines_cartage",
        "prairie_link",
        "chatanika_freight",
        "great_lakes_training",
        "roadstead_owner_operator",
    ];
    for (city, seed) in [
        ("chicago_il_us", 3),
        ("seattle_wa_us", 11),
        ("anchorage_ak_us", 5),
    ] {
        let first = own_board(city, seed, 25, keys[0], CarrierBase::Us, false);
        assert!(!first.is_empty(), "{city}: an empty board");
        for key in &keys[1..] {
            assert_eq!(
                own_board(city, seed, 25, key, CarrierBase::Us, false),
                first,
                "{city}: a {key} independent's board differs from a Northstar one"
            );
        }
    }
}

#[test]
fn an_independents_board_is_the_same_whichever_canadian_key_they_carry() {
    let keys = [
        "longspur_transport",
        "nicola_valley_freight",
        "sheep_river_transport",
        "great_shield_transport",
        "longspur_owner_operator",
    ];
    // Surrey's seed moved from 2 to 3 when the northern Ontario and
    // Manitoba cities joined the map (2026-12-09): the new cities change the
    // board's draw, and seed 2 now draws no lane this independent may haul.
    for (city, seed) in [("regina_sk_ca", 5), ("surrey_bc_ca", 3)] {
        let first = own_board(city, seed, 25, keys[0], CarrierBase::Ca, true);
        assert!(!first.is_empty(), "{city}: an empty board");
        for key in &keys[1..] {
            assert_eq!(
                own_board(city, seed, 25, key, CarrierBase::Ca, true),
                first,
                "{city}: a {key} independent's board differs from a Longspur one"
            );
        }
    }
}

#[test]
fn a_local_carriers_key_no_longer_caps_an_independent_at_its_run_band() {
    let longest = (0..40)
        .flat_map(|seed| {
            own_board(
                "chicago_il_us",
                seed,
                25,
                "des_plaines_cartage",
                CarrierBase::Us,
                false,
            )
        })
        .map(|job| job.distance_mi)
        .fold(0.0, f64::max);
    assert!(longest > 600.0, "longest {longest} miles out of Chicago");
}

#[test]
fn a_chatanika_key_outside_alaska_gets_a_board() {
    for city in ["seattle_wa_us", "chicago_il_us", "kansas_city_mo_us"] {
        for crosses in [false, true] {
            let empty = (0..40)
                .filter(|seed| {
                    own_board(
                        city,
                        *seed,
                        25,
                        "chatanika_freight",
                        CarrierBase::Us,
                        crosses,
                    )
                    .is_empty()
                })
                .count();
            assert_eq!(
                empty, 0,
                "{city}, crosses {crosses}: {empty} empty boards of 40"
            );
        }
    }
}

#[test]
fn without_canadian_authority_nothing_leaves_the_country() {
    for seed in 0..60 {
        for job in own_board(
            "seattle_wa_us",
            seed,
            25,
            "chatanika_freight",
            CarrierBase::Us,
            false,
        ) {
            assert_eq!(
                country(&job.destination),
                "US",
                "seed {seed}: {}",
                job.destination
            );
        }
    }
    let abroad = (0..60)
        .flat_map(|seed| {
            own_board(
                "bellingham_wa_us",
                seed,
                25,
                "chatanika_freight",
                CarrierBase::Us,
                true,
            )
        })
        .filter(|job| country(&job.destination) == "CA")
        .count();
    assert!(
        abroad > 0,
        "held authority out of Bellingham listed nothing in Canada"
    );
}

#[test]
fn a_company_board_still_follows_its_carrier() {
    // The same key without own authority keeps the carrier's run band.
    let longest = (0..40)
        .flat_map(|seed| {
            JobBoard::seeded(get_world(), seed).offers(
                "chicago_il_us",
                ALL,
                OfferOptions {
                    count: 8,
                    level: 25,
                    carrier_key: Some("des_plaines_cartage"),
                    lane_authority: Some(LaneAuthority::for_carrier("des_plaines_cartage")),
                    ..Default::default()
                },
            )
        })
        .map(|job| job.distance_mi)
        .fold(0.0, f64::max);
    assert!(
        longest <= 150.0,
        "a Des Plaines Cartage company board ran {longest} miles"
    );
}
