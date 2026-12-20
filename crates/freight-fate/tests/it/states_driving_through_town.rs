//! Chicago to St. Louis on I-55, driven past Joliet on cruise at the limit:
//! the truck holds highway speed, because it never leaves the Interstate
//! there (owner, 2026-12-08: "I shouldn't be approaching a town going 25, or
//! leaving etc, not on the interstate"). It used to slow to 35 from mile 42
//! to mile 49.5 for a 40 and an assumed 30 read off Joliet's streets.
//!
//! Springfield, Missouri to Muskogee past Joplin, where I-44 becomes US-69:
//! a city the route only passes holds highway speed on any highway. It
//! used to read 25 for eight miles off Joplin's streets.
//!
//! And Chicago to Indianapolis on I-65 past the on-ramp, over a stray 45
//! with no bend to slow for (`sim::stray_posting`). With the held run taken
//! out the truck slows under 50 at mile 5 and hears "Speed limit drops to
//! 45".

use ff_core::sim::vehicle::KG_PER_TON;
use freight_fate::playtest::harness::PlaytestHarness;
use freight_fate::playtest::road::{Hit, RoadOptions};

use crate::states_driving_decel_lane::frame;

const ROLLED: &str = "rolled over";
const FRAMES_PER_S: usize = 30;

/// Staged at mile 38 with a 20-ton load, cruise at 65, Facility streets off.
/// Traffic and random friction are off, so the limit is the only thing that
/// could slow the truck.
fn past_joliet() -> PlaytestHarness {
    let opts = RoadOptions {
        origin: Some("chicago_il_us".to_string()),
        destination: Some("st_louis_mo_us".to_string()),
        seed: Some(7),
        trip_seed: Some(7),
        cargo: 20.0,
        cargo_type: "general".to_string(),
        lead: Some(2.0),
        cruise: 65.0,
        speed: 65.0,
        sandbox: false,
        ..Default::default()
    };
    let hit = Hit {
        origin: "chicago_il_us".to_string(),
        destination: "st_louis_mo_us".to_string(),
        at_mi: 40.0,
        total_mi: 303.0,
        magnitude: 0.0,
        run_mi: 0.0,
        limit_mph: 65.0,
        label: "Joliet".to_string(),
        trip_seed: Some(7),
        origin_location: None,
    };
    let mut harness = PlaytestHarness::new();
    {
        let s = &mut harness.app.ctx.settings;
        s.facility_streets = false;
        s.lane_keeping = "full".to_string();
    }
    harness.start_road_feature(&hit, &opts);
    harness.with_drive(|d, _| {
        // No work zone between here and mile 56 either: a zone's limit is
        // the zone's, not the town's.
        d.trip
            .zones
            .retain(|z| z.end_mi < 37.0 || z.start_mi > 57.0);
        assert!(d.truck().cargo_kg >= 19.0 * KG_PER_TON);
    });
    harness.clear_speech();
    harness
}

#[test]
fn cruise_holds_highway_speed_past_joliet() {
    let mut harness = past_joliet();
    let start = harness.read_drive(|d| d.trip.position_mi);
    assert!((start - 38.0).abs() < 0.1, "{start}");
    let mut slowest = f64::INFINITY;
    let mut slowest_at = start;
    for _ in 0..(FRAMES_PER_S * 60 * 20) {
        frame(&mut harness);
        let (mile, mph) = harness.read_drive(|d| (d.trip.position_mi, d.truck().speed_mph()));
        if mph < slowest {
            slowest = mph;
            slowest_at = mile;
        }
        if mile >= 56.0 {
            break;
        }
    }
    let (mile, damage, cargo) = harness.read_drive(|d| {
        (
            d.trip.position_mi,
            d.truck().damage_pct,
            d.truck().cargo_damage_pct,
        )
    });
    let text = harness.transcript_text();
    assert!(mile >= 56.0, "stopped short at {mile:.2}\n{text}");
    assert!(
        slowest >= 55.0,
        "slowed to {slowest:.1} mph at mile {slowest_at:.2}\n{text}"
    );
    assert_eq!(damage, 0.0, "{text}");
    assert_eq!(cargo, 0.0, "{text}");
    assert!(!text.contains(ROLLED), "{text}");
    assert!(!text.contains("Speed limit drops to 40"), "{text}");
}

/// Chicago to Indianapolis, staged on I-65 at mile 2.5 past the on-ramp
/// with a 20-ton load, cruise at 55, Facility streets off. The leg read 45
/// from mile 3.2 to 8.6 there, a stray posting with no bend to slow for, so
/// the truck holds the Interstate's 55 through it.
fn past_the_chicago_on_ramp() -> PlaytestHarness {
    let opts = RoadOptions {
        origin: Some("chicago_il_us".to_string()),
        destination: Some("indianapolis_in_us".to_string()),
        seed: Some(7),
        trip_seed: Some(7),
        cargo: 20.0,
        cargo_type: "general".to_string(),
        lead: Some(1.5),
        cruise: 55.0,
        speed: 55.0,
        sandbox: false,
        ..Default::default()
    };
    let hit = Hit {
        origin: "chicago_il_us".to_string(),
        destination: "indianapolis_in_us".to_string(),
        at_mi: 4.0,
        total_mi: 185.0,
        magnitude: 0.0,
        run_mi: 0.0,
        limit_mph: 55.0,
        label: "I-65 past the on-ramp".to_string(),
        trip_seed: Some(7),
        origin_location: None,
    };
    let mut harness = PlaytestHarness::new();
    {
        let s = &mut harness.app.ctx.settings;
        s.facility_streets = false;
        s.lane_keeping = "full".to_string();
    }
    harness.start_road_feature(&hit, &opts);
    harness.with_drive(|d, _| {
        d.trip.zones.retain(|z| z.end_mi < 1.0 || z.start_mi > 12.0);
        assert!(d.truck().cargo_kg >= 19.0 * KG_PER_TON);
    });
    harness.clear_speech();
    harness
}

#[test]
fn cruise_holds_the_interstate_posting_over_a_stray_45() {
    let mut harness = past_the_chicago_on_ramp();
    let (start, raw) =
        harness.read_drive(|d| (d.trip.position_mi, d.trip.raw_corridor_limit_at(5.0)));
    assert!((start - 2.5).abs() < 0.1, "{start}");
    // The leg's own reading is still the 45; the trip reads 55.
    assert_eq!(raw, 45.0);
    let mut slowest = f64::INFINITY;
    let mut slowest_at = start;
    for _ in 0..(FRAMES_PER_S * 60 * 10) {
        frame(&mut harness);
        let (mile, mph) = harness.read_drive(|d| (d.trip.position_mi, d.truck().speed_mph()));
        if mph < slowest {
            slowest = mph;
            slowest_at = mile;
        }
        if mile >= 10.0 {
            break;
        }
    }
    let (mile, damage, cargo) = harness.read_drive(|d| {
        (
            d.trip.position_mi,
            d.truck().damage_pct,
            d.truck().cargo_damage_pct,
        )
    });
    let text = harness.transcript_text();
    assert!(mile >= 10.0, "stopped short at {mile:.2}\n{text}");
    assert!(
        slowest >= 50.0,
        "slowed to {slowest:.1} mph at mile {slowest_at:.2}\n{text}"
    );
    assert_eq!(damage, 0.0, "{text}");
    assert_eq!(cargo, 0.0, "{text}");
    assert!(!text.contains(ROLLED), "{text}");
    assert!(!text.contains("Speed limit drops to 45"), "{text}");
}

/// Springfield, Missouri toward Muskogee, staged on I-44 at mile 68 with a
/// 20-ton load, cruise at 65, Facility streets off. Joplin's node is at
/// mile 75, where the route changes to US-69.
fn past_joplin() -> PlaytestHarness {
    let opts = RoadOptions {
        origin: Some("springfield_mo_us".to_string()),
        destination: Some("muskogee_ok_us".to_string()),
        seed: Some(7),
        trip_seed: Some(7),
        cargo: 20.0,
        cargo_type: "general".to_string(),
        lead: Some(2.0),
        cruise: 65.0,
        speed: 65.0,
        sandbox: false,
        ..Default::default()
    };
    let hit = Hit {
        origin: "springfield_mo_us".to_string(),
        destination: "muskogee_ok_us".to_string(),
        at_mi: 70.0,
        total_mi: 193.0,
        magnitude: 0.0,
        run_mi: 0.0,
        limit_mph: 70.0,
        label: "Joplin".to_string(),
        trip_seed: Some(7),
        origin_location: None,
    };
    let mut harness = PlaytestHarness::new();
    {
        let s = &mut harness.app.ctx.settings;
        s.facility_streets = false;
        s.lane_keeping = "full".to_string();
    }
    harness.start_road_feature(&hit, &opts);
    harness.with_drive(|d, _| {
        d.trip
            .zones
            .retain(|z| z.end_mi < 67.0 || z.start_mi > 83.0);
        assert!(d.truck().cargo_kg >= 19.0 * KG_PER_TON);
    });
    harness.clear_speech();
    harness
}

#[test]
fn cruise_holds_highway_speed_past_joplin_onto_us_69() {
    let mut harness = past_joplin();
    let (start, node, raw) = harness.read_drive(|d| {
        let node = d.trip.leg_starts[1];
        (d.trip.position_mi, node, d.trip.raw_corridor_limit_at(node))
    });
    assert!((start - 68.0).abs() < 0.1, "{start}");
    assert_eq!(
        harness.read_drive(|d| d.trip.route.legs[1].highway.clone()),
        "US-69"
    );
    // The leg's own reading at the node is Joplin's streets.
    assert!(raw < 45.0, "{raw}");
    let end = node + 7.0;
    let mut slowest = f64::INFINITY;
    let mut slowest_at = start;
    for _ in 0..(FRAMES_PER_S * 60 * 20) {
        frame(&mut harness);
        let (mile, mph) = harness.read_drive(|d| (d.trip.position_mi, d.truck().speed_mph()));
        if mph < slowest {
            slowest = mph;
            slowest_at = mile;
        }
        if mile >= end {
            break;
        }
    }
    let (mile, damage, cargo) = harness.read_drive(|d| {
        (
            d.trip.position_mi,
            d.truck().damage_pct,
            d.truck().cargo_damage_pct,
        )
    });
    let text = harness.transcript_text();
    assert!(mile >= end, "stopped short at {mile:.2}\n{text}");
    assert!(
        slowest >= 55.0,
        "slowed to {slowest:.1} mph at mile {slowest_at:.2}\n{text}"
    );
    assert_eq!(damage, 0.0, "{text}");
    assert_eq!(cargo, 0.0, "{text}");
    assert!(!text.contains(ROLLED), "{text}");
    assert!(text.contains("Passing Joplin, Missouri."), "{text}");
    assert!(text.contains("US-69"), "the cue for US-69\n{text}");
    assert!(!text.contains("Speed limit drops to 25"), "{text}");
}

/// Staged two miles short of `at_mi` on I-55 out of Chicago with a 20-ton
/// load, cruise at 65, Facility streets off. Traffic and random friction are
/// off, so the limit is the only thing that could slow the truck.
fn on_i55(destination: &str, at_mi: f64, total_mi: f64, label: &str) -> PlaytestHarness {
    let opts = RoadOptions {
        origin: Some("chicago_il_us".to_string()),
        destination: Some(destination.to_string()),
        seed: Some(7),
        trip_seed: Some(7),
        cargo: 20.0,
        cargo_type: "general".to_string(),
        lead: Some(2.0),
        cruise: 65.0,
        speed: 65.0,
        sandbox: false,
        ..Default::default()
    };
    let hit = Hit {
        origin: "chicago_il_us".to_string(),
        destination: destination.to_string(),
        at_mi,
        total_mi,
        magnitude: 0.0,
        run_mi: 0.0,
        limit_mph: 65.0,
        label: label.to_string(),
        trip_seed: Some(7),
        origin_location: None,
    };
    let mut harness = PlaytestHarness::new();
    {
        let s = &mut harness.app.ctx.settings;
        s.facility_streets = false;
        s.lane_keeping = "full".to_string();
    }
    harness.start_road_feature(&hit, &opts);
    harness.with_drive(|d, _| {
        // No work zone on the stretch driven either: a zone's limit is the
        // zone's, not the town's.
        d.trip
            .zones
            .retain(|z| z.end_mi < at_mi - 3.0 || z.start_mi > at_mi + 17.0);
        assert!(d.truck().cargo_kg >= 19.0 * KG_PER_TON);
    });
    harness.clear_speech();
    harness
}

/// Drives from two miles short of `at_mi` to 16 miles past it on cruise:
/// never under 55, no damage, no roll, no drop to 40.
fn holds_highway_speed(mut harness: PlaytestHarness, at_mi: f64) {
    let start = harness.read_drive(|d| d.trip.position_mi);
    assert!((start - (at_mi - 2.0)).abs() < 0.1, "{start}");
    let until = at_mi + 16.0;
    let mut slowest = f64::INFINITY;
    let mut slowest_at = start;
    for _ in 0..(FRAMES_PER_S * 60 * 20) {
        frame(&mut harness);
        let (mile, mph) = harness.read_drive(|d| (d.trip.position_mi, d.truck().speed_mph()));
        if mph < slowest {
            slowest = mph;
            slowest_at = mile;
        }
        if mile >= until {
            break;
        }
    }
    let (mile, damage, cargo) = harness.read_drive(|d| {
        (
            d.trip.position_mi,
            d.truck().damage_pct,
            d.truck().cargo_damage_pct,
        )
    });
    let text = harness.transcript_text();
    assert!(mile >= until, "stopped short at {mile:.2}\n{text}");
    assert!(
        slowest >= 55.0,
        "slowed to {slowest:.1} mph at mile {slowest_at:.2}\n{text}"
    );
    assert_eq!(damage, 0.0, "{text}");
    assert_eq!(cargo, 0.0, "{text}");
    assert!(!text.contains(ROLLED), "{text}");
    assert!(!text.contains("Speed limit drops to 40"), "{text}");
}

#[test]
fn cruise_holds_highway_speed_past_bloomington() {
    // On the 207-mile Career 2 route the street postings run from
    // 134.85 to 142.45. Drive both ends, including the return to 70.
    let harness = on_i55("springfield_il_us", 128.0, 207.0, "Bloomington");
    harness.read_drive(|d| {
        for (mile, street) in [(136.0, 30.0), (141.0, 45.0)] {
            assert_eq!(d.trip.raw_corridor_limit_at(mile), street, "mile {mile}");
            assert_eq!(d.trip.corridor_limit_at(mile), 70.0, "mile {mile}");
        }
    });
    holds_highway_speed(harness, 128.0);
}
