//! The clock spoken in British Columbia, the Yukon and along the Alcan.
//!
//! Since March 8, 2026, British Columbia keeps UTC-7 all year, and so does
//! the Yukon. The game's fixed clock makes that its Mountain offset. The
//! Peace country, the Northern Rockies, Golden, Cranbrook and Creston call
//! it Mountain Time, and the rest of British Columbia calls it Pacific Time.
//! A clock change is spoken only where the hour moves.

use crate::data_support::world;
use ff_core::sim::timezones::{
    city_zone, clock_change_line, TimeZone, ALASKA, BC_PACIFIC, MOUNTAIN, PACIFIC,
};
use ff_core::sim::trip::{Trip, TripOptions};
use ff_core::sim::vehicle::TruckState;

fn trip(from: &str, to: &str) -> Trip {
    let world = world();
    let route = world
        .supported_route(from, to, None)
        .unwrap()
        .unwrap_or_else(|| panic!("{from} to {to}: no route"));
    Trip::new(
        route,
        TruckState::default(),
        crate::sim_support::weather("pacific_northwest", 7),
        TripOptions {
            seed: Some(7),
            world: Some(world),
            ..Default::default()
        },
    )
}

/// The start zone, then each clock change as (zone left, zone entered).
fn clock_changes(trip: &Trip) -> (TimeZone, Vec<(f64, &'static str, &'static str)>) {
    (
        trip.start_timezone,
        trip.timezone_crossings
            .iter()
            .map(|c| (c.at_mi, c.from_zone.key, c.to_zone.key))
            .collect(),
    )
}

#[test]
fn the_peace_river_towns_and_the_yukon_keep_mountain_time() {
    let world = world();
    for key in [
        "dawson_creek_bc_ca",
        "fort_st_john_bc_ca",
        "fort_nelson_bc_ca",
        "watson_lake_yt_ca",
        "whitehorse_yt_ca",
        "haines_junction_yt_ca",
        "golden_bc_ca",
        "cranbrook_bc_ca",
        "creston_bc_ca",
    ] {
        let city = world.city(key).expect(key);
        assert_eq!(city_zone(city), MOUNTAIN, "{key}");
    }
    for key in [
        "prince_george_bc_ca",
        "revelstoke_bc_ca",
        "castlegar_bc_ca",
        "vancouver_bc_ca",
        "delta_bc_ca",
        "nanaimo_bc_ca",
    ] {
        let city = world.city(key).expect(key);
        assert_eq!(city_zone(city), BC_PACIFIC, "{key}");
    }
    let seattle = world.city("seattle_wa_us").unwrap();
    assert_eq!(city_zone(seattle), PACIFIC);
}

#[test]
fn fort_st_john_to_fort_nelson_stays_on_mountain_time() {
    let (start, changes) = clock_changes(&trip("fort_st_john_bc_ca", "fort_nelson_bc_ca"));
    assert_eq!(start, MOUNTAIN);
    assert!(changes.is_empty(), "{changes:?}");
    let (start, changes) = clock_changes(&trip("dawson_creek_bc_ca", "fort_st_john_bc_ca"));
    assert_eq!(start, MOUNTAIN);
    assert!(changes.is_empty(), "{changes:?}");
}

/// The crossings where the hour moves: the ones a clock change line is
/// spoken for.
fn hour_changes(trip: &Trip) -> Vec<(&'static str, &'static str)> {
    trip.timezone_crossings
        .iter()
        .filter(|c| c.from_zone.offset_h != c.to_zone.offset_h)
        .map(|c| (c.from_zone.key, c.to_zone.key))
        .collect()
}

#[test]
fn british_columbia_and_the_yukon_share_one_hour() {
    for (from, to) in [
        ("fort_nelson_bc_ca", "watson_lake_yt_ca"),
        ("watson_lake_yt_ca", "whitehorse_yt_ca"),
        ("prince_george_bc_ca", "dawson_creek_bc_ca"),
        ("revelstoke_bc_ca", "golden_bc_ca"),
        ("castlegar_bc_ca", "creston_bc_ca"),
        ("skagway_ak_us", "whitehorse_yt_ca"),
        ("watson_lake_yt_ca", "dease_lake_bc_ca"),
    ] {
        let trip = trip(from, to);
        let changes: Vec<_> = hour_changes(&trip)
            .into_iter()
            .filter(|(a, b)| *a != ALASKA.key && *b != ALASKA.key)
            .collect();
        assert!(changes.is_empty(), "{from} to {to}: {changes:?}");
    }
}

#[test]
fn the_hour_moves_ahead_entering_british_columbia_from_washington() {
    let north = trip("seattle_wa_us", "vancouver_bc_ca");
    assert_eq!(hour_changes(&north), vec![("pacific", "pacific_bc")]);
    let south = trip("vancouver_bc_ca", "seattle_wa_us");
    assert_eq!(hour_changes(&south), vec![("pacific_bc", "pacific")]);
    // Both sides say Pacific Time, so the line names the change.
    let line = |trip: &Trip, hour: f64| {
        let c = &trip.timezone_crossings[0];
        clock_change_line(c.from_zone, c.to_zone, hour)
    };
    assert_eq!(
        line(&north, 7.0 + 5.0 / 60.0),
        "The clock moves ahead one hour. It is now 7:05 AM."
    );
    assert_eq!(
        line(&south, 6.0 + 4.0 / 60.0),
        "The clock moves back one hour. It is now 6:04 AM."
    );
}

#[test]
fn whitehorse_to_tok_changes_to_alaska_time_once() {
    let trip = trip("whitehorse_yt_ca", "tok_ak_us");
    let (start, changes) = clock_changes(&trip);
    assert_eq!(start, MOUNTAIN);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!((changes[0].1, changes[0].2), ("mountain", ALASKA.key));
}

#[test]
#[ignore = "probe: prints the clock changes on the northern and Kootenay routes"]
fn probe_northern_clock_changes() {
    for (from, to) in [
        ("dawson_creek_bc_ca", "fort_st_john_bc_ca"),
        ("fort_st_john_bc_ca", "fort_nelson_bc_ca"),
        ("fort_nelson_bc_ca", "watson_lake_yt_ca"),
        ("watson_lake_yt_ca", "whitehorse_yt_ca"),
        ("whitehorse_yt_ca", "tok_ak_us"),
        ("prince_george_bc_ca", "dawson_creek_bc_ca"),
        ("revelstoke_bc_ca", "golden_bc_ca"),
        ("castlegar_bc_ca", "creston_bc_ca"),
        ("creston_bc_ca", "cranbrook_bc_ca"),
        ("watson_lake_yt_ca", "dease_lake_bc_ca"),
        ("skagway_ak_us", "whitehorse_yt_ca"),
        ("seattle_wa_us", "vancouver_bc_ca"),
        ("spokane_wa_us", "cranbrook_bc_ca"),
        ("sandpoint_id_us", "creston_bc_ca"),
        ("calgary_ab_ca", "golden_bc_ca"),
        ("edmonton_ab_ca", "prince_george_bc_ca"),
    ] {
        let trip = trip(from, to);
        let (start, changes) = clock_changes(&trip);
        println!(
            "{from} -> {to} ({:.0} mi, via {:?}): starts {}, changes {changes:?}",
            trip.total_miles(),
            trip.route.cities,
            start.key
        );
    }
}

/// Career hours at local midnight Eastern on January 15 of the first year.
const JANUARY_15_EASTERN_MIDNIGHT: f64 = (365.0 - 80.0 + 15.0) * 24.0;

/// The simulated temperature at each Eastern career hour of one day, read
/// as the drive reads it, for a city's climate and zone.
fn day_of_temperatures(city_key: &str, zone_on: bool) -> Vec<(f64, f64)> {
    use ff_core::sim::weather::WeatherSystem;
    let world = world();
    let city = world.city(city_key).expect(city_key);
    let zone = if zone_on {
        city_zone(city)
    } else {
        ff_core::sim::timezones::EASTERN
    };
    (0..24)
        .map(|h| {
            let hours = JANUARY_15_EASTERN_MIDNIGHT + f64::from(h);
            let mut ws = WeatherSystem::with_climate_in_zone(
                &city.region,
                city.climate(),
                zone,
                Some(1),
                None,
                Some(hours),
                true,
            );
            (hours, ws.temperature_c().expect("a season clock"))
        })
        .collect()
}

/// The place's own wall-clock hour (0 to 23) at which `temps` peaks.
fn warmest_local_hour(city_key: &str, temps: &[(f64, f64)]) -> f64 {
    let world = world();
    let zone = city_zone(world.city(city_key).unwrap());
    let (hours, _) = temps
        .iter()
        .copied()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    ff_core::sim::timezones::to_local(hours, zone).rem_euclid(24.0)
}

#[test]
fn the_warmest_simulated_hour_is_mid_afternoon_local() {
    for key in [
        "fairbanks_ak_us",
        "seattle_wa_us",
        "whitehorse_yt_ca",
        "chicago_il_us",
    ] {
        let temps = day_of_temperatures(key, true);
        assert_eq!(warmest_local_hour(key, &temps), 15.0, "{key}");
    }
}

#[test]
#[ignore = "probe: a January day in Fairbanks and Seattle, before and after"]
fn probe_january_day_before_and_after() {
    for key in ["fairbanks_ak_us", "seattle_wa_us"] {
        let world = world();
        let zone = city_zone(world.city(key).unwrap());
        let before = day_of_temperatures(key, false);
        let after = day_of_temperatures(key, true);
        println!(
            "{key}: warmest local hour before {}, after {}",
            warmest_local_hour(key, &before),
            warmest_local_hour(key, &after)
        );
        for ((hours, b), (_, a)) in before.iter().zip(&after) {
            let local = ff_core::sim::timezones::to_local(*hours, zone).rem_euclid(24.0);
            println!("  local {local:>4.0}:00  before {b:>6.1} C  after {a:>6.1} C");
        }
    }
}
