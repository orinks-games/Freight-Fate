//! `facility-endpoints`: match each facility to a real OpenStreetMap object.
//!
//! One pass over the extract collects every node and way that carries a site
//! identity tag and a name. Each is classified by `match_roles` (its own
//! primary-key tags and whole words of its name, gated by `screen_endpoint`).
//! A facility then takes the best-ranked unused candidate within the radius of
//! its pin. The radius (6.4 miles) is the city bound the 8-mile approach band
//! implies once the 1.25 detour factor is applied. A candidate is dropped
//! when the straight line from its city crosses a national border way, or
//! when it is another city's site (`another_citys_site`).
//!
//! cargo tools facility-endpoints --pbf FILE --country CA [--province ON;QC]
//!     [--radius-mi 6.4] [--accessed YYYY-MM-DD] [--write]
//!
//! A dry run by default. A run owns the cities it selects and re-sweeps them
//! (`endpoints_resweep`): a kept endpoint that still passes stays, a failing
//! one is replaced or labelled refused, a fallback takes a candidate when
//! there is one. `--rebuild` assigns every facility afresh instead. Every
//! other row is kept untouched, and the coverage is recomputed over the whole
//! merged file. `--unmatched-report FILE` lists the named site objects in
//! reach of a city with an unfilled fallback that the matcher read no trade
//! from: the evidence for a new word in the matcher's tables.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use ff_core::data::world::World;

use super::clip::{
    border_segments, boundary_segments, read_clip, read_object_tags, way_centroid, BBox,
};
use super::common::{self, clean_text, haversine_mi, merge_rows, Selection, Target};
use super::endpoints_curated::{curated_row, is_stand_in, placed_by_name, NamedObject};
use super::endpoints_record::{endpoint_coverage, fallback_record, sourced_record};
use super::endpoints_resweep::{resweep_block, resweep_city, CityInput, Summary};
use super::matcher::match_roles;
use super::screen::{TagList, TARGET_FACILITY_TYPES};
use crate::cli::{Args, Spec};
use crate::pyjson::{self, Object, Options, Value};
use crate::pyobj;
use crate::util::{self, Result};
use crate::world::layers::pbf_paths;
use crate::world::osm::pbf::extract_date;

const USAGE: &str =
    "usage: facility-endpoints --pbf FILE --country CA|US [--province ON;QC] [--city KEY;KEY] \
                     [--radius-mi 6.4] [--accessed YYYY-MM-DD] [--extract-date YYYY-MM-DD] \
                     [--only ID;ID] [--output FILE] [--rebuild] [--curated-by-name] [--unmatched-report FILE] \
                     [--write]";

/// The city bound `regeocode_far_facility_pins` has enforced since 2026-09-16.
pub const DEFAULT_RADIUS_MI: f64 = 6.4;

/// The tag keys a freight site can state its identity with. An object with
/// none of them cannot pass the screen, so it is never read.
pub const SITE_KEYS: &[&str] = &[
    "industrial",
    "landuse",
    "man_made",
    "building",
    "office",
    "amenity",
    "railway",
    "harbour",
    // A sawmill can carry its craft and nothing else.
    "craft",
];

/// An object that can stand for a facility.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub roles: Vec<String>,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub score: u8,
    pub source_ref: String,
    pub mapping: String,
    /// `(role, tier, reason, kind)` per role, sorted by role.
    pub matches: Vec<(String, u8, String, &'static str)>,
}

impl Candidate {
    fn tier_for(&self, role: &str) -> u8 {
        self.matches.iter().find(|m| m.0 == role).map_or(0, |m| m.1)
    }
}

fn tag_value<'a>(tags: &'a TagList, key: &str) -> &'a str {
    tags.iter()
        .rev()
        .find(|(k, _)| k == key)
        .map_or("", |(_, v)| v.as_str())
}

/// The name an object is known by: its name, else operator, else brand.
fn object_name(tags: &TagList) -> String {
    let raw = ["name", "operator", "brand"]
        .iter()
        .map(|k| tag_value(tags, k))
        .find(|v| !v.is_empty())
        .unwrap_or("");
    clean_text(raw)
}

/// A named object that could be a freight site, before any matching.
fn site_named(tags: &[(&str, &str)]) -> bool {
    let named = tags
        .iter()
        .any(|(k, v)| matches!(*k, "name" | "operator" | "brand") && !v.is_empty());
    named && tags.iter().any(|(k, _)| SITE_KEYS.contains(k))
}

pub fn candidate_from_tags(
    tags: &TagList,
    lat: f64,
    lon: f64,
    source_ref: &str,
) -> Option<Candidate> {
    let name = object_name(tags);
    if name.is_empty() {
        return None;
    }
    let matched = match_roles(tags, &name);
    let top = matched.values().map(|m| m.tier).max()?;
    let best = matched.values().find(|m| m.tier == top)?;
    Some(Candidate {
        roles: matched.keys().cloned().collect(),
        name,
        lat,
        lon,
        score: best.tier,
        source_ref: source_ref.to_string(),
        mapping: best.reason.clone(),
        matches: matched
            .iter()
            .map(|(role, m)| (role.clone(), m.tier, m.reason.clone(), m.kind))
            .collect(),
    })
}

/// `(roles, best tier, why)` for an object. Kept from the Python tool; the
/// build reads the same answer through `candidate_from_tags`.
#[allow(dead_code)]
pub fn classify(tags: &TagList, name: &str) -> (BTreeSet<String>, u8, String) {
    let matched = match_roles(tags, name);
    let Some(top) = matched.values().map(|m| m.tier).max() else {
        return (BTreeSet::new(), 0, String::new());
    };
    let why = matched
        .values()
        .find(|m| m.tier == top)
        .map(|m| m.reason.clone())
        .unwrap_or_default();
    (matched.keys().cloned().collect(), top, why)
}

/// Whether the straight line `anchor` to `obj` crosses a border segment.
/// Planar on raw degrees: over six miles the error is far below the width of
/// the strip being screened. Points are `(lat, lon)`.
pub fn crosses_border(anchor: (f64, f64), obj: (f64, f64), segs: &[[(f64, f64); 2]]) -> bool {
    // Cross product with x = lon, y = lat, as the Python did.
    let side = |ax: f64, ay: f64, bx: f64, by: f64, cx: f64, cy: f64| {
        (bx - ax) * (cy - ay) - (by - ay) * (cx - ax)
    };
    let (sy, sx) = anchor;
    let (ey, ex) = obj;
    segs.iter().any(|[(lat1, lon1), (lat2, lon2)]| {
        let d1 = side(sx, sy, ex, ey, *lon1, *lat1);
        let d2 = side(sx, sy, ex, ey, *lon2, *lat2);
        let d3 = side(*lon1, *lat1, *lon2, *lat2, sx, sy);
        let d4 = side(*lon1, *lat1, *lon2, *lat2, ex, ey);
        (d1 > 0.0) != (d2 > 0.0) && (d3 > 0.0) != (d4 > 0.0)
    })
}

/// Whether an object is another city's site: across a provincial or state
/// line from its own city AND nearer one of the cities on the far side
/// (`rivals`, the map cities of other provinces or states). Both, because
/// each alone is wrong somewhere: the line runs down the main street of
/// Lloydminster, and Sarnia's refineries are nearer Port Huron's centre than
/// Sarnia's. Driven 2026-12-01: a load for the Gatineau intermodal ramp
/// crossed into Quebec, was sent back over downtown Ottawa streets and was
/// told it had arrived in Gatineau, at CN Walkley Yard in Ottawa.
pub fn another_citys_site(
    anchor: (f64, f64),
    obj: (f64, f64),
    state_line: &[[(f64, f64); 2]],
    rivals: &[(f64, f64)],
) -> bool {
    let own = haversine_mi(anchor.0, anchor.1, obj.0, obj.1);
    rivals
        .iter()
        .any(|r| haversine_mi(r.0, r.1, obj.0, obj.1) < own)
        && crosses_border(anchor, obj, state_line)
}

fn open_candidates(
    target: &Target,
    cands: &[Candidate],
    used: &HashSet<usize>,
    reserved: &HashSet<String>,
    radius_mi: f64,
) -> Vec<usize> {
    if !TARGET_FACILITY_TYPES.contains(&target.facility_type.as_str()) {
        return Vec::new();
    }
    (0..cands.len())
        .filter(|i| {
            let c = &cands[*i];
            c.roles.contains(&target.facility_type)
                && !used.contains(i)
                && !reserved.contains(&c.source_ref)
                && haversine_mi(target.lat, target.lon, c.lat, c.lon) <= radius_mi
        })
        .collect()
}

/// One candidate per target, the most constrained target choosing first
/// (fewest open candidates, then facility id). A candidate serves one
/// facility, and one whose object is in `reserved` (a kept row stands on it)
/// serves none. The answer is in facility id order.
pub fn assign(
    city_targets: &[Target],
    cands: &[Candidate],
    reserved: &HashSet<String>,
    radius_mi: f64,
) -> Vec<(String, Option<usize>)> {
    let mut used: HashSet<usize> = HashSet::new();
    let mut chosen: BTreeMap<String, Option<usize>> = city_targets
        .iter()
        .map(|t| (t.facility_id.clone(), None))
        .collect();
    let mut waiting: Vec<&Target> = city_targets.iter().collect();
    while !waiting.is_empty() {
        let mut keyed: Vec<(usize, &Target)> = waiting
            .iter()
            .map(|t| {
                (
                    open_candidates(t, cands, &used, reserved, radius_mi).len(),
                    *t,
                )
            })
            .collect();
        keyed.sort_by(|a, b| (a.0, &a.1.facility_id).cmp(&(b.0, &b.1.facility_id)));
        let target = keyed[0].1;
        waiting = keyed[1..].iter().map(|k| k.1).collect();
        let mut open = open_candidates(target, cands, &used, reserved, radius_mi);
        // Rank (-tier, distance, name); the sort is stable, so ties keep
        // the order the candidates were found in.
        open.sort_by(|&a, &b| {
            let dist = |i: usize| haversine_mi(target.lat, target.lon, cands[i].lat, cands[i].lon);
            cands[b]
                .tier_for(&target.facility_type)
                .cmp(&cands[a].tier_for(&target.facility_type))
                .then(dist(a).total_cmp(&dist(b)))
                .then_with(|| cands[a].name.cmp(&cands[b].name))
        });
        if let Some(&pick) = open.first() {
            used.insert(pick);
            chosen.insert(target.facility_id.clone(), Some(pick));
        }
    }
    chosen.into_iter().collect()
}

/// Python's `{:g}` for the radius: 6.4 stays 6.4, 6.0 becomes 6.
fn general(x: f64) -> String {
    if x.fract() == 0.0 {
        format!("{x:.0}")
    } else {
        format!("{x}")
    }
}

/// Why a facility stands on a fallback: nothing matched within the radius.
pub fn no_endpoint_reason(radius_mi: f64, extract: &str) -> String {
    format!(
        "No high-confidence source-backed OSM facility endpoint found within {} miles in \
         {extract}.",
        general(radius_mi)
    )
}

/// The rows of one city: a sourced record per assigned facility and a
/// labelled fallback for the rest, in facility id order. Candidates whose
/// line from the city crosses `border` are dropped first.
pub fn city_rows(
    targets: &[Target],
    cands: Vec<Candidate>,
    border: &[[(f64, f64); 2]],
    radius_mi: f64,
    accessed: &str,
    extract: &str,
) -> Vec<(String, Value)> {
    let Some(first) = targets.first() else {
        return Vec::new();
    };
    let anchor = (first.city_lat, first.city_lon);
    let cands: Vec<Candidate> = cands
        .into_iter()
        .filter(|c| !crosses_border(anchor, (c.lat, c.lon), border))
        .collect();
    let mut out = Vec::new();
    for (id, pick) in assign(targets, &cands, &HashSet::new(), radius_mi) {
        let Some(target) = targets.iter().find(|t| t.facility_id == id) else {
            continue;
        };
        let row = match pick {
            Some(i) => sourced_record(target, &cands[i], accessed, None),
            None => fallback_record(target, &no_endpoint_reason(radius_mi, extract)),
        };
        out.push((id, Value::Object(row)));
    }
    out
}

/// `(source_ref, lat, lon, tags)` of a named site object.
type SiteObject<'a> = (String, f64, f64, &'a Vec<(String, String)>);

/// `(source_ref, name, tags)` of a named site object the matcher read no
/// trade from.
type Unmatched = (String, String, Vec<(String, String)>);

/// One city the run reads around.
struct CityBucket {
    anchor: (f64, f64),
    reach: f64,
    targets: Vec<Target>,
    cands: Vec<Candidate>,
    /// The national border segments near the city.
    border: Vec<[(f64, f64); 2]>,
    /// The provincial or state line segments near the city.
    state_line: Vec<[(f64, f64); 2]>,
    /// The map cities of other provinces or states of this country in reach.
    rivals: Vec<(f64, f64)>,
    /// `(source_ref, name, tags)` of the named site objects in reach that
    /// the matcher read no trade from; filled only for the report.
    unmatched: Vec<Unmatched>,
    /// Every named site object in reach, for `--curated-by-name`.
    named: Vec<NamedObject>,
}

fn buckets_for(targets: Vec<Target>, radius_mi: f64, world: &World) -> Vec<CityBucket> {
    let mut by_city: BTreeMap<String, Vec<Target>> = BTreeMap::new();
    for t in targets {
        by_city.entry(t.city.clone()).or_default().push(t);
    }
    by_city
        .into_values()
        .map(|targets| {
            let anchor = (targets[0].city_lat, targets[0].city_lon);
            // A facility searches the radius around its own pin, so the city
            // reaches as far as its farthest pin plus the radius.
            let far = targets
                .iter()
                .map(|t| haversine_mi(anchor.0, anchor.1, t.lat, t.lon))
                .fold(0.0, f64::max);
            let reach = radius_mi + far;
            let rivals = world
                .cities
                .values()
                .filter(|c| c.country == targets[0].country && c.state != targets[0].state)
                .filter(|c| haversine_mi(anchor.0, anchor.1, c.lat, c.lon) <= 2.0 * reach)
                .map(|c| (c.lat, c.lon))
                .collect();
            CityBucket {
                anchor,
                reach,
                targets,
                cands: Vec::new(),
                state_line: Vec::new(),
                rivals,
                border: Vec::new(),
                unmatched: Vec::new(),
                named: Vec::new(),
            }
        })
        .collect()
}

/// Read the extract once and file every candidate under the cities it is in
/// reach of, minus those across the national border. `keep_unmatched` also
/// files the objects the matcher read no trade from.
fn collect_candidates(
    pbfs: &[PathBuf],
    buckets: &mut [CityBucket],
    keep_unmatched: bool,
) -> Result<()> {
    let boxes: Vec<BBox> = buckets
        .iter()
        .map(|b| BBox::around(b.anchor.0, b.anchor.1, b.reach))
        .collect();
    let widest = buckets.iter().map(|b| b.reach).fold(0.0, f64::max);
    eprintln!("reading the extract inside {} city boxes", boxes.len());
    let clip = read_clip(pbfs, &boxes, &site_named, &site_named)?;
    eprintln!(
        "{} named site ways, {} named site nodes",
        clip.ways.len(),
        clip.node_tags.len()
    );
    let near: Vec<(f64, f64, f64)> = buckets
        .iter()
        .map(|b| (b.anchor.0, b.anchor.1, widest * 1.5))
        .collect();
    let border = border_segments(pbfs, &near)?;
    eprintln!("{} national border segments near the cities", border.len());
    // Only a city with a rival across the line needs the line read.
    let contested: Vec<(f64, f64, f64)> = buckets
        .iter()
        .filter(|b| !b.rivals.is_empty())
        .map(|b| (b.anchor.0, b.anchor.1, b.reach * 1.5))
        .collect();
    let state_lines = if contested.is_empty() {
        Vec::new()
    } else {
        boundary_segments(pbfs, &contested, "4")?
    };
    eprintln!(
        "{} provincial or state line segments near {} cities with a city across the line",
        state_lines.len(),
        contested.len()
    );
    for b in buckets.iter_mut().filter(|b| !b.rivals.is_empty()) {
        b.state_line = state_lines
            .iter()
            .filter(|s| {
                s.iter()
                    .any(|p| haversine_mi(p.0, p.1, b.anchor.0, b.anchor.1) <= b.reach * 1.5)
            })
            .copied()
            .collect();
    }

    let mut objects: Vec<SiteObject> = Vec::new();
    let mut node_ids: Vec<&i64> = clip.node_tags.keys().collect();
    node_ids.sort();
    for id in node_ids {
        if let (Some(&(lat, lon)), Some(tags)) = (clip.nodes.get(id), clip.node_tags.get(id)) {
            objects.push((format!("node/{id}"), lat, lon, tags));
        }
    }
    for w in &clip.ways {
        if let Some((lat, lon)) = way_centroid(&clip, w) {
            objects.push((format!("way/{}", w.id), lat, lon, &w.tags));
        }
    }
    // The segments each city's border test can use.
    let city_border: Vec<Vec<[(f64, f64); 2]>> = buckets
        .iter()
        .map(|b| {
            border
                .iter()
                .filter(|s| {
                    s.iter()
                        .any(|p| haversine_mi(p.0, p.1, b.anchor.0, b.anchor.1) <= widest * 1.5)
                })
                .copied()
                .collect()
        })
        .collect();
    for (source_ref, lat, lon, tags) in objects {
        let near: Vec<usize> = (0..buckets.len())
            .filter(|&i| {
                let b = &buckets[i];
                (b.anchor.0 - lat).abs() <= b.reach / 69.0 + 0.01
                    && haversine_mi(b.anchor.0, b.anchor.1, lat, lon) <= b.reach
            })
            .collect();
        if near.is_empty() {
            continue;
        }
        let cand = candidate_from_tags(tags, lat, lon, &source_ref);
        for i in near {
            let b = &buckets[i];
            if crosses_border(b.anchor, (lat, lon), &city_border[i])
                || another_citys_site(b.anchor, (lat, lon), &b.state_line, &b.rivals)
            {
                continue;
            }
            let name = object_name(tags);
            if !name.is_empty() {
                let owner = ["operator", "brand"]
                    .iter()
                    .map(|k| tag_value(tags, k))
                    .filter(|v| !v.is_empty())
                    .collect::<Vec<_>>()
                    .join("; ");
                buckets[i].named.push(NamedObject {
                    source_ref: source_ref.clone(),
                    name,
                    owner: clean_text(&owner),
                    lat,
                    lon,
                });
            }
            if cand.is_none() && !keep_unmatched {
                continue;
            }
            match &cand {
                Some(cand) => buckets[i].cands.push(cand.clone()),
                None => {
                    let name = object_name(tags);
                    if !name.is_empty() {
                        buckets[i]
                            .unmatched
                            .push((source_ref.clone(), name, tags.clone()));
                    }
                }
            }
        }
    }
    for (bucket, border) in buckets.iter_mut().zip(city_border) {
        bucket.border = border;
    }
    Ok(())
}

/// One line of the unmatched report: province, city, object, name, tags and
/// the facility types the city still has on a fallback, tab separated.
pub fn unmatched_line(
    province: &str,
    city: &str,
    source_ref: &str,
    name: &str,
    tags: &TagList,
    wanted: &[String],
) -> String {
    let flat = |s: &str| s.replace(['\t', '\n', '\r'], " ");
    let tags = tags
        .iter()
        .map(|(k, v)| format!("{}={}", flat(k), flat(v)))
        .collect::<Vec<_>>()
        .join(";");
    [
        province,
        city,
        source_ref,
        &flat(name),
        &tags,
        &wanted.join(";"),
    ]
    .join("\t")
}

/// The report for every city that still has a fallback in `rows`, sorted by
/// province, city and name.
fn unmatched_report(buckets: &[CityBucket], rows: &[(String, Value)]) -> String {
    let fallback: HashSet<&str> = rows
        .iter()
        .filter(|(_, r)| {
            r.get("fallback") == Some(&Value::Bool(true))
                && r.get("estimated") != Some(&Value::Bool(true))
        })
        .map(|(id, _)| id.as_str())
        .collect();
    let mut lines: Vec<(String, String, String, String)> = Vec::new();
    for b in buckets {
        let wanted: BTreeSet<String> = b
            .targets
            .iter()
            .filter(|t| fallback.contains(t.facility_id.as_str()))
            .map(|t| t.facility_type.clone())
            .collect();
        let (Some(first), false) = (b.targets.first(), wanted.is_empty()) else {
            continue;
        };
        let wanted: Vec<String> = wanted.into_iter().collect();
        for (source_ref, name, tags) in &b.unmatched {
            lines.push((
                first.state.clone(),
                first.city.clone(),
                name.clone(),
                unmatched_line(&first.state, &first.city, source_ref, name, tags, &wanted),
            ));
        }
    }
    lines.sort();
    lines.into_iter().map(|l| l.3 + "\n").collect()
}

pub(super) fn split_list(values: &[String]) -> Vec<String> {
    values
        .iter()
        .flat_map(|v| v.split([';', ',']))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

pub(super) fn source_record(state: &str, file: &Path) -> Value {
    let mut o = pyobj! {
        "state" => state,
        "file" => file.display().to_string(),
        "available" => file.exists(),
    };
    if let Ok(meta) = std::fs::metadata(file) {
        o.insert("bytes", Value::from(meta.len()));
        if let Some(secs) = meta
            .modified()
            .ok()
            .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
        {
            o.insert("modified", Value::from(secs.as_secs_f64()));
        }
    }
    Value::Object(o)
}

fn default_generated(radius_mi: f64, accessed: &str) -> Object {
    pyobj! {
        "accessed" => accessed,
        "family" => "OpenStreetMap local Geofabrik extracts plus checked-in world facilities",
        "radius_mi" => radius_mi,
        "source_policy" => "Build-time only; runtime reads this compact checked-in file.",
        "gate_policy" => "OSM facility polygons/points are endpoint evidence. Gate, yard, \
            driveway, and dock hints stay false unless a future source explicitly provides them.",
        "road_policy" => "This layer does not snap sourced endpoints to roads. Runtime may \
            combine it with local_approaches.json for existing nearest-road context.",
    }
}

pub(super) fn str_values(items: impl IntoIterator<Item = String>) -> Value {
    Value::Array(items.into_iter().map(Value::from).collect())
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
                "radius-mi",
                "accessed",
                "extract-date",
                "only",
                "output",
                "unmatched-report",
            ],
            flags: &["write", "rebuild", "curated-by-name"],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let pbfs = pbf_paths(&args, USAGE)?;
    let radius_mi: f64 = args
        .number("radius-mi", DEFAULT_RADIUS_MI)
        .map_err(|e| e.to_string())?;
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
        .unwrap_or_else(|| root.join("data").join("facility_endpoints.json"));
    let world = World::load_from_json(&root.join("data")).map_err(|e| e.to_string())?;
    let targets = common::targets(&world, &sel);
    if targets.is_empty() {
        return Err("no facilities selected".into());
    }
    let provinces: BTreeSet<String> = targets.iter().map(|t| t.state.clone()).collect();
    let mut buckets = buckets_for(targets, radius_mi, &world);
    eprintln!(
        "{} facilities in {} cities of {}",
        buckets.iter().map(|b| b.targets.len()).sum::<usize>(),
        buckets.len(),
        provinces.iter().cloned().collect::<Vec<_>>().join(", ")
    );
    let report = args.path("unmatched-report");
    collect_candidates(&pbfs, &mut buckets, report.is_some())?;

    let extract_name = pbfs[0]
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut payload = if output.is_file() {
        match pyjson::load_path(&output)? {
            Value::Object(o) => o,
            _ => return Err(format!("{} is not a JSON object", output.display())),
        }
    } else {
        pyobj! { "version" => 1i64 }
    };
    let existing = payload
        .get("endpoints")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();

    let rebuild = args.flag("rebuild");
    let mut summary = Summary::new();
    let mut by_type: BTreeMap<String, Summary> = BTreeMap::new();
    let mut fresh: Vec<(String, Value)> = Vec::new();
    if rebuild {
        for b in &mut buckets {
            // The candidates were border-screened as they were filed.
            fresh.extend(city_rows(
                &b.targets,
                std::mem::take(&mut b.cands),
                &[],
                radius_mi,
                &accessed,
                &extract_name,
            ));
        }
    } else {
        let row_of = |t: &Target| existing.get(&t.facility_id).and_then(Value::as_object);
        let refs: Vec<String> = buckets
            .iter()
            .flat_map(|b| &b.targets)
            .filter_map(|t| row_of(t)?.get("source_ref")?.as_str())
            .filter(|r| !r.is_empty())
            .map(str::to_string)
            .collect();
        eprintln!(
            "re-reading the {} objects the kept rows stand on",
            refs.len()
        );
        let object_tags = read_object_tags(&pbfs, &refs)?;
        for b in &buckets {
            let kept: BTreeMap<String, Object> = b
                .targets
                .iter()
                .filter_map(|t| Some((t.facility_id.clone(), row_of(t)?.clone())))
                .collect();
            fresh.extend(resweep_city(
                &CityInput {
                    targets: &b.targets,
                    existing: &kept,
                    cands: &b.cands,
                    object_tags: &object_tags,
                    border: &b.border,
                    state_line: &b.state_line,
                    rivals: &b.rivals,
                    radius_mi,
                    accessed: &accessed,
                    extract: &extract_name,
                },
                &mut summary,
                &mut by_type,
            ));
        }
    }
    if args.flag("curated-by-name") {
        let mut moved = 0usize;
        for b in &buckets {
            for t in b
                .targets
                .iter()
                .filter(|t| !t.estimated && !is_stand_in(&t.name))
            {
                let Some(slot) = fresh.iter_mut().find(|(id, _)| *id == t.facility_id) else {
                    continue;
                };
                // A row the re-sweep kept as it was has been read before;
                // only a row this run chose is held to the name.
                // A stand-in is always looked at again: the business may be
                // mapped by now, and if not, its note says it is a stand-in.
                let old = existing.get(&t.facility_id);
                let stand_in = slot.1.get("fallback") == Some(&Value::Bool(true));
                if old == Some(&slot.1) && !stand_in {
                    continue;
                }
                // A row an earlier run placed by name stays: the trade screen
                // does not judge a business found by its own name.
                if let Some(old) = old.filter(|o| {
                    o.get("source_note")
                        .and_then(Value::as_str)
                        .is_some_and(placed_by_name)
                }) {
                    slot.1 = old.clone();
                    continue;
                }
                let row = curated_row(t, &slot.1, &b.named, &accessed);
                if row != slot.1 {
                    moved += 1;
                    println!(
                        "  curated {}: {} -> {}",
                        t.facility_id,
                        slot.1
                            .get("endpoint_name")
                            .map_or(String::new(), Value::py_str),
                        if row.get("fallback") == Some(&Value::Bool(true)) {
                            "fallback".to_string()
                        } else {
                            row.get("endpoint_name")
                                .map_or(String::new(), Value::py_str)
                        }
                    );
                    slot.1 = row;
                }
            }
        }
        println!("Curated sites held to their own business: {moved} rows changed by name.");
    }
    if let Some(path) = &report {
        let text = unmatched_report(&buckets, &fresh);
        std::fs::write(path, &text).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("Wrote {} ({} lines)", path.display(), text.lines().count());
    }
    let batch = Object(fresh.clone());
    let batch_coverage = endpoint_coverage(&batch);

    let rebuilt: HashSet<String> = fresh.iter().map(|(k, _)| k.clone()).collect();
    let merged = merge_rows(&existing, fresh, |key, row| {
        let city = row.get("city").and_then(Value::as_str).unwrap_or("");
        let in_scope = sel.only_ids.is_empty() || rebuilt.contains(key);
        in_scope && sel.owns_city(&world, city)
    });

    let mut generated = payload
        .get("generated")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_else(|| default_generated(radius_mi, &accessed));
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
    generated.insert(
        run_key,
        Value::Object(pyobj! {
            "accessed" => accessed.as_str(),
            "extract_file" => extract_name.as_str(),
            "extract_date" => extract_day.as_str(),
            "family" => "OpenStreetMap extract plus checked-in world facilities",
            "radius_mi" => radius_mi,
            "provinces" => str_values(provinces.iter().cloned()),
            "facilities" => count("facilities"),
            "source_backed" => count("source_backed"),
            "fallback" => count("fallback"),
        }),
    );
    if !rebuild {
        let block = resweep_block(
            generated.get("resweep").and_then(Value::as_object),
            &provinces,
            &summary,
            radius_mi,
            &accessed,
        );
        generated.insert("resweep", Value::Object(block));
    }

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
    let coverage = endpoint_coverage(&merged);
    payload.insert("generated", Value::Object(generated));
    payload.insert("sources", Value::Array(sources));
    payload.insert("coverage", coverage.clone());
    payload.insert("endpoints", Value::Object(merged));
    payload.insert("version", Value::from(1i64));

    let show = |v: &Value| pyjson::dumps(v, &Options::indent(2).sorted());
    println!(
        "This run, {}:\n{}",
        provinces.iter().cloned().collect::<Vec<_>>().join(", "),
        show(&batch_coverage)
    );
    println!("Whole file after the merge:\n{}", show(&coverage));
    if !rebuild {
        println!("Re-sweep, this run: {summary:?}");
        for (kind, counts) in &by_type {
            println!("  {kind:30} {counts:?}");
        }
        // Every row the run changed its mind about, to be read by eye.
        for (id, row) in batch
            .iter()
            .filter(|(id, row)| existing.get(id) != Some(row))
        {
            let text = |key: &str| row.get(key).and_then(Value::as_str).unwrap_or("");
            if let Some(old) = row.get("replaced") {
                println!(
                    "  replaced {id}: {} -> {} ({})",
                    old.get("endpoint_name")
                        .and_then(Value::as_str)
                        .unwrap_or(""),
                    text("endpoint_name"),
                    old.get("reason").and_then(Value::as_str).unwrap_or("")
                );
            } else if text("endpoint_screen") == "refused" {
                println!(
                    "  refused {id}: {} ({})",
                    text("endpoint_name"),
                    text("endpoint_screen_reason")
                );
            }
        }
    }
    for (id, row) in batch
        .iter()
        .filter(|(_, r)| r.get("source_backed") == Some(&Value::Bool(true)))
        .take(12)
    {
        println!(
            "  {id} -> {} ({} mi)",
            row.get("endpoint_name")
                .and_then(Value::as_str)
                .unwrap_or(""),
            row.get("approach_miles")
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
