//! `local-geometry`: the facility rows of `local_geometry.json`.
//!
//! A facility is never turn-level: its geometry row is the road its
//! local-approaches row names, as one 25 mph segment, plus the plain words
//! that the gate or dock path is not sourced. So this command reads no
//! OpenStreetMap; it only transforms `data/local_approaches.json`. Run
//! `local-approaches` first: a facility with no approach row is skipped with
//! a warning. City-service routing (the Python tool's other half) is out of
//! scope here, and `--city-services` is refused.
//!
//! cargo tools local-geometry --country CA [--province ON;QC]
//!     [--only ID;ID] [--approaches FILE] [--output FILE] [--write]
//!
//! A dry run by default. Only `facility:` rows of the selected cities are
//! rebuilt; `city_service:` rows and every other row are kept untouched, the
//! generated text is kept, and the coverage is recomputed over the whole
//! merged file.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

use ff_core::data::world::World;
use ff_core::pyfmt::round_py_n;

use super::common::{self, clean_text, merge_rows, Selection, Target};
use super::endpoints::{split_list, str_values};
use crate::cli::{Args, Spec};
use crate::pyjson::{self, Object, Options, Value};
use crate::pyobj;
use crate::util::{self, Result};

const USAGE: &str =
    "usage: local-geometry --country CA|US [--province ON;QC] [--city KEY;KEY] [--only ID;ID] \
                     [--approaches FILE] [--output FILE] [--write]";

/// The rows this command owns are the facility rows of the selected cities.
pub const OWNED_PREFIX: &str = "facility:";

const FALLBACK_REASON: &str = "Facility target uses representative freight-market coordinates, \
    so turn-level gate, yard, or dock routing is not claimed yet.";
const FINAL_HINT: &str = "Final driveway, yard, gate, or dock path is not source-backed yet.";

/// The text the world loader's tests still look for; written only into a
/// file that has no `generated` block of its own.
pub const ROUTING_DECISION: &str = "OpenRouteService driving-hgv is already used by the highway \
    corridor pipeline, but this local batch uses a local OSM PBF road graph so it can rebuild \
    without hundreds of live directions calls. These records are source-backed local street \
    geometry, not ORS-certified HGV routes.";
const ORS_STATUS: &str = "Feasible as a credential-gated future refinement for selected \
    sourced service endpoints; not used for this checked-in local geometry bake.";

/// The geometry row of one facility, a transform of its approach row.
pub fn facility_geometry(b_row: &Value, t: &Target) -> Value {
    let approach_road = b_row.get("road").and_then(Value::as_str).unwrap_or("");
    let approach = b_row
        .get("approach_miles")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    // clean_segments: the road falls back to a side street, the cue is cleaned.
    let road = Some(clean_text(if approach_road.is_empty() {
        "local approach road"
    } else {
        approach_road
    }))
    .filter(|r| !r.is_empty())
    .unwrap_or_else(|| "a side street".to_string());
    let cue = clean_text(&format!(
        "Use {} for the local approach.",
        if approach_road.is_empty() {
            "the local approach road"
        } else {
            approach_road
        }
    ));
    let miles = round_py_n(approach.max(0.4), 2);
    Value::Object(pyobj! {
        "city" => t.city.as_str(),
        "name" => t.name.as_str(),
        "role" => t.facility_type.as_str(),
        "target_type" => "facility",
        "estimated" => true,
        "fallback" => true,
        "fallback_reason" => FALLBACK_REASON,
        "final_hint" => FINAL_HINT,
        "source_note" => t.source_note.as_str(),
        "source_type" => "nearest_road_context",
        "turn_level" => false,
        "total_miles" => round_py_n(approach, 2),
        "segments" => Value::Array(vec![Value::Object(pyobj! {
            "road" => road.as_str(),
            "miles" => miles,
            "cue" => cue.as_str(),
            "speed_mph" => 25.0f64,
            "turn_deg" => 0.0f64,
        })]),
    })
}

fn bump(o: &mut Object, key: &str) {
    let n = o.get(key).and_then(Value::as_i64).unwrap_or(0);
    o.insert(key, Value::from(n + 1));
}

/// The coverage block over a whole row map, in the committed file's shape.
pub fn geometry_coverage(rows: &Object) -> Value {
    let flag = |r: &Value, k: &str| r.get(k) == Some(&Value::Bool(true));
    let mut total = Object::new();
    let mut by_type: BTreeMap<String, Object> = BTreeMap::new();
    let (mut corners, mut read) = (0i64, 0i64);
    for (_, r) in rows.iter() {
        let ty = r.get("target_type").and_then(Value::as_str).unwrap_or("");
        let item = by_type.entry(ty.to_string()).or_default();
        for o in [&mut total, item] {
            bump(o, "total");
            for k in ["turn_level", "fallback", "estimated"] {
                if flag(r, k) {
                    bump(o, k);
                }
            }
        }
        for s in r
            .get("segments")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
        {
            let cue = s.get("cue").and_then(Value::as_str).unwrap_or("");
            if cue.to_lowercase().starts_with("turn ") {
                corners += 1;
                if s.get("turn_deg").and_then(Value::as_f64).unwrap_or(0.0) > 0.0 {
                    read += 1;
                }
            }
        }
    }
    let n = |o: &Object, k: &str| o.get(k).and_then(Value::as_i64).unwrap_or(0);
    let mut types = Object::new();
    for (ty, o) in &by_type {
        types.insert(
            ty.clone(),
            Value::Object(pyobj! {
                "total" => n(o, "total"),
                "turn_level" => n(o, "turn_level"),
                "fallback" => n(o, "fallback"),
                "estimated" => n(o, "estimated"),
            }),
        );
    }
    let ratio = if corners > 0 {
        round_py_n(read as f64 / corners as f64, 4)
    } else {
        0.0
    };
    Value::Object(pyobj! {
        "targets" => n(&total, "total"),
        "turn_level" => n(&total, "turn_level"),
        "fallback" => n(&total, "fallback"),
        "estimated" => n(&total, "estimated"),
        "corners" => corners,
        "corners_angle_read" => read,
        "corners_angle_assumed" => corners - read,
        "corners_angle_read_ratio" => ratio,
        "by_type" => types,
    })
}

/// One row per target that has an approach row, plus the keys that have none.
pub fn build_rows(targets: &[Target], approaches: &Object) -> (Vec<(String, Value)>, Vec<String>) {
    let mut rows = Vec::new();
    let mut missing = Vec::new();
    for t in targets {
        let key = format!("{OWNED_PREFIX}{}", t.facility_id);
        match approaches.get(&key) {
            Some(b) => rows.push((key, facility_geometry(b, t))),
            None => missing.push(key),
        }
    }
    (rows, missing)
}

/// The merged row map. Owned rows are the facility rows of selected cities
/// (only the rebuilt ones when `--only` narrows the run); a facility skipped
/// for want of an approach row keeps its existing row untouched.
pub fn merge_geometry(
    existing: &Object,
    fresh: Vec<(String, Value)>,
    skipped: &[String],
    all_in_scope: bool,
    owns_city: impl Fn(&str) -> bool,
) -> Object {
    let rebuilt: HashSet<String> = fresh.iter().map(|(k, _)| k.clone()).collect();
    let skipped: HashSet<&str> = skipped.iter().map(String::as_str).collect();
    merge_rows(existing, fresh, |key, row| {
        let city = row.get("city").and_then(Value::as_str).unwrap_or("");
        key.starts_with(OWNED_PREFIX)
            && (all_in_scope || rebuilt.contains(key))
            && !skipped.contains(key)
            && owns_city(city)
    })
}

fn load_object(path: &Path) -> Result<Object> {
    match pyjson::load_path(path)? {
        Value::Object(o) => Ok(o),
        _ => Err(format!("{} is not a JSON object", path.display())),
    }
}

pub fn main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &["country", "province", "only", "approaches", "output"],
            flags: &["write", "city-services"],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    if args.flag("city-services") {
        return Err(
            "--city-services is not supported: local-geometry builds facility rows \
                    only, and city-service routing is out of scope"
                .into(),
        );
    }
    let sel = Selection {
        countries: split_list(args.all("country")),
        provinces: split_list(args.all("province")),
        only_ids: split_list(args.all("only")),
        cities: split_list(args.all("city")),
    };
    if sel.countries.is_empty() && sel.provinces.is_empty() {
        return Err(format!("--country or --province is required\n{USAGE}"));
    }
    let root = util::repo_root();
    let output = args
        .path("output")
        .unwrap_or_else(|| root.join("data").join("local_geometry.json"));
    let approaches_path = args
        .path("approaches")
        .unwrap_or_else(|| root.join("data").join("local_approaches.json"));
    let world = World::load_from_json(&root.join("data")).map_err(|e| e.to_string())?;
    let targets = common::targets(&world, &sel);
    if targets.is_empty() {
        return Err("no facilities selected".into());
    }
    let provinces: BTreeSet<String> = targets.iter().map(|t| t.state.clone()).collect();

    let approaches = load_object(&approaches_path)?
        .get("approaches")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let (fresh, missing) = build_rows(&targets, &approaches);
    if !missing.is_empty() {
        eprintln!(
            "warning: {} facilities have no approach record and were skipped -- run \
             local-approaches first:",
            missing.len()
        );
        for id in missing.iter().take(8) {
            eprintln!("  {id}");
        }
        if missing.len() > 8 {
            eprintln!("  ... and {} more", missing.len() - 8);
        }
    }

    let mut payload = if output.is_file() {
        load_object(&output)?
    } else {
        pyobj! { "version" => 1i64 }
    };
    let existing = payload
        .get("geometries")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut batch = Object::new();
    for (k, v) in &fresh {
        batch.insert(k.clone(), v.clone());
    }
    let batch_coverage = geometry_coverage(&batch);
    let merged = merge_geometry(&existing, fresh, &missing, sel.only_ids.is_empty(), |c| {
        sel.owns_city(&world, c)
    });

    let mut generated = payload
        .get("generated")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_else(|| {
            pyobj! {
                "family" => "OpenStreetMap local Geofabrik extracts plus checked-in local approach data",
                "source_policy" => "Build-time only; runtime reads this compact checked-in file.",
                "routing_decision" => ROUTING_DECISION,
                "ors_hgv_status" => ORS_STATUS,
            }
        });
    let run_key = if sel.countries.len() == 1 && sel.countries[0].eq_ignore_ascii_case("CA") {
        "canada".to_string()
    } else if sel.countries.is_empty() {
        "run".to_string()
    } else {
        sel.countries
            .iter()
            .map(|c| c.to_lowercase())
            .collect::<Vec<_>>()
            .join("_")
    };
    let facilities = batch_coverage
        .get("targets")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    generated.insert(
        run_key,
        Value::Object(pyobj! {
            "family" => "Facility geometry derived from checked-in local approach rows; no OpenStreetMap read",
            "provinces" => str_values(provinces.iter().cloned()),
            "facilities" => facilities,
            "skipped_no_approach" => missing.len() as i64,
        }),
    );
    let coverage = geometry_coverage(&merged);
    payload.insert("generated", Value::Object(generated));
    payload.insert("coverage", coverage.clone());
    payload.insert("geometries", Value::Object(merged));
    payload.insert("version", Value::from(1i64));

    let show = |v: &Value| pyjson::dumps(v, &Options::indent(2).sorted());
    println!(
        "This run, {}:\n{}",
        provinces.iter().cloned().collect::<Vec<_>>().join(", "),
        show(&batch_coverage)
    );
    println!("Whole file after the merge:\n{}", show(&coverage));
    if args.flag("write") {
        common::write_payload(&output, &Value::Object(payload))?;
        println!("Wrote {}", output.display());
    } else {
        println!("Dry run: pass --write to save {}", output.display());
    }
    Ok(0)
}
