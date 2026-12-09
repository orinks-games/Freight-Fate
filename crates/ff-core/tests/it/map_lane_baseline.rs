//! Whole-map count of one-lane Interstate pieces, held to a baseline that
//! only moves down (`map_lane_baseline.json`, beside this file).
//!
//! The by-sight pass test found these on 2026-12-08: a piece under a mile
//! long that reads one lane in the driver's direction, between pieces of
//! two or more, on an Interstate leg. At Gary, Indiana, OpenStreetMap's
//! mainline is two lanes there and only a ramp reads one, so the lane read
//! matched the ramp. A real Interstate does not narrow to one lane for a
//! few tenths of a mile, so every piece is a suspect until the lane read
//! is fixed. This is the fourth probe of the map refresh gate plan (Part 5);
//! the other three are in `sim_limit_baseline`.
//!
//! A count above its baseline fails. A count below it fails too, and says
//! to lower the baseline in the same change, so the line only moves down.

use std::collections::BTreeMap;

use ff_core::data::grades::road_class;

use crate::sim_support::*;

const BASELINE: &str = include_str!("map_lane_baseline.json");

/// A piece shorter than this is a narrowing, not a road that is one lane.
const SHORT_MI: f64 = 1.0;

/// The one-lane pieces of one leg's lane list, as `(start_mi, end_mi)`.
fn one_lane_pieces(pieces: &[ff_core::data::world_models::LaneSegment]) -> Vec<(f64, f64)> {
    let mut sorted: Vec<_> = pieces.iter().collect();
    sorted.sort_by(|a, b| a.start_mi.total_cmp(&b.start_mi));
    sorted
        .windows(3)
        .filter(|w| {
            w[1].your_side() == 1
                && w[1].end_mi - w[1].start_mi < SHORT_MI
                && w[0].your_side() >= 2
                && w[2].your_side() >= 2
        })
        .map(|w| (w[1].start_mi, w[1].end_mi))
        .collect()
}

#[test]
#[cfg_attr(
    not(feature = "slow-tests"),
    ignore = "a sweep over every leg of the map; cargo test-all runs it"
)]
fn one_lane_interstate_pieces_hold_their_baseline() {
    let w = world();
    let mut measured: BTreeMap<String, f64> = BTreeMap::new();
    let mut legs = 0;
    for leg in &w.legs {
        if road_class(&leg.highway) != "interstate" {
            continue;
        }
        let found = one_lane_pieces(leg.lane_segments());
        if !found.is_empty() {
            legs += 1;
            *measured.entry("pieces".into()).or_default() += found.len() as f64;
        }
    }
    measured.insert("legs".into(), legs as f64);
    println!("one-lane Interstate pieces: {measured:?}");
    let base: serde_json::Value = serde_json::from_str(BASELINE).expect("baseline is JSON");
    let mut failures = Vec::new();
    for (key, got) in &measured {
        let want = base
            .get("one_lane_interstate_pieces")
            .and_then(|t| t.get(key))
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        if *got > want {
            failures.push(format!("{key}: {got} is above the baseline {want}"));
        } else if *got < want {
            failures.push(format!(
                "{key}: {got} is below the baseline {want}; lower the baseline to {got} in \
                 this change"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_short_one_lane_piece_between_wider_ones_is_counted() {
    use ff_core::data::world_models::LaneSegment;
    let piece = |a: f64, b: f64, lanes: i64| LaneSegment {
        start_mi: a,
        end_mi: b,
        lanes,
        oneway: true,
        ..Default::default()
    };
    let pieces = [piece(0.0, 5.0, 2), piece(5.0, 5.4, 1), piece(5.4, 9.0, 3)];
    assert_eq!(one_lane_pieces(&pieces), [(5.0, 5.4)]);
    // A long one-lane stretch, or one at a leg end, is not this fault.
    let long = [piece(0.0, 5.0, 2), piece(5.0, 7.0, 1), piece(7.0, 9.0, 2)];
    assert!(one_lane_pieces(&long).is_empty());
    let end = [piece(0.0, 0.5, 1), piece(0.5, 9.0, 2)];
    assert!(one_lane_pieces(&end).is_empty());
}
