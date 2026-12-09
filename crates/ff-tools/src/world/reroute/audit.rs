//! `audit-routes`: where a leg's stored road leaves the road the leg is named
//! for. A dry run that prints the runs and writes them as JSON.
//!
//! ```text
//! cargo tools audit-routes --pbf roads.osm.pbf [--only a:b;c:d] [--out runs.json]
//! cargo tools audit-routes --pbf roads.osm.pbf --check [--baseline FILE]
//! cargo tools audit-routes --pbf roads.osm.pbf --write-baseline
//! ```
//!
//! A port of the 2026-11-05 audit (`audit_routes.py` and `audit_parallel.py`,
//! kept with its report under the project's route-audit folder), with its
//! rule unchanged so old and new lists compare: the leg's archived road is
//! sampled every 200 m, and a sample is on the leg's road when a way within
//! 60 m carries one of the numbers in the leg's highway name. A run is a
//! stretch of samples off it; runs of 2 miles or more are kept. A leg named
//! for two roads ("Hwy 401 / A-20") is on its road when either number
//! matches. Two additions for the 2.0 map, both reported apart: a leg whose
//! name holds no number ("Alaska Highway", "Florida's Turnpike") is on its
//! road where a way's name or `ref` holds that name, and a bare way `ref`
//! ("401", Canada's usual tagging) counts as a state or provincial route.
//!
//! Each run says which road the samples were nearest to and whether the
//! leg's own road runs alongside, within about 3 km, for most of it. That
//! tells a detour (named road alongside, route chose another) from a leg
//! whose name covers only part of its road, or a coarse route line.
//!
//! `--check` compares the Interstate-named detours of 5 miles or more with a
//! baseline file (one `leg from_mi to_mi miles` line each) and fails when
//! their miles grow or a new one appears; see [`check`].
//!
//! A second pass finds where a leg rides an optional tolled or carpool
//! roadway beside its road's free general lanes (I 30 TEXpress, the Katy
//! Freeway's toll lanes): a way the line is on, within 20 m, that is one by
//! its tags (see [`managed_road`]), carrying the leg's number or none, with
//! a free way of the leg's road of the same class (freeway or not) within
//! 60 m. These ways carry the leg's
//! number, so the first rule never sees them. The game's routes ride the
//! general lanes (director ruling, 2026-12-09): the check fails on a leg
//! with such a stretch that the baseline does not list as `managed leg
//! from_mi to_mi miles`, or on more miles than it lists.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use rayon::prelude::*;

use crate::cli::{Args, Spec};
use crate::pyjson::Value;
use crate::util::Result;
use crate::world::layers::features::{self, tag, Select};
use crate::world::layers::lanes::digit_groups;
use crate::world::layers::{highway, leg_id, leg_miles, pbf_paths, round, Only, Run};
use crate::world::osm::geo::{self, Cell, LegLine, M_PER_MI};

const USAGE: &str = "usage: audit-routes --pbf FILE [--pbf FILE ...] [--only from:to;from:to] \
                     [--out FILE] [--check | --write-baseline] [--baseline FILE]";

/// The audit's rule, as the 2026-11-05 run had it.
pub const SAMPLE_M: f64 = 200.0;
pub const NEAR_M: f64 = 60.0;
pub const MIN_RUN_MI: f64 = 2.0;
/// The runs given a verdict, and the runs the check holds.
pub const REPORT_MI: f64 = 5.0;
/// The coarse grid of the "named road alongside" pass: 0.01 degree cells and
/// three of them each way, about 3.3 km of latitude.
const ALONG_CELL_DEG: f64 = 0.01;
const ALONG_REACH: i64 = 3;
/// A run counts as a detour when the named road is alongside this share of it.
pub const ALONGSIDE_SHARE: f64 = 0.8;
/// A run that starts or ends this close to a leg end is a city approach.
const END_MI: f64 = 1.0;
/// The managed-roadway pass: the way the line rides is the nearest one
/// within this distance (express lanes run 10 to 30 m from the general
/// lanes), and a stretch needs this many samples in a row.
const MANAGED_NEAR_M: f64 = 20.0;
const MANAGED_MIN_SAMPLES: usize = 2;

pub const BASELINE: &str = "crates/ff-tools/data/audit_routes_baseline.txt";

const CLASSES: &[&str] = &[
    "motorway",
    "trunk",
    "primary",
    "secondary",
    "tertiary",
    "motorway_link",
    "trunk_link",
    "primary_link",
    "secondary_link",
    "tertiary_link",
];

/// One road number with its class: Interstate, US route, or any other
/// (state, provincial, county).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Token {
    Num(char, String),
    Name(String),
}

/// The `(class, number)` tokens of a `ref` or a leg's highway name. Parts are
/// split on `;` and `/`; each gives its first number.
pub fn ref_tokens(text: &str) -> Vec<Token> {
    let mut out = Vec::new();
    for part in text.split([';', '/']) {
        let p = part.trim().to_uppercase().replace('-', " ");
        let Some(num) = digit_groups(&p).first().map(|d| d.to_string()) else {
            continue;
        };
        let class = if p.starts_with("I ") || p.starts_with("I0") || p.starts_with("I1") {
            'I'
        } else if p.starts_with("US") {
            'U'
        } else {
            'S'
        };
        let t = Token::Num(class, num);
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

/// The names of a leg whose highway holds no number, lower-cased.
pub fn name_parts(highway: &str) -> Vec<String> {
    if highway.chars().any(|c| c.is_ascii_digit()) {
        return Vec::new();
    }
    highway
        .split('/')
        .map(|p| p.trim().to_lowercase())
        .filter(|p| !p.is_empty())
        .collect()
}

/// Motorway and trunk ways are one class for the managed pass: a toll
/// road's free frontage roads (Austin's 290 Toll, the Tomball Tollway) are
/// not general lanes beside it.
fn freeway(highway: &str) -> bool {
    matches!(highway.trim_end_matches("_link"), "motorway" | "trunk")
}

/// What a way's tags say about it being a managed roadway.
#[derive(Debug, Clone, Copy, Default)]
pub struct WayTags<'a> {
    pub route_ref: &'a str,
    pub name: &'a str,
    pub toll: &'a str,
    pub hov: &'a str,
    /// `access`, `motor_vehicle` and `hgv`: "no" on a roadway open only by
    /// permit, pass or time of day.
    pub closed: bool,
}

/// Whether a way is an optional tolled or carpool roadway beside free
/// general lanes of the same road (director ruling, 2026-12-09).
///
/// It must look like one: a `ref` with a word after the route number
/// ("I 30 TEXpress", "I 10 Toll", "I 25 EXPR"), a name with "Express",
/// "TEXpress", "HOV", "HOT", "Toll Lanes" or "Managed Lanes", or
/// `hov=designated`. And it must be one: tolled (`toll=yes`), a carpool way
/// (`hov` designated or a lane), closed to plain traffic (`access`,
/// `motor_vehicle` or `hgv` no), or named for its toll or carpool rule
/// ("Toll", "HOV", "HOT"). A suffix alone is not enough: Iowa's I-80
/// express lanes at Council Bluffs and New Jersey's I-78 and I-80 express
/// roadways are free and open to trucks. "Expressway", "Tollway" and a
/// "Roadway" (the New Jersey Turnpike's inner and outer roadways) never
/// count.
pub fn managed_road(t: WayTags) -> bool {
    const SUFFIX: &[&str] = &[
        "express",
        "texpress",
        "texp",
        "expr",
        "toll",
        "hov",
        "hot",
        "managed",
        "expresslanes",
    ];
    let words = |text: &str| -> Vec<String> {
        text.split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect()
    };
    let suffixes: Vec<String> = t
        .route_ref
        .split(';')
        .flat_map(|part| {
            let w = words(part);
            match w.iter().position(|x| x.chars().any(|c| c.is_ascii_digit())) {
                Some(num) => w[num + 1..].to_vec(),
                None => Vec::new(),
            }
        })
        .filter(|x| SUFFIX.contains(&x.as_str()))
        .collect();
    let n = words(t.name);
    let named = |list: &[&str]| n.iter().any(|x| list.contains(&x.as_str()));
    let lanes = n
        .windows(2)
        .any(|p| p[1] == "lanes" && matches!(p[0].as_str(), "toll" | "managed" | "express"));
    let hov = matches!(t.hov, "designated" | "lane");
    let looks = !suffixes.is_empty()
        || named(&["express", "texpress", "expresslanes", "hov", "hot"])
        || lanes
        || hov;
    let rule_in_name = named(&["toll", "hov", "hot"])
        || suffixes
            .iter()
            .any(|x| matches!(x.as_str(), "toll" | "hov" | "hot"));
    let is = t.toll == "yes" || hov || t.closed || rule_in_name;
    !named(&["roadway"]) && looks && is
}

struct Road {
    id: i64,
    /// An express or managed roadway (see [`managed_road`]).
    managed: bool,
    route_ref: String,
    name: String,
    highway: String,
    digits: Vec<String>,
    /// `ref`, `name`, `official_name` and `alt_name`, lower-cased and joined.
    names: String,
    coords: Vec<(f64, f64)>,
}

impl Road {
    fn label(&self) -> String {
        if !self.route_ref.is_empty() {
            self.route_ref.clone()
        } else if !self.name.is_empty() {
            self.name.clone()
        } else {
            self.highway.clone()
        }
    }

    fn carries(&self, shield: &[&str], names: &[String]) -> bool {
        if !shield.is_empty() {
            return self.digits.iter().any(|d| shield.contains(&d.as_str()));
        }
        names.iter().any(|n| self.names.contains(n.as_str()))
    }
}

struct Index {
    roads: Vec<Road>,
    grid: HashMap<Cell, Vec<(u32, u32)>>,
    /// Coarse cells each wanted token's ways pass through.
    along: HashMap<Token, HashMap<Cell, i64>>,
}

fn along_cell(lat: f64, lon: f64) -> Cell {
    (
        (lat / ALONG_CELL_DEG).floor() as i64,
        (lon / ALONG_CELL_DEG).floor() as i64,
    )
}

impl Index {
    fn build(roads: Vec<Road>, wanted: &HashSet<Cell>, tokens: &HashSet<Token>) -> Self {
        let mut index = Index {
            roads: Vec::new(),
            grid: HashMap::new(),
            along: HashMap::new(),
        };
        for road in roads {
            let mut toks: Vec<Token> = ref_tokens(&road.route_ref)
                .into_iter()
                .filter(|t| tokens.contains(t))
                .collect();
            for t in tokens {
                if let Token::Name(n) = t {
                    if road.names.contains(n.as_str()) {
                        toks.push(t.clone());
                    }
                }
            }
            for t in &toks {
                let cells = index.along.entry(t.clone()).or_default();
                for &(lat, lon) in &road.coords {
                    cells.entry(along_cell(lat, lon)).or_insert(road.id);
                }
            }
            let ri = index.roads.len() as u32;
            let mut kept = false;
            for (si, pair) in road.coords.windows(2).enumerate() {
                let mut seen: Vec<Cell> = Vec::new();
                for c in geo::segment_cells(pair[0], pair[1]) {
                    if !seen.contains(&c) && wanted.contains(&c) {
                        seen.push(c);
                        index.grid.entry(c).or_default().push((ri, si as u32));
                        kept = true;
                    }
                }
            }
            if kept {
                index.roads.push(road);
            }
        }
        index
    }

    /// Whether a way carrying the leg's road is within 60 m, and if not, the
    /// nearest other way within 60 m.
    fn sample(&self, lat: f64, lon: f64, shield: &[&str], names: &[String]) -> (bool, Option<u32>) {
        let coslat = lat.to_radians().cos();
        let mut best: Option<(f64, u32)> = None;
        for c in geo::around(geo::cell(lat, lon)) {
            for &(ri, si) in self.grid.get(&c).into_iter().flatten() {
                let road = &self.roads[ri as usize];
                let si = si as usize;
                let d = geo::seg_dist_m(lat, lon, road.coords[si], road.coords[si + 1], coslat);
                if d > NEAR_M {
                    continue;
                }
                if road.carries(shield, names) {
                    return (true, None);
                }
                if best.is_none_or(|(bd, bi)| d < bd || (d == bd && ri < bi)) {
                    best = Some((d, ri));
                }
            }
        }
        (false, best.map(|b| b.1))
    }

    /// The nearest way within 20 m, if it is an express or managed roadway
    /// of the leg's own road (its number, or no number at all) with a way of
    /// the leg's road that is not one within 60 m: the general lanes the
    /// leg should be on.
    fn managed_at(&self, lat: f64, lon: f64, shield: &[&str], names: &[String]) -> Option<u32> {
        let coslat = lat.to_radians().cos();
        let mut best: Option<(f64, u32)> = None;
        for c in geo::around(geo::cell(lat, lon)) {
            for &(ri, si) in self.grid.get(&c).into_iter().flatten() {
                let road = &self.roads[ri as usize];
                let si = si as usize;
                let d = geo::seg_dist_m(lat, lon, road.coords[si], road.coords[si + 1], coslat);
                if d <= MANAGED_NEAR_M && best.is_none_or(|(bd, bi)| d < bd || (d == bd && ri < bi))
                {
                    best = Some((d, ri));
                }
            }
        }
        let ri = best?.1;
        let road = &self.roads[ri as usize];
        if !road.managed || !(road.route_ref.is_empty() || road.carries(shield, names)) {
            return None;
        }
        let general = geo::around(geo::cell(lat, lon)).into_iter().any(|c| {
            self.grid.get(&c).into_iter().flatten().any(|&(rj, sj)| {
                let other = &self.roads[rj as usize];
                let sj = sj as usize;
                !other.managed
                    && freeway(&other.highway) == freeway(&road.highway)
                    && !other.highway.ends_with("_link")
                    && other.carries(shield, names)
                    && geo::seg_dist_m(lat, lon, other.coords[sj], other.coords[sj + 1], coslat)
                        <= NEAR_M
            })
        });
        general.then_some(ri)
    }

    /// A way of the leg's own road within about 3 km, if there is one.
    fn alongside(&self, tokens: &[Token], lat: f64, lon: f64) -> Option<i64> {
        let (cy, cx) = along_cell(lat, lon);
        tokens.iter().find_map(|t| {
            let cells = self.along.get(t)?;
            (-ALONG_REACH..=ALONG_REACH).find_map(|dy| {
                (-ALONG_REACH..=ALONG_REACH).find_map(|dx| cells.get(&(cy + dy, cx + dx)).copied())
            })
        })
    }
}

/// The road resampled every 200 m: `(leg mile, lat, lon)`.
pub fn resample(line: &LegLine, leg_miles: f64) -> Vec<(f64, f64, f64)> {
    let raw_mi = line.length_m() / M_PER_MI;
    let scale = if leg_miles > 0.0 && raw_mi > 0.0 {
        leg_miles / raw_mi
    } else {
        1.0
    };
    let mut out = Vec::new();
    for i in 1..line.points.len() {
        let (a, b) = (line.points[i - 1], line.points[i]);
        let (m0, dm) = (line.cum_m[i - 1], line.cum_m[i] - line.cum_m[i - 1]);
        let n = ((dm / SAMPLE_M) as usize).max(1);
        for k in 0..n {
            let t = k as f64 / n as f64;
            out.push((
                (m0 + dm * t) / M_PER_MI * scale,
                a.0 + (b.0 - a.0) * t,
                a.1 + (b.1 - a.1) * t,
            ));
        }
    }
    if let (Some(&last), Some(&m)) = (line.points.last(), line.cum_m.last()) {
        out.push((m / M_PER_MI * scale, last.0, last.1));
    }
    out
}

/// One stretch of the leg off its named road.
#[derive(Debug, Clone)]
pub struct RunOff {
    pub leg: String,
    pub highway: String,
    pub from_mi: f64,
    pub to_mi: f64,
    pub miles: f64,
    /// The roads the run's samples were nearest to, most samples first.
    pub nearest: Vec<(String, usize)>,
    /// Share of the run's samples with the leg's own road within ~3 km.
    pub alongside: f64,
    /// OpenStreetMap ways the run rides, most samples first, and ways of the
    /// leg's own road beside it: the evidence a re-route cites.
    pub rides_ways: Vec<i64>,
    pub named_ways: Vec<i64>,
    pub at_leg_end: bool,
    /// Matched by name, the leg's highway holding no number.
    pub by_name: bool,
    /// A stretch on an express or managed roadway that carries the leg's
    /// number, not a stretch off the road.
    pub managed: bool,
}

impl RunOff {
    pub fn interstate(&self) -> bool {
        let h = self.highway.trim_start();
        h.starts_with("I-") || h.starts_with("I ")
    }

    /// Off a named road that runs alongside, away from the leg's ends.
    pub fn detour(&self) -> bool {
        !self.managed && self.alongside >= ALONGSIDE_SHARE && !self.at_leg_end
    }

    fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "leg": self.leg,
            "highway": self.highway,
            "from_mi": round(self.from_mi, 1),
            "to_mi": round(self.to_mi, 1),
            "miles": round(self.miles, 1),
            "route_on": self.nearest.iter().map(|(r, n)| serde_json::json!([r, n])).collect::<Vec<_>>(),
            "named_road_alongside": round(self.alongside, 2),
            "rides_ways": self.rides_ways,
            "named_ways": self.named_ways,
            "at_leg_end": self.at_leg_end,
            "by_name": self.by_name,
            "managed": self.managed,
        })
    }
}

fn audit_leg(index: &Index, id: &str, hw: &str, miles: f64, line: &LegLine) -> Vec<RunOff> {
    let shield = digit_groups(hw);
    let names = name_parts(hw);
    if shield.is_empty() && names.is_empty() {
        return Vec::new();
    }
    let tokens: Vec<Token> = if shield.is_empty() {
        names.iter().cloned().map(Token::Name).collect()
    } else {
        ref_tokens(hw)
    };
    let samples: Vec<(f64, f64, f64, bool, Option<u32>)> = resample(line, miles)
        .into_iter()
        .map(|(m, lat, lon)| {
            let (on, near) = index.sample(lat, lon, &shield, &names);
            (m, lat, lon, on, near)
        })
        .collect();
    let mut runs = Vec::new();
    let mut start: Option<usize> = None;
    for i in 0..samples.len() {
        let on = samples[i].3;
        if !on && start.is_none() {
            start = Some(i);
        }
        let last = i + 1 == samples.len();
        let Some(s) = start else { continue };
        if !(on || last) {
            continue;
        }
        start = None;
        let (from_mi, to_mi) = (samples[s].0, samples[i].0);
        if to_mi - from_mi < MIN_RUN_MI {
            continue;
        }
        let inside = &samples[s..=i];
        let mut roads: BTreeMap<String, usize> = BTreeMap::new();
        let mut ways: BTreeMap<i64, usize> = BTreeMap::new();
        for smp in inside {
            if let Some(ri) = smp.4 {
                let road = &index.roads[ri as usize];
                *roads.entry(road.label()).or_default() += 1;
                *ways.entry(road.id).or_default() += 1;
            }
        }
        let mut rides: Vec<(i64, usize)> = ways.into_iter().collect();
        rides.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let rides_ways: Vec<i64> = rides.iter().take(5).map(|w| w.0).collect();
        let mut nearest: Vec<(String, usize)> = roads.into_iter().collect();
        nearest.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        nearest.truncate(3);
        let mut named_ways: Vec<i64> = Vec::new();
        let mut near = 0;
        for smp in inside {
            if let Some(id) = index.alongside(&tokens, smp.1, smp.2) {
                near += 1;
                if named_ways.len() < 5 && !named_ways.contains(&id) {
                    named_ways.push(id);
                }
            }
        }
        runs.push(RunOff {
            leg: id.to_string(),
            highway: hw.to_string(),
            from_mi,
            to_mi,
            miles: to_mi - from_mi,
            nearest,
            alongside: near as f64 / inside.len() as f64,
            rides_ways,
            named_ways,
            at_leg_end: from_mi < END_MI || to_mi > miles - END_MI,
            by_name: shield.is_empty(),
            managed: false,
        });
    }
    runs.extend(managed_runs(index, id, hw, miles, &samples));
    runs
}

/// Stretches whose samples ride an express or managed roadway.
fn managed_runs(
    index: &Index,
    id: &str,
    hw: &str,
    miles: f64,
    samples: &[(f64, f64, f64, bool, Option<u32>)],
) -> Vec<RunOff> {
    let shield = digit_groups(hw);
    let names = name_parts(hw);
    let on: Vec<Option<u32>> = samples
        .iter()
        .map(|s| index.managed_at(s.1, s.2, &shield, &names))
        .collect();
    let mut runs = Vec::new();
    let mut i = 0;
    while i < on.len() {
        if on[i].is_none() {
            i += 1;
            continue;
        }
        let s = i;
        while i < on.len() && on[i].is_some() {
            i += 1;
        }
        if i - s < MANAGED_MIN_SAMPLES {
            continue;
        }
        let mut ways: BTreeMap<u32, usize> = BTreeMap::new();
        for ri in on[s..i].iter().flatten() {
            *ways.entry(*ri).or_default() += 1;
        }
        let mut rides: Vec<(u32, usize)> = ways.into_iter().collect();
        rides.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let (from_mi, to_mi) = (samples[s].0, samples[i - 1].0);
        runs.push(RunOff {
            leg: id.to_string(),
            highway: hw.to_string(),
            from_mi,
            to_mi,
            miles: to_mi - from_mi,
            nearest: rides
                .iter()
                .take(3)
                .map(|&(ri, n)| (index.roads[ri as usize].label(), n))
                .collect(),
            alongside: 1.0,
            rides_ways: rides
                .iter()
                .take(5)
                .map(|&(ri, _)| index.roads[ri as usize].id)
                .collect(),
            named_ways: Vec::new(),
            at_leg_end: from_mi < END_MI || to_mi > miles - END_MI,
            by_name: false,
            managed: true,
        });
    }
    runs
}

fn read_roads(pbfs: &[PathBuf]) -> Result<Vec<Road>> {
    let keep = |t: &[(&str, &str)]| {
        let has = |k: &str| t.iter().find(|(tk, _)| *tk == k).map(|(_, v)| *v);
        let Some(hw) = has("highway") else {
            return false;
        };
        CLASSES.contains(&hw)
            && (has("ref").is_some()
                || matches!(hw, "motorway" | "trunk")
                || has("name").is_some()
                || has("official_name").is_some())
    };
    let found = features::read(
        pbfs,
        &Select {
            node: None,
            way: Some(&keep),
            relation: None,
        },
    )?;
    Ok(found
        .ways
        .into_iter()
        .filter(|w| w.coords.len() >= 2)
        .map(|w| {
            let get = |k| tag(&w.tags, k).unwrap_or("").trim().to_string();
            let route_ref = get("ref");
            let names = ["ref", "name", "official_name", "alt_name"]
                .iter()
                .map(|k| get(k).to_lowercase())
                .collect::<Vec<_>>()
                .join(" | ");
            Road {
                id: w.id,
                managed: managed_road(WayTags {
                    route_ref: &route_ref,
                    name: &get("name"),
                    toll: &get("toll"),
                    hov: &get("hov"),
                    closed: ["access", "motor_vehicle", "hgv"]
                        .iter()
                        .any(|k| get(k) == "no"),
                }),
                digits: digit_groups(&route_ref)
                    .into_iter()
                    .map(str::to_string)
                    .collect(),
                name: get("name"),
                highway: get("highway"),
                route_ref,
                names,
                coords: w.coords,
            }
        })
        .collect())
}

/// Every run of 2 miles or more on the selected legs, leg order then mile.
pub fn audit(run: &Run, pbfs: &[PathBuf], only: &Only) -> Result<Vec<RunOff>> {
    let legs: Vec<(String, String, f64)> = run
        .world
        .get("legs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|l| (leg_id(l), highway(l), leg_miles(l)))
        .filter(|(id, _, _)| only.wants(id) && run.archive.contains_key(id))
        .collect();
    let mut tokens: HashSet<Token> = HashSet::new();
    for (_, hw, _) in &legs {
        if hw.chars().any(|c| c.is_ascii_digit()) {
            tokens.extend(ref_tokens(hw));
        } else {
            tokens.extend(name_parts(hw).into_iter().map(Token::Name));
        }
    }
    let cells = geo::corridor_cells(legs.iter().filter_map(|(id, _, _)| run.archive.get(id)));
    let roads = read_roads(pbfs)?;
    let index = Index::build(roads, &cells, &tokens);
    eprintln!(
        "{} roads along {} legs; {} road numbers and names traced",
        index.roads.len(),
        legs.len(),
        index.along.len()
    );
    let mut runs: Vec<RunOff> = legs
        .par_iter()
        .flat_map_iter(|(id, hw, miles)| audit_leg(&index, id, hw, *miles, &run.archive[id]))
        .collect();
    runs.sort_by(|a, b| a.leg.cmp(&b.leg).then(a.from_mi.total_cmp(&b.from_mi)));
    Ok(runs)
}

/// The check's subject: Interstate-named detours of 5 miles or more, and
/// every stretch on an express or managed roadway.
pub fn held(runs: &[RunOff]) -> Vec<&RunOff> {
    runs.iter()
        .filter(|r| r.managed || (r.interstate() && r.detour() && r.miles >= REPORT_MI))
        .collect()
}

pub fn baseline_line(r: &RunOff) -> String {
    format!(
        "{}{} {:.1} {:.1} {:.1}",
        if r.managed { "managed " } else { "" },
        r.leg,
        round(r.from_mi, 1),
        round(r.to_mi, 1),
        round(r.miles, 1)
    )
}

/// Compare with the baseline: fail on a leg not in it, or on more miles
/// than it holds. Returns the lines to print and whether the check passed.
pub fn check(runs: &[RunOff], baseline: &str) -> (Vec<String>, bool) {
    let mut base: BTreeMap<String, f64> = BTreeMap::new();
    for line in baseline.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let (Some(mut leg), Some(mi)) = (parts.next(), parts.clone().last()) else {
            continue;
        };
        let mut key = leg.to_string();
        if leg == "managed" {
            let Some(l) = parts.next() else { continue };
            leg = l;
            key = format!("managed {leg}");
        }
        *base.entry(key).or_default() += mi.parse::<f64>().unwrap_or(0.0);
    }
    let mut now: BTreeMap<String, f64> = BTreeMap::new();
    for r in held(runs) {
        let key = if r.managed {
            format!("managed {}", r.leg)
        } else {
            r.leg.clone()
        };
        *now.entry(key).or_default() += round(r.miles, 1);
    }
    let mut out = Vec::new();
    let mut ok = true;
    for (leg, mi) in &now {
        match base.get(leg) {
            None => {
                ok = false;
                out.push(match leg.strip_prefix("managed ") {
                    Some(l) => format!("NEW  {l}: {mi:.1} miles on an express or managed roadway"),
                    None => format!("NEW  {leg}: {mi:.1} miles off its named road"),
                });
            }
            Some(b) if *mi > b + 0.5 => {
                ok = false;
                out.push(format!("MORE {leg}: {mi:.1} miles, baseline {b:.1}"));
            }
            _ => {}
        }
    }
    for (leg, b) in &base {
        if !now.contains_key(leg) {
            out.push(format!(
                "GONE {leg}: was {b:.1} miles; take it out of the baseline"
            ));
        }
    }
    let sum = |m: &BTreeMap<String, f64>, managed: bool| -> (usize, f64) {
        let v: Vec<f64> = m
            .iter()
            .filter(|(k, _)| k.starts_with("managed ") == managed)
            .map(|(_, v)| *v)
            .collect();
        (v.len(), v.iter().sum())
    };
    let ((nl, n), (bl, b)) = (sum(&now, false), sum(&base, false));
    out.push(format!(
        "{nl} Interstate-named legs, {n:.1} miles off their road in detours of {REPORT_MI} miles \
         or more (baseline {b:.1} on {bl} legs)."
    ));
    let ((nl, n), (bl, b)) = (sum(&now, true), sum(&base, true));
    out.push(format!(
        "{nl} legs, {n:.1} miles on express or managed roadways (baseline {b:.1} on {bl} legs)."
    ));
    (out, ok)
}

pub fn main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &["pbf", "only", "out", "baseline"],
            flags: &["check", "write-baseline"],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let pbfs = pbf_paths(&args, USAGE)?;
    let only = Only::parse(&args);
    let run = Run::load()?;
    let runs = audit(&run, &pbfs, &only)?;

    if args.flag("write-baseline") {
        let path = args.string("baseline", BASELINE);
        let mut text = String::from(
            "# Interstate-named legs off their road in detours of 5 miles or more, and\n\
             # (lines starting \"managed\") stretches on an express, toll or carpool\n\
             # roadway beside the general lanes. The stored line is thinned to 30 m, so a\n\
             # short managed stretch can be the line wandering off the general lanes.\n\
             # Written by `cargo tools audit-routes --write-baseline`; the miles may only fall.\n\
             # [managed] leg from_mi to_mi miles\n",
        );
        for r in held(&runs) {
            text.push_str(&baseline_line(r));
            text.push('\n');
        }
        std::fs::write(&path, text).map_err(|e| format!("{path}: {e}"))?;
        println!("{} runs written to {path}", held(&runs).len());
        return Ok(0);
    }
    if args.flag("check") {
        let path = args.string("baseline", BASELINE);
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
        let (lines, ok) = check(&runs, &text);
        for l in &lines {
            println!("{l}");
        }
        return Ok(if ok { 0 } else { 1 });
    }

    if let Some(out) = args.value("out") {
        let rows: Vec<serde_json::Value> = runs.iter().map(RunOff::json).collect();
        let text = serde_json::to_string_pretty(&rows).map_err(|e| e.to_string())?;
        std::fs::write(out, text + "\n").map_err(|e| format!("{out}: {e}"))?;
    }
    let detours: Vec<&RunOff> = runs
        .iter()
        .filter(|r| r.detour() && r.miles >= REPORT_MI)
        .collect();
    let legs: HashSet<&str> = runs.iter().map(|r| r.leg.as_str()).collect();
    println!(
        "{} runs of {MIN_RUN_MI} miles or more on {} legs; {} interior runs of {REPORT_MI} miles \
         or more with the named road alongside.",
        runs.len(),
        legs.len(),
        detours.len()
    );
    let mut sorted = detours.clone();
    sorted.sort_by(|a, b| b.miles.total_cmp(&a.miles));
    for r in sorted {
        let on: Vec<&str> = r.nearest.iter().map(|(n, _)| n.as_str()).collect();
        println!(
            "{}  {}  {:.1} to {:.1} ({:.1} mi)  on {}{}",
            r.leg,
            r.highway,
            r.from_mi,
            r.to_mi,
            r.miles,
            if on.is_empty() {
                "-".to_string()
            } else {
                on.join("; ")
            },
            if r.by_name { "  [by name]" } else { "" }
        );
    }
    let managed: Vec<&RunOff> = runs.iter().filter(|r| r.managed).collect();
    println!(
        "{} stretches on express or managed roadways:",
        managed.len()
    );
    for r in managed {
        let on: Vec<&str> = r.nearest.iter().map(|(n, _)| n.as_str()).collect();
        println!(
            "{}  {}  {:.1} to {:.1} ({:.1} mi)  on {}  ways {:?}",
            r.leg,
            r.highway,
            r.from_mi,
            r.to_mi,
            r.miles,
            on.join("; "),
            r.rides_ways
        );
    }
    println!("(dry run: audit-routes writes nothing to the map)");
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_keep_the_class() {
        assert_eq!(
            ref_tokens("I 94;US 41"),
            vec![Token::Num('I', "94".into()), Token::Num('U', "41".into())]
        );
        assert_eq!(ref_tokens("I-94"), vec![Token::Num('I', "94".into())]);
        assert_eq!(
            ref_tokens("Hwy 401 / A-20"),
            vec![Token::Num('S', "401".into()), Token::Num('S', "20".into())]
        );
        assert_eq!(ref_tokens("401"), vec![Token::Num('S', "401".into())]);
        assert!(ref_tokens("Alaska Highway").is_empty());
        assert_eq!(name_parts("Seward Highway / Sterling Highway").len(), 2);
        assert!(name_parts("I-94").is_empty());
    }

    fn road(route_ref: &str, coords: Vec<(f64, f64)>) -> Road {
        Road {
            id: 0,
            managed: managed_road(WayTags {
                route_ref,
                toll: if route_ref.contains("TEXpress") {
                    "yes"
                } else {
                    ""
                },
                ..WayTags::default()
            }),
            route_ref: route_ref.into(),
            name: String::new(),
            highway: "motorway".into(),
            digits: digit_groups(route_ref)
                .into_iter()
                .map(str::to_string)
                .collect(),
            names: route_ref.to_lowercase(),
            coords,
        }
    }

    #[test]
    fn express_and_toll_lanes_are_managed_roadways() {
        let m = |route_ref: &str, name: &str, hov: &str, toll: &str| {
            managed_road(WayTags {
                route_ref,
                name,
                hov,
                toll,
                closed: false,
            })
        };
        assert!(m("I 30 TEXpress", "I 30 TEXpress", "", "yes"));
        assert!(m("I 35E TEXP", "35Express", "", "yes"));
        assert!(m("I 10 Toll", "Katy Tollway", "", "yes"));
        assert!(m("I 25 EXPR", "", "", "yes"));
        assert!(m("I 10 HOV", "", "", ""));
        assert!(m("", "LBJ TEXpress", "", "yes"));
        assert!(m("", "", "designated", ""));
        assert!(m("", "US 59 (Eastex Freeway) HOV/HOT lane", "", ""));
        assert!(m("", "Express Toll Lanes", "", ""));
        // A suffix or a name alone: free express roadways open to trucks.
        assert!(!m("I 80 Expr", "", "", ""));
        assert!(!m("I 78 EXPR", "", "", ""));
        assert!(!m("401", "Highway 401 Express", "", ""));
        assert!(!m("I 86;NY 17", "Southern Tier Expressway", "", ""));
        assert!(!m(
            "I 88;IL 110",
            "Ronald Reagan Memorial Tollway",
            "",
            "yes"
        ));
        assert!(!m("I 90", "New York State Thruway", "", "yes"));
        assert!(!m("I 35E", "Stemmons Freeway", "", ""));
        assert!(!m(
            "I 95;NJTP",
            "New Jersey Turnpike Express Roadway",
            "",
            "yes"
        ));
        assert!(managed_road(WayTags {
            route_ref: "I 5 Express",
            closed: true,
            ..WayTags::default()
        }));
    }

    #[test]
    fn a_leg_on_express_lanes_is_held() {
        // I-30's general lanes and its TEXpress lanes 15 m apart; the line
        // rides the express lanes from mile 4 to mile 6.
        let mi = |m: f64| 32.7 + m / 69.05;
        let off = 15.0 / 111_320.0 / 32.7f64.to_radians().cos();
        let line = LegLine::new(
            (0..=100)
                .map(|i| {
                    let m = i as f64 / 10.0;
                    let lon = if (4.0..=6.0).contains(&m) {
                        -97.0 + off
                    } else {
                        -97.0
                    };
                    (mi(m), lon)
                })
                .collect(),
        );
        let roads = vec![
            road("I 30", vec![(mi(0.0), -97.0), (mi(10.0), -97.0)]),
            road(
                "I 30 TEXpress",
                vec![(mi(3.9), -97.0 + off), (mi(6.1), -97.0 + off)],
            ),
        ];
        let cells = geo::corridor_cells(std::iter::once(&line));
        let tokens: HashSet<Token> = ref_tokens("I-30").into_iter().collect();
        let index = Index::build(roads, &cells, &tokens);
        let runs = audit_leg(&index, "a:b", "I-30", 10.0, &line);
        let managed: Vec<&RunOff> = runs.iter().filter(|r| r.managed).collect();
        assert_eq!(managed.len(), 1, "{runs:?}");
        assert!((managed[0].from_mi - 4.0).abs() < 0.3, "{runs:?}");
        assert!(!runs.iter().any(|r| r.detour()), "{runs:?}");
        let (lines, ok) = check(&runs, "");
        assert!(!ok, "{lines:?}");
        let (lines, ok) = check(&runs, &baseline_line(managed[0]));
        assert!(ok, "{lines:?}");
    }

    #[test]
    fn a_parallel_road_is_a_detour_run() {
        // A 20-mile road due north. I-94 runs beside it 40 m off for the
        // first and last five miles; the middle ten miles ride US 41 with
        // I-94 2 km away.
        let mi = |m: f64| 42.0 + m / 69.05;
        let line = LegLine::new((0..=200).map(|i| (mi(i as f64 / 10.0), -88.0)).collect());
        // Ways carry a node every few hundred metres, as mapped roads do.
        let i94 = |a: f64, b: f64, off: f64| {
            let n = ((b - a) * 5.0) as usize;
            let pts = (0..=n)
                .map(|k| (mi(a + (b - a) * k as f64 / n as f64), -88.0 + off))
                .collect();
            road("I 94", pts)
        };
        let roads = vec![
            i94(0.0, 5.0, 0.0005),
            i94(5.0, 15.0, 0.025),
            i94(15.0, 20.0, 0.0005),
            road("US 41", vec![(mi(5.0), -88.0003), (mi(15.0), -88.0003)]),
        ];
        let cells = geo::corridor_cells(std::iter::once(&line));
        let tokens: HashSet<Token> = ref_tokens("I-94").into_iter().collect();
        let index = Index::build(roads, &cells, &tokens);
        let runs = audit_leg(&index, "a:b", "I-94", 20.0, &line);
        assert_eq!(runs.len(), 1, "{runs:?}");
        let r = &runs[0];
        assert!(
            (r.from_mi - 5.0).abs() < 0.3 && (r.to_mi - 15.0).abs() < 0.3,
            "{r:?}"
        );
        assert_eq!(r.nearest[0].0, "US 41");
        assert!(r.detour() && r.interstate(), "{r:?}");
        let (lines, ok) = check(&runs, "");
        assert!(!ok, "{lines:?}");
        let (_, ok) = check(&runs, &baseline_line(r));
        assert!(ok);
    }
}
