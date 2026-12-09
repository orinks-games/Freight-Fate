//! What the game reads over the speed-limit corrections ledger's spans, and
//! the postings the load-time filter keeps on every leg. Measurements, run by
//! name with `--ignored --nocapture`.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use ff_core::data::world::get_world;
use ff_core::data::world_models::Leg;
use ff_core::data::world_parsing::DERIVED_ZONE_PREFIX;
use ff_core::sim::trip_models::posted_sample_at;

use crate::ledger_bends::{ledger, Record};

const KMH_PER_MPH: f64 = 1.609344;

fn leg_of(r: &Record) -> &'static Leg {
    get_world()
        .legs
        .iter()
        .find(|l| l.a == r.a && l.b == r.b && l.detour_for.is_empty())
        .unwrap_or_else(|| panic!("{} is on the map", r.leg()))
}

/// The postings the game keeps near a record's span, for the listing.
fn kept_near(leg: &Leg, from: f64, to: f64) -> String {
    leg.speed_limits()
        .iter()
        .filter(|s| s.at_mi >= from - 2.0 && s.at_mi <= to + 1.0)
        .map(|s| {
            format!(
                "{:.2}:{}",
                s.at_mi,
                s.mph.map_or("gap".to_string(), |m| format!("{:.0}", m))
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether the game reads the record's own limit in the middle of its span.
/// The load-time dwell filter (`dwell_filter_with_signs`) drops a posting too
/// short to last six real seconds at the reference time scale, so a short
/// span can be in the ledger and the map and never be driven.
#[test]
#[ignore = "measurement: run by name with --ignored --nocapture"]
fn ledger_records_the_game_reads() {
    let records = ledger();
    let confirmed = records.iter().filter(|r| r.confirmed).count();
    let mut unread_confirmed = (0, 0.0);
    let (mut unread, mut unread_mi) = (0, 0.0);
    let (mut above, mut below, mut unposted) = (0, 0, 0);
    // Above by under 10, 10 to 19, 20 to 29, 30 or more.
    let mut by = [0usize; 4];
    let mut far_above = Vec::new();
    for r in &records {
        let leg = leg_of(r);
        let mid = (r.from_mi + r.to_mi) / 2.0;
        let Some(sample) = posted_sample_at(leg, mid) else {
            continue;
        };
        let wanted = r.kmh.map_or(r.mph, |kmh| kmh / KMH_PER_MPH);
        if sample.mph.is_some_and(|m| (m - wanted).abs() < 0.5) {
            continue;
        }
        unread += 1;
        unread_mi += r.to_mi - r.from_mi;
        if r.confirmed {
            unread_confirmed.0 += 1;
            unread_confirmed.1 += r.to_mi - r.from_mi;
        }
        let line = format!(
            "line {}{} | {} | {:.2}-{:.2} ({:.2} mi) | ledger {:.0} | game reads {:?} from {:.2} ({}) | kept {}",
            r.line,
            if r.confirmed { " confirmed" } else { "" },
            r.leg(),
            r.from_mi,
            r.to_mi,
            r.to_mi - r.from_mi,
            r.mph,
            sample.mph.map(|m| m.round()),
            sample.at_mi,
            sample.source.split(':').next().unwrap_or(""),
            kept_near(leg, r.from_mi, r.to_mi),
        );
        println!("UNREAD {line}");
        match sample.mph {
            None => unposted += 1,
            Some(m) if m > wanted => {
                above += 1;
                let d = m - wanted;
                by[((d / 10.0).floor() as usize).min(3)] += 1;
                if d >= 9.5 {
                    far_above.push(format!("+{d:.0} {line}"));
                }
            }
            Some(_) => below += 1,
        }
    }
    for l in &far_above {
        println!("ABOVE10 {l}");
    }
    println!(
        "records {}, not read in the game {unread} ({unread_mi:.1} mi): above {above} \
         (under 10: {}, 10-19: {}, 20-29: {}, 30 or more: {}), below {below}, unposted {unposted}",
        records.len(),
        by[0],
        by[1],
        by[2],
        by[3],
    );
    println!(
        "of them confirmed spans: {} ({:.1} mi) of {confirmed} confirmed records",
        unread_confirmed.0, unread_confirmed.1
    );
}

/// Every leg's kept postings, and how many are derived zones. With
/// `FF_KEPT_DUMP=path` set, writes one line per leg (`a:b|detour at:mph:hgv
/// ...`) so two runs can be compared; legs the ledger touches are marked.
#[test]
#[ignore = "measurement: run by name with --ignored --nocapture"]
fn map_kept_postings() {
    let ledger_legs: HashSet<String> = ledger().iter().map(Record::leg).collect();
    let (mut kept, mut derived) = (0usize, 0usize);
    let mut derived_by_leg: HashMap<String, usize> = HashMap::new();
    let mut dump = String::new();
    for leg in &get_world().legs {
        let id = format!("{}:{}", leg.a, leg.b);
        let rows = leg.speed_limits();
        kept += rows.len();
        for s in rows {
            if s.source.starts_with(DERIVED_ZONE_PREFIX) {
                derived += 1;
                *derived_by_leg.entry(id.clone()).or_default() += 1;
                println!("DERIVED {id} {:.2} {:?} | {}", s.at_mi, s.mph, s.source);
            }
        }
        let mark = if ledger_legs.contains(&id) { "L" } else { "-" };
        let _ = write!(dump, "{mark} {id}|{}", leg.detour_for);
        for s in rows {
            let _ = write!(
                dump,
                " {:.3}:{}:{}",
                s.at_mi,
                s.mph.map_or("gap".to_string(), |m| format!("{m:.2}")),
                u8::from(s.hgv)
            );
        }
        dump.push('\n');
    }
    if let Ok(path) = std::env::var("FF_KEPT_DUMP") {
        std::fs::write(&path, dump).expect("write the dump");
    }
    println!(
        "legs {}, kept postings {kept}, derived zones {derived} on {} legs ({:.4} of kept)",
        get_world().legs.len(),
        derived_by_leg.len(),
        derived as f64 / kept.max(1) as f64
    );
}

/// The baseline's open-road measure (`sim_limit_baseline`: more than 10
/// miles from both ends, 0.1-mile steps, `corridor_limit_at` under 49) per
/// leg, for the legs whose kept postings a change moved. Every leg, or the
/// `a:b` ids in `FF_LEGS` (comma separated).
#[test]
#[ignore = "measurement: run by name with --ignored --nocapture"]
fn open_road_low_miles_by_leg() {
    use ff_core::sim::trip_models::highway_class;
    let only: Option<HashSet<String>> = std::env::var("FF_LEGS")
        .ok()
        .map(|v| v.split(',').map(str::to_string).collect());
    for leg in &get_world().legs {
        let id = format!("{}:{}", leg.a, leg.b);
        if leg.a == leg.b || only.as_ref().is_some_and(|o| !o.contains(&id)) {
            continue;
        }
        let Some(trip) = crate::ledger_bends::leg_trip(&leg.a, &leg.b) else {
            continue;
        };
        let total = trip.total_miles();
        let (mut low, mut m) = (0.0, 10.05);
        while m < total - 10.0 {
            if trip.corridor_limit_at(m) < 49.0 {
                low += 0.1;
            }
            m += 0.1;
        }
        println!("LOW {id} | {} | {low:.1}", highway_class(&leg.highway));
    }
}

/// Drive one leg from `from_mi` to `to_mi` (leg miles) the way the ledger
/// bend drives do: 20 t loaded, the All assists preset, cruise at the limit
/// where the drive starts, Standard pace (time scale 20), Facility streets
/// off, work zones in the window removed. Prints the limit and speed every
/// quarter mile and every line spoken, with the real second, mile, channel
/// and whether it interrupted.
fn town_drive(a: &str, b: &str, from_mi: f64, to_mi: f64) {
    use crate::ledger_bends::leg_offset;
    use crate::states_driving_decel_lane::frame;
    use ff_core::sim::trip_models::MPH_PER_MPS;
    use freight_fate::playtest::harness::PlaytestHarness;
    use freight_fate::playtest::road::{Hit, RoadOptions};

    const FRAMES_PER_S: f64 = 30.0;
    let (offset, total) = leg_offset(a, b).expect("the route runs the leg");
    let opts = RoadOptions {
        origin: Some(a.to_string()),
        destination: Some(b.to_string()),
        seed: Some(7),
        trip_seed: Some(7),
        cargo: 20.0,
        cargo_type: "general".to_string(),
        lead: Some(0.0),
        cruise: 0.0,
        speed: 0.0,
        sandbox: false,
        assists: Some("all".to_string()),
        curve_assist: Some(true),
        ..Default::default()
    };
    let hit = Hit {
        origin: a.to_string(),
        destination: b.to_string(),
        at_mi: offset + from_mi,
        total_mi: total,
        magnitude: 0.0,
        run_mi: 0.0,
        limit_mph: 0.0,
        label: "town drive".to_string(),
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
    let end = offset + to_mi;
    let start = harness.with_drive(|d, ctx| {
        d.trip
            .zones
            .retain(|z| z.end_mi < offset + from_mi - 1.0 || z.start_mi > end + 1.0);
        d.trip.time_scale = 20.0;
        let start = d.trip.position_mi;
        let limit = d.trip.speed_limit_at(start).0;
        d.truck_mut().velocity_mps = limit / MPH_PER_MPS;
        d.engage_cruise(ctx, limit, false);
        start
    });
    println!(
        "DRIVE {a} -> {b}, leg miles {from_mi} to {to_mi} (route offset {offset:.2}), start {:.2}",
        start - offset
    );
    harness.clear_speech();
    let mut said = 0;
    let mut next_sample = from_mi;
    let mut frames = 0usize;
    while frames < 30 * 60 * 30 {
        frame(&mut harness);
        frames += 1;
        if !harness.has_drive() {
            println!("  the drive ended at frame {frames}");
            break;
        }
        let (m, limit, mph, cruise) = harness.with_drive(|d, _| {
            let m = d.trip.position_mi;
            (
                m - offset,
                d.trip.speed_limit_at(m).0,
                d.truck().speed_mph(),
                (
                    d.cruise_mph.map(f64::round),
                    d.cruise_held_mph.map(f64::round),
                ),
            )
        });
        let spoken = harness.spoken();
        for e in &spoken[said..] {
            println!(
                "  SAY {:>6.1}s mile {m:.2} [{}{}] {}",
                frames as f64 / FRAMES_PER_S,
                e.channel.tag(),
                if e.interrupt { ", interrupts" } else { "" },
                e.text
            );
        }
        said = spoken.len();
        if m >= next_sample {
            println!(
                "  AT {:>6.1}s mile {m:.2} limit {limit:.0} speed {mph:.1} cruise set/held {cruise:?}",
                frames as f64 / FRAMES_PER_S
            );
            next_sample += 0.25;
        }
        if m >= to_mi {
            break;
        }
    }
    let (damage, cargo) =
        harness.read_drive(|d| (d.truck().damage_pct, d.truck().cargo_damage_pct));
    println!("  END damage {damage:.2} cargo {cargo:.2}");
}

/// The town drives of briefs 8 and 8b, through the towns the agency zones
/// serve: Hamilton, La Crosse, and China on I-10.
#[test]
#[ignore = "measurement: run by name with --ignored --nocapture"]
fn ledger_town_drives() {
    town_drive("lampasas_tx_us", "stephenville_tx_us", 38.0, 47.0);
    town_drive("great_bend_ks_us", "hays_ks_us", 30.0, 41.0);
    town_drive("new_orleans_la_us", "houston_tx_us", 272.0, 280.0);
}
