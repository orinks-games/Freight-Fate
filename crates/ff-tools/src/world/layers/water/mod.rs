//! `osm-water`: every place a leg's road crosses water, named by the
//! water's own kind (`corridor.landmarks`, categories `river` and `water`).
//!
//! What it reads from an OpenStreetMap extract: water areas (closed ways
//! and multipolygons tagged `natural=water|bay|strait`, `water=*`,
//! `waterway=riverbank|dock`), named water lines (`waterway=river|canal|
//! stream|tidal_channel|flowline`, or unnamed ones a named `type=waterway`
//! relation holds), and road ways on a bridge or in a tunnel.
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
pub mod names;
pub mod write;

use std::collections::BTreeMap;
use std::fmt::Write as _;

use ff_core::data::water_names::{article_from_name, crossing_line};

use self::geom::{line_crossings, runs_over, sample_route, Area, Sample, ShoreRun};
use self::kind::{class_of, kind_from_name, kind_from_tags, names_a_river, Class};
use self::names::{is_landform, is_works, reads_french, sayable, water_name};
use self::write::{apply_name_corrections, merge, table_row, NAME_LEDGER, TABLE_HEADER};
use super::features::{self, tag, Select, Tags};
use super::landmarks::{assemble_rings, clean_name};
use super::{corridor_mut, leg_id, leg_miles, pbf_paths, round, Grid, Only, Route, Run};
use crate::cli::{Args, Spec};
use crate::pyjson::Value;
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

    /// An area whose name holds a river word and no other kind word is a
    /// river, whatever its tag.
    fn river_named_area(&mut self) {
        if kind_from_name(&self.name).is_none() && names_a_river(&self.name) {
            self.kind = "river";
            self.kind_assumed = false;
        }
    }

    pub fn class(&self) -> Class {
        if self.name.is_empty() {
            return Class::Small;
        }
        class_of(self.kind)
    }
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
            Some("river" | "canal" | "stream" | "tidal_channel" | "flowline")
        )
}

/// A waterway relation (`type=waterway`) that names its member lines: a
/// river whose ways carry no name of their own ("Big Black River",
/// "Hockanum River") is named only here.
fn is_waterway_relation(t: &[(&str, &str)]) -> bool {
    t.iter().any(|(k, v)| *k == "type" && *v == "waterway") && is_line_tags(t)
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
        (t.iter().any(|(k, v)| *k == "type" && *v == "multipolygon") && is_area_tags(t))
            || is_waterway_relation(t)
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
    let mut named_lines = std::collections::BTreeSet::new();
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
            f.river_named_area();
            water.push(f);
        } else if is_line_tags(&pairs) {
            named_lines.insert(w.id);
            let mut f = WaterFeature::from_tags(format!("way {}", w.id), &w.tags);
            f.line = Some(w.coords);
            water.push(f);
        }
    }
    for r in found.relations {
        let pairs: Vec<(&str, &str)> = r
            .tags
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        if is_waterway_relation(&pairs) {
            // Each member line the relation alone names; a member with a
            // name of its own is already a line above.
            for (id, (_, coords)) in r.member_found_ids.iter().zip(r.members) {
                if named_lines.contains(id) {
                    continue;
                }
                let mut f =
                    WaterFeature::from_tags(format!("relation {} (way {id})", r.id), &r.tags);
                f.line = Some(coords);
                water.push(f);
            }
            continue;
        }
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
        f.river_named_area();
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
        let mut kept: Vec<(usize, Option<&'static str>)> = Vec::new();
        for (k, c) in cands.iter().enumerate() {
            let again = match verdicts[k] {
                Verdict::Kept => false,
                Verdict::Repeat if c.how == "area" || c.structure_share > 0.0 => true,
                _ => continue,
            };
            let f = &self.water[c.water];
            let silent = if again {
                Some("named_before")
            } else if crossing_line(&f.name, f.kind).is_none() {
                Some("unnamed")
            } else if matches!(f.kind, "gulf" | "sea" | "ocean") {
                Some("open_sea")
            } else {
                None
            };
            kept.push((k, silent));
        }
        let inside = self.one_name_per_stretch(cands, spans, &mut kept);
        // A short water inside a long crossing keeps its sound inside the
        // long one's span, so the long water is reached first from either
        // end and its name is the one the crossing says.
        let mut spans = spans.to_vec();
        for (short, long) in inside {
            let (lf, lt) = spans[long];
            let (sf, st) = spans[short];
            let from = sf.max(lf + INSIDE_MARGIN_MI);
            let to = st.min(lt - INSIDE_MARGIN_MI);
            spans[short] = if to > from { (from, to) } else { (from, from) };
        }
        let mut rows: Vec<(f64, Value)> = kept
            .into_iter()
            .map(|(k, silent)| {
                let (from, to) = spans[k];
                (from, self.record(&cands[k], from, to, silent, note))
            })
            .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows.into_iter().map(|(_, v)| v).collect()
    }

    /// Where named water spans cover the same stretch of road (overlapping
    /// by half the shorter or more), one says its name (director,
    /// 2026-12-09). When the overlap is half the LONGER span or more, the
    /// two are one crossing: two names for one water (French and English)
    /// keep the English, else the smallest mapped area speaks and the
    /// waters round it play silent (`enclosing`): Casco Bay over the Gulf of
    /// Maine. When it is less, a short water lies inside a long crossing:
    /// the long one speaks and the short one plays silent (`within`): Lake
    /// Pontchartrain over the Bonnet Carré Spillway at LaPlace. A point
    /// inside a span (a tributary at a bridge) is not a span and keeps its
    /// own line.
    fn one_name_per_stretch(
        &self,
        cands: &[Candidate],
        spans: &[(f64, f64)],
        kept: &mut [(usize, Option<&'static str>)],
    ) -> Vec<(usize, usize)> {
        let mut inside = Vec::new();
        let overlap = |a: usize, b: usize| {
            let (af, at) = spans[a];
            let (bf, bt) = spans[b];
            let shorter = (at - af).min(bt - bf);
            shorter > 0.0 && at.min(bt) - af.max(bf) >= 0.5 * shorter
        };
        // Whether the overlap covers half the longer span too: one crossing.
        let one_crossing = |a: usize, b: usize| {
            let (af, at) = spans[a];
            let (bf, bt) = spans[b];
            at.min(bt) - af.max(bf) >= 0.5 * (at - af).max(bt - bf)
        };
        let len = |k: usize| spans[k].1 - spans[k].0;
        let size = |k: usize| {
            let f = &self.water[cands[k].water];
            match (&f.area, cands[k].how) {
                (Some(a), "area") => a.size(),
                _ => 0.0,
            }
        };
        let mut speaking: Vec<usize> = (0..kept.len())
            .filter(|&i| kept[i].1.is_none() && spans[kept[i].0].1 > spans[kept[i].0].0)
            .collect();
        speaking.sort_by(|&a, &b| size(kept[a].0).total_cmp(&size(kept[b].0)));
        let mut said: Vec<usize> = Vec::new();
        for i in speaking {
            let k = kept[i].0;
            // A short water inside this long one, already said, goes quiet.
            let within: Vec<usize> = said
                .iter()
                .copied()
                .filter(|&j| {
                    let o = kept[j].0;
                    overlap(o, k) && !one_crossing(o, k) && len(o) < len(k)
                })
                .collect();
            for j in within {
                kept[j].1 = Some("within");
                inside.push((kept[j].0, k));
                said.retain(|&s| s != j);
            }
            let Some(&j) = said.iter().find(|&&j| overlap(kept[j].0, k)) else {
                said.push(i);
                continue;
            };
            if !one_crossing(kept[j].0, k) {
                // This one is the short water inside a long crossing.
                kept[i].1 = Some("within");
                inside.push((k, kept[j].0));
                continue;
            }
            let (here, there) = (
                &self.water[cands[k].water],
                &self.water[cands[kept[j].0].water],
            );
            if same_water(&here.name, &there.name) {
                // One water twice: the English name speaks.
                if reads_french(&there.name) && !reads_french(&here.name) {
                    kept[j].1 = Some("named_before");
                    said.retain(|&s| s != j);
                    said.push(i);
                } else {
                    kept[i].1 = Some("named_before");
                }
            } else {
                kept[i].1 = Some("enclosing");
            }
        }
        inside
    }

    fn record(
        &self,
        c: &Candidate,
        from: f64,
        to: f64,
        silent: Option<&'static str>,
        note: &str,
    ) -> Value {
        let f = &self.water[c.water];
        let is_river = f.kind == "river";
        let spoken = crossing_line(&f.name, f.kind);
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

/// How far inside a long crossing's ends a short water within it keeps its
/// span: a hundredth of a mile, so the long water is always reached first.
const INSIDE_MARGIN_MI: f64 = 0.01;

/// Whether two names are one water's: the same words once kind words and
/// French joining words are set aside ("Rivière Kouchibouguacis" and
/// "Kouchibouguacis River").
fn same_water(a: &str, b: &str) -> bool {
    const SET_ASIDE: &[&str] = &[
        "river", "rivière", "riviere", "lake", "lac", "the", "of", "de", "la", "le", "les", "du",
        "des", "l'", "d'",
    ];
    let core = |n: &str| -> Vec<String> {
        n.to_lowercase()
            .split(|c: char| c.is_whitespace() || c == '-')
            .filter(|w| !w.is_empty() && !SET_ASIDE.contains(w))
            .map(str::to_string)
            .collect()
    };
    let (a, b) = (core(a), core(b));
    !a.is_empty() && a == b
}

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
        if merge(corridor_mut(leg)?, records) {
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
    // The catalog holds every water element's geometry: free it before the
    // shards are written, which needs its own memory.
    drop(catalog);
    drop(table);
    run.finish(args.flag("write"))
}
