//! A measurement, not a check: every town run on the map, written as a
//! table for the passed-town hold (brief 13, step 1).
//!
//! A town run is a run of consecutive limits at or under the town speed
//! (45 mph, `LIMIT_PLACE_TOWN_MPH`; under 70 km/h in Canada, the line
//! `through_town::CANADA_STREET_KMH` draws) with a limit of 50 mph or more
//! (70 km/h or more in Canada) on both sides. The limits are the ones the
//! game plays: every leg driven alone as a one-leg trip from its A city to
//! its B city, loaded, at the default trip options (Standard pacing, seed
//! 1), read with `Trip::corridor_limit_at` every 0.05 mile. That is after
//! the loader's folds, the town ends, the through-town windows and the
//! held stray postings, and before work zones (seeded per trip).
//!
//! Run it with
//! `FF_TOWN_RUNS_TSV=/path/runs.tsv cargo test -p ff-core --test it
//! sim_town_runs_inventory -- --ignored --nocapture`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::Arc;

use ff_core::data::curves::RouteCurve;
use ff_core::data::world_constants::LIMIT_PLACE_TOWN_MPH;
use ff_core::data::world_models::Route;
use ff_core::sim::limit_gaps::in_canada_at;
use ff_core::sim::stray_posting::{bend_governs, BendSpan, LowRun};
use ff_core::sim::through_town::{ThroughTownKind, CANADA_STREET_KMH, THROUGH_TOWN_STEP_MI};
use ff_core::sim::town_limits::TOWN_BEND_MAX_ADVISORY_MPH;
use ff_core::sim::town_pass::real_seconds_inside;
use ff_core::sim::trip::{TownRunJudged, Trip, TripOptions};
use ff_core::sim::trip_models::{highway_class, VILLAGE_PASS_OFF_MI};
use ff_core::sim::vehicle::{TruckState, KG_PER_TON};
use ff_core::units::MILES_TO_KM;

use crate::sim_support::*;

/// A neighbour at or over this, in the United States, is highway.
const HIGHWAY_MPH: f64 = 50.0;
/// How near a pin must be to count as the run's town.
const PIN_NEAR_MI: f64 = 1.0;
const PIN_CATEGORIES: &[&str] = &["village", "town", "city", "hamlet"];

fn loaded_trip(route: Route) -> Trip {
    let mut truck = TruckState::default();
    truck.transmission.automatic = true;
    truck.trailer_attached = true;
    truck.cargo_kg = 20.0 * KG_PER_TON;
    truck.start_engine();
    let mut trip = Trip::new(
        route,
        truck,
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

#[derive(Clone, Copy, PartialEq)]
enum Class {
    Town,
    Highway,
    /// Between the two lines (46 to 49 mph): neither.
    Between,
}

fn classify(mph: f64, canada: bool) -> Class {
    let line = CANADA_STREET_KMH / MILES_TO_KM - 1e-6;
    if canada {
        if mph < line {
            Class::Town
        } else {
            Class::Highway
        }
    } else if mph <= LIMIT_PLACE_TOWN_MPH + 1e-9 {
        Class::Town
    } else if mph >= HIGHWAY_MPH - 1e-9 {
        Class::Highway
    } else {
        Class::Between
    }
}

fn spoken(mph: f64, canada: bool) -> String {
    if canada {
        format!("{:.0}kmh", mph * MILES_TO_KM)
    } else {
        format!("{mph:.0}")
    }
}

fn is_town_bend(c: &RouteCurve) -> bool {
    c.connector || c.advisory_mph <= TOWN_BEND_MAX_ADVISORY_MPH
}

const HEADER: &str = "leg\thighway\tclass\tcountry\tstate\tfrom_mi\tto_mi\tlength_mi\t\
lowest\tpostings\tbefore\tafter\theld\tfrom_leg_start_mi\tto_leg_end_mi\tin_town_end\t\
pin\tpin_category\tpin_dist_mi\tpin_off_mi\tpin_scheduled\tpin_explains_limit_today\t\
place_checkpoint\tbends_inside\ttown_bends_inside\tmin_bend_safe_inside\t\
governing_bends\tmin_bend_safe_governing\tbend_capped\tcap_mph\tcap_not_above_posting\t\
window\treal_s_10\treal_s_20\tverdict_10\tverdict_20\tgap_to_next_run_mi";

#[test]
#[ignore = "a measurement over every leg of the map; writes FF_TOWN_RUNS_TSV"]
fn sim_town_runs_inventory() {
    let w = world();
    let mut out = String::from(HEADER);
    out.push('\n');
    let mut excluded: BTreeMap<&str, usize> = BTreeMap::new();
    let mut verdicts: BTreeMap<String, usize> = BTreeMap::new();
    let mut held_mi: BTreeMap<i32, f64> = BTreeMap::new();
    let (mut legs, mut miles, mut town_miles) = (0usize, 0.0_f64, 0.0_f64);
    let step = THROUGH_TOWN_STEP_MI;
    for leg in &w.legs {
        if leg.a == leg.b {
            continue;
        }
        legs += 1;
        let route = Route::new(vec![leg.a.clone(), leg.b.clone()], vec![Arc::clone(leg)]);
        let trip = loaded_trip(route);
        let total = trip.total_miles();
        miles += total;
        let n = (total / step).floor() as usize;
        let at: Vec<f64> = (0..=n).map(|k| (k as f64 * step).min(total)).collect();
        let canada: Vec<bool> = at.iter().map(|m| in_canada_at(leg, *m)).collect();
        let limit: Vec<f64> = at.iter().map(|m| trip.corridor_limit_at(*m)).collect();
        let class: Vec<Class> = (0..at.len())
            .map(|k| classify(limit[k], canada[k]))
            .collect();
        town_miles += class.iter().filter(|c| **c == Class::Town).count() as f64 * step;
        // Runs of town samples, as index spans.
        let mut spans: Vec<(usize, usize)> = Vec::new();
        let mut k = 0;
        while k < class.len() {
            if class[k] == Class::Town {
                let a = k;
                while k + 1 < class.len() && class[k + 1] == Class::Town {
                    k += 1;
                }
                spans.push((a, k));
            }
            k += 1;
        }
        let judged_10 = trip.judge_town_runs(&trip.through_towns, 10.0);
        let judged_20 = trip.judge_town_runs(&trip.through_towns, 20.0);
        for (scale, judged) in [(10, &judged_10), (20, &judged_20)] {
            for j in judged {
                *verdicts
                    .entry(format!("{scale}x {:?}", j.verdict))
                    .or_default() += 1;
                *held_mi.entry(scale).or_default() +=
                    j.held.iter().map(|(a, b)| b - a).sum::<f64>();
            }
        }
        let mut rows: Vec<(f64, f64, String)> = Vec::new();
        for (a, b) in spans {
            if a == 0 || b + 1 >= at.len() {
                *excluded.entry("touches a leg end").or_default() += 1;
                continue;
            }
            let (before, after) = (limit[a - 1], limit[b + 1]);
            if class[a - 1] != Class::Highway || class[b + 1] != Class::Highway {
                *excluded.entry("a neighbour between 45 and 50").or_default() += 1;
                continue;
            }
            let from = at[a] - step / 2.0;
            let to = at[b] + step / 2.0;
            let mid = (from + to) / 2.0;
            let ca = canada[(a + b) / 2];
            let lowest = limit[a..=b].iter().copied().fold(f64::INFINITY, f64::min);
            let mut postings: Vec<String> = Vec::new();
            for mph in &limit[a..=b] {
                let s = spoken(*mph, ca);
                if postings.last() != Some(&s) {
                    postings.push(s);
                }
            }
            let held = before.min(after);
            // Town ends: in A-to-B leg offsets, which are route miles here.
            let ends = trip.town_ends.first();
            let in_end = |s: Option<&ff_core::sim::town_limits::TownStretch>| {
                s.is_some_and(|s| s.from_mi <= to && s.to_mi >= from)
            };
            let in_town_end = match ends {
                Some(e) if in_end(e.start.as_ref()) => "start",
                Some(e) if in_end(e.end.as_ref()) => "end",
                _ => "",
            };
            // The nearest place pin inside the run or within a mile.
            let pin = leg
                .landmarks()
                .iter()
                .filter(|l| PIN_CATEGORIES.contains(&l.category.as_str()))
                .filter(|l| l.applies_to_direction(true))
                .map(|l| {
                    let d = if l.at_mi < from {
                        from - l.at_mi
                    } else if l.at_mi > to {
                        l.at_mi - to
                    } else {
                        0.0
                    };
                    (d, l)
                })
                .filter(|(d, _)| *d <= PIN_NEAR_MI)
                .min_by(|x, y| x.0.total_cmp(&y.0).then(x.1.off_mi.total_cmp(&y.1.off_mi)));
            let (pin_name, pin_cat, pin_d, pin_off, scheduled, explains) = match pin {
                Some((d, l)) => {
                    let callout = trip.landmarks.iter().find(|c| {
                        c.category == l.category
                            && c.place == l.name
                            && (c.at_mi - l.at_mi).abs() < 0.01
                    });
                    (
                        l.name.clone(),
                        l.category.clone(),
                        format!("{d:.2}"),
                        format!("{:.2}", l.off_mi),
                        if l.off_mi > VILLAGE_PASS_OFF_MI {
                            "off_road"
                        } else if callout.is_some() {
                            "yes"
                        } else {
                            "thinned"
                        },
                        callout.is_some_and(|c| c.explains_limit).to_string(),
                    )
                }
                None => Default::default(),
            };
            let place_checkpoint = leg
                .checkpoints()
                .iter()
                .filter(|c| c.checkpoint_type == "place")
                .filter(|c| c.at_mi >= from - PIN_NEAR_MI && c.at_mi <= to + PIN_NEAR_MI)
                .map(|c| c.name.clone())
                .next()
                .unwrap_or_default();
            // Bends as the road has them, judged by the stray hold's rule.
            let inside: Vec<&RouteCurve> = trip
                .curves
                .iter()
                .filter(|c| c.start_mi.max(c.end_mi) >= from && c.start_mi.min(c.end_mi) <= to)
                .collect();
            let min_inside = inside
                .iter()
                .map(|c| trip.stray_bend_safe_mph(c))
                .fold(f64::INFINITY, f64::min);
            let run = LowRun {
                from_mi: from,
                to_mi: to,
                lowest_mph: lowest,
                held: Some((held, from)),
            };
            let governing: Vec<f64> = trip
                .curves
                .iter()
                .filter_map(|c| {
                    let safe = trip.stray_bend_safe_mph(c);
                    let span = BendSpan {
                        from_mi: c.start_mi.min(c.end_mi),
                        to_mi: c.start_mi.max(c.end_mi),
                        safe_mph: safe,
                    };
                    bend_governs(&span, &run, held).then_some(safe)
                })
                .collect();
            let min_gov = governing.iter().copied().fold(f64::INFINITY, f64::min);
            let capped = min_gov < held;
            let cap = if capped { min_gov.max(lowest) } else { held };
            let window: Vec<&str> = trip
                .through_towns
                .iter()
                .filter(|t| t.overlaps(from, to))
                .map(|t| match t.kind {
                    ThroughTownKind::Passed => "passed",
                    ThroughTownKind::Arrival => "arrival",
                    ThroughTownKind::StrayPosting => "stray",
                    ThroughTownKind::PassedTown => "passed_town",
                })
                .collect();
            let fmt_inf = |x: f64| {
                if x.is_finite() {
                    format!("{x:.1}")
                } else {
                    String::new()
                }
            };
            let real_s =
                |scale: f64| real_seconds_inside(from, to, scale, &|m| trip.corridor_limit_at(m));
            let verdict = |judged: &[TownRunJudged]| {
                judged
                    .iter()
                    .find(|j| j.run.from_mi <= to && j.run.to_mi >= from)
                    .map_or("none".to_string(), |j| format!("{:?}", j.verdict))
            };
            let mut row = String::new();
            write!(
                row,
                "{}:{}\t{}\t{}\t{}\t{}\t{from:.2}\t{to:.2}\t{:.2}\t{}\t{}\t{}\t{}\t{}\t{from:.2}\t{:.2}\t{in_town_end}\t\
                 {pin_name}\t{pin_cat}\t{pin_d}\t{pin_off}\t{scheduled}\t{explains}\t{place_checkpoint}\t\
                 {}\t{}\t{}\t{}\t{}\t{capped}\t{}\t{}\t{}\t{:.1}\t{:.1}\t{}\t{}",
                leg.a,
                leg.b,
                leg.highway,
                highway_class(&leg.highway),
                if ca { "CA" } else { "US" },
                trip.state_at(Some(mid)),
                to - from,
                spoken(lowest, ca),
                postings.join(" "),
                spoken(before, ca),
                spoken(after, ca),
                spoken(held, ca),
                total - to,
                inside.len(),
                inside.iter().filter(|c| is_town_bend(c)).count(),
                fmt_inf(min_inside),
                governing.len(),
                fmt_inf(min_gov),
                fmt_inf(cap),
                capped && min_gov <= lowest,
                window.join(","),
                real_s(10.0),
                real_s(20.0),
                verdict(&judged_10),
                verdict(&judged_20),
            )
            .expect("write");
            rows.push((from, to, row));
        }
        for (i, (_, to, row)) in rows.iter().enumerate() {
            let gap = rows
                .get(i + 1)
                .map(|next| format!("{:.2}", next.0 - to))
                .unwrap_or_default();
            out.push_str(row);
            out.push('\t');
            out.push_str(&gap);
            out.push('\n');
        }
    }
    let path = std::env::var("FF_TOWN_RUNS_TSV").unwrap_or_else(|_| {
        std::env::temp_dir()
            .join("town-runs.tsv")
            .display()
            .to_string()
    });
    std::fs::write(&path, &out).expect("write the table");
    println!(
        "{legs} legs, {miles:.0} route miles, {town_miles:.1} miles played at a town limit; \
         runs left out: {excluded:?}; table: {path}"
    );
    println!("the game's judgement of the town runs inside a leg: {verdicts:?}");
    println!("miles held: {held_mi:?}");
}
