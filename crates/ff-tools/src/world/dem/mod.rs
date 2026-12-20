//! `dem-profile`: read a leg's ground profile from a real elevation model
//! and compare it with the grades the map stores.
//!
//! ```text
//! cargo tools dem-profile [--only a:b;c:d] [--pbf roads.osm.pbf[,more.osm.pbf]]
//!                         [--usgs third|one] [--margin 2.0]
//!                         [--out DIR] [--compare FILE.md]
//! ```
//!
//! The stored grades of Canadian and Alaska legs came from Valhalla's
//! `/height`, a tileset nobody has checked against a survey. This samples
//! Natural Resources Canada's MRDEM-30 (Canada) and USGS 3DEP (Alaska) along
//! the leg's archived road at the spacing the grade builder uses
//! ([`grades::ELEVATION_STEP_MI`]), bridges over the stretches OpenStreetMap
//! tags as a bridge or tunnel (`--pbf`; see [`mask`]), runs the same
//! quarter-mile grade rule, and writes the profile to `--out` (default
//! `.route-cache/dem/profiles/`). It is kept apart from the Valhalla reading
//! so the two can be compared. `--compare` writes a table of every leg: the
//! total climb and the steepest one-mile grade each profile gives, and the
//! miles where their one-mile grades differ by more than `--margin` points.
//! It changes the map only with `--write`, which stores the model's grade
//! segments and elevation samples ([`samples`]) on the legs it read,
//! labelled with the model and the date, then runs `index-world`.
//!
//! Without `--only` it reads every leg that starts in Canada or Alaska or crosses into Canada.

pub mod cog;
pub mod lcc;
pub mod mask;
pub mod model;
pub mod profile;
pub mod samples;
pub mod snap;
pub mod terrain;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use rayon::prelude::*;

use super::layers::{leg_id, leg_miles, Only, Run};
use super::reroute::grades;
use crate::cli::{Args, Spec};
use crate::pyjson::Value;
use crate::util::{self, Result};
use model::{Models, Source, Usgs};
use profile::{disagreement, measures, tenths, Measures, Profile};

const USAGE: &str = "usage: dem-profile [--only from:to;from:to] [--pbf FILE] [--usgs third|one] \
                     [--margin POINTS] [--out DIR] [--compare FILE.md] [--threads N] \
                     [--snap-limit M] [--snap-stats FILE.tsv] [--write]";

/// How far an archived point may be from the leg's own road and still be
/// moved onto it. Calibrated on every Canadian and Alaska leg
/// (2026-12-11, 577,885 points with the road within 500 m): a snap that
/// jumps to another road shows as a step to its neighbours' snaps more
/// than 50 percent off the archived step. That share is under 3 percent
/// to 70 m, 10 to 11 percent from 80 to 86 m, then 19 percent at 86 to
/// 88 m, 25 at 88 to 90 and about 50 past 90, where the nearest numbered
/// road is a chance one. The widest bend chords seen on the lidar check
/// were 84 m off the road.
pub const SNAP_LIMIT_M: f64 = 86.0;

/// A leg whose points mostly kept their archived place is printed loudly.
pub const LOUD_FALLBACK: f64 = 0.5;

/// Default disagreement margin: two percentage points of grade, held over
/// a mile. A loaded truck feels a two-point change on a mile-long pull (it
/// is a gear on a climb), and it is well past the half-point either model
/// can carry over a mile of 30 m cells.
const MARGIN_PTS: f64 = 2.0;

/// Does this leg belong to the task: it starts in Canada or Alaska, or it
/// crosses into Canada from the lower 48 (Blaine to Surrey, Detroit to
/// Windsor). A border leg filed in a US shard runs partly on Canadian
/// ground, which the lower 48's Valhalla heights do not cover as well.
pub fn is_north(world: &crate::pyjson::Object, leg: &Value) -> bool {
    if super::country::leg_touches(world, leg, "CA") {
        return true;
    }
    let from = leg.get("from").and_then(Value::as_str).unwrap_or_default();
    world
        .get("cities")
        .and_then(|c| c.get(from))
        .and_then(|c| c.get("state"))
        .and_then(Value::as_str)
        == Some("AK")
}

/// The stored grade segments as `(start, end, grade)`.
pub fn stored_segments(leg: &Value) -> Vec<(f64, f64, f64)> {
    leg.get("corridor")
        .and_then(|c| c.get("grade_segments"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| {
            Some((
                s.get("start_mi")?.as_f64()?,
                s.get("end_mi")?.as_f64()?,
                s.get("avg_grade_pct")?.as_f64()?,
            ))
        })
        .collect()
}

/// One leg of the comparison.
pub struct Row {
    pub id: String,
    pub miles: f64,
    pub stored: Measures,
    pub model: Measures,
    pub disagree_mi: f64,
    pub worst: f64,
    pub worst_at: f64,
    pub bridge_mi: f64,
    pub tunnel_mi: f64,
    pub holes: usize,
    /// Points read on the archived road, not the OpenStreetMap road.
    pub fell_back: usize,
    pub points: usize,
    pub sources: String,
    pub stored_terrain: String,
}

fn source_word(s: &Option<Source>) -> &'static str {
    match s {
        Some(Source::Mrdem) => "MRDEM",
        Some(Source::Usgs) => "3DEP",
        None => "none",
    }
}

fn profile_json(id: &str, miles: f64, p: &Profile, segs: &[grades::Segment]) -> serde_json::Value {
    let r = |x: f64, n: i32| ff_core::pyfmt::round_py_n(x, n);
    serde_json::json!({
        "leg": id,
        "miles": miles,
        "step_mi": grades::ELEVATION_STEP_MI,
        "sources": p.sources.iter().map(|(k, v)| (source_word(k), *v)).collect::<BTreeMap<_, _>>(),
        "points": p.read_at.iter().enumerate().map(|(i, &(lat, lon))| serde_json::json!([
            r(p.at_mi[i], 3), r(lat, 5), r(lon, 5), r(p.heights[i], 1), r(p.raw[i], 1), p.mask[i],
            p.snap_m[i].map(|m| r(m, 1))
        ])).collect::<Vec<_>>(),
        "grade_segments": segs.iter().map(|s| serde_json::json!([
            s.start_mi, s.end_mi, s.avg_grade_pct, s.terrain
        ])).collect::<Vec<_>>(),
    })
}

/// The model's grade segments for a read profile, by the rule the map's
/// own grades were built with, split at crests ([`profile::crest_segments`]).
pub fn model_segments(p: &Profile, miles: f64) -> Vec<grades::Segment> {
    let samples = grades::fine_samples(&p.dense, &p.heights, miles);
    profile::crest_segments(&samples, miles)
}

pub fn main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &[
                "only",
                "pbf",
                "usgs",
                "margin",
                "out",
                "compare",
                "threads",
                "snap-limit",
                "snap-stats",
            ],
            flags: &["write"],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let only = Only::parse(&args);
    let usgs = match args.value("usgs").unwrap_or("third") {
        "third" => Usgs::Third,
        "one" => Usgs::One,
        other => return Err(format!("--usgs {other}: expected third or one\n{USAGE}")),
    };
    let margin = match args.value("margin") {
        Some(m) => m.parse::<f64>().map_err(|e| format!("--margin: {e}"))?,
        None => MARGIN_PTS,
    };
    let threads = match args.value("threads") {
        Some(t) => t.parse::<usize>().map_err(|e| format!("--threads: {e}"))?,
        None => 12,
    };
    let root = util::repo_root();
    let out = args
        .value("out")
        .map_or_else(|| root.join(".route-cache/dem/profiles"), PathBuf::from);
    let cache = root.join(".route-cache/dem/tiles");
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;

    let mut run = Run::load()?;
    let legs: Vec<&Value> = run
        .world
        .get("legs")
        .and_then(Value::as_array)
        .ok_or("world_source has no legs")?
        .iter()
        .filter(|leg| {
            let id = leg_id(leg);
            if only.is_some() {
                only.wants(&id)
            } else {
                is_north(&run.world, leg)
            }
        })
        .collect();
    let canada = legs
        .iter()
        .any(|l| super::country::leg_touches(&run.world, l, "CA"));
    println!("{} legs to read.", legs.len());

    let snap_limit = match args.value("snap-limit") {
        Some(m) => m.parse::<f64>().map_err(|e| format!("--snap-limit: {e}"))?,
        None => SNAP_LIMIT_M,
    };
    let highway_of = |leg: &Value| {
        leg.get("highway")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let pinned = mask::read_ledger(&root.join("data/world_source"))?;
    println!("{} spans pinned in {}.", pinned.len(), mask::LEDGER);
    let (structures, roads) = match args.value("pbf") {
        Some(p) => {
            // One extract or several, comma-separated (the main cut stops
            // at 58.5 W, so Newfoundland comes from its own cut).
            let pbfs: Vec<PathBuf> = p.split(',').map(PathBuf::from).collect();
            let s = mask::Structures::read(&pbfs, &pinned)?;
            println!("{} bridge and tunnel ways read from {p}.", s.len());
            let wanted: std::collections::HashSet<String> = legs
                .iter()
                .flat_map(|l| snap::leg_keys(&highway_of(l)))
                .collect();
            let r = snap::Roads::read(&pbfs, &wanted)?;
            println!(
                "{} road ways carrying the legs' route numbers or names read from {p}; \
                 heights are read on them within {snap_limit} m.",
                r.len()
            );
            (s, Some(r))
        }
        None => {
            println!(
                "No --pbf: bridges and tunnels are NOT masked, and heights are read on the \
                 archived road, NOT the OpenStreetMap road."
            );
            (mask::Structures::read(&[], &pinned)?, None)
        }
    };
    let snap_rows = std::sync::Mutex::new(Vec::<String>::new());
    let models = Models::open(&cache, canada, usgs)?;
    let done = AtomicUsize::new(0);
    let today = super::layers::hpms::today();
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .map_err(|e| e.to_string())?;
    let rows: Vec<Result<Option<(Row, Update)>>> = pool.install(|| {
        legs.par_iter()
            .map(|leg| -> Result<Option<(Row, Update)>> {
                let id = leg_id(leg);
                let Some(line) = run.archive.get(&id) else {
                    println!("  {id}: no archived road, skipped");
                    return Ok(None);
                };
                let miles = leg_miles(leg);
                let keys = snap::leg_keys(&highway_of(leg));
                let on_road = roads.as_ref().map(|roads| profile::OnRoad {
                    roads,
                    keys: &keys,
                    limit_m: snap_limit,
                });
                let p = Profile::read(line, miles, &models, &structures, on_road.as_ref())
                    .map_err(|e| format!("{id}: {e}"))?;
                if let (Some(roads), true) = (&roads, args.value("snap-stats").is_some()) {
                    let rows = snap_stat_rows(&id, &p, roads, &keys);
                    snap_rows.lock().map_err(|e| e.to_string())?.extend(rows);
                }
                let fallback = p.fallback_share();
                if roads.is_some() && fallback > LOUD_FALLBACK {
                    println!(
                        "  {id}: {:.0} percent of points NOT on the OpenStreetMap road \
                         ({}); read on the archived road",
                        fallback * 100.0,
                        highway_of(leg)
                    );
                }
                let segs = model_segments(&p, miles);
                let file = out.join(format!("{}.json", id.replace(':', "__")));
                std::fs::write(&file, profile_json(&id, miles, &p, &segs).to_string())
                    .map_err(|e| format!("{}: {e}", file.display()))?;
                let stored_t = tenths(&stored_segments(leg), miles);
                let model_t = tenths(
                    &segs
                        .iter()
                        .map(|s| (s.start_mi, s.end_mi, s.avg_grade_pct))
                        .collect::<Vec<_>>(),
                    miles,
                );
                let (disagree_mi, worst, worst_at) = disagreement(&stored_t, &model_t, margin);
                let (bridge_mi, tunnel_mi) = p.structure_miles();
                let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                if n.is_multiple_of(25) {
                    println!("  {n} of {} read", legs.len());
                }
                let update = update_for(leg, &p, &segs, today.as_str(), roads.is_some());
                Ok(Some((
                    Row {
                        id,
                        miles,
                        stored: measures(&stored_t),
                        model: measures(&model_t),
                        disagree_mi,
                        worst,
                        worst_at,
                        bridge_mi,
                        tunnel_mi,
                        holes: p.sources.get(&None).copied().unwrap_or(0),
                        fell_back: p.snap_m.iter().filter(|s| s.is_none()).count(),
                        points: p.sources.values().sum(),
                        sources: p
                            .sources
                            .iter()
                            .filter(|(k, _)| k.is_some())
                            .map(|(k, _)| source_word(k))
                            .collect::<Vec<_>>()
                            .join("+"),
                        stored_terrain: leg
                            .get("corridor")
                            .and_then(|c| c.get("hpms_terrain"))
                            .and_then(|t| t.get("name"))
                            .map(Value::py_str)
                            .unwrap_or_default(),
                    },
                    update,
                )))
            })
            .collect()
    });
    let mut table = Vec::new();
    let mut updates: BTreeMap<String, Update> = BTreeMap::new();
    for r in rows {
        match r {
            Ok(Some((row, update))) => {
                updates.insert(row.id.clone(), update);
                table.push(row);
            }
            Ok(None) => {}
            Err(e) => println!("  FAILED {e}"),
        }
    }
    table.sort_by(|a, b| b.disagree_mi.total_cmp(&a.disagree_mi));
    println!("{} legs profiled into {}.", table.len(), out.display());
    for r in table.iter().take(10) {
        println!(
            "  {}: {:.1} of {} mi differ; steepest mile stored {:+.1}, model {:+.1}; climb {:.0} vs {:.0} ft",
            r.id, r.disagree_mi, r.miles, r.stored.steepest_mile, r.model.steepest_mile,
            r.stored.climb_ft, r.model.climb_ft
        );
    }
    if let Some(path) = args.value("snap-stats") {
        let mut rows = snap_rows.into_inner().map_err(|e| e.to_string())?;
        rows.sort();
        let mut text = String::from("leg\tat_mi\tdist_m\tspacing_ratio\n");
        for r in rows {
            text.push_str(&r);
            text.push('\n');
        }
        std::fs::write(path, text).map_err(|e| format!("{path}: {e}"))?;
        println!("Snap distances written to {path}.");
    }
    let fell_back: usize = table.iter().map(|r| r.fell_back).sum();
    let all_points: usize = table.iter().map(|r| r.points).sum();
    if roads.is_some() {
        println!(
            "{fell_back} of {all_points} points ({:.1} percent) kept their archived place.",
            fell_back as f64 / all_points.max(1) as f64 * 100.0
        );
    }
    if let Some(path) = args.value("compare") {
        std::fs::write(path, compare_md(&table, margin, usgs))
            .map_err(|e| format!("{path}: {e}"))?;
        println!("Comparison written to {path}.");
    }
    let mut added = 0usize;
    for leg in run.legs_mut()?.iter_mut() {
        let id = leg_id(leg);
        let Some(u) = updates.remove(&id) else {
            continue;
        };
        added += u.samples.len();
        let corridor = super::layers::corridor_mut(leg)?;
        corridor.insert("grade_segments", Value::Array(u.grades));
        corridor.insert("elevation_samples", Value::Array(u.samples));
    }
    println!("{added} elevation samples on the legs read.");
    if args.flag("write") && !only.is_some() {
        let sum = |f: &dyn Fn(&Row) -> f64| table.iter().map(f).sum::<f64>();
        let points = sum(&|r| r.points as f64);
        let holes = sum(&|r| r.holes as f64);
        run.world.insert(
            "dem_grade_bake",
            Value::Object(crate::pyobj! {
                "kind" => "derived from read heights",
                "command" => "cargo tools dem-profile",
                "read" => today.as_str(),
                "legs" => table.len() as i64,
                "miles" => ff_core::pyfmt::round_py_n(sum(&|r| r.miles), 0),
                "points" => points as i64,
                "read_share" => ff_core::pyfmt::round_py_n(1.0 - holes / points.max(1.0), 4),
                "on_road_share" => ff_core::pyfmt::round_py_n(
                    1.0 - fell_back as f64 / points.max(1.0), 4),
                "bridge_mi" => ff_core::pyfmt::round_py_n(sum(&|r| r.bridge_mi), 1),
                "tunnel_mi" => ff_core::pyfmt::round_py_n(sum(&|r| r.tunnel_mi), 1),
                "elevation_samples" => added as i64,
                "source" => "Grade segments and elevation samples of the legs that start in Canada \
                    or Alaska or cross into Canada, from Natural Resources Canada MRDEM-30 (Canada) and USGS 3DEP 1/3 \
                    arc-second (elsewhere), read every 0.1 mi along each leg, at the nearest point \
                    of the leg's own road in OpenStreetMap (planet of 2026-11-30); a point with \
                    no such road within the snap limit is read on the archived road \
                    (1 - on_road_share of points). A point no model answered is filled from its neighbours (1 - read_share of points); \
                    bridge and tunnel spans from OpenStreetMap, and lone readings more than \
                    20 percent off both neighbours, are a straight line between the ground \
                    either side.",
            }),
        );
    }
    run.finish(args.flag("write"))
}

/// What `--write` stores on one leg.
pub struct Update {
    pub grades: Vec<Value>,
    pub samples: Vec<Value>,
}

/// The model's name for a leg read wholly or partly from it.
fn dataset_label(p: &Profile) -> String {
    let mut parts = Vec::new();
    if p.sources.contains_key(&Some(Source::Mrdem)) {
        parts.push(
            "Natural Resources Canada MRDEM-30 terrain model (DTM, release of 2026-06-24, Open \
             Government Licence - Canada)",
        );
    }
    if p.sources.contains_key(&Some(Source::Usgs)) {
        parts.push("USGS 3DEP 1/3 arc-second (public domain)");
    }
    parts.join(" and ")
}

fn update_for(
    leg: &Value,
    p: &Profile,
    segs: &[grades::Segment],
    today: &str,
    on_road: bool,
) -> Update {
    let dataset = dataset_label(p);
    let place = if on_road {
        format!(
            "at the nearest point of the leg's own road in OpenStreetMap (planet of \
             2026-11-30), every {} mi; {} percent of points found no such road and were read \
             on the archived road",
            grades::ELEVATION_STEP_MI,
            ff_core::pyfmt::round_py_n(p.fallback_share() * 100.0, 1)
        )
    } else {
        format!(
            "every {} mi along the leg's archived road",
            grades::ELEVATION_STEP_MI
        )
    };
    let heights = format!(
        "Heights read from {dataset} on {today}, {place}; stretches OpenStreetMap (planet of \
         2026-11-30) tags as a bridge or tunnel, and lone readings more than {} percent off \
         both neighbours, are bridged by a straight line between the ground either side.",
        profile::SPIKE_PCT
    );
    let grade_source =
        format!("Derived: rise over run between elevation samples 0.25 mi apart. {heights}");
    let grades = segs
        .iter()
        .map(|s| {
            Value::Object(crate::pyobj! {
                "start_mi" => s.start_mi, "end_mi" => s.end_mi,
                "avg_grade_pct" => s.avg_grade_pct, "terrain" => s.terrain,
                "source" => grade_source.as_str(),
            })
        })
        .collect();
    let passes = samples::passes_of(leg);
    let samples = samples::pick(&p.at_mi, &p.heights, &passes)
        .into_iter()
        .map(|(i, why)| {
            let reason = match why {
                samples::Why::Grid => "kept on the 25-mile grid".to_string(),
                samples::Why::Pass(n) => format!(
                    "the highest reading within {} mi of {n}",
                    samples::PASS_REACH_MI
                ),
                samples::Why::Turn => format!(
                    "a high or low point more than {} ft off the line between its neighbours",
                    samples::TOLERANCE_FT
                ),
            };
            let source = match p.mask[i] {
                0 => format!("Read: {heights} This one is {reason}."),
                3 => format!(
                    "Derived: a lone reading more than {} percent off both neighbours, so the \
                     straight line between them. {heights} This one is {reason}.",
                    profile::SPIKE_PCT
                ),
                mask::NOT_GROUND => format!(
                    "Derived: on a span where the elevation model's ground is not the road \
                     (pinned in {}), so the straight line between the readings either side. \
                     {heights} This one is {reason}.",
                    mask::LEDGER
                ),
                _ => format!(
                    "Derived: on a bridge or in a tunnel, so the straight line between the \
                     ground either side. {heights} This one is {reason}."
                ),
            };
            Value::Object(crate::pyobj! {
                "at_mi" => ff_core::pyfmt::round_py_n(p.at_mi[i], 2),
                "elevation_ft" => ff_core::pyfmt::round_py_n(p.heights[i], 1),
                "source" => source.as_str(),
            })
        })
        .collect();
    Update { grades, samples }
}

/// One calibration row per point the road search found: leg, mile, how
/// far the archived point was from the road, and how the step to the
/// neighbouring snaps compares with the archived step (1 is the same; far
/// from 1 means the snap jumped to another road or another part of it).
fn snap_stat_rows(id: &str, p: &Profile, roads: &snap::Roads, keys: &[String]) -> Vec<String> {
    let latlon: Vec<(f64, f64)> = p.dense.iter().map(|&(lon, lat)| (lat, lon)).collect();
    let snaps = roads.nearest(&latlon, keys);
    let d = |a: (f64, f64), b: (f64, f64)| super::osm::geo::haversine_m(a.0, a.1, b.0, b.1);
    let mut out = Vec::new();
    for i in 0..snaps.len() {
        let Some(s) = snaps[i] else {
            out.push(format!("{id}\t{:.2}\t\t", p.at_mi[i]));
            continue;
        };
        let mut ratio = String::new();
        if i > 0 && i + 1 < snaps.len() {
            if let (Some(a), Some(b)) = (snaps[i - 1], snaps[i + 1]) {
                let arch = d(latlon[i - 1], latlon[i]) + d(latlon[i], latlon[i + 1]);
                let road = d(a.at, s.at) + d(s.at, b.at);
                if arch > 1.0 {
                    ratio = format!("{:.3}", road / arch);
                }
            }
        }
        out.push(format!("{id}\t{:.2}\t{:.1}\t{ratio}", p.at_mi[i], s.dist_m));
    }
    out
}

fn compare_md(rows: &[Row], margin: f64, usgs: Usgs) -> String {
    let mut s = String::new();
    s.push_str("# Stored grades against a real elevation model\n\n");
    s.push_str(&format!(
        "Written by `cargo tools dem-profile` on {}. Each leg's stored grade profile (read \
         from Valhalla's `/height`) is set beside the same quarter-mile grade rule run over \
         heights read from Natural Resources Canada's MRDEM-30 terrain model in Canada and \
         the {} layer elsewhere, every 0.1 mile along the leg's archived road. Bridges and \
         tunnels tagged in OpenStreetMap are bridged over by a straight line before the \
         grade is taken.\n\n",
        super::layers::hpms::today(),
        usgs.label()
    ));
    s.push_str(&format!(
        "Columns: climb and descent are feet gained and lost a to b. The steepest mile is \
         the steepest one-mile mean grade, signed a to b, with the leg mile it centres on. \
         \"Differ\" is the miles where the two one-mile grades differ by more than {margin} \
         points; \"worst\" is the largest such difference (stored minus model) and where. \
         Sorted by miles that differ.\n\n"
    ));
    let total: f64 = rows.iter().map(|r| r.miles).sum();
    let differ: f64 = rows.iter().map(|r| r.disagree_mi).sum();
    s.push_str(&format!(
        "{} legs, {total:.0} miles; {differ:.0} miles ({:.1} percent) differ.\n\n",
        rows.len(),
        differ / total.max(1.0) * 100.0
    ));
    s.push_str("| Leg | Miles | Model | Climb stored / model (ft) | Descent stored / model (ft) | Steepest mile stored | Steepest mile model | Differ (mi) | Worst (pts, at mi) | Bridge / tunnel mi | Terrain stored |\n");
    s.push_str("|---|---|---|---|---|---|---|---|---|---|---|\n");
    for r in rows {
        s.push_str(&format!(
            "| {} | {} | {}{} | {:.0} / {:.0} | {:.0} / {:.0} | {:+.1} at {:.1} | {:+.1} at {:.1} | {:.1} | {:+.1} at {:.1} | {:.1} / {:.1} | {} |\n",
            r.id,
            r.miles,
            r.sources,
            if r.holes > 0 { format!(" ({} holes)", r.holes) } else { String::new() },
            r.stored.climb_ft,
            r.model.climb_ft,
            r.stored.descent_ft,
            r.model.descent_ft,
            r.stored.steepest_mile,
            r.stored.steepest_at,
            r.model.steepest_mile,
            r.model.steepest_at,
            r.disagree_mi,
            r.worst,
            r.worst_at,
            r.bridge_mi,
            r.tunnel_mi,
            r.stored_terrain,
        ));
    }
    s
}
