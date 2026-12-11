//! One leg's ground profile from an elevation model, and the measures the
//! comparison reads off a grade profile.

use std::collections::BTreeMap;

use super::super::osm::geo::{LegLine, M_PER_MI};
use super::super::reroute::grades;
use super::mask::{self, Structures};
use super::model::{Models, Source};
use super::snap::Roads;
use crate::util::Result;

/// A leg's profile read from the models.
pub struct Profile {
    /// `(lon, lat)` road points, at most [`grades::ELEVATION_STEP_MI`] apart.
    pub dense: Vec<(f64, f64)>,
    /// Leg miles at each point.
    pub at_mi: Vec<f64>,
    /// Ground heights in feet, structures bridged over.
    pub heights: Vec<f64>,
    /// The heights as read, before structures were bridged.
    pub raw: Vec<f64>,
    /// 0 ground, 1 bridge, 2 tunnel, 3 a lone reading no road holds
    /// ([`SPIKE_PCT`]).
    pub mask: Vec<u8>,
    /// How many points each model answered; `None` counts holes filled from
    /// their neighbours.
    pub sources: BTreeMap<Option<Source>, usize>,
    /// `(lat, lon)` where each height was read: on the leg's own road, or
    /// the archived point where the road was not found ([`Self::snap_m`]).
    pub read_at: Vec<(f64, f64)>,
    /// How far each point moved onto the road; `None` where it kept its
    /// archived place.
    pub snap_m: Vec<Option<f64>>,
}

/// The leg's own road, for reading heights on it.
pub struct OnRoad<'a> {
    pub roads: &'a Roads,
    pub keys: &'a [String],
    /// A point farther than this from the road keeps its archived place.
    pub limit_m: f64,
}

impl Profile {
    pub fn read(
        line: &LegLine,
        miles: f64,
        models: &Models,
        structures: &Structures,
        on_road: Option<&OnRoad>,
    ) -> Result<Self> {
        let coords: Vec<(f64, f64)> = line.points.iter().map(|&(lat, lon)| (lon, lat)).collect();
        let dense = grades::densify(&coords, grades::ELEVATION_STEP_MI);
        let cum = super::super::reroute::shape::cumulative_m(&dense);
        let total_mi = cum.last().copied().unwrap_or(0.0) / M_PER_MI;
        let scale = if total_mi > 0.0 && miles > 0.0 {
            miles / total_mi
        } else {
            1.0
        };
        let at_mi: Vec<f64> = cum.iter().map(|m| m / M_PER_MI * scale).collect();
        let latlon: Vec<(f64, f64)> = dense.iter().map(|&(lon, lat)| (lat, lon)).collect();
        let snaps: Vec<Option<super::snap::Snap>> = match on_road {
            Some(r) => r
                .roads
                .nearest(&latlon, r.keys)
                .into_iter()
                .map(|s| s.filter(|s| s.dist_m <= r.limit_m))
                .collect(),
            None => vec![None; latlon.len()],
        };
        let snap_m: Vec<Option<f64>> = snaps.iter().map(|s| s.map(|s| s.dist_m)).collect();
        let read_at: Vec<(f64, f64)> = snaps
            .iter()
            .zip(&latlon)
            .map(|(s, &p)| s.map_or(p, |s| s.at))
            .collect();
        let mut sources = BTreeMap::new();
        let mut read: Vec<Option<f64>> = Vec::with_capacity(dense.len());
        for &(lat, lon) in &read_at {
            let h = models.height_ft(lat, lon)?;
            *sources.entry(h.map(|x| x.1)).or_insert(0) += 1;
            read.push(h.map(|x| x.0));
        }
        let raw = fill_holes(&read, &cum);
        let mut mask = structures.mask(&read_at);
        mark_spikes(&raw, &mut mask, &cum);
        let heights = mask::bridge_over(&raw, &mask, &cum);
        Ok(Self {
            dense,
            at_mi,
            heights,
            raw,
            mask,
            sources,
            read_at,
            snap_m,
        })
    }

    /// Miles of the leg on a bridge and in a tunnel.
    pub fn structure_miles(&self) -> (f64, f64) {
        let mut out = (0.0, 0.0);
        for i in 1..self.at_mi.len() {
            let run = self.at_mi[i] - self.at_mi[i - 1];
            match self.mask[i] {
                1 => out.0 += run,
                2 => out.1 += run,
                _ => {}
            }
        }
        out
    }

    /// The share of points that kept their archived place.
    pub fn fallback_share(&self) -> f64 {
        let n = self.snap_m.len().max(1) as f64;
        self.snap_m.iter().filter(|s| s.is_none()).count() as f64 / n
    }
}

/// A lone reading is not the road when the slope to each neighbour exceeds
/// this, in opposite directions: no public highway in Canada or Alaska is
/// built anywhere near it (the steepest published grades are 10 to 13
/// percent, on the Dalton), so a reading that rises and falls this much
/// between two tenth-of-a-mile neighbours is the model catching a cut, a
/// gully or a structure beside the road.
pub const SPIKE_PCT: f64 = 20.0;

/// Mark lone spikes and pits ([`SPIKE_PCT`]) as 3, to be bridged over like a
/// structure. Points already masked, and the ends, are left alone.
fn mark_spikes(raw: &[f64], mask: &mut [u8], cum_m: &[f64]) {
    for i in 1..raw.len().saturating_sub(1) {
        if mask[i] != 0 {
            continue;
        }
        let run_in = (cum_m[i] - cum_m[i - 1]) / FT_TO_M;
        let run_out = (cum_m[i + 1] - cum_m[i]) / FT_TO_M;
        if run_in <= 0.0 || run_out <= 0.0 {
            continue;
        }
        let slope_in = (raw[i] - raw[i - 1]) / run_in * 100.0;
        let slope_out = (raw[i + 1] - raw[i]) / run_out * 100.0;
        if slope_in * slope_out < 0.0 && slope_in.abs().min(slope_out.abs()) > SPIKE_PCT {
            mask[i] = 3;
        }
    }
}

const FT_TO_M: f64 = 0.3048;

/// Holes (no model answered) filled along the road from the nearest
/// readings either side; a profile with no reading at all stays zero.
fn fill_holes(read: &[Option<f64>], cum: &[f64]) -> Vec<f64> {
    let mask: Vec<u8> = read.iter().map(|h| u8::from(h.is_none())).collect();
    let base: Vec<f64> = read.iter().map(|h| h.unwrap_or(0.0)).collect();
    mask::bridge_over(&base, &mask, cum)
}

/// A grade profile as a grade every tenth of a mile.
pub fn tenths(segments: &[(f64, f64, f64)], miles: f64) -> Vec<f64> {
    let n = (miles / 0.1).round().max(1.0) as usize;
    (0..n)
        .map(|i| {
            let m = (i as f64 + 0.5) * 0.1;
            segments
                .iter()
                .find(|s| s.0 <= m && m < s.1)
                .or_else(|| segments.last().filter(|s| m >= s.1))
                .map_or(0.0, |s| s.2)
        })
        .collect()
}

/// The mean grade over each one-mile window, centred on every tenth.
pub fn mile_means(t: &[f64]) -> Vec<f64> {
    let n = t.len();
    (0..n)
        .map(|i| {
            let lo = i.saturating_sub(5);
            let hi = (i + 5).min(n);
            t[lo..hi].iter().sum::<f64>() / (hi - lo) as f64
        })
        .collect()
}

/// What the comparison reports for one profile.
#[derive(Debug, Clone, Copy, Default)]
pub struct Measures {
    pub climb_ft: f64,
    pub descent_ft: f64,
    /// The steepest one-mile mean grade, signed (a->b).
    pub steepest_mile: f64,
    pub steepest_at: f64,
}

pub fn measures(t: &[f64]) -> Measures {
    let mut m = Measures::default();
    for g in t {
        let rise = g / 100.0 * 0.1 * 5280.0;
        if rise > 0.0 {
            m.climb_ft += rise;
        } else {
            m.descent_ft -= rise;
        }
    }
    for (i, g) in mile_means(t).into_iter().enumerate() {
        if g.abs() > m.steepest_mile.abs() {
            m.steepest_mile = g;
            m.steepest_at = i as f64 * 0.1;
        }
    }
    m
}

/// Where two profiles part: miles whose one-mile mean grades differ by
/// more than `margin` points, and the worst such place.
pub fn disagreement(a: &[f64], b: &[f64], margin: f64) -> (f64, f64, f64) {
    let (ma, mb) = (mile_means(a), mile_means(b));
    let mut miles = 0.0;
    let (mut worst, mut worst_at) = (0.0f64, 0.0);
    for i in 0..ma.len().min(mb.len()) {
        let d = ma[i] - mb[i];
        if d.abs() > margin {
            miles += 0.1;
        }
        if d.abs() > worst.abs() {
            worst = d;
            worst_at = i as f64 * 0.1;
        }
    }
    (miles, worst, worst_at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lone_spike_is_bridged_and_a_steep_road_is_not() {
        let cum: Vec<f64> = (0..6).map(|i| f64::from(i) * 160.9).collect();
        // A 226 ft pit one reading wide, as near Coquihalla Summit.
        let raw = [3880.0, 3864.0, 3815.0, 3589.0, 3771.0, 3788.0];
        let mut mask = vec![0u8; raw.len()];
        mark_spikes(&raw, &mut mask, &cum);
        assert_eq!(mask, [0, 0, 0, 3, 0, 0]);
        // A steady 12 percent climb is road.
        let climb: Vec<f64> = (0..6).map(|i| f64::from(i) * 63.4).collect();
        let mut mask = vec![0u8; climb.len()];
        mark_spikes(&climb, &mut mask, &cum);
        assert!(mask.iter().all(|&m| m == 0));
    }

    #[test]
    fn tenths_and_measures_read_a_climb_and_a_drop() {
        let segs = [(0.0, 1.0, 5.0), (1.0, 3.0, 0.0), (3.0, 4.0, -6.0)];
        let t = tenths(&segs, 4.0);
        assert_eq!(t.len(), 40);
        let m = measures(&t);
        assert!((m.climb_ft - 264.0).abs() < 0.01, "{m:?}");
        assert!((m.descent_ft - 316.8).abs() < 0.01, "{m:?}");
        assert!((m.steepest_mile + 6.0).abs() < 0.01, "{m:?}");
    }

    #[test]
    fn disagreement_counts_only_past_the_margin() {
        let a = vec![0.0; 50];
        let mut b = vec![0.0; 50];
        for g in b.iter_mut().skip(20).take(20) {
            *g = 4.0;
        }
        let (miles, worst, _) = disagreement(&a, &b, 2.0);
        assert!(miles > 1.0 && miles < 2.5, "{miles}");
        assert!((worst + 4.0).abs() < 1e-9);
    }
}

/// Grade segments by the grade builder's rule ([`grades::segments`]), with
/// one change: a run of hills or mountain intervals also ends where the
/// grade turns from up to down. The builder groups same-terrain intervals
/// and averages them, so a climb and the descent beyond its crest averaged
/// to nothing: Atigun Pass, 9.5 percent up and 9.4 down, stored as 4.4
/// miles at 1.4 percent. Flat runs still merge, up or down.
pub fn crest_segments(samples: &[(f64, f64)], leg_miles: f64) -> Vec<grades::Segment> {
    let base = grades::segments(samples, leg_miles);
    if samples.len() < 3 {
        return base;
    }
    // Re-run the builder's intervals, keyed on terrain and direction.
    let relief = |lo: f64, hi: f64| {
        let (mut min, mut max) = (f64::INFINITY, f64::NEG_INFINITY);
        for &(at, e) in samples {
            if lo <= at && at <= hi {
                min = min.min(e);
                max = max.max(e);
            }
        }
        if min.is_finite() {
            max - min
        } else {
            0.0
        }
    };
    let intervals: Vec<(f64, f64, f64, &'static str)> = samples
        .windows(2)
        .map(|w| {
            let run = (w[1].0 - w[0].0).max(0.1);
            let grade = (w[1].1 - w[0].1) / (run * 5280.0) * 100.0;
            let r = relief(w[0].0 - RELIEF_WINDOW_MI, w[1].0 + RELIEF_WINDOW_MI);
            (w[0].0, w[1].0, grade, grades::terrain_for(grade, r))
        })
        .collect();
    let key = |g: f64, t: &str| {
        (
            t.to_string(),
            if t == "flat" { 0 } else { g.signum() as i8 },
        )
    };
    let mut out = Vec::new();
    let mut run: Vec<(f64, f64, f64, &'static str)> = vec![intervals[0]];
    for &iv in &intervals[1..] {
        let last = run[run.len() - 1];
        if key(iv.2, iv.3) == key(last.2, last.3) {
            run.push(iv);
        } else {
            out.push(close(&run));
            run = vec![iv];
        }
    }
    out.push(close(&run));
    out
}

/// The builder's relief window, either side of an interval (miles).
const RELIEF_WINDOW_MI: f64 = 5.0;

fn close(run: &[(f64, f64, f64, &'static str)]) -> grades::Segment {
    let mean = run.iter().map(|r| r.2).sum::<f64>() / run.len() as f64;
    grades::Segment {
        start_mi: ff_core::pyfmt::round_py_n(run[0].0, 1),
        end_mi: ff_core::pyfmt::round_py_n(run[run.len() - 1].1, 1),
        avg_grade_pct: ff_core::pyfmt::round_py_n(mean, 2).clamp(-14.0, 14.0),
        terrain: run[0].3,
    }
}

#[cfg(test)]
mod crest_tests {
    use super::*;

    #[test]
    fn a_pass_keeps_its_climb_and_its_descent() {
        // Two miles up at 9 percent, two miles down at 9 percent.
        let mut samples = Vec::new();
        for i in 0..=16 {
            let at = i as f64 * 0.25;
            let up = at.min(2.0);
            let down = (at - 2.0).max(0.0);
            samples.push((at, 3000.0 + (up - down) * 5280.0 * 0.09));
        }
        let old = grades::segments(&samples, 4.0);
        assert!(old.iter().all(|s| s.avg_grade_pct.abs() < 1.0), "{old:?}");
        let new = crest_segments(&samples, 4.0);
        assert_eq!(new.len(), 2, "{new:?}");
        assert!(
            (new[0].avg_grade_pct - 9.0).abs() < 0.1 && (new[1].avg_grade_pct + 9.0).abs() < 0.1
        );
    }
}
