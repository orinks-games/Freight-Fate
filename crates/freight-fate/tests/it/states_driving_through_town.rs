//! Chicago to St. Louis on I-55, driven past Joliet on cruise at the limit:
//! the truck holds highway speed, because it never leaves the Interstate
//! there (owner, 2026-12-08: "I shouldn't be approaching a town going 25, or
//! leaving etc, not on the interstate"). It used to slow to 35 from mile 42
//! to mile 49.5 for a 40 and an assumed 30 read off Joliet's streets.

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
