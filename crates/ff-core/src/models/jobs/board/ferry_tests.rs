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
    assert_eq!(data.load_limits.max_trailer_ft.value, MAX_TRAILER_FT);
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
                assert!(
                    gross_rides_lb(data, gross),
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

fn gross_rides_lb(data: &crate::data::ferries::FerryData, gross: f64) -> bool {
    crate::models::jobs::ferry_lane::gross_rides(data, gross)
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
        ("chicago_il_us", "northstar", 12),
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
