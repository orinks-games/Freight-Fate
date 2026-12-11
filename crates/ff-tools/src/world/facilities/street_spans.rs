//! The limit of each stretch of one stored street (brief C, director
//! rulings 2026-12-11). A stored segment is one street of a chain, and the
//! map can post several limits along it: Sioux Falls' South Phillips Avenue
//! runs untagged for 1.29 miles, then 15, 20 and 25 mph as signed. The
//! segment used to keep only the reading with the most miles, so the truck
//! drove 15 for 3.05 miles.
//!
//! The rules, in order:
//!
//! 1. A junction piece carries no reading of this street: a junction link,
//!    a roundabout, a piece of another street the chain crosses straight
//!    through, or a non-street way. Its tag belongs to the side street.
//!    "North Phillips Avenue" is the same street as "South Phillips
//!    Avenue" (`street_cost::new_street`), so its readings count.
//! 2. A tagged stretch keeps its reading (READ).
//! 3. An untagged stretch between two readings of the street is posted on
//!    both sides, so no statute reaches it: the same reading both sides
//!    gives that reading, two readings give the lower (DERIVED).
//! 4. An untagged stretch at an end of the street with a reading on one
//!    side takes that reading (DERIVED) when both hold: (a) it is no
//!    longer than the cutoff for the reading's class
//!    ([`END_GAP_CUTOFF_MI`]), and (b) it is no longer than the run of
//!    that reading beside it, counted across gaps that rule 3 fills with
//!    the same reading, so the reading covers half or more of what it
//!    ends up governing. Otherwise it takes what [`street_limit`] gives an
//!    untagged street there: the statute in town or outside, else assumed.
//!    Most such ends are a junction sliver of a posted road, left untagged
//!    where the way was split (Columbus, Indiana: SR 46 posted 40 ended in
//!    0.22 mile of rural 55). Condition (b) keeps a short tag from setting
//!    a long street: East Rice Street in Sioux Falls has 0.07 mile tagged
//!    45 at its end and 1.37 untagged miles, which keep the town's 25.
//!
//!    CALIBRATED 2026-12-11 (director ruling) on 3,240 streets tagged end
//!    to end in 32 sample regions (`FF_SPAN_CALIBRATION`, 140,252 points
//!    every 0.02 mile). For each point with a reading and each length L,
//!    the point L miles along the same street, either way, is compared:
//!    persistence is the share where its reading is the same reading;
//!    statute match is the share where its statutory or assumed fill
//!    equals its reading. An end gap of length L takes the reading where
//!    persistence leads. Past 2 miles nothing was measured, so the statute
//!    holds.
//!
//!    | class (mph)  |  L mi | points  | persistence | statute match |
//!    |--------------|-------|---------|-------------|---------------|
//!    | 21 and under |  0.1  |     808 |   88.1%     |   15.0%       |
//!    |              |  0.25 |     515 |   75.3%     |   25.0%       |
//!    |              |  0.5  |     274 |   62.8%     |   28.1%       |
//!    |              |  1.0  |      89 |   62.9%     |   37.1%       |
//!    | 22 to 32     |  0.1  |  76,017 |   95.7%     |   59.0%       |
//!    |              |  0.25 |  58,570 |   89.2%     |   55.4%       |
//!    |              |  0.5  |  40,864 |   77.9%     |   48.5%       |
//!    |              |  1.0  |  21,158 |   58.4%     |   35.7%       |
//!    |              |  2.0  |   6,403 |   34.2%     |   19.0%       |
//!    | 33 to 47     |  0.1  | 145,336 |   95.4%     |    4.5%       |
//!    |              |  0.25 | 126,966 |   88.9%     |    5.6%       |
//!    |              |  0.5  | 102,591 |   79.6%     |    7.6%       |
//!    |              |  1.0  |  65,817 |   64.7%     |    9.5%       |
//!    |              |  2.0  |  26,531 |   45.0%     |   10.0%       |
//!    | over 47      |  0.1  |  27,733 |   96.8%     |   29.2%       |
//!    |              |  0.25 |  25,390 |   93.0%     |   28.8%       |
//!    |              |  0.5  |  22,145 |   88.0%     |   28.2%       |
//!    |              |  1.0  |  16,698 |   79.4%     |   26.7%       |
//!    |              |  2.0  |   9,070 |   64.7%     |   23.7%       |
//!
//!    Persistence leads at every length in every class, and the two never
//!    cross. Cutoffs: 1 mile for 21 mph and under (no street that slow
//!    was measured past a mile), 2 miles for the rest. The bounds put
//!    50 km/h (31.07 mph) with 25 and 30 mph, and 80 km/h (49.7 mph) with
//!    50 and over. Phillips Avenue opens with 1.29 untagged miles before
//!    its 15, past the 1-mile cutoff, so it keeps the town's 25 there.
//! 5. A run of one limit shorter than [`TURNAROUND_MAX_MI`] (420 feet, the
//!    shortest block the router knows) takes the lower limit beside it
//!    (DERIVED). A change every few hundred feet is noise, and the lower
//!    one keeps the truck legal on both sides.

use ff_core::pyfmt::round_py_n;

use super::router::EdgeKind;
use super::segments::{RawEdge, JUNCTION_LINK};
use super::street_chain::{street_limit, LimitBasis, LimitSource, LimitTable, StretchPlace};
use super::street_cost::{new_street, TURNAROUND_MAX_MI};
use crate::pyjson::Value;
use crate::pyobj;

/// The rule a derived limit came from, as the row names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpanInput {
    /// An untagged stretch with the same reading on both sides.
    SameReadingBothSides,
    /// An untagged stretch between two different readings: the lower.
    LowerReadingBothSides,
    /// A run shorter than 420 feet: the lower limit beside it.
    ShortStretch,
    /// An untagged stretch at a street's end, short enough for its class
    /// that the reading beside it more likely carries on than the statute
    /// applies ([`END_GAP_CUTOFF_MI`]).
    EndGapAdjacentReading,
}

impl SpanInput {
    pub fn as_str(self) -> &'static str {
        match self {
            SpanInput::SameReadingBothSides => "same_reading_both_sides",
            SpanInput::LowerReadingBothSides => "lower_reading_both_sides",
            SpanInput::ShortStretch => "short_stretch_lower_neighbour",
            SpanInput::EndGapAdjacentReading => "end_gap_adjacent_reading",
        }
    }
}

/// One limit along a street, from `at_mi` (miles from the street's start)
/// to the next span or the street's end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LimitSpan {
    pub at_mi: f64,
    pub mph: f64,
    pub source: LimitSource,
    pub basis: Option<LimitBasis>,
    pub input: Option<SpanInput>,
}

impl LimitSpan {
    /// A change as a row stores it in `limit_changes`.
    pub fn to_value(self) -> Value {
        let mut out = pyobj! {
            "at_mi" => self.at_mi,
            "limit_mph" => self.mph,
            "limit_source" => self.source.as_str(),
        };
        if let Some(basis) = self.basis {
            out.insert("limit_basis", basis.as_str().into());
        }
        if let Some(input) = self.input {
            out.insert("limit_input", input.as_str().into());
        }
        Value::Object(out)
    }
}

/// One edge of a stored street, as the span rules read it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpanEdge {
    pub miles: f64,
    /// The edge's own reading of this street; `None` untagged, and on a
    /// junction piece.
    pub reading: Option<f64>,
    /// The edge's midpoint is in town; on a numbered highway.
    pub in_town: bool,
    pub major: bool,
}

/// Whether an edge of the street `street` is a junction piece (rule 1).
pub fn junction_piece(edge: &RawEdge, kind: EdgeKind, street: &str) -> bool {
    kind != EdgeKind::Street
        || edge.roundabout
        || edge.road == JUNCTION_LINK
        || new_street(street, &edge.road)
}

/// What every rule counted, for the layer's meta.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpanCounts {
    /// Readings on junction pieces left out (rule 1), and their miles.
    pub junction_readings: usize,
    pub junction_reading_mi: f64,
    /// Short runs left after rule 1, each folded by rule 5.
    pub short_folded: usize,
    /// End gaps beside a reading (rule 4): those that took the reading,
    /// and those that kept the statute or the assumed figure.
    pub end_gaps_to_reading: usize,
    pub end_gaps_to_statute: usize,
    /// Of `end_gaps_to_statute`: longer than the cutoff for the reading's
    /// class, and (the rest) longer than the run of the reading beside it.
    pub end_gaps_past_cutoff: usize,
    pub end_gaps_longer_than_reading: usize,
}

/// Rule 4's cutoffs: the longest end gap that takes the reading beside it,
/// by the reading's class (an upper bound in mph, the cutoff in miles).
/// CALIBRATED 2026-12-11, see the module doc.
pub const END_GAP_CUTOFF_MI: [(f64, f64); 4] =
    [(21.0, 1.0), (32.0, 2.0), (47.0, 2.0), (f64::INFINITY, 2.0)];

/// The cutoff for an end gap beside `reading`.
pub fn end_gap_cutoff_mi(reading: f64) -> f64 {
    END_GAP_CUTOFF_MI
        .iter()
        .find(|(upper, _)| reading <= *upper)
        .map_or(0.0, |(_, cutoff)| *cutoff)
}

/// Miles of the reading `mph` on the street beside run `k`, walking away
/// from it on `side` (-1 before, 1 after): runs of that reading, and the
/// gaps between two of them, which rule 3 fills with it.
fn reading_run_mi(runs: &[Run], starts: &[f64], k: usize, side: isize, mph: f64) -> f64 {
    let at = |j: isize| usize::try_from(j).ok().and_then(|j| runs.get(j));
    let mut miles = 0.0;
    let mut j = k as isize + side;
    while let Some(run) = at(j) {
        let carries = match run.reading {
            Some(r) => r == mph,
            None => at(j + side).is_some_and(|next| next.reading == Some(mph)),
        };
        if !carries {
            break;
        }
        miles += starts[run.end] - starts[run.start];
        j += side;
    }
    miles
}

/// A stretch: a run of edges with one reading, or none.
#[derive(Clone, Copy, Debug)]
struct Run {
    start: usize,
    end: usize,
    reading: Option<f64>,
}

/// One stretch's limit, before the short-run fold.
#[derive(Clone, Copy, Debug)]
struct Filled {
    from_mi: f64,
    miles: f64,
    mph: f64,
    source: LimitSource,
    basis: Option<LimitBasis>,
    input: Option<SpanInput>,
}

/// The spans of one street, first span at 0.0. `fallback_mph` is the
/// assumed figure where no statute applies (`segments::resolve_speed` of no
/// reading: 25 named, 15 nameless). Never empty for a street with edges.
pub fn street_spans(
    edges: &[SpanEdge],
    limits: &LimitTable,
    state: &str,
    fallback_mph: f64,
    counts: &mut SpanCounts,
) -> Vec<LimitSpan> {
    let untagged = |part: &[SpanEdge]| {
        let mut place = StretchPlace {
            fallback_mph,
            ..StretchPlace::default()
        };
        for edge in part {
            if edge.in_town {
                place.town_mi += edge.miles;
            } else {
                place.rural_mi += edge.miles;
                if edge.major {
                    place.major_mi += edge.miles;
                }
            }
        }
        street_limit(&place, limits, state)
    };
    let mut runs: Vec<Run> = Vec::new();
    for (i, edge) in edges.iter().enumerate() {
        match runs.last_mut() {
            Some(run) if run.reading == edge.reading => run.end = i + 1,
            _ => runs.push(Run {
                start: i,
                end: i + 1,
                reading: edge.reading,
            }),
        }
    }
    let mut starts = Vec::with_capacity(edges.len() + 1);
    starts.push(0.0);
    for edge in edges {
        starts.push(starts[starts.len() - 1] + edge.miles);
    }
    let mut filled: Vec<Filled> = Vec::with_capacity(runs.len());
    for (k, run) in runs.iter().enumerate() {
        let part = &edges[run.start..run.end];
        let (mph, source, basis, input) = match run.reading {
            Some(mph) => (mph, LimitSource::Read, None, None),
            None => {
                let before = k.checked_sub(1).and_then(|j| runs[j].reading);
                let after = runs.get(k + 1).and_then(|r| r.reading);
                match (before, after) {
                    (Some(a), Some(b)) if a == b => (
                        a,
                        LimitSource::Derived,
                        None,
                        Some(SpanInput::SameReadingBothSides),
                    ),
                    (Some(a), Some(b)) => (
                        a.min(b),
                        LimitSource::Derived,
                        None,
                        Some(SpanInput::LowerReadingBothSides),
                    ),
                    (Some(a), None) | (None, Some(a)) => {
                        let gap = starts[run.end] - starts[run.start];
                        let side = if before.is_some() { -1 } else { 1 };
                        let reading_mi = reading_run_mi(&runs, &starts, k, side, a);
                        if gap > end_gap_cutoff_mi(a) {
                            counts.end_gaps_past_cutoff += 1;
                        } else if gap > reading_mi {
                            counts.end_gaps_longer_than_reading += 1;
                        }
                        if gap <= end_gap_cutoff_mi(a) && gap <= reading_mi {
                            counts.end_gaps_to_reading += 1;
                            (
                                a,
                                LimitSource::Derived,
                                None,
                                Some(SpanInput::EndGapAdjacentReading),
                            )
                        } else {
                            counts.end_gaps_to_statute += 1;
                            let (mph, source, basis) = untagged(part);
                            (mph, source, basis, None)
                        }
                    }
                    _ => {
                        let (mph, source, basis) = untagged(part);
                        (mph, source, basis, None)
                    }
                }
            }
        };
        filled.push(Filled {
            from_mi: starts[run.start],
            miles: starts[run.end] - starts[run.start],
            mph,
            source,
            basis,
            input,
        });
    }
    fold_short(&mut filled, counts);
    let mut spans: Vec<LimitSpan> = Vec::new();
    for f in &filled {
        let span = LimitSpan {
            at_mi: round_py_n(f.from_mi, 2),
            mph: f.mph,
            source: f.source,
            basis: f.basis,
            input: f.input,
        };
        match spans.last() {
            Some(last)
                if (last.mph, last.source, last.basis, last.input)
                    == (span.mph, span.source, span.basis, span.input) => {}
            // A span that rounds to no length gives way to the next. Past
            // the fold every run is 420 feet or longer, so this is only a
            // safeguard.
            Some(last) if span.at_mi <= last.at_mi => {
                if let Some(last) = spans.last_mut() {
                    *last = span;
                }
            }
            _ => spans.push(span),
        }
    }
    if let Some(first) = spans.first_mut() {
        first.at_mi = 0.0;
    }
    spans
}

/// Rule 5: a run of one limit shorter than [`TURNAROUND_MAX_MI`] takes the
/// lower limit beside it, shortest first, until none is left or the street
/// has one limit.
fn fold_short(filled: &mut [Filled], counts: &mut SpanCounts) {
    loop {
        // Runs of one limit: (first stretch, end stretch, miles).
        let mut groups: Vec<(usize, usize, f64)> = Vec::new();
        for (i, f) in filled.iter().enumerate() {
            match groups.last_mut() {
                Some(g) if filled[g.0].mph == f.mph => {
                    g.1 = i + 1;
                    g.2 += f.miles;
                }
                _ => groups.push((i, i + 1, f.miles)),
            }
        }
        if groups.len() < 2 {
            return;
        }
        let shortest = groups
            .iter()
            .enumerate()
            .filter(|(_, g)| g.2 < TURNAROUND_MAX_MI)
            .min_by(|a, b| a.1 .2.total_cmp(&b.1 .2).then(a.0.cmp(&b.0)));
        let Some((k, &(first, end, _))) = shortest else {
            return;
        };
        let beside = [k.checked_sub(1), Some(k + 1)]
            .into_iter()
            .flatten()
            .filter_map(|j| groups.get(j))
            .map(|g| filled[g.0].mph)
            .fold(f64::INFINITY, f64::min);
        for f in &mut filled[first..end] {
            f.mph = beside;
            f.source = LimitSource::Derived;
            f.basis = None;
            f.input = Some(SpanInput::ShortStretch);
        }
        counts.short_folded += 1;
    }
}

/// The limit keys of a written segment and of each written change.
const SPAN_KEYS: [&str; 4] = ["limit_mph", "limit_source", "limit_basis", "limit_input"];

/// The written spans of a segment `row`, as (at_mi, the change's limit
/// keys): the segment's own limit at 0.0, then its `limit_changes`.
fn written_spans(row: &Value) -> Vec<(f64, crate::pyjson::Object)> {
    let keys = |v: &Value| {
        let mut out = crate::pyjson::Object::new();
        for key in SPAN_KEYS {
            if let Some(x) = v.get(key).filter(|x| !matches!(x, Value::Null)) {
                out.insert(key, x.clone());
            }
        }
        out
    };
    let mut spans = vec![(0.0, keys(row))];
    for change in row
        .get("limit_changes")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
    {
        if let Some(at) = change.get("at_mi").and_then(Value::as_f64) {
            spans.push((at, keys(change)));
        }
    }
    spans
}

/// Copy the limit of the stretch `start..start + miles` of the written
/// segment `from` onto `onto`: the span in force at `start`, and every
/// change inside the stretch, measured from its start. A chain matched to
/// a recovered path takes its limits this way (`chain_match::adopt`).
pub fn adopt_spans(from: &Value, start: f64, miles: f64, onto: &mut crate::pyjson::Object) {
    let spans = written_spans(from);
    let at_start = spans
        .iter()
        .rev()
        .find(|(at, _)| *at <= start + 1e-9)
        .or(spans.first());
    for key in SPAN_KEYS.iter().chain(["limit_changes"].iter()) {
        onto.remove(key);
    }
    if let Some((_, fields)) = at_start {
        for (key, value) in fields.iter() {
            onto.insert(key.clone(), value.clone());
        }
    }
    let changes: Vec<Value> = spans
        .iter()
        .filter(|(at, _)| *at > start + 1e-9 && *at < start + miles - 1e-9)
        .map(|(at, fields)| {
            let mut out = crate::pyjson::Object::new();
            out.insert("at_mi", round_py_n(at - start, 2).into());
            for (key, value) in fields.iter() {
                out.insert(key.clone(), value.clone());
            }
            Value::Object(out)
        })
        .collect();
    if !changes.is_empty() {
        onto.insert("limit_changes", changes.into());
    }
}

#[cfg(test)]
#[path = "street_spans_tests.rs"]
mod tests;
