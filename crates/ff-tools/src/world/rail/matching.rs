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
//! Locomotive's export): then the place is a separation, derived. The
//! track's bridge part says the track is over; its tunnel part says it is
//! under; with neither, the road is assumed to bridge the track.

use std::collections::HashMap;

use super::export::{Access, Confidence, Crossing, Export, Position, Segment, Usage};
use super::geom::{crossing_angle, dist, heading, nearest_on, seg_intersect, Plane};
use super::roads::{road_matches_in, RoadAt};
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
const PARALLEL_MAX_DEG: f64 = 30.0;
/// How far apart the beside test samples the road.
const SAMPLE_MI: f64 = 0.05;
/// A record this close to the road goes in the table even when it is left
/// off, so a reader can see what was near and why it was not taken.
const TABLE_NEAR_M: f64 = 100.0;
/// Two attached records closer than this along the leg are one place.
pub const SAME_PLACE_MI: f64 = 0.03;
/// How far from the road a side crossing may lie and still count as on
/// the track beside it.
const SIDE_CROSSING_MAX_M: f64 = 1_000.0;
/// Tracks this close together beside the road are one line: an export that
/// keeps each track as its own segment (Locomotive's) is joined back into
/// one stretch. ASSUMED from track spacing: running tracks are about 4 to
/// 5 m apart between centres, so 25 m holds a four-track main.
const TRACK_GROUP_M: f64 = 25.0;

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
    /// tunnel) or `a:` (which is on top assumed) and the segment's id.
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
    by_segment: HashMap<&'a str, Vec<usize>>,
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

fn kmh_to_mph(kmh: f64) -> f64 {
    // Timetable speeds are whole miles an hour; the export carries km/h.
    (kmh / 1.609_344).round()
}

/// A line's facts, from the crossing's own counts where it has them.
pub fn line_facts(seg: &Segment, at: Option<&Crossing>) -> LineOut {
    let (dd, dn, dmph) = usage_default(seg.usage);
    let counts = at
        .and_then(|c| c.trains_per_day.as_ref())
        .filter(|t| t.day.is_some() || t.night.is_some())
        .or(seg
            .trains_per_day
            .as_ref()
            .filter(|t| t.day.is_some() || t.night.is_some()));
    let (day, night, trains_kind) = match counts {
        Some(t) => (t.day.unwrap_or(0.0), t.night.unwrap_or(0.0), t.kind),
        None => (dd, dn, Confidence::Assumed),
    };
    let speed = at
        .and_then(|c| c.max_speed_kmh)
        .filter(|v| *v > 0.0)
        .map(|v| (v, Confidence::Read))
        .or(seg
            .max_speed_kmh
            .as_ref()
            .and_then(|s| s.freight.or(s.passenger))
            .filter(|v| *v > 0.0)
            .map(|v| (v, seg.confidence)));
    let (speed_mph, speed_kind) = match speed {
        Some((kmh, k)) => (kmh_to_mph(kmh), k),
        None => (dmph, Confidence::Assumed),
    };
    LineOut {
        track: line_key(seg),
        segment: seg.id.clone(),
        traffic: seg.traffic.name(),
        traffic_kind: seg.traffic_kind,
        traffic_confidence: seg.traffic_confidence.clone(),
        tracks: at
            .and_then(|c| c.main_tracks)
            .filter(|&t| t > 0)
            .unwrap_or(seg.tracks.max(1)),
        day,
        night,
        trains_kind,
        speed_mph,
        speed_kind,
        operator: seg.operator.clone().unwrap_or_default(),
        probe: (0.0, 0.0),
        conflict: None,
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
struct Road<'r> {
    route: &'r Route,
    plane: Plane,
    xy: Vec<(f64, f64)>,
}

impl Road<'_> {
    fn mile_at(&self, piece: usize, t: f64) -> f64 {
        let c = &self.route.cum_mi;
        c[piece] + t * (c[piece + 1] - c[piece])
    }

    /// `(distance m, mile, piece)` of the nearest point of the road.
    fn project(&self, p: (f64, f64)) -> (f64, f64, usize) {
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
            if !seg.traffic.carries_trains() {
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
            let (r_ref, r_name) = (
                c.road.reference.as_deref().unwrap_or_default(),
                c.road.name.as_deref().unwrap_or_default(),
            );
            let fit = if !is_separation {
                RoadFit::Unnamed
            } else if road_matches_in(&road_at(mile), r_ref, r_name, canadian).matched() {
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
            // The segment's own crossing of the road nearest the record.
            let hit = inters
                .iter_mut()
                .filter(|it| it.seg == si as usize)
                .map(|it| (dist(it.xy, p), it))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let far_m = |d: f64| at_grade && d > CROSS_TOL_M;
            let Some((hit_m, hit)) = hit.filter(|(d, _)| *d <= tol) else {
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
                        out.rows.push(match suspect {
                            Some(n) => row("conflict", n.to_string(), at_mi),
                            None => row(
                                "left off",
                                "the export names its road only by name, and no federal \
                                 record names the leg's road here"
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
                    let m = road_matches_in(
                        &here,
                        c.road.reference.as_deref().unwrap_or_default(),
                        c.road.name.as_deref().unwrap_or_default(),
                        canadian,
                    );
                    if !m.matched() && other_carriageway {
                        left_far(&mut out);
                        continue;
                    }
                    if !m.matched() {
                        let theirs: Vec<String> = here.refs.iter().map(|r| r.to_string()).collect();
                        out.rows.push(row(
                            "left off",
                            format!("on another road; the leg is on {}", theirs.join(", ")),
                            at_mi,
                        ));
                        continue;
                    }
                    let reason = if other_carriageway {
                        format!(
                            "road matched by {}; by the other carriageway, its track crosses \
                             this one {hit_m:.0} m from it",
                            m.describe()
                        )
                    } else {
                        format!("road matched by {}", m.describe())
                    };
                    out.rows.push(row("crossing", reason, at_mi));
                    // The road's piece through the crossing and one either
                    // side: the archive's points can lie further apart than
                    // the reach.
                    let near_span = if other_carriageway {
                        let i = road.project(hit_xy).2;
                        i.saturating_sub(1)..(i + 3).min(road.xy.len())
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
                        matched: tc_note(c, m.describe()),
                        other_carriageway,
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
        if export.derive_separations {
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
    out.beside = beside(index, &road, &seg_lines, &own);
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

fn derived_separation(seg: &Segment, it: &Inter) -> SeparationOut {
    let on = structure_at(seg, it.seg_m);
    SeparationOut {
        at_mi: it.at_mi,
        id: format!("{}:{}", if on.is_some() { "d" } else { "a" }, seg.id),
        // With no bridge or tunnel on the track, the road bridges it.
        rail_over: on == Some(true),
        kind: if on.is_some() {
            Confidence::Derived
        } else {
            Confidence::Assumed
        },
        angle_deg: (it.angle * 10.0).round() / 10.0,
        line: line_facts(seg, None),
        road: RoadFit::Unnamed,
        off_m: 0.0,
    }
}

fn derived_reason(seg: &Segment, it: &Inter) -> &'static str {
    match structure_at(seg, it.seg_m) {
        Some(true) => "derived: no level crossing here, and the track is on a bridge",
        Some(false) => "derived: no level crossing here, and the track is in a tunnel",
        None => "derived: no level crossing here; the road is assumed to bridge the track",
    }
}

/// A line's identity across its short pieces: operator and line name.
fn line_key(s: &Segment) -> String {
    match (&s.operator, &s.name) {
        (Some(o), Some(n)) if !n.is_empty() => format!("{o}|{n}"),
        _ => s.id.clone(),
    }
}

fn median(v: &mut [f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// Stretches where a line with trains runs beside the road.
fn beside(
    index: &Index,
    road: &Road,
    seg_lines: &HashMap<usize, Vec<(f64, f64)>>,
    own: &[(usize, f64)],
) -> Vec<BesideOut> {
    let export = index.export;
    let total = road.route.total_mi();
    let usable: Vec<usize> = seg_lines
        .keys()
        .copied()
        .filter(|&i| {
            let s = &export.segments[i];
            s.traffic.carries_trains() && matches!(s.usage, Usage::Main | Usage::Branch)
        })
        .collect();
    if usable.is_empty() {
        return Vec::new();
    }
    // One sample: the nearest usable line, its distance and side.
    struct Hit {
        mile: f64,
        seg: usize,
        key: String,
        off: f64,
        left: bool,
        /// Parallel tracks within [`TRACK_GROUP_M`] of the nearest.
        tracks: u32,
        foot: (f64, f64),
    }
    let steps = (total / SAMPLE_MI).floor() as usize;
    let mut hits: Vec<Option<Hit>> = Vec::with_capacity(steps + 1);
    let mut piece = 0usize;
    for k in 0..=steps {
        let mile = k as f64 * SAMPLE_MI;
        let cum = &road.route.cum_mi;
        while piece + 2 < cum.len() && cum[piece + 1] < mile {
            piece += 1;
        }
        let (a, b) = (road.xy[piece], road.xy[piece + 1]);
        let span = cum[piece + 1] - cum[piece];
        let t = if span > 0.0 {
            ((mile - cum[piece]) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let p = (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1));
        let mut best: Option<(f64, usize, (f64, f64))> = None;
        let mut near: Vec<f64> = Vec::new();
        let road_heading = heading(a, b);
        for &si in &usable {
            let line = &seg_lines[&si];
            let (d, i, t, foot) = nearest_on(line, p);
            if d > BESIDE_MAX_M || line.len() < 2 {
                continue;
            }
            // Nearest at the line's very end means the track lies ahead or
            // behind, not beside.
            let at_end = (i == 0 && t <= 0.0) || (i + 2 == line.len() && t >= 1.0);
            if at_end && d > TRACK_GROUP_M {
                continue;
            }
            // Beside means running with the road, not across it.
            let angle = crossing_angle(road_heading, heading(line[i], line[i + 1]));
            if (PARALLEL_MAX_DEG..=180.0 - PARALLEL_MAX_DEG).contains(&angle) {
                continue;
            }
            near.push(d);
            if best.is_none_or(|(bd, _, _)| d < bd) {
                best = Some((d, si, foot));
            }
        }
        hits.push(best.map(|(off, seg, foot)| {
            // Two pieces of one track meet at the same distance: count a
            // track only where it is more than 2 m from the last.
            let mut ds: Vec<f64> = near
                .iter()
                .copied()
                .filter(|&d| d - off <= TRACK_GROUP_M)
                .collect();
            ds.sort_by(f64::total_cmp);
            let mut tracks = 0u32;
            let mut prev = f64::NEG_INFINITY;
            for d in ds {
                if d - prev > 2.0 {
                    tracks += 1;
                    prev = d;
                }
            }
            let dir = (b.0 - a.0, b.1 - a.1);
            let to = (foot.0 - p.0, foot.1 - p.1);
            Hit {
                mile,
                seg,
                key: line_key(&export.segments[seg]),
                off,
                left: dir.0 * to.1 - dir.1 * to.0 > 0.0,
                tracks,
                foot,
            }
        }));
    }
    // Runs of one line on one side; a two-sample gap is bridged. A sample
    // on another track of the same corridor (within TRACK_GROUP_M of the
    // last sample's distance) continues the run.
    let mut out = Vec::new();
    let mut k = 0;
    while k < hits.len() {
        let Some(h0) = &hits[k] else {
            k += 1;
            continue;
        };
        let left = h0.left;
        let mut keys: Vec<&str> = vec![h0.key.as_str()];
        let mut members: Vec<&Hit> = vec![h0];
        let mut last = k;
        let mut j = k + 1;
        while j < hits.len() && j - last <= 3 {
            if let Some(h) = &hits[j] {
                let prev = members[members.len() - 1];
                let same =
                    keys.contains(&h.key.as_str()) || (h.off - prev.off).abs() <= TRACK_GROUP_M;
                if same && h.left == left {
                    if !keys.contains(&h.key.as_str()) {
                        keys.push(h.key.as_str());
                    }
                    members.push(h);
                    last = j;
                }
            }
            j += 1;
        }
        k = last + 1;
        let from_mi = members[0].mile;
        let to_mi = members[members.len() - 1].mile;
        if to_mi - from_mi < BESIDE_MIN_MI {
            continue;
        }
        let mut offs: Vec<f64> = members.iter().map(|h| h.off).collect();
        let offset_m = median(&mut offs);
        let mut count: HashMap<usize, usize> = HashMap::new();
        for h in &members {
            *count.entry(h.seg).or_default() += 1;
        }
        let main_seg = count
            .iter()
            .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)))
            .map(|(s, _)| *s)
            .unwrap_or(members[0].seg);
        let seg = &export.segments[main_seg];
        let mut line = line_facts(seg, None);
        let mid = members[members.len() / 2].foot;
        line.probe = road.plane.latlon(mid.0, mid.1);
        let mut counted: Vec<f64> = members.iter().map(|h| f64::from(h.tracks)).collect();
        line.tracks = line.tracks.max(median(&mut counted) as u32);
        // Public crossings at grade on this line, level with the stretch.
        let mut sides: Vec<SideOut> = Vec::new();
        let mut segs_in_run: Vec<usize> = count.keys().copied().collect();
        segs_in_run.sort_unstable();
        for &si in seg_lines.keys() {
            if !keys.contains(&line_key(&export.segments[si]).as_str()) {
                continue;
            }
            let Some(list) = index.by_segment.get(export.segments[si].id.as_str()) else {
                continue;
            };
            for &ci in list {
                let c = &export.crossings[ci];
                if c.position != Position::AtGrade || c.access != Access::Public {
                    continue;
                }
                if own.iter().any(|(o, _)| *o == ci) {
                    continue;
                }
                let (off_m, mile, _) = road.project(road.plane.xy(c.lat, c.lon));
                if off_m > SIDE_CROSSING_MAX_M || mile < from_mi || mile > to_mi {
                    continue;
                }
                sides.push(SideOut {
                    at_mi: (mile * 100.0).round() / 100.0,
                    id: c.id.clone(),
                    warning: warning_of(c),
                    horn: horn_of(c),
                });
            }
        }
        sides.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi).then(a.id.cmp(&b.id)));
        sides.dedup_by(|a, b| a.id == b.id);
        out.push(BesideOut {
            from_mi: (from_mi * 100.0).round() / 100.0,
            to_mi: (to_mi * 100.0).round() / 100.0,
            left,
            offset_ft: (offset_m / 0.3048).round(),
            line,
            side_crossings: sides,
        });
    }
    out
}
