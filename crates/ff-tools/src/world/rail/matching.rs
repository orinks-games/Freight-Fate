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
//! record says how, nothing is attached and the place is listed.

use std::collections::HashMap;

use super::export::{Access, Confidence, Crossing, Export, Position, Segment, Usage};
use super::geom::{crossing_angle, dist, heading, nearest_on, seg_intersect, Plane};
use super::roads::{road_matches, RoadAt};
use crate::world::layers::{Grid, Route};

/// The leg's line is simplified to within 30 m and the track's to within
/// 10 m, so two lines that really cross meet within 40 m of the record's
/// point; 60 m leaves room for the inventory's own coordinate error.
pub const CROSS_TOL_M: f64 = 60.0;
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
const SAME_PLACE_MI: f64 = 0.03;
/// How far from the road a side crossing may lie and still count as on
/// the track beside it.
const SIDE_CROSSING_MAX_M: f64 = 1_000.0;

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
    pub tracks: u32,
    pub day: f64,
    pub night: f64,
    pub trains_kind: Confidence,
    pub speed_mph: f64,
    pub speed_kind: Confidence,
    pub operator: String,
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
    pub source: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SeparationOut {
    pub at_mi: f64,
    pub id: String,
    pub rail_over: bool,
    pub angle_deg: f64,
    pub line: LineOut,
    pub source: String,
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
    pub source: String,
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

    /// `(assumed, all)` stored values: each line's count and speed.
    pub fn assumed_values(&self) -> (usize, usize) {
        let lines = self
            .crossings
            .iter()
            .map(|c| &c.line)
            .chain(self.separations.iter().map(|s| &s.line))
            .chain(self.beside.iter().map(|b| &b.line));
        let (mut a, mut n) = (0, 0);
        for l in lines {
            n += 2;
            a += usize::from(l.trains_kind == Confidence::Assumed)
                + usize::from(l.speed_kind == Confidence::Assumed);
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
    (kmh / 1.609_344 * 10.0).round() / 10.0
}

/// A line's facts, from the crossing's own counts where it has them.
pub fn line_facts(seg: &Segment, at: Option<&Crossing>) -> LineOut {
    let (dd, dn, dmph) = usage_default(seg.usage);
    let counts = at
        .and_then(|c| c.trains_per_day.as_ref())
        .filter(|t| t.day.is_some() || t.night.is_some())
        .or(seg.trains_per_day.as_ref().filter(|t| t.day.is_some() || t.night.is_some()));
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
        segment: seg.id.clone(),
        traffic: seg.traffic.name(),
        tracks: at.and_then(|c| c.main_tracks).filter(|&t| t > 0).unwrap_or(seg.tracks.max(1)),
        day,
        night,
        trains_kind,
        speed_mph,
        speed_kind,
        operator: seg.operator.clone().unwrap_or_default(),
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
        let mile = if self.xy.len() < 2 { 0.0 } else { self.mile_at(i, t) };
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
        for j in 1..line.len() {
            let (c, d) = (line[j - 1], line[j]);
            let (minx, maxx) = (c.0.min(d.0) - 1.0, c.0.max(d.0) + 1.0);
            let (miny, maxy) = (c.1.min(d.1) - 1.0, c.1.max(d.1) + 1.0);
            for i in 1..road.xy.len() {
                let (a, b) = (road.xy[i - 1], road.xy[i]);
                if a.0.max(b.0) < minx || a.0.min(b.0) > maxx || a.1.max(b.1) < miny || a.1.min(b.1) > maxy {
                    continue;
                }
                if let Some((t, _)) = seg_intersect(a, b, c, d) {
                    inters.push(Inter {
                        seg: si,
                        at_mi: road.mile_at(i - 1, t),
                        xy: (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1)),
                        angle: crossing_angle(heading(a, b), heading(c, d)),
                        explained: false,
                    });
                }
            }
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
                    out.rows.push(row("left off", format!("line is {}", seg.traffic.name()), mile));
                }
                continue;
            }
            // The segment's own crossing of the road nearest the record.
            let hit = inters
                .iter_mut()
                .filter(|it| it.seg == si as usize)
                .map(|it| (dist(it.xy, p), it))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let Some((d, hit)) = hit.filter(|(d, _)| *d <= CROSS_TOL_M) else {
                if near {
                    out.rows.push(row(
                        "left off",
                        "its track does not cross the road within 60 m".into(),
                        mile,
                    ));
                }
                continue;
            };
            hit.explained = true;
            let (at_mi, angle) = (hit.at_mi, hit.angle);
            let line = line_facts(seg, Some(c));
            match c.position {
                Position::AtGrade => {
                    if c.access != Access::Public {
                        out.rows.push(row("left off", "private crossing".into(), at_mi));
                        continue;
                    }
                    if c.purpose.as_deref() == Some("pedestrian") {
                        out.rows.push(row("left off", "path for people on foot".into(), at_mi));
                        continue;
                    }
                    let here = road_at(at_mi);
                    let m = road_matches(
                        &here,
                        c.road.reference.as_deref().unwrap_or_default(),
                        c.road.name.as_deref().unwrap_or_default(),
                    );
                    if !m.matched() {
                        let theirs: Vec<String> = here.refs.iter().map(|r| r.to_string()).collect();
                        out.rows.push(row(
                            "left off",
                            format!("on another road; the leg is on {}", theirs.join(", ")),
                            at_mi,
                        ));
                        continue;
                    }
                    out.rows.push(row("crossing", format!("road matched by {}", m.describe()), at_mi));
                    own.push((ci, at_mi));
                    out.crossings.push(CrossingOut {
                        at_mi,
                        id: c.id.clone(),
                        warning: warning_of(c),
                        horn: horn_of(c),
                        angle_deg: (angle * 10.0).round() / 10.0,
                        line,
                        road: road_text(c),
                        source: format!(
                            "read: {} record {} says at grade, public, on {}; road matched by {}; \
                             derived: its track crosses the leg's line {:.0} m from the record's point.",
                            export.source_release(&c.source.key),
                            c.source.id,
                            road_text(c),
                            m.describe(),
                            d
                        ),
                    });
                }
                Position::RailOver | Position::RailUnder => {
                    let rail_over = c.position == Position::RailOver;
                    out.rows.push(row("separation", String::new(), at_mi));
                    out.separations.push(SeparationOut {
                        at_mi,
                        id: c.id.clone(),
                        rail_over,
                        angle_deg: (angle * 10.0).round() / 10.0,
                        line,
                        source: format!(
                            "read: {} record {} says the track is {} the road; derived: its \
                             track crosses the leg's line {:.0} m from the record's point.",
                            export.source_release(&c.source.key),
                            c.source.id,
                            if rail_over { "over" } else { "under" },
                            d
                        ),
                    });
                }
            }
        }
    }
    resolve_same_place(&mut out);

    // Parallel tracks crossed at one place are one explained crossing.
    let explained_at: Vec<(f64, f64)> = inters.iter().filter(|i| i.explained).map(|i| i.xy).collect();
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
        let (lat, lon) = plane.latlon(it.xy.0, it.xy.1);
        out.unexplained.push(Unexplained {
            at_mi: it.at_mi,
            segment: export.segments[it.seg].id.clone(),
            lat,
            lon,
        });
    }

    out.beside = beside(index, &road, &seg_lines, &own);
    out.crossings.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi));
    out.separations.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi));
    out.rows.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi).then(a.id.cmp(&b.id)));
    out
}

/// Two records at one place: one carriageway's record and the other's, or
/// a separation and a crossing that disagree. The second of two crossings
/// is dropped; where a separation and a crossing disagree, the crossing is
/// dropped, since a train on a bridge cannot block the road.
fn resolve_same_place(out: &mut LegRail) {
    out.crossings.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi).then(a.id.cmp(&b.id)));
    let mut kept: Vec<CrossingOut> = Vec::new();
    for c in std::mem::take(&mut out.crossings) {
        let reason = if let Some(k) = kept.iter().find(|k| (k.at_mi - c.at_mi).abs() < SAME_PLACE_MI) {
            Some(format!("same place as {}", k.id))
        } else {
            out.separations
                .iter()
                .find(|s| (s.at_mi - c.at_mi).abs() < SAME_PLACE_MI)
                .map(|s| format!("disagrees with {}, which says the road and track are separated", s.id))
        };
        match reason {
            Some(r) => {
                if let Some(row) = out.rows.iter_mut().find(|row| row.id == c.id) {
                    row.verdict = "left off";
                    row.reason = r;
                }
            }
            None => kept.push(c),
        }
    }
    out.crossings = kept;
    out.separations.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi).then(a.id.cmp(&b.id)));
    let mut seps: Vec<SeparationOut> = Vec::new();
    for s in std::mem::take(&mut out.separations) {
        if seps.iter().any(|k| (k.at_mi - s.at_mi).abs() < SAME_PLACE_MI && k.rail_over == s.rail_over) {
            if let Some(row) = out.rows.iter_mut().find(|row| row.id == s.id) {
                row.verdict = "left off";
                row.reason = "same place as another separation".into();
            }
            continue;
        }
        seps.push(s);
    }
    out.separations = seps;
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
        let t = if span > 0.0 { ((mile - cum[piece]) / span).clamp(0.0, 1.0) } else { 0.0 };
        let p = (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1));
        let mut best: Option<(f64, usize, (f64, f64))> = None;
        let road_heading = heading(a, b);
        for &si in &usable {
            let line = &seg_lines[&si];
            let (d, i, _, foot) = nearest_on(line, p);
            if d > BESIDE_MAX_M || line.len() < 2 {
                continue;
            }
            // Beside means running with the road, not across it.
            let angle = crossing_angle(road_heading, heading(line[i], line[i + 1]));
            if (PARALLEL_MAX_DEG..=180.0 - PARALLEL_MAX_DEG).contains(&angle) {
                continue;
            }
            if best.is_none_or(|(bd, _, _)| d < bd) {
                best = Some((d, si, foot));
            }
        }
        hits.push(best.map(|(off, seg, foot)| {
            let dir = (b.0 - a.0, b.1 - a.1);
            let to = (foot.0 - p.0, foot.1 - p.1);
            Hit {
                mile,
                seg,
                key: line_key(&export.segments[seg]),
                off,
                left: dir.0 * to.1 - dir.1 * to.0 > 0.0,
            }
        }));
    }
    // Runs of one line on one side; a two-sample gap is bridged.
    let mut out = Vec::new();
    let mut k = 0;
    while k < hits.len() {
        let Some(h0) = &hits[k] else {
            k += 1;
            continue;
        };
        let (key, left) = (h0.key.clone(), h0.left);
        let mut members: Vec<&Hit> = vec![h0];
        let mut last = k;
        let mut j = k + 1;
        while j < hits.len() && j - last <= 3 {
            if let Some(h) = &hits[j] {
                if h.key == key && h.left == left {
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
        let line = line_facts(seg, None);
        // Public crossings at grade on this line, level with the stretch.
        let mut sides: Vec<SideOut> = Vec::new();
        let mut segs_in_run: Vec<usize> = count.keys().copied().collect();
        segs_in_run.sort_unstable();
        for &si in seg_lines.keys() {
            if line_key(&export.segments[si]) != key {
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
            source: format!(
                "derived: {} line {} within {BESIDE_MAX_M:.0} m of the leg's line, sampled every \
                 {SAMPLE_MI} mi; offset is the median; {} of its segments.",
                export.source_release(&seg.source.key),
                key.replace('|', " "),
                segs_in_run.len()
            ),
        });
    }
    out
}
