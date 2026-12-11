//! A route line is said once: the merge at the start of a leg and the ramp
//! line on a town's own ramp (2.0 finish brief 2, 2026-12-11). The doubles
//! the map drives of 2026-12-09 heard were the agent's status read-out
//! cutting the line and the line handed back, as the pacer is meant to; a
//! drive left alone hears each line once.

use freight_fate::playtest::harness::{PlaytestHarness, RouteSetup};

/// How often an event line starting with `prefix` was submitted, and how
/// often one was handed back after a cut.
fn heard(harness: &PlaytestHarness, prefix: &str) -> (usize, usize) {
    let count = harness
        .app
        .event_calls()
        .iter()
        .filter(|(text, _)| text.starts_with(prefix))
        .count();
    (count, harness.app.ctx.handed_back_count(prefix))
}

#[test]
fn the_merge_at_the_start_of_a_leg_is_said_once() {
    let mut harness = PlaytestHarness::new();
    harness.start_route("the_pas_mb_ca", "flin_flon_mb_ca", RouteSetup::seeded(7));
    harness.with_drive(|drive, _| {
        drive.tutorial = None;
        drive.departure_checked = true;
    });
    harness.prepare_for_driving(55.0);
    harness.drive_frames(60 * 30);
    let (count, handed_back) = heard(&harness, "Merge onto");
    assert_eq!(count, 1, "{:?}", harness.app.event_calls());
    assert_eq!(handed_back, 0);
}

#[test]
fn a_speed_read_out_over_the_merge_hands_it_back_once() {
    // What the map drives heard: the status read-out pressed the speed key
    // while the merge was still being said, and the merge came back after.
    let mut harness = PlaytestHarness::new();
    harness.start_route("the_pas_mb_ca", "flin_flon_mb_ca", RouteSetup::seeded(7));
    harness.with_drive(|drive, _| {
        drive.tutorial = None;
        drive.departure_checked = true;
    });
    harness.prepare_for_driving(55.0);
    harness.drive_frames(18);
    assert_eq!(heard(&harness, "Merge onto").0, 1);
    harness.press_key(freight_fate::states::base::Key::Space, None);
    harness.drive_frames(60 * 20);
    let (count, handed_back) = heard(&harness, "Merge onto");
    assert_eq!(count, 2, "{:?}", harness.app.event_calls());
    assert_eq!(handed_back, 1);
}

#[test]
fn the_ramp_line_into_a_town_is_said_once() {
    let mut harness = PlaytestHarness::new();
    harness.app.ctx.settings.facility_streets = false;
    harness.start_route("regina_sk_ca", "weyburn_sk_ca", RouteSetup::seeded(7));
    harness.drive_destination_exit_with_speed_control(55.0, None);
    let ramp: Vec<String> = harness
        .app
        .event_calls()
        .into_iter()
        .map(|(text, _)| text)
        .filter(|text| text.contains(" of ramp"))
        .collect();
    assert_eq!(ramp.len(), 1, "{ramp:?}");
    assert_eq!(harness.app.ctx.handed_back_count("of ramp"), 0);
}
