//! Legs whose stored road doubled back on itself to reach a stray router pin.
//!
//! Found by the train map work (2026-12-31) and checked against
//! OpenStreetMap on 2027-01-01. Each leg's `route_via` pin sat off the road
//! the leg is named for, so the truck router turned off to touch it and came
//! back:
//!
//! * Topeka to Lawrence turned south off US 24 down Lecompton Road into
//!   Lecompton and drove the same 2.7 miles back (5.4 miles in all).
//! * Madawaska to Bangor left US 1 in Presque Isle for State Street and
//!   Riverside Drive, then drove the same block of Main Street twice.
//!   Bangor to Madawaska, pinned to the same point, took State Street and
//!   Riverside Drive instead of Main Street.
//! * Norfolk to Petersburg left US 460 in Waverly down West Main Street
//!   (VA 40), over the railroad to a side street, and back over the same
//!   crossing.
//!
//! The fourth report, New Orleans to Houston on South Boulevard in Baton
//! Rouge, was not a route fault: the road rides the I-10 bridge. Its rail
//! record for the South Boulevard crossing under the bridge is kept and
//! screened as `motorway_at_grade`, so it never stops the truck.

use std::path::PathBuf;

use serde_json::Value;

use crate::data_support::data_dir;

const EARTH_RADIUS_M: f64 = 6_371_008.8;

/// Two points this close are the same place on the road.
const SAME_PLACE_M: f64 = 40.0;
/// Ignore returns closer than this along the road: a tight curve or a ramp
/// comes back near itself without doubling back.
const MIN_LOOP_M: f64 = 400.0;

fn geometry_shard(state: &str) -> PathBuf {
    data_dir()
        .join("world_data")
        .join("us")
        .join("geometry")
        .join(format!("{state}.jsonl"))
}

fn line(state: &str, leg: &str) -> Vec<(f64, f64)> {
    let path = geometry_shard(state);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    for row in text.lines().filter(|l| !l.trim().is_empty()) {
        let row: Value = serde_json::from_str(row).expect("geometry row is JSON");
        if row.get("leg").and_then(Value::as_str) != Some(leg) {
            continue;
        }
        let geom = &row["geom"];
        let scale = 10_f64.powi(geom["q"].as_i64().expect("q") as i32);
        let mut lat = geom["lat0"].as_f64().expect("lat0");
        let mut lon = geom["lon0"].as_f64().expect("lon0");
        let mut points = vec![(lat / scale, lon / scale)];
        let dlat = geom["dlat"].as_array().expect("dlat");
        let dlon = geom["dlon"].as_array().expect("dlon");
        for (a, b) in dlat.iter().zip(dlon) {
            lat += a.as_f64().expect("dlat step");
            lon += b.as_f64().expect("dlon step");
            points.push((lat / scale, lon / scale));
        }
        return points;
    }
    panic!("{leg} has no geometry in {}", path.display());
}

fn metres(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (lat1, lat2) = (a.0.to_radians(), b.0.to_radians());
    let dlat = lat2 - lat1;
    let dlon = (b.1 - a.1).to_radians();
    let h = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS_M * h.sqrt().asin()
}

/// The longest stretch of road, in metres, that starts and ends at the same
/// place: zero when the line never comes back to where it has been.
fn longest_return(points: &[(f64, f64)]) -> f64 {
    let mut along = vec![0.0];
    for pair in points.windows(2) {
        along.push(along.last().copied().unwrap_or(0.0) + metres(pair[0], pair[1]));
    }
    let mut longest: f64 = 0.0;
    for i in 0..points.len() {
        for j in i + 1..points.len() {
            let gap = along[j] - along[i];
            if gap > MIN_LOOP_M && gap > longest && metres(points[i], points[j]) < SAME_PLACE_M {
                longest = gap;
            }
        }
    }
    longest
}

fn nearest(points: &[(f64, f64)], place: (f64, f64)) -> f64 {
    points
        .iter()
        .map(|&p| metres(p, place))
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn legs_that_touched_a_stray_pin_no_longer_double_back() {
    for (state, leg) in [
        ("ks", "topeka_ks_us:lawrence_ks_us"),
        ("me", "madawaska_me_us:bangor_me_us"),
        ("me", "bangor_me_us:madawaska_me_us"),
        ("va", "norfolk_va_us:petersburg_va_us"),
        ("la", "new_orleans_la_us:houston_tx_us"),
    ] {
        let back = longest_return(&line(state, leg));
        assert!(
            back == 0.0,
            "{leg} comes back to where it has been after {:.2} miles",
            back / 1609.344
        );
    }
}

#[test]
fn legs_stay_off_the_side_streets_their_old_pins_sat_on() {
    // Each place is a point on the side street the old line drove, read from
    // OpenStreetMap on 2027-01-01; the named road is farther than the limit.
    for (state, leg, place, what, limit_m) in [
        (
            "ks",
            "topeka_ks_us:lawrence_ks_us",
            (39.0417, -95.3897),
            "Lecompton, 2.7 miles south of US 24",
            1000.0,
        ),
        (
            "me",
            "madawaska_me_us:bangor_me_us",
            (46.68255, -68.01663),
            "Riverside Drive, Presque Isle (OSM way 739118384)",
            60.0,
        ),
        (
            "me",
            "bangor_me_us:madawaska_me_us",
            (46.68255, -68.01663),
            "Riverside Drive, Presque Isle (OSM way 739118384)",
            60.0,
        ),
        (
            "va",
            "norfolk_va_us:petersburg_va_us",
            (37.03296, -77.10031),
            "the side street south of the railroad in Waverly (OSM way 20523884)",
            150.0,
        ),
    ] {
        let off = nearest(&line(state, leg), place);
        assert!(
            off > limit_m,
            "{leg} passes {off:.0} m from {what}; the named road is farther than {limit_m} m"
        );
    }
}

#[test]
fn baton_rouge_south_boulevard_crossing_never_stops_the_truck() {
    let path = data_dir()
        .join("world_data")
        .join("us")
        .join("legs")
        .join("LA.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let shard: Value = serde_json::from_str(&text).expect("LA shard is JSON");
    let leg = shard["legs"]
        .as_array()
        .expect("legs")
        .iter()
        .find(|l| l["from"] == "new_orleans_la_us" && l["to"] == "houston_tx_us")
        .expect("New Orleans to Houston");
    let crossings = leg["corridor"]["rail"]["crossings"]
        .as_array()
        .expect("rail crossings");
    let south: Vec<_> = crossings
        .iter()
        .filter(|c| c["id"] == "fra:302924P")
        .collect();
    assert_eq!(south.len(), 1, "expected one South Boulevard record");
    assert_eq!(south[0]["road"], "RD / SOUTH BLVD");
    assert_eq!(south[0]["conflict"], "motorway_at_grade");

    for (from, to) in [
        ("new_orleans_la_us", "houston_tx_us"),
        ("houston_tx_us", "new_orleans_la_us"),
    ] {
        let trip = crate::sim_support::make_trip(crate::sim_support::world(), from, to, 7);
        assert!(
            trip.place_rail()
                .crossings
                .iter()
                .all(|c| c.id != "fra:302924P" && c.id != "fra:969662E"),
            "{from} to {to} must screen both I-10 conflicts"
        );
    }
}
