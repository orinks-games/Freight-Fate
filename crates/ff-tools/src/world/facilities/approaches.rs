//! `facility-approaches`: the rows of `facility_approaches.json`.
//!
//! One row per facility that has both an endpoint row (`facility-endpoints`)
//! and a local approach row (`local-approaches`): a street chain where a
//! router found one, otherwise a labelled fallback that says why. With an
//! extract (`--pbf`) and without `--no-route`, the streets are routed over
//! the extract's roads (`osm_router.rs`), which needs the town boundaries
//! (Canada: `--statcan DIR`, see `town.rs`; the United States: `--census
//! DIR`, see `town_census.rs`); otherwise every row of a run is a fallback.
//!
//! cargo tools facility-approaches --country CA|US [--province ON;QC] [--city KEY;KEY]
//!     [--pbf FILE] [--statcan DIR] [--census DIR] [--extract-date YYYY-MM-DD]
//!     [--max-route-mi 18]
//!     [--only-ids ID;ID] [--no-route] [--output FILE] [--write]
//!
//! A dry run by default. Only the rows of the selected cities (and ids) are
//! rebuilt; every other row is kept untouched, a prior chain is never lost to
//! a failed re-route, and the coverage is recomputed over the whole file.

use std::collections::{BTreeSet, HashMap};

use ff_core::data::world::World;

use super::approaches_coverage::{approach_coverage, coverage_keeping_other_passes};
use super::approaches_merge::{merge_existing, shared_turn_level_guard, FreshRow};
pub use super::approaches_record::{
    approach_record, build_targets, routed_approach_miles, type_eligible, ApproachTarget, NoRouter,
    RouteFailure, RouteOutcome, Router, MAX_ROUTE_MI,
};
use super::chain_match::legacy_chains;
use super::clip::read_object_tags;
use super::common::{self, run_key, Selection};
use super::endpoints::{source_record, split_list, str_values};
use super::endpoints_curated::placed_by_name;
use super::osm_router::{OsmRouter, RouterInputs};
use super::screen::{screen_endpoint, BORDER_REFUSAL, MATCHER_REFUSAL, STATE_LINE_REFUSAL};
use super::street_chain::{exit_terminals, LimitTable};
use super::street_cost::street_choice_sources;
use super::town::{StatCanCentres, TownJudge};
use super::town_census::{self, CensusTowns};
use crate::cli::{Args, Spec};
use crate::pyjson::{self, Object, Options, Value};
use crate::pyobj;
use crate::util::{self, Result};
use crate::world::osm::pbf::extract_date;

const USAGE: &str = "usage: facility-approaches --country CA|US [--province ON;QC] [--city KEY;KEY] \
                     [--pbf FILE] [--statcan DIR] [--census DIR] [--max-route-mi 18] [--only-ids ID;ID] [--no-route] [--endpoints FILE] \
                     [--local-approaches FILE] [--output FILE] [--accessed DATE] [--write]";

const FAMILY: &str = "OpenStreetMap local Geofabrik extracts plus checked-in facility endpoints";
const SOURCE_POLICY: &str = "Build-time only; runtime reads this compact checked-in file.";
const ROAD_POLICY: &str = "Only source-backed endpoints in the bounded state/type batch are \
    eligible for snapped road and turn geometry. Other facilities keep explicit fallback \
    metadata.";
const GATE_POLICY: &str = "No gate, yard, dock, driveway, or private entrance is claimed unless \
    future source data explicitly proves it.";

/// The `sources` entry of one province: the extract it was read from, with
/// the extract's date. With several extracts we cannot know which holds the
/// province, so every path is recorded.
pub fn approach_source(state: &str, pbfs: &[std::path::PathBuf], extract_day: &str) -> Value {
    let mut o = match source_record(state, &pbfs[0]) {
        Value::Object(o) => o,
        _ => Object::new(),
    };
    if pbfs.len() > 1 {
        let files = pbfs.iter().map(|p| p.display().to_string());
        o.insert("files", str_values(files));
    }
    o.insert("extract_date", extract_day.into());
    Value::Object(o)
}

fn load_object(path: &std::path::Path) -> Result<Object> {
    match pyjson::load_path(path)? {
        Value::Object(o) => Ok(o),
        _ => Err(format!("{} is not a JSON object", path.display())),
    }
}

/// How the merge moved the committed rows.
#[derive(Debug, Default, PartialEq)]
pub struct RowChanges {
    pub kept: usize,
    pub added: usize,
    pub changed: usize,
    pub dropped: usize,
    /// Rows of cities the run does not own that differ: always a fault.
    pub changed_elsewhere: usize,
}

/// Compare the committed rows with the merged ones, row by row.
pub fn row_changes(
    old: &Object,
    merged: &Object,
    owned: &dyn Fn(&str, &Value) -> bool,
) -> RowChanges {
    let mut out = RowChanges::default();
    for (key, row) in old.iter() {
        let mine = owned(key, row);
        match merged.get(key) {
            Some(now) if now == row => out.kept += usize::from(mine),
            Some(_) if mine => out.changed += 1,
            None if mine => out.dropped += 1,
            _ => out.changed_elsewhere += 1,
        }
    }
    out.added = merged.iter().filter(|(k, _)| !old.contains_key(k)).count();
    out
}

/// The committed file, or a fresh payload when there is none yet.
fn load_object_or_empty(path: &std::path::Path) -> Result<Object> {
    if path.is_file() {
        load_object(path)
    } else {
        Ok(pyobj! { "version" => 1i64 })
    }
}

/// Every leg shard of the edited world tree.
fn leg_shards(data: &std::path::Path) -> Result<Vec<Value>> {
    let dir = data.join("world_source").join("legs");
    let mut paths: Vec<std::path::PathBuf> = std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|ext| ext == "json"))
        .collect();
    paths.sort();
    paths.iter().map(|p| pyjson::load_path(p)).collect()
}

fn shard_legs(shard: &Value) -> impl Iterator<Item = &Value> {
    shard
        .get("legs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn block(payload: &Object, key: &str) -> Object {
    payload
        .get(key)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

/// Refusals only the endpoint row can know: the live tag screen never makes them.
const ROW_ONLY_REFUSALS: [&str; 3] = [BORDER_REFUSAL, STATE_LINE_REFUSAL, MATCHER_REFUSAL];

/// Facility id -> why the endpoint row says its screen refused it.
fn endpoint_row_refusals(endpoints: &Object) -> HashMap<String, String> {
    endpoints
        .iter()
        .filter(|(_, r)| r.get("endpoint_screen").and_then(Value::as_str) == Some("refused"))
        .map(|(id, r)| {
            let why = r
                .get("endpoint_screen_reason")
                .and_then(Value::as_str)
                .unwrap_or("");
            (id.clone(), why.to_string())
        })
        .collect()
}

pub fn main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &[
                "pbf",
                "country",
                "province",
                "max-route-mi",
                "only-ids",
                "endpoints",
                "local-approaches",
                "output",
                "accessed",
                "extract-date",
                "statcan",
                "census",
                "city",
            ],
            flags: &["write", "no-route"],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let accessed = args.string(
        "accessed",
        &chrono::Utc::now().format("%Y-%m-%d").to_string(),
    );
    let extract_day = match args.value("extract-date") {
        Some(d) => d.to_string(),
        None => match args.all("pbf").first() {
            Some(p) => extract_date(std::path::Path::new(p))?.unwrap_or_default(),
            None => String::new(),
        },
    };
    let max_route_mi: f64 = args
        .number("max-route-mi", MAX_ROUTE_MI)
        .map_err(|e| format!("{e}\n{USAGE}"))?;
    let sel = Selection {
        countries: split_list(args.all("country")),
        provinces: split_list(args.all("province")),
        only_ids: split_list(args.all("only-ids")),
        cities: split_list(args.all("city")),
    };
    if sel.countries.is_empty() && sel.provinces.is_empty() {
        return Err(format!("--country or --province is required\n{USAGE}"));
    }
    let pbfs: Vec<std::path::PathBuf> = args.all("pbf").iter().map(Into::into).collect();
    if let Some(missing) = pbfs.iter().find(|p| !p.is_file()) {
        return Err(format!("no extract at {}", missing.display()));
    }
    let root = util::repo_root();
    let data = root.join("data");
    let output = args
        .path("output")
        .unwrap_or_else(|| data.join("facility_approaches.json"));
    let endpoints_path = args
        .path("endpoints")
        .unwrap_or_else(|| data.join("facility_endpoints.json"));
    let local_path = args
        .path("local-approaches")
        .unwrap_or_else(|| data.join("local_approaches.json"));

    let world = World::load_from_json(&data).map_err(|e| e.to_string())?;
    let targets = common::targets(&world, &sel);
    if targets.is_empty() {
        return Err("no facilities selected".into());
    }
    let provinces: BTreeSet<String> = targets.iter().map(|t| t.state.clone()).collect();
    let endpoints = block(&load_object(&endpoints_path)?, "endpoints");
    let local = block(&load_object(&local_path)?, "approaches");
    let (atargets, skipped) = build_targets(&targets, &endpoints, &local, "facility:");
    if !skipped.is_empty() {
        eprintln!(
            "warning: {} facilities lack an endpoint or local approach row and were skipped \
             (their existing approach rows are dropped) -- run facility-endpoints and local-approaches first",
            skipped.len()
        );
    }

    // The screen: the endpoint rows' own refusals, plus the endpoint object's
    // tags when an extract is given. A refusal still counts as attempted.
    let row_refusals = endpoint_row_refusals(&endpoints);
    let routable: Vec<&ApproachTarget> = atargets
        .iter()
        .filter(|t| {
            t.endpoint_source_backed
                && !t.endpoint_fallback
                && type_eligible(&t.facility_type)
                && routed_approach_miles(t) <= max_route_mi
        })
        .collect();
    let tags = if pbfs.is_empty() {
        HashMap::new()
    } else {
        let refs: Vec<String> = routable
            .iter()
            .map(|t| t.endpoint_source_ref.clone())
            .collect();
        read_object_tags(&pbfs, &refs)?
    };
    let routable_ids: BTreeSet<&str> = routable.iter().map(|t| t.facility_id.as_str()).collect();

    // Without an extract there is no road graph, and `NoRouter` leaves every
    // target a labelled fallback.
    let route = !args.flag("no-route");
    let mut town_boundary = String::new();
    let router: Box<dyn Router> = if route && !pbfs.is_empty() {
        // A bare maxspeed number is km/h in Canada and mph in the United
        // States, and the town boundaries are each country's census, so one
        // run reads one country.
        let canada = targets.iter().all(|t| t.country.eq_ignore_ascii_case("CA"));
        let usa = targets.iter().all(|t| t.country.eq_ignore_ascii_case("US"));
        let judge: Box<dyn TownJudge> = if canada {
            let statcan = args.path("statcan").ok_or_else(|| {
                format!("routing needs the town boundaries: --statcan DIR (see town.rs)\n{USAGE}")
            })?;
            Box::new(StatCanCentres::load(&statcan)?)
        } else if usa {
            let dir = args.path("census").unwrap_or_else(town_census::default_dir);
            Box::new(CensusTowns::load(&dir, &data.join("street_limits.json"))?)
        } else {
            return Err(
                "street chains are routed one country at a time: the town boundaries and \
                 the bare maxspeed unit differ. Select --country CA or --country US."
                    .into(),
            );
        };
        town_boundary = judge.source_text().to_string();
        let shards = leg_shards(&data)?;
        let inputs = RouterInputs {
            judge,
            limits: LimitTable::load(&data.join("street_limits.json"))?,
            terminals: exit_terminals(shards.iter().flat_map(shard_legs)),
            max_route_mi,
            accessed: accessed.clone(),
            bare_kmh: canada,
        };
        Box::new(OsmRouter::read(&pbfs, &routable, inputs)?)
    } else {
        Box::new(NoRouter)
    };
    // Chains baked before the street detail, in the cities this run owns:
    // their streets are read back off the map so a kept chain gains limits,
    // controls and a driveway without changing.
    let old_rows = block(&load_object_or_empty(&output)?, "approaches");
    let legacy = legacy_chains(&old_rows);
    let mut fresh: Vec<FreshRow> = Vec::new();
    for t in &atargets {
        let mut outcome = RouteOutcome::NotAttempted;
        if routable_ids.contains(t.facility_id.as_str()) {
            // A curated site held to its own business by name is known to
            // be that business; the tag screen asks a question already
            // answered (`endpoints_curated.rs`).
            let refusal = if pbfs.is_empty() || placed_by_name(&t.endpoint_source_note) {
                None
            } else {
                let found = tags.get(&t.endpoint_source_ref);
                let (accepted, why) =
                    screen_endpoint(&t.facility_type, &t.endpoint_name, found.map(Vec::as_slice));
                (!accepted).then_some(why)
            }
            .or_else(|| {
                // With the object's tags read from an extract, the screen above
                // is the verdict on them: a tag refusal the endpoint row stored
                // from an earlier screen does not outlive it. The row's other
                // refusals (across a border or a state line, another trade under
                // the matcher) stand.
                let read_live = !pbfs.is_empty() && tags.contains_key(&t.endpoint_source_ref);
                row_refusals
                    .get(&t.facility_id)
                    .filter(|why| !read_live || ROW_ONLY_REFUSALS.contains(&why.as_str()))
                    .cloned()
            });
            outcome = match refusal {
                Some(why) => RouteOutcome::Failed(RouteFailure::ScreenRefused(why)),
                None if route => router.route(t),
                None => RouteOutcome::NotAttempted,
            };
        }
        let mut row = approach_record(t, &outcome);
        if let Some(row) = row.as_object_mut() {
            for (key, value) in router.exit_fields(t).iter() {
                row.insert(key.clone(), value.clone());
            }
        }
        let matched = legacy
            .get(&t.facility_id)
            .filter(|_| route)
            .and_then(|recorded| router.match_chain(t, recorded));
        fresh.push(FreshRow {
            id: t.facility_id.clone(),
            row,
            attempted: outcome != RouteOutcome::NotAttempted,
            left_across_a_line: t.left_across_a_line.clone(),
            matched,
        });
    }
    let mut batch = Object::new();
    for f in &fresh {
        batch.insert(f.id.clone(), f.row.clone());
    }
    let batch_coverage = approach_coverage(&batch);

    let mut payload = load_object_or_empty(&output)?;
    let owned = |key: &str, row: &Value| {
        let city = row.get("city").and_then(Value::as_str).unwrap_or("");
        sel.owns_city(&world, city)
            && (sel.only_ids.is_empty() || sel.only_ids.iter().any(|i| i == key))
    };
    let (merged, summary) = merge_existing(&old_rows, &fresh, &owned, &accessed, &provinces);
    shared_turn_level_guard(&old_rows, &merged, summary.dropped_on_purpose())?;
    let rows_moved = row_changes(&old_rows, &merged, &owned);
    println!(
        "Rows of the cities this run owns: {} kept as they were, {} added, {} changed, {} dropped.",
        rows_moved.kept, rows_moved.added, rows_moved.changed, rows_moved.dropped
    );
    println!(
        "Rows of every other city: {} changed (must be 0).",
        rows_moved.changed_elsewhere
    );
    if rows_moved.changed_elsewhere > 0 {
        return Err("refusing to write: a row of a city this run does not own changed".into());
    }

    let mut generated = block(&payload, "generated");
    for (k, v) in [
        ("family", FAMILY),
        ("source_policy", SOURCE_POLICY),
        ("road_policy", ROAD_POLICY),
        ("gate_policy", GATE_POLICY),
    ] {
        generated.insert(k, v.into());
    }
    if !generated.contains_key("accessed") {
        generated.insert("accessed", accessed.as_str().into());
    }
    generated.insert("max_route_mi", max_route_mi.into());
    let mut states: BTreeSet<String> = generated
        .get("states")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    states.extend(provinces.iter().cloned());
    generated.insert("states", str_values(states));
    let batch_states: Vec<String> = provinces.iter().cloned().collect();
    let merge_block = summary.to_value(&accessed, &batch_states);
    generated.insert("merge", merge_block.clone());
    let count = |k: &str| batch_coverage.get(k).and_then(Value::as_i64).unwrap_or(0);
    let mut run = pyobj! {
            "accessed" => accessed.as_str(),
            "extract_date" => extract_day.as_str(),
            "family" => "Facility street chains and labelled fallbacks, one row per facility with an endpoint row and a local approach row",
            "provinces" => str_values(provinces.iter().cloned()),
            "facilities" => count("facilities"),
            "attempted" => fresh.iter().filter(|f| f.attempted).count() as i64,
            "turn_level" => count("turn_level"),
            "skipped_no_input_rows" => skipped.len() as i64,
    };
    if !town_boundary.is_empty() {
        // The file's `street_sources` describes the United States bake; a
        // routed Canadian run says here which boundary judged its streets.
        run.insert("town_boundary", town_boundary.as_str().into());
    }
    generated.insert(run_key(&sel), Value::Object(run));
    generated.insert("street_choice", street_choice_sources());

    let mut sources: Vec<Value> = payload
        .get("sources")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if !pbfs.is_empty() {
        sources.retain(|s| {
            s.get("state")
                .and_then(Value::as_str)
                .is_none_or(|st| !provinces.contains(st))
        });
        for state in &provinces {
            sources.push(approach_source(state, &pbfs, &extract_day));
        }
        sources.sort_by(|a, b| {
            let key = |v: &Value| {
                v.get("state")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string()
            };
            key(a).cmp(&key(b))
        });
    }
    let coverage = coverage_keeping_other_passes(&merged, payload.get("coverage"));
    payload.insert("generated", Value::Object(generated));
    payload.insert("sources", Value::Array(sources));
    payload.insert("coverage", coverage.clone());
    payload.insert("approaches", Value::Object(merged));
    payload.insert("version", Value::from(1i64));

    let show = |v: &Value| pyjson::dumps(v, &Options::indent(2).sorted());
    println!(
        "This run, {}:\n{}",
        provinces.iter().cloned().collect::<Vec<_>>().join(", "),
        show(&batch_coverage)
    );
    if let Some(report) = router.report() {
        println!("{report}");
    }
    println!("Merge: {}", show(&merge_block));
    println!("Whole file after the merge:\n{}", show(&coverage));
    let corners = coverage.get("corners").and_then(Value::as_i64).unwrap_or(0);
    let read = coverage
        .get("corners_angle_read")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if corners > 0 && (read as f64) / (corners as f64) < 0.5 {
        println!("WARNING: most corner angles in this file are assumed, not read.");
    }
    if args.flag("write") {
        common::write_payload(&output, &Value::Object(payload))?;
        println!("Wrote {}", output.display());
    } else {
        println!("Dry run: pass --write to save {}", output.display());
    }
    Ok(0)
}
