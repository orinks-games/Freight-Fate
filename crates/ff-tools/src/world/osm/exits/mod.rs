//! `osm-exits`: re-read every leg's exits and their ramps from a fresh
//! OpenStreetMap extract.
//!
//! ```text
//! cargo tools osm-exits --pbf us-highways.osm.pbf --extract-date 2026-10-19 \
//!     --snapshot "OpenStreetMap planet file"            # dry run
//! cargo tools osm-exits --pbf us-highways.osm.pbf ... --write
//! cargo tools osm-exits --pbf texas-latest.osm.pbf --only a:b;c:d
//! ```
//!
//! A port of the deleted `tools/build_interchanges.py` (exits, signs, mile)
//! and its `--ramp-controls` mode (`tools/build_interchanges_rampcontrols.py`:
//! far end, terminal control, advisory speed, ramp length and the terminal
//! node the street chains start from), in one pass over one extract so the
//! exits and their ramps can no longer come from different OSM sets. See
//! [`discover`] and [`ramps`] for what changed from the Python.
//!
//! Each Interstate leg, each Canadian leg, and each other leg that already
//! carries exits, is read against its archived road
//! (`world_data/<country>/geometry/`). A leg with no
//! archived road keeps what it has. What the run keeps from the old data:
//!
//! * an exit record whose `source` is not this tool's read (or the Python's
//!   it replaces) was set by hand, and stays; so does any ramp fact on a
//!   re-read exit whose source is not ours (the hand-set rule of
//!   `osm-speed-limits`);
//! * a ramp terminal a baked street chain starts from (a facility's exit
//!   chain or a road stop's approach) when the new read ends that ramp
//!   somewhere else: the chain is keyed by the node, so moving it would cut
//!   the chain off. Its source says so, and the report counts them, until
//!   the street chains are re-baked from the same extract;
//! * an old exit the read does not find again, when a road stop or a street
//!   chain is keyed to it, whole (a fresh exit crowding it gives way);
//! * an old numbered exit the read produced no exit with that number for,
//!   when the extract still maps a junction with its number within a
//!   kilometre of its place, whole, the same way: the read lost it, the map
//!   did not;
//! * road stops stay linked to their exit (`interchange_mi`): a stop whose
//!   exit is re-read follows it to its new mile, and one whose exit is gone
//!   loses the link and keeps its signed number.
//!
//! Exits are spaced for speech an interchange at a time: the two sides of
//! one numbered interchange are kept or dropped together, at the old exit's
//! mile where the leg had one ([`spacing`]). The report ends with the
//! junction audit ([`audit`]): each way of travel's numbered junctions, how
//! many became records, and the named reason for each that did not; every
//! junction that is not a record is listed in
//! `target/osm-exits/junction-audit.jsonl`.
//!
//! With `--write` it writes the world source, the `ramp_length_bake` meta
//! and then runs `index-world`. Re-bake `world.ffdata` afterwards.

pub mod audit;
pub mod discover;
pub mod holes;
pub mod ramps;
pub mod read;
pub mod record;
pub mod sign_read;
pub mod sign_text;
pub mod sources;
pub mod spacing;
pub mod topo;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::LazyLock;

use ff_core::data::pavement::Ways;
use regex::Regex;

use super::geo::haversine_m;
use super::pbf;
use crate::cli::{Args, Spec};
use crate::pyjson::{self, Value};
use crate::util::Result;
use crate::world::{load_world, save_world, source_root};
use discover::{DiscoverCounts, JunctionIndex, Snapper};
use ramps::RampCounts;
use record::{Carry, Sources};

const USAGE: &str = "usage: osm-exits --pbf FILE [--pbf FILE ...] [--only from:to;from:to] \
                     [--extract-date YYYY-MM-DD] [--snapshot NAME] [--any-label] [--write]";

const DEFAULT_SNAPSHOT: &str = "Geofabrik extract";

static INTERSTATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^I-\d+$").unwrap());
/// A leg labelled for a named freeway (the New Jersey Turnpike, the Garden
/// State Parkway, the Atlantic City Expressway) has numbered exits as an
/// Interstate does.
static NAMED_FREEWAY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(turnpike|parkway|expressway|thruway|freeway)\b").unwrap());

/// Whether a leg is read for exits. An Interstate, a named freeway, a leg
/// that already carries exits, and a Canadian leg are; `--any-label` reads
/// every leg in `--only` (a US or state highway that is a freeway for part
/// of its length, as NJ 55 is), and exits appear only where it is one.
fn reads_exits(highway: &str, has_exits: bool, canadian: bool, any_label: bool) -> bool {
    INTERSTATE.is_match(highway)
        || NAMED_FREEWAY.is_match(highway)
        || has_exits
        || canadian
        || any_label
}

/// The state or province (its English name, as `state_miles` spells it)
/// at a mile of the leg, from the leg's own crossings
/// (`corridor.state_crossings`), starting from its first state.
pub fn state_at(leg: &Value, mi: f64) -> String {
    let corridor = leg.get("corridor");
    let mut state = corridor
        .and_then(|c| c.get("state_miles"))
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|s| s.get("state"))
        .map(Value::py_str)
        .unwrap_or_default();
    for crossing in corridor
        .and_then(|c| c.get("state_crossings"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let at = crossing
            .get("at_mi")
            .and_then(Value::as_f64)
            .unwrap_or(f64::MAX);
        if at <= mi {
            state = crossing.get("state").map(Value::py_str).unwrap_or_default();
        }
    }
    state
}

/// French on a stretch of the leg inside Quebec, as signed there; English
/// elsewhere.
fn sign_language_at(leg: &Value, mi: f64) -> sign_text::SignLanguage {
    if state_at(leg, mi) == "Quebec" {
        sign_text::SignLanguage::French
    } else {
        sign_text::SignLanguage::English
    }
}

fn leg_id(leg: &Value) -> String {
    let end = |k| leg.get(k).map(Value::py_str).unwrap_or_default();
    format!("{}:{}", end("from"), end("to"))
}

/// Every OSM node a baked street chain starts from: the key a re-read must
/// not move under it.
fn chain_terminals(root: &std::path::Path, world: &pyjson::Object) -> Result<HashSet<i64>> {
    fn walk(v: &Value, out: &mut HashSet<i64>) {
        match v {
            Value::Object(o) => {
                if let Some(n) = o.get("terminal_node").and_then(Value::as_i64) {
                    out.insert(n);
                }
                for x in o.values() {
                    walk(x, out);
                }
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = HashSet::new();
    let approaches = root.join("data/facility_approaches.json");
    if approaches.is_file() {
        walk(&pyjson::load_path(&approaches)?, &mut out);
    }
    for leg in world
        .get("legs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        for stop in leg
            .get("stops")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(chains) = stop.get("approach_chains") {
                walk(chains, &mut out);
            }
        }
    }
    Ok(out)
}

#[derive(Default)]
struct Tally {
    selected: usize,
    not_eligible: usize,
    no_archive: usize,
    changed: usize,
    unchanged: usize,
    cleared: Vec<String>,
    old_exits: usize,
    new_exits: usize,
    matched: usize,
    hand_set: usize,
    carry: Carry,
    stops_moved: usize,
    stops_kept: usize,
    stops_unlinked: usize,
}

pub fn main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &["pbf", "only", "extract-date", "snapshot"],
            flags: &["write", "any-label"],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let any_label = args.flag("any-label");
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

    let root = crate::util::repo_root();
    let source = source_root();
    let mut world = load_world(&source)?;
    let lines = crate::world::country::load_archives()?;
    let terminals_in_use = chain_terminals(&root, &world)?;
    println!(
        "{} archived leg lines, {} street-chain terminals; reading {} extract(s) dated {date}",
        lines.len(),
        terminals_in_use.len(),
        pbfs.len()
    );
    // The OSM ways the legs' lane segments say the archived routes follow:
    // their road numbers tell the leg's own road from a parallel one.
    let lane_way = |seg: &Value| seg.get("osm_way").and_then(Value::as_i64);
    let wanted_ways: HashSet<i64> = world
        .get("legs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|leg| leg.get("corridor")?.get("lane_segments")?.as_array())
        .flatten()
        .filter_map(lane_way)
        .collect();
    let mut net = read::read_network(&pbfs, &wanted_ways)?;
    let way_roads = std::mem::take(&mut net.way_roads);
    let junctions = std::mem::take(&mut net.junctions);
    let neighbours = std::mem::take(&mut net.junction_neighbours);
    let topo = topo::Topo::build(net);
    let index = JunctionIndex::new(&junctions);
    println!(
        "Ramp graph: {} gores over {} ramp ways ({} with no oneway tag, read as drawn forward)",
        topo.gore_count,
        topo.links.len(),
        topo.untagged_oneway
    );
    if topo.gore_count == 0 || junctions.is_empty() {
        return Err("no motorway exit in the extracts; is this the right extract?".into());
    }

    let sources = Sources::new(&snapshot, &date);
    let mut tally = Tally::default();
    let mut found = DiscoverCounts::default();
    let mut ramp_counts = RampCounts::default();
    let mut audit = audit::Audit::default();
    let mut hole_lines: Vec<String> = Vec::new();
    let mut hole_counts: std::collections::BTreeMap<(&'static str, &'static str), usize> =
        Default::default();
    // A hand-kept exit stands in for the number it replaces, so that
    // number's interchange must survive the spacing for the ledger to find.
    let kept_by_hand = crate::world::layers::exits_kept::load()?;
    let world_view = world.clone();
    let legs = world
        .get_mut("legs")
        .and_then(Value::as_array_mut)
        .ok_or("world_source has no legs")?;
    for leg in legs.iter_mut() {
        let id = leg_id(leg);
        if only.as_ref().is_some_and(|o| !o.contains(&id)) {
            continue;
        }
        tally.selected += 1;
        let highway = leg.get("highway").map(Value::py_str).unwrap_or_default();
        let old: Vec<Value> = leg
            .get("corridor")
            .and_then(|c| c.get("interchanges"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        // Canada has no Interstates: its freeways (Hwy 1 through the Lower
        // Mainland, the 401) are provincial routes, so a Canadian leg is
        // read whatever its label, and finds exits only where it is one.
        let canadian = crate::world::country::leg_touches(&world_view, leg, "CA");
        if !reads_exits(
            &highway,
            !old.is_empty(),
            canadian,
            any_label && only.is_some(),
        ) {
            tally.not_eligible += 1;
            continue;
        }
        let Some(line) = lines.get(&id) else {
            tally.no_archive += 1;
            continue;
        };
        let miles = leg.get("miles").and_then(Value::as_f64).unwrap_or(0.0);
        let snapper = Snapper::new(line, miles);
        let candidates = index.along(&snapper);
        let roads: Vec<discover::RoadStretch> = leg
            .get("corridor")
            .and_then(|c| c.get("lane_segments"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|seg| {
                Some(discover::RoadStretch {
                    start_mi: seg.get("start_mi")?.as_f64()?,
                    end_mi: seg.get("end_mi")?.as_f64()?,
                    road: way_roads.get(&lane_way(seg)?)?.clone(),
                })
            })
            .collect();
        let mut fates = Vec::new();
        let exits = discover::exit_nodes(
            &candidates,
            &neighbours,
            &topo.locs,
            &snapper,
            miles,
            &roads,
            &mut found,
            &mut fates,
        );
        let found_here: Vec<(String, f64, f64)> = exits
            .iter()
            .filter(|e| !e.exit_ref.is_empty() && sign_read::has_own_ramp(&topo, e, &snapper))
            .flat_map(|e| e.nodes.iter().map(|n| (e.exit_ref.clone(), n.1, n.2)))
            .collect();
        let stop_miles: Vec<f64> = leg
            .get("stops")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|s| s.get("interchange_mi").and_then(Value::as_f64))
            .collect();
        let mut known = spacing::known_exits(&old, &stop_miles, &terminals_in_use);
        known.extend(
            kept_by_hand
                .iter()
                .filter(|k| k.leg == id && !k.replaces.is_empty())
                .map(|k| (k.replaces.split_whitespace().collect(), k.at_mi, 3)),
        );
        // The old numbered exits whose number a junction the read took for
        // the leg's own (on its road, with a ramp of its own) still carries
        // within a kilometre of their place on the line: the read found the
        // exit, and the spacing or the merge lost it.
        let still_mapped: Vec<(String, f64)> = record::old_numbered(&old)
            .into_iter()
            .filter(|(r, mi)| {
                let (lat, lon) = line.point_at(*mi, miles);
                found_here.iter().any(|(n, jlat, jlon)| {
                    n == r && haversine_m(lat, lon, *jlat, *jlon) <= record::STILL_MAPPED_M
                })
            })
            .collect();
        // A side the spacing dropped for a rival that the merge then left
        // out has no exit that way within two miles: read the leg again
        // with that side first, until none is left so (at most a few
        // passes; each pass only adds sides).
        let (ramps_before, carry_before) = (ramp_counts, tally.carry);
        let mut dropped;
        let mut merged;
        let mut pass = 0;
        loop {
            ramp_counts = ramps_before;
            tally.carry = carry_before;
            dropped = Vec::new();
            let fresh = record::read_leg(
                &topo,
                &snapper,
                exits.clone(),
                &record::LegRoad {
                    highway: &highway,
                    lang_at: &|mi| sign_language_at(leg, mi),
                },
                &known,
                &sources,
                &mut ramp_counts,
                &mut dropped,
            );
            let next = record::merge(
                &old,
                fresh,
                &stop_miles,
                &terminals_in_use,
                &still_mapped,
                &sources,
                &mut tally.carry,
            );
            merged = next;
            let lonely: Vec<(String, f64, usize)> = dropped
                .iter()
                .filter(|d| d.why == spacing::SPACED && !d.exit_ref.is_empty())
                .filter(|d| !spacing::serves_near(&merged.records, d.ways, d.at_mi))
                .map(|d| (d.exit_ref.clone(), d.at_mi, 4))
                .collect();
            pass += 1;
            if lonely.is_empty() || pass == 4 {
                break;
            }
            known.extend(lonely);
        }
        dropped.extend(merged.crowded_out.iter().cloned());
        audit.leg(&id, &fates, &dropped, &merged.records);
        let view = holes::LegView {
            topo: &topo,
            snapper: &snapper,
            line,
            miles,
            fates: &fates,
        };
        for hole in holes::holes(&old, &merged.records, &view) {
            let why = hole
                .proof
                .unwrap_or("kept: the read cannot show it is gone");
            *hole_counts.entry((hole.ways.name(), why)).or_default() += 1;
            let line = crate::pyjson::Object(vec![
                ("leg".into(), Value::Str(id.clone())),
                ("ways".into(), Value::Str(hole.ways.name().to_string())),
                ("at_mi".into(), Value::Float(hole.at_mi)),
                (
                    "proof".into(),
                    hole.proof.map_or(Value::Null, |p| Value::Str(p.into())),
                ),
                ("exit".into(), Value::Object(hole.record)),
            ]);
            hole_lines.push(crate::pyjson::dumps(
                &Value::Object(line),
                &crate::pyjson::Options::compact().unicode(),
            ));
        }
        tally.old_exits += old.len();
        tally.new_exits += merged.records.len();
        tally.matched += merged.matched;
        tally.hand_set += merged.hand_set;
        if merged.records.is_empty() && !old.is_empty() {
            tally.cleared.push(format!("{id} ({} exits)", old.len()));
        }
        // Road stops follow their exit.
        if let Some(stops) = leg
            .as_object_mut()
            .and_then(|o| o.get_mut("stops"))
            .and_then(Value::as_array_mut)
        {
            for stop in stops.iter_mut() {
                let Some(stop) = stop.as_object_mut() else {
                    continue;
                };
                let Some(mi) = stop.get("interchange_mi").and_then(Value::as_f64) else {
                    continue;
                };
                // A stop for the drive back follows its exit's reverse
                // record; any other follows the forward one (the game finds
                // the other side's record of the interchange from it).
                let reverse_only = stop
                    .get("directions")
                    .and_then(Value::as_array)
                    .is_some_and(|d| {
                        d.iter().all(|w| w.as_str() == Some("reverse")) && !d.is_empty()
                    });
                let wanted = if reverse_only {
                    Ways::Reverse
                } else {
                    Ways::Forward
                };
                match merged
                    .moved
                    .iter()
                    .find(|(old_mi, _)| (old_mi - mi).abs() <= 1e-6)
                {
                    Some((_, to)) if !to.is_empty() => {
                        let new_mi = to
                            .iter()
                            .find(|(w, _)| *w == wanted)
                            .or_else(|| to.iter().find(|(w, _)| *w == Ways::Both))
                            .unwrap_or(&to[0])
                            .1;
                        if (new_mi - mi).abs() <= 1e-6 {
                            tally.stops_kept += 1;
                        } else {
                            stop.insert("interchange_mi", Value::Float(new_mi));
                            tally.stops_moved += 1;
                        }
                    }
                    Some(_) => {
                        stop.remove("interchange_mi");
                        tally.stops_unlinked += 1;
                    }
                    None => tally.stops_kept += 1,
                }
            }
        }
        let rows = Value::Array(merged.records);
        let corridor = leg
            .as_object_mut()
            .ok_or_else(|| format!("{id} is not an object"))?
            .get_mut("corridor")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| format!("{id} has no corridor"))?;
        if corridor.get("interchanges") == Some(&rows) {
            tally.unchanged += 1;
        } else {
            tally.changed += 1;
            corridor.insert("interchanges", rows);
        }
    }

    report(&tally, &found, &ramp_counts);
    println!("Junction audit, each way of travel:");
    for line in audit.report() {
        println!("{line}");
    }
    let audit_path = root.join("target/osm-exits/junction-audit.jsonl");
    if let Some(dir) = audit_path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let mut text = audit.lines.join("\n");
    text.push('\n');
    std::fs::write(&audit_path, text).map_err(|e| format!("{}: {e}", audit_path.display()))?;
    println!(
        "  every junction that is not a record: {}",
        audit_path.display()
    );
    println!("Old exits with no exit for one way within two miles:");
    for ((ways, why), n) in &hole_counts {
        println!("  {ways}: {n} {why}");
    }
    let holes_path = root.join("target/osm-exits/exit-holes.jsonl");
    let mut text = hole_lines.join("\n");
    text.push('\n');
    std::fs::write(&holes_path, text).map_err(|e| format!("{}: {e}", holes_path.display()))?;
    println!("  each one: {}", holes_path.display());
    // The meta describes the whole map's ramp read, so a partial run leaves it.
    if only.is_none() {
        let meta = record::layer_meta(&world, &sources, &ramp_counts, &tally.carry, &pbfs);
        world.insert("ramp_length_bake", Value::Object(meta));
    }
    if !args.flag("write") {
        println!("(dry run; pass --write to update the map data)");
        return Ok(0);
    }
    save_world(&world, &source)?;
    super::super::index::main(&[])?;
    println!("Wrote the world source and world_data/. Re-bake world.ffdata next.");
    Ok(0)
}

fn report(t: &Tally, found: &DiscoverCounts, r: &RampCounts) {
    println!(
        "{} legs read: {} changed, {} the same; {} not Interstates and with no exits, {} with \
         no archived road, kept as they were.",
        t.selected, t.changed, t.unchanged, t.not_eligible, t.no_archive
    );
    println!(
        "Exits: {} before, {} after; {} re-read exits matched an old one by number and mile, \
         {} set by hand kept.",
        t.old_exits, t.new_exits, t.matched, t.hand_set
    );
    println!(
        "Junctions: {} within {} m of a leg's road ({} m on its own numbered road); dropped: {} on no motorway or trunk way, \
         {} on a crossing road, {} on a numbered road beside the leg's own, {} within a mile of \
         a leg end; {} exit numbers seen twice on one leg and kept as two exits.",
        found.near_line,
        discover::CORRIDOR_M,
        discover::FAR_CARRIAGEWAY_M,
        found.off_mainline,
        found.crossing_road,
        found.other_road,
        found.at_leg_end,
        found.split_numbers
    );
    if !t.cleared.is_empty() {
        println!(
            "{} legs found no exit junction on their road and were cleared: {}",
            t.cleared.len(),
            t.cleared.join(", ")
        );
    }
    println!(
        "Ramps over {} exits: {} merge onto a motorway ({} given control none, derived), {} \
         end at a surface road, {} had no gore in range.",
        r.exits, r.far_motorway, r.none_derived, r.far_surface, r.no_gore
    );
    println!(
        "  Controls: {} read at the walked terminal ({} exits end at a yield or roundabout), \
         {} exit-wide reads, {} read signals or stops at a proven merge (kept, no far end).",
        r.terminal_reads, r.yieldish, r.wide_reads, r.contradictions
    );
    println!(
        "  Ramp ends: {} exits both ways, {} one way. Lengths: {} gores measured, {} too \
         short and {} too long dropped, {} reached no end.",
        r.both_terminals, r.one_terminal, r.gores_measured, r.too_short, r.too_long, r.unmeasured
    );
    println!(
        "Kept: {} ramp facts set by hand; {} ramp ends a street chain starts from, where the \
         new read ends elsewhere; {} two-way exits kept for the one way whose ramp end a street \
         chain starts from; {} exits the read did not find again, whole, because a road \
         stop or a street chain is keyed to them; {} numbered exits the read did not produce, \
         whole, because the extract still maps their number within {} m of their place.",
        t.carry.hand_set_facts,
        t.carry.chain_terminals_kept,
        t.carry.chain_ends_kept_one_way,
        t.carry.exits_kept_for_links,
        t.carry.exits_kept_still_mapped,
        record::STILL_MAPPED_M
    );
    println!(
        "Road stops: {} followed their exit to a new mile, {} unchanged, {} lost the link \
         (their exit is gone).",
        t.stops_moved, t.stops_kept, t.stops_unlinked
    );
}

#[cfg(test)]
mod tests {
    use super::reads_exits;

    #[test]
    fn interstates_and_named_freeways_are_read_for_exits() {
        assert!(reads_exits("I-295", false, false, false));
        assert!(reads_exits("New Jersey Turnpike", false, false, false));
        assert!(reads_exits("Garden State Parkway", false, false, false));
        assert!(reads_exits("Atlantic City Expressway", false, false, false));
        assert!(!reads_exits("US-40", false, false, false));
        assert!(reads_exits("NJ-55", false, false, true));
        assert!(reads_exits("US-40", true, false, false));
    }
}
