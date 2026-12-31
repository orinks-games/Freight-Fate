//! The records `matching.rs` produces for one leg, and the index it
//! matches against. Split from `matching.rs` to keep each file under 1000
//! lines; `matching` re-exports every item.

use std::collections::HashMap;

use super::export::{Confidence, Export, Usage};
use crate::world::layers::Grid;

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
    /// Kept with `other_carriageway` where the federal track is drawn off
    /// but the record lies on the leg's line and names its road there: only
    /// the map's track through the record's own level crossing node can
    /// place it, never the other carriageway's rule. Not stored.
    pub drawn_off: bool,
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
    /// The record's own federal or Canadian track, `(lat, lon)`: a node
    /// the stop rule links to the row must lie on it (`weak.rs`). Not
    /// stored.
    pub track_line: Vec<(f64, f64)>,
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
    pub(super) grid: Grid,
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
