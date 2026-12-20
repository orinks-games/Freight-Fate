//! The `--find wide` and `--find lane-drop` finders: where the road is four
//! or more lanes your side, and where it loses a lane.
//!
//! Both read `Trip::lane_count_at`, the count the truck steers by, so the
//! mile a hit promises is the mile the drive changes its lanes at.

use ff_core::sim::trip::Trip;

use super::{Hit, DEFAULT_LEAD_MI, SCAN_STEP_MI};

/// The fewest lanes your side a `wide` hit has.
const WIDE_MIN_LANES: i64 = 4;
/// The shortest wide run worth a drive: room for a lane change each way.
const WIDE_MIN_RUN_MI: f64 = 2.0;

/// The count at every scan step, from the start of the route.
fn counts(trip: &Trip) -> Vec<(f64, i64)> {
    let total = trip.total_miles();
    let mut out = Vec::new();
    let mut mile = 0.0;
    while mile < total {
        out.push((mile, trip.lane_count_at(Some(mile))));
        mile += SCAN_STEP_MI;
    }
    out
}

fn hit(
    trip: &mut Trip,
    origin: &str,
    destination: &str,
    at: f64,
    lanes: i64,
    run: f64,
    label: String,
) -> Hit {
    let (limit, _) = trip.speed_limit_at((at - DEFAULT_LEAD_MI).max(0.0));
    Hit {
        origin: origin.to_string(),
        destination: destination.to_string(),
        at_mi: at,
        total_mi: trip.total_miles(),
        magnitude: lanes as f64,
        run_mi: run,
        limit_mph: limit,
        label,
        trip_seed: None,
        origin_location: None,
    }
}

/// Every run of four or more lanes your side, two miles or longer. Widest
/// first, then longest; `magnitude` is the narrowest count in the run.
pub fn wide_hits(trip: &mut Trip, origin: &str, destination: &str) -> Vec<Hit> {
    // (start, end, narrowest, widest) of every run, found before any hit is
    // built, because a hit reads the posted limit through the trip.
    let mut runs: Vec<(f64, f64, i64, i64)> = Vec::new();
    let mut run: Option<(f64, i64, i64)> = None;
    for (mile, lanes) in counts(trip) {
        match (run, lanes >= WIDE_MIN_LANES) {
            (None, true) => run = Some((mile, lanes, lanes)),
            (Some((start, low, high)), true) => {
                run = Some((start, low.min(lanes), high.max(lanes)));
            }
            (Some((start, low, high)), false) => {
                runs.push((start, mile, low, high));
                run = None;
            }
            (None, false) => {}
        }
    }
    if let Some((start, low, high)) = run {
        runs.push((start, trip.total_miles(), low, high));
    }
    let mut hits = Vec::new();
    for (start, end, low, high) in runs {
        if end - start < WIDE_MIN_RUN_MI {
            continue;
        }
        let label = if low == high {
            format!("{low} lanes for {:.1} mi", end - start)
        } else {
            format!("{low} to {high} lanes for {:.1} mi", end - start)
        };
        hits.push(hit(
            trip,
            origin,
            destination,
            start,
            low,
            end - start,
            label,
        ));
    }
    hits.sort_by(|a, b| {
        b.magnitude
            .total_cmp(&a.magnitude)
            .then(b.run_mi.total_cmp(&a.run_mi))
    });
    hits
}

/// Every mile where the road loses lanes your side, the biggest drop first.
/// A truck in the left lane there has its lane end.
pub fn lane_drop_hits(trip: &mut Trip, origin: &str, destination: &str) -> Vec<Hit> {
    let drops: Vec<(f64, i64, i64)> = counts(trip)
        .windows(2)
        .filter(|pair| pair[1].1 < pair[0].1)
        .map(|pair| (pair[1].0, pair[0].1, pair[1].1))
        .collect();
    let mut hits = Vec::new();
    for (mile, before, after) in drops {
        let label = format!("{before} to {after} lanes");
        let mut found = hit(trip, origin, destination, mile, after, 0.0, label);
        found.magnitude = (before - after) as f64 + before as f64 / 100.0;
        hits.push(found);
    }
    hits
}

/// Every two-way stretch whose sides differ, a climbing or passing lane one
/// way, in either direction: the truck's side has the extra lane, or the
/// oncoming side does. Longest first.
pub fn climbing_lane_hits(trip: &mut Trip, origin: &str, destination: &str) -> Vec<Hit> {
    let mut stretches: Vec<(f64, f64, i64, i64)> = Vec::new();
    let mut offset = 0.0;
    for (i, leg) in trip.route.legs.iter().enumerate() {
        let forward = trip.route.cities[i] == leg.a;
        for seg in leg.lane_segments() {
            if seg.oneway || seg.lanes_forward == 0 || seg.lanes_backward == 0 {
                continue;
            }
            if seg.lanes_forward == seg.lanes_backward
                || seg.lanes_forward + seg.lanes_backward != seg.lanes
            {
                continue;
            }
            let (start, end) = if forward {
                (seg.start_mi, seg.end_mi)
            } else {
                (leg.miles - seg.end_mi, leg.miles - seg.start_mi)
            };
            let (ours, theirs) = if forward {
                (seg.lanes_forward, seg.lanes_backward)
            } else {
                (seg.lanes_backward, seg.lanes_forward)
            };
            stretches.push((offset + start, offset + end, ours, theirs));
        }
        offset += leg.miles;
    }
    let mut hits = Vec::new();
    for (start, end, ours, theirs) in stretches {
        let label = format!(
            "two-way road, {ours} your side and {theirs} oncoming for {:.1} mi",
            end - start
        );
        let mut found = hit(trip, origin, destination, start, ours, end - start, label);
        // The finder ranks on magnitude: the longest stretch first.
        found.magnitude = end - start;
        hits.push(found);
    }
    hits
}
