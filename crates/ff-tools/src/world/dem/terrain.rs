//! `dem-terrain`: a leg's terrain class from the relief an elevation model
//! reads along its road, calibrated against FHWA HPMS on US legs.
//!
//! ```text
//! cargo tools dem-terrain --profiles DIR --calibrate [--report FILE.md]
//! cargo tools dem-terrain --profiles DIR [--only a:b;c:d] [--write]
//! ```
//!
//! Relief is the height range of the ground within [`WINDOW_MI`] either side
//! of each tenth of a mile, read from the profile `dem-profile` wrote; a
//! leg's relief is the median over its length, so it reads the same in both
//! directions. The two class boundaries ([`ROLLING_FT`], [`MOUNTAIN_FT`])
//! were fitted to the HPMS class of a stratified sample of US legs profiled
//! from 3DEP 1 arc-second (the same 30 m cell as MRDEM); `--calibrate`
//! re-runs the fit and reports how well relief separates the classes.
//!
//! Without `--calibrate` it writes `corridor.hpms_terrain` (labelled
//! derived) and the leg's own `terrain` word on Canadian legs, where HPMS
//! holds nothing. Alaska keeps HPMS for both; the legs where relief reads
//! another class are listed as a screen, not written.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::is_north;
use super::model::{Models, Usgs};
use super::profile::{mile_means, tenths};
use crate::cli::{Args, Spec};
use crate::pyjson::Value;
use crate::util::Result;
use crate::world::layers::{corridor_mut, leg_id, Only, Run};

const USAGE: &str = "usage: dem-terrain --profiles DIR (--calibrate [--report FILE.md] | \
                     [--only from:to;from:to] [--write])";

/// Relief is read this far either side of each point, in miles.
pub const WINDOW_MI: f64 = 1.0;
/// Median relief at or above which a leg is rolling (feet). Fitted; see
/// the module doc.
pub const ROLLING_FT: f64 = 40.0;
/// Median relief at or above which a leg is mountainous (feet). Fitted.
pub const MOUNTAIN_FT: f64 = 100.0;
/// How well the fitted boundaries separate HPMS's classes on the 238
/// calibration legs: mean recall over the three classes, then the same
/// fitted on one half and scored on the other (2026-12-09).
pub const RECALL: (f64, f64) = (0.670, 0.644);
pub const CALIBRATION_LEGS: usize = 238;

/// One profile, as `dem-profile` wrote it.
pub struct Read {
    pub leg: String,
    pub at_mi: Vec<f64>,
    pub lat_lon: Vec<(f64, f64)>,
    pub heights: Vec<f64>,
    pub segments: Vec<(f64, f64, f64)>,
    pub miles: f64,
}

pub fn load(path: &Path) -> Result<Read> {
    let v: serde_json::Value = serde_json::from_slice(
        &std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?,
    )
    .map_err(|e| format!("{}: {e}", path.display()))?;
    let pts = v["points"].as_array().ok_or("no points")?;
    Ok(Read {
        leg: v["leg"].as_str().unwrap_or_default().to_string(),
        miles: v["miles"].as_f64().unwrap_or(0.0),
        at_mi: pts.iter().map(|p| p[0].as_f64().unwrap_or(0.0)).collect(),
        lat_lon: pts
            .iter()
            .map(|p| (p[1].as_f64().unwrap_or(0.0), p[2].as_f64().unwrap_or(0.0)))
            .collect(),
        heights: pts.iter().map(|p| p[3].as_f64().unwrap_or(0.0)).collect(),
        segments: v["grade_segments"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| Some((s[0].as_f64()?, s[1].as_f64()?, s[2].as_f64()?)))
            .collect(),
    })
}

const WINDOW_EPS_MI: f64 = 1e-6;

/// The median height range within [`WINDOW_MI`] of each point.
pub fn median_relief_ft(at_mi: &[f64], heights: &[f64]) -> f64 {
    median(&mut relief_ranges(at_mi, heights))
}

/// Half the side of the square Hammond read local relief in, in miles: about
/// 6 miles (9.65 km) on a side.
pub const PLAINS_WINDOW_MI: f64 = 3.0;
/// Ground is read across that square on a grid this many points a side,
/// about 1 km apart, as close as a 30 m model needs to find a valley wall.
pub const AREA_GRID: usize = 11;
/// The square is read once a mile along the road; each point takes the
/// nearest reading.
pub const AREA_STEP_MI: f64 = 1.0;

/// The ground's height range in the square Hammond read local relief in,
/// centred on a point and aligned north-south, in feet. `None` where the
/// model answered nowhere in it.
pub fn area_relief_ft(models: &Models, lat: f64, lon: f64) -> Result<Option<f64>> {
    let half_km = PLAINS_WINDOW_MI * 1.609_344;
    let km_per_deg_lat = 111.32;
    let km_per_deg_lon = km_per_deg_lat * lat.to_radians().cos();
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for i in 0..AREA_GRID {
        for j in 0..AREA_GRID {
            let step = |k: usize| -half_km + 2.0 * half_km * k as f64 / (AREA_GRID - 1) as f64;
            let (dy, dx) = (step(i), step(j));
            if let Some((h, _)) =
                models.height_ft(lat + dy / km_per_deg_lat, lon + dx / km_per_deg_lon)?
            {
                lo = lo.min(h);
                hi = hi.max(h);
            }
        }
    }
    Ok((hi >= lo).then_some(hi - lo))
}

/// [`area_relief_ft`] for each point of a profile, read once a mile.
pub fn area_reliefs(models: &Models, r: &Read) -> Result<Vec<f64>> {
    let mut read: Vec<(f64, f64)> = Vec::new();
    let mut next = 0.0;
    for (i, at) in r.at_mi.iter().enumerate() {
        if *at + 1e-9 >= next || i + 1 == r.at_mi.len() {
            let (lat, lon) = r.lat_lon[i];
            if let Some(v) = area_relief_ft(models, lat, lon)? {
                read.push((*at, v));
            }
            next = at + AREA_STEP_MI;
        }
    }
    Ok(r.at_mi
        .iter()
        .map(|at| {
            read.iter()
                .min_by(|a, b| (a.0 - at).abs().total_cmp(&(b.0 - at).abs()))
                .map_or(0.0, |v| v.1)
        })
        .collect())
}
/// Hammond's plains have local relief classes 1 and 2, 0 to 300 ft
/// (Hammond 1964; grouped as plains in Dikau, Brabb and Mark, USGS
/// Open-File Report 91-634, Table 4). Ground with this much relief or more
/// in the square [`area_relief_ft`] reads is not plains.
pub const PLAINS_RELIEF_FT: f64 = 300.0;

/// The height range within [`WINDOW_MI`] of each point, point by point.
pub fn relief_ranges(at_mi: &[f64], heights: &[f64]) -> Vec<f64> {
    relief_ranges_within(at_mi, heights, WINDOW_MI)
}

/// The height range within `window_mi` of each point, point by point.
pub fn relief_ranges_within(at_mi: &[f64], heights: &[f64], window_mi: f64) -> Vec<f64> {
    let n = at_mi.len();
    let mut ranges = Vec::with_capacity(n);
    let (mut lo, mut hi) = (0usize, 0usize);
    for i in 0..n {
        // The tolerance keeps a point exactly a window away in the window
        // both ways, whatever rounding the leg's miles carry.
        while at_mi[lo] < at_mi[i] - window_mi - WINDOW_EPS_MI {
            lo += 1;
        }
        while hi + 1 < n && at_mi[hi + 1] <= at_mi[i] + window_mi + WINDOW_EPS_MI {
            hi += 1;
        }
        let w = &heights[lo..=hi];
        let (min, max) = w
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), h| (a.min(*h), b.max(*h)));
        ranges.push(max - min);
    }
    ranges
}

/// Each point's class by the leg rule's own measure and boundaries, run
/// together into `(start_mi, end_mi, type)` stretches that cover the leg
/// from 0 to `miles`. A run ends halfway between its last point and the
/// next run's first.
///
/// `area` is the ground's height range in the square Hammond reads around
/// each point ([`area_relief_ft`]); a level point with [`PLAINS_RELIEF_FT`]
/// or more there is written rolling.
pub fn stretches(
    at_mi: &[f64],
    heights: &[f64],
    area: &[f64],
    miles: f64,
    rolling: f64,
    mountain: f64,
) -> Vec<(f64, f64, i64)> {
    let ranges = relief_ranges(at_mi, heights);
    let wide = area;
    let mut out: Vec<(f64, f64, i64)> = Vec::new();
    for (i, relief) in ranges.iter().enumerate() {
        let mut kind = class_for(*relief, rolling, mountain).0;
        // Level along the road but not plains around it: a valley floor
        // between mountains, where the road still winds with the valley.
        if kind == 1 && wide[i] >= PLAINS_RELIEF_FT {
            kind = 2;
        }
        match out.last_mut() {
            Some(last) if last.2 == kind => {}
            Some(last) => {
                let cut = ff_core::pyfmt::round_py_n((at_mi[i - 1] + at_mi[i]) / 2.0, 2);
                last.1 = cut;
                out.push((cut, cut, kind));
            }
            None => out.push((0.0, 0.0, kind)),
        }
    }
    if let Some(last) = out.last_mut() {
        last.1 = miles;
    }
    out.retain(|s| s.1 > s.0);
    out
}

/// [`stretches`] as the leg stores them: one line of `start-end:type`
/// entries, comma separated. A leg has dozens, and the map's JSON layout
/// would spend five lines on each as arrays.
fn stretch_text(r: &Read, area: &[f64], rolling: f64, mountain: f64) -> String {
    stretches(&r.at_mi, &r.heights, area, r.miles, rolling, mountain)
        .into_iter()
        .map(|(a, b, k)| {
            format!(
                "{}-{}:{k}",
                Value::from(a).py_str(),
                Value::from(b).py_str()
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// What the stretch list adds to the record's source.
pub fn stretch_source(rolling: f64, mountain: f64) -> String {
    format!(
        " Stretches: DERIVED for the curve screen. Each tenth of a mile takes the class of its \
         own height range within {WINDOW_MI} mi either side along the road ({rolling:.0} ft \
         rolling, {mountain:.0} ft mountainous), except that a level point is written rolling \
         unless it is plains: under {PLAINS_RELIEF_FT:.0} ft of local relief, the range of \
         the ground in a square about 6 mi (9.65 km) on a side, centred on the road and read \
         from the same model on a {AREA_GRID} by {AREA_GRID} grid once a mile. The figure and \
         window are Hammond's (E. H. Hammond, 1964, Classes of land surface form in the forty-\
         eight states, U.S.A., Annals of the Association of American Geographers 54, map \
         supplement 4; plains are relief classes 1 and 2, as grouped in USGS Open-File Report \
         91-634, Dikau, Brabb and Mark, Table 4). Hammond's second test, that over half the \
         window slopes gently, is not applied. A run of one class is a stretch, written \
         start_mi-end_mi:type and cut halfway between its last point and the next run's first."
    )
}

fn median(v: &mut [f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    let m = v.len() / 2;
    if v.len() % 2 == 1 {
        v[m]
    } else {
        (v[m - 1] + v[m]) / 2.0
    }
}

/// Share of the leg whose one-mile grade is 3 percent or more either way:
/// reported beside relief in the calibration, not used to classify.
pub fn steep_share(r: &Read) -> f64 {
    let t = tenths(&r.segments, r.miles);
    let m = mile_means(&t);
    m.iter().filter(|g| g.abs() >= 3.0).count() as f64 / m.len().max(1) as f64
}

/// HPMS class `(type, name)` for a relief, by the fitted boundaries.
pub fn class_for(relief_ft: f64, rolling: f64, mountain: f64) -> (i64, &'static str) {
    if relief_ft >= mountain {
        (3, "mountainous")
    } else if relief_ft >= rolling {
        (2, "rolling")
    } else {
        (1, "level")
    }
}

/// The leg's own `terrain` word for an HPMS class.
pub fn terrain_word(kind: i64) -> &'static str {
    match kind {
        3 => "mountain",
        2 => "hills",
        _ => "flat",
    }
}

pub fn source(rolling: f64, mountain: f64, dataset: &str) -> String {
    format!(
        "DERIVED, not read: Canada has no national road terrain inventory like HPMS. Input: \
         ground heights read from {dataset} every 0.1 mi on the leg's own road in OpenStreetMap \
         (on the archived road where none was found; see the grade records for the share). Rule: \
         the median, over the leg, of the height range within {WINDOW_MI} mi either side of \
         each point; {rolling:.0} ft or more is rolling, {mountain:.0} ft or more mountainous, \
         else level. The two boundaries were fitted to the HPMS Terrain_Type of {CALIBRATION_LEGS} \
         US legs profiled from USGS 3DEP 1 arc-second; they agree with HPMS {:.0} percent of the \
         time by mean recall ({:.0} percent on held-out halves), so a third of legs would read \
         another class than HPMS gives. Independent of the stored grade profile.",
        RECALL.0 * 100.0,
        RECALL.1 * 100.0
    )
}

/// The layer's record in `world_source/meta.json`.
pub fn meta(rolling: f64, mountain: f64, tally: &BTreeMap<&str, usize>) -> Value {
    let mut classes = crate::pyjson::Object::new();
    for (k, v) in tally {
        classes.insert(*k, Value::from(*v as i64));
    }
    Value::Object(crate::pyobj! {
        "kind" => "derived",
        "command" => "cargo tools dem-terrain",
        "window_mi" => WINDOW_MI,
        "rolling_from_ft" => rolling,
        "mountainous_from_ft" => mountain,
        "calibration_legs" => CALIBRATION_LEGS as i64,
        "mean_recall" => RECALL.0,
        "mean_recall_held_out" => RECALL.1,
        "classes" => Value::Object(classes),
        "source" => "hpms_terrain and terrain word of the legs that start in Canada or cross \
            into it from the lower 48, from ground relief read from Natural Resources Canada \
            MRDEM-30 (and USGS 3DEP 1/3 arc-second where a leg leaves Canada); boundaries fitted to FHWA HPMS Terrain_Type on US \
            legs read from USGS 3DEP 1 arc-second. Alaska keeps HPMS.",
    })
}

/// Confusion counts `[hpms][ours]`, classes 1 to 3 at index 0 to 2.
type Confusion = [[usize; 3]; 3];

fn confusion(rows: &[(f64, i64)], rolling: f64, mountain: f64) -> Confusion {
    let mut c = [[0usize; 3]; 3];
    for &(relief, hpms) in rows {
        let ours = class_for(relief, rolling, mountain).0;
        c[(hpms - 1) as usize][(ours - 1) as usize] += 1;
    }
    c
}

/// Mean recall over the three classes.
fn balanced(c: &Confusion) -> f64 {
    (0..3)
        .map(|k| {
            let n: usize = c[k].iter().sum();
            if n == 0 {
                0.0
            } else {
                c[k][k] as f64 / n as f64
            }
        })
        .sum::<f64>()
        / 3.0
}

/// The boundaries on a 10 ft grid that give the best balanced accuracy.
pub fn fit(rows: &[(f64, i64)]) -> (f64, f64, f64) {
    let mut best = (0.0, 0.0, -1.0);
    for a in (10..2000).step_by(10) {
        for b in ((a + 10)..3000).step_by(10) {
            let s = balanced(&confusion(rows, a as f64, b as f64));
            if s > best.2 {
                best = (a as f64, b as f64, s);
            }
        }
    }
    best
}

fn hpms_of(leg: &Value) -> Option<i64> {
    leg.get("corridor")?
        .get("hpms_terrain")?
        .get("type")?
        .as_i64()
}

fn profiles_in(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    v.sort();
    v
}

pub fn main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &["profiles", "only", "report", "rolling-ft", "mountain-ft"],
            flags: &["calibrate", "write"],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let dir = PathBuf::from(args.value("profiles").ok_or(USAGE)?);
    let mut run = Run::load()?;
    let mut reads: BTreeMap<String, Read> = BTreeMap::new();
    for p in profiles_in(&dir) {
        let r = load(&p)?;
        reads.insert(r.leg.clone(), r);
    }
    println!("{} profiles read from {}.", reads.len(), dir.display());
    let legs = run.legs_mut()?.clone();
    if args.flag("calibrate") {
        return calibrate(&legs, &reads, args.value("report"));
    }
    let num = |k: &str, d: f64| args.value(k).and_then(|v| v.parse().ok()).unwrap_or(d);
    let (rolling, mountain) = (
        num("rolling-ft", ROLLING_FT),
        num("mountain-ft", MOUNTAIN_FT),
    );
    if rolling.is_nan() || mountain.is_nan() {
        return Err(
            "no fitted boundaries yet: run --calibrate, or pass --rolling-ft and \
                    --mountain-ft"
                .into(),
        );
    }
    let only = Only::parse(&args);
    let world = run.world.clone();
    let areas = read_areas(&world, &legs, &reads, &only)?;
    let (mut changed, mut missing) = (0, 0);
    let mut disagree: Vec<String> = Vec::new();
    let mut tally: BTreeMap<&str, usize> = BTreeMap::new();
    for leg in run.legs_mut()?.iter_mut() {
        let id = leg_id(leg);
        if !is_north(&world, leg) || !only.wants(&id) {
            continue;
        }
        let Some(r) = reads.get(&id) else {
            missing += 1;
            continue;
        };
        let relief = median_relief_ft(&r.at_mi, &r.heights);
        let (kind, name) = class_for(relief, rolling, mountain);
        let canadian = crate::world::country::leg_touches(&world, leg, "CA");
        if only.is_some() {
            println!("  {id}: relief {relief:.0} ft, {name}");
        }
        if !canadian {
            // Alaska keeps HPMS, an official reading, for both its class and
            // its terrain word; a disagreement is listed, not written. No
            // stretches either: a derived stretch does not override a read
            // class.
            if let Some(h) = hpms_of(leg).filter(|h| *h != kind) {
                disagree.push(format!(
                    "{id}: HPMS {}, relief {relief:.0} ft reads {name}",
                    super::super::layers::hpms::terrain::terrain_name(h).unwrap_or("?")
                ));
            }
            continue;
        }
        *tally.entry(name).or_default() += 1;
        let Some(area) = areas.get(&id) else {
            missing += 1;
            continue;
        };
        let runs = stretch_text(r, area, rolling, mountain);
        let before = leg.clone();
        {
            let text = format!(
                "{}{}",
                source(
                    rolling,
                    mountain,
                    "Natural Resources Canada MRDEM-30 (and USGS 3DEP 1/3 arc-second where \
                     a leg leaves Canada)"
                ),
                stretch_source(rolling, mountain)
            );
            let row = Value::Object(crate::pyobj! {
                "type" => kind,
                "name" => name,
                "sections" => 0i64,
                "source" => text.as_str(),
                "stretches" => runs.as_str(),
            });
            corridor_mut(leg)?.insert("hpms_terrain", row);
        }
        if let Some(obj) = leg.as_object_mut() {
            obj.insert("terrain", Value::from(terrain_word(kind)));
        }
        if *leg != before {
            changed += 1;
        }
    }
    println!(
        "{} Alaska legs where relief and HPMS disagree (kept as HPMS):",
        disagree.len()
    );
    for d in &disagree {
        println!("  {d}");
    }
    println!(
        "{changed} legs changed; classes {tally:?}; {missing} north legs had no profile and were \
         kept."
    );
    // The record counts the whole map, so a run over a few legs leaves it.
    if !only.is_some() {
        run.world
            .insert("dem_terrain_bake", meta(rolling, mountain, &tally));
    }
    run.finish(args.flag("write"))
}

/// Hammond's area relief along every Canadian leg the run writes, read in
/// parallel: each square is 121 readings, and the tiles come by HTTP.
fn read_areas(
    world: &crate::pyjson::Object,
    legs: &[Value],
    reads: &BTreeMap<String, Read>,
    only: &Only,
) -> Result<BTreeMap<String, Vec<f64>>> {
    use rayon::prelude::*;
    let cache = crate::util::repo_root().join(".route-cache/dem/tiles");
    let models = Models::open(&cache, true, Usgs::Third)?;
    let wanted: Vec<&Read> = legs
        .iter()
        .filter(|leg| {
            is_north(world, leg)
                && only.wants(&leg_id(leg))
                && crate::world::country::leg_touches(world, leg, "CA")
        })
        .filter_map(|leg| reads.get(&leg_id(leg)))
        .collect();
    println!("Reading area relief along {} legs.", wanted.len());
    let done = std::sync::atomic::AtomicUsize::new(0);
    let out: Vec<Result<(String, Vec<f64>)>> = wanted
        .par_iter()
        .map(|r| {
            let v = area_reliefs(&models, r).map_err(|e| format!("{}: {e}", r.leg))?;
            let n = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            if n.is_multiple_of(50) {
                println!("  {n} of {} read", wanted.len());
            }
            Ok((r.leg.clone(), v))
        })
        .collect();
    out.into_iter().collect()
}

fn calibrate(legs: &[Value], reads: &BTreeMap<String, Read>, report: Option<&str>) -> Result<i32> {
    let mut rows = Vec::new();
    let mut detail = Vec::new();
    for leg in legs {
        let id = leg_id(leg);
        let (Some(r), Some(h)) = (reads.get(&id), hpms_of(leg)) else {
            continue;
        };
        if !(1..=3).contains(&h) {
            continue;
        }
        let relief = median_relief_ft(&r.at_mi, &r.heights);
        rows.push((relief, h));
        detail.push((id, h, relief, steep_share(r)));
    }
    if rows.is_empty() {
        return Err("no profiled leg has an HPMS class".into());
    }
    let (rolling, mountain, score) = fit(&rows);
    // Two-fold check: fit on half, score on the other half.
    let (even, odd): (Vec<_>, Vec<_>) = rows.iter().enumerate().partition(|(i, _)| i % 2 == 0);
    let even: Vec<(f64, i64)> = even.into_iter().map(|(_, r)| *r).collect();
    let odd: Vec<(f64, i64)> = odd.into_iter().map(|(_, r)| *r).collect();
    let (a1, b1, _) = fit(&even);
    let (a2, b2, _) = fit(&odd);
    let held = (balanced(&confusion(&odd, a1, b1)) + balanced(&confusion(&even, a2, b2))) / 2.0;
    let c = confusion(&rows, rolling, mountain);
    let total: usize = c.iter().flatten().sum();
    let right: usize = (0..3).map(|k| c[k][k]).sum();
    let mut s = String::new();
    s.push_str(&format!(
        "# Terrain class from relief: calibration against HPMS\n\n{} US legs with an HPMS \
         class (stratified: up to 80 per class, at least 30 miles, at least 50 HPMS sections). \
         Relief: the median ground height range within {WINDOW_MI} mi either side of every \
         tenth of a mile, 3DEP 1 arc-second.\n\nFitted boundaries (best mean recall over the \
         three classes, 10 ft grid): rolling from {rolling:.0} ft, mountainous from \
         {mountain:.0} ft.\n\nMean recall {:.1} percent; plain accuracy {:.1} percent \
         ({right} of {total}). Two-fold check (fit on half, score the other): mean recall \
         {:.1} percent.\n\n| HPMS \\ relief | level | rolling | mountainous |\n|---|---|---|---|\n",
        rows.len(),
        score * 100.0,
        right as f64 / total as f64 * 100.0,
        held * 100.0,
    ));
    for (k, name) in ["level", "rolling", "mountainous"].iter().enumerate() {
        s.push_str(&format!(
            "| {name} | {} | {} | {} |\n",
            c[k][0], c[k][1], c[k][2]
        ));
    }
    s.push_str(
        "\n| Leg | HPMS | Relief (ft) | Steep share (one-mile grade 3 pct+) |\n|---|---|---|---|\n",
    );
    detail.sort_by(|a, b| a.1.cmp(&b.1).then(a.2.total_cmp(&b.2)));
    for (id, h, relief, steep) in &detail {
        s.push_str(&format!(
            "| {id} | {h} | {relief:.0} | {:.1} |\n",
            steep * 100.0
        ));
    }
    println!("{}", s.lines().take(14).collect::<Vec<_>>().join("\n"));
    if let Some(path) = report {
        std::fs::write(path, &s).map_err(|e| format!("{path}: {e}"))?;
        println!("Report written to {path}.");
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relief_is_the_same_both_ways() {
        let at: Vec<f64> = (0..300).map(|i| i as f64 * 0.1).collect();
        let h: Vec<f64> = at
            .iter()
            .map(|m| 1000.0 + 300.0 * (m / 3.0).sin() + m * 4.0)
            .collect();
        let rev_at: Vec<f64> = at.iter().rev().map(|m| 29.9 - m).collect();
        let rev_h: Vec<f64> = h.iter().rev().copied().collect();
        let a = median_relief_ft(&at, &h);
        let b = median_relief_ft(&rev_at, &rev_h);
        assert!((a - b).abs() < 1e-9, "{a} {b}");
    }

    #[test]
    fn stretches_cover_the_leg_and_follow_the_ground() {
        // Ten flat miles, then ten that swing 300 ft a mile.
        let at: Vec<f64> = (0..=200).map(|i| i as f64 * 0.1).collect();
        let h: Vec<f64> = at
            .iter()
            .map(|m| {
                if *m < 10.0 {
                    1000.0
                } else {
                    1000.0 + 150.0 * (m * 3.0).sin()
                }
            })
            .collect();
        let flat_area = vec![0.0; at.len()];
        let runs = stretches(&at, &h, &flat_area, 20.0, ROLLING_FT, MOUNTAIN_FT);
        assert_eq!(runs.first().map(|r| (r.0, r.2)), Some((0.0, 1)));
        assert_eq!(runs.last().map(|r| (r.1, r.2)), Some((20.0, 3)));
        assert!(runs
            .windows(2)
            .all(|w| w[0].1 == w[1].0 && w[0].2 != w[1].2));
        // Level until the window first reaches the hills a mile ahead.
        assert!((runs[0].1 - 9.05).abs() < 0.11, "{runs:?}");
    }

    #[test]
    fn a_flat_valley_floor_between_mountains_is_not_level() {
        // Twenty miles flat along the road; walls rise beside its second
        // half, which the road never climbs.
        let at: Vec<f64> = (0..=200).map(|i| i as f64 * 0.1).collect();
        let h = vec![3000.0; at.len()];
        let area: Vec<f64> = at
            .iter()
            .map(|m| if *m < 10.0 { 120.0 } else { 2400.0 })
            .collect();
        let runs = stretches(&at, &h, &area, 20.0, ROLLING_FT, MOUNTAIN_FT);
        assert_eq!(runs, vec![(0.0, 9.95, 1), (9.95, 20.0, 2)]);
    }

    #[test]
    fn boundaries_split_three_clean_groups() {
        let rows = vec![
            (50.0, 1),
            (80.0, 1),
            (300.0, 2),
            (350.0, 2),
            (900.0, 3),
            (1200.0, 3),
        ];
        let (a, b, s) = fit(&rows);
        assert!(
            s > 0.99 && a > 80.0 && a <= 300.0 && b > 350.0 && b <= 900.0,
            "{a} {b} {s}"
        );
        assert_eq!(class_for(340.0, a, b).1, "rolling");
    }
}
