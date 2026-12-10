//! Which elevation readings a leg stores (`corridor.elevation_samples`).
//!
//! The game reads a leg's height by drawing a straight line between its
//! stored samples (`ff_core::radio::truck_elevation_ft`, which sets how far
//! the radio reaches). One sample every 25 miles misses every summit, so
//! the line runs under Atigun Pass. The stored set is now: the old
//! 25-mile grid and both ends; the highest reading within
//! [`PASS_REACH_MI`] of each named pass or summit on the leg; then, over
//! and over, the reading farthest from the line through the samples
//! already kept, while that reading is more than [`TOLERANCE_FT`] off it.
//! So no reading on the leg is more than [`TOLERANCE_FT`] from the line
//! the game draws, and every high and low point that stands that far
//! above or below its neighbours is kept.

/// How far the line through the stored samples may miss the ground. Two
/// hundred feet is half a contour interval on the 1:250,000 maps the
/// summit heights in road guides come from, and about one mile of radio
/// reach at the game's horizon rule; finer adds samples no player hears.
pub const TOLERANCE_FT: f64 = 200.0;
/// How far from a named pass's mile its summit may be.
pub const PASS_REACH_MI: f64 = 1.0;
/// The old grid, kept so a flat leg stores what it did.
pub const GRID_MI: f64 = 25.0;

/// Why a sample is stored.
#[derive(Debug, Clone, PartialEq)]
pub enum Why {
    Grid,
    Pass(String),
    Turn,
}

/// The stored samples: indices into the profile, ascending, with why.
pub fn pick(at_mi: &[f64], heights: &[f64], passes: &[(String, f64)]) -> Vec<(usize, Why)> {
    let n = at_mi.len();
    if n == 0 {
        return Vec::new();
    }
    let mut keep: Vec<Option<Why>> = vec![None; n];
    let mut last = f64::NEG_INFINITY;
    for i in 0..n {
        if i == 0 || i == n - 1 || at_mi[i] - last >= GRID_MI {
            keep[i] = Some(Why::Grid);
            last = at_mi[i];
        }
    }
    for (name, mile) in passes {
        let best = (0..n)
            .filter(|&i| (at_mi[i] - mile).abs() <= PASS_REACH_MI)
            .max_by(|&a, &b| heights[a].total_cmp(&heights[b]));
        if let Some(i) = best.filter(|&i| i != 0 && i != n - 1) {
            keep[i] = Some(Why::Pass(name.clone()));
        }
    }
    loop {
        let kept: Vec<usize> = (0..n).filter(|&i| keep[i].is_some()).collect();
        let mut worst = (0usize, 0.0f64);
        for w in kept.windows(2) {
            let (a, b) = (w[0], w[1]);
            for i in a + 1..b {
                let t = (at_mi[i] - at_mi[a]) / (at_mi[b] - at_mi[a]).max(1e-9);
                let line = heights[a] + t * (heights[b] - heights[a]);
                let off = (heights[i] - line).abs();
                if off > worst.1 {
                    worst = (i, off);
                }
            }
        }
        if worst.1 <= TOLERANCE_FT {
            break;
        }
        keep[worst.0] = Some(Why::Turn);
    }
    keep.into_iter()
        .enumerate()
        .filter_map(|(i, w)| w.map(|w| (i, w)))
        .collect()
}

/// Named passes and summits among a leg's landmarks and checkpoints, by
/// name, with their leg mile.
pub fn passes_of(leg: &crate::pyjson::Value) -> Vec<(String, f64)> {
    use crate::pyjson::Value;
    let mut out: Vec<(String, f64)> = Vec::new();
    for key in ["landmarks", "checkpoints"] {
        for row in leg
            .get("corridor")
            .and_then(|c| c.get(key))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let (Some(name), Some(at)) = (
                row.get("name").and_then(Value::as_str),
                row.get("at_mi").and_then(Value::as_f64),
            ) else {
                continue;
            };
            let base = name.split(" (").next().unwrap_or(name);
            let is_pass = base.ends_with(" Pass")
                || base.ends_with(" Summit")
                || base.starts_with("Summit ")
                || base.contains("Col ");
            if is_pass && !out.iter().any(|(n, _)| n == base) {
                out.push((base.to_string(), at));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_summit_between_grid_samples_is_kept_and_a_flat_leg_is_not_thickened() {
        let at: Vec<f64> = (0..=600).map(|i| i as f64 * 0.1).collect();
        let flat = vec![500.0; at.len()];
        let picked = pick(&at, &flat, &[]);
        assert_eq!(picked.len(), 4, "{picked:?}"); // 0, 25, 50, 60
                                                   // A 2,000 ft summit at mile 12.
        let peak: Vec<f64> = at
            .iter()
            .map(|m| 500.0 + (2000.0 - (m - 12.0).abs() * 300.0).max(0.0))
            .collect();
        let picked = pick(&at, &peak, &[("Test Pass".into(), 12.3)]);
        let summit = picked
            .iter()
            .find(|(_, w)| matches!(w, Why::Pass(_)))
            .unwrap();
        assert!((at[summit.0] - 12.0).abs() < 0.05);
        // Nothing on the leg is more than the tolerance off the line.
        let idx: Vec<usize> = picked.iter().map(|p| p.0).collect();
        for w in idx.windows(2) {
            for i in w[0]..w[1] {
                let t = (at[i] - at[w[0]]) / (at[w[1]] - at[w[0]]);
                let line = peak[w[0]] + t * (peak[w[1]] - peak[w[0]]);
                assert!((peak[i] - line).abs() <= TOLERANCE_FT + 1e-9);
            }
        }
    }
}
