//! `cargo tools rail-export-sample`: a small real export, in the schema the
//! Locomotive map worker will deliver, built from two federal layers. It
//! stands in for those regions until the map worker's export arrives, and
//! is replaced by it region by region.
//!
//! ```text
//! cargo tools rail-export-sample [--states NE,KS] [--out data/rail_export]
//!     [--clip-m 1000] [--tc-inventory CSV] [--refresh]
//! ```
//!
//! Sources (both public domain, USDOT/BTS National Transportation Atlas):
//!
//! * `NTAD_North_American_Rail_Network_Lines` (NARN): one segment per arc,
//!   `narn:<FRAARCID>`. Traffic and usage are derived from `NET` and
//!   `PASSNGR` (see [`traffic_of`]); counts and speed from the crossings on
//!   the arc (median), else from the arcs of the same subdivision.
//! * `NTAD_Railroad_Grade_Crossings` (the FRA inventory): one crossing per
//!   record, `fra:<CrossingID>`. Position, road, warning devices, whistle
//!   ban, train counts and timetable speed are read. The segment is derived:
//!   the nearest arc within [`LINK_M`], preferring the railroad the record
//!   names.
//!
//! * With `--tc-inventory FILE`, Transport Canada's Grade Crossings
//!   Inventory (Open Government Licence - Canada) gives the crossings of
//!   the Canadian provinces named in `--states`, `tc:<TC Number>`; NARN
//!   gives their lines. See [`super::tc`] for what is read and what is
//!   assumed. Regions are `CA-<province>`.
//!
//! Only what lies within `--clip-m` of a trucking leg is kept, so the
//! sample stays small. Answers are cached under `.route-cache/rail-ntad/`.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use serde_json::{json, Value as J};
use sha2::{Digest, Sha256};

use super::geom::{dist, nearest_on, simplify, Plane};
use super::{fra_passenger, tc};
use crate::cli::{Args, Spec};
use crate::util::{self, Result};
use crate::world::layers::hpms::Client;
use crate::world::layers::{Grid, Run};

const USAGE: &str =
    "usage: rail-export-sample [--states NE,KS] [--out DIR] [--clip-m M] [--tc-inventory CSV] [--refresh]";

const NTAD: &str = "https://services.arcgis.com/xOi1kZaI0eWDREZv/arcgis/rest/services";
const LINES: &str = "NTAD_North_American_Rail_Network_Lines";
const CROSSINGS: &str = "NTAD_Railroad_Grade_Crossings";
/// Arc lines are cut to the part within this of a leg: the 800 m reach of
/// a stretch beside the road, and a margin (director's ruling,
/// 2026-12-30). A crossing is kept within `--clip-m`.
pub const TRIM_M: f64 = 1500.0;
/// A crossing links to an arc this close.
pub const LINK_M: f64 = 60.0;
/// Arc lines are kept within this of the track as NARN draws it (the
/// schema asks for 10 m).
const SIMPLIFY_M: f64 = 5.0;
const PAGE: usize = 2000;

pub use super::counts::{assumed_counts, carries_passengers, silent_count, ASSUMED_COUNTS};

/// The releases read, from each layer's own description (checked
/// 2026-12-30).
pub const LINES_RELEASE: &str = "2026-10-19";
pub const CROSSINGS_RELEASE: &str = "2026-10-09";

/// `(traffic, usage, passenger services)` from NARN's `NET` and `PASSNGR`
/// codes (NARN data dictionary, doi 10.21949/1528950). `None` for a rail
/// ferry, which is not track. DERIVED: NARN does not tell a main line from
/// a branch; `usage` is refined later by [`refine_usage`].
pub fn traffic_of(
    net: &str,
    passngr: &str,
) -> Option<(&'static str, &'static str, Vec<&'static str>)> {
    let passenger: Vec<&str> = match passngr {
        "A" => vec!["intercity"],
        "B" | "E" => vec!["intercity", "commuter"],
        "C" => vec!["commuter"],
        "I" => vec!["intercity"],
        "T" => vec!["tourist"],
        _ => vec![],
    };
    let (traffic, usage) = match net {
        // Main sub network, and passing sidings on it.
        "M" | "S" => ("freight", "branch"),
        "I" | "O" => ("freight", "industrial"),
        "Y" => ("freight", "yard"),
        "A" | "R" | "T" | "X" => ("out_of_use", "branch"),
        "F" => return None,
        _ => ("uncertain", "branch"),
    };
    // Rapid transit is out of scope (streetcars and light rail).
    let traffic = if passngr == "R" {
        "uncertain"
    } else if traffic == "freight" && !passenger.is_empty() {
        "shared"
    } else {
        traffic
    };
    Some((traffic, usage, passenger))
}

/// A line of the main network is `main` when the defence network carries
/// it, it has two tracks or more, or its crossings report ten trains a day
/// or more; otherwise `branch`. DERIVED.
pub fn refine_usage(net: &str, stracnet: &str, tracks: u32, trains: Option<f64>) -> &'static str {
    if !matches!(net, "M" | "S") {
        return match net {
            "I" | "O" => "industrial",
            "Y" => "yard",
            _ => "branch",
        };
    }
    if stracnet == "S" || tracks >= 2 || trains.is_some_and(|t| t >= 10.0) {
        "main"
    } else {
        "branch"
    }
}

/// The inventory's warning device code, as the schema's words.
pub fn warning_of(wdcode: &str) -> Vec<&'static str> {
    match wdcode {
        "All other Gates" | "Four Quad (full barrier) Gates" => vec!["gates", "lights", "bell"],
        "Flashing lights" | "Highway signals, bells" | "Special Active Warning Devices" => {
            vec!["lights", "bell"]
        }
        "Crossbucks" => vec!["crossbucks"],
        "Stop signs" => vec!["crossbucks", "stop_sign"],
        _ => vec![],
    }
}

pub fn horn_of(whistle_ban: &str) -> &'static str {
    match whistle_ban {
        "No" => "sounded",
        "24 hr" => "quiet_zone",
        _ => "unknown",
    }
}

/// NARN's owner code for a railway Transport Canada names, where the two
/// are the same company. Used only to break a near tie between tracks.
fn tc_railroad(name: &str) -> Option<&'static str> {
    match name {
        n if n.starts_with("Canadian National") => Some("CN"),
        n if n.starts_with("Canadian Pacific") => Some("CPKC"),
        n if n.starts_with("Carlton Trail") => Some("CTRW"),
        n if n.starts_with("Great Sandhills") => Some("GSR"),
        n if n.starts_with("Great Western") => Some("GWRS"),
        n if n.starts_with("Last Mountain") => Some("LMR"),
        n if n.starts_with("Fife Lake") => Some("FLR"),
        n if n.starts_with("Southern Railway of British") => Some("SRY"),
        _ => None,
    }
}

/// A road name that is a numbered highway ("Hwy 42", "Highway 16") is its
/// route number too.
fn tc_ref(road: &str) -> &str {
    let l = road.to_ascii_lowercase();
    if l.starts_with("hwy") || l.starts_with("highway") || l.starts_with("route") {
        road
    } else {
        ""
    }
}

fn s(v: &J, k: &str) -> String {
    match &v[k] {
        J::String(x) => x.trim().to_string(),
        J::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn num(v: &J, k: &str) -> Option<f64> {
    match &v[k] {
        J::Number(n) => n.as_f64(),
        J::String(x) => x.trim().parse().ok(),
        _ => None,
    }
}

fn r6(x: f64) -> f64 {
    (x * 1e6).round() / 1e6
}

fn fetch_all(client: &Client, layer: &str, where_: &str) -> Result<Vec<J>> {
    let mut out = Vec::new();
    let mut offset = 0;
    loop {
        let page = client.query(&[
            ("where", where_.to_string()),
            ("outFields", "*".into()),
            ("outSR", "4326".into()),
            ("geometryPrecision", "6".into()),
            ("orderByFields", "OBJECTID".into()),
            ("resultOffset", offset.to_string()),
            ("resultRecordCount", PAGE.to_string()),
            ("f", "json".into()),
        ])?;
        let feats = page["features"]
            .as_array()
            .ok_or_else(|| format!("{layer}: no features in the answer"))?;
        let n = feats.len();
        out.extend(feats.iter().cloned());
        let more = page["exceededTransferLimit"].as_bool().unwrap_or(false);
        if n == 0 || (!more && n < PAGE) {
            break;
        }
        offset += n;
    }
    Ok(out)
}

/// Day counts, night counts and timetable speeds gathered for one line.
type Readings = (Vec<f64>, Vec<f64>, Vec<f64>);

struct Arc {
    attrs: J,
    pts: Vec<(f64, f64)>,
    state: String,
}

pub fn main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &["states", "out", "clip-m", "tc-inventory"],
            flags: &["refresh"],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let states: Vec<String> = args
        .string("states", "NE,KS")
        .split(',')
        .map(|x| x.trim().to_ascii_uppercase())
        .filter(|x| x.len() == 2)
        .collect();
    let out_dir = args
        .path("out")
        .unwrap_or_else(|| util::repo_root().join("data").join("rail_export"));
    let clip_m: f64 = args.number("clip-m", 1000.0).map_err(|e| e.to_string())?;
    let refresh = args.flag("refresh");
    let tc_path = args.path("tc-inventory");
    let list = states
        .iter()
        .map(|x| format!("'{x}'"))
        .collect::<Vec<_>>()
        .join(",");

    let lines_client = Client::service(
        "NTAD rail lines",
        &format!("{NTAD}/{LINES}/FeatureServer/0/query"),
        "rail-ntad",
        refresh,
    );
    let xing_client = Client::service(
        "NTAD grade crossings",
        &format!("{NTAD}/{CROSSINGS}/FeatureServer/0/query"),
        "rail-ntad",
        refresh,
    );
    let arcs_raw = fetch_all(&lines_client, LINES, &format!("STATEAB IN ({list})"))?;
    let xings_raw = fetch_all(
        &xing_client,
        CROSSINGS,
        &format!("StateAbbreviation IN ({list})"),
    )?;
    println!(
        "{} arcs and {} crossings read for {}",
        arcs_raw.len(),
        xings_raw.len(),
        states.join(", ")
    );

    // The trucking legs, filed for a clip test.
    let run = Run::load()?;
    let mut road_grid = Grid::new(0.02);
    let roads: Vec<Vec<(f64, f64)>> = run.archive.values().map(|l| l.points.clone()).collect();
    for (i, r) in roads.iter().enumerate() {
        road_grid.insert_line(r, i as u32);
    }
    let within = |pts: &[(f64, f64)], clip_m: f64| -> bool {
        let plane = Plane::around(pts);
        let mine: Vec<(f64, f64)> = pts.iter().map(|p| plane.xy(p.0, p.1)).collect();
        for ri in road_grid.along(pts, 1) {
            let road: Vec<(f64, f64)> = roads[ri as usize]
                .iter()
                .map(|p| plane.xy(p.0, p.1))
                .collect();
            for p in &mine {
                if nearest_on(&road, *p).0 <= clip_m {
                    return true;
                }
            }
            for p in &road {
                if nearest_on(&mine, *p).0 <= clip_m {
                    return true;
                }
            }
        }
        false
    };
    let near_road = |pts: &[(f64, f64)]| within(pts, clip_m);

    let mut trim = (0usize, 0usize); // arc points before and after the cut
                                     // Arcs near a road, simplified, then cut to the part within TRIM_M of
                                     // a leg.
    let mut arcs: Vec<Arc> = Vec::new();
    for f in &arcs_raw {
        let a = &f["attributes"];
        let Some(paths) = f["geometry"]["paths"].as_array() else {
            continue;
        };
        let mut pts: Vec<(f64, f64)> = Vec::new();
        for path in paths {
            for p in path.as_array().into_iter().flatten() {
                if let (Some(x), Some(y)) = (p[0].as_f64(), p[1].as_f64()) {
                    if pts.last() != Some(&(y, x)) {
                        pts.push((y, x));
                    }
                }
            }
        }
        if pts.len() < 2 || traffic_of(&s(a, "NET"), &s(a, "PASSNGR")).is_none() {
            continue;
        }
        if !near_road(&pts) {
            continue;
        }
        let plane = Plane::around(&pts);
        let xy: Vec<(f64, f64)> = pts.iter().map(|p| plane.xy(p.0, p.1)).collect();
        let keep = simplify(&xy, SIMPLIFY_M);
        let pts: Vec<(f64, f64)> = keep.iter().map(|&i| pts[i]).collect();
        // The first to the last piece within reach. Simplified first, so
        // the points kept are the ones the whole arc keeps.
        let reach: Vec<usize> = (0..pts.len() - 1)
            .filter(|&i| within(&pts[i..=i + 1], TRIM_M))
            .collect();
        trim.0 += pts.len();
        let pts = match (reach.first(), reach.last()) {
            (Some(&a), Some(&b)) => pts[a..=b + 1].to_vec(),
            _ => pts,
        };
        trim.1 += pts.len();
        arcs.push(Arc {
            attrs: a.clone(),
            pts,
            state: s(a, "STATEAB"),
        });
    }
    let mut arc_grid = Grid::new(0.005);
    for (i, a) in arcs.iter().enumerate() {
        arc_grid.insert_line(&a.pts, i as u32);
    }

    // Crossings linked to an arc: the nearest within LINK_M, the record's
    // own railroad winning a near tie (20 m).
    let link = |lat: f64, lon: f64, own_rr: &dyn Fn(&J) -> bool| -> Option<(usize, f64)> {
        let mut best: Option<(f64, usize, f64)> = None;
        let plane = Plane::around(&[(lat, lon)]);
        let p = plane.xy(lat, lon);
        for ai in arc_grid.along(&[(lat, lon), (lat, lon)], 1) {
            let arc = &arcs[ai as usize];
            let xy: Vec<(f64, f64)> = arc.pts.iter().map(|q| plane.xy(q.0, q.1)).collect();
            let (d, i, t, _) = nearest_on(&xy, p);
            if d > LINK_M {
                continue;
            }
            let score = if own_rr(&arc.attrs) { d - 20.0 } else { d };
            let at_m = xy[..=i].windows(2).map(|w| dist(w[0], w[1])).sum::<f64>()
                + t * dist(xy[i], xy[(i + 1).min(xy.len() - 1)]);
            if best.is_none_or(|(b, _, _)| score < b) {
                best = Some((score, ai as usize, at_m));
            }
        }
        best.map(|(_, ai, at_m)| (ai, at_m))
    };
    let mut crossings: Vec<(usize, J, f64)> = Vec::new(); // (arc, attrs, at_m)
    let mut unlinked = 0;
    for f in &xings_raw {
        let a = &f["attributes"];
        let (Some(lat), Some(lon)) = (num(a, "LATITUDE"), num(a, "Longitude")) else {
            continue;
        };
        if lat == 0.0 && lon == 0.0 {
            continue;
        }
        if !near_road(&[(lat, lon), (lat, lon)]) {
            continue;
        }
        let rr = s(a, "RailroadCode");
        let own = |arc: &J| {
            s(arc, "RROWNER1") == rr || (1..=9).any(|k| s(arc, &format!("TRKRGHTS{k}")) == rr)
        };
        match link(lat, lon, &own) {
            Some((ai, at_m)) => crossings.push((ai, a.clone(), at_m)),
            None => unlinked += 1,
        }
    }
    // Passenger trains per day at each kept US row, from FRA's inventory.
    let us_ids: Vec<String> = crossings
        .iter()
        .map(|(_, a, _)| s(a, "CrossingID"))
        .filter(|x| !x.is_empty())
        .collect();
    let (fra_pass, fra_release) = if us_ids.is_empty() {
        (HashMap::new(), String::new())
    } else {
        (
            fra_passenger::fetch(&us_ids, refresh)?,
            fra_passenger::release(refresh)?,
        )
    };
    println!(
        "{NAME}: {} of {} kept US rows state passenger trains per day (rows updated {fra_release})",
        fra_pass.len(),
        us_ids.len(),
        NAME = fra_passenger::NAME
    );
    let mut tc_linked: Vec<(usize, tc::Crossing, f64)> = Vec::new();
    let mut tc_rows = 0;
    if let Some(path) = &tc_path {
        let canadian: Vec<String> = states
            .iter()
            .filter(|x| tc::is_canadian(x))
            .cloned()
            .collect();
        let (rows, report) = tc::read_file(path, &canadian)?;
        tc_rows = report.in_provinces;
        let (mut far, mut none) = (0, 0);
        for c in rows {
            if !near_road(&[(c.lat, c.lon), (c.lat, c.lon)]) {
                far += 1;
                continue;
            }
            let code = tc_railroad(&c.railway);
            let own = |arc: &J| code.is_some_and(|k| s(arc, "RROWNER1") == k);
            match link(c.lat, c.lon, &own) {
                Some((ai, at_m)) => tc_linked.push((ai, c, at_m)),
                None => none += 1,
            }
        }
        println!(
            "Transport Canada inventory: {} rows in {}; {} with no position and {} with a \
             position rounded to more than {} m left out; {} naming no road left out; {far} not near a leg; {none} near a leg \
             with no arc within {LINK_M} m; {} linked",
            report.in_provinces,
            canadian.join(", "),
            report.no_position,
            report.coarse_position,
            tc::MAX_ROUNDING_M,
            report.no_road,
            tc_linked.len()
        );
    }
    println!(
        "arc lines cut to {TRIM_M:.0} m of a leg: {} points kept of {}",
        trim.1, trim.0
    );
    println!("{} arcs and {} crossings lie near a leg; {unlinked} crossings near a leg have no arc within {LINK_M} m and are left out", arcs.len(), crossings.len());

    // Counts and speeds per arc, then per subdivision.
    let mut per_arc: HashMap<usize, Readings> = HashMap::new();
    let mut pass_arc: HashMap<usize, Vec<Option<f64>>> = HashMap::new();
    let mut silent = 0;
    let mut silent_passenger = 0;
    // Arcs and subdivisions a pooled count came partly from a passenger
    // figure's assumed day and night split.
    let mut split_arc: std::collections::HashSet<usize> = Default::default();
    let mut contradicting: Vec<String> = Vec::new();
    for (ai, a, _) in &crossings {
        let p = fra_pass.get(&s(a, "CrossingID")).copied();
        pass_arc.entry(*ai).or_default().push(p);
        let e = per_arc.entry(*ai).or_default();
        let position = s(a, "CrossingPosition");
        let through = num(a, "TotalDaylightThruTrains").zip(num(a, "TotalNighttimeThruTrains"));
        let said = through.filter(|&(d, n)| !silent_count(&position, d, n));
        if through.is_some() && said.is_none() {
            silent += 1;
        }
        let total = fra_passenger::row_total(said, p);
        let on_passenger_line = carries_passengers(&s(&arcs[*ai].attrs, "PASSNGR"));
        match total {
            // A 0 and 0 at grade on a passenger line with no passenger
            // figure keeps its own 0; it does not speak for the line.
            Some(t) if on_passenger_line && t.day + t.night == 0.0 => silent_passenger += 1,
            Some(t) => {
                e.0.push(t.day);
                e.1.push(t.night);
                if t.split_assumed {
                    split_arc.insert(*ai);
                }
                if t.contradicts {
                    contradicting.push(format!(
                        "fra:{}: {} through trains, {} passenger trains",
                        s(a, "CrossingID"),
                        through.map_or(0.0, |(d, n)| d + n),
                        t.passenger.unwrap_or_default()
                    ));
                }
            }
            None => {}
        }
        if let Some(v) = num(a, "MaximumTimetableSpeed").filter(|v| *v > 0.0) {
            e.2.push(v);
        }
    }
    // Transport Canada gives one daily total; the even split is assumed.
    for (ai, c, _) in &tc_linked {
        let e = per_arc.entry(*ai).or_default();
        if let Some(t) = c.trains_daily {
            e.0.push(t / 2.0);
            e.1.push(t / 2.0);
        }
        if let Some(v) = c.max_mph {
            e.2.push(v);
        }
    }
    let med = |v: &[f64]| -> Option<f64> {
        if v.is_empty() {
            return None;
        }
        let mut w = v.to_vec();
        w.sort_by(f64::total_cmp);
        Some(w[w.len() / 2])
    };
    let subdiv_key = |a: &J| format!("{}|{}", s(a, "RROWNER1"), s(a, "SUBDIV"));
    let mut per_sub: HashMap<String, Readings> = HashMap::new();
    for (ai, (d, n, v)) in &per_arc {
        let e = per_sub.entry(subdiv_key(&arcs[*ai].attrs)).or_default();
        e.0.extend(d);
        e.1.extend(n);
        e.2.extend(v);
    }

    let split_sub: std::collections::HashSet<String> = split_arc
        .iter()
        .map(|ai| subdiv_key(&arcs[*ai].attrs))
        .collect();
    let mut lines_raised: Vec<String> = Vec::new();
    let mut traffic_changed: BTreeMap<String, usize> = BTreeMap::new();
    let mut pass_sub: HashMap<String, Vec<f64>> = HashMap::new();
    for (ai, v) in &pass_arc {
        pass_sub
            .entry(subdiv_key(&arcs[*ai].attrs))
            .or_default()
            .extend(v.iter().flatten());
    }
    let mut passenger_lines = (0, 0);
    let mut passenger_screen: Vec<J> = Vec::new();
    println!("{silent} grade-separated rows report 0 and 0 through trains; read as no count");
    println!(
        "{silent_passenger} rows at grade on passenger lines report 0 and 0 through trains; \
         each keeps its own 0, and none speaks for its line's count"
    );
    let mut assumed_lines = 0;
    let generated = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let mut by_region: BTreeMap<String, Vec<(String, J)>> = BTreeMap::new();
    let region_of = |st: &str| {
        if tc::is_canadian(st) {
            format!("CA-{st}")
        } else {
            format!("US-{st}")
        }
    };
    for (ai, arc) in arcs.iter().enumerate() {
        let a = &arc.attrs;
        let (net, pass) = (s(a, "NET"), s(a, "PASSNGR"));
        let Some((traffic, _, passenger)) = traffic_of(&net, &pass) else {
            continue;
        };
        let canada = tc::is_canadian(&arc.state);
        let (counts, from) = match per_arc.get(&ai).filter(|e| !e.0.is_empty()) {
            Some(e) => (
                Some((e.0.clone(), e.1.clone())),
                if canada {
                    "the median of the Transport Canada daily estimates at its crossings, \
                     split evenly between day and night (the split is assumed)"
                } else {
                    "the median of the FRA inventory counts at its crossings"
                },
            ),
            None => match per_sub
                .get(&subdiv_key(a))
                .filter(|e| !e.0.is_empty() && !s(a, "SUBDIV").is_empty())
            {
                Some(e) => (
                    Some((e.0.clone(), e.1.clone())),
                    if canada {
                        "the median of the Transport Canada daily estimates on its \
                         subdivision, split evenly between day and night (the split is \
                         assumed)"
                    } else {
                        "the median of the FRA inventory counts on its subdivision"
                    },
                ),
                None => (None, ""),
            },
        };
        let day = counts.as_ref().and_then(|c| med(&c.0));
        let night = counts.as_ref().and_then(|c| med(&c.1));
        let speed = per_arc
            .get(&ai)
            .and_then(|e| med(&e.2))
            // A line with no subdivision named shares nothing: a blank key
            // would pool every unnamed line of every state read.
            .or_else(|| {
                per_sub
                    .get(&subdiv_key(a))
                    .filter(|_| !s(a, "SUBDIV").is_empty())
                    .and_then(|e| med(&e.2))
            });
        let tracks = num(a, "TRACKS").unwrap_or(0.0).max(0.0) as u32;
        let usage = refine_usage(
            &net,
            &s(a, "STRACNET"),
            tracks,
            day.zip(night).map(|(d, n)| d + n),
        );
        let assumed = (day.is_none() && !canada).then(|| {
            assumed_lines += 1;
            assumed_counts(usage, &passenger)
        });
        let id = format!("narn:{}", s(a, "FRAARCID"));
        let name = [s(a, "SUBDIV"), s(a, "BRANCH")]
            .into_iter()
            .find(|x| !x.is_empty() && x != "#N\\A" && x != "#N/A")
            .unwrap_or_default();
        let rec = json!({
            "confidence": "derived",
            "country": if canada { "CA" } else { "US" },
            "electrification": "none",
            "gauge_mm": 1435,
            "id": id,
            "licence": "public-domain",
            "line": arc.pts.iter().map(|p| [r6(p.0), r6(p.1)]).collect::<Vec<_>>(),
            "max_speed_kmh": {"freight": speed.map(|v| (v * 1.609_344).round()), "passenger": null},
            "name": name,
            "operator": s(a, "RROWNER1"),
            "passenger": passenger,
            "region": region_of(&arc.state),
            "source": {"id": s(a, "FRAARCID"), "key": "ntad-narn", "release": LINES_RELEASE},
            "structures": [],
            "t": "segment",
            "tracks": tracks.max(1),
            "traffic": traffic,
            "trains_per_day": match (day, night, assumed) {
                (Some(d), Some(n), _) => json!({"day": d, "night": n, "switching": null,
                    "kind": if canada { "assumed" } else { "derived" }, "source": from}),
                (_, _, Some(&(class, d, n, p, src))) => {
                    let mut t = json!({"day": d, "night": n, "switching": null,
                        "kind": "assumed", "source": format!("no at-grade row counts this line; \
                        assumed for a {class} line: {src}")});
                    if let Some(p) = p {
                        t["passenger"] = json!(p);
                        t["passenger_kind"] = json!("assumed");
                    }
                    t
                }
                _ => J::Null,
            },
            "usage": usage,
            "verified": generated,
        });
        let mut rec = rec;
        if !canada {
            let own = pass_arc.get(&ai).map_or(&[][..], |v| &v[..]);
            let sub = pass_sub
                .get(&subdiv_key(a))
                .filter(|_| !s(a, "SUBDIV").is_empty())
                .map_or(&[][..], |v| &v[..]);
            let own_counts = per_arc.get(&ai).is_some_and(|e| !e.0.is_empty());
            let split = if own_counts {
                split_arc.contains(&ai)
            } else {
                split_sub.contains(&subdiv_key(a))
            };
            if split && rec["trains_per_day"].is_object() {
                rec["trains_per_day"]["split_kind"] = json!("assumed");
            }
            let line_pass = fra_passenger::line_passenger(own, sub);
            if let Some((p, kind, from)) = &line_pass {
                let (p, kind) = (*p, *kind);
                let t = &mut rec["trains_per_day"];
                if t.is_object() {
                    t["passenger"] = json!(p);
                    t["passenger_kind"] = json!(kind.name());
                    let was = t["source"].as_str().unwrap_or_default().to_string();
                    let total =
                        t["day"].as_f64().unwrap_or(0.0) + t["night"].as_f64().unwrap_or(0.0);
                    if p > total {
                        // The passenger trains are part of the total, so
                        // the total is at least the passenger figure.
                        t["day"] = json!(p / 2.0);
                        t["night"] = json!(p / 2.0);
                        t["kind"] = json!(kind.name());
                        t["split_kind"] = json!("assumed");
                        t["source"] = json!(format!(
                            "{from}, which is above the line's through count ({was}) and so is its total"
                        ));
                        lines_raised.push(format!(
                            "{} {}: {total} through, {p} passenger",
                            rec["id"].as_str().unwrap_or_default(),
                            rec["name"].as_str().unwrap_or_default()
                        ));
                    } else {
                        t["source"] = json!(format!("{was}; passenger trains: {from}"));
                    }
                }
                match kind {
                    fra_passenger::Known::Read => passenger_lines.0 += 1,
                    fra_passenger::Known::Derived => passenger_lines.1 += 1,
                }
                // Self-contradiction: FRA counts passenger trains on a
                // line NARN marks with no passenger service. Listed, kept.
                if passenger.is_empty() {
                    passenger_screen.push(json!(format!(
                        "{} {} ({}): {p} {}",
                        rec["id"].as_str().unwrap_or_default(),
                        rec["name"].as_str().unwrap_or_default(),
                        rec["operator"].as_str().unwrap_or_default(),
                        kind.name()
                    )));
                }
            }
        }
        // The traffic word follows the counts where they are read or
        // derived; a word NARN gives that disagrees is named.
        let t = &rec["trains_per_day"];
        let counted = t["kind"] == "read" || t["kind"] == "derived";
        if !canada && counted && matches!(traffic, "freight" | "shared" | "passenger_only") {
            let total = t["day"].as_f64().unwrap_or(0.0) + t["night"].as_f64().unwrap_or(0.0);
            let word = fra_passenger::traffic_of_counts(total, t["passenger"].as_f64());
            if word != traffic {
                rec["traffic"] = json!(word);
                rec["traffic_conflict"] = json!(format!("narn_{traffic}"));
                *traffic_changed
                    .entry(format!("{traffic} to {word}"))
                    .or_default() += 1;
            }
        }
        by_region
            .entry(region_of(&arc.state))
            .or_default()
            .push((id, rec));
    }
    println!(
        "{} rows state more passenger trains than through trains (which include them); \
         {} lines take their passenger figure as their total; traffic words from the counts: {:?}",
        contradicting.len(),
        lines_raised.len(),
        traffic_changed
    );
    println!(
        "passenger trains: {} lines read, {} derived; {} on lines NARN marks with no \
         passenger service (listed in the manifest, kept)",
        passenger_lines.0,
        passenger_lines.1,
        passenger_screen.len()
    );
    println!(
        "{assumed_lines} of {} US lines have no counted row on them or their subdivision; \
         their counts are assumed by class",
        arcs.len()
    );
    for (ai, a, at_m) in &crossings {
        let arc = &arcs[*ai];
        let st = s(a, "StateAbbreviation");
        let position = match s(a, "CrossingPosition").as_str() {
            "At Grade" => "at_grade",
            "RR Over" => "rail_over",
            "RR Under" => "rail_under",
            _ => continue,
        };
        let purpose = match s(a, "CrossingPurpose").as_str() {
            "Highway" => "highway",
            p if p.contains("Ped") => "pedestrian",
            _ => "highway",
        };
        let id = format!("fra:{}", s(a, "CrossingID"));
        let position_text = s(a, "CrossingPosition");
        let said = num(a, "TotalDaylightThruTrains")
            .zip(num(a, "TotalNighttimeThruTrains"))
            .filter(|&(d, n)| !silent_count(&position_text, d, n));
        // The row's own trains, its passenger trains (read from FRA's
        // inventory) inside the total.
        let tpd = match fra_passenger::row_total(said, fra_pass.get(&s(a, "CrossingID")).copied()) {
            None => J::Null,
            Some(t) => {
                let mut o = json!({"day": t.day, "night": t.night, "switching": null,
                    "kind": "read", "source": "FRA crossing inventory"});
                if let Some(p) = t.passenger {
                    o["passenger"] = json!(p);
                    o["passenger_kind"] = json!("read");
                    o["source"] = json!(if t.contradicts {
                        format!(
                            "the passenger trains in {}, above the row's own through count, \
                            which includes them; the passenger figure is the total",
                            fra_passenger::NAME
                        )
                    } else if t.split_assumed {
                        format!(
                            "the passenger trains in {}; the row states no through count",
                            fra_passenger::NAME
                        )
                    } else {
                        format!(
                            "FRA crossing inventory; passenger trains: {}",
                            fra_passenger::NAME
                        )
                    });
                }
                if t.split_assumed {
                    o["split_kind"] = json!("assumed");
                }
                o
            }
        };
        let rec = json!({
            "access": if s(a, "CrossingType") == "Public" { "public" } else { "private" },
            "at_m": (at_m * 10.0).round() / 10.0,
            "confidence": "derived",
            "horn": horn_of(&s(a, "WhistleBan")),
            "id": id,
            "ids": {"fra": s(a, "CrossingID"), "osm_node": null, "tc": null},
            "lat": r6(num(a, "LATITUDE").unwrap_or(0.0)),
            "licence": "public-domain",
            "lon": r6(num(a, "Longitude").unwrap_or(0.0)),
            "main_tracks": num(a, "NumberOfMainTracks").map(|v| v as u32),
            "max_speed_kmh": num(a, "MaximumTimetableSpeed").filter(|v| *v > 0.0).map(|v| (v * 1.609_344).round()),
            "position": position,
            "purpose": purpose,
            "region": region_of(&st),
            "road": {"class": null, "name": s(a, "STREET"), "osm_way": null, "ref": s(a, "HighwayName")},
            "segment": format!("narn:{}", s(&arc.attrs, "FRAARCID")),
            "source": {"id": s(a, "CrossingID"), "key": "fra-crossings", "release": CROSSINGS_RELEASE},
            "t": "crossing",
            "trains_per_day": tpd,
            "verified": generated,
            "warning": warning_of(&s(a, "WDCODE")),
        });
        by_region.entry(region_of(&st)).or_default().push((id, rec));
    }

    for (ai, c, at_m) in &tc_linked {
        let arc = &arcs[*ai];
        let id = format!("tc:{}", c.number);
        let rec = json!({
            "access": if c.public { "public" } else { "private" },
            "at_m": (at_m * 10.0).round() / 10.0,
            "confidence": "derived",
            "horn": "unknown",
            "id": id,
            "ids": {"fra": null, "osm_node": null, "tc": c.number},
            "lat": r6(c.lat),
            "licence": tc::LICENCE,
            "lon": r6(c.lon),
            "main_tracks": c.tracks,
            "max_speed_kmh": c.max_mph.map(|v| (v * 1.609_344).round()),
            "position": "at_grade",
            "purpose": "highway",
            "region": region_of(&c.province),
            "road": {"class": null, "name": c.road, "osm_way": null, "ref": tc_ref(&c.road)},
            "segment": format!("narn:{}", s(&arc.attrs, "FRAARCID")),
            "source": {"id": c.number, "key": "tc-crossings", "release": tc::RELEASE},
            "t": "crossing",
            "trains_per_day": c.trains_daily.map(|t| json!({"day": t / 2.0, "night": t / 2.0,
                "switching": null, "kind": "assumed",
                "source": "Transport Canada daily estimate, read; split evenly between day and night, assumed"})),
            "verified": generated,
            "warning": c.warning,
        });
        by_region
            .entry(region_of(&c.province))
            .or_default()
            .push((id, rec));
    }

    std::fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    let mut regions = Vec::new();
    for (region, mut recs) in by_region {
        recs.sort_by(|a, b| a.0.cmp(&b.0));
        let segs = recs.iter().filter(|r| r.1["t"] == "segment").count();
        let xs = recs.len() - segs;
        let text: String = recs
            .iter()
            .map(|(_, r)| serde_json::to_string(r).unwrap_or_default() + "\n")
            .collect();
        // Stored gzip-compressed: the records repeat their keys and
        // sources, and compress about tenfold. Level 9, no file name or
        // time in the header, so a rebuild is byte-identical.
        let file = format!("{region}.jsonl.gz");
        let path: PathBuf = out_dir.join(&file);
        let mut gz = flate2::GzBuilder::new()
            .mtime(0)
            .write(Vec::new(), flate2::Compression::best());
        std::io::Write::write_all(&mut gz, text.as_bytes()).map_err(|e| e.to_string())?;
        let bytes = gz.finish().map_err(|e| e.to_string())?;
        std::fs::write(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        let stale = out_dir.join(format!("{region}.jsonl"));
        if stale.exists() {
            std::fs::remove_file(&stale).map_err(|e| format!("{}: {e}", stale.display()))?;
        }
        let sha = hex::encode(Sha256::digest(&bytes));
        println!(
            "{file}: {segs} segments, {xs} crossings, {} bytes ({} uncompressed)",
            bytes.len(),
            text.len()
        );
        regions.push(json!({
            "crossings": xs,
            "file": file,
            "id": region,
            "note": if region.starts_with("CA-") {
                format!(
                    "Built by cargo tools rail-export-sample from NTAD's North American rail \
                     lines and Transport Canada's Grade Crossings Inventory, clipped to \
                     {clip_m:.0} m of a trucking leg. No grade separations, no OpenStreetMap \
                     ways and no structures; segment links, usage and line counts are \
                     derived, and the day and night split of each daily count is assumed."
                )
            } else {
                format!(
                    "Built by cargo tools rail-export-sample from the two NTAD layers, clipped \
                     to {clip_m:.0} m of a trucking leg. Not the Locomotive export: no \
                     OpenStreetMap ways, no structures, no electrification, and segment links, \
                     usage and line counts are derived."
                )
            },
            "segments": segs,
            "sha256": sha,
            "status": "partial",
            "verified": generated,
        }));
    }
    let manifest = json!({
        "attribution": if tc_linked.is_empty() {
            "Rail lines and grade crossings: U.S. DOT, Bureau of Transportation Statistics, National Transportation Atlas Database (public domain)."
        } else {
            "Rail lines and grade crossings: U.S. DOT, Bureau of Transportation Statistics, National Transportation Atlas Database (public domain). Contains information licensed under the Open Government Licence - Canada (Transport Canada, Grade Crossings Inventory)."
        },
        "generated": generated,
        "note": "The federal rail lines and crossings near the trucking legs. Where Locomotive's export in locomotive/ holds a square whole, its map goes on top; elsewhere these stand alone.",
        "regions": regions,
        "kept_readings": [
            {"file": "osm-railway.json", "what": "OpenStreetMap's railway tag where each record's track was looked at, and the level crossings near each Transport Canada crossing", "licence": "ODbL-1.0", "refresh": "cargo tools rail-layer --export data/rail_export/locomotive --federal data/rail_export --fetch-osm-railway", "read": "the file's own `read` date"},
            {"file": "osm-way-tags.json.gz", "what": "OpenStreetMap ref and name tags of the ways the legs near the export use", "licence": "ODbL-1.0", "refresh": "cargo tools rail-layer --export data/rail_export/locomotive --federal data/rail_export --fetch-way-tags", "read": "the file's own `read` date"}
        ],
        "passenger_counts": {
            "source": fra_passenger::NAME,
            "dataset": fra_passenger::DATASET,
            "metadata": fra_passenger::METADATA,
            "licence": fra_passenger::LICENCE,
            "publisher": "Federal Railroad Administration",
            "rows_updated": fra_release,
            "fields": fra_passenger::FIELDS,
            "rows_asked": us_ids.len(),
            "rows_stating_one": fra_pass.len(),
            "lines_read": passenger_lines.0,
            "lines_derived": passenger_lines.1,
            "rule": "Passenger trains per day are READ at each kept US row from FRA's current inventory, joined by crossing number (the newest revision). A line's count is read where every row on it states one, derived (the median) where only some do or from its subdivision, and absent otherwise; a median of 0 is no passenger service. Through and passenger trains are kept apart. Nothing is assumed.",
            "through_includes_passenger": fra_passenger::THRU_INCLUDES_PASSENGER,
            "rows_above_through": {"rule": "a row whose passenger figure is above its through count contradicts itself; the passenger figure is its total, split evenly between day and night (assumed)", "rows": contradicting},
            "lines_raised": {"rule": "a line whose passenger figure is above its through count takes the passenger figure as its total, split evenly (assumed)", "lines": lines_raised},
            "traffic_from_counts": {"rule": "where a US line's counts are read or derived, its traffic word follows them: no passenger trains is freight, some is shared, all is passenger only; a NARN word that disagrees is named in traffic_conflict", "changed": traffic_changed},
            "screen": {"conflict": "FRA counts passenger trains on these lines; NARN marks them with no passenger service. Listed, kept.", "lines": passenger_screen},
        },
        "assumed_counts": {
            "lines": assumed_lines,
            "of": arcs.len(),
            "silent_rows": silent,
            "silent_passenger_rows": silent_passenger,
            "rule": "A grade-separated row reporting 0 and 0 through trains is no count. A row at grade reporting 0 and 0 on a line NARN marks for intercity or commuter service keeps its own 0 but does not speak for its line (FRA counts passenger trains apart from through trains). A US line with no counted row on it or its subdivision takes ASSUMED counts by its class, each with its source.",
            "table": ASSUMED_COUNTS.iter().map(|r| json!({"class": r.0, "day": r.1, "night": r.2, "passenger": r.3, "source": r.4})).collect::<Vec<_>>(),
        },
        "trim": {
            "rule": format!("segments whose line comes within {clip_m:.0} m of a trucking leg, cut to \
                the stretch within {TRIM_M:.0} m of one; crossings within {clip_m:.0} m of a leg and \
                linked to such a segment; everything else is dropped"),
            "rows_read": {"segments": arcs_raw.len(), "crossings": xings_raw.len() + tc_rows},
            "rows_kept": {"segments": arcs.len(), "crossings": crossings.len() + tc_linked.len()},
            "arc_points": {"before_cut": trim.0, "after_cut": trim.1},
            "command": format!(
                "cargo tools rail-export-sample --states {}{} --clip-m {clip_m:.0}",
                states.join(","),
                if tc_path.is_some() { " --tc-inventory <the inventory CSV, from its url>" } else { "" }
            ),
            "checked_by": "cargo tools rail-layer --check (with no --export it reads the committed layout, locomotive/ with this folder as --federal; the legs it would write are byte-identical to the stored ones)"
        },
        "schema": super::export::SCHEMA,
        "sources": [
            {"key": "ntad-narn", "licence": "public-domain", "name": "NTAD North American Rail Network Lines", "release": LINES_RELEASE,
             "url": format!("{NTAD}/{LINES}/FeatureServer/0")},
            {"key": "fra-crossings", "licence": "public-domain", "name": "NTAD Railroad Grade Crossings (FRA crossing inventory)", "release": CROSSINGS_RELEASE,
             "url": format!("{NTAD}/{CROSSINGS}/FeatureServer/0")},
            {"key": "tc-crossings", "licence": tc::LICENCE, "name": "Transport Canada Grade Crossings Inventory", "release": tc::RELEASE,
             "url": tc::URL}
        ],
        "synthetic": false,
    });
    let text = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())? + "\n";
    util::write_text(&out_dir.join("manifest.json"), &text)?;
    println!(
        "manifest written to {}",
        out_dir.join("manifest.json").display()
    );
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narn_codes_read_into_the_schema() {
        assert_eq!(traffic_of("M", "").unwrap().0, "freight");
        assert_eq!(traffic_of("M", "A").unwrap().0, "shared");
        assert_eq!(traffic_of("X", "").unwrap().0, "out_of_use");
        assert_eq!(traffic_of("Y", "").unwrap().1, "yard");
        assert!(traffic_of("F", "").is_none());
        assert_eq!(refine_usage("M", "S", 1, None), "main");
        assert_eq!(refine_usage("M", "", 1, Some(4.0)), "branch");
        assert_eq!(refine_usage("M", "", 2, None), "main");
    }

    #[test]
    fn inventory_words_read_into_the_schema() {
        assert_eq!(
            warning_of("All other Gates"),
            vec!["gates", "lights", "bell"]
        );
        assert_eq!(warning_of("Crossbucks"), vec!["crossbucks"]);
        assert!(warning_of("").is_empty());
        assert_eq!(horn_of("24 hr"), "quiet_zone");
        assert_eq!(horn_of(""), "unknown");
    }
}
