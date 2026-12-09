//! `osm-restrictions`: the low bridges and weight limits a legal truck
//! still drives past (`corridor.restrictions`), from OpenStreetMap
//! `maxheight` and `maxweight` tags.
//!
//! A port of the deleted `tools/build_interchanges_restrictions.py`. A
//! mainline highway way (motorway, trunk, primary, secondary) whose tag
//! parses to a clearance from 9 to 16 feet, or a weight limit from 3 to
//! under 40 short tons, is snapped to the leg by its middle vertex: within
//! 100 m when its `ref` carries the leg's route number, 60 m when it does
//! not. It must also run along the leg (within 35 degrees of the road's
//! bearing there), which keeps a restricted street crossing over the highway
//! out. Tags within 0.3 mile of each other collapse to the lowest value at
//! the first mile. An empty list means the leg was swept and is clean.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

use super::features::{self, tag, Select, Tags};
use super::{corridor_mut, highway, leg_id, leg_miles, pbf_paths, round, Only, Route, Run};
use crate::cli::{Args, Spec};
use crate::pyjson::{Object, Value};
use crate::util::Result;
use crate::world::osm::geo;
use crate::world::osm::region::{canadian_states, LegRegions};

pub mod ledger;
use ledger::{Entry, Verdict};

const USAGE: &str = "usage: osm-restrictions --pbf FILE [--pbf FILE ...] \
                     [--only from:to;from:to] [--extract-date YYYY-MM-DD] [--snapshot NAME] \
                     [--report FILE.jsonl] [--write]";

const CLASSES: &[&str] = &["motorway", "trunk", "primary", "secondary"];
pub const CORRIDOR_M: f64 = 100.0;
pub const CORRIDOR_REFLESS_M: f64 = 60.0;
pub const ALIGN_DEG: f64 = 35.0;
pub const MERGE_MI: f64 = 0.3;
/// How far the middle of a way the route drives sits from the archived
/// road: the archive was traced on OpenStreetMap, so a driven way projects
/// onto it almost exactly. Over the 1,815 readings of the 2026-11-30 run,
/// 746 project within 2 m and 3 between 2 and 2.5 m; past that the count
/// rises again with the other carriageways and the roads beside the route.
pub const DRIVEN_M: f64 = 2.5;
const HEIGHT_MAX_FT: f64 = 16.0;
const HEIGHT_MIN_FT: f64 = 9.0;
/// The legal height of a tractor-trailer in Maine and the Maritimes, 13 ft
/// 6 in (4.15 m in New Brunswick and Nova Scotia law), as OpenStreetMap
/// writes it on whole road networks: `maxheight=4.1` or `13'6"`. In the
/// 2026-11-16 Atlantic cut 14,700 ways carry one of the two, residential
/// streets and every carriageway of Highway 104 among them, often beside
/// `maxwidth=8'6"` and `hgv=designated`: the dimension law, not a structure.
/// A tag that parses into this band is skipped; a real low bridge there is
/// signed below it (the cut's other values run 1.8 to 4.0 m).
const LEGAL_HEIGHT_FT: std::ops::RangeInclusive<f64> = 13.44..=13.5;
const WEIGHT_MAX_TONS: f64 = 40.0;
const WEIGHT_MIN_TONS: f64 = 3.0;
const M_TO_FT: f64 = 3.28084;
const TONNE_TO_SHORT_TON: f64 = 1.1023113;
const LB_TO_SHORT_TON: f64 = 1.0 / 2000.0;
const KG_TO_SHORT_TON: f64 = 1.0 / 907.18474;

const UNTAGGED: &[&str] = &[
    "",
    "default",
    "none",
    "no",
    "unsigned",
    "no_indications",
    "no_sign",
    "below_default",
    "physical",
    "unknown",
];

static FEET_INCHES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^(\d+)\s*'\s*(\d+(?:\.\d+)?)?\s*"?$"#).unwrap());
static HEIGHT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\d+(?:\.\d+)?)\s*(m|meter|meters|ft|feet)?$").unwrap());
static WEIGHT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\d+(?:\.\d+)?)\s*(t|st|lbs|lb|kg)?$").unwrap());

fn source_note(snapshot: &str, date: &str) -> String {
    format!(
        "OpenStreetMap maxheight/maxweight tags on the corridor highway ways, read from the \
         {snapshot} of {date} and snapped to the archived route geometry. \
         https://www.openstreetmap.org/"
    )
}

/// The `source` of a reading no agency data could check: in Canada, or a
/// structure the agency does not inventory (`why`).
fn unchecked_source(why: Option<&str>, osm_note: &str) -> String {
    let why = why.map_or_else(
        || "no clearance or posting list from the road's owner was read for this place".into(),
        |w| format!("{w}"),
    );
    format!("OpenStreetMap reading, not confirmed by agency data: {why}. {osm_note}")
}

/// What becomes of one fresh reading.
#[derive(Debug, Clone, PartialEq)]
pub enum Disposition<'a> {
    /// The ledger confirms it: written with the agency record.
    Confirmed(&'a Entry),
    /// The ledger rejected this reading before: not written.
    Rejected(&'a Entry),
    /// Outside the United States, where no agency list is read: written as
    /// an OpenStreetMap reading.
    Unchecked,
    /// The ledger says the agency does not inventory this structure:
    /// written as an OpenStreetMap reading, with the ledger's reason.
    UncheckedHere(&'a Entry),
    /// In the United States with no verdict yet: not written until the
    /// reading is checked and added to the ledger.
    NeedsVerdict,
}

impl Disposition<'_> {
    pub fn name(&self) -> &'static str {
        match self {
            Disposition::Confirmed(_) => "confirmed",
            Disposition::Rejected(_) => "rejected",
            Disposition::Unchecked | Disposition::UncheckedHere(_) => "not checked",
            Disposition::NeedsVerdict => "needs a verdict",
        }
    }
}

/// Each reading's fate under the ledger; `in_canada(mile)` says which side
/// of the border the reading lies.
pub fn judge<'a>(
    found: &[Advisory],
    leg: &str,
    ledger: &'a [Entry],
    in_canada: impl Fn(f64) -> bool,
) -> Vec<Disposition<'a>> {
    found
        .iter()
        .map(|a| match ledger::find(ledger, leg, a) {
            Some(e) => match e.verdict {
                Verdict::Confirmed => Disposition::Confirmed(e),
                Verdict::Rejected => Disposition::Rejected(e),
                Verdict::Unchecked => Disposition::UncheckedHere(e),
            },
            None if in_canada(a.at_mi) => Disposition::Unchecked,
            None => Disposition::NeedsVerdict,
        })
        .collect()
}

/// The record written for a reading the ledger lets through.
fn written_row(a: &Advisory, d: &Disposition, osm_note: &str) -> Option<Value> {
    match d {
        Disposition::Confirmed(e) => {
            let mut row = advisory_row(a, &ledger::confirmed_source(e, osm_note));
            if let (Value::Object(o), Some(r)) = (&mut row, &e.record) {
                o.insert("agency_record", Value::Str(r.structure.clone()));
                let key = match a.kind {
                    Kind::LowClearance => "agency_feet",
                    Kind::WeightLimit => "agency_tons",
                };
                o.insert(key, Value::Float(round(r.value, 2)));
            }
            Some(row)
        }
        Disposition::Unchecked => Some(advisory_row(a, &unchecked_source(None, osm_note))),
        Disposition::UncheckedHere(e) => Some(advisory_row(
            a,
            &unchecked_source(Some(&e.reason), osm_note),
        )),
        Disposition::Rejected(_) | Disposition::NeedsVerdict => None,
    }
}

fn normal(raw: &str) -> Option<String> {
    let text = raw.trim().to_lowercase().replace(',', ".");
    (!UNTAGGED.contains(&text.as_str())).then_some(text)
}

/// An OSM `maxheight` in feet: bare metres, "4.1 m", `13'6"`, "13.5 ft".
pub fn parse_maxheight_ft(raw: &str) -> Option<f64> {
    let text = normal(raw)?;
    if let Some(m) = FEET_INCHES.captures(&text) {
        let inches = m
            .get(2)
            .and_then(|g| g.as_str().parse::<f64>().ok())
            .unwrap_or(0.0);
        return Some(m[1].parse::<f64>().ok()? + inches / 12.0);
    }
    let m = HEIGHT.captures(&text)?;
    let value: f64 = m[1].parse().ok()?;
    Some(match m.get(2).map(|g| g.as_str()) {
        Some("ft" | "feet") => value,
        _ => value * M_TO_FT,
    })
}

/// An OSM `maxweight` in US short tons: bare numbers and "t" are tonnes.
pub fn parse_maxweight_tons(raw: &str) -> Option<f64> {
    let text = normal(raw)?;
    let m = WEIGHT.captures(&text)?;
    let value: f64 = m[1].parse().ok()?;
    Some(match m.get(2).map(|g| g.as_str()) {
        Some("st") => value,
        Some("lb" | "lbs") => value * LB_TO_SHORT_TON,
        Some("kg") => value * KG_TO_SHORT_TON,
        _ => value * TONNE_TO_SHORT_TON,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    LowClearance,
    WeightLimit,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::LowClearance => "low_clearance",
            Kind::WeightLimit => "weight_limit",
        }
    }
}

/// The bakeable restrictions a way's tags declare.
pub fn way_restrictions(tags: &Tags) -> Vec<(Kind, f64)> {
    let mut out = Vec::new();
    if let Some(ft) = tag(tags, "maxheight").and_then(parse_maxheight_ft) {
        if (HEIGHT_MIN_FT..=HEIGHT_MAX_FT).contains(&ft) && !LEGAL_HEIGHT_FT.contains(&ft) {
            out.push((Kind::LowClearance, round(ft, 2)));
        }
    }
    if let Some(t) = tag(tags, "maxweight").and_then(parse_maxweight_tons) {
        if (WEIGHT_MIN_TONS..WEIGHT_MAX_TONS).contains(&t) {
            out.push((Kind::WeightLimit, round(t, 1)));
        }
    }
    out
}

pub struct RestrictionWay {
    pub kind: Kind,
    pub value: f64,
    pub route_ref: String,
    pub coords: Vec<(f64, f64)>,
    /// What the evidence report shows of the way: its OSM id, highway
    /// class, name, and whether it is a bridge or tunnel.
    pub osm_id: i64,
    pub class: String,
    pub name: String,
    pub tunnel: bool,
    pub bridge: bool,
}

fn bearing_deg(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (lat1, lon1, lat2, lon2) = (
        a.0.to_radians(),
        a.1.to_radians(),
        b.0.to_radians(),
        b.1.to_radians(),
    );
    let dlon = lon2 - lon1;
    let x = dlon.sin() * lat2.cos();
    let y = lat1.cos() * lat2.sin() - lat1.sin() * lat2.cos() * dlon.cos();
    x.atan2(y).to_degrees().rem_euclid(360.0)
}

fn axis_diff_deg(a: f64, b: f64) -> f64 {
    let diff = (a - b).abs() % 180.0;
    diff.min(180.0 - diff)
}

fn segment_bearing(points: &[(f64, f64)], i: usize) -> Option<f64> {
    if points.len() < 2 {
        return None;
    }
    let a = points[i.saturating_sub(1)];
    let b = points[(i + 1).min(points.len() - 1)];
    (a != b).then(|| bearing_deg(a, b))
}

fn first_digits(text: &str) -> &str {
    super::lanes::digit_groups(text)
        .first()
        .copied()
        .unwrap_or("")
}

/// The leg's vertices by fine grid cell, for the nearest-vertex snap.
struct VertexGrid(HashMap<geo::Cell, Vec<usize>>);

impl VertexGrid {
    fn new(route: &Route) -> Self {
        let mut grid: HashMap<geo::Cell, Vec<usize>> = HashMap::new();
        for (i, p) in route.points.iter().enumerate() {
            grid.entry(geo::cell(p.0, p.1)).or_default().push(i);
        }
        Self(grid)
    }

    /// The nearest vertex within a cell's reach (which covers 100 m).
    fn nearest(&self, route: &Route, lat: f64, lon: f64) -> Option<(usize, f64)> {
        let mut best: Option<(usize, f64)> = None;
        for c in geo::around(geo::cell(lat, lon)) {
            for &i in self.0.get(&c).into_iter().flatten() {
                let p = route.points[i];
                let d = geo::haversine_m(lat, lon, p.0, p.1);
                if best.is_none_or(|b| d < b.1 || (d == b.1 && i < b.0)) {
                    best = Some((i, d));
                }
            }
        }
        best
    }
}

/// One advisory: the kind, the first mile of its cluster, the lowest value,
/// and the way that gave the lowest value (an index into the caller's
/// slice), for the evidence report and the ledger.
#[derive(Debug, Clone, PartialEq)]
pub struct Advisory {
    pub at_mi: f64,
    pub kind: Kind,
    pub value: f64,
    pub way: usize,
    /// The way's middle vertex and its distance from the road.
    pub lat: f64,
    pub lon: f64,
    pub off_m: f64,
}

pub fn assemble(ways: &[&RestrictionWay], route: &Route, highway: &str) -> Vec<Advisory> {
    if route.points.len() < 2 {
        return Vec::new();
    }
    let leg_miles = route.total_mi();
    let shield = first_digits(highway);
    let grid = VertexGrid::new(route);
    let mut points: Vec<(f64, f64, Kind, usize, f64)> = Vec::new();
    for (wi, way) in ways.iter().enumerate() {
        let mid = way.coords.len() / 2;
        let (wlat, wlon) = way.coords[mid];
        let Some((gi, d)) = grid.nearest(route, wlat, wlon) else {
            continue;
        };
        let on_shield = !shield.is_empty() && first_digits(&way.route_ref) == shield;
        let corridor = if on_shield {
            CORRIDOR_M
        } else {
            CORRIDOR_REFLESS_M
        };
        if d > corridor {
            continue;
        }
        // A way the route does not drive counts only as another carriageway
        // of the same road: a motorway, or a way that carries the leg's
        // route number. A frontage road, a parallel street or a tunnel
        // roadway beside the surface street is a different road, and its
        // clearance is not the route's (2026-12-09 check against the NBI).
        let carries_route = {
            let leg_numbers = super::lanes::digit_groups(highway);
            super::lanes::digit_groups(&way.route_ref)
                .iter()
                .any(|n| leg_numbers.contains(n))
        };
        if !carries_route && way.class != "motorway" {
            let off_m = route.project(wlat, wlon).1 * geo::M_PER_MI;
            if off_m > DRIVEN_M {
                continue;
            }
        }
        if let (Some(wb), Some(gb)) = (
            segment_bearing(&way.coords, mid),
            segment_bearing(&route.points, gi),
        ) {
            if axis_diff_deg(wb, gb) > ALIGN_DEG {
                continue;
            }
        }
        let at_mi = route.cum_mi[gi];
        if !(0.0 < at_mi && at_mi < leg_miles) {
            continue;
        }
        points.push((at_mi, way.value, way.kind, wi, d));
    }
    points.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut out = Vec::new();
    for kind in [Kind::LowClearance, Kind::WeightLimit] {
        let mut cluster: Vec<(f64, f64, usize, f64)> = Vec::new();
        let emit = |cluster: &[(f64, f64, usize, f64)]| {
            // The lowest value; the first such way along the road on a tie.
            let low = cluster
                .iter()
                .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.total_cmp(&b.0)))
                .copied()
                .unwrap_or((0.0, 0.0, 0, 0.0));
            let (lat, lon) = ways[low.2].coords[ways[low.2].coords.len() / 2];
            Advisory {
                at_mi: round(cluster.iter().map(|c| c.0).fold(f64::MAX, f64::min), 1),
                kind,
                value: low.1,
                way: low.2,
                lat,
                lon,
                off_m: round(low.3, 1),
            }
        };
        for &(at_mi, value, k, wi, d) in &points {
            if k != kind {
                continue;
            }
            if cluster.last().is_some_and(|l| at_mi - l.0 > MERGE_MI) {
                out.push(emit(&cluster));
                cluster.clear();
            }
            cluster.push((at_mi, value, wi, d));
        }
        if !cluster.is_empty() {
            out.push(emit(&cluster));
        }
    }
    out.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi));
    out
}

pub fn advisory_row(a: &Advisory, source: &str) -> Value {
    let mut row = Object::new();
    row.insert("at_mi", Value::Float(a.at_mi));
    row.insert("kind", Value::Str(a.kind.name().into()));
    row.insert("source", Value::Str(source.into()));
    match a.kind {
        Kind::LowClearance => row.insert("feet", Value::Float(round(a.value, 2))),
        Kind::WeightLimit => row.insert("tons", Value::Float(round(a.value, 1))),
    }
    Value::Object(row)
}

pub fn read_ways(pbfs: &[std::path::PathBuf]) -> Result<Vec<RestrictionWay>> {
    let keep = |t: &[(&str, &str)]| {
        let has = |k: &str| t.iter().find(|(tk, _)| *tk == k).map(|(_, v)| *v);
        has("highway").is_some_and(|h| CLASSES.contains(&h))
            && (has("maxheight").is_some() || has("maxweight").is_some())
    };
    let found = features::read(
        pbfs,
        &Select {
            node: None,
            way: Some(&keep),
            relation: None,
        },
    )?;
    let mut out = Vec::new();
    for w in found.ways {
        let route_ref = tag(&w.tags, "ref").unwrap_or("").trim().to_string();
        let yes = |k: &str| tag(&w.tags, k).is_some_and(|v| v != "no");
        for (kind, value) in way_restrictions(&w.tags) {
            out.push(RestrictionWay {
                kind,
                value,
                route_ref: route_ref.clone(),
                coords: w.coords.clone(),
                osm_id: w.id,
                class: tag(&w.tags, "highway").unwrap_or("").to_string(),
                name: tag(&w.tags, "name").unwrap_or("").to_string(),
                tunnel: yes("tunnel") || tag(&w.tags, "covered") == Some("yes"),
                bridge: yes("bridge"),
            });
        }
    }
    Ok(out)
}

/// The evidence report: one JSON row per record the tree holds now
/// (`"old": true`, placed on the archived road at its mile) and per record
/// this read found, with the way that gave it.
fn evidence_rows(
    id: &str,
    road: &str,
    leg: &Value,
    line: &geo::LegLine,
    route: &Route,
    near: &[&RestrictionWay],
    found: &[Advisory],
    fates: &[Disposition],
) -> Vec<serde_json::Value> {
    let miles = leg_miles(leg);
    let mut out = Vec::new();
    let old = leg
        .get("corridor")
        .and_then(|c| c.get("restrictions"))
        .and_then(Value::as_array);
    for r in old.into_iter().flatten() {
        let at = r.get("at_mi").and_then(Value::as_f64).unwrap_or(0.0);
        let kind = r.get("kind").map(Value::py_str).unwrap_or_default();
        let value = r
            .get("feet")
            .or_else(|| r.get("tons"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let (lat, lon) = line.point_at(at, miles);
        out.push(serde_json::json!({
            "old": true, "leg": id, "highway": road, "at_mi": at, "kind": kind,
            "value": value, "lat": lat, "lon": lon,
            "source": r.get("source").map(Value::py_str).unwrap_or_default(),
        }));
    }
    for (a, fate) in found.iter().zip(fates) {
        let w = near[a.way];
        let (rlat, rlon) = line.point_at(a.at_mi, miles);
        let route_off_m = round(route.project(a.lat, a.lon).1 * geo::M_PER_MI, 1);
        out.push(serde_json::json!({
            "old": false, "leg": id, "highway": road, "at_mi": a.at_mi,
            "kind": a.kind.name(), "value": a.value, "lat": a.lat, "lon": a.lon,
            "road_lat": rlat, "road_lon": rlon, "off_m": a.off_m, "route_off_m": route_off_m, "osm_id": w.osm_id,
            "class": w.class, "ref": w.route_ref, "name": w.name, "tunnel": w.tunnel,
            "bridge": w.bridge, "coords": w.coords, "fate": fate.name(),
        }));
    }
    out
}

pub fn main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &["pbf", "only", "extract-date", "snapshot", "report"],
            flags: &["write"],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let pbfs = pbf_paths(&args, USAGE)?;
    let date = super::extract_date(&args, &pbfs)?;
    let snapshot = args.string("snapshot", "OpenStreetMap planet file");
    let only = Only::parse(&args);
    let mut run = Run::load()?;
    let ways = read_ways(&pbfs)?;
    println!("{} restriction tags under the bake thresholds", ways.len());
    // Ways by their middle vertex's coarse cell, so a leg looks only at its own.
    let mut grid = super::Grid::new(0.02);
    for (i, w) in ways.iter().enumerate() {
        let (lat, lon) = w.coords[w.coords.len() / 2];
        grid.insert_point(lat, lon, i as u32);
    }
    let note = source_note(&snapshot, &date);
    let ledger_path = ledger::path();
    let entries = ledger::load(&ledger_path)?;
    println!(
        "{} ledger records read from {}",
        entries.len(),
        ledger_path.display()
    );
    let canadian = canadian_states(&run.world);
    let mut tally: std::collections::BTreeMap<&'static str, usize> = Default::default();
    let mut waiting: Vec<String> = Vec::new();
    let archive = std::mem::take(&mut run.archive);
    let (mut changed, mut same, mut no_archive, mut with) = (0, 0, 0, 0);
    let mut report: Vec<serde_json::Value> = Vec::new();
    for leg in run.legs_mut()?.iter_mut() {
        let id = leg_id(leg);
        if !only.wants(&id) {
            continue;
        }
        let Some(line) = archive.get(&id) else {
            no_archive += 1;
            continue;
        };
        let route = Route::new(line, leg_miles(leg));
        let near: Vec<&RestrictionWay> = grid
            .along(&route.points, 1)
            .into_iter()
            .map(|i| &ways[i as usize])
            .collect();
        let road = highway(leg);
        let found = assemble(&near, &route, &road);
        let regions = LegRegions::of(leg, line, &canadian);
        let fates = judge(&found, &id, &entries, |mi| regions.in_canada(mi));
        if args.value("report").is_some() {
            report.extend(evidence_rows(
                &id, &road, leg, line, &route, &near, &found, &fates,
            ));
        }
        for (a, d) in found.iter().zip(&fates) {
            *tally.entry(d.name()).or_default() += 1;
            match d {
                Disposition::Rejected(e) => println!(
                    "  skipped a rejected reading ({}, ledger line {}): {id} {} {} at mile {}",
                    e.reason,
                    e.line,
                    a.kind.name(),
                    a.value,
                    a.at_mi
                ),
                Disposition::NeedsVerdict => waiting.push(format!(
                    "  {id} {} {} at mile {}",
                    a.kind.name(),
                    a.value,
                    a.at_mi
                )),
                _ => {}
            }
        }
        if !found.is_empty() {
            with += 1;
            if only.is_some() {
                for a in &found {
                    println!("  {id}: {} {} at mile {}", a.kind.name(), a.value, a.at_mi);
                }
            }
        }
        let rows = Value::Array(
            found
                .iter()
                .zip(&fates)
                .filter_map(|(a, d)| written_row(a, d, &note))
                .collect(),
        );
        let corridor = corridor_mut(leg)?;
        if corridor.get("restrictions") == Some(&rows) {
            same += 1;
        } else {
            changed += 1;
            corridor.insert("restrictions", rows);
        }
    }
    run.archive = archive;
    if let Some(path) = args.value("report") {
        let text: String = report.iter().map(|r| format!("{r}\n")).collect();
        std::fs::write(path, text).map_err(|e| format!("{path}: {e}"))?;
        println!("{} evidence rows written to {path}", report.len());
    }
    if !waiting.is_empty() {
        println!(
            "{} United States readings have no verdict and are not written:",
            waiting.len()
        );
        waiting.iter().for_each(|w| println!("{w}"));
    }
    println!("Readings by verdict: {tally:?}");
    println!(
        "{changed} legs changed, {same} the same, {with} have a reading, {no_archive} with no \
         archived road kept."
    );
    run.finish(args.flag("write"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::osm::geo::LegLine;

    fn way() -> RestrictionWay {
        RestrictionWay {
            kind: Kind::LowClearance,
            value: 13.0,
            route_ref: String::new(),
            coords: Vec::new(),
            osm_id: 1,
            class: "motorway".into(),
            name: String::new(),
            tunnel: false,
            bridge: false,
        }
    }

    #[test]
    fn clearances_and_weights_parse_in_their_units() {
        assert!((parse_maxheight_ft("13'6\"").unwrap() - 13.5).abs() < 1e-9);
        assert!((parse_maxheight_ft("4.1").unwrap() - 13.451).abs() < 1e-3);
        assert_eq!(parse_maxheight_ft("13.5 ft"), Some(13.5));
        assert_eq!(parse_maxheight_ft("default"), None);
    }

    #[test]
    fn the_legal_height_tag_is_not_a_low_bridge() {
        let tags = |v: &str| -> Tags { vec![("maxheight".to_string(), v.to_string())] };
        assert!(way_restrictions(&tags("4.1")).is_empty());
        assert!(way_restrictions(&tags("13'6\"")).is_empty());
        assert_eq!(way_restrictions(&tags("4.0")).len(), 1);
        assert_eq!(way_restrictions(&tags("13'4\"")).len(), 1);
        assert!((parse_maxweight_tons("10").unwrap() - 11.023).abs() < 1e-3);
        assert_eq!(parse_maxweight_tons("20 st"), Some(20.0));
        assert_eq!(parse_maxweight_tons("40000 lbs"), Some(20.0));
    }

    #[test]
    fn a_bridge_along_the_road_bakes_and_one_across_it_does_not() {
        let line = LegLine::new((0..=20).map(|i| (30.0 + 0.01 * i as f64, -97.0)).collect());
        let route = Route::new(&line, 13.8);
        let along = RestrictionWay {
            kind: Kind::LowClearance,
            value: 13.5,
            route_ref: "US 77".into(),
            coords: vec![(30.0495, -97.0002), (30.0502, -97.0002), (30.051, -97.0002)],
            ..way()
        };
        let across = RestrictionWay {
            kind: Kind::WeightLimit,
            value: 10.0,
            route_ref: String::new(),
            coords: vec![(30.15, -97.001), (30.15, -97.0), (30.15, -96.999)],
            ..way()
        };
        let found = assemble(&[&along, &across], &route, "US-77");
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].kind, Kind::LowClearance);
        assert_eq!(found[0].value, 13.5);
    }

    /// The faults the 2026-12-09 check found: a street beside the route
    /// (the Massachusetts Avenue tunnel roadway beside the surface street in
    /// Washington, frontage roads in Texas) gave the route its clearance.
    #[test]
    fn a_road_beside_the_route_is_not_the_route() {
        let line = LegLine::new((0..=20).map(|i| (30.0 + 0.01 * i as f64, -97.0)).collect());
        let route = Route::new(&line, 13.8);
        let at = |lon: f64| vec![(30.0495, lon), (30.0502, lon), (30.051, lon)];
        // 0.0002 degrees of longitude is about 19 m at this latitude.
        let frontage = RestrictionWay {
            class: "secondary".into(),
            coords: at(-97.0002),
            ..way()
        };
        let driven = RestrictionWay {
            class: "secondary".into(),
            coords: at(-97.0),
            ..way()
        };
        let other_carriageway = RestrictionWay {
            class: "motorway".into(),
            coords: at(-97.0002),
            ..way()
        };
        let same_route = RestrictionWay {
            class: "trunk".into(),
            route_ref: "US 77;TX 6".into(),
            coords: at(-97.0002),
            ..way()
        };
        assert!(assemble(&[&frontage], &route, "I-35").is_empty());
        assert_eq!(assemble(&[&driven], &route, "I-35").len(), 1);
        assert_eq!(assemble(&[&other_carriageway], &route, "I-35").len(), 1);
        assert_eq!(assemble(&[&same_route], &route, "US-77").len(), 1);
        assert!(assemble(&[&same_route], &route, "I-35").is_empty());
    }
}
