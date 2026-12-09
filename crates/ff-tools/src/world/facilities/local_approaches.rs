//! `local-approaches`: name the road each facility is approached on.
//!
//! A curated facility takes the nearest named street within 1.25 miles of its
//! pin (a service or living street only when no street is named), else the
//! nearest named way, else the nearest way; with none in reach it is a
//! labelled fallback. A representative or template facility never reads
//! OpenStreetMap: a generated stand-in has no site for a road to lead to, so
//! it is approached by "a service road". Distances are to the way's nodes, as
//! the Python tool measured them.
//!
//! cargo tools local-approaches --pbf FILE --country CA [--province ON;QC]
//!     [--accessed YYYY-MM-DD] [--only ID;ID] [--output FILE] [--write]
//!
//! A dry run by default. Only `facility:` rows of the selected cities are
//! rebuilt; `city_service:` rows and every other row are kept untouched, and
//! the coverage is recomputed over the whole merged file.

use std::collections::{BTreeSet, HashMap, HashSet};

use ff_core::data::world::World;
use ff_core::pyfmt::round_py_n;

use super::clip::{read_clip, BBox, Clip};
use super::common::{self, clean_text, haversine_mi, merge_rows, Selection, Target};
use super::endpoints::{source_record, split_list, str_values};
use crate::cli::{Args, Spec};
use crate::pyjson::{self, Object, Options, Value};
use crate::pyobj;
use crate::util::{self, Result};
use crate::world::layers::pbf_paths;
use crate::world::osm::pbf::extract_date;

const USAGE: &str =
    "usage: local-approaches --pbf FILE --country CA|US [--province ON;QC] [--city KEY;KEY] \
                     [--accessed YYYY-MM-DD] [--extract-date YYYY-MM-DD] [--only ID;ID] \
                     [--output FILE] [--write]";

/// The rows this command owns are the facility rows of the selected cities.
pub const OWNED_PREFIX: &str = "facility:";

pub const SEARCH_RADIUS_MI: f64 = 1.25;
const GRID_DEGREES: f64 = 0.08;

const UNNAMED_SERVICE: &str = "a service road";
const UNNAMED_STREET: &str = "a side street";
const GENERIC_ROADS: &[&str] = &[UNNAMED_SERVICE, UNNAMED_STREET, "unnamed public road"];

/// Stage B's own list: motorway is in, the `_link` ramps are out.
const ROAD_HIGHWAYS: &[&str] = &[
    "motorway",
    "trunk",
    "primary",
    "secondary",
    "tertiary",
    "unclassified",
    "residential",
    "service",
    "living_street",
];
const SERVICE_CLASSES: &[&str] = &["service", "living_street"];
const CLOSED_ACCESS: &[&str] = &[
    "private",
    "no",
    "military",
    "permit",
    "residents",
    "employees",
    "emergency",
    "agricultural",
    "forestry",
];
const UNROUTABLE_SERVICE: &[&str] = &[
    "drive-through",
    "drive_through",
    "drive-thru",
    "drive_thru",
    "parking_aisle",
    "emergency_access",
    "bus",
    "slipway",
];

const REPRESENTATIVE_REASON: &str = "Facility coordinate is representative, so approach is an \
    estimated local road context rather than a real driveway or gate.";

fn is_named(road: &str) -> bool {
    !road.is_empty() && !GENERIC_ROADS.contains(&road)
}

fn tag<'a>(tags: &'a [(String, String)], key: &str) -> &'a str {
    tags.iter()
        .rev()
        .find(|(k, _)| k == key)
        .map_or("", |(_, v)| v.as_str())
}

/// What a player hears for a way, or `None` for one that is not a road a
/// truck could be approached on.
pub fn road_label_b(tags: &[(String, String)]) -> Option<String> {
    let highway = tag(tags, "highway");
    if !ROAD_HIGHWAYS.contains(&highway) {
        return None;
    }
    if UNROUTABLE_SERVICE.contains(&tag(tags, "service").trim().to_lowercase().as_str()) {
        return None;
    }
    if CLOSED_ACCESS.contains(&tag(tags, "access").trim().to_lowercase().as_str()) {
        return None;
    }
    let name = clean_text(tag(tags, "name"));
    let ref_ = clean_text(tag(tags, "ref"));
    Some(match (name.is_empty(), ref_.is_empty()) {
        (false, false) => format!("{name} ({ref_})"),
        (false, true) => name,
        (true, false) => ref_,
        (true, true) if SERVICE_CLASSES.contains(&highway) => UNNAMED_SERVICE.into(),
        (true, true) => UNNAMED_STREET.into(),
    })
}

/// The nearest road of each kind to one target, as `(label, miles)`.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Snap {
    pub street: Option<(String, f64)>,
    pub named: Option<(String, f64)>,
    pub any: Option<(String, f64)>,
}

fn better(slot: &mut Option<(String, f64)>, road: &str, d: f64) {
    if slot.as_ref().is_none_or(|(_, best)| d < *best) {
        *slot = Some((road.to_string(), d));
    }
}

struct Labelled {
    road: String,
    named: bool,
    street: bool,
}

fn label_ways(clip: &Clip) -> Vec<Option<Labelled>> {
    clip.ways
        .iter()
        .map(|w| {
            road_label_b(&w.tags).map(|road| {
                let named = is_named(&road);
                let street = named && !SERVICE_CLASSES.contains(&tag(&w.tags, "highway"));
                Labelled {
                    road,
                    named,
                    street,
                }
            })
        })
        .collect()
}

type Cell = (i32, i32);
type GridNode = (usize, usize, f64, f64);

fn cell(lat: f64, lon: f64) -> Cell {
    (
        (lat / GRID_DEGREES).floor() as i32,
        (lon / GRID_DEGREES).floor() as i32,
    )
}

/// Every road node by 0.08 degree cell: `(way index, node index, lat, lon)`.
struct NodeGrid {
    cells: HashMap<Cell, Vec<GridNode>>,
}

fn node_grid(clip: &Clip, labels: &[Option<Labelled>]) -> NodeGrid {
    let mut cells: HashMap<Cell, Vec<GridNode>> = HashMap::new();
    for (wi, w) in clip.ways.iter().enumerate() {
        if labels[wi].is_none() {
            continue;
        }
        for (ni, r) in w.refs.iter().enumerate() {
            if let Some(&(lat, lon)) = clip.nodes.get(r) {
                cells
                    .entry(cell(lat, lon))
                    .or_default()
                    .push((wi, ni, lat, lon));
            }
        }
    }
    NodeGrid { cells }
}

fn snap_with(t: &Target, labels: &[Option<Labelled>], grid: &NodeGrid) -> Snap {
    let (r, c) = cell(t.lat, t.lon);
    let mut near: Vec<&GridNode> = Vec::new();
    for dr in -1..=1 {
        for dc in -1..=1 {
            if let Some(v) = grid.cells.get(&(r + dr, c + dc)) {
                near.extend(v);
            }
        }
    }
    // File order, so a tie goes to the same way the Python walk met first.
    near.sort_by_key(|n| (n.0, n.1));
    let mut snap = Snap::default();
    for &&(wi, _, lat, lon) in &near {
        let Some(l) = labels[wi].as_ref() else {
            continue;
        };
        let d = haversine_mi(lat, lon, t.lat, t.lon);
        better(&mut snap.any, &l.road, d);
        if l.named {
            better(&mut snap.named, &l.road, d);
        }
        if l.street {
            better(&mut snap.street, &l.road, d);
        }
    }
    snap
}

/// The nearest roads to one target in `clip` (the run itself labels once).
#[cfg(test)]
pub fn snap_target(t: &Target, clip: &Clip) -> Snap {
    let labels = label_ways(clip);
    snap_with(t, &labels, &node_grid(clip, &labels))
}

fn approach_miles(t: &Target, pad_mi: f64) -> f64 {
    let straight = haversine_mi(t.city_lat, t.city_lon, t.lat, t.lon);
    round_py_n((straight * 1.25 + pad_mi).clamp(2.1, 35.0), 1)
}

fn turn_segments(road: &str) -> Value {
    Value::Array(vec![
        Value::from(format!("Use {road} for the local approach.")),
        Value::from("Final gate or dock path is not turn-level sourced yet."),
    ])
}

struct Facts<'a> {
    road: &'a str,
    pad_mi: f64,
    dist: f64,
    source_type: &'a str,
    estimated: bool,
    fallback: bool,
    reason: &'a str,
}

fn row(t: &Target, f: Facts) -> Value {
    Value::Object(pyobj! {
        "target_type" => "facility",
        "city" => t.city.as_str(),
        "name" => t.name.as_str(),
        "role" => t.facility_type.as_str(),
        "lat" => round_py_n(t.lat, 6),
        "lon" => round_py_n(t.lon, 6),
        "road" => f.road,
        "approach_miles" => approach_miles(t, f.pad_mi),
        "distance_to_road_mi" => f.dist,
        "source_type" => f.source_type,
        "estimated" => f.estimated,
        "fallback" => f.fallback,
        "fallback_reason" => f.reason,
        "source_note" => t.source_note.as_str(),
        "turn_segments" => turn_segments(f.road),
    })
}

/// A facility the world generated rather than surveyed.
pub fn representative_record(t: &Target) -> Value {
    row(
        t,
        Facts {
            road: UNNAMED_SERVICE,
            pad_mi: 0.5,
            dist: 0.0,
            source_type: "representative_target_generated_context",
            estimated: true,
            fallback: true,
            reason: REPRESENTATIVE_REASON,
        },
    )
}

/// A curated facility with a road within the search radius.
pub fn snapped_record(t: &Target, road: &str, dist_mi: f64) -> Value {
    row(
        t,
        Facts {
            road,
            pad_mi: dist_mi,
            dist: round_py_n(dist_mi, 2),
            source_type: "osm_nearest_road",
            estimated: t.estimated,
            fallback: false,
            reason: "",
        },
    )
}

/// A curated facility with no road within the search radius.
fn fallback_record(t: &Target) -> Value {
    let reason = format!(
        "No named public OSM road found within {SEARCH_RADIUS_MI:.2} miles of the \
         target coordinate."
    );
    row(
        t,
        Facts {
            road: UNNAMED_SERVICE,
            pad_mi: 0.5,
            dist: 0.0,
            source_type: "fallback_context",
            estimated: true,
            fallback: true,
            reason: &reason,
        },
    )
}

/// The row for one target. `snap` is ignored for an estimated target.
pub fn approach_record(t: &Target, snap: Option<&Snap>) -> Value {
    if t.estimated {
        return representative_record(t);
    }
    let within = |s: &Option<(String, f64)>| s.clone().filter(|(_, d)| *d <= SEARCH_RADIUS_MI);
    let pick = snap.and_then(|s| {
        within(&s.street)
            .or_else(|| within(&s.named))
            .or_else(|| within(&s.any))
    });
    match pick {
        Some((road, d)) => snapped_record(t, &road, d),
        None => fallback_record(t),
    }
}

fn count_into(o: &mut Object, key: &str) {
    let n = o.get(key).and_then(Value::as_i64).unwrap_or(0);
    o.insert(key, Value::from(n + 1));
}

/// The coverage block over a whole row map, in the committed file's shape.
pub fn local_coverage(rows: &Object) -> Value {
    let mut total = Object::new();
    let mut by_type: std::collections::BTreeMap<String, Object> = Default::default();
    for (_, r) in rows.iter() {
        let ty = r.get("target_type").and_then(Value::as_str).unwrap_or("");
        let flag = |k: &str| r.get(k) == Some(&Value::Bool(true));
        let named = is_named(r.get("road").and_then(Value::as_str).unwrap_or(""));
        let item = by_type.entry(ty.to_string()).or_default();
        for o in [&mut total, item] {
            count_into(o, "approaches");
            if flag("fallback") {
                count_into(o, "fallback");
            } else {
                count_into(o, "osm_road");
                if named {
                    count_into(o, "named_road");
                }
            }
            if flag("estimated") {
                count_into(o, "estimated");
            }
        }
    }
    let n = |o: &Object, k: &str| o.get(k).and_then(Value::as_i64).unwrap_or(0);
    let mut types = Object::new();
    for (ty, o) in &by_type {
        types.insert(
            ty.clone(),
            Value::Object(pyobj! {
                "total" => n(o, "approaches"),
                "osm_road" => n(o, "osm_road"),
                "named_road" => n(o, "named_road"),
                "fallback" => n(o, "fallback"),
                "estimated" => n(o, "estimated"),
            }),
        );
    }
    Value::Object(pyobj! {
        "approaches" => n(&total, "approaches"),
        "osm_road" => n(&total, "osm_road"),
        "named_road" => n(&total, "named_road"),
        "fallback" => n(&total, "fallback"),
        "estimated" => n(&total, "estimated"),
        "by_type" => types,
    })
}

fn is_road_way(tags: &[(&str, &str)]) -> bool {
    tags.iter()
        .any(|(k, v)| *k == "highway" && ROAD_HIGHWAYS.contains(v))
}

fn source_type_count(rows: &Object, source_type: &str) -> usize {
    rows.iter()
        .filter(|(_, r)| r.get("source_type").and_then(Value::as_str) == Some(source_type))
        .count()
}

pub fn main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &[
                "pbf",
                "country",
                "province",
                "city",
                "accessed",
                "extract-date",
                "only",
                "output",
            ],
            flags: &["write"],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let pbfs = pbf_paths(&args, USAGE)?;
    let accessed = args.string(
        "accessed",
        &chrono::Utc::now().format("%Y-%m-%d").to_string(),
    );
    let extract_day = match args.value("extract-date") {
        Some(d) => d.to_string(),
        None => extract_date(&pbfs[0])?.unwrap_or_default(),
    };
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
        .unwrap_or_else(|| root.join("data").join("local_approaches.json"));
    let world = World::load_from_json(&root.join("data")).map_err(|e| e.to_string())?;
    let targets = common::targets(&world, &sel);
    if targets.is_empty() {
        return Err("no facilities selected".into());
    }
    let provinces: BTreeSet<String> = targets.iter().map(|t| t.state.clone()).collect();

    // One read, boxes for the curated targets only: a stand-in never reads OSM.
    let curated: Vec<&Target> = targets.iter().filter(|t| !t.estimated).collect();
    let boxes: Vec<BBox> = curated
        .iter()
        .map(|t| BBox::around(t.lat, t.lon, SEARCH_RADIUS_MI))
        .collect();
    eprintln!(
        "{} facilities ({} curated, {} representative) in {}",
        targets.len(),
        curated.len(),
        targets.len() - curated.len(),
        provinces.iter().cloned().collect::<Vec<_>>().join(", ")
    );
    let clip = if boxes.is_empty() {
        Clip::default()
    } else {
        read_clip(&pbfs, &boxes, &is_road_way, &|_| false)?
    };
    let labels = label_ways(&clip);
    let grid = node_grid(&clip, &labels);

    let fresh: Vec<(String, Value)> = targets
        .iter()
        .map(|t| {
            let snap = (!t.estimated).then(|| snap_with(t, &labels, &grid));
            (
                format!("{OWNED_PREFIX}{}", t.facility_id),
                approach_record(t, snap.as_ref()),
            )
        })
        .collect();
    let mut batch = Object::new();
    for (k, v) in &fresh {
        batch.insert(k.clone(), v.clone());
    }
    let batch_coverage = local_coverage(&batch);

    let mut payload = if output.is_file() {
        match pyjson::load_path(&output)? {
            Value::Object(o) => o,
            _ => return Err(format!("{} is not a JSON object", output.display())),
        }
    } else {
        pyobj! { "version" => 1i64 }
    };
    let existing = payload
        .get("approaches")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let rebuilt: HashSet<String> = fresh.iter().map(|(k, _)| k.clone()).collect();
    let merged = merge_rows(&existing, fresh, |key, row| {
        let city = row.get("city").and_then(Value::as_str).unwrap_or("");
        let in_scope = sel.only_ids.is_empty() || rebuilt.contains(key);
        key.starts_with(OWNED_PREFIX) && in_scope && sel.owns_city(&world, city)
    });

    let mut generated = payload
        .get("generated")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_else(|| {
            pyobj! {
                "accessed" => accessed.as_str(),
                "family" => "OpenStreetMap local Geofabrik extracts plus checked-in world data",
                "source_policy" => "Build-time only; runtime reads this compact checked-in file.",
                "search_radius_mi" => SEARCH_RADIUS_MI,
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
    let count = |key: &str| batch_coverage.get(key).and_then(Value::as_i64).unwrap_or(0);
    let extract_name = pbfs[0]
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    generated.insert(
        run_key,
        Value::Object(pyobj! {
            "accessed" => accessed.as_str(),
            "extract_file" => extract_name.as_str(),
            "extract_date" => extract_day.as_str(),
            "family" => "OpenStreetMap extract plus checked-in world facilities",
            "search_radius_mi" => SEARCH_RADIUS_MI,
            "provinces" => str_values(provinces.iter().cloned()),
            "facilities" => count("approaches"),
            "osm_road" => count("osm_road"),
            "fallback" => count("fallback"),
        }),
    );
    let mut sources: Vec<Value> = payload
        .get("sources")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    sources.retain(|s| {
        s.get("state")
            .and_then(Value::as_str)
            .is_none_or(|st| !provinces.contains(st))
    });
    for state in &provinces {
        sources.push(source_record(state, &pbfs[0]));
    }
    let coverage = local_coverage(&merged);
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
    println!(
        "osm-snapped {}, representative {}, fallback {}",
        source_type_count(&batch, "osm_nearest_road"),
        source_type_count(&batch, "representative_target_generated_context"),
        source_type_count(&batch, "fallback_context"),
    );
    println!("Whole file after the merge:\n{}", show(&coverage));
    for (id, row) in batch
        .iter()
        .filter(|(_, r)| r.get("source_type").and_then(Value::as_str) == Some("osm_nearest_road"))
        .take(12)
    {
        println!(
            "  {id} -> {} ({} mi)",
            row.get("road").and_then(Value::as_str).unwrap_or(""),
            row.get("distance_to_road_mi")
                .map_or(String::new(), Value::py_str)
        );
    }
    if args.flag("write") {
        common::write_payload(&output, &Value::Object(payload))?;
        println!("Wrote {}", output.display());
    } else {
        println!("Dry run: pass --write to save {}", output.display());
    }
    Ok(0)
}
