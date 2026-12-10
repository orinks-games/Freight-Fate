//! `osm-speed-limits`: re-read every leg's posted speed limits from a fresh
//! OpenStreetMap extract, and re-run the screen that names the short dips a
//! ramp or side street put in them.
//!
//! ```text
//! cargo tools osm-speed-limits --pbf us-latest.osm.pbf            # dry run
//! cargo tools osm-speed-limits --pbf us-latest.osm.pbf --write    # write it
//! cargo tools osm-speed-limits --pbf texas-latest.osm.pbf --only a:b;c:d
//! ```
//!
//! Inputs: Geofabrik extracts (`--pbf`, repeatable: one country file, or the
//! state files the map touches) and the route geometry archive
//! (`world_data/us/geometry/`), which is the road each leg drives. Any
//! `.osm.pbf` that covers the map works, such as the weekly planet file cut
//! to the lower 48 with `osmium extract`; `--snapshot` names it in the source
//! notes (default "Geofabrik extract"). Outputs, with `--write`:
//!
//! * `corridor.speed_limits` on each leg in `world_source/` (see [`bake`]),
//!   then `index-world` so `world_data/` follows;
//! * `world_data/us/gameplay/speed_limits.jsonl`, the same profiles before
//!   the anchor repair, gap markers included;
//! * `world_data/us/gameplay/limit_artifacts.jsonl`, the screen's named
//!   postings (see [`screen`]), which the loader folds.
//!
//! A leg the archive does not hold (Alaska, the Yukon, British Columbia)
//! is read along the truck route through its route points instead (see
//! [`route`]): from the cache, or fetched with `--valhalla`. In Canada a
//! bare number is km/h, an Alaska stretch with no posted way takes the
//! state's 55 mph default (labelled assumed), and a limit that changes at a
//! country border starts there (see [`region`]).
//!
//! A leg is left as it is when it has no road to read along, when the
//! extract has no posted way along it (the sweep never regresses a leg to
//! the bare heuristic), or when a posting on it was set by hand (a `source`
//! this tool, the Python bakes before it, the Alcan scaffold's labelled
//! placeholders or the corrections ledger did not write). Every such leg is
//! counted in the report.
//!
//! A leg with a span in the corrections ledger
//! (`world_source/corrections/speed_limits.jsonl`) is re-read like any
//! other, then the ledger is applied again (see [`super::corrections`]), so
//! a pin covers its span and never freezes the rest of the leg. The report
//! says, per record, whether the fresh reading now agrees with the pin.
//! Re-bake `world.ffdata` afterwards.

pub mod bake;
pub mod exits;
pub mod geo;
pub mod pbf;
pub mod region;
pub mod route;
pub mod screen;

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::corrections::{self, apply as pin};
use super::{load_world, save_world, source_root};
use crate::cli::{Args, Spec};
use crate::pyjson::{self, Object, Options, Value};
use crate::util::{self, Result};

const USAGE: &str = "usage: osm-speed-limits --pbf FILE [--pbf FILE ...] \
                     [--only from:to;from:to] [--extract-date YYYY-MM-DD] \
                     [--snapshot NAME] [--valhalla] [--shape-cache FILE] [--write]";

/// What `--snapshot` names when it is not given: the usual input.
const DEFAULT_SNAPSHOT: &str = "Geofabrik extract";

/// Every OpenStreetMap read this tool and the sweep before it wrote starts
/// so.
const OSM_SOURCE_PREFIX: &str = "OpenStreetMap maxspeed tags";

/// Sources a re-read replaces: this tool's, the Python Alcan bake's (its
/// read and its Alaska default), the Alcan scaffold's placeholders, which
/// all begin "Coarse", and the corrections ledger's, which the ledger
/// writes back after the re-read. Anything else on a leg was set by hand.
const REPLACEABLE_SOURCES: &[&str] = &[
    OSM_SOURCE_PREFIX,
    "Read from OpenStreetMap maxspeed",
    "Assumed 55 mph where no",
    "Coarse ",
    pin::READ_PREFIX,
    pin::ASSUMED_PREFIX,
    pin::DERIVED_PREFIX,
];

fn world_source_note(snapshot: &str, date: &str, road: &str) -> String {
    format!(
        "{OSM_SOURCE_PREFIX} on the corridor highway ways, read from the {snapshot} \
         of {date} and matched within 90 m of {road}; normalized \
         to mph, maxspeed:hgv preferred where tagged."
    )
}

fn screen_source_note(snapshot: &str, date: &str) -> String {
    format!(
        "Derived: OpenStreetMap highway ways carrying maxspeed (maxspeed:hgv preferred), \
         {snapshot} of {date}, matched to the checked-in route geometry archive; a \
         posting is named when the nearest way along it is not the leg's highway posting \
         that limit. Thresholds calibrated on a hand-checked sample of 100 postings, \
         2026-10-17. Development-time screen, see `cargo tools osm-speed-limits`."
    )
}

/// Whether `--only` (either direction) takes this leg.
fn selected(only: Option<&HashSet<String>>, id: &str) -> bool {
    let (a, b) = id.split_once(':').unwrap_or_default();
    only.is_none_or(|o| o.contains(id) || o.contains(&format!("{b}:{a}")))
}

pub(crate) fn leg_id(leg: &Value) -> String {
    let end = |k| leg.get(k).map(Value::py_str).unwrap_or_default();
    format!("{}:{}", end("from"), end("to"))
}

fn hand_set(leg: &Value) -> bool {
    leg.get("corridor")
        .and_then(|c| c.get("speed_limits"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|s| {
            !matches!(s.get("mph"), None | Some(Value::Null))
                && !REPLACEABLE_SOURCES.iter().any(|p| {
                    s.get("source")
                        .map(Value::py_str)
                        .unwrap_or_default()
                        .starts_with(p)
                })
        })
}

fn short_hash(payload: &str) -> String {
    let digest = Sha256::digest(payload.as_bytes());
    format!("sha256:{}", &hex::encode(digest)[..12])
}

pub(crate) fn jsonl(meta: Object, rows: &[Value]) -> String {
    let sorted = Options::compact().sorted();
    let payload: Vec<String> = rows.iter().map(|r| pyjson::dumps(r, &sorted)).collect();
    let payload = payload.join("\n");
    let mut meta = meta;
    meta.insert("data_version", Value::Str(short_hash(&payload)));
    let head = pyjson::dumps(&Value::Object(crate::pyobj! { "meta" => meta }), &sorted);
    if payload.is_empty() {
        head + "\n"
    } else {
        format!("{head}\n{payload}\n")
    }
}

/// The `meta` object of an existing shard, without its `data_version`.
pub(crate) fn existing_meta(path: &Path) -> Option<Object> {
    let text = util::read_text_lf(path)?;
    let first = text.lines().next()?;
    let mut meta = pyjson::loads(first).ok()?.get("meta")?.as_object()?.clone();
    meta.remove("data_version");
    Some(meta)
}

/// Existing shard rows by leg id, so a partial run keeps the others.
pub(crate) fn shard_rows(path: &Path) -> Result<BTreeMap<String, Vec<Value>>> {
    let mut out: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let Some(text) = util::read_text_lf(path) else {
        return Ok(out);
    };
    for line in text.lines() {
        if line.trim().is_empty() || line.starts_with("{\"meta\"") {
            continue;
        }
        let row = pyjson::loads(line).map_err(|e| format!("{}: {e}", path.display()))?;
        let leg = row.get("leg").map(Value::py_str).unwrap_or_default();
        out.entry(leg).or_default().push(row);
    }
    Ok(out)
}

fn shard_row(id: &str, s: &bake::Sample, source: &str) -> Value {
    let mut row = crate::pyobj! { "leg" => id, "at_mi" => s.at_mi };
    match s.mph {
        Some(mph) => {
            row.insert("mph", Value::Int(i128::from(mph)));
            if let Some(kmh) = s.kmh {
                row.insert("kmh", Value::Int(i128::from(kmh)));
            }
            row.insert("hgv", Value::Bool(s.hgv));
            let source = s.assumed.unwrap_or(source);
            row.insert("source", Value::Str(source.to_string()));
        }
        None => {
            row.insert("mph", Value::Null);
            row.insert("hgv", Value::Bool(false));
        }
    }
    Value::Object(row)
}

#[derive(Default)]
struct Tally {
    selected: usize,
    changed: usize,
    unchanged: usize,
    no_reading: usize,
    hand_set: usize,
    no_archive: usize,
    from_valhalla: usize,
    assumed: usize,
    repaired: usize,
    gaps: usize,
    hgv: usize,
    postings: usize,
    pins: usize,
    pins_agree: usize,
}

pub fn main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &["pbf", "only", "extract-date", "snapshot", "shape-cache"],
            flags: &["write", "valhalla"],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let pbfs: Vec<PathBuf> = args.all("pbf").iter().map(PathBuf::from).collect();
    if pbfs.is_empty() {
        return Err(format!("--pbf is required\n{USAGE}"));
    }
    for path in &pbfs {
        if !path.is_file() {
            return Err(format!("no extract at {}", path.display()));
        }
    }
    let date = match args.value("extract-date") {
        Some(d) => d.to_string(),
        None => pbf::extract_date(&pbfs[0])?
            .ok_or("the extract's header carries no date; pass --extract-date YYYY-MM-DD")?,
    };
    let snapshot = args
        .value("snapshot")
        .unwrap_or(DEFAULT_SNAPSHOT)
        .to_string();
    let only: Option<HashSet<String>> = args.value("only").map(|o| {
        o.split(';')
            .filter(|p| p.contains(':'))
            .map(str::to_string)
            .collect()
    });

    let root = util::repo_root();
    let source = source_root();
    let gameplay_dirs = super::country::gameplay_dirs();
    let mut world = load_world(&source)?;
    // Checked before the extract is read: a bad ledger stops the run early.
    let ledger = corrections::ledger::load_limit_ledger(&source)?;
    let pins = corrections::by_leg(&ledger);
    let lines = crate::world::country::load_archives()?;
    println!(
        "{} archived leg lines; reading {} extract(s) dated {date}",
        lines.len(),
        pbfs.len()
    );
    let canadian = region::canadian_states(&world);
    let mut shapes = route::ShapeCache::load(
        &args
            .value("shape-cache")
            .map_or_else(route::default_cache, PathBuf::from),
    );
    let fetch = args.flag("valhalla");
    // The road of each selected leg the archive does not hold.
    let mut fetched: BTreeMap<String, geo::LegLine> = BTreeMap::new();
    for leg in world
        .get("legs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let id = leg_id(leg);
        if lines.contains_key(&id) || !selected(only.as_ref(), &id) || hand_set(leg) {
            continue;
        }
        match shapes.line(&id, leg, fetch) {
            Ok(Some(line)) => {
                fetched.insert(id, line);
            }
            Ok(None) => {}
            Err(e) => println!("  {id}: {e}; kept as it is"),
        }
        shapes.save()?;
    }
    if !fetched.is_empty() {
        println!("{} legs read along {}", fetched.len(), route::SOURCE);
    }
    let cells = geo::corridor_cells(lines.values().chain(fetched.values()));
    let ways = pbf::read_ways(&pbfs)?;
    let total_ways = ways.len();
    let index = geo::WayIndex::build(ways, &cells);
    println!(
        "{} posted-limit ways in the extracts, {} along the map's roads",
        total_ways,
        index.ways.len()
    );

    if index.ways.is_empty() {
        return Err(
            "no posted-limit way in the extracts lies along any leg; is this the right \
                    extract?"
                .into(),
        );
    }
    let note = world_source_note(&snapshot, &date, "the archived route");
    let valhalla_note = world_source_note(&snapshot, &date, route::SOURCE);
    let mut tally = Tally::default();
    let mut pin_report: Vec<String> = Vec::new();
    let mut pin_errors: Vec<String> = Vec::new();
    let mut full: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for (_, dir) in &gameplay_dirs {
        full.extend(shard_rows(&dir.join("speed_limits.jsonl"))?);
    }
    let legs = world
        .get_mut("legs")
        .and_then(Value::as_array_mut)
        .ok_or("world_source has no legs")?;
    for leg in legs.iter_mut() {
        let id = leg_id(leg);
        if !selected(only.as_ref(), &id) {
            continue;
        }
        tally.selected += 1;
        if hand_set(leg) {
            tally.hand_set += 1;
            continue;
        }
        let (line, note) = match (lines.get(&id), fetched.get(&id)) {
            (Some(line), _) => (line, &note),
            (None, Some(line)) => {
                tally.from_valhalla += 1;
                (line, &valhalla_note)
            }
            (None, None) => {
                tally.no_archive += 1;
                continue;
            }
        };
        let highway = leg.get("highway").map(Value::py_str).unwrap_or_default();
        let miles = leg.get("miles").and_then(Value::as_f64).unwrap_or(0.0);
        let regions = region::LegRegions::of(leg, line, &canadian);
        for border in &regions.borders {
            if let Some(measured) = border
                .measured_mi
                .filter(|m| (m - border.corridor_mi).abs() > 0.5)
            {
                println!(
                    "  {id}: the road crosses the border at mile {measured:.1}; the corridor \
                     says {}",
                    border.corridor_mi
                );
            }
        }
        let samples = bake::bake_leg(&highway, line, miles, &index, &regions);
        full.insert(
            id.clone(),
            samples.iter().map(|s| shard_row(&id, s, note)).collect(),
        );
        let mut profile = samples;
        tally.repaired += bake::repair(&highway, miles, &mut profile);
        if profile.is_empty() {
            tally.no_reading += 1;
            continue;
        }
        tally.postings += profile.iter().filter(|s| s.mph.is_some()).count();
        tally.gaps += profile.iter().filter(|s| s.mph.is_none()).count();
        tally.hgv += profile.iter().filter(|s| s.hgv).count();
        tally.assumed += profile.iter().filter(|s| s.assumed.is_some()).count();
        let mut rows = bake::world_rows(&profile, note);
        if let Some(recs) = pins.get(id.as_str()) {
            for rec in recs {
                let (agrees, text) = corrections::agreement_line(rec, &rows);
                tally.pins += 1;
                tally.pins_agree += usize::from(agrees);
                pin_report.push(text);
            }
            if let Err(e) = corrections::apply_leg(
                leg,
                &mut rows,
                full.get_mut(&id),
                recs,
                Some(line),
                &canadian,
            ) {
                pin_errors.extend(e);
            }
        }
        let rows = Value::Array(rows);
        let corridor = leg
            .as_object_mut()
            .ok_or_else(|| format!("{id} is not an object"))?
            .get_mut("corridor")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| format!("{id} has no corridor"))?;
        if corridor.get("speed_limits") == Some(&rows) {
            tally.unchanged += 1;
        } else {
            tally.changed += 1;
            corridor.insert("speed_limits", rows);
        }
    }
    println!(
        "{} legs read: {} changed, {} the same, {} with no posted way kept as they were, \
         {} set by hand kept, {} with no archived road kept.",
        tally.selected,
        tally.changed,
        tally.unchanged,
        tally.no_reading,
        tally.hand_set,
        tally.no_archive
    );
    println!(
        "New profiles: {} postings ({} from truck limits, {} unposted defaults, assumed), {} \
         coverage gaps; the anchor repair dropped {}. {} legs read along the Valhalla route.",
        tally.postings, tally.hgv, tally.assumed, tally.gaps, tally.repaired, tally.from_valhalla
    );
    if tally.pins > 0 {
        println!(
            "Corrections ledger: {} pinned spans re-applied on re-read legs; OpenStreetMap now \
             agrees with {} and still disagrees with {}.",
            tally.pins,
            tally.pins_agree,
            tally.pins - tally.pins_agree
        );
        for line in &pin_report {
            println!("{line}");
        }
    }
    if !pin_errors.is_empty() {
        return Err(format!(
            "the corrections ledger does not fit the fresh reading; nothing was written:\n  {}",
            pin_errors.join("\n  ")
        ));
    }

    // The screen reads the profiles just baked, on every leg.
    let views: Vec<screen::LegView> = world
        .get("legs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|leg| {
            Some(screen::LegView {
                id: leg_id(leg),
                highway: leg.get("highway").map(Value::py_str).unwrap_or_default(),
                miles: leg.get("miles").and_then(Value::as_f64)?,
                corridor: leg.get("corridor")?,
            })
        })
        .collect();
    // A partial run screens only its own legs and splices them in below.
    let views: Vec<screen::LegView> = match &only {
        Some(o) => views.into_iter().filter(|v| o.contains(&v.id)).collect(),
        None => views,
    };
    let (artifacts, counts) = screen::screen(&views, &lines, &index);
    println!(
        "Screen: {} short drop-and-return postings checked, {} on their highway, {} mixed, \
         {} named ({} kept by a nearby place, {} fold at load); {} on legs with no archived \
         road not checked.",
        counts.candidates,
        counts.on_highway,
        counts.mixed,
        counts.named,
        counts.place_guarded,
        counts.folds,
        counts.skipped_candidates
    );

    if !args.flag("write") {
        println!("(dry run; pass --write to update the map data)");
        return Ok(0);
    }
    save_world(&world, &source)?;
    super::index::main(&[])?;

    let names: Vec<Value> = pbfs
        .iter()
        .map(|p| {
            Value::Str(
                p.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            )
        })
        .collect();
    let all_rows: Vec<Value> = full.into_values().flatten().collect();
    let speed_meta = crate::pyobj! {
        "schema" => 1i64,
        "layer" => "speed_limits",
        "kind" => "read",
        "source" => format!("OpenStreetMap via {snapshot} of {date} (ODbL, (c) OpenStreetMap contributors)"),
        "params" => crate::pyobj! {
            "match_corridor_m" => bake::MATCH_CORRIDOR_M,
            "sample_m" => bake::SAMPLE_M,
            "speed_gap_mi" => bake::SPEED_GAP_MI,
        },
    };
    // Each country's legs go in its own folder. The meta names the extract
    // the whole layer was read from; a partial run keeps it, and each of its
    // rows names its own extract.
    for (folder, rows) in super::country::split_rows(&world, all_rows) {
        let speed_path = super::country::gameplay_dir_of(&folder).join("speed_limits.jsonl");
        if rows.is_empty() && !speed_path.is_file() {
            continue;
        }
        let meta = match (&only, existing_meta(&speed_path)) {
            (Some(_), Some(meta)) => meta,
            _ => speed_meta.clone(),
        };
        util::write_text(&speed_path, &jsonl(meta, &rows))?;
    }

    let names = Value::Array(names);
    if let Some(o) = &only {
        let mut rows: Vec<Value> = Vec::new();
        for (_, dir) in &gameplay_dirs {
            rows.extend(
                shard_rows(&dir.join("limit_artifacts.jsonl"))?
                    .into_iter()
                    .filter(|(leg, _)| !o.contains(leg))
                    .flat_map(|(_, r)| r),
            );
        }
        rows.extend(artifacts.iter().cloned());
        rows.sort_by(|a, b| {
            let key = |r: &Value| {
                (
                    r.get("leg").map(Value::py_str).unwrap_or_default(),
                    r.get("at_mi").and_then(Value::as_f64).unwrap_or(0.0),
                )
            };
            let (ka, kb) = (key(a), key(b));
            ka.0.cmp(&kb.0).then(ka.1.total_cmp(&kb.1))
        });
        // The counts describe the whole map. Named rows and folds are
        // recounted from the files and the loader; the on-highway and mixed
        // verdicts add this run's to the last full run's.
        let us_meta = gameplay_dirs
            .iter()
            .find_map(|(_, dir)| existing_meta(&dir.join("limit_artifacts.jsonl")));
        if let Some(mut meta) = us_meta {
            // The loader folds from the screen files, so the spliced rows go
            // on disk before the reload that counts the folds; the meta is
            // rewritten with the new counts below.
            for (folder, rows) in super::country::split_rows(&world, rows.clone()) {
                let path = super::country::gameplay_dir_of(&folder).join("limit_artifacts.jsonl");
                if rows.is_empty() && !path.is_file() {
                    continue;
                }
                let own = existing_meta(&path).unwrap_or_else(|| meta.clone());
                util::write_text(&path, &jsonl(own, &rows))?;
            }
            let folds = loader_folds(&root)?;
            let old = meta
                .get("counts")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            let n = |k: &str| old.get(k).and_then(Value::as_i64).unwrap_or(0) as usize;
            let on_highway = n("on_highway") + counts.on_highway;
            let mixed = n("mixed") + counts.mixed;
            let named = rows.len();
            let candidates = on_highway + mixed + named;
            let fold_ratio = if candidates == 0 {
                0.0
            } else {
                ff_core::pyfmt::round_py_n(folds as f64 / candidates as f64, 3)
            };
            meta.insert(
                "counts",
                Value::Object(crate::pyobj! {
                    "candidates" => candidates,
                    "on_highway" => on_highway,
                    "mixed" => mixed,
                    "named" => named,
                    "place_guarded" => named.saturating_sub(folds),
                    "folds" => folds,
                    "skipped_candidates" => n("skipped_candidates"),
                    "fold_ratio" => fold_ratio,
                }),
            );
            for (folder, rows) in super::country::split_rows(&world, rows) {
                let path = super::country::gameplay_dir_of(&folder).join("limit_artifacts.jsonl");
                if rows.is_empty() && !path.is_file() {
                    continue;
                }
                let meta = existing_meta(&path).map_or_else(
                    || meta.clone(),
                    |mut own| {
                        if let Some(counts) = meta.get("counts") {
                            own.insert("counts", counts.clone());
                        }
                        own
                    },
                );
                util::write_text(&path, &jsonl(meta, &rows))?;
            }
            println!(
                "Screen rows for the selected legs spliced into the whole-map screen: {named} \
                 named, {folds} fold at load."
            );
        }
    }

    if only.is_none() {
        let mut reasons = Object::new();
        for (k, v) in screen::REASONS {
            reasons.insert(*k, Value::Str((*v).to_string()));
        }
        let fold_ratio = if counts.candidates == 0 {
            0.0
        } else {
            ff_core::pyfmt::round_py_n(counts.folds as f64 / counts.candidates as f64, 3)
        };
        let meta = crate::pyobj! {
            "schema" => 1i64,
            "layer" => "limit_artifacts",
            "kind" => "derived",
            "source" => screen_source_note(&snapshot, &date),
            "reasons" => reasons,
            "params" => crate::pyobj! {
                "max_run_mi" => screen::MAX_RUN_MI,
                "step_mi" => screen::STEP_MI,
                "near_m" => screen::NEAR_M,
                "on_highway_min" => screen::ON_HIGHWAY_MIN,
                "verdict_min" => screen::VERDICT_MIN,
                "place_guard_mi" => ff_core::data::world_constants::LIMIT_ARTIFACT_PLACE_GUARD_MI,
            },
            "inputs" => crate::pyobj! { "extracts" => names, "extract_date" => date.as_str() },
            "counts" => crate::pyobj! {
                "candidates" => counts.candidates,
                "on_highway" => counts.on_highway,
                "mixed" => counts.mixed,
                "named" => counts.named,
                "place_guarded" => counts.place_guarded,
                "folds" => counts.folds,
                "skipped_candidates" => counts.skipped_candidates,
                "fold_ratio" => fold_ratio,
            },
        };
        let mut meta = meta;
        let split = super::country::split_rows(&world, artifacts);
        for (folder, rows) in &split {
            let path = super::country::gameplay_dir_of(folder).join("limit_artifacts.jsonl");
            if rows.is_empty() && !path.is_file() {
                continue;
            }
            util::write_text(&path, &jsonl(meta.clone(), rows))?;
        }
        // The meta's fold count is what the loader folds, as on a partial
        // run. The screen's own count is an estimate: it reads each posting
        // at its rounded mph and keeps no country-line sign, where the loader
        // reads a km/h sign at its own number and keeps the line's first
        // sign, so a named posting near the dwell bar or at a port of entry
        // can stand at load.
        let folds = loader_folds(&root)?;
        if folds != counts.folds {
            println!(
                "Screen: the loader folds {folds} of the {} postings the screen expected to \
                 fold; the meta records the loader's count.",
                counts.folds
            );
            if let Some(Value::Object(c)) = meta.get_mut("counts") {
                c.insert("folds", Value::Int(folds as i128));
                let ratio = if counts.candidates == 0 {
                    0.0
                } else {
                    ff_core::pyfmt::round_py_n(folds as f64 / counts.candidates as f64, 3)
                };
                c.insert("fold_ratio", Value::Float(ratio));
            }
            for (folder, rows) in &split {
                let path = super::country::gameplay_dir_of(folder).join("limit_artifacts.jsonl");
                if rows.is_empty() && !path.is_file() {
                    continue;
                }
                util::write_text(&path, &jsonl(meta.clone(), rows))?;
            }
        }
    }
    println!(
        "Wrote the world source, world_data/ and the gameplay layers. Re-bake world.ffdata next."
    );
    Ok(0)
}

/// How many postings the game's loader folds over the whole map, read from
/// the files just written.
fn loader_folds(root: &std::path::Path) -> Result<usize> {
    let world_now = ff_core::data::world::World::load_from_json(&root.join("data"))
        .map_err(|e| format!("reloading the world to count folds: {e}"))?;
    Ok(world_now
        .legs
        .iter()
        .map(|l| l.corridor().speed_limits_folded)
        .sum())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leg(sources: &[&str]) -> Value {
        let rows: Vec<String> = sources
            .iter()
            .enumerate()
            .map(|(i, s)| {
                format!(r#"{{"at_mi": {i}.0, "mph": 55, "source": "{s}", "hgv": false}}"#)
            })
            .collect();
        pyjson::loads(&format!(
            r#"{{"from": "a", "to": "b", "corridor": {{"speed_limits": [{}]}}}}"#,
            rows.join(", ")
        ))
        .unwrap()
    }

    #[test]
    fn a_ledger_posting_does_not_freeze_its_leg_and_a_hand_set_one_does() {
        let osm = "OpenStreetMap maxspeed tags on the corridor highway ways";
        assert!(!hand_set(&leg(&[osm])));
        assert!(!hand_set(&leg(&[
            osm,
            "Agency read: ADOT, SpeedLimit_2025, read 2026-12-09."
        ])));
        assert!(!hand_set(&leg(&[
            osm,
            "Assumed (statute default): Arizona Revised Statutes, read 2026-12-09."
        ])));
        assert!(hand_set(&leg(&[osm, "Hand-set from a site survey"])));
    }
}
