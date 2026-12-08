//! Scratch exploration, replaced below.

use std::sync::Arc;

use ff_core::data::world_models::Route;
use ff_core::sim::stray_posting::LeftFor;
use ff_core::sim::through_town::ThroughTownKind;
use ff_core::sim::trip::{Trip, TripOptions};
use ff_core::sim::trip_models::highway_class;
use ff_core::sim::vehicle::{TruckState, KG_PER_TON};

use crate::sim_support::*;

fn loaded_truck() -> TruckState {
    let mut truck = TruckState::default();
    truck.transmission.automatic = true;
    truck.trailer_attached = true;
    truck.cargo_kg = 20.0 * KG_PER_TON;
    truck.start_engine();
    truck
}

fn trip_over(route: Route) -> Trip {
    let mut trip = Trip::new(
        route,
        loaded_truck(),
        weather("great_lakes", 1),
        TripOptions {
            seed: Some(1),
            world: Some(world()),
            ..Default::default()
        },
    );
    trip.traffic_manager.rolling_bubble = false;
    trip
}

#[test]
#[ignore = "exploration"]
fn explore_named_cases() {
    for (a, b) in [
        ("chicago_il_us", "indianapolis_in_us"),
        ("los_angeles_ca_us", "denver_co_us"),
        ("silverthorne_co_us", "denver_co_us"),
    ] {
        let trip = trip_over(first_route_option(world(), a, b));
        println!("== {a} to {b}: {:?}", trip.route.cities);
        for (i, leg) in trip.route.legs.iter().enumerate() {
            println!("  leg {i} {} start {:.2} miles {:.2}", leg.highway, trip.leg_starts[i], leg.miles);
        }
        let windows: Vec<_> = trip
            .through_towns
            .iter()
            .filter(|w| w.kind != ThroughTownKind::StrayPosting)
            .cloned()
            .collect();
        for w in &trip.through_towns {
            println!("  {w:?}");
        }
        println!("  arrival {:?}", ff_core::sim::trip::destination_exit::destination_arrival(world(), &trip, true));
        if a.starts_with("silver") {
            let mut m = 45.0;
            let mut line = String::new();
            while m < 67.0 {
                line += &format!("{m:.1}:{} ", trip.raw_corridor_limit_at(m));
                m += 0.25;
            }
            println!("  profile {line}");
            for c in &trip.curves {
                if c.start_mi > 45.0 {
                    println!("  curve {:.2}-{:.2} r{} conn {} adv {} safe {:.0}", c.start_mi, c.end_mi, c.min_radius_ft, c.connector, c.advisory_mph, trip.stray_bend_safe_mph(c));
                }
            }
        }
        for s in trip.stray_runs_with_gap(&windows, 0.5) {
            println!(
                "  run leg {} {:.2}..{:.2} lowest {} held {:?} left {:?} bend {:?}",
                s.leg, s.run.from_mi, s.run.to_mi, s.run.lowest_mph, s.run.held, s.left,
                s.bend.map(|c| (c.start_mi, c.end_mi, c.min_radius_ft, c.connector, c.advisory_mph, trip.stray_bend_safe_mph(&c)))
            );
        }
    }
}

#[test]
#[ignore = "exploration"]
fn explore_gap() {
    let w = world();
    let mut legs = 0;
    let mut mainline = (0usize, 0usize, 0usize, 0usize);
    let mut gaps: Vec<(f64, f64, f64)> = Vec::new();
    let mut by_gap = Vec::new();
    for g in [0.0, 0.1, 0.25, 0.5, 1.0, 2.0] {
        by_gap.push((g, 0usize, 0usize, 0usize, 0usize, 0.0f64, 0.0f64));
    }
    for leg in &w.legs {
        if highway_class(&leg.highway) != "interstate" {
            continue;
        }
        legs += 1;
        let route = Route::new(vec![leg.a.clone(), leg.b.clone()], vec![Arc::clone(leg)]);
        let trip = trip_over(route);
        let windows: Vec<_> = trip
            .through_towns
            .iter()
            .filter(|w| w.kind != ThroughTownKind::StrayPosting)
            .cloned()
            .collect();
        let base = trip.stray_runs_with_gap(&windows, 0.0);
        for pair in base.windows(2) {
            let gap = pair[1].run.from_mi - pair[0].run.to_mi;
            let mid = (pair[0].run.to_mi + pair[1].run.from_mi) / 2.0;
            gaps.push((gap, trip.raw_corridor_limit_at(mid), mid));
        }
        for c in trip.curves.iter().filter(|c| !c.connector) {
            let posted = trip.raw_corridor_limit_at(c.start_mi);
            if posted >= 55.0 {
                mainline.0 += 1;
                if trip.stray_bend_safe_with(c, Some(false)) < posted { mainline.1 += 1; }
                if trip.stray_bend_safe_with(c, Some(true)) < posted { mainline.2 += 1; }
                if trip.stray_bend_safe_with(c, None) < posted { mainline.3 += 1; }
            }
        }
        for s in &base {
            let start = trip.leg_starts[s.leg];
            let end = start + trip.route.legs[s.leg].miles;
            let mid_leg = s.run.from_mi - start > 10.0 && end - s.run.to_mi > 10.0;
            let edge = s.run.from_mi - start < 0.01 || end - s.run.to_mi < 0.01;
            match s.left {
                Some(LeftFor::Bend) => {
                    let c = s.bend.unwrap();
                    println!("BEND {} to {} {:.2}..{:.2} (leg mi {:.1}) lowest {} held {:?} curve {:.2}-{:.2} r{} conn {} adv {} safe {:.0} roadsteer {:.0} roll-only {:.0} midleg {mid_leg}",
                        leg.a, leg.b, s.run.from_mi, s.run.to_mi, s.run.from_mi - start, s.run.lowest_mph, s.run.held.map(|h| h.0), c.start_mi, c.end_mi, c.min_radius_ft, c.connector, c.advisory_mph, trip.stray_bend_safe_mph(&c), trip.stray_bend_safe_with(&c, Some(true)), trip.bend_costs_above_mph(&c));
                }
                Some(LeftFor::Neighbour) if !edge => {
                    println!("NB {} to {} {:.2}..{:.2} of {:.1} lowest {} midleg {mid_leg}", leg.a, leg.b, s.run.from_mi, s.run.to_mi, end, s.run.lowest_mph);
                }
                None => {
                    println!("HELD {} to {} {:.2}..{:.2} of {:.1} lowest {} held {:?} midleg {mid_leg}", leg.a, leg.b, s.run.from_mi, s.run.to_mi, end, s.run.lowest_mph, s.run.held);
                }
                _ => {}
            }
        }
        for row in by_gap.iter_mut() {
            for s in trip.stray_runs_with_gap(&windows, row.0) {
                row.1 += 1;
                let len = s.run.to_mi - s.run.from_mi;
                match s.left {
                    None => {
                        row.2 += 1;
                        row.5 += len;
                    }
                    Some(LeftFor::Bend) => {
                        row.3 += 1;
                        row.6 += len;
                    }
                    Some(LeftFor::Neighbour) => {
                        row.4 += 1;
                        row.6 += len;
                    }
                }
            }
        }
    }
    println!("{legs} Interstate legs; mainline bends at 55+: {mainline:?}");
    gaps.sort_by(|a, b| a.0.total_cmp(&b.0));
    println!("{} gaps between consecutive runs", gaps.len());
    for (g, mph, _) in &gaps {
        print!("{g:.2}@{mph} ");
    }
    println!();
    for (g, runs, held, bend, nb, held_mi, left_mi) in by_gap {
        println!("gap {g}: {runs} runs, {held} held ({held_mi:.1} mi), {bend} left for a bend, {nb} for a neighbour, {left_mi:.1} mi left");
    }
}
