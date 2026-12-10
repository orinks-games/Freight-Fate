//! `ca-traffic`: how busy the road is along each Canadian leg
//! (`corridor.traffic_aadt`), from the provinces' own count tables.
//!
//! HPMS stops at the border, so `hpms-traffic` leaves every leg touching
//! Canada without counts and the game falls back on its road-class
//! estimate. This reads the provinces that publish counts a road can be
//! matched to (see [`sources`]) and writes the same rows `hpms-traffic`
//! does (`at_mi`, `aadt`, `lanes`, `source`), so the game reads them the
//! same way. A cross-border leg reads its US side from HPMS in the same
//! pass. The leg's top-level `lanes` is left alone: that is the leg-level
//! lane rule's to set.
//!
//! A leg no table reaches keeps the estimate, and the run says so loudly,
//! per province, as a read share of Canadian miles; the same shares go in
//! `meta.ca_traffic_bake`.
//!
//! ```text
//! cargo tools ca-traffic [--only from:to;...] [--refresh] [--write]
//! ```

pub mod matching;
pub mod sources;

use std::collections::{BTreeMap, BTreeSet};

use matching::{assemble, leg_routes, Agency, Count, Vote};

use crate::cli::{Args, Spec};
use crate::pyjson::{Object, Value};
use crate::util::Result;
use crate::world::layers::hpms::{today, Client};
use crate::world::layers::{corridor_mut, highway, leg_id, leg_miles, Only, Route, Run};

/// Miles of a leg that may lie in a province no table reached before the
/// leg is left to the estimate (a border approach, a bridge end).
pub const UNREAD_TOLERANCE_MI: f64 = 10.0;

const USAGE: &str = "usage: ca-traffic [--only from:to;from:to] [--refresh] [--write]";

/// A province that publishes no placeable table, and why, for the report.
pub const UNREAD: &[(&str, &str)] = &[
    (
        "British Columbia",
        "Traffic Data Program has no open licence (DataBC: access only)",
    ),
    (
        "Alberta",
        "tables name sections by place, no geometry; public map layers empty",
    ),
    ("Saskatchewan", "PDF traffic volume map only"),
    ("Manitoba", "PDF traffic reports only"),
    ("Nova Scotia", "table names sections by place, no geometry"),
    ("Yukon", "no count table published"),
    (
        "Northwest Territories",
        "counters keyed to highway kilometres, no coordinates",
    ),
];

/// A count's bounding box, padded, for the per-leg prefilter.
fn bbox(count: &Count) -> (f64, f64, f64, f64) {
    let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for &(lat, lon) in &count.vertices {
        b = (b.0.min(lat), b.1.min(lon), b.2.max(lat), b.3.max(lon));
    }
    b
}

fn overlaps(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64), pad: f64) -> bool {
    a.0 - pad <= b.2 && b.0 <= a.2 + pad && a.1 - pad <= b.3 && b.1 <= a.3 + pad
}

/// Lanes each way at a leg mile from the leg's own lane record
/// (`corridor.lane_segments`, totals as OpenStreetMap tags them: a oneway
/// carriageway's count is its own direction, a two-way road's is split),
/// else the leg's top-level `lanes`.
fn lanes_at(leg: &Value, mile: f64) -> i64 {
    let fallback = leg.get("lanes").and_then(Value::as_i64).unwrap_or(1).max(1);
    let mut per_dir: Vec<i64> = leg
        .get("corridor")
        .and_then(|c| c.get("lane_segments"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|s| {
            let start = s.get("start_mi").and_then(Value::as_f64).unwrap_or(-1.0);
            let end = s.get("end_mi").and_then(Value::as_f64).unwrap_or(-1.0);
            end >= mile - matching::WINDOW_MI && start <= mile + matching::WINDOW_MI
        })
        .filter_map(|s| {
            let lanes = s.get("lanes").and_then(Value::as_i64)?;
            let oneway = s
                .get("oneway")
                .is_some_and(|v| matches!(v, Value::Bool(true)));
            Some(if oneway { lanes } else { (lanes / 2).max(1) })
        })
        .collect();
    if per_dir.is_empty() {
        return fallback;
    }
    per_dir.sort_unstable();
    per_dir[per_dir.len() / 2]
}

/// "2019", or "2021 to 2025" when the votes span years.
fn years_of(votes: &[&Vote]) -> String {
    let years: BTreeSet<i32> = votes.iter().map(|v| v.year).collect();
    match (years.first(), years.last()) {
        (Some(a), Some(b)) if a == b => a.to_string(),
        (Some(a), Some(b)) => format!("{a} to {b}"),
        _ => String::new(),
    }
}

/// Read and assumed Canadian miles per province.
#[derive(Default)]
struct Tally {
    read: f64,
    assumed: f64,
}

pub fn main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &["only"],
            flags: &["write", "refresh"],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let only = Only::parse(&args);
    let refresh = args.flag("refresh");
    let accessed = today();

    println!("Reading the provincial count tables...");
    let mut counts: Vec<Count> = Vec::new();
    for (name, read) in [
        (
            "Ontario (MTO)",
            sources::ontario as fn(bool) -> Result<Vec<Count>>,
        ),
        ("Quebec (MTMD)", sources::quebec),
        ("New Brunswick (DTI)", sources::new_brunswick),
        ("Prince Edward Island", sources::pei),
    ] {
        let got = read(refresh)?;
        println!("  {name}: {} counts", got.len());
        counts.extend(got);
    }
    let boxes: Vec<_> = counts.iter().map(bbox).collect();
    let hpms = Client::new(refresh);

    let mut run = Run::load()?;
    let archive = std::mem::take(&mut run.archive);
    let world = run.world.clone();
    let mut tally: BTreeMap<String, Tally> = BTreeMap::new();
    let (mut changed, mut same, mut none, mut no_archive) = (0, 0, 0, 0);
    for leg in run.legs_mut()?.iter_mut() {
        let id = leg_id(leg);
        if !only.wants(&id) || !crate::world::country::leg_touches(&world, leg, "CA") {
            continue;
        }
        let Some(line) = archive.get(&id) else {
            no_archive += 1;
            continue;
        };
        let miles = leg_miles(leg);
        let route = Route::new(line, miles);
        let b = route.bounds();
        let mut near: Vec<Count> = counts
            .iter()
            .zip(&boxes)
            .filter(|(_, cb)| overlaps(b, **cb, 0.05))
            .map(|(c, _)| c.clone())
            .collect();
        if crate::world::country::leg_touches(&world, leg, "US") {
            match sources::hpms_along(&hpms, &route) {
                Ok(us) => near.extend(us),
                Err(e) => println!("  {id}: US side not read, {e}"),
            }
        }
        let label = highway(leg);
        let routes = leg_routes(&label);
        let votes = matching::votes(&near, &route, routes.as_ref());
        let divided = matches!(leg.get("divided"), Some(Value::Bool(true)));
        let profile = assemble(&votes, miles, divided, |m| lanes_at(leg, m));

        // Province miles, read where the province's own table voted here.
        // A leg with more than a few miles in a province no table reached
        // is left to the estimate whole: a step profile holds its nearest
        // value across a gap, so a US or neighbouring province's count
        // would stand in for those miles unlabelled.
        let voted: BTreeSet<&str> = votes.iter().map(|v| v.agency.region()).collect();
        let unread_mi: f64 = leg
            .get("corridor")
            .and_then(|c| c.get("state_miles"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|p| {
                let state = p.get("state").map(Value::py_str).unwrap_or_default();
                is_province(&state) && !voted.contains(state.as_str())
            })
            .filter_map(|p| p.get("miles").and_then(Value::as_f64))
            .sum();
        let profile = if unread_mi > UNREAD_TOLERANCE_MI {
            Vec::new()
        } else {
            profile
        };
        for part in leg
            .get("corridor")
            .and_then(|c| c.get("state_miles"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let state = part.get("state").map(Value::py_str).unwrap_or_default();
            if !is_province(&state) {
                continue;
            }
            let m = part.get("miles").and_then(Value::as_f64).unwrap_or(0.0);
            let t = tally.entry(state.clone()).or_default();
            if voted.contains(state.as_str()) && !profile.is_empty() {
                t.read += m;
            } else {
                t.assumed += m;
            }
        }
        if profile.is_empty() {
            none += 1;
            continue;
        }
        if only.is_some() {
            let steps: Vec<String> = profile
                .iter()
                .map(|s| format!("{}:{}/{}", s.at_mi, s.aadt, s.lanes))
                .collect();
            println!("  {id} ({label}): {}", steps.join(" "));
        }
        let rows = Value::Array(
            profile
                .iter()
                .map(|s| {
                    let window: Vec<&Vote> = votes
                        .iter()
                        .filter(|v| (v.at_mi - s.at_mi).abs() <= matching::WINDOW_MI)
                        .collect();
                    let agency = dominant(&window).unwrap_or(Agency::Hpms);
                    let mine: Vec<&Vote> = window
                        .iter()
                        .copied()
                        .filter(|v| v.agency == agency)
                        .collect();
                    let note = sources::source(agency, &years_of(&mine), &accessed);
                    Value::Object(crate::pyobj! {
                        "at_mi" => s.at_mi,
                        "aadt" => s.aadt,
                        "lanes" => s.lanes,
                        "source" => note.as_str(),
                    })
                })
                .collect(),
        );
        let corridor = corridor_mut(leg)?;
        if corridor
            .get("traffic_aadt")
            .is_some_and(|old| same_but_dates(old, &rows))
        {
            // Same counts read on another day: keep the row and its date,
            // so a re-run moves "Accessed" only where a count moved.
            same += 1;
        } else {
            changed += 1;
            corridor.insert("traffic_aadt", rows);
        }
    }
    run.archive = archive;
    println!(
        "{changed} legs changed, {same} the same, {none} with no count on the road kept as \
         they were, {no_archive} with no archived road kept."
    );
    report(&tally, &mut run.world, &accessed, !only.is_some());
    run.finish(args.flag("write"))
}

/// True when two values differ at most in the dates an "Accessed
/// YYYY-MM-DD" names inside their strings.
fn same_but_dates(old: &Value, new: &Value) -> bool {
    undated(old) == undated(new)
}

fn undated(v: &Value) -> Value {
    static DATE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let date = DATE
        .get_or_init(|| regex::Regex::new(r"Accessed \d{4}-\d{2}-\d{2}").expect("date pattern"));
    match v {
        Value::Str(s) => Value::Str(date.replace_all(s, "Accessed").into_owned()),
        Value::Array(a) => Value::Array(a.iter().map(undated).collect()),
        Value::Object(o) => Value::Object(Object(
            o.0.iter().map(|(k, x)| (k.clone(), undated(x))).collect(),
        )),
        other => other.clone(),
    }
}

/// The agency with the most votes in a window.
fn dominant(votes: &[&Vote]) -> Option<Agency> {
    let mut n: BTreeMap<Agency, usize> = BTreeMap::new();
    for v in votes {
        *n.entry(v.agency).or_default() += 1;
    }
    n.into_iter().max_by_key(|(_, c)| *c).map(|(a, _)| a)
}

/// Canada's provinces and territories, as `state_miles` names them.
pub fn is_province(name: &str) -> bool {
    [
        "Alberta",
        "British Columbia",
        "Manitoba",
        "New Brunswick",
        "Newfoundland and Labrador",
        "Northwest Territories",
        "Nova Scotia",
        "Nunavut",
        "Ontario",
        "Prince Edward Island",
        "Quebec",
        "Saskatchewan",
        "Yukon",
    ]
    .contains(&name)
}

/// Print the read share per province, loudly where it is mostly assumed,
/// and keep it in `meta.ca_traffic_bake`.
fn report(tally: &BTreeMap<String, Tally>, world: &mut Object, accessed: &str, whole_map: bool) {
    println!("Canadian miles by province: read from a provincial table / assumed (road class):");
    let mut provinces = Object::new();
    let (mut read, mut total) = (0.0, 0.0);
    for (province, t) in tally {
        let all = t.read + t.assumed;
        let share = if all > 0.0 { t.read / all } else { 0.0 };
        read += t.read;
        total += all;
        let why = UNREAD
            .iter()
            .find(|(p, _)| p == province)
            .map(|(_, w)| format!(" ({w})"))
            .unwrap_or_default();
        let loud = if share < 0.5 { "  MOSTLY ASSUMED" } else { "" };
        println!(
            "  {province}: {:.0} read / {:.0} assumed, {:.0}% read{loud}{why}",
            t.read,
            t.assumed,
            share * 100.0
        );
        provinces.insert(
            province.clone(),
            Value::Object(crate::pyobj! {
                "read_mi" => crate::world::layers::round(t.read, 1),
                "assumed_mi" => crate::world::layers::round(t.assumed, 1),
            }),
        );
    }
    let share = if total > 0.0 { read / total } else { 0.0 };
    println!(
        "  Canada: {:.0}% of {:.0} miles read; the rest ASSUMES the game's road-class volume.",
        share * 100.0,
        total
    );
    let unchanged = world.get("ca_traffic_bake").is_some_and(|old| {
        let fresh = Value::Object(crate::pyobj! {
            "read_share" => crate::world::layers::round(share, 3),
            "provinces" => Value::Object(provinces.clone()),
        });
        let kept = Value::Object(crate::pyobj! {
            "read_share" => old.get("read_share").cloned().unwrap_or(Value::Null),
            "provinces" => old.get("provinces").cloned().unwrap_or(Value::Null),
        });
        fresh == kept
    });
    if whole_map && total > 0.0 && !unchanged {
        world.insert(
            "ca_traffic_bake",
            Value::Object(crate::pyobj! {
                "kind" => "read where a province publishes a placeable count table, assumed elsewhere",
                "read_share" => crate::world::layers::round(share, 3),
                "provinces" => Value::Object(provinces),
                "accessed" => accessed,
            }),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(aadt: i64, date: &str) -> Value {
        Value::Array(vec![Value::Object(crate::pyobj! {
            "at_mi" => 0.0,
            "aadt" => aadt,
            "lanes" => 1_i64,
            "source" => format!("Read: a provincial table. Accessed {date}: https://example.org").as_str(),
        })])
    }

    #[test]
    fn the_same_counts_on_a_later_day_change_nothing() {
        assert!(same_but_dates(
            &rows(5000, "2026-12-09"),
            &rows(5000, "2026-12-10")
        ));
    }

    #[test]
    fn a_changed_count_rewrites_the_row_with_its_new_date() {
        assert!(!same_but_dates(
            &rows(5000, "2026-12-09"),
            &rows(5500, "2026-12-10")
        ));
    }
}
