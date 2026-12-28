// -- the driver window and the climate keys: Z, Alt Z, Shift Z ------------------------
//
// A player's ask (2026-10-17): pure ambience, so what is asserted is
// the confirmation and the sound, never an effect on the drive.

fn shift(k: Key) -> InputEvent {
    InputEvent::key_mods(k, Mods::SHIFT)
}

#[test]
fn test_z_lowers_the_driver_window_and_the_road_comes_in() {
    use freight_fate::audio::{CH_CAB_WIND, CH_CAB_WINDOW};
    let mut app = TestApp::new();
    let audio = app.record_audio();
    let mut d = a_drive(&mut app);
    d.trip.truck.engine_on = true;
    d.trip.truck.velocity_mps = mph_to_mps(65.0);
    app.clear_speech();

    d.handle_key_event(&mut app.ctx, &key(Key::Z));
    assert_eq!(last(&app), "Driver window down.");
    let motor = audio.borrow().loops[&CH_CAB_WINDOW].clone();
    assert_eq!(motor.key, "cab/window_lower");
    assert!(motor.pan < 0.0);

    // The glass takes its two seconds; the outside follows it down.
    d.update_cab_audio(&mut app.ctx, 1.0);
    let half = audio.borrow().outside_lift.unwrap();
    assert!(audio.borrow().loops.contains_key(&CH_CAB_WINDOW));
    assert!(window_stops(&audio).is_empty());
    d.update_cab_audio(&mut app.ctx, 1.0);
    let full = audio.borrow().outside_lift.unwrap();
    assert!(!audio.borrow().loops.contains_key(&CH_CAB_WINDOW));
    assert_eq!(window_stops(&audio), ["cab/window_bottom"]);
    assert!(1.0 < half && half < full, "{half} then {full}");
    let rush = audio.borrow().loops.get(&CH_CAB_WIND).cloned().unwrap();
    assert_eq!(rush.key, "cab/wind");
    assert!(rush.pan < 0.0, "the driver's window is on the left");

    d.handle_key_event(&mut app.ctx, &key(Key::Z));
    assert_eq!(last(&app), "Driver window up.");
    let motor = audio.borrow().loops[&CH_CAB_WINDOW].clone();
    assert_eq!(motor.key, "cab/window_raise");
    assert!(motor.pan < 0.0);
    d.update_cab_audio(&mut app.ctx, 3.0);
    assert!(!audio.borrow().loops.contains_key(&CH_CAB_WINDOW));
    assert_eq!(
        window_stops(&audio),
        ["cab/window_bottom", "cab/window_seal"]
    );
    assert_eq!(audio.borrow().outside_lift, Some(1.0));
    assert!(!audio.borrow().loops.contains_key(&CH_CAB_WIND));
}

fn window_stops(audio: &freight_fate::app::testing::AudioLog) -> Vec<String> {
    audio
        .borrow()
        .played
        .iter()
        .filter(|(key, ..)| matches!(key.as_str(), "cab/window_bottom" | "cab/window_seal"))
        .map(|(key, _, pan)| {
            assert!(*pan < 0.0);
            key.clone()
        })
        .collect()
}

#[test]
fn reversing_the_window_only_sounds_the_stop_the_glass_reaches() {
    use ff_core::sim::cab::GLASS_TRAVEL_S;
    use freight_fate::audio::CH_CAB_WINDOW;

    let mut app = TestApp::new();
    let audio = app.record_audio();
    let mut d = a_drive(&mut app);
    d.trip.truck.engine_on = false;
    let quarter = GLASS_TRAVEL_S / 4.0;
    d.handle_key_event(&mut app.ctx, &key(Key::Z));
    d.update_cab_audio(&mut app.ctx, quarter);
    d.handle_key_event(&mut app.ctx, &key(Key::Z));
    assert_eq!(audio.borrow().loops[&CH_CAB_WINDOW].key, "cab/window_raise");
    d.update_cab_audio(&mut app.ctx, quarter / 2.0);
    assert!(window_stops(&audio).is_empty());
    d.update_cab_audio(&mut app.ctx, quarter / 2.0);
    assert_eq!(window_stops(&audio), ["cab/window_seal"]);
    assert!(!audio.borrow().loops.contains_key(&CH_CAB_WINDOW));

    // Let the old two-second timer pass. A staged position is silent too.
    d.update_cab_audio(&mut app.ctx, GLASS_TRAVEL_S);
    d.cab.set_window(true);
    d.update_cab_audio(&mut app.ctx, 0.0);
    assert_eq!(window_stops(&audio), ["cab/window_seal"]);
    d.handle_key_event(&mut app.ctx, &key(Key::Z));
    d.update_cab_audio(&mut app.ctx, quarter);
    d.handle_key_event(&mut app.ctx, &key(Key::Z));
    assert_eq!(audio.borrow().loops[&CH_CAB_WINDOW].key, "cab/window_lower");
    d.update_cab_audio(&mut app.ctx, quarter);
    d.update_cab_audio(&mut app.ctx, GLASS_TRAVEL_S);
    assert!(!audio.borrow().loops.contains_key(&CH_CAB_WINDOW));
    assert_eq!(
        window_stops(&audio),
        ["cab/window_seal", "cab/window_bottom"]
    );
}

#[test]
fn a_window_resume_only_restarts_the_travel_and_an_old_pack_uses_one_motor() {
    use freight_fate::audio::CH_CAB_WINDOW;

    let mut app = TestApp::new();
    let audio = app.record_audio();
    let mut d = a_drive(&mut app);
    d.handle_key_event(&mut app.ctx, &key(Key::Z));
    d.update_cab_audio(&mut app.ctx, 0.6);
    app.ctx.audio.stop_loop_with(CH_CAB_WINDOW, 25);
    d.update_cab_audio(&mut app.ctx, 0.0);
    assert_eq!(audio.borrow().loops[&CH_CAB_WINDOW].key, "cab/window_lower");
    d.update_cab_audio(&mut app.ctx, 1.5);
    let presses = audio
        .borrow()
        .played
        .iter()
        .filter(|(key, _, pan)| key == "cab/window_lower_switch" && *pan < 0.0)
        .count();
    assert_eq!(presses, 1);
    assert_eq!(window_stops(&audio), ["cab/window_bottom"]);

    // A partial or older pack cannot supply the upper stop. The old
    // recording already includes one, so never play a second stop.
    audio
        .borrow_mut()
        .missing_assets
        .push("cab/window_seal".to_owned());
    audio.borrow_mut().played.clear();
    d.handle_key_event(&mut app.ctx, &key(Key::Z));
    assert_eq!(last(&app), "Driver window up.");
    assert_eq!(audio.borrow().loops[&CH_CAB_WINDOW].key, "cab/window_motor");
    d.update_cab_audio(&mut app.ctx, 2.1);
    assert!(!audio.borrow().loops.contains_key(&CH_CAB_WINDOW));
    assert!(audio
        .borrow()
        .played
        .iter()
        .all(|(key, ..)| !key.starts_with("cab/window_")));
}

#[test]
fn test_the_fan_steps_round_and_blows_with_engine_or_apu_power() {
    use freight_fate::audio::CH_CAB_FAN;
    let mut app = TestApp::new();
    let audio = app.record_audio();
    let mut d = a_drive(&mut app);
    d.trip.truck.engine_on = false;
    app.clear_speech();

    d.handle_key_event(&mut app.ctx, &alt(Key::Z));
    assert_eq!(last(&app), "Fan low.");
    d.update_cab_audio(&mut app.ctx, 0.1);
    assert!(
        !audio.borrow().loops.contains_key(&CH_CAB_FAN),
        "no blower with the engine and APU off"
    );

    d.toggle_apu(&mut app.ctx);
    assert!(d.trip.truck.apu_on);
    assert!(!d.trip.truck.engine_on);
    d.update_cab_audio(&mut app.ctx, 0.1);
    assert!(audio.borrow().loops.contains_key(&CH_CAB_FAN));

    d.toggle_apu(&mut app.ctx);
    d.update_cab_audio(&mut app.ctx, 0.1);
    assert!(!audio.borrow().loops.contains_key(&CH_CAB_FAN));

    d.trip.truck.engine_on = true;
    d.update_cab_audio(&mut app.ctx, 0.1);
    let low = audio.borrow().loops.get(&CH_CAB_FAN).cloned().unwrap();
    d.handle_key_event(&mut app.ctx, &alt(Key::Z));
    assert_eq!(last(&app), "Fan medium.");
    d.update_cab_audio(&mut app.ctx, 0.1);
    let medium = audio.borrow().loops.get(&CH_CAB_FAN).cloned().unwrap();
    assert!(medium.volume > low.volume && medium.rate > low.rate);
    assert!(medium.volume < 0.4 && medium.rate < 1.0);
    for _ in 0..3 {
        d.update_cab_audio(&mut app.ctx, 0.1);
    }
    let settled = audio.borrow().loops.get(&CH_CAB_FAN).cloned().unwrap();
    assert!((settled.volume - 0.4).abs() < 1e-9);
    assert!((settled.rate - 1.0).abs() < 1e-9);

    d.handle_key_event(&mut app.ctx, &alt(Key::Z));
    d.handle_key_event(&mut app.ctx, &alt(Key::Z));
    assert_eq!(last(&app), "Fan off.");
    d.update_cab_audio(&mut app.ctx, 0.1);
    assert!(!audio.borrow().loops.contains_key(&CH_CAB_FAN));
}

#[test]
fn parked_hotel_audio_follows_the_reefer_phase_apu_switch_and_fuel() {
    use ff_core::sim::vehicle::ReeferMode;
    use freight_fate::audio::{CH_APU, CH_CAB_FAN, CH_REEFER, CH_REEFER_COMPRESSOR};

    let mut app = TestApp::new();
    app.ctx.settings.auto_climate = false;
    let audio = app.record_audio();
    // Existing packs keep their steady machinery, with no transition clips.
    audio.borrow_mut().missing_assets.extend(
        ["vehicle/apu_start", "vehicle/apu_stop", "vehicle/reefer_engage"].map(str::to_owned)
    );
    let mut d = a_drive(&mut app);
    d.trip.truck.stop_engine();
    d.trip.truck.fuel_gal = 50.0;
    d.trip.truck.trailer_attached = true;
    d.trip.truck.cargo_kg = 10_000.0;
    d.trip.truck.set_cargo_needs_reefer(true);
    d.trip.truck.stop_reefer();
    d.trip.truck.ambient_temp_c = 30.0;

    d.handle_key_event(&mut app.ctx, &alt(Key::U));
    d.handle_key_event(&mut app.ctx, &alt(Key::Z));
    d.handle_key_event(&mut app.ctx, &alt(Key::R));
    d.update_cab_audio(&mut app.ctx, 0.1);

    {
        let log = audio.borrow();
        assert!(!d.trip.truck.engine_on);
        assert_eq!(log.loops[&CH_APU].key, "vehicle/apu_diesel");
        assert_eq!(log.loops[&CH_APU].pan, 0.0);
        assert_eq!(log.loops[&CH_CAB_FAN].key, "cab/fan");
        assert_eq!(log.loops[&CH_REEFER].key, "vehicle/reefer_unit");
        assert!(!log.loops.contains_key(&CH_REEFER_COMPRESSOR));
    }

    d.trip.truck.advance_hotel_power(0.0, 4000.0);
    assert_eq!(d.trip.truck.reefer_mode(), ReeferMode::Cooling);
    d.update_cab_audio(&mut app.ctx, 0.1);
    assert_eq!(audio.borrow().loops[&CH_REEFER_COMPRESSOR].key, "vehicle/reefer_compressor");

    d.trip.truck.advance_hotel_power(0.0, 2000.0);
    assert_eq!(d.trip.truck.reefer_mode(), ReeferMode::Holding);
    d.update_cab_audio(&mut app.ctx, 0.1);
    assert!(!audio.borrow().loops.contains_key(&CH_REEFER_COMPRESSOR));
    assert!(audio.borrow().loops.contains_key(&CH_REEFER));

    d.handle_key_event(&mut app.ctx, &alt(Key::R));
    d.update_cab_audio(&mut app.ctx, 0.1);
    assert!(!audio.borrow().loops.contains_key(&CH_REEFER));
    assert!(audio.borrow().loops.contains_key(&CH_APU));

    d.handle_key_event(&mut app.ctx, &alt(Key::R));
    d.trip.truck.fuel_gal = 0.00001;
    let events = d.trip.truck.advance_hotel_power(1.0, 1.0);
    assert!(events.apu_starved && events.reefer_starved);
    d.update_cab_audio(&mut app.ctx, 0.1);
    for channel in [CH_APU, CH_CAB_FAN, CH_REEFER, CH_REEFER_COMPRESSOR] {
        assert!(!audio.borrow().loops.contains_key(&channel));
    }
}

#[test]
fn parked_machinery_plays_each_real_transition_and_replaces_tails() {
    use freight_fate::audio::{CH_APU, CH_APU_TRANSITION, CH_REEFER_ENGAGE};

    let mut app = TestApp::new();
    app.ctx.settings.auto_climate = false;
    let audio = app.record_audio();
    let mut drive = a_drive(&mut app);
    drive.trip.truck.stop_engine();
    drive.trip.truck.fuel_gal = 50.0;
    drive.trip.truck.trailer_attached = true;
    drive.trip.truck.cargo_kg = 10_000.0;
    drive.trip.truck.set_cargo_needs_reefer(true);
    drive.trip.truck.ambient_temp_c = 30.0;
    drive.update_cab_audio(&mut app.ctx, 0.1);
    assert!(!audio.borrow().loops.contains_key(&CH_REEFER_ENGAGE));

    drive.handle_key_event(&mut app.ctx, &alt(Key::U));
    drive.update_cab_audio(&mut app.ctx, 0.5);
    assert_eq!(audio.borrow().loops[&CH_APU_TRANSITION].key, "vehicle/apu_start");
    assert!(!audio.borrow().loops.contains_key(&CH_APU));
    drive.handle_key_event(&mut app.ctx, &alt(Key::U));
    drive.update_cab_audio(&mut app.ctx, 0.8);
    assert!(!audio.borrow().loops.contains_key(&CH_APU_TRANSITION));
    assert!(!audio.borrow().loops.contains_key(&CH_APU));

    drive.handle_key_event(&mut app.ctx, &alt(Key::U));
    drive.update_cab_audio(&mut app.ctx, 0.5);
    drive.update_cab_audio(&mut app.ctx, 0.6);
    assert_eq!(audio.borrow().loops[&CH_APU].key, "vehicle/apu_diesel");
    drive.handle_key_event(&mut app.ctx, &alt(Key::U));
    assert_eq!(audio.borrow().loops[&CH_APU_TRANSITION].key, "vehicle/apu_stop");
    drive.handle_key_event(&mut app.ctx, &alt(Key::U));
    assert_eq!(audio.borrow().loops[&CH_APU_TRANSITION].key, "vehicle/apu_start");

    drive.trip.truck.advance_hotel_power(0.0, 4000.0);
    drive.update_cab_audio(&mut app.ctx, 0.05);
    assert_eq!(audio.borrow().loops[&CH_REEFER_ENGAGE].key, "vehicle/reefer_engage");
    drive.update_cab_audio(&mut app.ctx, 0.05);
    drive.update_cab_audio(&mut app.ctx, 0.05);
    for (needle, count) in [("vehicle/apu_start", 3), ("vehicle/apu_stop", 1), ("vehicle/reefer_engage", 1)] {
        assert_eq!(audio.borrow().played.iter().filter(|(key, _, _)| key == needle).count(), count, "{needle}");
    }

    use freight_fate::states::base::State;
    drive.tick_covered_music(&mut app.ctx, 0.1);
    drive.update_cab_audio(&mut app.ctx, 0.05);
    assert!(audio.borrow().loops.contains_key(&CH_APU));
    assert!(!audio.borrow().loops.contains_key(&CH_APU_TRANSITION));
    assert!(!audio.borrow().loops.contains_key(&CH_REEFER_ENGAGE));
}

#[test]
fn test_shift_z_flips_heat_and_air_conditioning_and_the_clutch_clicks_in() {
    let mut app = TestApp::new();
    let audio = app.record_audio();
    let mut d = a_drive(&mut app);
    d.trip.truck.engine_on = true;
    d.cab = ff_core::sim::cab::CabState::for_outside(Some(0.0), false);
    d.handle_key_event(&mut app.ctx, &alt(Key::Z));
    app.clear_speech();
    audio.borrow_mut().played.clear();

    d.handle_key_event(&mut app.ctx, &shift(Key::Z));
    assert_eq!(last(&app), "Air conditioning.");
    assert!(audio
        .borrow()
        .played
        .iter()
        .any(|(k, ..)| k == "cab/ac_clutch"));

    d.handle_key_event(&mut app.ctx, &shift(Key::Z));
    assert_eq!(last(&app), "Heat.");
}

// -- the radio through the cab's speakers ----------------------------------------------
//
// Joshua's pick (2026-10-18): the radio plays through the door speakers
// in the small cab, the open window brightens it, and Settings can make it
// clean. The drive tells the audio how; the voicing itself is Hearken's.

#[test]
fn test_the_radio_voicing_follows_the_glass_and_the_setting() {
    use freight_fate::audio::RadioVoicing;
    let mut app = TestApp::new();
    let audio = app.record_audio();
    let mut d = a_drive(&mut app);
    assert!(
        app.ctx.settings.radio_cab_speakers,
        "cab speakers by default"
    );

    d.update_cab_audio(&mut app.ctx, 0.1);
    assert_eq!(
        audio.borrow().radio_voicing.last(),
        Some(&Some(RadioVoicing {
            cab_speakers: true,
            window: 0.0
        }))
    );

    // Half way down after a second: the tone glides with the glass.
    d.handle_key_event(&mut app.ctx, &key(Key::Z));
    d.update_cab_audio(&mut app.ctx, 1.0);
    let half = audio
        .borrow()
        .radio_voicing
        .last()
        .copied()
        .flatten()
        .unwrap();
    assert!((half.window - 0.5).abs() < 1e-9, "{half:?}");
    d.update_cab_audio(&mut app.ctx, 1.0);
    let down = audio
        .borrow()
        .radio_voicing
        .last()
        .copied()
        .flatten()
        .unwrap();
    assert_eq!(down.window, 1.0);

    // Clean is heard at once, even with a menu over the drive.
    app.ctx.settings.radio_cab_speakers = false;
    d.tick_drive_music(&mut app.ctx, 0.0);
    let clean = audio
        .borrow()
        .radio_voicing
        .last()
        .copied()
        .flatten()
        .unwrap();
    assert!(!clean.cab_speakers);

    // The drive over, the music channel plays clean for the menus.
    d.exit_drive(&mut app.ctx);
    assert_eq!(audio.borrow().radio_voicing.last(), Some(&None));
}

#[test]
fn exterior_view_preserves_menu_speech_without_leaking_the_covered_drive() {
    use freight_fate::states::main_menu::MainMenuState;
    let mut app = TestApp::new();
    let mut drive = a_drive(&mut app);
    drive.cycle_audio_view(&mut app.ctx);
    app.ctx.push_state_with(drive, false);
    app.ctx.push_state_with(MainMenuState::new(), false);
    app.ctx.say("Menu navigation");
    assert_eq!(last(&app), "Menu navigation");
    app.ctx.covered_drive = Some(0);
    app.ctx.say("Background road");
    assert_eq!(last(&app), "Menu navigation");
    app.ctx.covered_drive = None;
    app.ctx.pop_state_with(false, false);
    app.ctx.say("Road");
    assert_eq!(last(&app), "Menu navigation");
}

#[test]
fn audio_view_cycles_and_is_restored_only_for_the_same_drive() {
    use freight_fate::audio::AudioView;
    let mut app = TestApp::new();
    let audio = app.record_audio();
    let mut drive = a_drive(&mut app);
    drive.enter_drive(&mut app.ctx);
    assert_eq!(audio.borrow().audio_views.last(), Some(&AudioView::Driver));
    app.clear_speech();

    let shortcut = InputEvent::key_mods(Key::V, Mods::ALT);
    drive.handle_key_event(&mut app.ctx, &shortcut);
    assert_eq!(last(&app), "Audio view: Hood");
    app.ctx.say("Driver only");
    app.ctx.say_event("Road event");
    assert_eq!(last(&app), "Audio view: Hood");
    assert!(app.event_lines().is_empty());
    assert_eq!(audio.borrow().audio_views.last(), Some(&AudioView::Hood));
    drive.exit_drive(&mut app.ctx);
    assert_eq!(audio.borrow().audio_views.last(), Some(&AudioView::Driver));
    drive.enter_drive(&mut app.ctx);
    assert_eq!(audio.borrow().audio_views.last(), Some(&AudioView::Hood));

    drive.handle_key_event(&mut app.ctx, &shortcut);
    assert_eq!(last(&app), "Audio view: Outside chase");
    drive.handle_key_event(&mut app.ctx, &shortcut);
    assert_eq!(last(&app), "Audio view: Driver's seat");
    app.ctx.say("Driver restored");
    assert_eq!(last(&app), "Driver restored");
    drive.handle_key_event(&mut app.ctx, &shortcut);
    drive.exit_drive(&mut app.ctx);
    let mut next_drive = a_drive(&mut app);
    next_drive.enter_drive(&mut app.ctx);
    assert_eq!(audio.borrow().audio_views.last(), Some(&AudioView::Driver));
}
