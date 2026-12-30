//! `cargo tools rail-layer`: the railways each leg meets, read from a rail
//! export (`docs/rail-road-export-proposal.md`) and written to
//! `corridor.rail`.
//!
//! ```text
//! cargo tools rail-layer --export DIR [--export DIR ...] [--only from:to;...]
//!     [--table FILE] [--way-tags FILE] [--fetch-way-tags] [--synthetic] [--write]
//! ```
//!
//! The rule is in [`super::matching`]. The leg's road at a mile is its
//! `highway`, the route of any checkpoint within a mile, and the `ref` and
//! `name` of the OpenStreetMap way its lane segment there follows. Those
//! tags come from `--way-tags FILE` (a JSON map of way id to `ref` and
//! `name`), which `--fetch-way-tags` fills from the OpenStreetMap API for the
//! ways it lacks. The game never reads the network: this runs at build time.
//!
//! The command owns `corridor.rail`: a leg the export says nothing about
//! loses the key. A dry run prints the counts, the share of assumed values,
//! and every place the lines cross with no record saying how.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use super::export::{read_export, Export, ReadOptions};
use super::matching::{match_leg_with, Index, LegRail};
use super::roads::RoadAt;
pub use super::totals::Totals;
use super::way_tags::{
    default_way_tags, fetch_way_tags, load_way_tags, save_way_tags, way_tags_read, WayTags,
    WAY_TAGS_SOURCE,
};
use super::{osm_cut, osm_state};
use crate::cli::{Args, Spec};
use crate::pyjson::{Object, Value};
use crate::util::Result;
use crate::world::layers::{corridor_mut, highway, leg_id, leg_miles, round, Only, Route, Run};

const USAGE: &str = "usage: rail-layer [--export DIR ...] [--federal DIR] [--check] \
                     [--only from:to;from:to] [--table FILE] [--way-tags FILE] [--fetch-way-tags] \
                     [--osm-railway FILE] [--fetch-osm-railway] [--osm-cut DIR] [--synthetic] [--write]\n\
                     With no --export, the committed layout: data/rail_export/locomotive \
                     with data/rail_export as --federal. An --export folder is rail-road-export/1 or Locomotive's ff-rail-export 1.x. \
                     --federal names a rail-road-export/1 folder built from the federal layers: \
                     its lines' traffic wins over the ff-rail-export's tags, and its crossings are \
                     linked onto the ff-rail-export's track. \
                     --osm-cut names a railway cut of the planet file (osm_cut.rs): every \
                     OpenStreetMap reading and way tag is taken again from it, not the API.";

/// The world meta key the run's totals go under.
pub const META_KEY: &str = "rail_layer_bake";

/// The ways a leg's lane segments follow, as `(start_mi, end_mi, way)`.
pub fn leg_ways(leg: &Value) -> Vec<(f64, f64, i64)> {
    let mut out = Vec::new();
    let segs = leg
        .get("corridor")
        .and_then(|c| c.get("lane_segments"))
        .and_then(Value::as_array);
    for s in segs.into_iter().flatten() {
        let n = |k: &str| s.get(k).and_then(Value::as_f64);
        if let (Some(a), Some(b), Some(w)) = (
            n("start_mi"),
            n("end_mi"),
            s.get("osm_way").and_then(Value::as_i64),
        ) {
            out.push((a, b, w));
        }
    }
    out
}

/// The routes named by checkpoints, as `(at_mi, highway)`.
fn leg_checkpoint_roads(leg: &Value) -> Vec<(f64, String)> {
    let cps = leg
        .get("corridor")
        .and_then(|c| c.get("checkpoints"))
        .and_then(Value::as_array);
    cps.into_iter()
        .flatten()
        .filter_map(|cp| {
            let at = cp.get("at_mi").and_then(Value::as_f64)?;
            let h = cp.get("highway").and_then(Value::as_str)?;
            Some((at, h.to_string()))
        })
        .collect()
}

const PROVINCES: &[&str] = &[
    "Alberta",
    "British Columbia",
    "Manitoba",
    "New Brunswick",
    "Newfoundland and Labrador",
    "Nova Scotia",
    "Ontario",
    "Prince Edward Island",
    "Quebec",
    "Saskatchewan",
    "Northwest Territories",
    "Nunavut",
    "Yukon",
];

/// The miles of a leg that lie in Canada, as `(from_mi, to_mi)`, from
/// `corridor.state_miles` (the leg's route cut at the OpenStreetMap
/// province and state boundaries).
pub fn canada_spans(leg: &Value) -> Vec<(f64, f64)> {
    let rows = leg
        .get("corridor")
        .and_then(|c| c.get("state_miles"))
        .and_then(Value::as_array);
    let mut out = Vec::new();
    let mut at = 0.0;
    for r in rows.into_iter().flatten() {
        let miles = r.get("miles").and_then(Value::as_f64).unwrap_or(0.0);
        let state = r.get("state").and_then(Value::as_str).unwrap_or_default();
        if PROVINCES.contains(&state) {
            out.push((at, at + miles));
        }
        at += miles;
    }
    out
}

/// Which road the leg drives at a mile. A way's `ref` tag is read the
/// Canadian way (a bare number is a highway) only where the way lies in
/// one of `canada`'s spans.
pub fn road_at(
    leg_highway: &str,
    ways: &[(f64, f64, i64)],
    checkpoints: &[(f64, String)],
    tags: &BTreeMap<i64, WayTags>,
    canada: &[(f64, f64)],
    follows: &[super::follow::FollowPlace],
    mile: f64,
) -> RoadAt {
    let mut road = RoadAt::default();
    road.add_ref_text(leg_highway);
    road.add_name(leg_highway);
    for (at, h) in checkpoints {
        if (at - mile).abs() <= 1.0 {
            road.add_ref_text(h);
        }
    }
    let mut all_oneway = true;
    let mut covering = RoadAt::default();
    let mut slack = RoadAt::default();
    for &(a, b, w) in ways {
        if let Some(t) = tags.get(&w).filter(|_| a - 0.2 <= mile && mile <= b + 0.2) {
            if a <= mile && mile <= b {
                covering.add_name(&t.name);
            } else {
                slack.add_name(&t.name);
            }
        }
        if a - 0.2 <= mile && mile <= b + 0.2 {
            road.ways.insert(w);
            all_oneway &= tags.get(&w).is_some_and(|t| t.oneway);
            road.motorway |=
                a <= mile && mile <= b && tags.get(&w).is_some_and(|t| t.highway == "motorway");
            if let Some(t) = tags.get(&w) {
                let mid = (a + b) / 2.0;
                if canada.iter().any(|&(f, t)| f <= mid && mid <= t) {
                    road.add_way_ref_ca(&t.reference);
                }
                road.add_ref_text(&t.reference);
                road.add_name(&t.name);
            }
        }
    }
    road.oneway = all_oneway && !road.ways.is_empty();
    road.slack_names = slack
        .names
        .difference(&covering.names)
        .filter(|n| !road_named(leg_highway, checkpoints, mile, n))
        .cloned()
        .collect();
    let in_canada = canada.iter().any(|&(f, t)| f <= mile && mile <= t);
    for (at, roads) in follows {
        if (at - mile).abs() <= super::follow::PLACE_MI {
            for (r, len) in roads {
                road.add_followed(&r[0], &r[1], in_canada, *len);
            }
        }
    }
    road
}

/// Whether `name` is the leg's own highway field or a checkpoint's road
/// here, so a way in the slack is not its only source.
fn road_named(leg_highway: &str, checkpoints: &[(f64, String)], mile: f64, name: &str) -> bool {
    let mut own = RoadAt::default();
    own.add_name(leg_highway);
    for (at, h) in checkpoints {
        if (at - mile).abs() <= 1.0 {
            own.add_name(h);
        }
    }
    own.names.contains(name)
}

pub use super::layer_values::*;

pub fn main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &[
                "export",
                "only",
                "table",
                "way-tags",
                "federal",
                "osm-railway",
                "osm-cut",
            ],
            flags: &[
                "write",
                "check",
                "synthetic",
                "fetch-way-tags",
                "fetch-osm-railway",
            ],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let mut dirs: Vec<PathBuf> = args.all("export").iter().map(PathBuf::from).collect();
    // With no --export, the committed layout: Locomotive's trimmed squares
    // with the federal layers beside them.
    let committed = super::loco_copy::default_copy();
    let federal_default = committed.parent().map(Path::to_path_buf);
    if dirs.is_empty() {
        dirs.push(committed);
    }
    let federal: Option<PathBuf> = args.value("federal").map(PathBuf::from).or_else(|| {
        (args.all("export").is_empty())
            .then(|| federal_default.clone())
            .flatten()
    });
    let options = ReadOptions {
        allow_synthetic: args.flag("synthetic"),
    };
    let mut export = Export::default();
    let mut credits: Vec<String> = Vec::new();
    for dir in &dirs {
        let e = if super::locomotive::is_locomotive(dir) {
            let (mut e, mut report) = super::locomotive::read_locomotive(dir)?;
            if let Some(fed) = &federal {
                let f = read_export(fed, options)?;
                super::federal_link::add_federal(&mut e, &f, &mut report);
            }
            super::loco_report::print_locomotive(dir, &report);
            if let Some(path) = args.value("table") {
                let path = format!("{path}.locomotive.tsv");
                std::fs::write(&path, super::loco_report::locomotive_tables(&report))
                    .map_err(|e| format!("{path}: {e}"))?;
            }
            credits.push(report.credit.clone());
            e
        } else {
            read_export(dir, options)?
        };
        println!(
            "{}: regions {:?}, {} segments, {} crossings; skipped {:?}; {} records refused",
            dir.display(),
            e.regions,
            e.segments.len(),
            e.crossings.len(),
            e.skipped
                .iter()
                .map(|s| format!("{} ({})", s.region, s.status))
                .collect::<Vec<_>>(),
            e.refused.len()
        );
        for r in e.refused.iter().take(20) {
            println!(
                "  refused {} {} line {}: {}",
                r.region, r.id, r.line, r.reason
            );
        }
        merge_export(&mut export, e);
    }
    let (touched, left) = super::tourist::spread(&mut export);
    for (op, n) in &touched {
        println!(
            "  tourist railroad {op}: {n} pieces run no trains; trains/passenger by piece: {}",
            super::tourist::figures(&export, op)
        );
    }
    for op in &left {
        println!("  not a tourist railroad, nothing spread: {op}");
        let code = op.split(' ').next().unwrap_or_default();
        println!(
            "    trains/passenger by piece: {}",
            super::tourist::figures(&export, code)
        );
    }
    let regions = export.regions.join(",");
    let index = Index::new(&export);
    let only = Only::parse(&args);
    let mut run = Run::load()?;
    let tags_path = args.path("way-tags").unwrap_or_else(default_way_tags);
    let mut tags = load_way_tags(&tags_path);
    let cut = match args.path("osm-cut") {
        Some(dir) => Some((
            osm_cut::Cut::load(&dir)?,
            osm_cut::read_way_tags(&dir)?,
            osm_cut::read_node_road_lines(&dir)?,
        )),
        None => None,
    };
    let bbox = export_bounds(&export);
    let touches = |id: &str| -> bool {
        run.archive.get(id).is_some_and(|line| {
            let b = Route::new(line, 1.0).bounds();
            bbox.is_some_and(|e| b.0 <= e.2 && b.2 >= e.0 && b.1 <= e.3 && b.3 >= e.1)
        })
    };
    let touching: BTreeSet<String> = run
        .archive
        .keys()
        .filter(|id| touches(id))
        .cloned()
        .collect();
    println!("{} legs pass through the export's area", touching.len());
    if let Some((c, cut_tags, _)) = &cut {
        let mut want: BTreeSet<i64> = BTreeSet::new();
        for leg in run.legs_mut()?.iter() {
            if touching.contains(&leg_id(leg)) {
                want.extend(leg_ways(leg).iter().map(|w| w.2));
            }
        }
        let gone = want.iter().filter(|w| !cut_tags.contains_key(w)).count();
        println!(
            "way tags from the {} cut: {} of the legs' {} ways; {gone} are not in the planet",
            c.date,
            want.len() - gone,
            want.len()
        );
        tags = cut_tags.clone();
        if args.flag("write") {
            let source = format!(
                "OpenStreetMap planet file of {}, the legs' ways cut by id (osmium getid): the \
                 ref, name, oneway and highway tags of each way a leg's lane segments name, for \
                 the legs that pass through the export's area",
                c.date
            );
            save_way_tags(&default_way_tags(), &tags, &want, &c.date, &source)?;
        }
    } else if args.flag("fetch-way-tags") {
        let mut want: BTreeSet<i64> = BTreeSet::new();
        for leg in run.legs_mut()?.iter() {
            let id = leg_id(leg);
            if touching.contains(&id) {
                want.extend(leg_ways(leg).iter().map(|w| w.2));
            }
        }
        let missing: Vec<i64> = want
            .iter()
            .copied()
            .filter(|w| {
                tags.get(w)
                    .is_none_or(|t| !t.oneway_read || t.highway.is_empty())
            })
            .collect();
        println!("fetching the tags of {} OpenStreetMap ways", missing.len());
        let n = fetch_way_tags(&missing, &mut tags)?;
        // Always into the kept file, trimmed to the ways these legs use;
        // `--way-tags` may name an older cache to start from.
        let kept = default_way_tags();
        let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
        let read = if n > 0 {
            today
        } else {
            way_tags_read(&kept).unwrap_or(today)
        };
        save_way_tags(&kept, &tags, &want, &read, WAY_TAGS_SOURCE)?;
        println!(
            "{n} ways fetched; {} kept in {}",
            want.len(),
            kept.display()
        );
    }
    println!("{} way tags from {}", tags.len(), tags_path.display());
    let archive = std::mem::take(&mut run.archive);
    let mut table = String::from(TABLE_HEADER);
    let mut totals = Totals::default();
    let mut no_archive = 0;
    let mut results: BTreeMap<String, LegRail> = BTreeMap::new();
    // Each leg's line, kept to place stops at their nodes (`stops.rs`).
    let mut routes: BTreeMap<String, Route> = BTreeMap::new();
    // Each leg's ways, as `(start_mi, end_mi, way, is a motorway)`.
    let mut motorways: BTreeMap<String, Vec<(f64, f64, i64, bool)>> = BTreeMap::new();
    let mut node_on_own_way = [0usize; 2];
    // What `road_at` reads for each leg, kept for the motorway rule.
    let mut leg_roads = BTreeMap::new();
    // The roads each leg's archived line follows at its level crossings
    // (`follow.rs`): from the cut's near roads, or as kept.
    let state_path = args
        .path("osm-railway")
        .unwrap_or_else(osm_state::default_path);
    let near_index = match &args.path("osm-cut") {
        Some(dir) => osm_cut::read_near_roads(dir)?.map(super::follow::RoadIndex::new),
        None => None,
    };
    if cut.is_some() && near_index.is_none() {
        println!("the cut has no roads-near.osm.pbf: no follows read");
    }
    let mut leg_follows: BTreeMap<String, super::follow::Follows> = match &cut {
        Some(_) => BTreeMap::new(),
        None => osm_state::load(&state_path).leg_follows,
    };
    let mut leg_across: BTreeMap<String, super::across::Acrosses> = match &cut {
        Some(_) => BTreeMap::new(),
        None => osm_state::load(&state_path).leg_across,
    };
    for leg in run.legs_mut()?.iter_mut() {
        let id = leg_id(leg);
        if !only.wants(&id) {
            continue;
        }
        let Some(line) = archive.get(&id) else {
            no_archive += 1;
            continue;
        };
        if !touching.contains(&id) {
            // A leg outside this export's area keeps what another export
            // gave it, unless it came from this one.
            if let Ok(c) = corridor_mut(leg) {
                let ours = c
                    .get("rail")
                    .and_then(|r| r.get("export"))
                    .and_then(|v| v.as_str())
                    .is_some_and(|r| r == regions);
                if ours {
                    c.remove("rail");
                }
            }
            continue;
        }
        let route = Route::new(line, leg_miles(leg));
        let hw = highway(leg);
        let ways = leg_ways(leg);
        let cps = leg_checkpoint_roads(leg);
        let canada = canada_spans(leg);
        if let (Some((c, ..)), Some(near)) = (&cut, &near_index) {
            // Kept only where a followed road adds to what the leg's own
            // ways give at that mile.
            if std::env::var_os("RAIL_FOLLOW_CALIB").is_some() {
                super::follow_calib::trace(&id, &route, c, near, &ways, &tags, &canada);
            }
            let places = super::across::read(&route, c, near);
            if std::env::var_os("RAIL_ACROSS_TRACE").is_some() {
                for p in &places {
                    println!("ACROSS\t{id}\t{}", super::across::describe(p));
                }
            }
            if places.is_empty() {
                leg_across.remove(&id);
            } else {
                leg_across.insert(id.clone(), places);
            }
            let all = super::follow::follows(&route, c, near);
            if std::env::var_os("RAIL_FOLLOW_TRACE").is_some() {
                for (mi, roads) in &all {
                    println!("FOLLOW\t{id}\t{mi:.2}\t{roads:?}");
                }
            }
            let kept: super::follow::Follows = all
                .into_iter()
                .filter_map(|(mi, roads)| {
                    let base = road_at(&hw, &ways, &cps, &tags, &canada, &[], mi);
                    let in_canada = canada.iter().any(|&(f, t)| f <= mi && mi <= t);
                    let adds: Vec<([String; 2], f64)> = roads
                        .into_iter()
                        .filter(|(r, len)| {
                            let mut more = base.clone();
                            more.add_followed(&r[0], &r[1], in_canada, *len);
                            !more.followed_refs.is_empty()
                                || !more.followed_names.is_empty()
                                || more.slack_names.len() < base.slack_names.len()
                        })
                        .collect();
                    (!adds.is_empty()).then_some((mi, adds))
                })
                .collect();
            if std::env::var_os("RAIL_FOLLOW_TRACE").is_some() {
                for (mi, roads) in &kept {
                    println!("FOLLOWKEPT\t{id}\t{mi:.2}\t{roads:?}");
                }
            }
            if kept.is_empty() {
                leg_follows.remove(&id);
            } else {
                leg_follows.insert(id.clone(), kept);
            }
        }
        let follows = leg_follows.get(&id).cloned().unwrap_or_default();
        let at = |m: f64| road_at(&hw, &ways, &cps, &tags, &canada, &follows, m);
        leg_roads.insert(
            id.clone(),
            (
                hw.clone(),
                ways.clone(),
                cps.clone(),
                canada.clone(),
                follows.clone(),
            ),
        );
        let marked: Vec<(f64, f64, i64, bool)> = ways
            .iter()
            .map(|w| {
                let m = tags.get(&w.2).is_some_and(|t| t.highway == "motorway");
                (w.0, w.1, w.2, m)
            })
            .collect();
        motorways.insert(id.clone(), marked);
        let across = leg_across.get(&id).map_or(&[][..], |p| &p[..]);
        results.insert(id.clone(), match_leg_with(&index, &route, &at, across));
        routes.insert(id, route);
    }
    drop(near_index);
    // The second source for whether trains run: OpenStreetMap's railway
    // tag where each record's track was looked at.
    let mut readings = match &cut {
        // Every reading taken again from the one planet file.
        Some(_) => osm_state::Readings::default(),
        None => osm_state::load(&state_path),
    };
    let mapped = osm_state::from_export(&results, &export);
    let ask = match &cut {
        Some((c, _, _)) => osm_state::Ask::Cut(c),
        None => osm_state::Ask::api(),
    };
    if args.flag("fetch-osm-railway") || cut.is_some() {
        let today = ask.day(&chrono::Utc::now().format("%Y-%m-%d").to_string());
        let mut places: Vec<(f64, f64)> = results.values().flat_map(osm_state::places).collect();
        places.sort_by_key(|p| osm_state::key(*p));
        places.dedup_by(|a, b| osm_state::key(*a) == osm_state::key(*b));
        println!(
            "asking OpenStreetMap about the track at {} places",
            places.len()
        );
        let n = osm_state::fetch(&ask, &places, &mut readings, &today)?;
        let mut tc: Vec<(f64, f64)> = results
            .values()
            .flat_map(osm_state::tc_places)
            .filter(|p| !mapped.level_crossings.contains_key(&osm_state::key(*p)))
            .collect();
        tc.sort_by_key(|p| osm_state::key(*p));
        tc.dedup_by(|a, b| osm_state::key(*a) == osm_state::key(*b));
        let m = osm_state::fetch_level_crossings(&ask, &tc, &mut readings, &today)?;
        let mut far: Vec<(f64, f64)> = results
            .values()
            .flat_map(osm_state::carriageway_places)
            .filter(|p| !mapped.level_nodes.contains_key(&osm_state::key(*p)))
            .collect();
        far.sort_by_key(|p| osm_state::key(*p));
        far.dedup_by(|a, b| osm_state::key(*a) == osm_state::key(*b));
        let f = osm_state::fetch_level_nodes(&ask, &far, &mut readings, &today)?;
        println!("{f} records by the other carriageway read for level crossing nodes");
        if let Some((c, _, node_roads)) = &cut {
            // Which roads pass through each row's level crossing nodes.
            let places: Vec<String> = readings
                .level_crossings
                .iter()
                .filter(|(_, d)| d.is_some())
                .map(|(k, _)| k.clone())
                .collect();
            for k in places {
                let mut it = k.split(',').filter_map(|x| x.parse::<f64>().ok());
                let (Some(lat), Some(lon)) = (it.next(), it.next()) else {
                    continue;
                };
                let near = c.level_crossings_near(lat, lon, osm_state::LEVEL_CROSSING_M);
                let mut roads: Vec<[String; 2]> = near
                    .iter()
                    .flat_map(|n| node_roads.get(n).into_iter().flatten().map(|r| r.0.clone()))
                    .collect();
                roads.sort();
                roads.dedup();
                readings.level_node_roads.insert(k.clone(), roads);
                let reach = osm_state::NODE_WAY_REACH_M;
                let mut ways: Vec<osm_state::NodeWays> = near
                    .iter()
                    .filter_map(|n| {
                        let (la, lo) = c.node(*n)?;
                        let tracks = c.rail_lines_through(*n, osm_state::NODE_TRACK_REACH_M);
                        let mut through = node_roads.get(n).cloned().unwrap_or_default();
                        through.sort_by(|a, b| a.0.cmp(&b.0));
                        through.dedup_by(|a, b| a.0 == b.0);
                        let road_lines: Vec<Vec<[f64; 2]>> = through
                            .iter()
                            .map(|r| osm_cut::near_run(&r.1, (la, lo), reach))
                            .collect();
                        Some(osm_state::NodeWays {
                            at: [la, lo],
                            roads: through.into_iter().map(|r| r.0).collect(),
                            road_lines: if road_lines.iter().all(Vec::is_empty) {
                                Vec::new()
                            } else {
                                road_lines
                            },
                            tracks: tracks.iter().map(|t| t.0.clone()).collect(),
                            track_screens: if tracks.iter().all(|t| t.1.is_empty()) {
                                Vec::new()
                            } else {
                                tracks.iter().map(|t| t.1.clone()).collect()
                            },
                        })
                    })
                    .collect();
                ways.sort_by(|a, b| {
                    a.at[0]
                        .total_cmp(&b.at[0])
                        .then(a.at[1].total_cmp(&b.at[1]))
                });
                readings.level_node_ways.insert(k, ways);
            }
        }
        readings.leg_follows = leg_follows.clone();
        readings.leg_across = leg_across.clone();
        osm_state::save(&state_path, &readings)?;
        println!(
            "{n} places read for the track and {m} national inventory rows for level \
             crossings, into {}",
            state_path.display()
        );
    }
    println!(
        "{} OpenStreetMap track readings from {}",
        readings.points.len(),
        state_path.display()
    );
    // The export's own node and track readings, in memory only: the kept
    // file holds what we read ourselves.
    println!(
        "OpenStreetMap readings the export spares: {} track places, {} level crossings at \
         Transport Canada rows, {} records by the other carriageway",
        mapped.track_places,
        mapped.level_crossings.len(),
        mapped.level_nodes.len()
    );
    readings.level_crossings.extend(mapped.level_crossings);
    readings.level_nodes.extend(mapped.level_nodes);
    for result in results.values_mut() {
        for (rec, reason) in osm_state::screen_level_crossings(result, &readings) {
            if let Some(row) = result
                .rows
                .iter_mut()
                .find(|r| r.id == rec && r.verdict == "crossing")
            {
                row.verdict = "left off";
                row.reason = reason;
            }
        }
    }
    osm_state::confirm_other_carriageways(&mut results, &readings);
    for leg in run.legs_mut()?.iter_mut() {
        let id = leg_id(leg);
        let Some(mut result) = results.remove(&id) else {
            continue;
        };
        for (rec, reason) in osm_state::apply(&mut result, &readings) {
            match result.rows.iter_mut().find(|r| r.id == rec) {
                Some(row) => {
                    row.verdict = "conflict";
                    row.reason = reason;
                }
                None => result.rows.push(super::matching::Row {
                    id: rec,
                    at_mi: 0.0,
                    off_m: 0.0,
                    position: "beside",
                    road: String::new(),
                    verdict: "conflict",
                    reason,
                }),
            }
        }
        let across = leg_across.get(&id).map_or(&[][..], |p| &p[..]);
        super::weak::settle(
            &id,
            &mut result,
            across,
            &|mi| {
                leg_roads.get(&id).map(|(hw, ways, cps, canada, fl)| {
                    road_at(hw, ways, cps, &tags, canada, fl, mi)
                })
            },
            &|probe| {
                readings
                    .level_node_ways
                    .get(&osm_state::key(probe))
                    .cloned()
                    .unwrap_or_default()
            },
        );
        // The motorway rule (director, 2026-12-30): where the leg's way is
        // a motorway, a crossing blocks only if its level crossing node lies
        // on a road way whose ref or name is the leg's road there, so the map
        // says this road and this track share it. Otherwise the freeway bridges the track and a
        // frontage road crosses: the record is kept, named, and screened at
        // load.
        let marked = motorways.get(&id).map_or(&[][..], |m| &m[..]);
        for c in result.crossings.iter_mut() {
            if !osm_state::needs_level_node(&c.id) {
                continue;
            }
            let at = leg_roads.get(&id).map(|(hw, ways, cps, canada, fl)| {
                road_at(hw, ways, cps, &tags, canada, fl, c.at_mi)
            });
            let node_roads = readings
                .level_node_roads
                .get(&osm_state::key(c.line.probe))
                .map_or(&[][..], |r| &r[..]);
            let shared = at.as_ref().is_some_and(|at| {
                node_roads.iter().any(|r| {
                    super::roads::way_matches_in(at, &r[0], &r[1], c.id.starts_with("tc:"))
                        .matched()
                })
            });
            if osm_state::carries_trains(&c.line) {
                node_on_own_way[usize::from(shared)] += 1;
                if !shared {
                    let leg_road = at.as_ref().map_or(String::new(), |a| {
                        let mut v: Vec<String> = a.refs.iter().map(|r| r.to_string()).collect();
                        v.extend(a.names.iter().cloned());
                        v.join(", ")
                    });
                    let theirs: Vec<String> = node_roads
                        .iter()
                        .map(|r| format!("{}/{}", r[0], r[1]))
                        .collect();
                    println!(
                        "  {id}: blocking crossing {} at mile {:.2}: no way of the leg's road \
                         passes through its level crossing node; leg's road [{leg_road}], \
                         node's roads [{}]",
                        c.id,
                        c.at_mi,
                        theirs.join("; ")
                    );
                }
            }
            let motorway = marked
                .iter()
                .any(|w| w.3 && w.0 <= c.at_mi && c.at_mi <= w.1);
            if !motorway {
                continue;
            }
            println!(
                "  {id}: crossing {} at mile {:.2} lies on a road OpenStreetMap tags \
                 highway=motorway; its level crossing node is {}on a way of the leg's road",
                c.id,
                c.at_mi,
                if shared { "" } else { "not " }
            );
            if shared {
                continue;
            }
            c.conflict = Some("motorway_at_grade".into());
            if let Some(row) = result.rows.iter_mut().find(|r| r.id == c.id) {
                row.verdict = "conflict";
                row.reason = "at grade on a road OpenStreetMap tags highway=motorway, and no \
                              way of the leg's road passes through the map's level crossing"
                    .into();
            }
        }
        // The separation rule (director, 2026-12-30, the reviewer's batch 5
        // findings): a crossing never blocks where the way the leg's line
        // follows across the track is separated from it by the map, or
        // where the line follows ways of both kinds. Kept, named, screened
        // at load.
        for c in result.crossings.iter_mut() {
            if c.conflict.is_some() || !osm_state::carries_trains(&c.line) {
                continue;
            }
            let picked = super::across::place_of(across, c.line.probe, c.at_mi);
            if std::env::var_os("RAIL_ACROSS_TRACE").is_some() {
                println!(
                    "ACROSSPICK\t{id}\t{}\t{:.2}\t{}",
                    c.id,
                    c.at_mi,
                    picked.map_or("none".into(), super::across::describe)
                );
            }
            let Some(p) = picked else {
                continue;
            };
            let Some(name) = p.across.conflict() else {
                continue;
            };
            println!(
                "  {id}: crossing {} at mile {:.2}: {name}: {}",
                c.id,
                c.at_mi,
                super::across::describe(p)
            );
            c.conflict = Some(name.into());
            if let Some(row) = result.rows.iter_mut().find(|r| r.id == c.id) {
                let ways: Vec<String> = p
                    .ways
                    .iter()
                    .map(|w| format!("{}/{} ({})", w.road[0], w.road[1], w.meets.name()))
                    .collect();
                row.verdict = "conflict";
                row.reason = format!(
                    "{name}: the leg's line crosses the track on [{}]{}",
                    ways.join("; "),
                    if p.across == super::across::Across::Both {
                        ", ways both at grade and separated from it; nothing blocks"
                    } else {
                        ", separated from it by the map"
                    }
                );
            }
        }
        if let Some(route) = routes.get(&id) {
            super::stops::report(&id, route, &mut result, &|p| {
                readings
                    .level_node_ways
                    .get(&osm_state::key(p))
                    .cloned()
                    .unwrap_or_default()
            });
        }
        table.push_str(&table_rows(&id, &result));
        for u in &result.unexplained {
            println!(
                "  {id}: lines cross at mile {:.2} ({:.5},{:.5}) on {} and no record says how",
                u.at_mi, u.lat, u.lon, u.segment
            );
        }
        if only.is_some() {
            for c in &result.crossings {
                println!(
                    "  {id}: crossing {} at {:.2} ({}, {})",
                    c.id, c.at_mi, c.road, c.warning
                );
            }
            for s in &result.separations {
                println!(
                    "  {id}: {} {} at {:.2}",
                    if s.rail_over {
                        "track over"
                    } else {
                        "track under"
                    },
                    s.id,
                    s.at_mi
                );
            }
            for b in &result.beside {
                println!(
                    "  {id}: beside {:.2} to {:.2} on the {}, {:.0} ft, {} side crossings",
                    b.from_mi,
                    b.to_mi,
                    if b.left { "left" } else { "right" },
                    b.offset_ft,
                    b.side_crossings.len()
                );
            }
        }
        totals.add(&result);
        let corridor = corridor_mut(leg)?;
        if result.is_empty() {
            corridor.remove("rail");
        } else {
            corridor.insert("rail", rail_value(&result, &regions));
        }
    }
    run.archive = archive;
    totals.print();
    println!(
        "Blocking national inventory crossings whose level crossing node is on a way of the \
         leg's road: {}; not: {}",
        node_on_own_way[1], node_on_own_way[0]
    );
    println!("{no_archive} legs with no archived road kept as they are.");
    if let Some(path) = args.value("table") {
        std::fs::write(path, &table).map_err(|e| format!("{path}: {e}"))?;
        println!("record table written to {path}");
    }
    let mut meta = Object::new();
    meta.insert("schema", Value::from(super::export::SCHEMA));
    meta.insert("regions", Value::from(regions.as_str()));
    meta.insert("crossings", Value::from(totals.crossings));
    meta.insert("separations", Value::from(totals.separations));
    meta.insert("beside", Value::from(totals.beside));
    meta.insert("beside_mi", Value::from(round(totals.beside_mi, 1)));
    meta.insert("unexplained", Value::from(totals.unexplained));
    meta.insert(
        "conflicts",
        Value::from(format!(
            "{} crossings, {} separations, {} beside kept with no trains: OpenStreetMap \
             (data/rail_export/osm-railway.json.gz) calls the track out of use, or a source calls \
             it a heritage or tourist line",
            totals.conflicts.0, totals.conflicts.1, totals.conflicts.2
        )),
    );
    meta.insert(
        "assumed_share",
        Value::from(round(totals.assumed_share(), 3)),
    );
    meta.insert(
        "assumed_lines",
        Value::from(format!(
            "{} of {} lines written",
            totals.assumed_lines.len(),
            totals.lines.len()
        )),
    );
    meta.insert(
        "assumed_line_share",
        Value::from(round(totals.assumed_line_share(), 3)),
    );
    meta.insert(
        "locomotive_traffic_alone",
        Value::from(format!(
            "{} Locomotive lines run no trains: no federal row counts them and no federal line \
             in service runs with them ({} separations, {} stretches beside)",
            totals.locomotive_alone.len(),
            totals.locomotive_alone_records.0,
            totals.locomotive_alone_records.1
        )),
    );
    meta.insert("source", Value::from(RAIL_SOURCE));
    if !credits.is_empty() {
        credits.dedup();
        meta.insert("credit", Value::from(credits.join("; ")));
    }
    meta.insert(
        "rule",
        Value::from(
            "docs/train-activity-design.md, Matching a railway to a road: a crossing at grade only \
             where the record says at grade and public, names the leg's road, and its track \
             crosses the leg's line within 60 m.",
        ),
    );
    let check = args.flag("check");
    if !only.is_some() && (args.flag("write") || check) {
        run.world.insert(META_KEY, Value::Object(meta));
    }
    if check {
        // What --write would change, written nowhere: proof that a new
        // export (a trimmed one) leaves the stored legs as they are.
        let changed = crate::world::changed_files(&run.world, &crate::world::source_root());
        if changed.is_empty() {
            println!("the stored legs are what this export writes, byte for byte");
            return Ok(0);
        }
        for p in &changed {
            println!("  would change {}", p.display());
        }
        println!("{} source file(s) would change", changed.len());
        return Ok(1);
    }
    // The cut is the largest thing held; the index rebuild after the
    // write needs the room (2026-12-30: a write ran out of memory there).
    drop(cut);
    drop(readings);
    drop(index);
    run.finish(args.flag("write"))
}

/// `(min_lat, min_lon, max_lat, max_lon)` of every segment, padded by
/// about a kilometre.
fn export_bounds(e: &Export) -> Option<(f64, f64, f64, f64)> {
    let mut b: Option<(f64, f64, f64, f64)> = None;
    for p in e.segments.iter().flat_map(|s| s.line.iter()) {
        let x = b.get_or_insert((p[0], p[1], p[0], p[1]));
        *x = (x.0.min(p[0]), x.1.min(p[1]), x.2.max(p[0]), x.3.max(p[1]));
    }
    b.map(|x| (x.0 - 0.01, x.1 - 0.01, x.2 + 0.01, x.3 + 0.01))
}

/// Add one export's records to another (two folders, one run).
fn merge_export(into: &mut Export, e: Export) {
    for s in e.segments {
        if !into.segment_index.contains_key(&s.id) {
            into.segment_index.insert(s.id.clone(), into.segments.len());
            into.segments.push(s);
        }
    }
    into.crossings.extend(e.crossings);
    into.derive_separations |= e.derive_separations;
    into.regions.extend(e.regions);
    into.skipped.extend(e.skipped);
    into.refused.extend(e.refused);
    if into.manifest.is_none() {
        into.manifest = e.manifest;
    }
}

#[cfg(test)]
mod check_tests {
    /// The railways stored on the legs are what the committed export, the
    /// kept OpenStreetMap readings and the kept way tags write, with no
    /// network and no cache: what `rail-layer --check` proves.
    #[test]
    fn the_stored_railways_are_what_the_committed_export_writes() {
        let argv = ["--check".to_string()];
        assert_eq!(
            super::main(&argv).unwrap(),
            0,
            "rail-layer --check found a change"
        );
    }
}
