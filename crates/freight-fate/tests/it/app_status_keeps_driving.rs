//! `app/covered_drive.rs`: the truck keeps driving under the Tab status
//! screens, and only there.
//!
//! Each case runs whole app frames (`App::tick`), the way the game does, so
//! what is pinned is which screens the frame lets the drive run under, what
//! the player's keys do there, and when the road closes the screens.

use std::rc::Rc;

use freight_fate::app::testing::TestApp;
use freight_fate::app::SharedState;
use freight_fate::states::base::{Key, Mods};
use freight_fate::states::driving_menu_states::{
    DriveRef, DriverAppsState, DrivingCommandsState, DrivingStatusState,
};
use freight_fate::states::driving_radio_app::RadioAppState;

use crate::states_driving_menus_support::*;

const DT: f64 = 1.0 / 60.0;

/// A drive at 50 mph, engine running, nothing on the road.
fn a_rolling_drive(app: &mut TestApp) -> SharedState {
    let drive = a_drive(app);
    with_drive(&drive, |d| {
        d.tutorial = None;
        d.departure_checked = true;
        d.trip.hazard_check_mi = 1e9;
        d.trip.inspection_check_mi = 1e9;
        d.trip.truck.start_engine();
        d.trip.truck.transmission.automatic = true;
        d.trip.truck.parking_brake = false;
        d.trip.truck.set_air_ready(false);
        d.trip.truck.velocity_mps = 50.0 / 2.2369362920544;
    });
    drive
}

fn position(drive: &SharedState) -> f64 {
    with_drive(drive, |d| d.trip.position_mi)
}

fn frames(app: &mut TestApp, n: usize) {
    for _ in 0..n {
        app.tick(DT);
    }
}

#[test]
fn the_truck_drives_on_under_the_status_menu() {
    let mut app = TestApp::new();
    let drive = a_rolling_drive(&mut app);
    app.ctx
        .push_state(DrivingStatusState::with_drive(DriveRef::of(&drive)));
    let before = position(&drive);
    frames(&mut app, 120);
    assert!(
        position(&drive) > before + 0.01,
        "two seconds at 50 mph moved {} miles",
        position(&drive) - before
    );
    assert!(top_is::<DrivingStatusState>(&app));
}

#[test]
fn screens_opened_from_status_keep_the_truck_driving() {
    let mut app = TestApp::new();
    let drive = a_rolling_drive(&mut app);
    app.ctx
        .push_state(DrivingStatusState::with_drive(DriveRef::of(&drive)));
    app.ctx
        .push_state(DriverAppsState::new(DriveRef::of(&drive)));
    let before = position(&drive);
    frames(&mut app, 120);
    assert!(position(&drive) > before + 0.01);
    assert!(top_is::<DriverAppsState>(&app));
}

#[test]
fn the_radio_app_at_the_wheel_keeps_the_truck_driving() {
    // Shift+M, a controller button bound to Radio app, or Driving commands:
    // the app goes straight over the drive, with no status menu under it.
    let mut app = TestApp::new();
    let drive = a_rolling_drive(&mut app);
    app.ctx
        .push_state(RadioAppState::from_wheel(DriveRef::of(&drive)));
    let before = position(&drive);
    frames(&mut app, 120);
    assert!(position(&drive) > before + 0.01);
    assert!(top_is::<RadioAppState>(&app));
}

#[test]
fn other_screens_over_the_drive_still_stop_it() {
    let mut app = TestApp::new();
    let drive = a_rolling_drive(&mut app);
    app.ctx
        .push_state(DrivingCommandsState::with_drive(DriveRef::of(&drive)));
    let before = position(&drive);
    frames(&mut app, 120);
    assert_eq!(position(&drive), before);
}

#[test]
fn arrows_on_the_status_menu_never_press_the_pedals() {
    // The same two seconds with Up and with Down held on the menu: the
    // truck covers the same road either way, so neither key reached it.
    let run = |key: Option<Key>| {
        let mut app = TestApp::new();
        let drive = a_rolling_drive(&mut app);
        app.ctx
            .push_state(DrivingStatusState::with_drive(DriveRef::of(&drive)));
        if let Some(key) = key {
            app.ctx.input.press(key, Mods::NONE);
        }
        frames(&mut app, 120);
        let speed = with_drive(&drive, |d| d.trip.truck.speed_mph());
        (position(&drive), speed)
    };
    let free = run(None);
    assert_eq!(run(Some(Key::Up)), free);
    assert_eq!(run(Some(Key::Down)), free);
}

#[test]
fn the_road_putting_up_a_screen_closes_status_first() {
    let mut app = TestApp::new();
    let drive = a_rolling_drive(&mut app);
    app.ctx
        .push_state(DrivingStatusState::with_drive(DriveRef::of(&drive)));
    app.ctx
        .push_state(DriverAppsState::new(DriveRef::of(&drive)));
    // As the frame has it while the drive runs under the screens.
    app.ctx.covered_drive = Some(0);
    app.ctx
        .push_state(DrivingCommandsState::with_drive(DriveRef::of(&drive)));
    assert_eq!(app.ctx.stack_len(), 2, "status and the apps list closed");
    assert!(top_is::<DrivingCommandsState>(&app));
    assert_eq!(app.ctx.covered_drive, None);
}

#[test]
fn a_screen_the_road_builds_takes_the_drive_not_the_menu_on_top() {
    let mut app = TestApp::new();
    let drive = a_rolling_drive(&mut app);
    app.ctx
        .push_state(DrivingStatusState::with_drive(DriveRef::of(&drive)));
    app.ctx.covered_drive = Some(0);
    let handle = DriveRef::active(&app.ctx);
    assert!(handle.shared().is_some_and(|s| Rc::ptr_eq(s, &drive)));
}

#[test]
fn a_line_from_the_road_leaves_status_open() {
    // A bend call or a limit change is heard over the menu; only the road's
    // own screens, a hazard and a nod close it.
    let mut app = TestApp::new();
    let drive = a_rolling_drive(&mut app);
    app.ctx
        .push_state(DrivingStatusState::with_drive(DriveRef::of(&drive)));
    app.ctx.covered_drive = Some(0);
    app.ctx.say_event("Speed limit 65.");
    assert_eq!(app.ctx.stack_len(), 2);
}

#[test]
fn a_nod_under_status_closes_it_so_the_driver_can_react() {
    let mut app = TestApp::new();
    let drive = a_rolling_drive(&mut app);
    app.ctx
        .push_state(DrivingStatusState::with_drive(DriveRef::of(&drive)));
    app.ctx.covered_drive = Some(0);
    drive_and_ctx(&drive, &mut app, |d, ctx| d.begin_microsleep(ctx));
    assert_eq!(app.ctx.stack_len(), 1, "the drive is on top again");
    assert!(app
        .event_lines()
        .iter()
        .any(|line| line.contains("Nodding off")));
}
