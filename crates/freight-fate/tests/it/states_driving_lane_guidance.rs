//! Player-proof lane-guidance audio regressions.

use ff_core::settings::ListeningMode;
use ff_core::sim::lane::CENTERED_MAX;

use freight_fate::playtest::harness::{PlaytestHarness, StartDelivery};

const MPH_PER_MPS: f64 = 2.23694;

#[test]
fn test_lane_keeping_off_manual_correction_chimes_once_at_actual_center() {
    let mut harness = PlaytestHarness::new();
    harness.start_delivery(StartDelivery::named("Manual Lane Correction"));
    let audio = harness.app.record_audio();
    harness.app.ctx.settings.lane_keeping = "off".to_string();
    harness.app.ctx.settings.lane_departure_warning = true;
    harness.app.ctx.settings.lane_guide_tone = false;

    harness.with_drive(|drive, ctx| {
        drive.trip.curves.clear();
        drive.trip.truck.start_engine();
        drive.trip.truck.velocity_mps = 55.0 / MPH_PER_MPS;

        drive.lane.offset = 0.7;
        drive.update_lane_guidance_audio(ctx, 0.1);
        drive.lane.offset = CENTERED_MAX + 0.04;
        drive.update_lane_guidance_audio(ctx, 0.1);
    });
    assert!(audio
        .borrow()
        .played
        .iter()
        .all(|(key, _, _)| key != "vehicle/lane_centered"));

    harness.with_drive(|drive, ctx| {
        drive.lane.offset = CENTERED_MAX - 0.01;
        drive.update_lane_guidance_audio(ctx, 0.1);
        drive.lane.offset = 0.0;
        drive.update_lane_guidance_audio(ctx, 0.1);
    });
    let chimes = audio
        .borrow()
        .played
        .iter()
        .filter(|(key, _, _)| key == "vehicle/lane_centered")
        .count();
    assert_eq!(chimes, 1);
}

#[test]
fn mono_manual_guide_respects_reversal_and_releases_on_mode_change() {
    let mut harness = PlaytestHarness::new();
    harness.start_delivery(StartDelivery::named("Mono Steering Guide"));
    let audio = harness.app.record_audio();
    let settings = &mut harness.app.ctx.settings;
    settings.set_listening_mode(ListeningMode::Mono);
    settings.lane_keeping = "off".to_string();
    settings.lane_departure_warning = true;
    settings.lane_guide_tone = false;
    settings.steering_guide_inverted = false;

    harness.with_drive(|drive, ctx| {
        drive.trip.curves.clear();
        drive.trip.truck.start_engine();
        drive.trip.truck.velocity_mps = 55.0 / MPH_PER_MPS;
        drive.lane.offset = 0.70;
        for _ in 0..3 {
            drive.update_audio(ctx, 0.10);
        }
        ctx.settings.steering_guide_inverted = true;
        for _ in 0..4 {
            drive.update_audio(ctx, 0.10);
        }
        ctx.settings.set_listening_mode(ListeningMode::Speakers);
        drive.update_audio(ctx, 0.10);
        drive.update_audio(ctx, 1.0);
    });

    let log = audio.borrow();
    let taps: Vec<_> = log
        .played
        .iter()
        .filter(|(key, _, _)| key.starts_with("guide/mono_"))
        .map(|(key, _, pan)| (key.as_str(), *pan))
        .collect();
    assert_eq!(taps, [("guide/mono_left", 0.0), ("guide/mono_right", 0.0)]);
    assert!(log
        .released_cues
        .iter()
        .any(|(key, _)| key == "guide/mono_right"));
}

#[test]
fn mono_edge_points_at_the_hazard_and_locator_uses_actual_position() {
    let mut harness = PlaytestHarness::new();
    harness.start_delivery(StartDelivery::named("Mono Road Edge"));
    let audio = harness.app.record_audio();
    let settings = &mut harness.app.ctx.settings;
    settings.set_listening_mode(ListeningMode::Mono);
    settings.lane_keeping = "off".to_string();
    settings.lane_departure_warning = false;
    settings.steering_guide_inverted = true;

    harness.with_drive(|drive, ctx| {
        drive.trip.curves.clear();
        drive.trip.truck.velocity_mps = 55.0 / MPH_PER_MPS;
        drive.lane.lane = 0;
        drive.lane.exit_lane_open = false;
        drive.lane.offset = 0.95;
        drive.update_audio(ctx, 0.10);
        assert!(drive.edge_loop_key.is_some());

        drive.lane_locator_on = true;
        drive.lane_locator_timer = 0.0;
        drive.lane.offset = -0.30;
        drive.update_audio(ctx, 0.60);

        drive.lane_locator_timer = 0.0;
        drive.lane.offset = 0.02;
        drive.update_audio(ctx, 0.60);
    });
    let log = audio.borrow();
    let taps: Vec<_> = log
        .played
        .iter()
        .filter(|(key, _, _)| key.starts_with("guide/mono_") || key == "vehicle/lane_locator")
        .map(|(key, _, pan)| (key.as_str(), *pan))
        .collect();
    assert_eq!(
        taps,
        [
            ("guide/mono_right", 0.0),
            ("guide/mono_left", 0.0),
            ("vehicle/lane_locator", 0.0),
        ]
    );
}
