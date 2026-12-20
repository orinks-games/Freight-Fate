//! Bends under a raised limit: the speed-limit corrections ledger
//! (`data/world_source/corrections/speed_limits.jsonl`) replaces the map's
//! limit over a span, and most records raise it. A raised limit can put a
//! bend in or just past the span that a loaded truck could take at the old
//! limit but not at the new one.
//!
//! The finder reads the ledger from the tree, so a record added later is
//! screened without editing this file. A bend is flagged when it lies inside
//! the span, or starts within the road a loaded truck needs to come down
//! from the record's limit to the bend's safe speed after the span ends
//! (`approach_shed_mi`), and it costs the truck at the record's limit but
//! did not at the limit the map had (`replaced`). The cost is the measure
//! the stray-posting hold uses (`Trip::stray_bend_safe_mph`).

use std::sync::Arc;

use ff_core::data::curves::RouteCurve;
use ff_core::data::world::get_world;
use ff_core::data::world_models::Route;
use ff_core::sim::through_town::ThroughTownKind;
use ff_core::sim::trip::{Trip, TripOptions};
use ff_core::sim::trip_models::{approach_shed_mi, MPH_PER_MPS};
use ff_core::sim::vehicle::{TruckState, KG_PER_TON};
use ff_core::sim::weather::WeatherSystem;
use freight_fate::playtest::harness::PlaytestHarness;
use freight_fate::playtest::road::{Hit, RoadOptions};
use serde_json::Value;

use crate::states_driving_decel_lane::frame;

const ROLLED: &str = "rolled over";
const FRAMES_PER_S: usize = 30;
/// Road driven before the bend.
const LEAD_MI: f64 = 3.0;
/// Road driven past the bend's end.
const PAST_MI: f64 = 1.0;

fn ledger_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../data/world_source/corrections/speed_limits.jsonl")
}

/// One ledger record, as much of it as the screen needs.
#[derive(Debug, Clone)]
pub(crate) struct Record {
    pub line: usize,
    pub a: String,
    pub b: String,
    pub from_mi: f64,
    pub to_mi: f64,
    pub mph: f64,
    /// The reading in km/h, where the agency posts in km/h.
    pub kmh: Option<f64>,
    /// `(at_mi, mph)` the map had over the span; None is unposted.
    pub replaced: Vec<(f64, Option<f64>)>,
    /// The agency reads the map's own number here (verdict "confirmed").
    pub confirmed: bool,
}

impl Record {
    pub fn leg(&self) -> String {
        format!("{}:{}", self.a, self.b)
    }

    /// The limit the map had at `mile`, clamped into the span. None when
    /// the map had no posting there.
    pub fn old_at(&self, mile: f64) -> Option<f64> {
        let mile = mile.clamp(self.from_mi, self.to_mi);
        self.replaced
            .iter()
            .rev()
            .find(|(at, _)| *at <= mile)
            .or(self.replaced.first())
            .and_then(|(_, mph)| *mph)
    }
}

pub(crate) fn ledger() -> Vec<Record> {
    let text = std::fs::read_to_string(ledger_path()).expect("the ledger is in the tree");
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(i, l)| {
            let v: Value =
                serde_json::from_str(l).unwrap_or_else(|e| panic!("line {}: {e}", i + 1));
            let leg = v["leg"].as_str().expect("leg");
            let (a, b) = leg.split_once(':').expect("leg is a:b");
            let replaced = v["replaced"]
                .as_array()
                .map(|rows| {
                    rows.iter()
                        .map(|r| (r["at_mi"].as_f64().unwrap_or(0.0), r["mph"].as_f64()))
                        .collect()
                })
                .unwrap_or_default();
            Record {
                line: i + 1,
                a: a.to_string(),
                b: b.to_string(),
                from_mi: v["from_mi"].as_f64().expect("from_mi"),
                to_mi: v["to_mi"].as_f64().expect("to_mi"),
                mph: v["mph"].as_f64().expect("mph"),
                kmh: v["kmh"].as_f64(),
                replaced,
                confirmed: v["verdict"].as_str() == Some("confirmed"),
            }
        })
        .collect()
}

/// A bend the finder flags against one record.
#[derive(Debug, Clone)]
pub(crate) struct Flagged {
    pub record: Record,
    pub bend: RouteCurve,
    pub safe_mph: f64,
    /// None: the map had no posting there, so the bend is flagged.
    pub old_mph: Option<f64>,
    /// The bend starts past the span, in the run-out.
    pub run_out: bool,
    /// The limit the trip reads where the bend starts.
    pub limit_at_bend: f64,
}

impl Flagged {
    pub fn gap(&self) -> f64 {
        self.record.mph - self.safe_mph
    }
}

fn loaded_truck() -> TruckState {
    let mut truck = TruckState::default();
    truck.transmission.automatic = true;
    truck.trailer_attached = true;
    truck.cargo_kg = 20.0 * KG_PER_TON;
    truck.start_engine();
    truck
}

/// The record's leg alone, driven a to b, as a loaded trip.
pub(crate) fn leg_trip(a: &str, b: &str) -> Option<Trip> {
    let world = get_world();
    let leg = world
        .neighbors(a)
        .iter()
        .find(|l| l.a == a && l.b == b && l.detour_for.is_empty())?;
    let route = Route::new(vec![a.to_string(), b.to_string()], vec![Arc::clone(leg)]);
    let mut trip = Trip::new(
        route,
        loaded_truck(),
        WeatherSystem::new("heartland", Some(1), None, None, true),
        TripOptions {
            seed: Some(1),
            world: Some(world),
            ..Default::default()
        },
    );
    trip.traffic_manager.rolling_bubble = false;
    Some(trip)
}

/// Every flagged bend, and the legs the finder could not build.
pub(crate) fn flagged() -> (Vec<Record>, Vec<Flagged>, Vec<String>) {
    let records = ledger();
    let mut out = Vec::new();
    let mut missing = Vec::new();
    let mut by_leg: Vec<(String, String)> =
        records.iter().map(|r| (r.a.clone(), r.b.clone())).collect();
    by_leg.sort();
    by_leg.dedup();
    for (a, b) in by_leg {
        let Some(trip) = leg_trip(&a, &b) else {
            missing.push(format!("{a}:{b}"));
            continue;
        };
        for record in records.iter().filter(|r| r.a == a && r.b == b) {
            for bend in &trip.curves {
                let safe = trip.stray_bend_safe_mph(bend);
                if safe >= record.mph {
                    continue;
                }
                let inside = bend.end_mi >= record.from_mi && bend.start_mi <= record.to_mi;
                let run_out = !inside
                    && bend.start_mi > record.to_mi
                    && bend.start_mi - record.to_mi <= approach_shed_mi(record.mph, safe);
                if !inside && !run_out {
                    continue;
                }
                let old = record.old_at(bend.start_mi.min(record.to_mi));
                if old.is_some_and(|old| safe >= old) || old.is_none() {
                    // Fine at the old limit, or the map had no posting.
                } else {
                    continue;
                }
                out.push(Flagged {
                    record: record.clone(),
                    bend: *bend,
                    safe_mph: safe,
                    old_mph: old,
                    run_out,
                    limit_at_bend: trip.corridor_limit_at(bend.start_mi),
                });
            }
        }
    }
    (records, out, missing)
}

fn flagged_line(f: &Flagged) -> String {
    let old = f
        .old_mph
        .map_or("unposted".to_string(), |o| format!("{o:.0}"));
    format!(
        "{} | {:.2}-{:.2} | {} -> {:.0} | bend {:.2} ({}) | {:.2} mi | radius {} ft | safe {:.1} | advisory {} | limit there {:.0} | {}{}",
        f.record.leg(),
        f.record.from_mi,
        f.record.to_mi,
        old,
        f.record.mph,
        f.bend.start_mi,
        if f.run_out { "run-out" } else { "in span" },
        f.bend.end_mi - f.bend.start_mi,
        f.bend.min_radius_ft,
        f.safe_mph,
        f.bend.advisory_mph,
        f.limit_at_bend,
        if f.bend.connector { "ramp" } else { "mainline" },
        format_args!(" | ledger line {}", f.record.line),
    )
}

/// Part A: the list. Prints every flagged bend.
#[test]
#[ignore = "measurement: run by name with --ignored --nocapture"]
fn ledger_bends_list() {
    let (records, flags, missing) = flagged();
    println!(
        "records {} legs {} flagged {} legs not built {:?}",
        records.len(),
        {
            let mut legs: Vec<_> = records.iter().map(Record::leg).collect();
            legs.sort();
            legs.dedup();
            legs.len()
        },
        flags.len(),
        missing
    );
    for f in &flags {
        println!("FLAG {}", flagged_line(f));
    }
}

/// What one drive past a flagged bend came to.
#[derive(Debug, Clone)]
pub(crate) struct Drive {
    pub slowest: f64,
    pub fastest: f64,
    pub at_bend: f64,
    pub damage: f64,
    pub cargo: f64,
    pub rolled: bool,
    pub reached: bool,
    /// The limit and cruise the drive started on, and where it started.
    pub start_mph: f64,
    pub start_mi: f64,
    /// Route mile of the first damage, if any.
    pub hurt_at: Option<f64>,
    /// The drive's trip holds a passed town over part of the bend.
    pub held_at_bend: bool,
    pub lines: Vec<String>,
}

/// Where the record's leg starts on the route the harness builds for it,
/// or None when that route does not run the leg a to b.
pub(crate) fn leg_offset(a: &str, b: &str) -> Option<(f64, f64)> {
    let route = get_world().supported_route(a, b, None).ok()??;
    let k = route.legs.iter().position(|l| l.a == a && l.b == b)?;
    let offset = route.legs[..k].iter().map(|l| l.miles).sum();
    Some((offset, route.miles()))
}

/// Where on the leg to stage the drive: `LEAD_MI` before the bend, moved
/// back while the truck would start inside, or short of the run-out of, a
/// bend it cannot take at the limit there. Staged in such a bend the truck
/// rolls on the first frame, before any assist can act, and that measures
/// the staging, not the record.
fn stage_mile(f: &Flagged) -> f64 {
    let trip = leg_trip(&f.record.a, &f.record.b).expect("the leg was built");
    let floor = (f.bend.start_mi - 4.0 * LEAD_MI).max(0.0);
    let mut at = (f.bend.start_mi - LEAD_MI).max(0.0);
    while at > floor {
        let limit = trip.corridor_limit_at(at);
        let blocked = trip.curves.iter().any(|c| {
            let safe = trip.stray_bend_safe_mph(c);
            !c.connector
                && c.start_mi < f.bend.start_mi
                && safe < limit
                && c.end_mi >= at
                && c.start_mi <= at + approach_shed_mi(limit, safe)
        });
        if !blocked {
            break;
        }
        at -= 0.05;
    }
    at.max(floor)
}

/// Drive one flagged bend: loaded, cruise at the limit, the All assists
/// preset (Curve assistance as given), Standard pace, Facility streets off,
/// staged `LEAD_MI` before the bend and driven to `PAST_MI` past it.
pub(crate) fn drive(f: &Flagged, curve_assist: bool, cruise: Option<f64>) -> Option<Drive> {
    let (offset, total) = leg_offset(&f.record.a, &f.record.b)?;
    let bend_from = offset + f.bend.start_mi;
    let bend_to = offset + f.bend.end_mi;
    let end = (bend_to + PAST_MI).min(total - 0.05);
    let opts = RoadOptions {
        origin: Some(f.record.a.clone()),
        destination: Some(f.record.b.clone()),
        seed: Some(7),
        trip_seed: Some(7),
        cargo: 20.0,
        cargo_type: "general".to_string(),
        lead: Some(f.bend.start_mi - stage_mile(f)),
        cruise: 0.0,
        speed: 0.0,
        sandbox: false,
        assists: Some("all".to_string()),
        curve_assist: Some(curve_assist),
        ..Default::default()
    };
    let hit = Hit {
        origin: f.record.a.clone(),
        destination: f.record.b.clone(),
        at_mi: bend_from,
        total_mi: total,
        magnitude: 0.0,
        run_mi: 0.0,
        limit_mph: f.record.mph,
        label: "ledger bend".to_string(),
        trip_seed: Some(7),
        origin_location: None,
    };
    let mut harness = PlaytestHarness::new();
    {
        let s = &mut harness.app.ctx.settings;
        s.facility_streets = false;
        s.time_scale = 20.0;
    }
    harness.start_road_feature(&hit, &opts);
    let (start, start_mph, held_at_bend) = harness.with_drive(|d, ctx| {
        // A work zone's limit is the zone's, not the record's.
        d.trip
            .zones
            .retain(|z| z.end_mi < bend_from - LEAD_MI - 1.0 || z.start_mi > end + 1.0);
        d.trip.time_scale = 20.0;
        let start = d.trip.position_mi;
        let limit = cruise.unwrap_or_else(|| d.trip.speed_limit_at(start).0);
        d.truck_mut().velocity_mps = limit / MPH_PER_MPS;
        d.engage_cruise(ctx, limit, false);
        assert!(
            d.trip
                .curves
                .iter()
                .any(|c| (c.start_mi - bend_from).abs() < 0.02),
            "the bend is on the harness route at {bend_from:.2}"
        );
        let held = d.trip.through_towns.iter().any(|w| {
            w.kind == ThroughTownKind::PassedTown && w.from_mi < bend_to && w.to_mi > bend_from
        });
        (start, limit, held)
    });
    harness.clear_speech();
    let mut slowest = f64::INFINITY;
    let mut fastest: f64 = 0.0;
    let mut at_bend = None;
    let mut mile = start;
    let mut hurt_at = None;
    for _ in 0..(FRAMES_PER_S * 60 * 20) {
        frame(&mut harness);
        if !harness.has_drive() {
            hurt_at = hurt_at.or(Some(mile));
            break;
        }
        let (m, mph, hurt) = harness.read_drive(|d| {
            (
                d.trip.position_mi,
                d.truck().speed_mph(),
                d.truck().damage_pct + d.truck().cargo_damage_pct,
            )
        });
        if hurt > 0.0 && hurt_at.is_none() {
            hurt_at = Some(m);
        }
        mile = m;
        slowest = slowest.min(mph);
        fastest = fastest.max(mph);
        if at_bend.is_none() && mile >= bend_from {
            at_bend = Some(mph);
        }
        if mile >= end {
            break;
        }
    }
    let (damage, cargo) = if harness.has_drive() {
        harness.read_drive(|d| (d.truck().damage_pct, d.truck().cargo_damage_pct))
    } else {
        (f64::NAN, f64::NAN)
    };
    let lines: Vec<String> = harness
        .transcript()
        .into_iter()
        .filter(|l| {
            let l = l.to_lowercase();
            l.contains("curve")
                || l.contains("bend")
                || l.contains("cruise")
                || l.contains("limit")
                || l.contains("rolled")
                || l.contains("damage")
                || l.contains("ramp")
                || l.contains("slow")
        })
        .collect();
    let text = harness.transcript_text();
    Some(Drive {
        slowest,
        fastest,
        at_bend: at_bend.unwrap_or(f64::NAN),
        damage,
        cargo,
        rolled: text.contains(ROLLED),
        reached: mile >= end,
        start_mph,
        start_mi: start,
        hurt_at,
        held_at_bend,
        lines,
    })
}

fn drive_line(f: &Flagged, d: &Option<Drive>) -> String {
    match d {
        None => format!("{} bend {:.2}: not staged (route does not run the leg)", f.record.leg(), f.bend.start_mi),
        Some(d) => format!(
            "{} bend {:.2} {:.0}->{:.0} safe {:.1} | start {:.2} at {:.0} hurt at {:?} | slowest {:.1} fastest {:.1} at bend {:.1} | damage {:.2} cargo {:.2} rolled {} reached {} | {}",
            f.record.leg(),
            f.bend.start_mi,
            f.old_mph.unwrap_or(f64::NAN),
            f.record.mph,
            f.safe_mph,
            d.start_mi,
            d.start_mph,
            d.hurt_at,
            d.slowest,
            d.fastest,
            d.at_bend,
            d.damage,
            d.cargo,
            d.rolled,
            d.reached,
            d.lines.join(" / "),
        ),
    }
}

/// Part B: drive the flagged bends with All assists, at most 25 by the
/// largest gap, then the worst five again with Curve assistance off.
#[test]
#[ignore = "measurement: run by name with --ignored --nocapture"]
fn ledger_bends_drive() {
    let (_, mut flags, _) = flagged();
    flags.sort_by(|x, y| y.gap().total_cmp(&x.gap()));
    let total = flags.len();
    flags.truncate(25);
    println!("flagged {total}, driving {}", flags.len());
    let mut worst: Vec<(f64, usize)> = Vec::new();
    for (i, f) in flags.iter().enumerate() {
        let d = drive(f, true, None);
        println!("ALL {}", drive_line(f, &d));
        if let Some(d) = &d {
            // Harm first, then mainline bends (a ramp is not priced on the
            // through road), then the margin over the bend's safe speed.
            let harm = d.damage.max(0.0) + d.cargo.max(0.0) + if d.rolled { 1000.0 } else { 0.0 };
            let mainline = if f.bend.connector { 0.0 } else { 1.0 };
            worst.push((harm * 1.0e6 + mainline * 1.0e3 + f.gap(), i));
        }
    }
    worst.sort_by(|x, y| y.0.total_cmp(&x.0));
    for (_, i) in worst.iter().take(5) {
        let f = &flags[*i];
        let d = drive(f, false, None);
        println!("NOCURVE {}", drive_line(f, &d));
        if d.as_ref()
            .is_some_and(|d| d.rolled || d.damage > 0.0 || d.cargo > 0.0)
        {
            // The same road with cruise at the limit the map had.
            let old = drive(f, false, f.old_mph);
            println!("NOCURVE-OLD {}", drive_line(f, &old));
        }
    }
}

/// The guard: every flagged bend, driven loaded on cruise at the limit with
/// the All assists preset, comes through with no damage, no cargo damage and
/// no rollover. A record that fails here raises a limit past a bend the
/// assists cannot slow for; cut it back short of the bend.
#[test]
#[cfg_attr(
    not(feature = "slow-tests"),
    ignore = "slow: drives every bend the ledger's raised limits reach"
)]
fn ledger_bends_are_taken_cleanly_with_all_assists() {
    let (records, flags, missing) = flagged();
    assert!(
        missing.is_empty(),
        "ledger legs not on the map: {missing:?}"
    );
    let mut driven = 0;
    let mut failures = Vec::new();
    for f in &flags {
        let Some(d) = drive(f, true, None) else {
            failures.push(format!("not staged: {}", flagged_line(f)));
            continue;
        };
        driven += 1;
        if d.rolled || d.damage != 0.0 || d.cargo != 0.0 || !d.reached {
            failures.push(format!(
                "{}\n    {}",
                flagged_line(f),
                drive_line(f, &Some(d))
            ));
        }
    }
    println!(
        "ledger records {}, flagged bends {}, bends driven {driven}",
        records.len(),
        flags.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Limits the ledger raised OUTSIDE its own spans, kept because the game
/// now plays the leg's own stored posting there (brief 10, 2026-12-10):
/// `(a, b, from_mi, to_mi, mph before, mph now)`, leg miles driven a to b.
const OUTSIDE_RAISED_RUNS: [(&str, &str, f64, f64, f64, f64); 5] = [
    ("altus_ok_us", "lawton_ok_us", 2.35, 2.85, 35.0, 40.0),
    ("billings_mt_us", "miles_city_mt_us", 0.35, 0.55, 25.0, 35.0),
    ("clovis_nm_us", "hobbs_nm_us", 2.85, 3.25, 25.0, 55.0),
    (
        "daytona_beach_fl_us",
        "palm_bay_fl_us",
        6.65,
        7.05,
        45.0,
        55.0,
    ),
    // The ramp between US 6 and I-70 west of Denver.
    (
        "denver_co_us",
        "silverthorne_co_us",
        11.25,
        11.65,
        30.0,
        65.0,
    ),
];

/// One approach to a bend on the route the harness builds from `origin`
/// to `destination`, on cruise at a set speed from far enough back that the
/// truck is at that speed before any assist acts.
#[derive(Debug, Clone)]
pub(crate) struct Approach {
    pub start_mi: f64,
    /// Fastest in the mile before the bend, then at its start, then the
    /// slowest inside it.
    pub before: f64,
    pub at_start: f64,
    pub slowest_in: f64,
    pub damage: f64,
    pub cargo: f64,
    pub rolled: bool,
    pub reached: bool,
    pub lines: Vec<String>,
}

impl Approach {
    pub fn clean(&self) -> bool {
        !self.rolled && self.damage == 0.0 && self.cargo == 0.0 && self.reached
    }

    pub fn line(&self) -> String {
        format!(
            "start {:.2} | before {:.1} at start {:.1} slowest in {:.1} | damage {:.2} cargo {:.2} rolled {} reached {} | {}",
            self.start_mi,
            self.before,
            self.at_start,
            self.slowest_in,
            self.damage,
            self.cargo,
            self.rolled,
            self.reached,
            self.lines.join(" / ")
        )
    }
}

/// Where the leg `a:b`'s miles `from..to` lie on the route from `origin` to
/// `destination`, in travel order, or None when that route does not run
/// the leg either way.
pub(crate) fn on_route(
    origin: &str,
    destination: &str,
    a: &str,
    b: &str,
    from: f64,
    to: f64,
) -> Option<(f64, f64, f64)> {
    let route = get_world()
        .supported_route(origin, destination, None)
        .ok()??;
    let k = route.legs.iter().position(|l| l.a == a && l.b == b)?;
    let offset: f64 = route.legs[..k].iter().map(|l| l.miles).sum();
    let forward = route.cities[k] == a;
    let miles = route.legs[k].miles;
    let (s, e) = if forward {
        (offset + from, offset + to)
    } else {
        (offset + miles - to, offset + miles - from)
    };
    Some((s, e, route.miles()))
}

/// Drive one bend at `cruise`: loaded, the All assists preset, Standard
/// pace, Facility streets off, staged `LEAD_MI` before the bend (moved back
/// off any other bend the truck could not take at `cruise`).
pub(crate) fn approach(
    origin: &str,
    destination: &str,
    bend_from: f64,
    bend_to: f64,
    total: f64,
    cruise: f64,
) -> Option<Approach> {
    let route = get_world()
        .supported_route(origin, destination, None)
        .ok()??;
    let trip = Trip::new(
        route,
        loaded_truck(),
        WeatherSystem::new("heartland", Some(1), None, None, true),
        TripOptions {
            seed: Some(7),
            world: Some(get_world()),
            ..Default::default()
        },
    );
    let floor = (bend_from - 4.0 * LEAD_MI).max(0.0);
    let mut at = (bend_from - LEAD_MI).max(0.0);
    while at > floor
        && trip.curves.iter().any(|c| {
            let safe = trip.stray_bend_safe_mph(c);
            c.start_mi < bend_from - 0.05
                && safe < cruise
                && c.end_mi >= at
                && c.start_mi <= at + approach_shed_mi(cruise, safe)
        })
    {
        at -= 0.05;
    }
    let start = at.max(floor);
    let end = (bend_to + PAST_MI).min(total - 0.05);
    let opts = RoadOptions {
        origin: Some(origin.to_string()),
        destination: Some(destination.to_string()),
        seed: Some(7),
        trip_seed: Some(7),
        cargo: 20.0,
        cargo_type: "general".to_string(),
        lead: Some(bend_from - start),
        cruise: 0.0,
        speed: 0.0,
        sandbox: false,
        assists: Some("all".to_string()),
        curve_assist: Some(true),
        ..Default::default()
    };
    let hit = Hit {
        origin: origin.to_string(),
        destination: destination.to_string(),
        at_mi: bend_from,
        total_mi: total,
        magnitude: 0.0,
        run_mi: 0.0,
        limit_mph: cruise,
        label: "raised bend".to_string(),
        trip_seed: Some(7),
        origin_location: None,
    };
    let mut harness = PlaytestHarness::new();
    {
        let s = &mut harness.app.ctx.settings;
        s.facility_streets = false;
        s.time_scale = 20.0;
    }
    harness.start_road_feature(&hit, &opts);
    let start_mi = harness.with_drive(|d, ctx| {
        d.trip
            .zones
            .retain(|z| z.end_mi < bend_from - LEAD_MI - 4.0 || z.start_mi > end + 1.0);
        d.trip.time_scale = 20.0;
        d.truck_mut().velocity_mps = cruise / MPH_PER_MPS;
        d.engage_cruise(ctx, cruise, false);
        assert!(
            d.trip
                .curves
                .iter()
                .any(|c| (c.start_mi - bend_from).abs() < 0.02),
            "the bend is on the harness route at {bend_from:.2}: {:?}",
            d.trip
                .curves
                .iter()
                .filter(|c| (c.start_mi - bend_from).abs() < 1.5)
                .map(|c| (c.start_mi, c.end_mi, c.advisory_mph))
                .collect::<Vec<_>>()
        );
        d.trip.position_mi
    });
    harness.clear_speech();
    let (mut before, mut at_start, mut slowest_in) = (0.0_f64, None, f64::INFINITY);
    let mut mile = start_mi;
    for _ in 0..(FRAMES_PER_S * 60 * 20) {
        frame(&mut harness);
        if !harness.has_drive() {
            break;
        }
        let (m, mph) = harness.read_drive(|d| (d.trip.position_mi, d.truck().speed_mph()));
        mile = m;
        if mile < bend_from && mile >= bend_from - 1.0 {
            before = before.max(mph);
        }
        if mile >= bend_from {
            at_start.get_or_insert(mph);
        }
        if mile >= bend_from && mile <= bend_to {
            slowest_in = slowest_in.min(mph);
        }
        if mile >= end {
            break;
        }
    }
    let (damage, cargo) = if harness.has_drive() {
        harness.read_drive(|d| (d.truck().damage_pct, d.truck().cargo_damage_pct))
    } else {
        (f64::NAN, f64::NAN)
    };
    let text = harness.transcript_text();
    let lines = harness
        .transcript()
        .into_iter()
        .filter(|l| {
            let l = l.to_lowercase();
            l.contains("curve")
                || l.contains("bend")
                || l.contains("advise")
                || l.contains("cruise")
                || l.contains("limit")
        })
        .collect();
    Some(Approach {
        start_mi,
        before,
        at_start: at_start.unwrap_or(f64::NAN),
        slowest_in,
        damage,
        cargo,
        rolled: text.contains(ROLLED),
        reached: mile >= end,
        lines,
    })
}

/// The guard for those runs: every bend under one is approached on cruise
/// at the raised limit, staged far enough back to be at that speed before
/// any assist acts. Loaded, the All assists preset: no damage, no cargo
/// damage, no rollover, and reached, the same rule as the ledger's spans.
#[test]
#[cfg_attr(
    not(feature = "slow-tests"),
    ignore = "slow: drives every bend under a limit raised outside the ledger's spans"
)]
fn bends_under_limits_raised_outside_the_ledger_are_taken_cleanly_with_all_assists() {
    let mut driven = 0;
    let mut failures = Vec::new();
    for (a, b, from_mi, to_mi, before, now) in OUTSIDE_RAISED_RUNS {
        let trip = leg_trip(a, b).unwrap_or_else(|| panic!("{a}:{b} is on the map"));
        // Driven a to b only. Where that arrives from a lower limit (Billings
        // leaves town at 25), the other side cannot be driven here: a trip
        // that ends in `a` stops for its yard before these miles, and a trip
        // through `a` has no bend there (brief 10 report, 2026-12-10).
        let ways = [(a.to_string(), b.to_string())];
        for bend in trip
            .curves
            .iter()
            .filter(|c| c.end_mi >= from_mi && c.start_mi <= to_mi)
        {
            for (origin, destination) in &ways {
                let what = format!(
                    "{a}:{b} bend {:.2}-{:.2} advisory {} safe {:.1} | {before:.0} -> {now:.0} | driven {origin} to {destination}",
                    bend.start_mi,
                    bend.end_mi,
                    bend.advisory_mph,
                    trip.stray_bend_safe_mph(bend)
                );
                let Some((s, e, total)) =
                    on_route(origin, destination, a, b, bend.start_mi, bend.end_mi)
                else {
                    failures.push(format!("not on a route: {what}"));
                    continue;
                };
                let Some(d) = approach(origin, destination, s, e, total, now) else {
                    failures.push(format!("not staged: {what}"));
                    continue;
                };
                driven += 1;
                println!("OUTSIDE {what}\n    {}", d.line());
                if !d.clean() {
                    failures.push(format!("{what}\n    {}", d.line()));
                }
            }
        }
    }
    println!("bends under outside raised runs driven {driven}");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The older guard stages each bend on cruise at the limit where it starts
/// the truck, which can be under the record's raised number. Drives every
/// flagged bend whose start was more than 5 mph under its record again,
/// on cruise at the record's number, with the same pass rule.
#[test]
#[ignore = "measurement: run by name with --ignored --nocapture"]
fn ledger_bends_at_the_raised_limit() {
    let (_, flags, _) = flagged();
    let mut failures = Vec::new();
    for f in &flags {
        let Some(d) = drive(f, true, None) else {
            continue;
        };
        let under = f.record.mph - d.start_mph;
        println!(
            "GUARD {} bend {:.2} record {:.0} advisory {} | started at {:.0} (under by {under:.0}) | at bend {:.1}",
            f.record.leg(),
            f.bend.start_mi,
            f.record.mph,
            f.bend.advisory_mph,
            d.start_mph,
            d.at_bend
        );
        if under <= 5.0 {
            continue;
        }
        let Some((s, e, total)) = on_route(
            &f.record.a,
            &f.record.b,
            &f.record.a,
            &f.record.b,
            f.bend.start_mi,
            f.bend.end_mi,
        ) else {
            failures.push(format!("not on a route: {}", flagged_line(f)));
            continue;
        };
        let Some(a) = approach(&f.record.a, &f.record.b, s, e, total, f.record.mph) else {
            failures.push(format!("not staged: {}", flagged_line(f)));
            continue;
        };
        println!("AGAIN {}\n    {}", flagged_line(f), a.line());
        if !a.clean() {
            failures.push(format!("{}\n    {}", flagged_line(f), a.line()));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
