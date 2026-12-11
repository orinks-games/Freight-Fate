//! A lane change that lands close to a vehicle without touching it (owner,
//! 2026-12-09: contact needs a vehicle alongside). The sideswipe test no
//! longer answers for a car a hundred feet off, so these pin what does: the
//! lead-vehicle logic for a car just ahead, and the traffic behind for a car
//! coming up on the truck's rear.

use ff_core::sim::traffic_manager::TrafficVehicle;
use ff_core::sim::weather::WeatherKind;
use freight_fate::playtest::harness::{PlaytestHarness, RouteSetup};
use freight_fate::states::base::Key;

use crate::states_driving_traffic_rate::lane_bench;
use crate::transcript_cruise_support::*;

const FT: f64 = 1.0 / 5280.0;

/// A two-lane Interstate bench at 65, truck in the right lane at 65 mph
/// with lane keeping off, and one car in the left lane.
fn bench(name: &str, cruise: bool, car: TrafficVehicle) -> PlaytestHarness {
    bench_lanes(name, cruise, car, 2)
}

fn bench_lanes(name: &str, cruise: bool, car: TrafficVehicle, lanes: i64) -> PlaytestHarness {
    let mut harness = PlaytestHarness::new();
    harness.app.ctx.settings.speed_keeper = false;
    harness.app.ctx.settings.automatic_emergency_braking = cruise;
    harness.app.ctx.settings.lane_keeping = "off".to_string();
    harness.app.ctx.settings.time_scale = 1.0;
    harness.start_route(
        "aberdeen_sd_us",
        "pierre_sd_us",
        RouteSetup::seeded(7).named(name),
    );
    harness.with_drive(move |d, ctx| {
        lane_bench(d, 65.0, lanes);
        d.trip.time_scale = 1.0;
        d.trip.hazard_check_mi = 1e9;
        d.trip.inspection_check_mi = 1e9;
        d.trip.posts.clear();
        d.weather_mut().current = WeatherKind::Clear;
        d.departure_checked = true;
        d.truck_mut().start_engine();
        d.truck_mut().transmission.automatic = true;
        d.truck_mut().set_air_ready(false);
        d.trip.position_mi = 20.0;
        d.truck_mut().velocity_mps = 65.0 / MPH_PER_MPS;
        // The gear a truck holding 65 is in. Left at first, the automatic
        // spent the case's first fifteen seconds upshifting out of an engine
        // far past redline, and that was the "Engine at redline" heard six
        // times behind the car (2026-12-09).
        let gear = cruising_gear(&d.trip.truck);
        d.truck_mut().transmission.gear = gear;
        d.trip.traffic_manager.rolling_bubble = false;
        d.lane.set_lane_count(lanes);
        d.lane.lane = 0;
        d.trip.traffic_manager.player_lane = 0;
        if cruise {
            d.speed_control_armed = true;
            d.cruise_mph = Some(65.0);
        }
        if let Some(profile) = ctx.profile.as_mut() {
            profile.tutorial_done = true;
        }
        d.tutorial = None;
        let mut car = car.clone();
        car.position_mi += d.trip.position_mi;
        d.trip.set_npc_vehicles(vec![car]);
    });
    harness.clear_speech();
    release_keys(&mut harness);
    harness
}

fn car(rear_from_front_ft: f64, mph: f64) -> TrafficVehicle {
    TrafficVehicle::new(
        "bench:car",
        rear_from_front_ft * FT,
        mph,
        mph,
        -1,
        "cruising",
        "car",
    )
    .with_lane(1)
}

/// Where the car is against the truck, in feet: its rear past the truck's
/// front (positive ahead), and its front short of the truck's rear
/// (positive behind). Lanes too.
fn gaps(harness: &PlaytestHarness) -> (f64, f64, i64, i64, f64, f64) {
    harness.read_drive(|d| {
        let front = d.trip.position_mi;
        let rear = front - d.trip.truck_length_ft() * FT;
        let car = d
            .trip
            .traffic_manager
            .vehicles
            .iter()
            .find(|v| v.key == "bench:car");
        car.map_or((f64::NAN, f64::NAN, -1, d.lane.lane, 0.0, 0.0), |v| {
            (
                (v.position_mi - front) / FT,
                (rear - (v.position_mi + 19.0 * FT)) / FT,
                v.lane,
                d.lane.lane,
                v.speed_mph,
                d.trip.truck.speed_mph(),
            )
        })
    })
}

/// Steer left, the wheel held with lane keeping off, until the truck is
/// across the line; then straighten. The gaps at the crossing.
fn change_left(harness: &mut PlaytestHarness) -> (f64, f64) {
    hold(harness, &[Key::Left]);
    let mut waited = 0.0;
    while harness.read_drive(|d| d.lane.lane) == 0 && waited < 10.0 {
        frame(harness, DT);
        waited += DT;
    }
    release_keys(harness);
    assert_eq!(
        harness.read_drive(|d| d.lane.lane),
        1,
        "{:#?}",
        spoken(harness)
    );
    println!("across after {waited:.2} s of steering");
    let (ahead, behind, ..) = gaps(harness);
    press(harness, Key::Slash, None);
    (ahead, behind)
}

/// Run `seconds`, printing the trace once a second.
fn run(harness: &mut PlaytestHarness, seconds: f64, hold_speed: Option<f64>) -> f64 {
    let mut least_behind = f64::INFINITY;
    let mut t = 0.0;
    let mut next_print = 0.0;
    while t < seconds {
        if let Some(mph) = hold_speed {
            harness.with_drive(move |d, _| d.truck_mut().velocity_mps = mph / MPH_PER_MPS);
        }
        frame(harness, DT);
        t += DT;
        let (ahead, behind, car_lane, truck_lane, car_mph, truck_mph) = gaps(harness);
        if car_lane == truck_lane {
            least_behind = least_behind.min(behind);
        }
        if t >= next_print {
            println!(
                "t={t:5.1}s car ahead {ahead:7.0} ft, car front short of trailer {behind:7.0} ft, \
                 car lane {car_lane}, truck lane {truck_lane}, car {car_mph:4.1} mph, truck {truck_mph:4.1} mph, damage {:.0}",
                harness.read_drive(|d| d.trip.truck.damage_pct)
            );
            next_print += 1.0;
        }
    }
    least_behind
}

/// Landing about 100 feet behind a slower car with adaptive cruise on: no
/// sideswipe, and cruise takes the car as its lead and slows.
#[test]
fn landing_close_behind_a_slower_car_hands_it_to_cruise() {
    let mut harness = bench("Close Behind", true, car(138.0, 50.0));
    let (ahead, _) = change_left(&mut harness);
    println!("arrived {ahead:.0} ft behind the car");

    run(&mut harness, 30.0, None);
    let said = spoken(&harness);
    println!("{said:#?}");
    assert!(!said_any(&harness, "sideswiped"), "{said:#?}");
    // Cruise slowing for the car never takes the engine to redline.
    assert!(!said_any(&harness, "redline"), "{said:#?}");
    assert!(
        harness.read_drive(|d| d.trip.truck.speed_mph()) < 55.0,
        "{said:#?}"
    );
    assert_eq!(
        harness.read_drive(|d| d.trip.truck.damage_pct),
        0.0,
        "{said:#?}"
    );
}

/// The same landing with no cruise and the truck held at 65: the car is
/// rear-ended, not sideswiped.
#[test]
fn landing_close_behind_a_slower_car_without_slowing_rear_ends_it() {
    let mut harness = bench("Close Behind No Slow", false, car(138.0, 50.0));
    let (ahead, _) = change_left(&mut harness);
    println!("arrived {ahead:.0} ft behind the car");
    run(&mut harness, 15.0, Some(65.0));
    let said = spoken(&harness);
    println!("{said:#?}");
    assert!(!said_any(&harness, "sideswiped"), "{said:#?}");
}

/// Landing about 100 feet ahead of a faster car: the car slows or moves
/// over, and never drives through the truck.
#[test]
fn landing_close_ahead_of_a_faster_car_is_not_driven_through() {
    let mut harness = bench("Close Ahead", true, car(-(73.5 + 19.0 + 113.0), 75.0));
    let (_, behind) = change_left(&mut harness);
    println!("arrived {behind:.0} ft ahead of the car");
    let least = run(&mut harness, 30.0, None);
    let said = spoken(&harness);
    println!("least gap behind the trailer in one lane {least:.0} ft\n{said:#?}");
    assert!(!said_any(&harness, "sideswiped"), "{said:#?}");
    assert!(least >= 0.0, "the car drove into the truck: {least:.0} ft");
    // The car behind is not the truck's lead: cruise does not slow for it.
    assert!(!said_any(&harness, "Slowing for traffic"), "{said:#?}");
}

/// No lane change at all: a faster car comes up behind the truck on a
/// one-lane road, where it cannot pass. It follows, and the truck's cruise
/// is not pulled down for it.
#[test]
fn a_faster_car_behind_in_the_trucks_lane_follows_without_slowing_it() {
    let mut behind = car(-(73.5 + 19.0 + 600.0), 75.0);
    behind.lane = 0;
    behind.relative_lane = 0;
    let mut harness = bench_lanes("Closing Behind", true, behind, 1);
    let least = run(&mut harness, 45.0, None);
    assert_eq!(
        harness.read_drive(|d| d.trip.traffic_manager.vehicles[0].lane),
        0
    );
    let said = spoken(&harness);
    println!("least gap behind the trailer {least:.0} ft\n{said:#?}");
    assert!(least >= 0.0, "the car drove into the truck: {least:.0} ft");
    assert!(!said_any(&harness, "Slowing for traffic"), "{said:#?}");
    assert!(
        harness.read_drive(|d| d.trip.truck.speed_mph()) > 63.0,
        "{said:#?}"
    );
}

/// The highest gear that keeps the engine at a working speed: what the
/// automatic is in once it has settled at the truck's speed.
pub fn cruising_gear(truck: &ff_core::sim::vehicle::TruckState) -> i32 {
    let top = truck.transmission.num_gears();
    (1..=top)
        .rev()
        .find(|&g| truck.coupled_rpm(Some(g)) >= 1200.0)
        .unwrap_or(top)
}

/// An automatic left several gears too low at road speed upshifts once a
/// gear. Each shift's torque break is not the engine coming off the
/// limiter, so the redline warning is one event, said once, not once a
/// gear.
#[test]
fn upshifting_out_of_an_over_revved_gear_warns_once() {
    let mut harness = bench("Redline Upshifts", true, car(5000.0, 65.0));
    harness.with_drive(|d, _| {
        let gear = cruising_gear(&d.trip.truck) - 4;
        d.truck_mut().transmission.gear = gear;
        assert!(d.trip.truck.over_revving(), "the case needs an over-rev");
    });
    let mut shifts = 0;
    let mut gear = harness.read_drive(|d| d.trip.truck.transmission.gear);
    for _ in 0..(60 * 20) {
        frame(&mut harness, DT);
        let now = harness.read_drive(|d| d.trip.truck.transmission.gear);
        if now != gear {
            shifts += 1;
            gear = now;
        }
    }
    let said = spoken(&harness);
    let warnings = said.iter().filter(|l| l.contains("redline")).count();
    println!("{shifts} shifts\n{said:#?}");
    assert!(
        shifts >= 3,
        "the box never worked through the gears: {shifts}"
    );
    assert_eq!(warnings, 1, "{said:#?}");
}
