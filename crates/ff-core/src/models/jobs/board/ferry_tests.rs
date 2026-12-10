use super::*;
use crate::data::ferries::ferries;
use crate::data::world::get_world;
use crate::models::jobs::ferry_lane::{CheckIn, MAX_TRAILER_FT};
use crate::models::jobs::OfferOptions;
use crate::sim::ferry::{FerryClock, FerryPassage};

const HELD: &[&str] = &[
    "refrigerated",
    "heavy_haul",
    "high_value",
    "hazmat",
    "doubles_triples",
    "tank",
    "flatbed_securement",
];

fn board(city: &str, seed: i64, level: i64, carrier: &str) -> Vec<Job> {
    JobBoard::seeded(get_world(), seed).offers(
        city,
        HELD,
        OfferOptions {
            count: 8,
            level,
            carrier_key: Some(carrier),
            ..Default::default()
        },
    )
}

fn in_washington(key: &str) -> bool {
    get_world().city(key).is_ok_and(|c| c.state_code == "WA")
}

#[test]
fn the_trailer_limit_matches_the_data() {
    let data = ferries().expect("ferries.json loads");
    let route = data.route("BEL", "HNS").expect("Bellingham to Haines");
    assert_eq!(data.max_trailer_ft(route), MAX_TRAILER_FT);
}

#[test]
fn a_level_4_chatanika_driver_at_anchorage_is_sent_to_washington_by_the_haines_ferry() {
    let found = (0..60).find_map(|seed| {
        board("anchorage_ak_us", seed, 4, "chatanika_freight")
            .into_iter()
            .find(|job| in_washington(&job.destination) && job.ferry.is_some())
    });
    let job = found.expect("a ferry load to Washington within 60 boards");
    let ferry = job.ferry.as_ref().unwrap();
    assert_eq!(ferry.from, "HNS");
    assert_eq!(ferry.to, "BEL");
    // Pay and the cap count driven miles only.
    assert!(job.distance_mi <= 850.0, "{}", job.distance_mi);
    assert!((job.distance_mi - (ferry.to_port_mi + ferry.from_port_mi)).abs() < 0.2);
    assert!(matches!(ferry.passage, FerryPassage::Booked(_)));
    assert!(job.pay > ferry.fare_usd);
}

#[test]
fn level_3_chatanika_boards_at_anchorage_hold_no_ferry_load() {
    for seed in 0..60 {
        let jobs = board("anchorage_ak_us", seed, 3, "chatanika_freight");
        assert!(jobs.iter().all(|job| job.ferry.is_none()), "seed {seed}");
    }
}

#[test]
fn no_ferry_load_is_over_the_ramp_limit() {
    let data = ferries().unwrap();
    let tare_lb = combination_tare_kg(&TruckSpecs::default()) / KG_PER_LB;
    let mut seen = 0;
    for (city, carrier, level) in [
        ("anchorage_ak_us", "chatanika_freight", 8),
        ("seattle_wa_us", "great_lakes_training", 5),
        ("tacoma_wa_us", "northstar", 1),
    ] {
        for seed in 0..60 {
            for job in board(city, seed, level, carrier) {
                if job.ferry.is_none() {
                    continue;
                }
                seen += 1;
                let gross = tare_lb + job.weight_tons * 2000.0;
                let ferry = job.ferry.as_ref().expect("a ferry load");
                let route = data.route(&ferry.from, &ferry.to).expect("its route");
                assert!(
                    gross_rides_lb(data, route, gross),
                    "{} lb from {city} to {}",
                    gross.round(),
                    job.destination
                );
                assert!(job.hazmat.is_none());
                assert!(!job.cargo.national_network && !job.cargo.lcv_lanes);
            }
        }
    }
    assert!(seen > 0, "no ferry loads drawn");
}

fn gross_rides_lb(
    data: &crate::data::ferries::FerryData,
    route: &crate::data::ferries::FerryRoute,
    gross: f64,
) -> bool {
    crate::models::jobs::ferry_lane::gross_rides(data, route, gross)
}

#[test]
fn a_national_without_canadian_authority_at_seattle_gets_haines_by_ferry_never_anchorage() {
    let mut to_haines = 0;
    for seed in 0..200 {
        for job in board("seattle_wa_us", seed, 5, "great_lakes_training") {
            assert_ne!(job.destination, "anchorage_ak_us");
            assert!(!job.destination.ends_with("_ak_us") || job.ferry.is_some());
            if matches!(job.destination.as_str(), "haines_ak_us" | "skagway_ak_us") {
                to_haines += 1;
            }
        }
    }
    assert!(to_haines > 0, "no load to Haines or Skagway in 200 boards");
    let lane = JobBoard::seeded(get_world(), 0).ferry_lane_for(
        5,
        "great_lakes_training",
        "seattle_wa_us",
        "anchorage_ak_us",
        HELD,
    );
    assert!(lane.is_none(), "Anchorage by ferry crosses Canada");
}

#[test]
fn a_sailing_missed_by_a_minute_rebooks_to_the_next_and_the_deadline_stays() {
    let job = (0..60)
        .find_map(|seed| {
            board("anchorage_ak_us", seed, 8, "chatanika_freight")
                .into_iter()
                .find(|job| job.ferry.is_some())
        })
        .expect("a ferry load");
    let deadline = job.deadline_game_h;
    let mut ferry = job.ferry.clone().unwrap();
    let booked = ferry.sailing().unwrap().clone();
    let late = booked.check_in_by_h + 1.0 / 60.0;
    let outcome = ferry
        .check_in(get_world(), ferries().unwrap(), late, FerryClock::CAREER)
        .expect("a sailing after it");
    let CheckIn::Rebooked {
        missed,
        booked: next,
    } = outcome
    else {
        panic!("a minute late still checked in");
    };
    assert_eq!(missed, booked);
    assert!(next.departs_h > booked.departs_h);
    assert!(matches!(&ferry.passage, FerryPassage::Waiting(s) if *s == next));
    assert_eq!(job.deadline_game_h, deadline);
    // On time, the same sailing.
    let mut on_time = job.ferry.clone().unwrap();
    let outcome = on_time
        .check_in(
            get_world(),
            ferries().unwrap(),
            booked.check_in_by_h,
            FerryClock::CAREER,
        )
        .unwrap();
    assert_eq!(outcome, CheckIn::OnTime(booked));
}

#[test]
fn a_load_that_goes_by_road_never_goes_by_ferry() {
    // Every ferry load is one the dispatch rule sends by ferry: its road is
    // shut to the carrier or over the cap.
    for (city, carrier, level) in [
        ("anchorage_ak_us", "chatanika_freight", 20),
        ("seattle_wa_us", "northstar", 20),
        ("seattle_wa_us", "great_lakes_training", 12),
    ] {
        let b = JobBoard::seeded(get_world(), 0);
        for seed in 0..40 {
            for job in board(city, seed, level, carrier) {
                if job.ferry.is_some() {
                    assert!(
                        b.ferry_lane_for(level, carrier, city, &job.destination, HELD)
                            .is_some(),
                        "{city} to {}",
                        job.destination
                    );
                }
            }
        }
    }
}

#[test]
fn a_board_with_no_ferry_lane_draws_as_before() {
    for (city, carrier, level) in [
        // A cross-border carrier at Chicago reaches Newfoundland by ferry
        // since 2026-12-09, so the Chicago board uses a carrier with no
        // border authority.
        ("chicago_il_us", "des_plaines_cartage", 12),
        ("dallas_tx_us", "roadstead_owner_operator", 5),
        ("denver_co_us", "musselshell_freight", 3),
    ] {
        for seed in 0..20 {
            let after = board(city, seed, level, carrier);
            let before = JobBoard::seeded(get_world(), seed)
                .without_ferries()
                .offers(
                    city,
                    HELD,
                    OfferOptions {
                        count: 8,
                        level,
                        carrier_key: Some(carrier),
                        ..Default::default()
                    },
                );
            assert_eq!(after, before, "{city} seed {seed}");
        }
    }
}

#[test]
fn no_carrier_starts_a_driver_in_an_alaska_port_town_where_only_a_ferry_leaves() {
    // A new hire gets no relay, so a start in a port town whose own level 1
    // board is empty would leave the driver with nothing but the ship.
    let world = get_world();
    let data = ferries().unwrap();
    let (mut homes, mut checked) = (0, 0);
    for port in &data.ports {
        if !world
            .city(&port.city)
            .is_ok_and(|c| c.country == "US" && c.state_code == "AK")
        {
            continue;
        }
        for carrier in crate::models::carriers::carrier_catalog().values() {
            // Where a new hire living in the port town starts: the
            // carrier's terminal for that home.
            let Some(start) = carrier.hiring_terminal_city(world, &port.city) else {
                continue;
            };
            homes += 1;
            if data.port_in(&start).is_none() {
                continue;
            }
            checked += 1;
            let has_load = (0..5).any(|seed| {
                !JobBoard::seeded(world, seed)
                    .offers(
                        &start,
                        &[] as &[&str],
                        OfferOptions {
                            count: 5,
                            level: 1,
                            carrier_key: Some(&carrier.key),
                            ..Default::default()
                        },
                    )
                    .is_empty()
            });
            assert!(
                has_load,
                "{} starts a driver from {} in {start} with an empty first board",
                carrier.key, port.city
            );
        }
    }
    // Today every carrier that hires a port-town driver starts them at a
    // terminal elsewhere; the loop above holds if that ever changes.
    assert!(
        homes > 0,
        "no carrier hires a driver living in an Alaska port town"
    );
    println!("{homes} hires from a port town, {checked} of them start in one");
}

#[test]
fn a_ferry_reposition_goes_to_the_far_port_on_a_ship_that_carries_a_loaded_truck() {
    use crate::models::jobs::cross_border::{CarrierBase, LaneAuthority};
    use crate::models::jobs::relay::{ferry_reposition, RelayRequest};
    let world = get_world();
    let data = ferries().unwrap();
    let request = |here, endorsements: &'static [&'static str]| RelayRequest {
        here,
        endorsements,
        level: 5,
        market: None,
        carrier_key: Some("great_lakes_training"),
        direct_freight: false,
        seed: 3,
        lane_authority: Some(LaneAuthority::for_own_authority(CarrierBase::Us, false)),
    };
    // The shortest crossing that carries a loaded truck to a town with a
    // load wins: from Skagway that is Juneau on the Bellingham ship, not
    // Bellingham itself. Juneau's freight at level 5 is mostly seafood, so
    // the driver holds the refrigerated certificate.
    let job = ferry_reposition(
        world,
        &request("skagway_ak_us", &["refrigerated"]),
        data,
        (0.0, FerryClock::CAREER),
    )
    .expect("Skagway has a ship that carries a loaded truck");
    let ferry = job.ferry.as_ref().unwrap();
    assert!(job.bobtail && job.assigned);
    assert_eq!(world.resolve_city_key(&ferry.arrive_city), "juneau_ak_us");
    // Juneau has no road. Its shortest crossing that leads to a load is
    // Haines, with the fish, for a driver with the certificate. Without it
    // no port town in Alaska has a load for this carrier at level 5 (Brief
    // C's stranded rows), so the ship goes on to Bellingham.
    let job = ferry_reposition(
        world,
        &request("juneau_ak_us", &["refrigerated"]),
        data,
        (0.0, FerryClock::CAREER),
    )
    .expect("Juneau has a ship out");
    assert_eq!(
        world.resolve_city_key(&job.ferry.as_ref().unwrap().arrive_city),
        "haines_ak_us"
    );
    let job = ferry_reposition(
        world,
        &request("juneau_ak_us", &[]),
        data,
        (0.0, FerryClock::CAREER),
    )
    .expect("Juneau has a ship out");
    let ferry = job.ferry.as_ref().unwrap();
    assert_eq!(
        world.resolve_city_key(&ferry.arrive_city),
        "bellingham_wa_us"
    );
    assert_eq!((ferry.to_port_mi, ferry.from_port_mi), (0.0, 0.0));
    assert!(ferry.fare_usd > 0.0);
    // The Whittier-Valdez boat is too short for a loaded truck, and a town
    // with no port has no ferry at all.
    assert!(ferry_reposition(
        world,
        &request("whittier_ak_us", &[]),
        data,
        (0.0, FerryClock::CAREER)
    )
    .is_none());
    assert!(ferry_reposition(
        world,
        &request("anchorage_ak_us", &[]),
        data,
        (0.0, FerryClock::CAREER)
    )
    .is_none());
}

#[test]
fn an_owner_operator_with_no_load_and_no_road_may_board_on_debt() {
    use crate::models::jobs::relay::{may_board_on_debt, RelayRequest};
    let world = get_world();
    let data = ferries().unwrap();
    let request = |here| RelayRequest {
        here,
        endorsements: &[],
        level: 5,
        market: None,
        carrier_key: Some("great_lakes_training"),
        direct_freight: false,
        seed: 3,
        lane_authority: None,
    };
    let skagway = request("skagway_ak_us");
    // Stuck: nothing on the board, no town for the bobtail row.
    assert!(may_board_on_debt(world, &skagway, data, &[], 0, "BEL"));
    // One load on the board they can take: Brief A's refusal stands.
    let load = board("bellingham_wa_us", 1, 5, "great_lakes_training")
        .into_iter()
        .find(|job| !job.bobtail && job.cargo.missing_credentials(&[] as &[&str]).is_empty())
        .expect("a Bellingham board has a load");
    assert!(!may_board_on_debt(world, &skagway, data, &[load], 0, "BEL"));
    // A road out: Whittier's bobtail row reaches Anchorage.
    let whittier = request("whittier_ak_us");
    let towns =
        crate::models::jobs::reachable_cities_for(world, "whittier_ak_us", "great_lakes_training");
    assert!(!towns.is_empty());
    assert!(!may_board_on_debt(
        world,
        &whittier,
        data,
        &[],
        towns.len(),
        "VDZ"
    ));
}

/// An independent's ferry lanes follow their own authority, never the
/// carrier key the profile still holds. The road from Anchorage to Haines
/// crosses the Yukon, so without Canadian authority no ferry lane opens;
/// with it, a lower 48 town whose road is past the level's cap rides the
/// ship.
#[test]
fn an_independent_at_anchorage_gets_the_ferry_lanes_their_authority_allows() {
    use crate::models::jobs::cross_border::{CarrierBase, LaneAuthority};
    let world = get_world();
    let here = "anchorage_ak_us";
    let by_ferry = |key: &str, crosses: bool| -> Vec<String> {
        let board = JobBoard::seeded(world, 0).with_lane_authority(Some(
            LaneAuthority::for_own_authority(CarrierBase::Us, crosses),
        ));
        let mut out: Vec<String> = board
            .ferry_lanes(here)
            .keys()
            .filter(|d| board.ferry_lane_for(20, key, here, d, HELD).is_some())
            .cloned()
            .collect();
        out.sort();
        out
    };
    let keys = ["chatanika_freight", "great_lakes_training", "northstar"];
    for key in keys {
        assert!(
            by_ferry(key, false).is_empty(),
            "{key}: a ferry lane without Canadian authority"
        );
    }
    let crossing = by_ferry(keys[0], true);
    assert!(
        !crossing.is_empty(),
        "no ferry lane with Canadian authority"
    );
    for key in &keys[1..] {
        assert_eq!(
            by_ferry(key, true),
            crossing,
            "{key}: the lanes follow the key"
        );
    }
    let board = JobBoard::seeded(world, 0).with_lane_authority(Some(
        LaneAuthority::for_own_authority(CarrierBase::Us, true),
    ));
    let cap = JobBoard::distance_cap(20);
    let roads = board.candidate_set(here);
    for destination in &crossing {
        let road = roads.all.iter().find(|c| &c.0 == destination);
        assert!(
            road.is_none_or(|c| c.1 > cap),
            "{destination}: rides the ferry with its road inside the cap"
        );
    }
}

#[test]
fn a_load_home_never_ends_in_a_town_no_road_reaches() {
    // Brief D, ruling 1: away from home, a highway carrier posts only loads
    // home, and a load to Juneau or Ketchikan would not bring the driver
    // home (nothing leaves them for the road system).
    let world = get_world();
    for city in ["seattle_wa_us", "tacoma_wa_us", "bellingham_wa_us"] {
        for level in [1, 5, 12, 20] {
            for seed in 0..20 {
                for job in board(city, seed, level, "chatanika_freight") {
                    let to = world.resolve_city_key(&job.destination);
                    assert!(
                        !ferry_only(world, &to),
                        "{city} L{level} seed {seed}: load home to {to}"
                    );
                }
            }
        }
    }
}

#[test]
fn an_empty_crossing_is_booked_on_the_first_boat_that_takes_the_tractor() {
    // A reposition crosses with no trailer, so the Skagway day boat to
    // Juneau (60 feet, too short for a loaded truck) takes it. The driver
    // holds the refrigerated certificate, which Juneau's seafood needs.
    use crate::models::jobs::cross_border::{CarrierBase, LaneAuthority};
    use crate::models::jobs::ferry_lane::book;
    use crate::models::jobs::relay::{ferry_reposition, RelayRequest};
    let world = get_world();
    let data = ferries().unwrap();
    let request = RelayRequest {
        here: "skagway_ak_us",
        endorsements: &["refrigerated"],
        level: 5,
        market: None,
        carrier_key: Some("great_lakes_training"),
        direct_freight: false,
        seed: 3,
        lane_authority: Some(LaneAuthority::for_own_authority(CarrierBase::Us, false)),
    };
    let job = ferry_reposition(world, &request, data, (0.0, FerryClock::CAREER)).unwrap();
    let load = job.ferry.as_ref().unwrap();
    assert!(load.empty);
    let mut loaded = load.clone();
    loaded.empty = false;
    // Over a week of departures, the empty truck never waits longer, and on
    // some days it leaves earlier on the day boat.
    let mut earlier = 0;
    for h in (0..168).step_by(6) {
        let h = f64::from(h);
        let (empty, _) = book(world, data, load, h, 0.0, FerryClock::CAREER).unwrap();
        let (full, _) = book(world, data, &loaded, h, 0.0, FerryClock::CAREER).unwrap();
        assert!(empty.departs_h <= full.departs_h, "hour {h}");
        earlier += usize::from(empty.departs_h < full.departs_h);
    }
    assert!(earlier > 0);
}
