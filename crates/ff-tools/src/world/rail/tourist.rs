//! Tourist railroads (director, 2026-12-30). A line a source marks tourist
//! whose every train is a passenger train is a tourist railway, and the
//! verdict spreads along the railroad: every piece of the same railroad,
//! the segment's `operator`, that carries the tourist mark runs no trains
//! too. The Durango and Silverton is the case: one of its thirteen pieces
//! counts passenger trains equal to its total, the rest read "freight" or
//! "shared" with no passenger count.
//!
//! A railroad whose tourist-marked pieces are fewer than half its pieces
//! is not a tourist railroad, so nothing spreads there: BNSF lends two
//! pieces near Duluth to the North Shore Scenic but runs freight on the
//! rest, and only the piece that counts passenger trains alone is quiet.

use std::collections::BTreeMap;

use super::export::{Export, Segment};

/// The tourist mark.
fn marked(s: &Segment) -> bool {
    s.passenger.iter().any(|p| p == "tourist")
}

/// Every train a passenger train, on a piece marked tourist.
pub fn tourist_only(s: &Segment) -> bool {
    marked(s)
        && s.trains_per_day.as_ref().is_some_and(|t| {
            let all = t.day.unwrap_or(0.0) + t.night.unwrap_or(0.0);
            t.passenger.is_some_and(|p| p > 0.0 && p >= all)
        })
}

/// Mark every tourist piece of each tourist railroad as heritage, named
/// `tourist_passenger_only`. Returns `(operator, pieces marked)` for each
/// railroad touched, and the railroads left alone.
pub fn spread(export: &mut Export) -> (Vec<(String, usize)>, Vec<String>) {
    let mut pieces: BTreeMap<String, (usize, usize, bool)> = BTreeMap::new();
    for s in &export.segments {
        let Some(op) = s.operator.clone() else {
            continue;
        };
        let e = pieces.entry(op).or_default();
        e.0 += 1;
        e.1 += usize::from(marked(s));
        e.2 |= tourist_only(s);
    }
    let mut touched = Vec::new();
    let mut left = Vec::new();
    for (op, (all, tourist, any_only)) in &pieces {
        if !any_only {
            continue;
        }
        if tourist * 2 < *all {
            left.push(format!("{op} ({tourist} of {all} pieces marked tourist)"));
            continue;
        }
        let mut n = 0;
        for s in export.segments.iter_mut() {
            if s.operator.as_deref() == Some(op.as_str()) && marked(s) && s.heritage.is_none() {
                s.heritage = Some("tourist_passenger_only".into());
                n += 1;
            }
        }
        touched.push((op.clone(), n));
    }
    (touched, left)
}
