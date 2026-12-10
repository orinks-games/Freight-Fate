//! Towns on the highway, in the game: the player's setting reaches the trip.
//! With the new default, Hold highway speed, a Relaxed drive east on US-2
//! from Everett holds the highway's limit through the first short town the
//! route only passes, and says no limit under the held one there. Slow for
//! towns and the Real time driving mode play the posting.

use ff_core::data::world::get_world;
use ff_core::sim::through_town::{ThroughTown, ThroughTownKind};
use ff_core::sim::town_pass::{TownPass, TownsOnHighway};
use ff_core::sim::trip::{Trip, TripOptions};
use ff_core::sim::trip_models::MPH_PER_MPS;
use ff_core::sim::vehicle::{TruckState, KG_PER_TON};
use ff_core::sim::weather::WeatherSystem;
use freight_fate::playtest::harness::PlaytestHarness;
use freight_fate::playtest::road::{Hit, RoadOptions};

use crate::states_driving_decel_lane::frame;

const ORIGIN: &str = "everett_wa_us";
const DESTINATION: &str = "wenatchee_wa_us";
const FRAMES_PER_S: usize = 30;

/// The first town held at Relaxed past the first 20 miles, as the trip
/// itself places it.
fn first_held_town() -> (ThroughTown, f64) {
    let world = get_world();
    let route = world
        .supported_route(ORIGIN, DESTINATION, None)
        .ok()
        .flatten()
        .expect("Everett to Wenatchee");
    let total = route.miles();
    let truck = TruckState {
        trailer_attached: true,
        cargo_kg: 20.0 * KG_PER_TON,
        ..Default::default()
    };
    let trip = Trip::new(
        route,
        truck,
        WeatherSystem::new("", Some(7), None, None, false),
        TripOptions {
            seed: Some(7),
            world: Some(world),
            towns_on_highway: TownsOnHighway::Hold,
            time_scale: 10.0,
            ..Default::default()
        },
    );
    let w = trip
        .through_towns
        .iter()
        .find(|w| w.kind == ThroughTownKind::PassedTown && w.from_mi > 20.0)
        .cloned()
        .expect("US-2 holds a passed town at Relaxed");
    (w, total)
}

fn staged(
    town: &ThroughTown,
    total: f64,
    setup: impl FnOnce(&mut PlaytestHarness),
) -> PlaytestHarness {
    let opts = RoadOptions {
        origin: Some(ORIGIN.to_string()),
        destination: Some(DESTINATION.to_string()),
        seed: Some(7),
        trip_seed: Some(7),
        cargo: 20.0,
        cargo_type: "general".to_string(),
        lead: Some(2.0),
        cruise: 0.0,
        speed: 0.0,
        sandbox: false,
        assists: Some("all".to_string()),
        ..Default::default()
    };
    let hit = Hit {
        origin: ORIGIN.to_string(),
        destination: DESTINATION.to_string(),
        at_mi: town.from_mi,
        total_mi: total,
        magnitude: 0.0,
        run_mi: 0.0,
        limit_mph: town.held_mph,
        label: "passed town".to_string(),
        trip_seed: Some(7),
        origin_location: None,
    };
    let mut harness = PlaytestHarness::new();
    harness.app.ctx.settings.facility_streets = false;
    setup(&mut harness);
    harness.start_road_feature(&hit, &opts);
    harness
}

#[test]
fn the_default_holds_a_passed_town_and_says_no_drop_there() {
    let (town, total) = first_held_town();
    let mut harness = staged(&town, total, |_| {});
    assert_eq!(
        harness.app.ctx.settings.towns_on_highway(),
        TownsOnHighway::Hold
    );
    let held = harness.with_drive(|d, ctx| {
        assert_eq!(d.trip.town_pass, TownPass::Held);
        let held = d
            .trip
            .passed_town_at((town.from_mi + town.to_mi) / 2.0)
            .cloned()
            .expect("the drive holds the same town");
        let limit = d.trip.speed_limit_at(d.trip.position_mi).0;
        d.truck_mut().velocity_mps = limit / MPH_PER_MPS;
        d.engage_cruise(ctx, limit, false);
        held
    });
    harness.clear_speech();
    let mut inside = Vec::new();
    for _ in 0..(FRAMES_PER_S * 60 * 10) {
        frame(&mut harness);
        let (mile, limit) = harness.read_drive(|d| {
            let m = d.trip.position_mi;
            (m, d.trip.corridor_limit_at(m))
        });
        if mile > held.from_mi && mile < held.to_mi {
            inside.push(limit);
        }
        if mile > held.to_mi + 0.3 {
            break;
        }
    }
    assert!(!inside.is_empty(), "the truck drove through the town");
    assert!(
        inside.iter().all(|l| (*l - held.held_mph).abs() < 0.5),
        "{inside:?} not {}",
        held.held_mph
    );
    // Nothing names a limit under the held one. Where the neighbours
    // differ, the step to the lower one comes at the town, and that line
    // is the highway's own number.
    let text = harness.transcript_text();
    for lead in ["drops to ", "reduced to ", "Cruise easing to "] {
        for (i, _) in text.match_indices(lead) {
            let rest = &text[i + lead.len()..];
            let n: String = rest.chars().take_while(char::is_ascii_digit).collect();
            let mph: f64 = n.parse().unwrap_or(0.0);
            assert!(
                mph >= held.held_mph,
                "{lead:?}{mph} said under the held {}:\n{text}",
                held.held_mph
            );
        }
    }
}

#[test]
fn slow_for_towns_and_real_time_play_the_posting_there() {
    let (town, total) = first_held_town();
    let mid = (town.from_mi + town.to_mi) / 2.0;
    let cases = [
        ("slow", 10.0, TownPass::Posted),
        ("hold", 1.0, TownPass::RealTime),
    ];
    for (setting, scale, state) in cases {
        let mut harness = staged(&town, total, |h| {
            h.app.ctx.settings.towns_on_highway = setting.to_string();
            h.app.ctx.settings.time_scale = scale;
        });
        harness.with_drive(|d, _| {
            assert_eq!(d.trip.town_pass, state, "{setting} at {scale}x");
            assert!(
                d.trip.passed_town_at(mid).is_none(),
                "{setting} at {scale}x"
            );
            assert!(
                d.trip.corridor_limit_at(mid) < town.held_mph,
                "{setting} at {scale}x reads {} in town",
                d.trip.corridor_limit_at(mid)
            );
        });
    }
}
