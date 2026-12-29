//! Real rest-menu choices against a live drive and its delivery clock.

use ff_core::sim::hos;
use freight_fate::app::testing::TestApp;
use freight_fate::states::base::{Key, Menu};
use freight_fate::states::driving_menu_states::DriveRef;
use freight_fate::states::driving_rest_states::RestStopState;

use super::states_driving_menus_support::{a_drive_between, activate, key, sleep_stop, with_drive};

fn setup() -> (TestApp, freight_fate::app::SharedState, RestStopState) {
    setup_between("Buffalo", "Rochester")
}

fn setup_between(
    origin: &str,
    destination: &str,
) -> (TestApp, freight_fate::app::SharedState, RestStopState) {
    let mut app = TestApp::new();
    let drive = a_drive_between(&mut app, origin, destination, "Planner");
    let at = with_drive(&drive, |d| d.trip.position_mi);
    let state = RestStopState::with_drive(DriveRef::of(&drive), sleep_stop(at), false);
    with_drive(&drive, |d| {
        d.trip.game_minutes = 0.0;
        // Keep these logbook scenarios mild across the whole rest.
        d.trip.weather.climate = "pacific_northwest".to_string();
        d.trip.weather.game_hours = Some(120.0 * 24.0 + 15.0);
        d.job.deadline_game_h = 12.0;
    });
    let p = app.ctx.profile.as_mut().expect("a career");
    p.hos.drive(300.0);
    p.fatigue = 70.0;
    (app, drive, state)
}

#[test]
fn break_then_three_hours_preserves_the_short_rest_cost() {
    let (mut app, drive, mut state) = setup();
    Menu::enter(&mut state, &mut app.ctx);
    activate(&mut state, &mut app.ctx, "Take a 30-minute break");
    let p = app.ctx.profile.as_ref().expect("a career");
    assert_eq!(p.hos.since_break_min, 0.0);
    assert_eq!(p.hos.duty_min, 330.0);
    assert_eq!(p.fatigue, hos::rest_break(70.0));
    assert_eq!(with_drive(&drive, |d| d.trip.game_minutes), 30.0);
    assert!(app
        .main_lines()
        .join(" ")
        .contains("11.5 hours left to deliver"));

    app.clear_speech();
    activate(&mut state, &mut app.ctx, "Sleep 3 hours in sleeper berth");
    let preview = app.main_lines().join(" ");
    assert!(
        preview.contains("This sleep alone does not restore driving time"),
        "{preview}"
    );
    assert!(
        preview.contains("Your work day ends in 5 hours 30 minutes at"),
        "{preview}"
    );
    assert!(
        preview.contains("The delivery deadline will be in 8.5 hours"),
        "{preview}"
    );
    assert_eq!(with_drive(&drive, |d| d.trip.game_minutes), 30.0);
    assert_eq!(app.ctx.profile.as_ref().unwrap().hos.duty_min, 330.0);

    app.clear_speech();
    activate(&mut state, &mut app.ctx, "Sleep 3 hours in sleeper berth");
    let p = app.ctx.profile.as_ref().unwrap();
    assert_eq!(p.hos.driving_min, 300.0);
    assert_eq!(p.hos.duty_min, 510.0);
    assert_eq!(
        p.fatigue,
        hos::rest_sleeper_split(hos::rest_break(70.0), 180.0, false)
    );
    assert_eq!(with_drive(&drive, |d| d.trip.game_minutes), 210.0);
    let woke = app.main_lines().join(" ");
    assert!(woke.contains("did not reset your hours"), "{woke}");
    assert!(woke.contains("8.5 hours left to deliver"), "{woke}");
}

#[test]
fn both_orders_of_seven_three_credit_only_after_the_pair() {
    for (first, second) in [(3, 7), (7, 3)] {
        let (mut app, drive, mut state) = setup();
        Menu::enter(&mut state, &mut app.ctx);
        let first_row = format!("Sleep {first} hours in sleeper berth");
        let second_row = format!("Sleep {second} hours in sleeper berth");
        let before = with_drive(&drive, |d| d.trip.game_minutes);
        app.clear_speech();
        activate(&mut state, &mut app.ctx, &first_row);
        let preview = app.main_lines().join(" ");
        assert!(preview.contains("Select again to sleep"), "{preview}");
        assert_eq!(with_drive(&drive, |d| d.trip.game_minutes), before);
        activate(&mut state, &mut app.ctx, &first_row);
        let p = app.ctx.profile.as_ref().unwrap();
        assert!(p.hos.split_pending_summary().is_some());
        assert_eq!(p.hos.duty_min, 300.0 + if first == 3 { 180.0 } else { 0.0 });
        assert_eq!(
            with_drive(&drive, |d| d.trip.game_minutes),
            first as f64 * 60.0
        );

        app.ctx.profile.as_mut().unwrap().hos.drive(60.0);
        let before = with_drive(&drive, |d| d.trip.game_minutes);
        app.clear_speech();
        activate(&mut state, &mut app.ctx, &second_row);
        let preview = app.main_lines().join(" ");
        assert!(preview.contains("finishes a split rest"), "{preview}");
        assert!(
            preview.contains("Afterward, 10 hours of driving left."),
            "{preview}"
        );
        assert!(
            preview.contains("Your work day ends in 13 hours at"),
            "{preview}"
        );
        assert_eq!(with_drive(&drive, |d| d.trip.game_minutes), before);
        activate(&mut state, &mut app.ctx, &second_row);
        let p = app.ctx.profile.as_ref().unwrap();
        assert_eq!(p.hos.driving_min, 60.0);
        assert_eq!(p.hos.duty_min, 60.0);
        assert_eq!(p.hos.split_pending_summary(), None);
        assert_eq!(with_drive(&drive, |d| d.trip.game_minutes), 600.0);
        assert!(app
            .main_lines()
            .join(" ")
            .contains("Sleeper split credited"));
    }
}

#[test]
fn full_sleep_resets_hos_but_spends_ten_delivery_hours() {
    let (mut app, drive, mut state) = setup();
    Menu::enter(&mut state, &mut app.ctx);
    app.clear_speech();
    activate(&mut state, &mut app.ctx, "Sleep 10 hours");
    let preview = app.main_lines().join(" ");
    assert!(preview.contains("resets your driving hours"), "{preview}");
    assert!(
        preview.contains("Afterward, 11 hours of driving left."),
        "{preview}"
    );
    assert!(
        preview.contains("Your work day ends in 14 hours at"),
        "{preview}"
    );
    assert!(
        preview.contains("The delivery deadline will be in 2.0 hours"),
        "{preview}"
    );
    assert_eq!(with_drive(&drive, |d| d.trip.game_minutes), 0.0);
    activate(&mut state, &mut app.ctx, "Sleep 10 hours");
    let p = app.ctx.profile.as_ref().unwrap();
    assert_eq!(p.hos.driving_min, 0.0);
    assert_eq!(p.hos.duty_min, 0.0);
    assert_eq!(p.fatigue, 0.0);
    assert_eq!(with_drive(&drive, |d| d.trip.game_minutes), 600.0);
    assert!(app
        .main_lines()
        .join(" ")
        .contains("2.0 hours left to deliver"));
}

#[test]
fn full_sleep_forecast_in_canada_counts_canadian_hours() {
    // A road that stays in Canada: the full night is the 8-hour one.
    let (mut app, _drive, mut state) = setup_between("Winnipeg", "Portage la Prairie");
    app.ctx
        .profile
        .as_mut()
        .unwrap()
        .hos
        .set_rules(hos::HosRules::CanadaSouth60);
    Menu::enter(&mut state, &mut app.ctx);
    app.clear_speech();
    activate(&mut state, &mut app.ctx, "Sleep 8 hours");
    let preview = app.main_lines().join(" ");
    assert!(
        preview.contains("A full 8-hour sleep resets your driving hours and your work day."),
        "{preview}"
    );
    assert!(
        preview.contains("Afterward, 13 hours of driving left."),
        "{preview}"
    );
    assert!(
        preview.contains("Your work day ends in 16 hours at"),
        "{preview}"
    );
}

#[test]
fn consecutive_three_and_seven_hours_are_a_full_reset_in_either_order() {
    for (first, second) in [(3, 7), (7, 3)] {
        let (mut app, drive, mut state) = setup();
        Menu::enter(&mut state, &mut app.ctx);
        let first_row = format!("Sleep {first} hours in sleeper berth");
        let second_row = format!("Sleep {second} hours in sleeper berth");
        activate(&mut state, &mut app.ctx, &first_row);
        activate(&mut state, &mut app.ctx, &first_row);
        app.clear_speech();
        activate(&mut state, &mut app.ctx, &second_row);
        let preview = app.main_lines().join(" ");
        assert!(preview.contains("A full 10-hour sleep resets"), "{preview}");
        assert!(preview.contains("Fatigue "), "{preview}");
        assert!(preview.contains("to 0"), "{preview}");
        assert!(
            preview.contains("Afterward, 11 hours of driving left."),
            "{preview}"
        );
        assert!(
            preview.contains("The delivery deadline will be in 2.0 hours"),
            "{preview}"
        );
        assert_eq!(
            with_drive(&drive, |d| d.trip.game_minutes),
            first as f64 * 60.0
        );
        app.clear_speech();
        activate(&mut state, &mut app.ctx, &second_row);
        let p = app.ctx.profile.as_ref().unwrap();
        assert_eq!(p.hos.driving_min, 0.0);
        assert_eq!(p.hos.duty_min, 0.0);
        assert_eq!(p.fatigue, 0.0);
        assert_eq!(with_drive(&drive, |d| d.trip.game_minutes), 600.0);
        let woke = app.main_lines().join(" ");
        assert!(woke.contains("Driving hours and work day reset."), "{woke}");
    }
}

#[test]
fn short_rest_never_raises_low_fatigue_or_hides_a_closed_window() {
    let (mut app, drive, mut state) = setup();
    Menu::enter(&mut state, &mut app.ctx);
    {
        let p = app.ctx.profile.as_mut().unwrap();
        p.fatigue = 5.0;
        p.hos.duty_min = 700.0;
    }
    activate(&mut state, &mut app.ctx, "Sleep 3 hours in sleeper berth");
    let preview = app.main_lines().join(" ");
    assert!(preview.contains("but your work day is over"), "{preview}");
    assert!(preview.contains("Fatigue 5 to 5"), "{preview}");
    assert_eq!(with_drive(&drive, |d| d.trip.game_minutes), 0.0);
    app.clear_speech();
    activate(&mut state, &mut app.ctx, "Sleep 3 hours in sleeper berth");
    let p = app.ctx.profile.as_ref().unwrap();
    assert_eq!(p.hos.duty_min, 880.0);
    assert_eq!(p.fatigue, 5.0);
    assert!(app
        .main_lines()
        .join(" ")
        .contains("and your work day is over."));
}

#[test]
fn keyboard_preview_then_escape_spends_nothing() {
    let (mut app, drive, mut state) = setup();
    Menu::enter(&mut state, &mut app.ctx);
    let row = state
        .menu()
        .items
        .iter()
        .position(|item| item.text(&state, &app.ctx) == "Sleep 10 hours")
        .unwrap();
    Menu::jump(&mut state, &mut app.ctx, row);
    let before_hos = app.ctx.profile.as_ref().unwrap().hos.clone();
    let before_fatigue = app.ctx.profile.as_ref().unwrap().fatigue;
    let before_cash = app.ctx.profile.as_ref().unwrap().money();
    let (before_time, before_fuel) = with_drive(&drive, |d| {
        d.trip.truck.fuel_gal = 60.0;
        assert!(d.trip.truck.start_apu());
        (d.trip.game_minutes, d.trip.truck.fuel_gal)
    });
    Menu::handle_event(&mut state, &mut app.ctx, &key(Key::Return));
    assert!(app.main_lines().join(" ").contains("Select again to sleep"));
    Menu::handle_event(&mut state, &mut app.ctx, &key(Key::Escape));
    let p = app.ctx.profile.as_ref().unwrap();
    assert_eq!(p.hos.driving_min, before_hos.driving_min);
    assert_eq!(p.hos.duty_min, before_hos.duty_min);
    assert_eq!(p.hos.since_break_min, before_hos.since_break_min);
    assert_eq!(p.fatigue, before_fatigue);
    assert_eq!(p.money(), before_cash);
    assert_eq!(with_drive(&drive, |d| d.trip.game_minutes), before_time);
    assert_eq!(with_drive(&drive, |d| d.trip.truck.fuel_gal), before_fuel);
    assert!(with_drive(&drive, |d| d.trip.truck.apu_on));
}

#[test]
fn cold_bunk_rest_rewards_powered_heat_and_preserves_the_same_legal_reset() {
    use ff_core::sim::cab::{ClimateMode, FanSpeed};
    use ff_core::sim::season::CAREER_START_DAY_OF_YEAR;

    for (powered, expected_fatigue) in [(true, 0.0), (false, 20.0)] {
        let (mut app, drive, mut state) = setup();
        with_drive(&drive, |d| {
            d.trip.weather.climate = "upper_midwest".into();
            d.trip.weather.game_hours = Some((15.0 - CAREER_START_DAY_OF_YEAR) * 24.0 + 8.0);
            assert!(d.trip.weather.parked_temperature_c().unwrap() < 0.0);
            d.trip.truck.stop_engine();
            d.trip.truck.fuel_gal = 40.0;
            d.cab.mode = ClimateMode::Heat;
            d.cab.fan = FanSpeed::Low;
            if powered {
                assert!(d.trip.truck.start_apu());
            }
        });
        Menu::enter(&mut state, &mut app.ctx);
        app.clear_speech();
        activate(&mut state, &mut app.ctx, "Sleep 10 hours");
        let forecast = app.main_lines().join(" ");
        assert_eq!(
            forecast.contains("You'll sleep less soundly in the cold"),
            !powered,
            "{forecast}"
        );
        assert!(
            forecast.contains(&format!("Fatigue 70 to {:.0}", expected_fatigue)),
            "{forecast}"
        );
        assert_eq!(with_drive(&drive, |d| d.trip.truck.fuel_gal), 40.0);
        app.clear_speech();
        activate(&mut state, &mut app.ctx, "Sleep 10 hours");
        let p = app.ctx.profile.as_ref().unwrap();
        assert!((p.fatigue - expected_fatigue).abs() < 1e-8);
        assert_eq!(p.hos.driving_min, 0.0);
        assert_eq!(p.hos.duty_min, 0.0);
        assert_eq!(with_drive(&drive, |d| d.trip.truck.apu_on), powered);
        assert_eq!(with_drive(&drive, |d| d.cab.fan), FanSpeed::Low);
        assert_eq!(
            with_drive(&drive, |d| d.trip.truck.fuel_gal < 40.0),
            powered
        );
        assert_eq!(
            app.main_lines()
                .join(" ")
                .contains("You slept less soundly without enough heat"),
            !powered
        );
    }
}

#[test]
fn hot_bunk_forecasts_the_tank_and_reefer_running_dry_and_reports_cargo_damage() {
    use ff_core::sim::cab::{ClimateMode, FanSpeed};
    use ff_core::sim::season::CAREER_START_DAY_OF_YEAR;

    let (mut app, drive, mut state) = setup();
    app.ctx.settings.units = "metric".to_string();
    with_drive(&drive, |d| {
        d.trip.weather.climate = "desert_southwest".into();
        d.trip.weather.game_hours = Some((200.0 - CAREER_START_DAY_OF_YEAR) * 24.0 + 15.0);
        assert!(d.trip.weather.parked_temperature_c().unwrap() > 30.0);
        let t = d.truck_mut();
        t.stop_engine();
        t.fuel_gal = 1.0;
        t.trailer_attached = true;
        t.cargo_kg = 10_000.0;
        t.set_cargo_needs_reefer(true);
        assert!(t.start_apu());
        d.cab.mode = ClimateMode::AirConditioning;
        d.cab.fan = FanSpeed::High;
    });
    Menu::enter(&mut state, &mut app.ctx);
    app.clear_speech();
    activate(&mut state, &mut app.ctx, "Sleep 10 hours");
    let forecast = app.main_lines().join(" ");
    for words in [
        "APU on. Reefer on. Air conditioning on.",
        "Expect to use 3.8 liters of diesel",
        "The tank will run dry",
        "Refrigerated freight will be unprotected",
        "You'll sleep less soundly in the heat",
        "percent cargo damage",
    ] {
        assert!(forecast.contains(words), "missing {words}: {forecast}");
    }
    assert_eq!(with_drive(&drive, |d| d.trip.truck.fuel_gal), 1.0);
    assert_eq!(with_drive(&drive, |d| d.trip.truck.cargo_damage_pct), 0.0);
    app.clear_speech();
    activate(&mut state, &mut app.ctx, "Sleep 10 hours");
    let wake = app.main_lines().join(" ");
    for words in [
        "Used 3.8 liters of diesel",
        "The tank ran dry",
        "Reefer stopped",
        "percent cargo damage",
    ] {
        assert!(wake.contains(words), "missing {words}: {wake}");
    }
    with_drive(&drive, |d| {
        let t = d.truck();
        assert_eq!(t.fuel_gal, 0.0);
        assert!(!t.apu_on && !t.reefer_on && !t.reefer_just_starved);
        assert!(t.cargo_damage_pct > 0.0);
        assert!(t.reefer_temp_out_of_range());
        let temp = ff_core::sim::vehicle::spoken_cargo_temp_degrees(t.cargo_temp_c, false);
        assert!(forecast.contains(&format!("Cargo temperature {temp}.")));
        assert!(wake.contains(&format!("Cargo temperature {temp}.")));
    });
    let fatigue = app.ctx.profile.as_ref().unwrap().fatigue;
    assert!(fatigue > 0.0 && fatigue < 20.0);
    assert!(forecast.contains(&format!("Fatigue 70 to {fatigue:.0}")));
}

#[test]
fn old_save_without_hotel_fields_restores_a_mild_unpowered_sleeper() {
    use freight_fate::states::driving::DrivingState;

    let (mut app, drive, mut state) = setup();
    let mut snapshot = with_drive(&drive, |d| {
        d.trip.truck.stop_engine();
        d.snapshot(&app.ctx)
    });
    let fields = snapshot.as_object_mut().unwrap();
    for key in [
        "apu_on",
        "reefer_on",
        "reefer_mode",
        "cargo_temp_c",
        "reefer_out_of_range_min",
    ] {
        fields.remove(key);
    }
    let mut restored =
        DrivingState::from_snapshot(&mut app.ctx, &snapshot).expect("legacy drive resumes");
    restored.trip.weather.climate = "pacific_northwest".to_string();
    restored.trip.weather.game_hours = Some(100.0 * 24.0 + 15.0);
    assert!((0.0..=30.0).contains(&restored.trip.weather.parked_temperature_c().unwrap()));
    assert!(!restored.truck().engine_on && !restored.truck().apu_on && !restored.truck().reefer_on);
    with_drive(&drive, |d| *d = restored);
    let before_fuel = with_drive(&drive, |d| d.truck().fuel_gal);
    Menu::enter(&mut state, &mut app.ctx);
    app.clear_speech();
    activate(&mut state, &mut app.ctx, "Sleep 10 hours");
    let forecast = app.main_lines().join(" ");
    assert!(
        forecast.contains("Expect to use 0.0 gallons of diesel"),
        "{forecast}"
    );
    assert!(!forecast.contains("sleep less soundly"), "{forecast}");
    activate(&mut state, &mut app.ctx, "Sleep 10 hours");
    assert_eq!(with_drive(&drive, |d| d.truck().fuel_gal), before_fuel);
    assert_eq!(app.ctx.profile.as_ref().unwrap().fatigue, 0.0);
}

#[test]
fn controller_pause_menu_can_prepare_the_parked_truck_without_keyboard_bindings() {
    use ff_core::sim::cab::FanSpeed;
    use freight_fate::controller::{fakes::FakePad, ControllerButton as Button};
    use freight_fate::playtest::harness::{PlaytestHarness, StartDelivery};
    use freight_fate::states::base::InputEvent;
    use freight_fate::states::driving::DrivingState;

    fn press(harness: &mut PlaytestHarness, button: Button) {
        harness
            .app
            .dispatch_controller(&InputEvent::ControllerButtonDown {
                button,
                instance_id: 0,
            });
        harness
            .app
            .dispatch_controller(&InputEvent::ControllerButtonUp {
                button,
                instance_id: 0,
            });
    }

    fn select(harness: &mut PlaytestHarness, label: &str) {
        let labels = harness.menu_labels();
        assert!(
            labels.iter().any(|row| row == label),
            "no {label:?} in {labels:?}"
        );
        for _ in &labels {
            if harness.focused_label().as_deref() == Some(label) {
                press(harness, Button::A);
                return;
            }
            press(harness, Button::DPadDown);
        }
        panic!("the controller never reached {label:?}");
    }

    let mut harness = PlaytestHarness::new();
    harness.start_delivery(StartDelivery::named("Parked controller"));
    harness.with_drive(|d, _| {
        d.tutorial = None;
        d.trip.truck.stop_engine();
        d.trip.truck.fuel_gal = 50.0;
        d.trip.truck.set_air_ready(true);
        d.trip.truck.trailer_attached = true;
        d.trip.truck.cargo_kg = 10000.0;
        d.trip.truck.set_cargo_needs_reefer(true);
        d.trip.truck.stop_reefer();
    });
    let controller = &mut harness.app.ctx.controller;
    controller.set_enabled(true);
    controller.bind_device(Box::new(FakePad::new(0)), "test pad");
    controller.set_id_pending(false);
    for action in ["APU on or off", "Reefer on or off", "Fan speed"] {
        press(&mut harness, Button::Start);
        select(&mut harness, "Driving commands");
        select(&mut harness, "Truck");
        select(&mut harness, action);
        assert!(harness.state_is::<DrivingState>());
    }
    assert!(harness.read_drive(|d| d.truck().apu_on && d.truck().reefer_on));
    assert!(!harness.read_drive(|d| d.truck().engine_on));
    assert_eq!(harness.read_drive(|d| d.cab.fan), FanSpeed::Low);
}
