// -- mechanical switch and dial cues for cab controls --------------------------------

fn played_switch_keys(audio: &freight_fate::app::testing::AudioLog) -> Vec<String> {
    audio
        .borrow()
        .played
        .iter()
        .filter(|(k, ..)| k.starts_with("cab/switch_"))
        .map(|(k, ..)| k.clone())
        .collect()
}

#[test]
fn test_cruise_and_high_idle_switches_click_only_on_changes() {
    use ff_core::cab_sounds::SWITCH_CRUISE_KEY;
    use ff_core::sim::vehicle::{HIGH_IDLE_MAX_RPM, HIGH_IDLE_MIN_RPM};

    let mut app = TestApp::new();
    let audio = app.record_audio();
    let mut d = a_drive(&mut app);

    // Refused cruise press (engine off / stopped) stays silent.
    d.trip.truck.engine_on = false;
    d.trip.truck.parking_brake = false;
    d.trip.truck.velocity_mps = 0.0;
    audio.borrow_mut().played.clear();
    d.toggle_cruise(&mut app.ctx);
    assert!(played_switch_keys(&audio).is_empty());

    // Adjusting cruise while off stays silent.
    d.adjust_cruise(&mut app.ctx, 1, false);
    assert!(played_switch_keys(&audio).is_empty());

    // High idle on, step up, clamped step stays silent, step off.
    d.trip.truck.engine_on = true;
    d.trip.truck.parking_brake = true;
    d.trip.truck.velocity_mps = 0.0;
    d.toggle_cruise(&mut app.ctx);
    assert_eq!(played_switch_keys(&audio), [SWITCH_CRUISE_KEY]);

    audio.borrow_mut().played.clear();
    d.adjust_cruise(&mut app.ctx, 1, false);
    assert_eq!(played_switch_keys(&audio), [SWITCH_CRUISE_KEY]);

    d.trip.truck.high_idle_rpm = Some(HIGH_IDLE_MAX_RPM);
    audio.borrow_mut().played.clear();
    d.adjust_cruise(&mut app.ctx, 1, false);
    assert!(played_switch_keys(&audio).is_empty());

    d.trip.truck.high_idle_rpm = Some(HIGH_IDLE_MIN_RPM);
    d.adjust_cruise(&mut app.ctx, -1, false);
    assert!(played_switch_keys(&audio).is_empty());

    d.toggle_cruise(&mut app.ctx);
    assert_eq!(played_switch_keys(&audio), [SWITCH_CRUISE_KEY]);

    // Rolling cruise toggle on, adjust, toggle off, resume.
    d.trip.truck.parking_brake = false;
    d.trip.truck.velocity_mps = mph_to_mps(55.0);
    audio.borrow_mut().played.clear();
    d.toggle_cruise(&mut app.ctx);
    assert_eq!(played_switch_keys(&audio), [SWITCH_CRUISE_KEY]);

    audio.borrow_mut().played.clear();
    d.adjust_cruise(&mut app.ctx, 1, false);
    assert_eq!(played_switch_keys(&audio), [SWITCH_CRUISE_KEY]);

    audio.borrow_mut().played.clear();
    d.toggle_cruise(&mut app.ctx);
    assert_eq!(played_switch_keys(&audio), [SWITCH_CRUISE_KEY]);

    audio.borrow_mut().played.clear();
    d.resume_cruise(&mut app.ctx);
    assert_eq!(played_switch_keys(&audio), [SWITCH_CRUISE_KEY]);
}

#[test]
fn test_jake_and_cab_controls_play_distinct_switch_families() {
    use ff_core::cab_sounds::{SWITCH_DETENT_KEY, SWITCH_ROCKER_KEY};

    let mut app = TestApp::new();
    let audio = app.record_audio();
    let mut d = a_drive(&mut app);
    d.trip.truck.engine_on = true;
    d.trip.truck.transmission.automatic = false;

    // Stage key with jake off is a no-op and stays silent.
    audio.borrow_mut().played.clear();
    d.select_jake_stage(&mut app.ctx, 2);
    assert!(played_switch_keys(&audio).is_empty());

    // Jake toggle (rocker), stage selector (detent), cycle (detent), auto-jake (rocker).
    d.toggle_engine_brake(&mut app.ctx);
    d.select_jake_stage(&mut app.ctx, 3);
    d.cycle_jake_stage(&mut app.ctx);
    d.toggle_auto_jake_enabled(&mut app.ctx);
    assert_eq!(
        played_switch_keys(&audio),
        [
            SWITCH_ROCKER_KEY,
            SWITCH_DETENT_KEY,
            SWITCH_DETENT_KEY,
            SWITCH_ROCKER_KEY,
        ]
    );

    // Wipers (detent), fan (detent), climate (rocker), transmission mode (rocker, Alt+T).
    audio.borrow_mut().played.clear();
    d.step_wipers(&mut app.ctx);
    d.step_cab_fan(&mut app.ctx);
    d.toggle_cab_climate(&mut app.ctx);
    d.handle_key_event(&mut app.ctx, &alt(Key::T));
    assert_eq!(
        played_switch_keys(&audio),
        [
            SWITCH_DETENT_KEY,
            SWITCH_DETENT_KEY,
            SWITCH_ROCKER_KEY,
            SWITCH_ROCKER_KEY,
        ]
    );

    // Reefer error (no reefer load) stays silent; APU toggle plays rocker.
    audio.borrow_mut().played.clear();
    d.trip.truck.cargo_kg = 0.0;
    d.toggle_reefer(&mut app.ctx);
    assert!(played_switch_keys(&audio).is_empty());

    d.trip.truck.fuel_gal = 50.0;
    d.toggle_apu(&mut app.ctx);
    d.toggle_apu(&mut app.ctx);
    assert_eq!(
        played_switch_keys(&audio),
        [SWITCH_ROCKER_KEY, SWITCH_ROCKER_KEY]
    );
}

#[test]
fn test_radio_switches_click_only_on_actual_changes() {
    use ff_core::cab_sounds::SWITCH_RADIO_KEY;

    let mut app = TestApp::new();
    let audio = app.record_audio();
    let mut d = a_drive(&mut app);

    // No engine power: radio toggle plays error only, no switch click.
    d.trip.truck.engine_on = false;
    audio.borrow_mut().played.clear();
    d.toggle_radio(&mut app.ctx);
    assert!(played_switch_keys(&audio).is_empty());

    // Volume clamped at 0.0 or 1.0 stays silent; real step clicks.
    app.ctx.settings.radio_volume = 1.0;
    audio.borrow_mut().played.clear();
    d.adjust_radio_volume(&mut app.ctx, 1);
    assert!(played_switch_keys(&audio).is_empty());

    d.adjust_radio_volume(&mut app.ctx, -1);
    assert_eq!(played_switch_keys(&audio), [SWITCH_RADIO_KEY]);

    // Engine on: toggle radio on and tune click.
    d.trip.truck.engine_on = true;
    audio.borrow_mut().played.clear();
    d.toggle_radio(&mut app.ctx);
    assert_eq!(played_switch_keys(&audio), [SWITCH_RADIO_KEY]);
}
