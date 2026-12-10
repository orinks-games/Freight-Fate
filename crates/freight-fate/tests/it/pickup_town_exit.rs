//! A pickup in another town arrives the way a delivery does: off the town's
//! exit, with the ramp ending at the gate. Before 2026-12-10 every such
//! pickup drove a two-mile "service road" on the end of its route, Facility
//! streets or not, and its 30 and 15 had cruise braking on the interstate
//! for a road that does not exist (owner's drive, Buffalo to the Sheridan
//! Company Yard on I-90, Facility streets off, all assists, 20x pacing).

use ff_core::models::jobs::{cargo_type, Job};
use ff_core::models::profile::Profile;
use ff_core::sim::facility_arrival::ArrivalWay;

use freight_fate::playtest::harness::PlaytestHarness;
use freight_fate::states::city::DRIVE_PHASE_PICKUP;
use freight_fate::states::city_pickup::PickupFacilityState;
use freight_fate::states::driving::DrivingState;

use crate::transcript_cruise_support::quiet;

const DT: f64 = 1.0 / 60.0;
const MPS_PER_MPH: f64 = 0.44704;
const HERE: &str = "buffalo_wy_us";
const SHIPPER_CITY: &str = "sheridan_wy_us";
const SHIPPER: &str = "Sheridan Company Yard";

/// The owner's drive: a Buffalo career takes a load relayed from the
/// Sheridan yard, and drives the deadhead with every assist on.
fn sheridan_pickup(streets: bool) -> PlaytestHarness {
    let mut harness = PlaytestHarness::new();
    {
        let settings = &mut harness.app.ctx.settings;
        settings.facility_streets = streets;
        settings.time_scale = 20.0;
        settings.automatic_transmission = true;
        settings.speed_keeper = true;
        settings.destination_approach_assist = true;
        settings.exit_speed_assist = true;
        settings.curve_speed_assist = true;
        settings.lane_keeping = "full".to_string();
    }
    harness.app.ctx.profile = Some(Profile::named_in("Sheridan Pickup", HERE));
    let world = harness.app.ctx.world;
    let corridor = world
        .supported_route(HERE, SHIPPER_CITY, None)
        .unwrap()
        .expect("Buffalo to Sheridan on I-90");
    let route = world.pickup_deadhead_route(&corridor, SHIPPER_CITY, SHIPPER, streets);
    let cargo = cargo_type("parcel")
        .or_else(|| cargo_type("general"))
        .expect("a cargo");
    let mut job = Job::new(
        cargo,
        8.0,
        SHIPPER_CITY,
        SHIPPER,
        "albert_lea_mn_us",
        835.0,
        5000.0,
        20.0,
    );
    job.destination_location = "Albert Lea Dry Warehouse".to_string();
    let drive = DrivingState::new(
        &mut harness.app.ctx,
        job,
        route,
        Some(7),
        DRIVE_PHASE_PICKUP,
        None,
    );
    harness.start_drive_state(drive);
    harness.with_drive(|d, ctx| {
        quiet(&mut d.trip);
        d.departure_checked = true;
        d.tutorial = None;
        d.trip.set_patrols(Vec::new());
        d.truck_mut().start_engine();
        d.truck_mut().transmission.automatic = true;
        d.truck_mut().set_air_ready(false);
        d.truck_mut().velocity_mps = 60.0 * MPS_PER_MPH;
        d.engage_cruise(ctx, 80.0, false);
    });
    harness
}

#[test]
fn a_streets_off_pickup_in_another_town_takes_its_exit_to_the_gate() {
    let mut harness = sheridan_pickup(false);
    let (way, miles, cities) = harness.read_drive(|d| {
        (
            d.arrival_way,
            d.trip.total_miles(),
            d.trip.route.cities.clone(),
        )
    });
    assert_eq!(way, ArrivalWay::TownExit);
    assert_eq!(cities.last().map(String::as_str), Some(SHIPPER_CITY));
    assert_ne!(
        cities[cities.len() - 2],
        SHIPPER_CITY,
        "no access road on the end: {cities:?}"
    );

    // Drive it: every limit the truck is under before it leaves the
    // interstate is the interstate's, and the pickup opens at the ramp's end.
    let mut lowest_highway_limit = f64::MAX;
    let mut slowest_highway_mph = f64::MAX;
    let mut up_to_speed = false;
    let mut arrived = false;
    for _ in 0..60 * 60 * 6 {
        harness.advance_frame_clock();
        if !harness.state_is::<DrivingState>() {
            harness.finish_timed_state();
            arrived = harness.state_is::<PickupFacilityState>();
            break;
        }
        let (exit_taken, ramp, limit, mph, position, left) = harness.with_drive(|d, ctx| {
            d.update_frame(ctx, DT);
            (
                d.destination_exit_taken,
                d.ramp_mi.is_some(),
                d.trip.speed_limit_at(d.trip.position_mi).0,
                d.truck().speed_mph(),
                d.trip.position_mi,
                d.trip.total_miles() - d.trip.position_mi,
            )
        });
        if !exit_taken && !ramp && position > 1.0 {
            lowest_highway_limit = lowest_highway_limit.min(limit);
            // Once up to speed out of Buffalo, and up to the exit's own
            // slowdown, which starts a mile or two out.
            up_to_speed |= mph >= 65.0;
            if up_to_speed && left > 3.0 {
                slowest_highway_mph = slowest_highway_mph.min(mph);
            }
        }
    }
    let transcript = harness.transcript_text();
    assert!(
        arrived,
        "the check-in never opened ({miles:.1} mi):\n{transcript}"
    );
    assert!(
        !transcript.contains("service road"),
        "the pickup drove an access road:\n{transcript}"
    );
    assert!(
        lowest_highway_limit >= 55.0,
        "a limit under the interstate's before the exit: {lowest_highway_limit}"
    );
    assert!(
        slowest_highway_mph >= 50.0,
        "cruise slowed to {slowest_highway_mph:.0} on the interstate:\n{transcript}"
    );
    assert!(
        transcript
            .lines()
            .any(|line| line.starts_with("Pulling into") && line.contains(SHIPPER)),
        "{transcript}"
    );
}

/// Facility streets on, with a shipper whose streets the bake does not
/// claim: the same exit, not the synthetic road.
#[test]
fn a_pickup_whose_shipper_has_no_street_chain_takes_its_exit_with_streets_on() {
    let harness = sheridan_pickup(true);
    let (way, cities) = harness.read_drive(|d| (d.arrival_way, d.trip.route.cities.clone()));
    assert_eq!(way, ArrivalWay::TownExit, "{cities:?}");
}
