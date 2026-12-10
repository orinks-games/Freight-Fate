//! The angle of a corner as the router prices it, read the way the spoken
//! cue reads it (`segments::turn_geometry`): bearings taken
//! [`TURN_LOOKOUT_MI`] back along the path and ahead along the new street,
//! not along the one OSM way each edge sits on. A street drawn as several
//! short ways, a slip lane, or a kink just past the junction then gives the
//! router the corner the cue will call and the truck will slow for.
//!
//! Behind the junction the router knows the path it came by. Ahead it does
//! not yet when it turns, so the corner waits ([`Pending`]) until the path
//! has run the lookout past it, or onto another street, and is priced then.

use super::segments::{turn_geometry, Turn, TURN_LOOKOUT_MI};

/// A corner the search has turned but not yet priced: its angle is read
/// once the path has run [`TURN_LOOKOUT_MI`] past it, or its street has
/// ended, which is as far ahead as the cue reads.
#[derive(Clone, Debug)]
pub struct Pending {
    back: Vec<(f64, f64)>,
    ahead: Vec<(f64, f64)>,
    ahead_mi: f64,
    pub in_mph: f64,
    pub out_mph: f64,
}

impl Pending {
    /// A corner at `back[0]`, the junction, with the path behind it.
    pub fn new(back: Vec<(f64, f64)>, in_mph: f64, out_mph: f64) -> Self {
        let ahead = back.first().copied().into_iter().collect();
        Pending {
            back,
            ahead,
            ahead_mi: 0.0,
            in_mph,
            out_mph,
        }
    }

    /// The path runs on to `to`, `miles` further. True once the lookout is
    /// covered and the corner can be read.
    pub fn extend(&mut self, to: Option<(f64, f64)>, miles: f64) -> bool {
        self.ahead.extend(to);
        self.ahead_mi += miles;
        self.ahead_mi >= TURN_LOOKOUT_MI
    }

    /// Which corner waits: its junction, where the path behind it starts,
    /// and its speeds. Never 0, which stands for no corner waiting.
    pub fn key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for (lat, lon) in [self.back.first(), self.back.last()].into_iter().flatten() {
            lat.to_bits().hash(&mut h);
            lon.to_bits().hash(&mut h);
        }
        self.in_mph.to_bits().hash(&mut h);
        self.out_mph.to_bits().hash(&mut h);
        h.finish().max(1)
    }

    pub fn delta(&self) -> f64 {
        corner_delta(&self.back, &self.ahead)
    }
}

/// The signed heading change of a corner, right positive, from `back` (the
/// junction first, then points going back along the path) to `ahead` (the
/// junction first). Zero under the cue's least corner, as the cue reads it.
pub fn corner_delta(back: &[(f64, f64)], ahead: &[(f64, f64)]) -> f64 {
    if back.len() < 2 || ahead.len() < 2 {
        return 0.0;
    }
    let mut coords: Vec<(f64, f64)> = back.iter().rev().copied().collect();
    let junction = coords.len() - 1;
    coords.extend(&ahead[1..]);
    let last = coords.len() - 1;
    match turn_geometry(&coords, junction, 0, last) {
        (Some(Turn::Right), deg) => deg,
        (Some(Turn::Left), deg) => -deg,
        (None, _) => 0.0,
    }
}
