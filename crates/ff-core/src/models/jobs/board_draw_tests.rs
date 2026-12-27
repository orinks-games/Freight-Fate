//! The board's draw steps past a spread town that takes none of a load's
//! freight, for every carrier and every cargo, and a board that draws
//! nothing looks past the spread once (2026-12-09). Before, a mill whose
//! freight few towns take seldom posted a load, and the Surrey docks could
//! post none.

use super::board::step_past;
use super::cross_border::{CarrierBase, LaneAuthority};
use super::*;
use crate::data::world::get_world;

const EVERY_CERTIFICATE: &[&str] = &[
    "manual_transmission",
    "refrigerated",
    "flatbed_securement",
    "heavy_haul",
    "high_value",
    "livestock_handling",
    "doubles_triples",
    "tank",
    "hazmat",
    "twic",
    "lcv",
];

fn own_board(city: &str, seed: i64, level: i64, held: &[&str], count: usize) -> Vec<Job> {
    let base = if get_world().city(city).expect("a map city").country == "CA" {
        CarrierBase::Ca
    } else {
        CarrierBase::Us
    };
    let key = match base {
        CarrierBase::Ca => "longspur_transport",
        CarrierBase::Us => "roadstead_owner_operator",
    };
    JobBoard::seeded(get_world(), seed).offers(
        city,
        held,
        OfferOptions {
            count,
            level,
            carrier_key: Some(key),
            direct_freight: true,
            lane_authority: Some(LaneAuthority::for_own_authority(base, true)),
            ..Default::default()
        },
    )
}

#[test]
fn a_spread_whose_first_three_towns_take_none_of_the_freight_yields_the_fourth() {
    let world = get_world();
    let board = JobBoard::seeded(world, 1);
    let lumber = cargo_type("lumber_paper").expect("a catalog cargo");
    let mut names: Vec<String> = world.city_names().into_iter().collect();
    names.sort_unstable();
    let mut cycle: Vec<Candidate> = names
        .iter()
        .filter(|city| !board.city_receives(city, lumber))
        .take(3)
        .map(|city| (city.clone(), 200.0, 1))
        .collect();
    let taker = names
        .iter()
        .find(|city| board.city_receives(city, lumber))
        .expect("some town takes lumber and paper");
    cycle.push((taker.clone(), 300.0, 1));
    let picked = step_past(&cycle, 0, |c| board.city_receives(&c.0, lumber));
    assert_eq!(picked.map(|c| c.0.as_str()), Some(taker.as_str()));
    // The step wraps round from a later slot too.
    let picked = step_past(&cycle, 2, |c| board.city_receives(&c.0, lumber));
    assert_eq!(picked.map(|c| c.0.as_str()), Some(taker.as_str()));
    // And a spread where no town takes it yields nothing.
    let picked = step_past(&cycle[..3], 1, |c| board.city_receives(&c.0, lumber));
    assert!(picked.is_none());
}

/// Lumber and paper loads from six mills, 40 boards of 8 at level 8 on
/// own authority with every certificate. Measured 2026-12-09, before and
/// after: Kap Paper 3 then 9, GreenFirst 2 then 6, Quesnel River Pulp 7
/// then 14, West Fraser Quesnel 9 then 19, Sierra Pacific Aberdeen 29
/// then 85, Roseburg Dillard 5 then 15. The floors sit well under the
/// after counts.
#[test]
fn the_mills_post_lumber_and_paper_loads() {
    let mills = [
        ("kapuskasing_on_ca", "Kap Paper", 5),
        ("kapuskasing_on_ca", "GreenFirst Kapuskasing", 2),
        ("quesnel_bc_ca", "Quesnel River Pulp", 10),
        ("quesnel_bc_ca", "West Fraser Quesnel", 12),
        ("aberdeen_wa_us", "Sierra Pacific Industries Aberdeen", 50),
        (
            "roseburg_or_us",
            "Roseburg Forest Products Dillard Sawmill",
            10,
        ),
    ];
    for (city, mill, floor) in mills {
        let loads = (0..40)
            .flat_map(|seed| own_board(city, seed, 8, EVERY_CERTIFICATE, 8))
            .filter(|job| job.origin_location.starts_with(mill) && job.cargo.key == "lumber_paper")
            .count();
        assert!(
            loads >= floor,
            "{mill}: {loads} lumber and paper loads in 40 boards"
        );
    }
}

/// A Canadian driver on their own authority with no certificate, at the
/// Surrey docks: seed 2 posted no loads, as did seed 22.
#[test]
fn the_surrey_docks_post_container_loads_on_every_seed() {
    let count = board_offer_count(25);
    for seed in [2, 22] {
        let jobs = own_board("surrey_bc_ca", seed, 25, &[], count);
        assert!(!jobs.is_empty(), "seed {seed}: an empty Surrey board");
        for job in &jobs {
            assert!(get_world().cities.contains_key(&job.destination));
        }
    }
}

/// High Level's only freight that needs no certificate is grain, and on
/// seeds 97 and 147 no spread town took grain. The second draw finds the
/// nearest town in reach that does.
#[test]
fn a_board_that_draws_nothing_looks_past_its_spread() {
    let world = get_world();
    let board = JobBoard::seeded(world, 1);
    for seed in [97, 147] {
        let jobs = own_board("high_level_ab_ca", seed, 25, &[], 8);
        assert!(!jobs.is_empty(), "seed {seed}: an empty High Level board");
        for job in &jobs {
            assert!(board.city_receives(&job.destination, job.cargo));
        }
    }
}

/// The second draw widens where a board looks, never what it may haul:
/// every load it builds passes the rules the normal draw holds a load to.
/// Without border authority, High Level's second draw stays in Canada.
#[test]
fn the_second_draw_keeps_every_rule_of_the_first() {
    let world = get_world();
    for crosses in [true, false] {
        let authority = LaneAuthority::for_own_authority(CarrierBase::Ca, crosses);
        for seed in [97, 147] {
            let mut board = JobBoard::seeded(world, seed).with_lane_authority(Some(authority));
            let jobs = board.offers(
                "high_level_ab_ca",
                &[] as &[&str],
                OfferOptions {
                    count: 8,
                    level: 25,
                    carrier_key: Some("longspur_transport"),
                    direct_freight: true,
                    lane_authority: Some(authority),
                    ..Default::default()
                },
            );
            assert!(!jobs.is_empty(), "seed {seed}: an empty High Level board");
            let reach = board.candidates_for("high_level_ab_ca", "longspur_transport");
            // A locked load shows at most once, as the board's teaser.
            let locked = jobs
                .iter()
                .filter(|j| !j.cargo.credentials.is_empty())
                .count();
            assert!(locked <= 1, "seed {seed}: {locked} locked loads");
            for job in &jobs {
                let lane = format!("{} to {} ({})", job.origin, job.destination, job.cargo.key);
                assert!(
                    reach.iter().any(|c| c.0 == job.destination),
                    "{lane}: outside this driver's authority"
                );
                if !crosses {
                    assert_eq!(
                        world.city(&job.destination).expect("a city").country,
                        "CA",
                        "{lane}"
                    );
                }
                assert!(
                    board.cargo_fits(
                        "longspur_transport",
                        &job.origin,
                        &job.destination,
                        job.cargo
                    ),
                    "{lane}: freight the lane may not carry"
                );
                let cap = board
                    .lane_cap_mi(25, "longspur_transport", &job.origin, &job.destination)
                    .expect("a lane this driver posts on");
                assert!(
                    job.distance_mi <= cap,
                    "{lane}: {} miles past the {cap} cap",
                    job.distance_mi
                );
                assert!(
                    board.city_receives(&job.destination, job.cargo),
                    "{lane}: no receiver"
                );
            }
        }
    }
}

/// Forks, Washington (2026-12-22) is somewhere freight goes and comes from:
/// its sawmill posts loads out, and an Aberdeen or Port Angeles board sends
/// loads to its sites.
#[test]
fn forks_ships_and_receives() {
    let out = (0..40)
        .flat_map(|seed| own_board("forks_wa_us", seed, 8, EVERY_CERTIFICATE, 8))
        .filter(|job| job.origin == "forks_wa_us")
        .count();
    assert!(out > 0, "40 Forks boards offered no load out of Forks");
    for city in ["aberdeen_wa_us", "port_angeles_wa_us"] {
        let to_forks = (0..80)
            .flat_map(|seed| own_board(city, seed, 8, EVERY_CERTIFICATE, 8))
            .filter(|job| job.destination == "forks_wa_us")
            .count();
        assert!(to_forks > 0, "80 {city} boards sent nothing to Forks");
    }
}
