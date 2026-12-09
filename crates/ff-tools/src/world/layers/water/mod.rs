//! `osm-water`: every place a leg's road crosses water, named by the
//! water's own kind (`corridor.landmarks`, categories `river` and `water`).
//!
//! What it reads from an OpenStreetMap extract: water areas (closed ways
//! and multipolygons tagged `natural=water|bay|strait`, `water=*`,
//! `waterway=riverbank|dock`), named water lines (`waterway=river|canal|
//! stream|tidal_channel`), and road ways on a bridge or in a tunnel.
//!
//! What counts as a crossing (director, brief 5, 2026-12-09):
//!
//! * The road goes over the water shore to shore. A road along a shore that
//!   clips the mapped edge does not cross it: see `geom` for the shore test
//!   and [`Rule::shore_ratio_min`].
//! * Lakes, reservoirs, bays, sounds, straits, harbours, inlets and lagoons
//!   (`kind::Class::Big`) count wherever the road crosses them, as a span
//!   from shore to shore.
//! * Rivers count where the road crosses the river's line, as `osm-landmarks`
//!   placed them before, now whatever the name ends with. Where the
//!   crossing lies inside a named lake, reservoir or bay the road crosses,
//!   that water is the name and the river is not also named. Where the
//!   river's own area is mapped, the crossing is a span across it.
//! * Creeks, canals, bayous and other small water, and water with no name,
//!   count only where the water under the road is at least
//!   [`Rule::small_min_mi`] wide.
//!
//! The name is said once, at the near shore; see `ff_core::data::water_names`
//! for the line. Water with no line keeps its record, marked `silent`, and
//! plays its sound.
//!
//! The command owns the `river` and `water` records and keeps every other
//! landmark as it is. `--table FILE` writes every candidate crossing with
//! its measurements, for calibrating the rule.

pub mod geom;
pub mod kind;

use std::collections::BTreeMap;
use std::fmt::Write as _;

use ff_core::data::water_names::{article_from_name, crossing_line, is_french};

use self::geom::{line_crossings, runs_over, sample_route, Area, Sample, ShoreRun};
use self::kind::{class_of, kind_from_name, kind_from_tags, Class};
use super::features::{self, tag, Select, Tags};
use super::landmarks::{assemble_rings, clean_name};
use super::{corridor_mut, leg_id, leg_miles, pbf_paths, round, Grid, Only, Route, Run};
use crate::cli::{Args, Spec};
use crate::pyjson::{Object, Value};
use crate::util::Result;
use crate::world::osm::geo::seg_dist_m;

const USAGE: &str = "usage: osm-water --pbf FILE [--pbf FILE ...] [--only from:to;from:to] \
                     [--extract-date YYYY-MM-DD] [--snapshot NAME] [--table FILE] \
                     [--shore-ratio R] [--both-sides S] [--small-min-mi W] [--merge-gap-mi G] [--rivers all|area|wide] [--write]";

/// The landmark categories this command owns.
pub const OWNED: &[&str] = &["river", "water"];

/// A road sample this close to a bridge or tunnel way is on it.
pub const ON_STRUCTURE_M: f64 = 40.0;

/// The shortest run the both-sides test speaks for: four 20 m samples.
pub const BOTH_SIDES_MIN_RUN_MI: f64 = 0.05;

/// The crossing rule's numbers.
#[derive(Debug, Clone, Copy)]
pub struct Rule {
    /// A run counts as a crossing when the way round the shore between
    /// where the road enters and leaves is at least this many times the
    /// road's length over the water.
    pub shore_ratio_min: f64,
    /// Or when at least this share of the run has water on both sides,
    /// for a run at least [`BOTH_SIDES_MIN_RUN_MI`] long (a shorter one is
    /// a few samples, where the side points land in a creek mouth or a
    /// pond's edge as often as in the water crossed).
    pub both_sides_min: f64,
    /// Small water counts only at least this wide, in road miles.
    pub small_min_mi: f64,
    /// Runs over one area this close together are one crossing.
    pub merge_gap_mi: f64,
    /// Which named rivers are crossings.
    pub rivers: Rivers,
}

/// Which named rivers count, a choice left to Orinks (director,
/// 2026-12-09): the tool measures each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rivers {
    /// Every named river the road crosses (`--rivers all`, the default).
    All,
    /// Only where a water area is mapped under the road (`--rivers area`).
    Area,
    /// Only where the water under the road is as wide as small water must
    /// be (`--rivers wide`).
    Wide,
}

impl Rivers {
    /// Whether a named river's line crossing counts: the one switch
    /// between the three options put to Orinks.
    pub fn counts(self, c: &Candidate, small_min_mi: f64) -> bool {
        match self {
            Rivers::All => true,
            Rivers::Area => c.inside.is_some() || c.width_mi > 0.0,
            Rivers::Wide => c.width_mi >= small_min_mi,
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s {
            "all" => Some(Self::All),
            "area" => Some(Self::Area),
            "wide" => Some(Self::Wide),
            _ => None,
        }
    }
}

impl Default for Rule {
    fn default() -> Self {
        Self {
            shore_ratio_min: 2.0,
            both_sides_min: 0.5,
            small_min_mi: 0.10,
            merge_gap_mi: 0.5,
            rivers: Rivers::All,
        }
    }
}

/// One water element.
pub struct WaterFeature {
    pub osm: String,
    /// The spoken-clean name, empty when it has none.
    pub name: String,
    pub raw_name: String,
    pub name_en: String,
    pub kind: &'static str,
    /// The kind came from no tag or word that names it.
    pub kind_assumed: bool,
    /// Named for a structure or works ("Park River Conduit", "Desert
    /// Basin"): not a crossing at all, no name and no sound.
    pub works: bool,
    /// Named for a landform ("Wildcat Canyon"): a crossing only where a
    /// water area is mapped under the road.
    pub landform: bool,
    /// Tagged `intermittent=yes`.
    pub intermittent: bool,
    /// A pinned name correction's source, when the ledger changed the name.
    pub corrected: Option<String>,
    pub area: Option<Area>,
    pub line: Option<Vec<(f64, f64)>>,
}

impl WaterFeature {
    fn from_tags(osm: String, tags: &Tags) -> Self {
        let raw_name = tag(tags, "name").unwrap_or("").to_string();
        let name_en = tag(tags, "name:en").unwrap_or("").to_string();
        let name = water_name(&clean_name(&crate::world::spoken_name::spoken_name(
            &raw_name,
            Some(name_en.as_str()).filter(|n| !n.is_empty()),
        )));
        // A name not in English says its English name where the map has one
        // (director, 2026-12-09): "Voie maritime du Saint-Laurent" is the
        // Saint Lawrence Seaway.
        let en = water_name(&clean_name(&name_en));
        let name = if !en.is_empty()
            && en != name
            && (reads_french(&name)
                || (article_from_name(&name).is_none() && article_from_name(&en).is_some()))
        {
            en
        } else {
            name
        };
        let works = is_works(&name);
        let landform = is_landform(&name);
        let name = if sayable(&name) && !works {
            name
        } else {
            String::new()
        };
        let intermittent = tag(tags, "intermittent") == Some("yes");
        let (kind, kind_assumed) = match kind_from_name(&name) {
            Some(k) => (k, false),
            None => kind_from_tags(tags),
        };
        Self {
            osm,
            name,
            raw_name,
            name_en,
            kind,
            kind_assumed,
            works,
            landform,
            intermittent,
            corrected: None,
            area: None,
            line: None,
        }
    }

    pub fn class(&self) -> Class {
        if self.name.is_empty() {
            return Class::Small;
        }
        class_of(self.kind)
    }
}

/// A map name as a voice should read it: a mapper's note in brackets
/// dropped ("San Francisco Bay (estuarial)"), and a name signed in two
/// languages ("Shemogue Harbour / Havre de Shemogue") read in the half with
/// an English kind word, else the first.
pub fn water_name(name: &str) -> String {
    let mut name = name.to_string();
    if let (Some(open), true) = (name.find(" ("), name.ends_with(')')) {
        name.truncate(open);
    }
    // Two names in one tag ("Kerr Lake;Buggs Island Lake", "Shemogue
    // Harbour / Havre de Shemogue"): the first with an English kind word,
    // else the first.
    if name.contains(" / ") || name.contains(';') {
        let halves: Vec<&str> = name
            .split(" / ")
            .flat_map(|h| h.split(';'))
            .map(str::trim)
            .filter(|h| !h.is_empty())
            .collect();
        let english = halves
            .iter()
            .find(|h| !is_french(h) && article_from_name(h).is_some())
            .unwrap_or(&halves[0]);
        name = english.to_string();
    }
    name.trim().to_string()
}

/// Misspelled kind words seen on the map: a name that holds one is read as
/// unnamed rather than said wrong.
const MISSPELT: &[&str] = &[
    "resevoir",
    "reservior",
    "resivoir",
    "resevior",
    "resovoir",
    "cuttoff",
];

/// Words that name a structure or works, not water (director, 2026-12-09):
/// water in a pipe under the road, or a works pond. Anywhere in the name.
const WORKS: &[&str] = &[
    "tunnel", "conduit", "culvert", "tube", "pipe", "siphon", "basin", "plant",
];

/// Words that name a landform (director, 2026-12-09): a waterway line
/// called "Wildcat Canyon" is mostly a dry canyon.
const LANDFORM: &[&str] = &[
    "canyon", "hollow", "gulch", "gully", "ravine", "coulee", "draw", "wash", "glade", "bed",
    "swamp",
];

fn name_words(name: &str) -> Vec<String> {
    name.to_lowercase()
        .split(|c: char| c.is_whitespace() || c == '-')
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Whether a name is a structure's or works' ("Junction Creek Box
/// Culvert", "Desert Basin", "Columbia Canal Power Plan", "Pond No. 2").
pub fn is_works(name: &str) -> bool {
    let low = name.to_lowercase();
    let words = name_words(name);
    words.iter().any(|w| WORKS.contains(&w.as_str()))
        || low.contains("power plan")
        || name.contains('#')
        || words.iter().any(|w| w == "no.")
}

/// Whether a name is a landform's: its last word is one ("Wildcat
/// Canyon", "Black River Swamp"; not "Bear Swamp River").
pub fn is_landform(name: &str) -> bool {
    name_words(name)
        .last()
        .is_some_and(|w| LANDFORM.contains(&w.as_str()))
}

/// French joining words: a name that holds one reads as French ("Canal de
/// Chambly") even with no French water word.
const FRENCH_PARTICLES: &[&str] = &["de", "du", "des", "d'", "aux"];

fn reads_french(name: &str) -> bool {
    is_french(name)
        || name
            .to_lowercase()
            .split(|c: char| c.is_whitespace() || c == '-')
            .any(|w| FRENCH_PARTICLES.contains(&w) || w.starts_with("d'"))
}

/// Whether a name is one a voice should say (director, 2026-12-09). A
/// number ("Pool B", "Lock Canal 14", "Broseco Lake Number 1"), a tail
/// after a dash ("... - middle basin"), a misspelt kind word, or a works
/// label ("Chester Flood Control Ditch") reads as a map label, not a name,
/// so the water is unnamed: it still plays.
pub fn sayable(name: &str) -> bool {
    let low = name.to_lowercase();
    let words: Vec<&str> = name.split_whitespace().collect();
    !name.is_empty()
        && !name.chars().any(|c| c.is_ascii_digit())
        && !name.contains(" - ")
        && !name.contains(" \u{2013} ")
        && !words.iter().any(|w| w.to_lowercase() == "number")
        && !words
            .iter()
            .skip(1)
            .any(|w| w.len() == 1 && w.chars().all(|c| c.is_ascii_uppercase()))
        && !MISSPELT.iter().any(|m| low.contains(m))
        && !low.contains("flood control")
}

fn is_area_tags(t: &[(&str, &str)]) -> bool {
    let has = |k: &str| t.iter().find(|(tk, _)| *tk == k).map(|(_, v)| *v);
    matches!(has("natural"), Some("water" | "bay" | "strait"))
        || (has("water").is_some() && has("natural").is_none_or(|n| n == "water"))
        || matches!(has("waterway"), Some("riverbank" | "dock"))
}

fn is_line_tags(t: &[(&str, &str)]) -> bool {
    let has = |k: &str| t.iter().find(|(tk, _)| *tk == k).map(|(_, v)| *v);
    has("name").is_some()
        && matches!(
            has("waterway"),
            Some("river" | "canal" | "stream" | "tidal_channel")
        )
}

fn is_structure_tags(t: &[(&str, &str)]) -> bool {
    let has = |k: &str| t.iter().find(|(tk, _)| *tk == k).map(|(_, v)| *v);
    has("highway").is_some()
        && (has("bridge").is_some_and(|b| b != "no") || has("tunnel").is_some_and(|b| b != "no"))
}

/// Every water element and road structure in the extracts, with lookups.
pub struct Catalog {
    pub water: Vec<WaterFeature>,
    grid: Grid,
    structures: Vec<Vec<(f64, f64)>>,
    structure_grid: Grid,
}

pub fn read_catalog(pbfs: &[std::path::PathBuf]) -> Result<Catalog> {
    let way = |t: &[(&str, &str)]| is_area_tags(t) || is_line_tags(t) || is_structure_tags(t);
    let relation = |t: &[(&str, &str)]| {
        t.iter().any(|(k, v)| *k == "type" && *v == "multipolygon") && is_area_tags(t)
    };
    let found = features::read(
        pbfs,
        &Select {
            node: None,
            way: Some(&way),
            relation: Some(&relation),
        },
    )?;
    let mut water = Vec::new();
    let mut structures = Vec::new();
    for w in found.ways {
        let pairs: Vec<(&str, &str)> = w
            .tags
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        if is_structure_tags(&pairs) {
            structures.push(w.coords.clone());
        }
        let closed = w.coords.len() >= 4 && w.coords.first() == w.coords.last();
        if is_area_tags(&pairs) && closed {
            let mut f = WaterFeature::from_tags(format!("way {}", w.id), &w.tags);
            f.area = Some(Area::new(vec![w.coords]));
            water.push(f);
        } else if is_line_tags(&pairs) {
            let mut f = WaterFeature::from_tags(format!("way {}", w.id), &w.tags);
            f.line = Some(w.coords);
            water.push(f);
        }
    }
    for r in found.relations {
        let arcs = r.members.into_iter().map(|(_, c)| c).collect();
        let rings: Vec<Vec<(f64, f64)>> = assemble_rings(arcs)
            .into_iter()
            .filter(|r| r.len() >= 4 && r.first() == r.last())
            .collect();
        let area = Area::new(rings);
        if area.is_empty() {
            continue;
        }
        let mut f = WaterFeature::from_tags(format!("relation {}", r.id), &r.tags);
        f.area = Some(area);
        water.push(f);
    }
    let mut grid = Grid::new(0.05);
    for (i, f) in water.iter().enumerate() {
        if let Some(a) = &f.area {
            grid.insert_box(a.bounds, i as u32);
        } else if let Some(l) = &f.line {
            grid.insert_line(l, i as u32);
        }
    }
    let mut structure_grid = Grid::new(0.005);
    for (i, s) in structures.iter().enumerate() {
        structure_grid.insert_line(s, i as u32);
    }
    Ok(Catalog {
        water,
        grid,
        structures,
        structure_grid,
    })
}

/// One measured crossing, before the rule decides.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub water: usize,
    pub from_mi: f64,
    pub to_mi: f64,
    pub lat: f64,
    pub lon: f64,
    /// `area` (a run over an area) or `line` (a crossing of a line).
    pub how: &'static str,
    /// Way round the shore over the run, for an area run.
    pub shore_ratio: f64,
    /// Share of the run's samples on a bridge or in a tunnel.
    pub structure_share: f64,
    /// Share of the run's samples with mapped water on both sides of the
    /// road (see `geom::both_sides_wet`).
    pub both_sides: f64,
    /// For a line crossing: the road miles over the widest area run that
    /// holds it, 0 when no mapped area holds it.
    pub width_mi: f64,
    /// For a line crossing: the area run that holds it, as an index into
    /// the leg's area candidates.
    pub inside: Option<usize>,
    /// For a line crossing: every area run joined into its water.
    pub joined: Vec<usize>,
    /// For a line crossing held by water: the joined water's span.
    pub span: (f64, f64),
}

impl Candidate {
    pub fn len_mi(&self) -> f64 {
        if self.how == "line" {
            self.width_mi
        } else {
            self.to_mi - self.from_mi
        }
    }
}

/// What the rule did with a candidate.
#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    /// Kept as its own record.
    Kept,
    /// A road along a shore, not across it.
    Shore,
    /// Small water narrower than the rule.
    Narrow,
    /// A river crossing inside a named lake, reservoir or bay, which is the
    /// name instead.
    Replaced(String),
    /// The span of a river crossing kept on its own (a river's own area,
    /// or unnamed water the river runs through).
    SpanOf(String),
    /// The same water already named on this leg (its first crossing).
    Repeat,
    /// Named for a structure or works: not water to cross.
    Works,
    /// A landform's name with no water area under the road: dry.
    Dry,
}

impl Verdict {
    pub fn key(&self) -> &'static str {
        match self {
            Verdict::Kept => "kept",
            Verdict::Shore => "shore",
            Verdict::Narrow => "narrow",
            Verdict::Replaced(_) => "replaced",
            Verdict::SpanOf(_) => "span_of",
            Verdict::Repeat => "repeat",
            Verdict::Works => "works",
            Verdict::Dry => "dry",
        }
    }
}

impl Catalog {
    fn structure_share(&self, samples: &[Sample], from_mi: f64, to_mi: f64) -> f64 {
        let (mut on, mut all) = (0usize, 0usize);
        for s in samples.iter().filter(|s| s.mi >= from_mi && s.mi <= to_mi) {
            all += 1;
            let coslat = s.lat.to_radians().cos();
            let near = self
                .structure_grid
                .along(&[(s.lat, s.lon), (s.lat, s.lon)], 1)
                .into_iter()
                .any(|i| {
                    self.structures[i as usize]
                        .windows(2)
                        .any(|w| seg_dist_m(s.lat, s.lon, w[0], w[1], coslat) <= ON_STRUCTURE_M)
                });
            if near {
                on += 1;
            }
        }
        if all == 0 {
            0.0
        } else {
            on as f64 / all as f64
        }
    }

    /// Every candidate crossing on one leg, in mile order: area runs first
    /// measured, then line crossings with the area runs that hold them.
    pub fn candidates(&self, route: &Route, rule: &Rule) -> Vec<Candidate> {
        let samples = sample_route(&route.points, &route.cum_mi);
        let mut areas: Vec<Candidate> = Vec::new();
        let mut lines: Vec<Candidate> = Vec::new();
        let near = self.grid.along(&route.points, 1);
        let leg_areas: Vec<&Area> = near
            .iter()
            .filter_map(|&i| self.water[i as usize].area.as_ref())
            .collect();
        for i in near {
            let f = &self.water[i as usize];
            if let Some(area) = &f.area {
                for run in runs_over(area, &samples, rule.merge_gap_mi) {
                    let ShoreRun {
                        from_mi,
                        to_mi,
                        enter,
                        shore_ratio,
                        ..
                    } = run;
                    areas.push(Candidate {
                        water: i as usize,
                        from_mi,
                        to_mi,
                        lat: enter.0,
                        lon: enter.1,
                        how: "area",
                        shore_ratio,
                        structure_share: self.structure_share(&samples, from_mi, to_mi),
                        both_sides: geom::both_sides_wet(&leg_areas, &samples, from_mi, to_mi),
                        width_mi: to_mi - from_mi,
                        inside: None,
                        joined: Vec::new(),
                        span: (from_mi, to_mi),
                    });
                }
            } else if let Some(line) = &f.line {
                for (at, lat, lon) in line_crossings(&route.points, &route.cum_mi, line) {
                    lines.push(Candidate {
                        water: i as usize,
                        from_mi: at,
                        to_mi: at,
                        lat,
                        lon,
                        how: "line",
                        shore_ratio: f64::INFINITY,
                        structure_share: self.structure_share(&samples, at - 0.02, at + 0.02),
                        both_sides: 0.0,
                        width_mi: 0.0,
                        inside: None,
                        joined: Vec::new(),
                        span: (at, at),
                    });
                }
            }
        }
        areas.sort_by(|a, b| a.from_mi.total_cmp(&b.from_mi));
        for c in &mut lines {
            // Rivers are often mapped as several areas that meet under a
            // bridge, so the water at the crossing is every area run that
            // holds the point (within a sample), and every run that touches
            // those, joined.
            let tol = 2.0 * geom::STEP_M / crate::world::osm::geo::M_PER_MI;
            let holds = |a: &Candidate| a.from_mi - tol <= c.from_mi && c.from_mi <= a.to_mi + tol;
            let mut members: Vec<usize> = (0..areas.len()).filter(|&k| holds(&areas[k])).collect();
            if members.is_empty() {
                continue;
            }
            let (mut lo, mut hi) = members.iter().fold((f64::MAX, f64::MIN), |(l, h), &k| {
                (l.min(areas[k].from_mi), h.max(areas[k].to_mi))
            });
            loop {
                let more: Vec<usize> = (0..areas.len())
                    .filter(|k| !members.contains(k))
                    .filter(|&k| areas[k].from_mi <= hi + tol && lo - tol <= areas[k].to_mi)
                    .filter(|&k| self.water[areas[k].water].class() != Class::Big)
                    .collect();
                if more.is_empty() {
                    break;
                }
                for k in more {
                    lo = lo.min(areas[k].from_mi);
                    hi = hi.max(areas[k].to_mi);
                    members.push(k);
                }
            }
            // The run that names the water: a named big water first (it is
            // the name), else the widest.
            let big = |k: usize| self.water[areas[k].water].class() == Class::Big;
            let k = members
                .iter()
                .copied()
                .max_by(|&a, &b| {
                    big(a).cmp(&big(b)).then(
                        (areas[a].to_mi - areas[a].from_mi)
                            .total_cmp(&(areas[b].to_mi - areas[b].from_mi)),
                    )
                })
                .unwrap_or(members[0]);
            c.inside = Some(k);
            if big(k) {
                c.width_mi = areas[k].to_mi - areas[k].from_mi;
                c.span = (areas[k].from_mi, areas[k].to_mi);
            } else {
                c.width_mi = hi - lo;
                c.span = (lo, hi);
            }
            c.joined = members;
        }
        lines.sort_by(|a, b| a.from_mi.total_cmp(&b.from_mi));
        areas.extend(lines);
        areas
    }

    /// The rule's verdict on each candidate, and each kept one's span
    /// (same order).
    pub fn judge(&self, cands: &[Candidate], rule: &Rule) -> (Vec<Verdict>, Vec<(f64, f64)>) {
        let n_areas = cands.iter().filter(|c| c.how == "area").count();
        let mut out: Vec<Verdict> = vec![Verdict::Kept; cands.len()];
        let mut spans: Vec<(f64, f64)> = cands.iter().map(|c| (c.from_mi, c.to_mi)).collect();
        let shore_ok = |c: &Candidate| {
            c.shore_ratio >= rule.shore_ratio_min
                || (c.both_sides >= rule.both_sides_min
                    && c.to_mi - c.from_mi >= BOTH_SIDES_MIN_RUN_MI)
        };
        let tol = 2.0 * geom::STEP_M / crate::world::osm::geo::M_PER_MI;
        // Works water is no crossing at all, and takes no part in another's.
        for (k, c) in cands.iter().enumerate() {
            if self.water[c.water].works {
                out[k] = Verdict::Works;
            }
        }
        // Areas first.
        for (k, c) in cands.iter().enumerate().take(n_areas) {
            let f = &self.water[c.water];
            if f.works {
                continue;
            }
            out[k] = if !shore_ok(c) {
                Verdict::Shore
            } else {
                match f.class() {
                    Class::Big => Verdict::Kept,
                    _ if c.to_mi - c.from_mi < rule.small_min_mi => Verdict::Narrow,
                    _ => Verdict::Kept,
                }
            };
        }
        // A named lake, reservoir or bay is often mapped as several areas
        // that meet under the road (a bay closed off along the bridge, the
        // delta beside it). Its crossing runs on over every touching area
        // with no name of its own, where the road is over water.
        for k in 0..n_areas {
            let f = &self.water[cands[k].water];
            if out[k] != Verdict::Kept || f.class() != Class::Big {
                continue;
            }
            let (mut lo, mut hi) = spans[k];
            loop {
                let more: Vec<usize> = (0..n_areas)
                    .filter(|&j| j != k && !matches!(out[j], Verdict::SpanOf(_) | Verdict::Works))
                    .filter(|&j| {
                        let g = &self.water[cands[j].water];
                        g.name.is_empty() || g.name == f.name
                    })
                    .filter(|&j| shore_ok(&cands[j]))
                    .filter(|&j| cands[j].from_mi <= hi + tol && lo - tol <= cands[j].to_mi)
                    .collect();
                if more.is_empty() {
                    break;
                }
                for j in more {
                    lo = lo.min(cands[j].from_mi);
                    hi = hi.max(cands[j].to_mi);
                    out[j] = Verdict::SpanOf(f.name.clone());
                }
            }
            spans[k] = (lo, hi);
        }
        // Lines: rivers always (unless a named lake holds them), small water
        // when wide.
        for k in n_areas..cands.len() {
            let c = &cands[k];
            let f = &self.water[c.water];
            if f.works {
                continue;
            }
            if f.landform && c.inside.is_none() {
                out[k] = Verdict::Dry;
                continue;
            }
            let holder = c.inside.filter(|&a| out[a] == Verdict::Kept);
            if let Some(a) = holder {
                let h = &self.water[cands[a].water];
                if h.class() == Class::Big && !h.name.is_empty() && h.name != f.name {
                    out[k] = Verdict::Replaced(h.name.clone());
                    continue;
                }
            }
            let narrow = if f.class() == Class::River {
                !rule.rivers.counts(c, rule.small_min_mi)
            } else {
                c.width_mi < rule.small_min_mi
            };
            if narrow {
                out[k] = Verdict::Narrow;
                continue;
            }
            // The line is the name; the water that holds it is its span.
            if let Some(a) = holder {
                let h = &self.water[cands[a].water];
                if h.name.is_empty() || h.name == f.name || h.class() != Class::Big {
                    for &j in &c.joined {
                        if self.water[cands[j].water].class() != Class::Big || j == a {
                            out[j] = Verdict::SpanOf(f.name.clone());
                        }
                    }
                    spans[k] = c.span;
                }
            }
        }
        // Unnamed or small water mostly inside a kept named crossing is that
        // crossing's water (a second outline of the same lake, a pond on a
        // causeway), not a crossing of its own.
        for k in 0..n_areas {
            if out[k] != Verdict::Kept || !self.water[cands[k].water].name.is_empty() {
                continue;
            }
            let (a0, a1) = (cands[k].from_mi, cands[k].to_mi);
            let covering = (0..cands.len()).find(|&j| {
                j != k
                    && out[j] == Verdict::Kept
                    && !self.water[cands[j].water].name.is_empty()
                    && {
                        let (b0, b1) = spans[j];
                        (a1.min(b1) - a0.max(b0)).max(0.0) >= 0.5 * (a1 - a0)
                    }
            });
            if let Some(j) = covering {
                out[k] = Verdict::SpanOf(self.water[cands[j].water].name.clone());
            }
        }
        // The same named water once per leg (rivers kept their first
        // crossing before; a lake crossed twice far apart is rare).
        let mut seen: BTreeMap<String, f64> = BTreeMap::new();
        let mut order: Vec<usize> = (0..cands.len()).collect();
        order.sort_by(|&a, &b| cands[a].from_mi.total_cmp(&cands[b].from_mi));
        for k in order {
            if out[k] != Verdict::Kept {
                continue;
            }
            let name = &self.water[cands[k].water].name;
            if name.is_empty() {
                continue;
            }
            if seen.contains_key(name) {
                out[k] = Verdict::Repeat;
            } else {
                seen.insert(name.clone(), cands[k].from_mi);
            }
        }
        (out, spans)
    }

    /// The leg's water records, in mile order. A later crossing of water
    /// already named on the leg plays its sound and is not named again
    /// (`silent: named_before`); a line crossed again counts only on a
    /// bridge or in a tunnel, since a river drawn beside the road meets its
    /// line where no bridge is.
    pub fn records(
        &self,
        cands: &[Candidate],
        verdicts: &[Verdict],
        spans: &[(f64, f64)],
        note: &str,
    ) -> Vec<Value> {
        let mut rows: Vec<(f64, Value)> = Vec::new();
        for (k, c) in cands.iter().enumerate() {
            let again = match verdicts[k] {
                Verdict::Kept => false,
                Verdict::Repeat if c.how == "area" || c.structure_share > 0.0 => true,
                _ => continue,
            };
            let (from, to) = spans[k];
            rows.push((from, self.record(c, from, to, again, note)));
        }
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows.into_iter().map(|(_, v)| v).collect()
    }

    fn record(&self, c: &Candidate, from: f64, to: f64, again: bool, note: &str) -> Value {
        let f = &self.water[c.water];
        let is_river = f.kind == "river";
        let spoken = crossing_line(&f.name, f.kind);
        let silent = if again {
            Some("named_before")
        } else if spoken.is_none() {
            Some("unnamed")
        } else {
            None
        };
        let mut how = String::new();
        if c.how == "area" {
            let _ = write!(
                how,
                "span is where the leg's archived road runs inside the area's outline (and any \
                 touching unnamed water), sampled every {} m; shore to shore: the way round the \
                 shore is {:.1} times the road over the water, and {:.0} percent of it has water \
                 {} m to both sides",
                geom::STEP_M,
                c.shore_ratio.min(999.0),
                c.both_sides * 100.0,
                geom::SIDE_M
            );
        } else if to > from {
            let _ = write!(
                how,
                "placed where the leg's archived road crosses the line; span is the road's run \
                 over the mapped water area that holds that point"
            );
        } else {
            let _ = write!(how, "placed where the leg's archived road crosses the line");
        }
        if let Some(source) = &f.corrected {
            let _ = write!(
                how,
                "; name corrected from \"{}\" in {NAME_LEDGER}, read from {source}",
                f.raw_name
            );
        }
        if f.kind_assumed {
            let _ = write!(
                how,
                "; kind assumed {}: the area carries no water=* tag and its name no kind word",
                f.kind
            );
        }
        let label = if f.name.is_empty() {
            "unnamed"
        } else {
            f.name.as_str()
        };
        let source = format!(
            "derived: name and kind read from the OpenStreetMap tags of {} ({label}); {how}; \
             rescaled to leg miles. {note}",
            f.osm
        );
        let mut obj = crate::pyobj! {
            "name" => f.name.as_str(),
            "category" => if is_river { "river" } else { "water" },
            "kind" => "point",
            "at_mi" => round(from, 2),
            "lat" => round(c.lat, 5),
            "lon" => round(c.lon, 5),
            "spoken" => if silent.is_some() { "" } else { spoken.as_deref().unwrap_or("") },
            "water" => f.kind,
            "osm" => f.osm.as_str(),
            "source" => source.as_str(),
        };
        if to - from >= 0.01 {
            obj.insert("to_mi", Value::from(round(to, 2)));
        }
        if let Some(reason) = silent {
            obj.insert("silent", Value::from(reason));
        }
        Value::Object(obj)
    }
}

/// Whether a landmark record is one this tool wrote.
fn written_here(lm: &Value) -> bool {
    lm.get("source")
        .and_then(Value::as_str)
        .is_some_and(|s| s.contains("read from the OpenStreetMap tags of"))
}

/// Replace a leg's water records, keeping every other landmark. A river
/// record an earlier tool placed (`osm-landmarks`) whose name this run never
/// met on the leg (`judged`: every candidate's name, any verdict) stays as
/// it was: the water cut holds no line for it, so this run has nothing to
/// say against it. Returns whether the leg changed and how many such
/// records stayed.
pub fn merge(
    corridor: &mut Object,
    water: Vec<Value>,
    judged: &std::collections::BTreeSet<String>,
) -> (bool, usize) {
    let name_of = |lm: &Value| {
        water_name(&clean_name(
            lm.get("name").and_then(Value::as_str).unwrap_or(""),
        ))
    };
    let mut kept = 0;
    let mut rows: Vec<Value> = corridor
        .get("landmarks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|lm| {
            let cat = lm.get("category").and_then(Value::as_str);
            if cat.is_none_or(|c| !OWNED.contains(&c)) {
                return true;
            }
            let stays = cat == Some("river")
                && !written_here(lm)
                && !judged.contains(&name_of(lm))
                && !water.iter().any(|w| name_of(w) == name_of(lm));
            if stays {
                kept += 1;
            }
            stays
        })
        .cloned()
        .collect();
    rows.extend(water);
    let at = |v: &Value| v.get("at_mi").and_then(Value::as_f64).unwrap_or(0.0);
    rows.sort_by(|a, b| at(a).total_cmp(&at(b)));
    let rows = Value::Array(rows);
    if corridor.get("landmarks") == Some(&rows) {
        return (false, kept);
    }
    corridor.insert("landmarks", rows);
    (true, kept)
}

/// The pinned name corrections, under the world source tree.
pub const NAME_LEDGER: &str = "corrections/landmark_names.jsonl";

/// Rename every water element whose mapped `name` a ledger record pins
/// (`osm_name` to `name`), and note the record's source on it. A record
/// whose name OpenStreetMap has since fixed matches nothing.
pub fn apply_name_corrections(catalog: &mut Catalog) -> Result<usize> {
    let path = crate::world::source_root().join(NAME_LEDGER);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Ok(0);
    };
    let mut fixes: BTreeMap<String, (String, String)> = BTreeMap::new();
    for (n, line) in text
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
    {
        let row: serde_json::Value =
            serde_json::from_str(line).map_err(|e| format!("{}:{}: {e}", path.display(), n + 1))?;
        let get = |k: &str| {
            row.get(k)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string()
        };
        let (from, to) = (get("osm_name"), get("name"));
        if from.is_empty() || to.is_empty() {
            return Err(format!(
                "{}:{}: needs osm_name and name",
                path.display(),
                n + 1
            ));
        }
        let source = format!("{}, {} ({})", get("agency"), get("dataset"), get("url"));
        fixes.insert(from, (to, source));
    }
    let mut count = 0;
    for f in &mut catalog.water {
        if let Some((to, source)) = fixes.get(&f.raw_name) {
            f.name = to.clone();
            f.corrected = Some(source.clone());
            count += 1;
        }
    }
    Ok(count)
}

fn table_row(id: &str, cat: &Catalog, c: &Candidate, v: &Verdict) -> String {
    let f = &cat.water[c.water];
    let field = |s: &str| format!("\"{}\"", s.replace('"', "'"));
    let spoken = crossing_line(&f.name, f.kind).unwrap_or_default();
    format!(
        "{},{},{},{},{},{},{},{},{:.3},{:.3},{:.3},{:.2},{:.2},{:.2},{:.3},{},{},{},{},{},{:.5},{:.5}\n",
        field(id),
        f.kind,
        f.class().name(),
        field(&f.name),
        field(&f.raw_name),
        field(&f.name_en),
        f.osm,
        c.how,
        c.from_mi,
        c.to_mi,
        c.len_mi(),
        c.shore_ratio.min(999.0),
        c.structure_share,
        c.both_sides,
        c.width_mi,
        v.key(),
        field(match v {
            Verdict::Replaced(n) | Verdict::SpanOf(n) => n,
            _ => "",
        }),
        f.kind_assumed,
        f.intermittent,
        field(&spoken),
        c.lat,
        c.lon,
    )
}

pub const TABLE_HEADER: &str = "leg,kind,class,name,raw_name,name_en,osm,how,from_mi,to_mi,len_mi,\
                                shore_ratio,structure_share,both_sides,width_mi,verdict,other,kind_assumed,\
                                intermittent,spoken,lat,lon\n";

pub fn main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &[
                "pbf",
                "only",
                "extract-date",
                "snapshot",
                "table",
                "shore-ratio",
                "both-sides",
                "small-min-mi",
                "merge-gap-mi",
                "rivers",
            ],
            flags: &["write"],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let pbfs = pbf_paths(&args, USAGE)?;
    let date = super::extract_date(&args, &pbfs)?;
    let snapshot = args.string("snapshot", "OpenStreetMap planet file");
    let defaults = Rule::default();
    let rule = Rule {
        shore_ratio_min: args
            .number("shore-ratio", defaults.shore_ratio_min)
            .map_err(|e| e.to_string())?,
        both_sides_min: args
            .number("both-sides", defaults.both_sides_min)
            .map_err(|e| e.to_string())?,
        small_min_mi: args
            .number("small-min-mi", defaults.small_min_mi)
            .map_err(|e| e.to_string())?,
        merge_gap_mi: args
            .number("merge-gap-mi", defaults.merge_gap_mi)
            .map_err(|e| e.to_string())?,
        rivers: match args.value("rivers") {
            None => defaults.rivers,
            Some(v) => {
                Rivers::parse(v).ok_or(format!("--rivers takes all, area or wide\n{USAGE}"))?
            }
        },
    };
    let only = Only::parse(&args);
    let mut run = Run::load()?;
    let mut catalog = read_catalog(&pbfs)?;
    let fixed = apply_name_corrections(&mut catalog)?;
    println!("{fixed} water elements renamed by {NAME_LEDGER}");
    println!(
        "{} water elements and {} road structures in the extracts",
        catalog.water.len(),
        catalog.structures.len()
    );
    let note = format!("OpenStreetMap, {snapshot} of {date}: https://www.openstreetmap.org/.");
    let archive = std::mem::take(&mut run.archive);
    let mut table = String::from(TABLE_HEADER);
    let (mut changed, mut same, mut placed, mut no_archive) = (0, 0, 0, 0);
    let mut kept_unseen = 0;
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
        let cands = catalog.candidates(&route, &rule);
        let (verdicts, spans) = catalog.judge(&cands, &rule);
        for (c, v) in cands.iter().zip(&verdicts) {
            table.push_str(&table_row(&id, &catalog, c, v));
        }
        let records = catalog.records(&cands, &verdicts, &spans, &note);
        placed += records.len();
        if only.is_some() {
            for r in &records {
                println!(
                    "  {id}: {} {} at {}{}",
                    r.get("water").map(Value::py_str).unwrap_or_default(),
                    r.get("name").map(Value::py_str).unwrap_or_default(),
                    r.get("at_mi").map(Value::py_str).unwrap_or_default(),
                    r.get("to_mi")
                        .map(|t| format!(" to {}", t.py_str()))
                        .unwrap_or_default()
                );
            }
        }
        let mut judged: std::collections::BTreeSet<String> = cands
            .iter()
            .flat_map(|c| {
                let f = &catalog.water[c.water];
                [f.name.clone(), water_name(&clean_name(&f.raw_name))]
            })
            .collect();
        for v in &verdicts {
            if let Verdict::Replaced(n) | Verdict::SpanOf(n) = v {
                judged.insert(n.clone());
            }
        }
        let (moved, stayed) = merge(corridor_mut(leg)?, records, &judged);
        kept_unseen += stayed;
        if moved {
            changed += 1;
        } else {
            same += 1;
        }
    }
    run.archive = archive;
    if let Some(path) = args.value("table") {
        std::fs::write(path, &table).map_err(|e| format!("{path}: {e}"))?;
        println!("candidate table written to {path}");
    }
    println!(
        "{placed} water records placed; {changed} legs changed, {same} the same, {no_archive} \
         with no archived road kept."
    );
    println!(
        "{kept_unseen} earlier river records kept: the water cut has no line or area by that name \
         on their leg."
    );
    run.finish(args.flag("write"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_reads_as_a_voice_should_say_it() {
        assert_eq!(
            water_name("San Francisco Bay (estuarial)"),
            "San Francisco Bay"
        );
        assert_eq!(
            water_name("Shemogue Harbour / Havre de Shemogue"),
            "Shemogue Harbour"
        );
        assert_eq!(
            water_name("Havre de Cocagne / Cocagne Harbour"),
            "Cocagne Harbour"
        );
        assert_eq!(water_name("Lac Unique / Lac Seul"), "Lac Unique");
        assert_eq!(water_name("Kerr Lake;Buggs Island Lake"), "Kerr Lake");
        assert_eq!(water_name("Á:gùntà:vàu; Washita River"), "Washita River");
    }

    #[test]
    fn works_and_landforms_are_told_apart() {
        for works in [
            "Park River Conduit",
            "Junction Creek Box Culvert",
            "Desert Basin",
            "Columbia Canal Power Plan",
            "Pond No. 2",
        ] {
            assert!(is_works(works), "{works}");
        }
        assert!(!is_works("Rouchleau Pit"));
        assert!(is_landform("Wildcat Canyon"));
        assert!(is_landform("Indian Bend Wash"));
        assert!(!is_landform("Kenduskeag Stream"));
        assert!(!is_landform("Bear Swamp River"));
        assert!(is_landform("Black River Swamp"));
    }

    #[test]
    fn map_labels_are_not_names() {
        for label in [
            "Pool B",
            "Lock Canal 14",
            "Lee Hall Resevoir - middle basin",
            "Broseco Lake Number 1",
            "Chester Flood Control Ditch",
            "Six Mile Cuttoff",
            "",
        ] {
            assert!(!sayable(label), "{label}");
        }
        for name in [
            "Lake Pontchartrain",
            "Rivière Blanche",
            "Golden Gate",
            "A Lake",
        ] {
            assert!(sayable(name), "{name}");
        }
    }
}
