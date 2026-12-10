//! Bends inside a held passed town: with Towns on the highway at Hold
//! highway speed, a short town the route only passes keeps the lower
//! neighbour's limit (`ff_core::sim::town_pass`). Every such town with a
//! mainline bend inside is driven here the way the ledger's raised limits
//! are (`ledger_bends::drive`): loaded, cruise at the limit where it is
//! staged, so at the held limit through the town, the All
//! assists preset, Standard pace, Facility streets off. The pass rule is the
//! ledger's: no rollover, no damage, no cargo damage, and the truck reaches
//! the mile past the bend.
//!
//! Every held piece at 10x is held at 20x too (the bar is real seconds
//! inside, fewer at 20x), and the split around a bend does not depend on the
//! driving mode, so the 20x towns cover both.

use std::sync::Arc;

use ff_core::data::world::get_world;
use ff_core::data::world_models::Route;
use ff_core::sim::through_town::ThroughTownKind;
use ff_core::sim::town_pass::TownsOnHighway;
use ff_core::sim::trip::{Trip, TripOptions};
use ff_core::sim::vehicle::{TruckState, KG_PER_TON};
use ff_core::sim::weather::WeatherSystem;

use crate::ledger_bends::{drive, Drive, Flagged, Record};

fn loaded_truck() -> TruckState {
    let mut truck = TruckState::default();
    truck.transmission.automatic = true;
    truck.trailer_attached = true;
    truck.cargo_kg = 20.0 * KG_PER_TON;
    truck.start_engine();
    truck
}

/// One mainline bend per held passed town: the tightest one inside it.
fn held_bends() -> Vec<Flagged> {
    let world = get_world();
    let mut out = Vec::new();
    for leg in &world.legs {
        if leg.a == leg.b || !leg.detour_for.is_empty() {
            continue;
        }
        let route = Route::new(vec![leg.a.clone(), leg.b.clone()], vec![Arc::clone(leg)]);
        let trip = Trip::new(
            route,
            loaded_truck(),
            WeatherSystem::new("heartland", Some(1), None, None, true),
            TripOptions {
                seed: Some(1),
                world: Some(world),
                towns_on_highway: TownsOnHighway::Hold,
                time_scale: 20.0,
                ..Default::default()
            },
        );
        for w in trip
            .through_towns
            .iter()
            .filter(|w| w.kind == ThroughTownKind::PassedTown)
        {
            let tightest = trip
                .curves
                .iter()
                .filter(|c| !c.connector && c.end_mi > w.from_mi && c.start_mi < w.to_mi)
                .map(|c| (trip.stray_bend_safe_mph(c), *c))
                .min_by(|x, y| x.0.total_cmp(&y.0));
            let Some((safe, bend)) = tightest else {
                continue;
            };
            out.push(Flagged {
                record: Record {
                    line: 0,
                    a: leg.a.clone(),
                    b: leg.b.clone(),
                    from_mi: w.from_mi,
                    to_mi: w.to_mi,
                    mph: w.held_mph,
                    kmh: None,
                    replaced: Vec::new(),
                    confirmed: false,
                },
                bend,
                safe_mph: safe,
                old_mph: None,
                run_out: false,
                limit_at_bend: trip.corridor_limit_at(bend.start_mi),
            });
        }
    }
    out
}

fn line(f: &Flagged, d: &Drive) -> String {
    format!(
        "{} town {:.2}-{:.2} held {:.0} | bend {:.2}-{:.2} safe {:.1} | start {:.2} at {:.0} | slowest {:.1} at bend {:.1} | damage {:.2} cargo {:.2} rolled {} reached {} held {} | {}",
        f.record.leg(),
        f.record.from_mi,
        f.record.to_mi,
        f.record.mph,
        f.bend.start_mi,
        f.bend.end_mi,
        f.safe_mph,
        d.start_mi,
        d.start_mph,
        d.slowest,
        d.at_bend,
        d.damage,
        d.cargo,
        d.rolled,
        d.reached,
        d.held_at_bend,
        d.lines.join(" / "),
    )
}

/// The guard: every held passed town with a mainline bend inside comes
/// through clean at the held limit.
#[test]
#[cfg_attr(
    not(feature = "slow-tests"),
    ignore = "slow: drives every bend inside a held passed town"
)]
fn bends_inside_held_passed_towns_are_taken_cleanly_with_all_assists() {
    let towns = held_bends();
    let mut driven = 0;
    let mut not_staged = Vec::new();
    let mut failures = Vec::new();
    for f in &towns {
        let Some(d) = drive(f, true, None) else {
            not_staged.push(f.record.leg());
            continue;
        };
        driven += 1;
        println!("TOWN {}", line(f, &d));
        if d.rolled || d.damage != 0.0 || d.cargo != 0.0 || !d.reached || !d.held_at_bend {
            failures.push(line(f, &d));
        }
    }
    println!(
        "held towns with a bend {}, driven {driven}, not staged {} {:?}",
        towns.len(),
        not_staged.len(),
        not_staged
    );
    assert!(driven > 0);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
