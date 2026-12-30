//! The matching rule (`docs/train-activity-design.md`, "Matching a railway
//! to a road"): which export records a leg takes, and why each other record
//! near the road was left off.
//!
//! * A crossing at grade is attached when the record says `at_grade` and
//!   `public`, its segment carries trains, its road is the leg's road at
//!   that mile, and its segment's line crosses the leg's line within
//!   [`CROSS_TOL_M`] of the crossing point.
//! * A separation is attached when the record says `rail_over` or
//!   `rail_under` and its segment's line crosses the leg's within the same
//!   distance. It never blocks.
//! * A stretch beside the road is attached where a main or branch line with
//!   trains runs within [`BESIDE_MAX_M`] of the road for at least
//!   [`BESIDE_MIN_MI`].
//!
//! Distance alone never attaches a crossing. Where the lines cross and no
//! record says how, nothing is attached and the place is listed, unless the
//! export has no over or under records at all ([`Export::derive_separations`],
//! Locomotive's export) and the track has a bridge or tunnel there: then
//! the place is a separation, derived. The bridge says the track is over,
//! the tunnel that it is under. With neither, nothing is attached and the
//! place is listed: no guess (director, 2026-12-30).

use std::collections::HashMap;

use super::export::{Access, Confidence, Crossing, Export, Position, Segment, Usage};
use super::geom::{crossing_angle, dist, heading, nearest_on, seg_intersect, Plane};
pub use super::line_facts::line_facts;
use super::roads::{road_matches_ways, RoadAt, RoadMatch};
use crate::world::layers::{Grid, Route};

/// The leg's line is simplified to within 30 m and the track's to within
/// 10 m, so two lines that really cross meet within 40 m of the record's
/// point; 60 m leaves room for the inventory's own coordinate error.
pub const CROSS_TOL_M: f64 = 60.0;
/// A separation record that names the leg's road links to its track's
/// crossing of the road this far away. Leg lines run up to about 80 m from
/// the real road at interchanges (checked on the NJ Turnpike, I-476 and
/// I-76 in Locomotive's NJ/PA sample, 2026-12-30), and a separation never
/// blocks, so a wider link costs nothing. A crossing at grade keeps
/// [`CROSS_TOL_M`].
pub const NAMED_SEPARATION_M: f64 = 150.0;
/// The design's beside distance.
pub const BESIDE_MAX_M: f64 = 800.0;
/// The design's shortest stretch beside the road.
pub const BESIDE_MIN_MI: f64 = 0.5;
/// A track runs with the road when its heading is within this of the
/// road's. ASSUMED: no standard defines "beside"; 30 degrees keeps a line
/// that crosses the road at a long skew out of the beside list.
pub(super) const PARALLEL_MAX_DEG: f64 = 30.0;
/// How far apart the beside test samples the road.
pub(super) const SAMPLE_MI: f64 = 0.05;
/// A record this close to the road goes in the table even when it is left
/// off, so a reader can see what was near and why it was not taken.
const TABLE_NEAR_M: f64 = 100.0;
/// Two attached records closer than this along the leg are one place.
pub const SAME_PLACE_MI: f64 = 0.03;
/// How far from the road a side crossing may lie and still count as on
/// the track beside it.
pub(super) const SIDE_CROSSING_MAX_M: f64 = 1_000.0;
/// Tracks this close together beside the road are one line: an export that
/// keeps each track as its own segment (Locomotive's) is joined back into
/// one stretch. ASSUMED from track spacing: running tracks are about 4 to
/// 5 m apart between centres, so 25 m holds a four-track main.
pub(super) const TRACK_GROUP_M: f64 = 25.0;

/// Labelled defaults for a line the source gives no count or speed for,
/// by usage: `(day, night, mph)`. ASSUMED placeholders; the simulation
/// thread may replace them with a published figure.
pub fn usage_default(usage: Usage) -> (f64, f64, f64) {
    match usage {
        Usage::Main => (10.0, 10.0, 50.0),
        Usage::Branch => (2.0, 1.0, 25.0),
        Usage::Industrial | Usage::Yard => (1.0, 0.0, 10.0),
    }
}

/// One line's facts as the leg stores them.
#[derive(Debug, Clone, PartialEq)]
pub struct LineOut {
    pub segment: String,
    pub traffic: &'static str,
    pub traffic_kind: Confidence,
    pub traffic_confidence: Option<String>,
    pub tracks: u32,
    pub day: f64,
    pub night: f64,
    pub trains_kind: Confidence,
    /// Of the day's trains, how many carry passengers, where the source
    /// gives it.
    pub passenger: Option<f64>,
    /// How `passenger` is known.
    pub passenger_kind: Confidence,
    /// How the day and night split is known, where it differs from
    /// `trains_kind`.
    pub split_kind: Option<Confidence>,
    /// The traffic word another source gave, where the counts set it.
    pub traffic_conflict: Option<String>,
    pub speed_mph: f64,
    pub speed_kind: Confidence,
    pub operator: String,
    /// Where on the track the record was looked at, `(lat, lon)`: the place
    /// a second source is asked about. Not stored.
    pub probe: (f64, f64),
    /// A second source that says no trains run, for example
    /// `osm_way_14102655_railway_disused`. Stored in the line string.
    pub conflict: Option<String>,
    /// The track: the line's operator and name, or its segment. Not stored.
    pub track: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CrossingOut {
    pub at_mi: f64,
    pub id: String,
    pub warning: &'static str,
    pub horn: &'static str,
    pub angle_deg: f64,
    pub line: LineOut,
    pub road: String,
    /// How the road matched: "ref US-77", "name N 9TH ST".
    pub matched: String,
    /// The record lies by the other carriageway of a divided road: its
    /// track crosses this one 60 to 150 m from it. Kept only where the
    /// record blocks the other carriageway and OpenStreetMap has a level
    /// crossing on this one (`rail-layer`, [`CARRIAGEWAY_LEVEL_M`]). Not
    /// stored.
    pub other_carriageway: bool,
    /// Every OpenStreetMap way the leg follows at the record is one-way:
    /// the map shows the road divided here. The other carriageway's rule
    /// needs it (director, 2026-12-30). Not stored.
    pub divided: bool,
    /// A reason the crossing is kept but must never block, such as
    /// `motorway_at_grade`: screened at load like a line's conflict.
    pub conflict: Option<String>,
    /// A weak road match the map must confirm (`weak.rs`). Not stored.
    pub weak: Option<super::weak::Weak>,
    /// For the other carriageway: where this one crosses the record's
    /// track, and this carriageway's line through it, `(lat, lon)`.
    /// Not stored.
    pub cross_at: (f64, f64),
    pub near_road: Vec<(f64, f64)>,
    /// The leg's mile at each point of `near_road`.
    pub near_road_mi: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SeparationOut {
    pub at_mi: f64,
    /// The record's id; a derived one is `d:` (from the track's bridge or
    /// tunnel) and the segment's id.
    pub id: String,
    pub rail_over: bool,
    /// Read from a record, derived from a bridge or tunnel, or assumed.
    pub kind: Confidence,
    pub angle_deg: f64,
    pub line: LineOut,
    /// Whether the record's road is the leg's road.
    pub road: RoadFit,
    /// How far the record lies from the leg's line.
    pub off_m: f64,
}

/// Whether a separation record is about the leg's road.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoadFit {
    /// It names the leg's road.
    Leg,
    /// It names a road, and not the leg's.
    Other,
    /// It names no road, or the record is derived.
    Unnamed,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SideOut {
    pub at_mi: f64,
    pub id: String,
    pub warning: &'static str,
    pub horn: &'static str,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BesideOut {
    pub from_mi: f64,
    pub to_mi: f64,
    /// The track is on the left heading from the leg's `from` city.
    pub left: bool,
    pub offset_ft: f64,
    pub line: LineOut,
    pub side_crossings: Vec<SideOut>,
}

/// A record near the road, and what the rule made of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub id: String,
    pub at_mi: f64,
    pub off_m: f64,
    pub position: &'static str,
    pub road: String,
    pub verdict: &'static str,
    pub reason: String,
}

/// A place where the lines cross and no record says how.
#[derive(Debug, Clone, PartialEq)]
pub struct Unexplained {
    pub at_mi: f64,
    pub segment: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LegRail {
    pub crossings: Vec<CrossingOut>,
    pub separations: Vec<SeparationOut>,
    pub beside: Vec<BesideOut>,
    pub rows: Vec<Row>,
    pub unexplained: Vec<Unexplained>,
}

impl LegRail {
    pub fn is_empty(&self) -> bool {
        self.crossings.is_empty() && self.separations.is_empty() && self.beside.is_empty()
    }

    /// `(assumed, all)` stored values: each line's traffic, count and speed,
    /// and each separation's which-is-on-top.
    pub fn assumed_values(&self) -> (usize, usize) {
        let lines = self
            .crossings
            .iter()
            .map(|c| &c.line)
            .chain(self.separations.iter().map(|s| &s.line))
            .chain(self.beside.iter().map(|b| &b.line));
        let (mut a, mut n) = (0, 0);
        for l in lines {
            n += 3;
            a += usize::from(l.trains_kind == Confidence::Assumed)
                + usize::from(l.speed_kind == Confidence::Assumed)
                + usize::from(l.traffic_kind == Confidence::Assumed);
        }
        for s in &self.separations {
            n += 1;
            a += usize::from(s.kind == Confidence::Assumed);
        }
        (a, n)
    }
}

/// The export filed for lookups along a road.
pub struct Index<'a> {
    pub export: &'a Export,
    grid: Grid,
    pub(super) by_segment: HashMap<&'a str, Vec<usize>>,
}

impl<'a> Index<'a> {
    pub fn new(export: &'a Export) -> Self {
        let mut grid = Grid::new(0.01);
        for (i, s) in export.segments.iter().enumerate() {
            let pts: Vec<(f64, f64)> = s.line.iter().map(|p| (p[0], p[1])).collect();
            grid.insert_line(&pts, i as u32);
        }
        let mut by_segment: HashMap<&str, Vec<usize>> = HashMap::new();
        for (i, c) in export.crossings.iter().enumerate() {
            by_segment.entry(c.segment.as_str()).or_default().push(i);
        }
        Self {
            export,
            grid,
            by_segment,
        }
    }
}

pub fn warning_of(c: &Crossing) -> &'static str {
    let has = |w: &str| c.warning.iter().any(|x| x == w);
    if has("gates") {
        "gates"
    } else if has("lights") || has("bell") {
        "lights"
    } else {
        "passive"
    }
}

pub fn horn_of(c: &Crossing) -> &'static str {
    match c.horn.as_deref() {
        Some("sounded") => "sounded",
        Some("quiet_zone") => "quiet_zone",
        _ => "unknown",
    }
}

/// Transport Canada's inventory has no whistle field. Trains sound the
/// horn at a public crossing unless a whistle cessation is in force, so it
/// is ASSUMED sounded, and [`tc_note`] says so.
fn tc_horn(c: &Crossing) -> &'static str {
    match horn_of(c) {
        "unknown" if c.id.starts_with("tc:") => "sounded",
        h => h,
    }
}

/// What a Transport Canada crossing's record rests on, after the match.
fn tc_note(c: &Crossing, matched: String) -> String {
    if !c.id.starts_with("tc:") {
        return matched;
    }
    format!(
        "{matched}; Transport Canada Grade Crossings Inventory, {} (read); horn assumed \
         sounded; trains a day split evenly between day and night (assumed)",
        super::tc::RELEASE.replace('-', " ")
    )
}

fn road_text(c: &Crossing) -> String {
    let r = c.road.reference.clone().unwrap_or_default();
    let n = c.road.name.clone().unwrap_or_default();
    match (r.trim().is_empty(), n.trim().is_empty()) {
        (false, false) => format!("{} / {}", r.trim(), n.trim()),
        (false, true) => r.trim().to_string(),
        _ => n.trim().to_string(),
    }
}

/// One place where a segment's line crosses the road's.
#[derive(Debug, Clone)]
struct Inter {
    seg: usize,
    /// Metres along the segment's line.
    seg_m: f64,
    at_mi: f64,
    xy: (f64, f64),
    angle: f64,
    explained: bool,
}

/// The road projected once.
pub(super) struct Road<'r> {
    pub(super) route: &'r Route,
    pub(super) plane: Plane,
    pub(super) xy: Vec<(f64, f64)>,
}

impl Road<'_> {
    fn mile_at(&self, piece: usize, t: f64) -> f64 {
        let c = &self.route.cum_mi;
        c[piece] + t * (c[piece + 1] - c[piece])
    }

    /// `(distance m, mile, piece)` of the nearest point of the road.
    pub(super) fn project(&self, p: (f64, f64)) -> (f64, f64, usize) {
        let (d, i, t, _) = nearest_on(&self.xy, p);
        let mile = if self.xy.len() < 2 {
            0.0
        } else {
            self.mile_at(i, t)
        };
        (d, mile, i)
    }
}

fn seg_xy(plane: &Plane, s: &Segment) -> Vec<(f64, f64)> {
    s.line.iter().map(|p| plane.xy(p[0], p[1])).collect()
}

/// Match one leg's road against the export. `road_at` says which road the
/// leg drives at a mile.
pub fn match_leg(index: &Index, route: &Route, road_at: &dyn Fn(f64) -> RoadAt) -> LegRail {
    let mut out = LegRail::default();
    if route.points.len() < 2 {
        return out;
    }
    let plane = Plane::around(&route.points);
    let road = Road {
        route,
        plane,
        xy: route.points.iter().map(|p| plane.xy(p.0, p.1)).collect(),
    };
    let export = index.export;
    let cands = index.grid.along(&route.points, 1);
    let seg_lines: HashMap<usize, Vec<(f64, f64)>> = cands
        .iter()
        .map(|&i| (i as usize, seg_xy(&plane, &export.segments[i as usize])))
        .collect();

    // Every place a train-carrying line crosses the road.
    let mut inters: Vec<Inter> = Vec::new();
    for (&si, line) in &seg_lines {
        if !export.segments[si].traffic.carries_trains() {
            continue;
        }
        let mut seg_m = 0.0;
        for j in 1..line.len() {
            let (c, d) = (line[j - 1], line[j]);
            let piece_m = dist(c, d);
            let (minx, maxx) = (c.0.min(d.0) - 1.0, c.0.max(d.0) + 1.0);
            let (miny, maxy) = (c.1.min(d.1) - 1.0, c.1.max(d.1) + 1.0);
            for i in 1..road.xy.len() {
                let (a, b) = (road.xy[i - 1], road.xy[i]);
                if a.0.max(b.0) < minx
                    || a.0.min(b.0) > maxx
                    || a.1.max(b.1) < miny
                    || a.1.min(b.1) > maxy
                {
                    continue;
                }
                if let Some((t, u)) = seg_intersect(a, b, c, d) {
                    inters.push(Inter {
                        seg: si,
                        seg_m: seg_m + u * piece_m,
                        at_mi: road.mile_at(i - 1, t),
                        xy: (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1)),
                        angle: crossing_angle(heading(a, b), heading(c, d)),
                        explained: false,
                    });
                }
            }
            seg_m += piece_m;
        }
    }
    inters.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi));

    // Every crossing record on a nearby segment.
    let mut own: Vec<(usize, f64)> = Vec::new(); // (crossing, mile) attached as the leg's
    for &si in &cands {
        let seg = &export.segments[si as usize];
        let Some(list) = index.by_segment.get(seg.id.as_str()) else {
            continue;
        };
        for &ci in list {
            let c = &export.crossings[ci];
            let p = plane.xy(c.lat, c.lon);
            let (off_m, mile, _) = road.project(p);
            let near = off_m <= TABLE_NEAR_M;
            let row = |verdict: &'static str, reason: String, at_mi: f64| Row {
                id: c.id.clone(),
                at_mi,
                off_m,
                position: c.position.name(),
                road: road_text(c),
                verdict,
                reason,
            };
            // A federal row on a heritage track is kept with no trains and
            // the source named, like one on a disused track.
            let heritage_row = seg.heritage.is_some() && !c.id.starts_with("ov");
            if !seg.traffic.carries_trains() && !heritage_row {
                if near {
                    out.rows.push(row(
                        "left off",
                        format!("line is {}", seg.traffic.name()),
                        mile,
                    ));
                }
                continue;
            }
            let is_separation = matches!(c.position, Position::RailOver | Position::RailUnder);
            // A Transport Canada row writes "Hwy 6 & 16" for two highways.
            let canadian = c.id.starts_with("tc:");
            let cdot = (c.region == "US-CO").then(|| {
                super::roads::cdot_segment_ref(c.road.reference.as_deref().unwrap_or_default())
            });
            let (r_ref, r_name) = (
                cdot.as_deref()
                    .unwrap_or(c.road.reference.as_deref().unwrap_or_default()),
                c.road.name.as_deref().unwrap_or_default(),
            );
            let fit = if !is_separation {
                RoadFit::Unnamed
            } else if road_matches_ways(&road_at(mile), &c.road.osm_ways, r_ref, r_name, canadian)
                .matched()
            {
                RoadFit::Leg
            } else if r_ref.trim().is_empty() && super::roads::is_placeholder(r_name) {
                RoadFit::Unnamed
            } else {
                RoadFit::Other
            };
            // An at-grade record by the other carriageway of a divided road
            // is looked at up to the named-separation reach too, and kept
            // only on the conditions of [`CrossingOut::other_carriageway`].
            let at_grade = c.position == Position::AtGrade;
            let tol = if fit == RoadFit::Leg || at_grade {
                NAMED_SEPARATION_M
            } else {
                CROSS_TOL_M
            };
            // The segment's own crossing of the road nearest the record; if
            // it has none in reach, the same named line's, since a track is
            // split into segments where roads meet it and the leg's line can
            // lie off the real road.
            let own_hit = inters
                .iter()
                .filter(|it| it.seg == si as usize)
                .map(|it| dist(it.xy, p))
                .min_by(f64::total_cmp)
                .is_some_and(|d| d <= tol);
            let same_line = |other: usize| {
                let o = &export.segments[other];
                other == si as usize
                    || (!own_hit
                        && seg.name.as_deref().is_some_and(|n| !n.is_empty())
                        && o.name == seg.name
                        && o.operator == seg.operator)
            };
            let hit = inters
                .iter_mut()
                .filter(|it| same_line(it.seg))
                .map(|it| (dist(it.xy, p), it))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let far_m = |d: f64| at_grade && d > CROSS_TOL_M;
            // With no crossing of the road in reach, a federal row at grade
            // is placed by the map's own level crossing paired with it: an
            // OpenStreetMap node within NODE_AT_RECORD_M of the row and
            // ON_CARRIAGEWAY_M of the leg's line. The track is drawn off,
            // not the road.
            let mut node_inter = Inter {
                seg: si as usize,
                seg_m: 0.0,
                at_mi: 0.0,
                xy: (0.0, 0.0),
                angle: 90.0,
                explained: false,
            };
            let mut node_note: Option<String> = None;
            let found = match hit.filter(|(d, _)| *d <= tol) {
                Some(h) => Some(h),
                None => node_place(c, export, &road, &plane, p).map(|(inter, note)| {
                    node_inter = inter;
                    node_note = Some(note);
                    (0.0, &mut node_inter)
                }),
            };
            let Some((hit_m, hit)) = found else {
                // A national inventory row at grade whose federal track
                // never reaches the leg's line: the map's test may still
                // place it, by the map's own track (director, 2026-12-30).
                let (off_m, at_mi, i) = road.project(p);
                if at_grade
                    && c.may_block
                    && c.access == Access::Public
                    && c.purpose.as_deref() != Some("pedestrian")
                    && super::osm_state::needs_level_node(&c.id)
                    && off_m <= super::weak::MAP_ROW_NODE_M + super::osm_state::ON_CARRIAGEWAY_M
                {
                    let mi = &road.route.cum_mi;
                    let here = mi[i.min(mi.len() - 1)];
                    let lo = (0..=i).rev().find(|&k| here - mi[k] > 0.25).unwrap_or(0);
                    let hi = (i..mi.len())
                        .find(|&k| mi[k] - here > 0.25)
                        .map_or(road.xy.len(), |k| k + 1);
                    let span = lo..hi.max(i + 3).min(road.xy.len());
                    let mut line = line_facts(seg, Some(c));
                    line.probe = (c.lat, c.lon);
                    out.rows.push(row(
                        "crossing",
                        "its federal track does not reach the leg's line; the map is asked".into(),
                        at_mi,
                    ));
                    out.crossings.push(CrossingOut {
                        at_mi,
                        id: c.id.clone(),
                        warning: warning_of(c),
                        horn: tc_horn(c),
                        angle_deg: 90.0,
                        line,
                        road: road_text(c),
                        matched: tc_note(
                            c,
                            format!(
                                "no federal track crossing: the row's road is {}",
                                road_text(c)
                            ),
                        ),
                        other_carriageway: false,
                        divided: road_at(at_mi).oneway,
                        conflict: None,
                        weak: Some(super::weak::Weak {
                            kind: "by_map",
                            parent: None,
                            row_ref: r_ref.to_string(),
                            row_name: r_name.to_string(),
                            placed_by_node: true,
                        }),
                        cross_at: (c.lat, c.lon),
                        near_road: span
                            .clone()
                            .map(|k| plane.latlon(road.xy[k].0, road.xy[k].1))
                            .collect(),
                        near_road_mi: span.map(|k| road.route.cum_mi[k]).collect(),
                    });
                    continue;
                }
                if near {
                    let tol = if at_grade { CROSS_TOL_M } else { tol };
                    out.rows.push(row(
                        "left off",
                        format!("its track does not cross the road within {tol:.0} m"),
                        mile,
                    ));
                }
                continue;
            };
            let other_carriageway = far_m(hit_m);
            let left_far = |out: &mut LegRail| {
                if near {
                    out.rows.push(row(
                        "left off",
                        format!("its track does not cross the road within {CROSS_TOL_M:.0} m"),
                        mile,
                    ));
                }
            };
            if other_carriageway && (!c.may_block || c.access != Access::Public) {
                left_far(&mut out);
                continue;
            }
            // A far record explains the place only once it is kept.
            if !other_carriageway {
                hit.explained = true;
            }
            let (at_mi, angle) = (hit.at_mi, hit.angle);
            let mut line = line_facts(seg, Some(c));
            // Where a second source is asked: the record, or for the other
            // carriageway the place this one crosses the track.
            line.probe = (c.lat, c.lon);
            let cross_at = plane.latlon(hit.xy.0, hit.xy.1);
            let hit_xy = hit.xy;
            match c.position {
                Position::AtGrade => {
                    if !c.may_block {
                        let suspect = c.note.as_deref().filter(|n| n.contains("suspect"));
                        let mine = road_matches_ways(
                            &road_at(at_mi),
                            &c.road.osm_ways,
                            r_ref,
                            r_name,
                            canadian,
                        );
                        out.rows.push(match suspect {
                            Some(n) => row("conflict", n.to_string(), at_mi),
                            // The map's level crossing alone never blocks:
                            // a second source must say at grade.
                            None if mine.matched() => row(
                                "left off",
                                format!(
                                    "the map's level crossing is on the leg's road ({}), and \
                                     no federal or Transport Canada row says at grade here",
                                    mine.describe()
                                ),
                                at_mi,
                            ),
                            None => row(
                                "left off",
                                "the map's level crossing is on another road, or names its \
                                 road only by name"
                                    .into(),
                                at_mi,
                            ),
                        });
                        continue;
                    }
                    if c.access != Access::Public {
                        out.rows
                            .push(row("left off", "private crossing".into(), at_mi));
                        continue;
                    }
                    if c.purpose.as_deref() == Some("pedestrian") {
                        out.rows
                            .push(row("left off", "path for people on foot".into(), at_mi));
                        continue;
                    }
                    let here = road_at(at_mi);
                    let mut fed =
                        road_matches_ways(&here, &c.road.osm_ways, r_ref, r_name, canadian);
                    // Not a text match (director, 2026-12-30): a variant of
                    // the leg's route, or a name the leg carries here only
                    // through the slack across a gap in its way list.
                    let mut text_doubt: Option<String> = None;
                    if super::weak::by_slack(&fed, &here) {
                        text_doubt = Some(format!(
                            "{} reaches this mile only across a gap in the leg's way list",
                            fed.describe()
                        ));
                        fed = RoadMatch::No;
                    } else if !fed.matched() {
                        if let Some(p) = super::weak::variant_of(&here, r_ref, r_name, canadian) {
                            text_doubt = Some(format!("the row names a variant of {p}"));
                        }
                    }
                    // The map's own level crossing for this row, where one
                    // is linked: its ways settle the road, and a pair that
                    // names different roads blocks nothing.
                    let map = c.map.as_ref().filter(|m| m.names_road()).map(|m| {
                        let mm = road_matches_ways(
                            &here,
                            &m.road.osm_ways,
                            m.road.reference.as_deref().unwrap_or_default(),
                            m.road.name.as_deref().unwrap_or_default(),
                            canadian,
                        );
                        (m.id.as_str(), mm)
                    });
                    if let Some((map_id, mm)) = &map {
                        if mm.matched() != fed.matched() {
                            if !other_carriageway || near {
                                out.rows.push(row(
                                    "conflict",
                                    format!(
                                        "conflict: the federal row and the map's level crossing \
                                         {map_id} disagree on the road (federal {}, map {}); \
                                         nothing blocks here",
                                        fed.describe(),
                                        mm.describe()
                                    ),
                                    at_mi,
                                ));
                            }
                            continue;
                        }
                    }
                    let m = match &map {
                        Some((map_id, mm)) if mm.matched() => RoadMatch::Pair(format!(
                            "{}, and the map's level crossing {map_id} by {}",
                            fed.describe(),
                            mm.describe()
                        )),
                        _ => fed,
                    };
                    if !m.matched() && other_carriageway {
                        left_far(&mut out);
                        continue;
                    }
                    // A national inventory row the text does not place on
                    // the leg's road is kept for the map's test
                    // (`weak.rs`), which settles it after the reading.
                    let by_map = !m.matched() && super::osm_state::needs_level_node(&c.id);
                    if !m.matched() && !by_map {
                        let theirs: Vec<String> = here.refs.iter().map(|r| r.to_string()).collect();
                        out.rows.push(row(
                            "left off",
                            format!("on another road; the leg is on {}", theirs.join(", ")),
                            at_mi,
                        ));
                        continue;
                    }
                    let theirs: Vec<String> = here.refs.iter().map(|r| r.to_string()).collect();
                    let m = if by_map {
                        RoadMatch::Pair(format!(
                            "no text: the row's road is {}{}, the leg is on {}",
                            road_text(c),
                            text_doubt
                                .as_deref()
                                .map_or(String::new(), |d| format!(" ({d})")),
                            theirs.join(", ")
                        ))
                    } else {
                        m
                    };
                    let weak = by_map.then(|| super::weak::Weak {
                        kind: "by_map",
                        parent: None,
                        row_ref: r_ref.to_string(),
                        row_name: r_name.to_string(),
                        placed_by_node: false,
                    });
                    let reason = if other_carriageway {
                        format!(
                            "road matched by {}; by the other carriageway, its track crosses \
                             this one {hit_m:.0} m from it",
                            m.describe()
                        )
                    } else {
                        format!("road matched by {}", m.describe())
                    };
                    let reason = match &node_note {
                        Some(n) => format!("{reason}; {n}"),
                        None => reason,
                    };
                    out.rows.push(row("crossing", reason.clone(), at_mi));
                    // The road's piece through the crossing and one either
                    // side: the archive's points can lie further apart than
                    // the reach.
                    let near_span = if other_carriageway || by_map {
                        // The leg's line within a quarter mile of where it
                        // meets the record's track, a point beyond each end.
                        let i = road.project(hit_xy).2;
                        let mi = &road.route.cum_mi;
                        let here = mi[i.min(mi.len() - 1)];
                        let lo = (0..=i).rev().find(|&k| here - mi[k] > 0.25).unwrap_or(0);
                        let hi = (i..mi.len())
                            .find(|&k| mi[k] - here > 0.25)
                            .map_or(road.xy.len(), |k| k + 1);
                        lo..hi.max(i + 3).min(road.xy.len())
                    } else {
                        0..0
                    };
                    own.push((ci, at_mi));
                    out.crossings.push(CrossingOut {
                        at_mi,
                        id: c.id.clone(),
                        warning: warning_of(c),
                        horn: tc_horn(c),
                        angle_deg: (angle * 10.0).round() / 10.0,
                        line,
                        road: road_text(c),
                        matched: tc_note(
                            c,
                            match &node_note {
                                Some(n) => format!("{}; {n}", m.describe()),
                                None => m.describe(),
                            },
                        ),
                        other_carriageway,
                        divided: road_at(at_mi).oneway,
                        conflict: None,
                        weak,
                        cross_at,
                        near_road: near_span
                            .clone()
                            .map(|i| plane.latlon(road.xy[i].0, road.xy[i].1))
                            .collect(),
                        near_road_mi: near_span.map(|i| road.route.cum_mi[i]).collect(),
                    });
                }
                Position::RailOver | Position::RailUnder => {
                    let rail_over = c.position == Position::RailOver;
                    out.rows
                        .push(row("separation", c.note.clone().unwrap_or_default(), at_mi));
                    out.separations.push(SeparationOut {
                        at_mi,
                        id: c.id.clone(),
                        rail_over,
                        kind: c.confidence,
                        angle_deg: (angle * 10.0).round() / 10.0,
                        line,
                        road: fit,
                        off_m,
                    });
                }
            }
        }
    }
    // Parallel tracks crossed at one place are one explained crossing.
    let explained_at: Vec<(f64, f64)> = inters
        .iter()
        .filter(|i| i.explained)
        .map(|i| i.xy)
        .collect();
    for it in inters.iter_mut().filter(|i| !i.explained) {
        if explained_at.iter().any(|&p| dist(p, it.xy) <= CROSS_TOL_M) {
            it.explained = true;
        }
    }
    let mut last: Option<f64> = None;
    for it in inters.iter().filter(|i| !i.explained) {
        if last.is_some_and(|m| it.at_mi - m < SAME_PLACE_MI) {
            continue;
        }
        last = Some(it.at_mi);
        // Derived only from the track's own bridge or tunnel. With neither,
        // nothing says which is on top, and nothing is attached: the road-
        // over guess was wrong at 3 of 3 places checked in NJ/PA (director,
        // 2026-12-30).
        if export.derive_separations && structure_at(&export.segments[it.seg], it.seg_m).is_some() {
            let mut sep = derived_separation(&export.segments[it.seg], it);
            sep.line.probe = plane.latlon(it.xy.0, it.xy.1);
            out.separations.push(sep);
            out.rows.push(Row {
                id: out.separations[out.separations.len() - 1].id.clone(),
                at_mi: it.at_mi,
                off_m: 0.0,
                position: "derived",
                road: String::new(),
                verdict: "separation",
                reason: derived_reason(&export.segments[it.seg], it).into(),
            });
            continue;
        }
        let (lat, lon) = plane.latlon(it.xy.0, it.xy.1);
        out.unexplained.push(Unexplained {
            at_mi: it.at_mi,
            segment: export.segments[it.seg].id.clone(),
            lat,
            lon,
        });
    }

    super::settle::resolve_same_place(&mut out);
    out.beside = super::beside::beside(index, &road, &seg_lines, &own);
    out.crossings.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi));
    out.separations.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi));
    out.rows
        .sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi).then(a.id.cmp(&b.id)));
    out
}

/// The track's structure at a crossing of the lines: `Some(true)` on a
/// bridge, `Some(false)` in a tunnel.
fn structure_at(seg: &Segment, at_m: f64) -> Option<bool> {
    seg.structures
        .iter()
        .find(|st| at_m >= st.from_m - CROSS_TOL_M / 2.0 && at_m <= st.to_m + CROSS_TOL_M / 2.0)
        .map(|st| st.kind == "bridge")
}

/// A separation from the track's bridge or tunnel at the place.
fn derived_separation(seg: &Segment, it: &Inter) -> SeparationOut {
    let on = structure_at(seg, it.seg_m);
    SeparationOut {
        at_mi: it.at_mi,
        id: format!("d:{}", seg.id),
        rail_over: on == Some(true),
        kind: Confidence::Derived,
        angle_deg: (it.angle * 10.0).round() / 10.0,
        line: line_facts(seg, None),
        road: RoadFit::Unnamed,
        off_m: 0.0,
    }
}

fn derived_reason(seg: &Segment, it: &Inter) -> &'static str {
    match structure_at(seg, it.seg_m) {
        Some(true) => "derived: no level crossing here, and the track is on a bridge",
        _ => "derived: no level crossing here, and the track is in a tunnel",
    }
}

/// A line's identity across its short pieces: operator and line name.
/// Where the map's level crossing paired with a federal row at grade
/// places it on the leg, when the row's track meets the leg nowhere near:
/// the node, an OpenStreetMap level crossing, must lie within
/// [`super::osm_state::ON_CARRIAGEWAY_M`] of the leg's line and
/// [`super::osm_state::NODE_AT_RECORD_M`] of the row. Returns the place and
/// how it was found.
fn node_place(
    c: &Crossing,
    export: &Export,
    road: &Road,
    plane: &Plane,
    rec: (f64, f64),
) -> Option<(Inter, String)> {
    use super::osm_state::{NODE_AT_RECORD_M, ON_CARRIAGEWAY_M};
    if c.position != Position::AtGrade || c.id.starts_with("ov") {
        return None;
    }
    let m = c.map.as_ref()?;
    let node = m.osm_node?;
    let xy = plane.xy(m.at.0, m.at.1);
    let from_rec = dist(xy, rec);
    let (on, _, _) = road.project(xy);
    if on > ON_CARRIAGEWAY_M || from_rec > NODE_AT_RECORD_M || road.xy.len() < 2 {
        return None;
    }
    // Nearness is never enough (director, 2026-12-30): the leg's own line
    // must cross the map's track, the way the node sits on, and the node
    // must explain that crossing by the line's offset and the angle. A leg that ends or
    // turns away short of the track gets nothing.
    let track = seg_xy(
        plane,
        &export.segments[*export.segment_index.get(&m.segment)?],
    );
    use super::osm_state::{node_fit_m, NODE_FIT_TOL_M};
    let hit = road_crossings(road, &track)
        .into_iter()
        .map(|it| (dist(it.xy, xy), it))
        .min_by(|a, b| {
            node_fit_m(on, a.0, a.1.angle)
                .abs()
                .total_cmp(&node_fit_m(on, b.0, b.1.angle).abs())
        })?;
    let (from_node, mut inter) = hit;
    let angle = inter.angle;
    super::osm_state::trace_node("locomotive", &c.id, on, from_node, angle);
    if node_fit_m(on, from_node, angle).abs() > NODE_FIT_TOL_M {
        return None;
    }
    // The stop is the node's own place on the leg's line.
    inter.at_mi = road.project(xy).1;
    Some((
        inter,
        format!(
            "position derived from the map's level crossing (OpenStreetMap node {node}) \
             {from_rec:.0} m from the record and {on:.0} m from the leg's line: the leg's \
             line crosses the map's track {from_node:.0} m from the node, at {angle:.0} \
             degrees, since the federal track is drawn off here"
        ),
    ))
}

/// Every place the road's line crosses this track line.
fn road_crossings(road: &Road, line: &[(f64, f64)]) -> Vec<Inter> {
    let mut out = Vec::new();
    for j in 1..line.len() {
        let (c, d) = (line[j - 1], line[j]);
        for i in 1..road.xy.len() {
            let (a, b) = (road.xy[i - 1], road.xy[i]);
            // The leg must go on past the track: a crossing at its very
            // end is no crossing.
            let ends =
                |t: f64| (i == 1 && t <= 1e-6) || (i == road.xy.len() - 1 && t >= 1.0 - 1e-6);
            if let Some((t, _)) = seg_intersect(a, b, c, d).filter(|(t, _)| !ends(*t)) {
                out.push(Inter {
                    seg: 0,
                    seg_m: 0.0,
                    at_mi: road.mile_at(i - 1, t),
                    xy: (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1)),
                    angle: crossing_angle(heading(a, b), heading(c, d)),
                    explained: false,
                });
            }
        }
    }
    out
}

pub(super) fn line_key(s: &Segment) -> String {
    match (&s.operator, &s.name) {
        (Some(o), Some(n)) if !n.is_empty() => format!("{o}|{n}"),
        _ => s.id.clone(),
    }
}
