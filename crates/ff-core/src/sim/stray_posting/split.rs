//! A held run split at its costly bends: each one keeps the run's own low
//! posting over the bend and the road the truck needs to shed the held limit
//! down to that posting before it; every other mile is held.
//!
//! The coordinator's review, 2026-12-08: the runs left whole for one ramp
//! at one end kept the truck under 50 for miles (Albany to Hartford on I-90,
//! 45 for 16.6 miles behind a ramp at its start).

use crate::settings::TIME_SCALE_FALLBACK;
use crate::sim::road_event_pacing::SPOKEN_CHARS_PER_REAL_S;
use crate::sim::trip::{LIMIT_WARNING_MAX_LEAD_MI, LIMIT_WARNING_REAL_S, PACENOTE_MIN_LEAD_MI};
use crate::sim::trip_models::approach_shed_mi;

use super::{BendSpan, LowRun};

/// The raise line's characters without its number (`Trip::check_speed_limit`).
const RAISE_LINE_CHARS: usize = 23;

/// A stretch of a run that keeps its own posting, for the bend at `bend`
/// (an index into the bends given; the first, where kept pieces merged).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeptPiece {
    pub from_mi: f64,
    pub to_mi: f64,
    pub bend: usize,
}

/// A run split at its costly bends: the held pieces, and the kept ones.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Split {
    pub held: Vec<(f64, f64)>,
    pub kept: Vec<KeptPiece>,
}

/// Whether a bend costs the truck at `held` and lies where it governs the
/// run: overlapping it, or past it closer than the truck needs to shed
/// `held` to the bend's speed.
pub fn bend_governs(b: &BendSpan, run: &LowRun, held: f64) -> bool {
    b.safe_mph < held
        && b.to_mi >= run.from_mi
        && (b.from_mi <= run.to_mi || b.from_mi - run.to_mi < approach_shed_mi(held, b.safe_mph))
}

/// The shortest held piece worth a raise and a drop, in miles, at `held_mph`.
///
/// DERIVED from the speech timing at Standard pace (20x), the default. A
/// truck coming out of a kept piece into a held one hears "Speed limit
/// raised to 65." (`Trip::check_speed_limit`); the next kept piece's
/// "Speed limit drops to 45 in ..." fires its lead ahead of the boundary
/// (`Trip::limit_drop_warning_lead_mi`: 18 real seconds at the truck's pace,
/// from 0.33 to 5 miles; at 20x and 50 mph or more, 5 miles). The raise must
/// be spoken out (its characters at 13 a second) before the drop warning
/// starts, so the piece runs the lead plus the road the truck covers while
/// the raise is spoken: 5.53 miles at 50, 5.80 at 75. Standard is the
/// settings' fallback pace, 20x.
pub fn min_held_piece_mi(held_mph: f64) -> f64 {
    let held_mph = held_mph.max(1.0);
    let mi_per_real_s = held_mph * TIME_SCALE_FALLBACK / 3600.0;
    let lead = PACENOTE_MIN_LEAD_MI
        .max((LIMIT_WARNING_REAL_S * mi_per_real_s).min(LIMIT_WARNING_MAX_LEAD_MI));
    // The raise line, "Speed limit raised to 65.": 23 characters and the
    // number's digits.
    let digits = held_mph.round().to_string().len();
    let speaking_s = (RAISE_LINE_CHARS + digits) as f64 / SPOKEN_CHARS_PER_REAL_S;
    lead + speaking_s * mi_per_real_s
}

/// Splits `run`, held at `held`, at the bends that govern it. `posting(m)` is
/// the run's own limit at a mile inside it. A held piece between two kept
/// ones shorter than `min_piece` (a function of the held limit) stays at
/// the run's posting.
pub fn split_run(
    run: &LowRun,
    held: f64,
    bends: &[BendSpan],
    posting: &dyn Fn(f64) -> f64,
    min_piece: &dyn Fn(f64) -> f64,
) -> Split {
    let mut kept: Vec<KeptPiece> = Vec::new();
    for (i, b) in bends.iter().enumerate() {
        if !bend_governs(b, run, held) {
            continue;
        }
        let (from, to) = if b.from_mi <= run.to_mi {
            let low = posting(b.from_mi.clamp(run.from_mi, run.to_mi));
            (b.from_mi - approach_shed_mi(held, low), b.to_mi)
        } else {
            // Past the run: the kept piece runs to its end, and starts where
            // the truck must begin shedding for the bend.
            let low = posting(run.to_mi);
            let shed = approach_shed_mi(held, low).max(approach_shed_mi(held, b.safe_mph));
            (b.from_mi - shed, run.to_mi)
        };
        kept.push(KeptPiece {
            from_mi: from.clamp(run.from_mi, run.to_mi),
            to_mi: to.clamp(run.from_mi, run.to_mi),
            bend: i,
        });
    }
    if kept.is_empty() {
        return Split {
            held: vec![(run.from_mi, run.to_mi)],
            kept,
        };
    }
    let mut kept = merge(kept);
    // A held piece between two kept ones too short to be worth its raise
    // and the drop after it stays low. A piece at either end of the run has
    // only one of the two lines: the neighbour's side carries no change, or
    // a change the same way.
    let shortest = min_piece(held);
    let interior = |a: f64, b: f64| a > run.from_mi + 1e-9 && b < run.to_mi - 1e-9;
    loop {
        let pieces = complement(run, &kept);
        let Some(&(a, b)) = pieces
            .iter()
            .find(|(a, b)| interior(*a, *b) && b - a < shortest)
        else {
            return Split { held: pieces, kept };
        };
        let bend = kept
            .iter()
            .min_by(|x, y| gap(x, a, b).total_cmp(&gap(y, a, b)))
            .map_or(0, |k| k.bend);
        kept.push(KeptPiece {
            from_mi: a,
            to_mi: b,
            bend,
        });
        kept = merge(kept);
    }
}

fn gap(k: &KeptPiece, a: f64, b: f64) -> f64 {
    (k.from_mi - b).abs().min((a - k.to_mi).abs())
}

/// Kept pieces that touch or overlap are one, in route order.
fn merge(mut kept: Vec<KeptPiece>) -> Vec<KeptPiece> {
    kept.sort_by(|a, b| a.from_mi.total_cmp(&b.from_mi));
    let mut out: Vec<KeptPiece> = Vec::new();
    for k in kept {
        if let Some(last) = out.last_mut() {
            if k.from_mi <= last.to_mi + 1e-9 {
                last.to_mi = last.to_mi.max(k.to_mi);
                continue;
            }
        }
        out.push(k);
    }
    out
}

/// The run's miles outside the kept pieces.
fn complement(run: &LowRun, kept: &[KeptPiece]) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let mut at = run.from_mi;
    for k in kept {
        if k.from_mi > at + 1e-9 {
            out.push((at, k.from_mi));
        }
        at = at.max(k.to_mi);
    }
    if run.to_mi > at + 1e-9 {
        out.push((at, run.to_mi));
    }
    out
}
