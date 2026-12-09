//! A posting under 50 in the middle of an Interstate leg, with nothing on the
//! road to slow for: the limit the leg's baked route picked up on a business
//! route or a frontage road beside the Interstate, not the Interstate's own.
//!
//! [`crate::sim::through_town`] holds the Interstate's posting where a route
//! passes a city. Past those windows the data still posts an Interstate leg
//! under 50 in short runs: a business route past Grand Junction, a 45 for
//! five miles leaving Chicago on I-65, a 30 on I-70 between Silverthorne and
//! Denver. The owner, 2026-12-08: "speed decreases to 25 for seemingly no
//! reason"; on an Interstate the truck should hold 55 to 70 unless there is
//! a reason to slow.
//!
//! ## The rule
//!
//! DERIVED, the same basis as the windows: AASHTO's Interstate design
//! standard (23 CFR 625.4) sets a minimum design speed of 50 mph, so a
//! limit under [`crate::sim::through_town::THROUGH_TOWN_STREET_MPH`] on an
//! Interstate leg is not the Interstate's posting unless the road gives the
//! truck a reason to slow there. A reason is a bend: a leg's route does take
//! real ramps from one Interstate to another, and a ramp posted 35 is posted
//! for its bend. So a low run is held except where a bend left on the road
//! costs the truck at the held limit (`Trip::place_stray_postings`): each
//! such bend keeps the run's own posting over the bend and the road the
//! truck needs to shed the held limit down to it (`split`).
//!
//! The held limit is DERIVED: the lower of the postings just before and just
//! after the run, and of any posting in a gap it joins across. A run whose
//! neighbour on either side is under 50, or that reaches the end of the leg
//! on streets, is left: nothing says what the Interstate is posted there.
//!
//! What is skipped: miles inside a through-town window or on the origin's
//! driven streets (they answer as a neighbour at their held limit), and
//! miles past the receiver's exit gore, in an in-town arrival's town miles
//! or in Canada (no neighbour there). Only legs whose highway is an
//! Interstate are read; a US route or a state route keeps every limit.
//!
//! ## The bend
//!
//! A bend costs the truck at the held limit where
//! `Trip::stray_bend_safe_mph` is under it: every bend left on the road,
//! connector or mainline, that overlaps the run, or starts past it closer
//! than `trip_models::approach_shed_mi` from the held limit to the bend's
//! speed. Bends in a held run stay on the road. DERIVED from the truck's
//! roll and lane models; the reason the lane answer is the road's steering
//! and not the keyboard's is measured on that function.
//!
//! ## The split
//!
//! DERIVED. A costly bend inside the run keeps the run's posting from
//! `approach_shed_mi(held, posting)` before the bend to its end; one past
//! the run keeps the run's end from where the truck must start shedding for
//! it. Kept pieces that touch are one. A held piece between two kept ones
//! shorter than [`min_held_piece_mi`] stays low: it is derived from the
//! speech timing at Standard pace (the raise, then the drop warning's
//! 5-mile lead), 5.53 miles at 50 and 5.80 at 75. Measured 2026-12-09 over
//! the 841 Interstate legs with no minimum: 44 runs split into 86 held
//! pieces, 26 of them between two kept pieces, the longest of those 5.09
//! miles. Albany to Hartford's 16.6 miles of I-90 at 45 would have seven
//! held pieces between ramps, from 0.01 to 2.88 miles. At
//! Relaxed (10x) the same rule gives 3.6 miles at 65, still over every
//! piece Albany to Hartford has. So the pieces held are the ones at the
//! ends of a run, up to its first ramp's approach and past its last.
//!
//! ## The join gap
//!
//! Two low runs with a short stretch at 50 or more between them are one run
//! ([`STRAY_JOIN_GAP_MI`]), held at the lowest posting around and inside it,
//! so a posting of 50 or more in the gap is never lifted. Calibrated on the
//! data; the measurements are on the constant.

mod split;

pub use split::{bend_governs, min_held_piece_mi, split_run, KeptPiece, Split};

use crate::sim::through_town::THROUGH_TOWN_STREET_MPH;

/// The step the runs are sampled at, the windows' step.
pub const STRAY_STEP_MI: f64 = crate::sim::through_town::THROUGH_TOWN_STEP_MI;

/// A stretch at 50 or more this short or shorter, between two low runs,
/// joins them.
///
/// Calibrated 2026-12-08 over the 841 Interstate legs, each as a
/// single-leg trip. With no joining there are 932 low runs and 109 gaps
/// between two runs on one leg. One gap is 0.5 mile; the next shortest is
/// 1.9. Every join gap from 0.5 to 1.85 gives the same result: 53 runs held
/// (160.7 miles), 44 left for a bend, 834 left for a neighbour, the one
/// joined pair being two runs both left for a bend. At 2 miles three held
/// runs join a run with a costly bend and are lost (8.7 miles); at 3, six.
/// The gap sits inside the plateau, clear of both ends.
pub const STRAY_JOIN_GAP_MI: f64 = 1.0;

/// Edges are found to this, between two samples.
const EDGE_TOLERANCE_MI: f64 = 0.001;

/// What the road reads at a mile, for the run finder.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reading {
    /// The leg's own limit as the trip reads it.
    Road(f64),
    /// A limit already held there (a through-town window, or the origin's
    /// driven streets): it answers as a neighbour and is never in a run.
    Held(f64),
    /// Miles that are no neighbour: past the receiver's exit, or an in-town
    /// arrival's town miles.
    Off,
}

impl Reading {
    fn low(self) -> bool {
        matches!(self, Reading::Road(mph) if mph < THROUGH_TOWN_STREET_MPH)
    }

    fn neighbour(self) -> Option<f64> {
        match self {
            Reading::Road(mph) | Reading::Held(mph) => Some(mph),
            Reading::Off => None,
        }
    }
}

/// Why a low run was left as it reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftFor {
    /// A side reads under 50, or the run reaches the leg's end or miles that
    /// are no neighbour.
    Neighbour,
    /// A bend in it, or just past it, costs the truck at the held limit.
    Bend,
}

/// One run of a leg's miles under 50, joined across short gaps.
#[derive(Debug, Clone, PartialEq)]
pub struct LowRun {
    pub from_mi: f64,
    pub to_mi: f64,
    /// The lowest posting the run reads (for the sweep's report).
    pub lowest_mph: f64,
    /// The limit it would be held at, and the mile that limit was read at;
    /// None where a neighbour is missing or under 50.
    pub held: Option<(f64, f64)>,
}

/// The low runs between `from_mi` and `to_mi` (one leg), sampled every
/// [`STRAY_STEP_MI`], joined across gaps of `join_gap_mi` or less, with each
/// edge found to a thousandth of a mile.
pub fn low_runs(
    from_mi: f64,
    to_mi: f64,
    join_gap_mi: f64,
    read: &dyn Fn(f64) -> Reading,
) -> Vec<LowRun> {
    if to_mi <= from_mi {
        return Vec::new();
    }
    let steps = ((to_mi - from_mi) / STRAY_STEP_MI).ceil() as usize;
    let miles: Vec<f64> = (0..=steps)
        .map(|k| (from_mi + k as f64 * STRAY_STEP_MI).min(to_mi))
        .collect();
    let readings: Vec<Reading> = miles.iter().map(|m| read(*m)).collect();
    // Runs of low samples, as index spans.
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut k = 0;
    while k < readings.len() {
        if readings[k].low() {
            let start = k;
            while k + 1 < readings.len() && readings[k + 1].low() {
                k += 1;
            }
            spans.push((start, k));
        }
        k += 1;
    }
    // Joined across short gaps of road read at 50 or more.
    let mut joined: Vec<(usize, usize)> = Vec::new();
    for span in spans {
        if let Some(last) = joined.last_mut() {
            let gap = &readings[last.1 + 1..span.0];
            let gap_mi = miles[span.0] - miles[last.1] - STRAY_STEP_MI;
            if gap_mi <= join_gap_mi + 1e-9 && gap.iter().all(|r| matches!(r, Reading::Road(_))) {
                last.1 = span.1;
                continue;
            }
        }
        joined.push(span);
    }
    let low_at = |m: f64| read(m).low();
    joined
        .into_iter()
        .map(|(a, b)| {
            let mut lowest = f64::INFINITY;
            let mut held: Option<(f64, f64)> = Some((f64::INFINITY, miles[a]));
            for k in a..=b {
                match readings[k] {
                    Reading::Road(mph) if mph < THROUGH_TOWN_STREET_MPH => {
                        lowest = lowest.min(mph);
                    }
                    Reading::Road(mph) => {
                        // A joined gap: its posting is never lifted.
                        if let Some((h, _)) = held {
                            if mph < h {
                                held = Some((mph, miles[k]));
                            }
                        }
                    }
                    _ => {}
                }
            }
            let before = a.checked_sub(1).and_then(|i| readings[i].neighbour());
            let after = readings.get(b + 1).and_then(|r| r.neighbour());
            held = match (held, before, after) {
                (Some((h, h_at)), Some(x), Some(y)) => {
                    let (n, n_at) = if y < x {
                        (y, miles[b + 1])
                    } else {
                        (x, miles[a - 1])
                    };
                    let (mph, at) = if h < n { (h, h_at) } else { (n, n_at) };
                    (mph >= THROUGH_TOWN_STREET_MPH).then_some((mph, at))
                }
                _ => None,
            };
            let from = if a == 0 {
                miles[a]
            } else {
                edge(miles[a - 1], miles[a], &low_at)
            };
            let to = if b + 1 >= miles.len() {
                miles[b]
            } else {
                edge(miles[b + 1], miles[b], &low_at)
            };
            LowRun {
                from_mi: from,
                to_mi: to,
                lowest_mph: lowest,
                held,
            }
        })
        .collect()
}

/// A bend on the road, for the bend check: its span of route miles and the
/// fastest the truck takes it before it costs anything.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BendSpan {
    pub from_mi: f64,
    pub to_mi: f64,
    pub safe_mph: f64,
}

/// The first bend, in the order given, that costs the truck at `held` and
/// overlaps the run or starts past it closer than the truck needs to shed
/// `held` to the bend's speed (`approach_shed_mi`).
pub fn first_costly_bend(bends: &[BendSpan], run: &LowRun, held: f64) -> Option<usize> {
    bends.iter().position(|b| bend_governs(b, run, held))
}

/// The point between `out` (not low) and `inside` (low) where the road turns
/// low, to [`EDGE_TOLERANCE_MI`], on the outer side: the run covers its
/// whole posting, and at most that much of its neighbour's, which reads the
/// held limit, never above the neighbour's own.
fn edge(mut out: f64, mut inside: f64, low_at: &dyn Fn(f64) -> bool) -> f64 {
    while (inside - out).abs() > EDGE_TOLERANCE_MI {
        let mid = (out + inside) / 2.0;
        if low_at(mid) {
            inside = mid;
        } else {
            out = mid;
        }
    }
    out
}
