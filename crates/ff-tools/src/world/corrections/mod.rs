//! `speed-limit-corrections`: apply the corrections ledger
//! (`data/world_source/corrections/speed_limits.jsonl`) to the map.
//!
//! ```text
//! cargo tools speed-limit-corrections            # dry run: what would change
//! cargo tools speed-limit-corrections --write    # write it
//! cargo tools speed-limit-corrections --check    # exit 1 if the map does not match
//! cargo tools speed-limit-corrections --draft spans.jsonl [--out ledger.jsonl]
//! ```
//!
//! `--draft` turns reviewed spans into full ledger records (see [`draft`]);
//! it writes neither the ledger in the tree nor the map.
//!
//! Each ledger record is one span of one leg, checked against the agency
//! that owns the road (see `docs/map-corrections.md` and the README beside
//! the ledger). The command writes the span into `corridor.speed_limits` in
//! the world source and into the gameplay `speed_limits.jsonl` rows, then
//! runs `index-world`. Re-bake `world.ffdata` afterwards.
//!
//! It refuses the whole run, and writes nothing, when a record names a leg
//! that does not exist, sits more than 150 m off the leg's road at either
//! end, overlaps another record, would put a car value over a truck limit,
//! or is a "read" record without its agency, dataset, link and date.
//!
//! `osm-speed-limits` re-reads a ledger leg like any other and then calls
//! [`apply_leg`] again, so a later OpenStreetMap read cannot undo a pin.

pub mod apply;
pub mod draft;
pub mod ledger;

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use apply::{Agreement, RowShape};
use ledger::{Kind, LimitRecord, Verdict};

use super::osm::{self, geo::LegLine, region, route};
use super::{load_world, save_world, source_root};
use crate::cli::{Args, Spec};
use crate::pyjson::{Object, Value};
use crate::util::{self, Result};

const USAGE: &str =
    "usage: speed-limit-corrections [--write | --check | --draft FILE [--out FILE]]";

/// The records of the ledger, by leg id.
pub fn by_leg(ledger: &[LimitRecord]) -> BTreeMap<&str, Vec<&LimitRecord>> {
    let mut out: BTreeMap<&str, Vec<&LimitRecord>> = BTreeMap::new();
    for rec in ledger {
        out.entry(rec.span.leg.as_str()).or_default().push(rec);
    }
    out
}

/// Check one leg's records against the leg and its rows, then apply them
/// to `world_rows` and, where the leg has them, `gameplay_rows`. Returns
/// the miles whose limit changed, or every problem found (and changes
/// nothing).
pub fn apply_leg(
    leg: &Value,
    world_rows: &mut Vec<Value>,
    gameplay_rows: Option<&mut Vec<Value>>,
    records: &[&LimitRecord],
    line: Option<&LegLine>,
    canadian: &HashSet<String>,
) -> std::result::Result<f64, Vec<String>> {
    let id = osm::leg_id(leg);
    let miles = leg.get("miles").and_then(Value::as_f64).unwrap_or(0.0);
    let mut errors = Vec::new();
    let starts: Vec<f64> = records.iter().map(|r| r.span.from_mi).collect();
    for rec in records {
        errors.extend(apply::check_on_leg(rec, leg, line, canadian));
        errors.extend(apply::unposted_end(world_rows, rec, miles, &starts));
        if let Some(rows) = gameplay_rows.as_deref().filter(|r| !r.is_empty()) {
            if let Some(e) = apply::unposted_end(rows, rec, miles, &starts) {
                errors.push(format!("{e} (gameplay speed_limits.jsonl)"));
            }
        }
        errors.extend(apply::truck_guard(world_rows, rec));
        if let Some(rows) = gameplay_rows.as_deref() {
            if let Some(e) = apply::truck_guard(rows, rec) {
                errors.push(format!("{e} (gameplay speed_limits.jsonl)"));
            }
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    for rec in records {
        for (mph, from, to) in apply::truck_limits_standing(world_rows, rec) {
            println!(
                "  {}: the truck limit {mph} read from mile {from} to {to} stands (truck_limit_stands)",
                rec.span.name()
            );
        }
    }
    let mut changed = 0.0;
    for rec in records {
        changed += apply::miles_changed(world_rows, rec, miles);
        *world_rows = apply::apply(world_rows, rec, miles, RowShape::World);
    }
    if let Some(rows) = gameplay_rows {
        if !rows.is_empty() {
            for rec in records {
                *rows = apply::apply(rows, rec, miles, RowShape::Gameplay(&id));
            }
        }
    }
    Ok(changed)
}

/// One line for a record's fresh-reading comparison in `osm-speed-limits`.
pub fn agreement_line(rec: &LimitRecord, fresh: &[Value]) -> (bool, String) {
    let name = rec.span.name();
    let show = |v: &[apply::Reading]| {
        if v.is_empty() {
            return "no posting".to_string();
        }
        v.iter()
            .map(|(m, hgv)| match (m, hgv) {
                (None, _) => "unposted".to_string(),
                (Some(m), true) => format!("{m} (truck)"),
                (Some(m), false) => m.to_string(),
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let pinned = format!("{}{}", rec.mph, if rec.hgv { " (truck)" } else { "" });
    match apply::agreement(fresh, rec) {
        Agreement::Agrees => (
            true,
            format!("  {name}: OpenStreetMap now agrees with the pinned {pinned}"),
        ),
        Agreement::Disagrees(values) => {
            let what =
                if rec.span.verdict == Verdict::Rejected && values != apply::replaced_values(rec) {
                    "a reading different from the one refused; check it"
                } else {
                    "still disagrees"
                };
            (
                false,
                format!(
                    "  {name}: OpenStreetMap reads {} against the pinned {pinned}: {what}; the ledger wins",
                    show(&values)
                ),
            )
        }
    }
}

/// The road the placement check measures against: the archived line, else
/// the cached route `osm-speed-limits` read the leg along.
fn line_for(
    id: &str,
    leg: &Value,
    archives: &std::collections::HashMap<String, LegLine>,
    shapes: &mut route::ShapeCache,
) -> Option<LegLine> {
    archives
        .get(id)
        .cloned()
        .or_else(|| shapes.line(id, leg, false).ok().flatten())
}

fn corridor_rows(leg: &Value) -> Vec<Value> {
    leg.get("corridor")
        .and_then(|c| c.get("speed_limits"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn set_corridor_rows(leg: &mut Value, rows: Vec<Value>) -> Result<()> {
    let id = osm::leg_id(leg);
    let corridor = leg
        .as_object_mut()
        .and_then(|o| o.get_mut("corridor"))
        .and_then(Value::as_object_mut)
        .ok_or_else(|| format!("{id} has no corridor"))?;
    corridor.insert("speed_limits", Value::Array(rows));
    Ok(())
}

/// The gameplay file's text with these legs' rows replaced, in the order
/// `osm-speed-limits` writes it.
fn gameplay_text(path: &Path, legs: &BTreeMap<String, Vec<Value>>) -> Result<Option<String>> {
    let Some(meta) = osm::existing_meta(path) else {
        return Ok(None);
    };
    let mut rows = osm::shard_rows(path)?;
    let mut touched = false;
    for (id, new) in legs {
        if let Some(old) = rows.get_mut(id) {
            if old != new {
                *old = new.clone();
                touched = true;
            }
        }
    }
    if !touched {
        return Ok(None);
    }
    let all: Vec<Value> = rows.into_values().flatten().collect();
    Ok(Some(osm::jsonl(meta, &all)))
}

pub fn main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &["draft", "out"],
            flags: &["write", "check"],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let (write, check) = (args.flag("write"), args.flag("check"));
    let draft_from = args.value("draft").map(std::path::PathBuf::from);
    if usize::from(write) + usize::from(check) + usize::from(draft_from.is_some()) > 1 {
        return Err(format!(
            "--write, --check and --draft do not go together\n{USAGE}"
        ));
    }
    if args.value("out").is_some() && draft_from.is_none() {
        return Err(format!("--out goes with --draft\n{USAGE}"));
    }
    let source = source_root();
    let ledger = ledger::load_limit_ledger(&source)?;
    let mut world: Object = load_world(&source)?;
    let canadian = region::canadian_states(&world);
    let archives = crate::world::country::load_archives()?;
    let mut shapes = route::ShapeCache::load(&route::default_cache());
    let gameplay_dirs = crate::world::country::gameplay_dirs();
    let mut gameplay: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for (_, dir) in &gameplay_dirs {
        gameplay.extend(osm::shard_rows(&dir.join("speed_limits.jsonl"))?);
    }

    if let Some(candidates) = draft_from {
        let mut legs: BTreeMap<String, Value> = BTreeMap::new();
        let mut lines: std::collections::HashMap<String, LegLine> =
            std::collections::HashMap::new();
        for leg in world
            .get("legs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let id = osm::leg_id(leg);
            if let Some(line) = line_for(&id, leg, &archives, &mut shapes) {
                lines.insert(id.clone(), line);
            }
            legs.insert(id, leg.clone());
        }
        let map = draft::MapView {
            legs: &legs,
            lines: &lines,
            gameplay: &gameplay,
            canadian: &canadian,
        };
        let out = args.value("out").map(Path::new);
        return draft::run(&candidates, out, &source, &ledger, &map);
    }

    let records = by_leg(&ledger);
    let legs = world
        .get_mut("legs")
        .and_then(Value::as_array_mut)
        .ok_or("world_source has no legs")?;
    let mut errors = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut changed_legs: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut corridor_changed = 0;
    let mut miles_changed = 0.0;
    for leg in legs.iter_mut() {
        let id = osm::leg_id(leg);
        let Some(recs) = records.get(id.as_str()) else {
            continue;
        };
        seen.insert(id.clone());
        let line = line_for(&id, leg, &archives, &mut shapes);
        let old = corridor_rows(leg);
        let mut rows = old.clone();
        let mut play = gameplay.get(&id).cloned();
        match apply_leg(
            leg,
            &mut rows,
            play.as_mut(),
            recs,
            line.as_ref(),
            &canadian,
        ) {
            Ok(miles) => {
                miles_changed += miles;
                for rec in recs {
                    println!(
                        "  {}: reads {} mph{} ({}, from {}{}): {}",
                        rec.span.name(),
                        rec.mph,
                        rec.kmh.map_or(String::new(), |k| format!(", {k} km/h")),
                        match rec.span.kind {
                            Kind::Read => "agency read",
                            Kind::Assumed => "assumed",
                            Kind::Derived => "derived, lower of two sources",
                        },
                        rec.span.origin.as_str(),
                        match rec.span.verdict {
                            Verdict::Rejected => ", a refused re-read",
                            Verdict::Confirmed => ", confirms the map's number",
                            Verdict::Corrected => "",
                        },
                        if rec.span.url.is_empty() {
                            "no link"
                        } else {
                            &rec.span.url
                        }
                    );
                    if !rec.span.note.is_empty() {
                        println!("    {}", rec.span.note);
                    }
                }
                if rows != old {
                    corridor_changed += 1;
                    set_corridor_rows(leg, rows)?;
                }
                if let Some(play) = play {
                    if gameplay.get(&id) != Some(&play) {
                        changed_legs.insert(id, play);
                    }
                }
            }
            Err(e) => errors.extend(e),
        }
    }
    for id in records.keys() {
        if !seen.contains(*id) {
            for rec in &records[id] {
                errors.push(format!(
                    "{}: no such leg in the world source",
                    rec.span.name()
                ));
            }
        }
    }
    if !errors.is_empty() {
        return Err(format!(
            "the corrections ledger does not fit the map; nothing was written:\n  {}",
            errors.join("\n  ")
        ));
    }

    let count = |kind: Kind| ledger.iter().filter(|r| r.span.kind == kind).count();
    let (read, assumed, derived) = (
        count(Kind::Read),
        count(Kind::Assumed),
        count(Kind::Derived),
    );
    let (confirmed, confirmed_mi) = ledger
        .iter()
        .filter(|r| r.span.verdict == Verdict::Confirmed)
        .fold((0, 0.0), |(n, m), r| {
            (n + 1, m + r.span.to_mi - r.span.from_mi)
        });
    println!(
        "{} records: {} legs and {:.1} miles change; {} gameplay legs change. Read {read}, \
         derived {derived}, assumed {assumed}. Corrected or rejected {}; confirmed \
         {confirmed}, {confirmed_mi:.1} miles.",
        ledger.len(),
        corridor_changed,
        miles_changed,
        changed_legs.len(),
        ledger.len() - confirmed
    );
    if assumed > read {
        println!(
            "WARNING: most of this ledger is ASSUMED ({assumed} of {}): statute defaults, \
             not values an agency publishes.",
            ledger.len()
        );
    }
    let mut gameplay_files: Vec<(std::path::PathBuf, String)> = Vec::new();
    for (_, dir) in &gameplay_dirs {
        let path = dir.join("speed_limits.jsonl");
        if let Some(text) = gameplay_text(&path, &changed_legs)? {
            gameplay_files.push((path, text));
        }
    }
    if check {
        if corridor_changed == 0 && gameplay_files.is_empty() {
            println!("The map matches the corrections ledger.");
            return Ok(0);
        }
        println!(
            "The map does not match the corrections ledger; run `cargo tools \
             speed-limit-corrections --write`."
        );
        return Ok(1);
    }
    if !write {
        println!("(dry run; pass --write to update the map data)");
        return Ok(0);
    }
    save_world(&world, &source)?;
    super::index::main(&[])?;
    for (path, text) in &gameplay_files {
        util::write_text(path, text)?;
    }
    println!(
        "Wrote the world source, world_data/ and the gameplay layer. Re-bake world.ffdata next."
    );
    Ok(0)
}
