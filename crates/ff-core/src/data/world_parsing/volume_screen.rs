//! A traffic count that contradicts the road it sits on, screened at load.
//!
//! Traffic on one road is conserved between junctions: a 5-mile window that
//! carries under a third of what the windows on both sides carry, while
//! those two agree with each other, says most of the road's traffic left
//! and came back within ten miles. Real roads do not do that; a count
//! table matched to the wrong road does (a parallel street, a crossing
//! route caught at a junction). The threshold is the build tools' own
//! carry-across rule (`hpms-traffic`, `ca-traffic`: under 0.35 of the lower
//! neighbour, neighbours within a factor of two), applied again here because
//! a window's raw median can pass the rule before rounding and fail it
//! after.
//!
//! Measured on the map of 2026-12-09: 75 of 15,189 interior samples (0.5%)
//! hit it, 73 of them in HPMS bakes (Sherman to McKinney, mile 10, read
//! 1,500 between 46,000 and 51,000) and 2 in the provincial tables. A lone
//! spike is NOT screened: a rural road through a town really does carry
//! several times its neighbours for one window.
//!
//! Screened at LOAD, never edited out of the bake: the stored sample keeps
//! what the table said, and the loader carries the previous window's volume
//! across it.

use crate::data::world_models::TrafficVolumeSample;
use crate::pyfmt::fmt_f;

/// A window under this share of its lower neighbour is a lone dip.
pub const LONE_DIP_RATIO: f64 = 0.35;
/// Neighbours agree when the higher is at most this many times the lower.
pub const NEIGHBOURS_AGREE: f64 = 2.0;

/// Carry the previous volume across every lone dip between agreeing
/// neighbours. `samples` are ordered along the leg.
pub fn screen_lone_dips(
    mut samples: Vec<TrafficVolumeSample>,
    from_city: &str,
    to_city: &str,
) -> Vec<TrafficVolumeSample> {
    for i in 1..samples.len().saturating_sub(1) {
        let (prev, next) = (samples[i - 1].aadt, samples[i + 1].aadt);
        let lo = prev.min(next);
        let hi = prev.max(next);
        if lo > 0.0 && samples[i].aadt < LONE_DIP_RATIO * lo && hi <= NEIGHBOURS_AGREE * lo {
            log::warn!(
                "{} to {}: traffic sample at mile {} reads {} between {} and {}; \
                 carrying {} across it",
                from_city,
                to_city,
                fmt_f(samples[i].at_mi, 1),
                fmt_f(samples[i].aadt, 0),
                fmt_f(prev, 0),
                fmt_f(next, 0),
                fmt_f(prev, 0)
            );
            samples[i].aadt = prev;
        }
    }
    samples
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(at_mi: f64, aadt: f64) -> TrafficVolumeSample {
        TrafficVolumeSample {
            at_mi,
            aadt,
            lanes: 2,
            source: String::new(),
        }
    }

    #[test]
    fn a_lone_dip_between_agreeing_neighbours_is_carried_across() {
        let out = screen_lone_dips(
            vec![s(5.0, 46000.0), s(10.0, 1500.0), s(15.0, 51000.0)],
            "a",
            "b",
        );
        assert_eq!(out[1].aadt, 46000.0);
    }

    #[test]
    fn a_spike_a_step_and_disagreeing_neighbours_stay() {
        let spike = vec![s(0.0, 10000.0), s(5.0, 45000.0), s(10.0, 11000.0)];
        assert_eq!(screen_lone_dips(spike.clone(), "a", "b"), spike);
        let step = vec![s(0.0, 40000.0), s(5.0, 9000.0), s(10.0, 8000.0)];
        assert_eq!(screen_lone_dips(step.clone(), "a", "b"), step);
        let apart = vec![s(0.0, 40000.0), s(5.0, 5000.0), s(10.0, 90000.0)];
        assert_eq!(screen_lone_dips(apart.clone(), "a", "b"), apart);
    }
}
