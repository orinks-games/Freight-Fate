//! What a facility street chain knows about each street, beyond its name.
//! Ported from the Python `street_chain.py` (owner order 2026-09-24: the
//! streets from the ramp end to the facility made realistic).
//!
//! Four facts, each labelled with the kind of value it is:
//!
//! * **Posted limit per street.** `read` where the map tags a `maxspeed` on
//!   most of the street's miles; `statutory` where it does not and the
//!   state's or province's code sets a default for an unposted road
//!   (`data/street_limits.json`); `assumed` where neither holds: the old 25
//!   for a named street and 15 for an unnamed one, which nothing stands
//!   behind. A mapped 25 and a filled-in 25 are not the same record.
//! * **Traffic control at each intersection the chain passes.** READ from
//!   `highway=traffic_signals|stop|give_way` nodes. Where the map is silent
//!   there is no entry: silence is never filled in here.
//! * **The driveway.** Where the chain leaves the public street for the
//!   facility's own way: the first node of its final run of service or
//!   private ways. DERIVED from road class; no property line is mapped.
//! * **The ramp terminals a chain can start at** ([`exit_terminals`]).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use ff_core::data::world_models::can_be_destination_exit;
use ff_core::pyfmt::round_py_n;

use super::common::haversine_mi;
use super::router::{EdgeKind, RouteGraph, RoutePath};
use super::screen::{tag, TagList};
use super::segments::{resolve_speed, Segment};
use super::street_spans::{junction_piece, street_spans, SpanCounts, SpanEdge};
pub use super::street_spans::{LimitSpan, SpanInput};
use super::town::TownJudge;
use crate::pyjson::{Object, Value};
use crate::pyobj;
use crate::util::Result;

pub const DRIVEWAY_SOURCE: &str =
    "derived from OpenStreetMap road class: the first node of the chain's final \
     run of highway=service or access=private ways; no property line is mapped";
/// The same reading on a departure chain, which starts in the yard.
pub const DEPARTURE_DRIVEWAY_SOURCE: &str =
    "derived from OpenStreetMap road class: the last node of the departure chain's \
     first run of highway=service or access=private ways; no property line is mapped";

/// A traffic control, strongest first: where one intersection carries more
/// than one kind, the strongest governs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ControlKind {
    Signal,
    AllWayStop,
    Stop,
    GiveWay,
}

impl ControlKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ControlKind::Signal => "signal",
            ControlKind::AllWayStop => "all_way_stop",
            ControlKind::Stop => "stop",
            ControlKind::GiveWay => "give_way",
        }
    }

    /// Kinds that bind every approach, so a head mapped for the opposing
    /// direction still says the intersection is controlled.
    fn binds_every_approach(self) -> bool {
        matches!(self, ControlKind::Signal | ControlKind::AllWayStop)
    }
}

/// Which way along its way a control node faces, where the map says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Facing {
    Forward,
    Backward,
    /// Untagged, or given as a compass bearing.
    Unstated,
}

/// The control a node's tags describe, or `None`.
pub fn control_of(tags: &TagList) -> Option<(ControlKind, Facing)> {
    let get = |key: &str| tag(tags, key).unwrap_or("");
    let (kind, direction) = match get("highway") {
        "traffic_signals" => {
            let own = get("traffic_signals:direction");
            let direction = if own.is_empty() {
                get("direction")
            } else {
                own
            };
            (ControlKind::Signal, direction)
        }
        "stop" if get("stop").trim().eq_ignore_ascii_case("all") => {
            (ControlKind::AllWayStop, get("direction"))
        }
        "stop" => (ControlKind::Stop, get("direction")),
        "give_way" => (ControlKind::GiveWay, get("direction")),
        _ => return None,
    };
    let facing = match direction.trim().to_lowercase().as_str() {
        "forward" => Facing::Forward,
        "backward" => Facing::Backward,
        _ => Facing::Unstated,
    };
    Some((kind, facing))
}

/// What kind of value a street's limit is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitSource {
    Read,
    /// Filled from the readings beside an untagged stretch of the same
    /// street, or a short stretch folded into its neighbour; `LimitSpan::input`
    /// names the rule (`street_spans.rs`).
    Derived,
    Statutory,
    Assumed,
}

impl LimitSource {
    pub fn as_str(self) -> &'static str {
        match self {
            LimitSource::Read => "read",
            LimitSource::Derived => "derived",
            LimitSource::Statutory => "statutory",
            LimitSource::Assumed => "assumed",
        }
    }
}

/// Which of the code's two figures governed a filled limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitBasis {
    Town,
    /// The in-town figure of a state whose code sets it for a business
    /// district, where the map cannot tell a business district from a
    /// residence one: the business figure is assumed (`street_limits.json`,
    /// `business_district_assumed`; director ruling 2026-12-11).
    TownBusinessAssumed,
    Rural,
}

impl LimitBasis {
    pub fn as_str(self) -> &'static str {
        match self {
            LimitBasis::Town => "town",
            LimitBasis::TownBusinessAssumed => "town_business_assumed",
            LimitBasis::Rural => "rural",
        }
    }
}

/// A control the chain meets, measured from the start of its street.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlAt {
    pub at_mi: f64,
    pub kind: ControlKind,
}

/// The street detail [`annotate`] fills on a segment.
#[derive(Clone, Debug, PartialEq)]
pub struct StreetDetail {
    pub limit_mph: f64,
    pub limit_source: LimitSource,
    /// Absent for a read limit and past the driveway, where no statute reaches.
    pub limit_basis: Option<LimitBasis>,
    /// The rule a derived limit came from.
    pub limit_input: Option<SpanInput>,
    /// Each change of limit further along the same street, in order.
    pub limit_changes: Vec<LimitSpan>,
    pub controls: Vec<ControlAt>,
}

impl StreetDetail {
    /// The keys this adds to a written segment.
    pub fn write_into(&self, out: &mut Object) {
        out.insert("limit_mph", self.limit_mph.into());
        out.insert("limit_source", self.limit_source.as_str().into());
        if let Some(basis) = self.limit_basis {
            out.insert("limit_basis", basis.as_str().into());
        }
        if let Some(input) = self.limit_input {
            out.insert("limit_input", input.as_str().into());
        }
        if !self.limit_changes.is_empty() {
            let changes: Vec<Value> = self
                .limit_changes
                .iter()
                .copied()
                .map(LimitSpan::to_value)
                .collect();
            out.insert("limit_changes", changes.into());
        }
        let controls: Vec<Value> = self
            .controls
            .iter()
            .map(|c| Value::Object(pyobj! {"at_mi" => c.at_mi, "kind" => c.kind.as_str()}))
            .collect();
        out.insert("controls", controls.into());
    }
}

/// Where the chain leaves the public street.
#[derive(Clone, Debug, PartialEq)]
pub struct Driveway {
    pub at_mi: f64,
    pub node: i64,
    pub lat: f64,
    pub lon: f64,
    pub private: bool,
    /// Where a departure leaves the yard, not where an arrival enters it.
    pub outbound: bool,
}

impl Driveway {
    pub fn to_value(&self) -> Value {
        Value::Object(pyobj! {
            "at_mi" => self.at_mi,
            "node" => self.node,
            "lat" => self.lat,
            "lon" => self.lon,
            "kind" => if self.private { "private_road" } else { "service_road" },
            "source" => if self.outbound { DEPARTURE_DRIVEWAY_SOURCE } else { DRIVEWAY_SOURCE },
        })
    }
}

/// The intersection counts of one chain, for the layer's accounting.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StreetCounts {
    pub intersections: usize,
    pub controlled: usize,
    /// A stop or give-way drawn on the intersection node itself with no
    /// direction: which approach it binds is not stated.
    pub ambiguous: usize,
    /// A signal and a sign at one intersection.
    pub conflicts: usize,
    /// Edges on a public street: zero is a ramp that leads straight into a lot.
    pub street_edges: usize,
    pub crosses_town_line: usize,
    /// READ: miles on `highway=residential` ways, and on ways tagged
    /// `hgv=designated`. Counted for the layer's meta; the router weighs
    /// neither (director ruling 2026-12-10: a road class is not a truck ban,
    /// and a designation has no sourced weight).
    pub residential_mi: f64,
    pub designated_mi: f64,
    /// 1 where an untyped service way lies between two streets: the search
    /// found no path that keeps it at the chain's end.
    pub service_between_streets: usize,
    /// What the limit-span rules did on this chain (`street_spans.rs`).
    pub spans: SpanCounts,
}

impl StreetCounts {
    pub fn to_value(self) -> Value {
        Value::Object(pyobj! {
            "intersections" => self.intersections,
            "controlled" => self.controlled,
            "ambiguous" => self.ambiguous,
            "conflicts" => self.conflicts,
            "street_edges" => self.street_edges,
            "crosses_town_line" => self.crosses_town_line,
            "residential_mi" => round_py_n(self.residential_mi, 2),
            "designated_mi" => round_py_n(self.designated_mi, 2),
            "service_between_streets" => self.service_between_streets,
            "junction_readings_left_out" => self.spans.junction_readings,
            "short_stretches_folded" => self.spans.short_folded,
            "end_gaps_to_reading" => self.spans.end_gaps_to_reading,
            "end_gaps_to_statute" => self.spans.end_gaps_to_statute,
            "end_gaps_past_cutoff" => self.spans.end_gaps_past_cutoff,
            "end_gaps_longer_than_reading" => self.spans.end_gaps_longer_than_reading,
        })
    }
}

/// One state's or province's rural default for an unposted road.
#[derive(Clone, Copy, Debug, Default)]
struct RuralRow {
    /// Verified, and binding without signs.
    usable: bool,
    verified: bool,
    highway_mph: Option<f64>,
    local_mph: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default)]
struct LimitRow {
    /// The in-town default: verified rows only, none where the figures bind
    /// only once signs are posted, then business, urban, residence in order.
    town_mph: Option<f64>,
    /// `town_mph` is the business-district figure and the row says the map
    /// cannot tell that district apart: the basis is
    /// [`LimitBasis::TownBusinessAssumed`].
    business_assumed: bool,
    rural: RuralRow,
}

/// `data/street_limits.json`, as the chain bake reads it. The in-town rule is
/// the game's own (`StreetLimits::statutory_mph` in ff-core); the rural rows
/// are read only here.
#[derive(Clone, Debug, Default)]
pub struct LimitTable {
    rows: HashMap<String, LimitRow>,
}

impl LimitTable {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let json: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_json(&json).ok_or_else(|| format!("{}: no limits table", path.display()))
    }

    pub fn from_json(json: &serde_json::Value) -> Option<Self> {
        let mut rows = HashMap::new();
        for (state, row) in json.get("limits")?.as_object()? {
            let flag = |v: &serde_json::Value, key: &str| {
                v.get(key)
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false)
            };
            let num = |v: &serde_json::Value, key: &str| v.get(key).and_then(|n| n.as_f64());
            let town = if flag(row, "verified") && !flag(row, "signs_required") {
                ["business_mph", "urban_mph", "residence_mph"]
                    .iter()
                    .find_map(|key| num(row, key).map(|mph| (*key, mph)))
            } else {
                None
            };
            let town_mph = town.map(|(_, mph)| mph);
            let business_assumed =
                matches!(town, Some(("business_mph", _))) && flag(row, "business_district_assumed");
            let rural =
                row.get("rural")
                    .filter(|r| r.is_object())
                    .map_or_else(RuralRow::default, |r| RuralRow {
                        usable: flag(r, "verified") && !flag(r, "signs_required"),
                        verified: flag(r, "verified"),
                        highway_mph: num(r, "highway_mph"),
                        local_mph: num(r, "local_mph"),
                    });
            rows.insert(
                state.clone(),
                LimitRow {
                    town_mph,
                    business_assumed,
                    rural,
                },
            );
        }
        Some(LimitTable { rows })
    }

    /// The default for an unposted district street, or `None`.
    pub fn statutory_mph(&self, state: &str) -> Option<f64> {
        self.rows.get(state.trim())?.town_mph
    }

    /// The basis of the in-town default: [`LimitBasis::Town`], or
    /// [`LimitBasis::TownBusinessAssumed`] where the row's figure is the
    /// business district's and the map cannot see the district.
    pub fn town_basis(&self, state: &str) -> LimitBasis {
        match self.rows.get(state.trim()) {
            Some(row) if row.business_assumed => LimitBasis::TownBusinessAssumed,
            _ => LimitBasis::Town,
        }
    }

    /// The limit on an unposted road outside town: the code's rural default
    /// for a numbered highway or a local road (statutory), or, where it has
    /// none or it is unconfirmed, the table's median rural figure (assumed).
    pub fn rural_mph(&self, state: &str, highway: bool) -> (f64, LimitSource) {
        let rural = self
            .rows
            .get(state.trim())
            .map(|row| row.rural)
            .unwrap_or_default();
        let value = if highway {
            rural.highway_mph
        } else {
            rural.local_mph
        };
        match value {
            Some(mph) if rural.usable => (mph, LimitSource::Statutory),
            _ => (self.assumed_rural_mph(), LimitSource::Assumed),
        }
    }

    /// The fill where the code sets no rural default: the median of every
    /// confirmed row's rural local-road figure. DERIVED from the table, so it
    /// moves if the table does, and it is always labelled `assumed`.
    pub fn assumed_rural_mph(&self) -> f64 {
        let mut values: Vec<f64> = self
            .rows
            .values()
            .filter(|row| row.rural.verified)
            .filter_map(|row| row.rural.local_mph)
            .collect();
        values.sort_by(f64::total_cmp);
        values.get(values.len() / 2).copied().unwrap_or(55.0)
    }
}

/// What decides the limit on a stretch of street: the reading where the map
/// tags `maxspeed` on at least half its miles, whether it lies past the
/// driveway, its miles in town and outside, and the figure to fall back on.
#[derive(Clone, Copy, Debug, Default)]
pub struct StretchPlace {
    pub read_mph: Option<f64>,
    pub past_driveway: bool,
    pub town_mi: f64,
    pub rural_mi: f64,
    /// Of `rural_mi`, the miles on a numbered highway.
    pub major_mi: f64,
    /// The old 25 for a named street and 15 for an unnamed one, or a
    /// minority reading (`segments::resolve_speed`).
    pub fallback_mph: f64,
}

/// The limit the game drives on a stretch of street, with what kind of
/// value it is. One rule for the stored segment ([`annotate`]) and the
/// router's price of an edge (`street_fill`), so the two cannot part.
pub fn street_limit(
    at: &StretchPlace,
    limits: &LimitTable,
    state: &str,
) -> (f64, LimitSource, Option<LimitBasis>) {
    if let Some(mph) = at.read_mph {
        return (mph, LimitSource::Read, None);
    }
    if at.past_driveway {
        return (at.fallback_mph, LimitSource::Assumed, None);
    }
    if at.town_mi >= at.rural_mi {
        return match limits.statutory_mph(state) {
            Some(mph) => (mph, LimitSource::Statutory, Some(limits.town_basis(state))),
            None => (
                at.fallback_mph,
                LimitSource::Assumed,
                Some(LimitBasis::Town),
            ),
        };
    }
    let (mph, source) = limits.rural_mph(state, at.major_mi * 2.0 >= at.rural_mi);
    (mph, source, Some(LimitBasis::Rural))
}

fn clip_mi(miles: f64, segment_miles: f64) -> f64 {
    round_py_n(miles.max(0.0).min(segment_miles), 2)
}

/// Index of the first edge of the trailing non-street run, when a public
/// street comes before it.
fn driveway_edge(kinds: &[EdgeKind]) -> Option<usize> {
    let mut j = kinds.len();
    while j > 0 && kinds[j - 1] != EdgeKind::Street {
        j -= 1;
    }
    (0 < j && j < kinds.len()).then_some(j)
}

/// Index of the first street edge after the leading non-street run: where
/// a departure leaves the yard, when a public street follows it.
fn departure_driveway_edge(kinds: &[EdgeKind]) -> Option<usize> {
    let j = kinds
        .iter()
        .position(|kind| *kind == EdgeKind::Street)
        .unwrap_or(kinds.len());
    (0 < j && j < kinds.len()).then_some(j)
}

/// Fill each segment's limit, its provenance and its controls, and return
/// the path's driveway and intersection counts. `segments` are the
/// [`collapse_segments`](super::segments::collapse_segments) of `path`.
pub fn annotate(
    segments: &mut [Segment],
    path: &RoutePath,
    g: &RouteGraph,
    judge: &dyn TownJudge,
    limits: &LimitTable,
    state: &str,
) -> (Option<Driveway>, StreetCounts) {
    annotate_way(segments, path, g, (judge, limits, state), false)
}

/// [`annotate`] for a chain driven `outbound` (a departure, which starts in
/// the yard) or inbound.
pub fn annotate_way(
    segments: &mut [Segment],
    path: &RoutePath,
    g: &RouteGraph,
    (judge, limits, state): (&dyn TownJudge, &LimitTable, &str),
    outbound: bool,
) -> (Option<Driveway>, StreetCounts) {
    let nodes = &path.nodes;
    let n = nodes.len().saturating_sub(1);
    let driveway_at = if outbound {
        departure_driveway_edge(&path.kinds)
    } else {
        driveway_edge(&path.kinds)
    };
    let mut junctions: BTreeSet<usize> = (1..n)
        .filter(|&k| g.street_deg.get(&nodes[k]).copied().unwrap_or(0) >= 3)
        .collect();
    junctions.extend(segments.iter().skip(1).map(|seg| seg.first_edge));
    let mut counts = StreetCounts {
        intersections: junctions.len(),
        street_edges: path
            .kinds
            .iter()
            .filter(|k| **k == EdgeKind::Street)
            .count(),
        ..StreetCounts::default()
    };
    let first_street = path.kinds.iter().position(|k| *k == EdgeKind::Street);
    let last_street = path.kinds.iter().rposition(|k| *k == EdgeKind::Street);
    if let (Some(a), Some(b)) = (first_street, last_street) {
        counts.service_between_streets = usize::from(path.kinds[a..b].contains(&EdgeKind::Service));
    }
    let mut along = vec![0.0];
    for (i, edge) in path.edges.iter().enumerate() {
        along.push(along[along.len() - 1] + edge.miles);
        let pair = (nodes[i], nodes[i + 1]);
        if g.residential.contains(&pair) {
            counts.residential_mi += edge.miles;
        }
        if g.designated.contains(&pair) {
            counts.designated_mi += edge.miles;
        }
    }
    let mut kinds_at: BTreeMap<usize, BTreeSet<ControlKind>> = BTreeMap::new();
    for k in 1..n {
        let Some(&(kind, facing)) = g.controls.get(&nodes[k]) else {
            continue;
        };
        let drawn_forward = g.forward.contains(&(nodes[k - 1], nodes[k]));
        let faces = match facing {
            Facing::Forward => Some(drawn_forward),
            Facing::Backward => Some(!drawn_forward),
            Facing::Unstated => None,
        };
        if junctions.contains(&k) {
            if kind.binds_every_approach() || faces == Some(true) {
                kinds_at.entry(k).or_default().insert(kind);
            } else if faces.is_none() {
                counts.ambiguous += 1;
            }
            continue;
        }
        let ahead = junctions.range(k + 1..).next().copied();
        let behind = junctions.range(..k).next_back().copied();
        // Untagged: it binds the nearer intersection.
        let faces = faces.unwrap_or_else(|| {
            let to_ahead = ahead.map_or(f64::INFINITY, |j| along[j] - along[k]);
            let to_behind = behind.map_or(f64::INFINITY, |j| along[k] - along[j]);
            to_ahead <= to_behind
        });
        let target = if faces {
            ahead
        } else if kind.binds_every_approach() {
            behind
        } else {
            None
        };
        if let Some(target) = target {
            kinds_at.entry(target).or_default().insert(kind);
        }
    }
    let mut chosen: BTreeMap<usize, ControlKind> = BTreeMap::new();
    for (&k, kinds) in &kinds_at {
        if let Some(&strongest) = kinds.first() {
            chosen.insert(k, strongest);
        }
        if kinds.contains(&ControlKind::Signal) && kinds.len() > 1 {
            counts.conflicts += 1;
        }
    }
    counts.controlled = chosen.len();

    let mut offset = 0.0;
    let mut driveway: Option<Driveway> = None;
    let calibrating = std::env::var_os(CALIBRATION_ENV).is_some();
    for (i, seg) in segments.iter_mut().enumerate() {
        let (first, end) = (seg.first_edge, seg.end_edge);
        let past_driveway =
            driveway_at.is_some_and(|d| if outbound { end <= d } else { first >= d });
        let midpoint = |e: usize| {
            (
                round_py_n((path.coords[e].0 + path.coords[e + 1].0) / 2.0, 4),
                round_py_n((path.coords[e].1 + path.coords[e + 1].1) / 2.0, 4),
            )
        };
        let spans = if past_driveway {
            let place = StretchPlace {
                past_driveway,
                fallback_mph: seg.speed_mph,
                ..StretchPlace::default()
            };
            let (mph, source, basis) = street_limit(&place, limits, state);
            vec![LimitSpan {
                at_mi: 0.0,
                mph,
                source,
                basis,
                input: None,
            }]
        } else {
            let edges: Vec<SpanEdge> = (first..end.min(n))
                .map(|e| {
                    let edge = &path.edges[e];
                    let piece = junction_piece(edge, path.kinds[e], &seg.road);
                    if piece && edge.mph.is_some() {
                        counts.spans.junction_readings += 1;
                        counts.spans.junction_reading_mi += edge.miles;
                    }
                    let reading = edge.mph.filter(|_| !piece);
                    let (in_town, major) = if reading.is_some() && !calibrating {
                        (false, false)
                    } else {
                        let (lat, lon) = midpoint(e);
                        (
                            judge.in_town_in(state, lat, lon),
                            g.major.contains(&(nodes[e], nodes[e + 1])),
                        )
                    };
                    SpanEdge {
                        miles: edge.miles,
                        reading,
                        in_town,
                        major,
                    }
                })
                .collect();
            if calibrating {
                write_calibration(&edges, limits, state, &seg.road);
            }
            let untagged = edges.iter().filter(|e| e.reading.is_none());
            let (town, rural) = untagged.fold((false, false), |(t, r), e| {
                (t || e.in_town, r || !e.in_town)
            });
            if town && rural && edges.iter().all(|e| e.reading.is_none()) {
                counts.crosses_town_line += 1;
            }
            street_spans(
                &edges,
                limits,
                state,
                resolve_speed(&[], &seg.road),
                &mut counts.spans,
            )
        };
        let first_span = spans.first().copied().unwrap_or(LimitSpan {
            at_mi: 0.0,
            mph: seg.speed_mph,
            source: LimitSource::Assumed,
            basis: None,
            input: None,
        });
        let (limit_mph, limit_source, limit_basis) =
            (first_span.mph, first_span.source, first_span.basis);
        let limit_changes: Vec<LimitSpan> = spans
            .iter()
            .skip(1)
            .map(|span| LimitSpan {
                at_mi: clip_mi(span.at_mi, seg.miles),
                ..*span
            })
            .filter(|span| span.at_mi > 0.0 && span.at_mi < seg.miles)
            .collect();
        let controls = junctions
            .iter()
            .filter(|&&k| (first < k && k < end) || (i > 0 && k == first))
            .filter_map(|&k| {
                chosen.get(&k).map(|&kind| ControlAt {
                    at_mi: clip_mi(along[k] - along[first], seg.miles),
                    kind,
                })
            })
            .collect();
        seg.detail = Some(StreetDetail {
            limit_mph,
            limit_source,
            limit_basis,
            limit_input: first_span.input,
            limit_changes,
            controls,
        });
        if let Some(d) = driveway_at.filter(|&d| driveway.is_none() && first <= d && d < end) {
            driveway = Some(Driveway {
                at_mi: round_py_n(offset + clip_mi(along[d] - along[first], seg.miles), 2),
                node: nodes[d],
                lat: round_py_n(path.coords[d].0, 7),
                lon: round_py_n(path.coords[d].1, 7),
                private: path.kinds[if outbound { d - 1 } else { d }] == EdgeKind::Private,
                outbound,
            });
        }
        offset += seg.miles;
    }
    (driveway, counts)
}

/// The exit a ramp terminal belongs to.
#[derive(Clone, Debug, PartialEq)]
pub struct ExitRef {
    pub from: String,
    pub to: String,
    pub highway: String,
    pub exit_ref: String,
    /// "forward" (arriving at the leg's `to`) or "backward".
    pub direction: &'static str,
}

impl ExitRef {
    pub fn to_value(&self) -> Value {
        Value::Object(pyobj! {
            "from" => self.from.as_str(),
            "to" => self.to.as_str(),
            "highway" => self.highway.as_str(),
            "exit_ref" => self.exit_ref.as_str(),
            "direction" => self.direction,
        })
    }
}

/// A ramp terminal a delivery into a city can arrive at.
#[derive(Clone, Debug, PartialEq)]
pub struct ExitTerminal {
    pub node: i64,
    pub lat: f64,
    pub lon: f64,
    pub exit: ExitRef,
}

fn leg_text(leg: &Value, key: &str) -> String {
    leg.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// City key to the ramp terminals a delivery into that city can arrive at,
/// sorted by node.
///
/// For every leg with an end at the city, in the direction of arrival, the
/// numbered exit or exits nearest that end, and a signed exit with no number
/// when one is nearer still (`can_be_destination_exit`). That is the game's
/// own choice of destination exit (the final leg, the exit nearest its
/// destination end; an unnumbered one once its chain is baked), so a chain
/// is baked for each exit a route can hand over from. An exit whose ramp
/// has no surface terminal offers none.
pub fn exit_terminals<'a>(
    legs: impl IntoIterator<Item = &'a Value>,
) -> BTreeMap<String, Vec<ExitTerminal>> {
    let mut out: BTreeMap<String, BTreeMap<i64, ExitTerminal>> = BTreeMap::new();
    for leg in legs {
        let interchanges = leg
            .get("corridor")
            .and_then(|c| c.get("interchanges"))
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        let miles = leg.get("miles").and_then(Value::as_f64).unwrap_or(0.0);
        let exit_ref = |ix: &Value| ix.get("exit_ref").map_or(String::new(), Value::py_str);
        let text = |ix: &Value, key: &str| ix.get(key).map_or(String::new(), Value::py_str);
        let labelled: Vec<&Value> = interchanges
            .iter()
            .filter(|ix| {
                let destinations: Vec<String> = ix
                    .get("destinations")
                    .and_then(Value::as_array)
                    .map_or(Vec::new(), |d| d.iter().map(Value::py_str).collect());
                can_be_destination_exit(
                    &exit_ref(ix),
                    &text(ix, "via"),
                    &destinations,
                    &text(ix, "ramp_far_end").to_lowercase(),
                )
            })
            .collect();
        for (city_key, direction) in [("to", "forward"), ("from", "backward")] {
            // Miles from the city end, the game's first ranking key.
            let gaps: Vec<f64> = labelled
                .iter()
                .map(|ix| {
                    let at_mi = ix.get("at_mi").and_then(Value::as_f64).unwrap_or(0.0);
                    if direction == "forward" {
                        miles - at_mi
                    } else {
                        at_mi
                    }
                })
                .collect();
            // The nearest numbered exit keeps its chain, and a signed exit
            // with no number nearer the city gets one too: the game takes
            // the unnumbered exit only once its chain is baked, so the
            // numbered one must still have a chain when that one fails.
            let numbered = |ix: &Value| !exit_ref(ix).trim().is_empty();
            let nearest_of = |want: bool| {
                labelled
                    .iter()
                    .zip(&gaps)
                    .filter(|(ix, _)| numbered(ix) == want)
                    .map(|(_, gap)| *gap)
                    .min_by(f64::total_cmp)
            };
            let nearest_numbered = nearest_of(true);
            let nearest_unnumbered =
                nearest_of(false).filter(|gap| nearest_numbered.is_none_or(|n| *gap < n));
            for (ix, gap) in labelled.iter().zip(&gaps) {
                let nearest = if numbered(ix) {
                    nearest_numbered
                } else {
                    nearest_unnumbered
                };
                let Some(nearest) = nearest else {
                    continue;
                };
                let terminal = ix.get(&format!("ramp_terminal_{direction}"));
                let Some(terminal) = terminal.filter(|t| t.as_object().is_some()) else {
                    continue;
                };
                let at = |key: &str| terminal.get(key).and_then(Value::as_f64);
                let node = terminal.get("node").and_then(Value::as_i64);
                let (Some(node), Some(lat), Some(lon)) = (node, at("lat"), at("lon")) else {
                    continue;
                };
                if (gap - nearest).abs() > 1e-9 {
                    continue;
                }
                out.entry(leg_text(leg, city_key))
                    .or_default()
                    .entry(node)
                    .or_insert_with(|| ExitTerminal {
                        node,
                        lat,
                        lon,
                        exit: ExitRef {
                            from: leg_text(leg, "from"),
                            to: leg_text(leg, "to"),
                            highway: leg_text(leg, "highway"),
                            exit_ref: exit_ref(ix),
                            direction,
                        },
                    });
            }
        }
    }
    out.into_iter()
        .map(|(city, nodes)| (city, nodes.into_values().collect()))
        .collect()
}

/// The search budget for a chain from a ramp terminal: the straight line to
/// the endpoint times the 1.25 detour factor, capped at 35 miles. DERIVED,
/// the same measure as the default chain's. A terminal whose budget runs
/// past the route limit is not routed.
pub fn exit_budget_mi(terminal: &ExitTerminal, end: (f64, f64)) -> f64 {
    let straight = haversine_mi(terminal.lat, terminal.lon, end.0, end.1);
    round_py_n((straight * 1.25).min(35.0), 1)
}

/// `FF_SPAN_CALIBRATION=FILE`: every street a bake annotates, one JSON line
/// each, as `[miles, reading or null, statutory fill]` per edge in driving
/// order (a junction piece's reading left out, as the spans read it). The
/// end-gap cutoffs in `street_spans` were calibrated on this
/// (`END_GAP_CUTOFF_MI`).
pub const CALIBRATION_ENV: &str = "FF_SPAN_CALIBRATION";

fn write_calibration(edges: &[SpanEdge], limits: &LimitTable, state: &str, road: &str) {
    use std::io::Write;
    let Some(path) = std::env::var_os(CALIBRATION_ENV) else {
        return;
    };
    let fallback = resolve_speed(&[], road);
    let row: Vec<serde_json::Value> = edges
        .iter()
        .map(|e| {
            let place = StretchPlace {
                town_mi: if e.in_town { e.miles } else { 0.0 },
                rural_mi: if e.in_town { 0.0 } else { e.miles },
                major_mi: if !e.in_town && e.major { e.miles } else { 0.0 },
                fallback_mph: fallback,
                ..StretchPlace::default()
            };
            let (fill, _, _) = street_limit(&place, limits, state);
            serde_json::json!([e.miles, e.reading, fill])
        })
        .collect();
    let line = serde_json::json!({"state": state, "road": road, "edges": row});
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{line}");
    }
}
