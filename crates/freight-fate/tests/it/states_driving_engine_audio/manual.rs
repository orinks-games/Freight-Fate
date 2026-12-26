//! Manual gear changes, clutch, and unloaded revs.

use super::*;

#[test]
fn test_manual_clutch_out_ducks_load_but_keeps_live_revs() {
    // Manual shifting: the player owns the engine while the clutch is out --
    // a throttle blip must stay audible (rev-matching is a skill) -- but the
    // engine unloads to the shift cap and swells back on engagement.
    let (mut harness, log) = a_drive("Clutch Out");
    harness.with_drive(|drive, _| {
        let truck = drive.truck_mut();
        truck.set_air_ready(false);
        truck.engine_on = true;
        // Fifth at 11 m/s exceeds governed RPM and cuts fuel on engagement.
        truck.velocity_mps = 6.5;
        truck.transmission.automatic = false;
        truck.transmission.gear = 5;
        truck.transmission.clutch = 1.0; // pedal down
        truck.throttle = 1.0; // a blip while the clutch is out
        truck.rpm = 1400.0;
    });

    update_audio(&mut harness, 0.0);
    let (rpm, load) = last_rpm(&log);
    assert_eq!(rpm, 1400.0);
    assert!(
        close(load, SHIFT_LOAD_CAP),
        "live revs, ducked load: {load}"
    );
    assert_eq!(
        log.borrow().ducks.last().copied(),
        Some(1.0),
        "manual clutch-out keeps full engine volume for rev audibility"
    );

    harness.with_drive(|drive, _| drive.truck_mut().rpm = 1650.0); // the blip climbs
    update_audio(&mut harness, 0.0);
    let (rpm, load) = last_rpm(&log);
    assert_eq!(rpm, 1650.0, "the voice must follow, not hold");
    assert!(close(load, SHIFT_LOAD_CAP), "{load}");

    harness.with_drive(|drive, _| drive.truck_mut().transmission.clutch = 0.0); // hooked back up
    update_audio(&mut harness, 0.1); // recovery ramps with real time, not a sync
    let (rpm, load) = last_rpm(&log);
    assert_eq!(rpm, 1650.0);
    assert!(
        load > SHIFT_LOAD_CAP,
        "the engine speaks under load again: {load}"
    );
}

#[test]
fn free_revs_in_neutral_or_parked_in_gear_keep_pitch_without_boost() {
    use freight_fate::audio::CH_TURBO;

    let (mut harness, log) = a_drive("Free revs");
    for (gear, parked) in [(0, false), (1, true)] {
        harness.with_drive(|drive, _| {
            let t = drive.truck_mut();
            t.set_air_ready(parked);
            t.engine_on = true;
            t.specs.turbo_level = 1.0;
            t.transmission.gear = gear;
            t.transmission.clutch = 0.0;
            t.transmission.shift_timer = 0.0;
            t.velocity_mps = 0.0;
            t.throttle = 1.0;
            t.rpm = 1800.0;
        });
        update_audio(&mut harness, 0.0);
        assert_eq!(last_rpm(&log), (1800.0, SHIFT_LOAD_CAP));
        assert_eq!(log.borrow().ducks.last().copied(), Some(1.0));
        harness.with_drive(|drive, _| drive.truck_mut().throttle = 0.0);
        update_audio(&mut harness, 0.05);
    }
    assert!(!loops(&log)
        .iter()
        .any(|call| matches!(call, LoopCall::Start(CH_TURBO, ..))));
    assert!(!played_keys(&log)
        .iter()
        .any(|key| key == ff_core::sim::turbo::TURBO_BLOWOFF_KEY));
    harness.with_drive(|drive, _| {
        let truck = drive.truck_mut();
        truck.parking_brake = false;
        truck.velocity_mps = 2.0;
        truck.throttle = 1.0;
    });
    update_audio(&mut harness, 0.0);
    assert!(loops(&log)
        .iter()
        .any(|call| matches!(call, LoopCall::Start(CH_TURBO, ..))));
    let (rpm, load) = last_rpm(&log);
    assert_eq!(rpm, 1800.0);
    assert!(load > 0.0 && load < 1.0, "traction-limited launch: {load}");
    assert!(close(
        load,
        harness.read_drive(|d| d.truck().transmitted_load())
    ));
}

#[test]
fn governor_unloads_engine_at_unchanged_speed_revs_and_pedal() {
    let (mut harness, log) = a_drive("Governor");
    harness.with_drive(|drive, _| {
        let t = drive.truck_mut();
        t.set_air_ready(false);
        t.engine_on = true;
        t.transmission.gear = 9;
        t.velocity_mps = 20.0;
        t.rpm = t.specs.peak_torque_rpm;
        t.throttle = 0.8;
        t.speed_cap_mph = None;
    });
    update_audio(&mut harness, 0.0);
    let (rpm, pulling) = last_rpm(&log);
    assert!(close(pulling, 0.8));
    harness.with_drive(|drive, _| drive.truck_mut().speed_cap_mph = Some(40.0));
    update_audio(&mut harness, 0.0);
    assert_eq!(last_rpm(&log), (rpm, 0.0));
}

#[test]
fn test_engine_audio_load_tracks_manual_throttle_smoothly() {
    let (mut harness, log) = a_drive("Throttle Filter");
    harness.with_drive(|drive, _| {
        let truck = drive.truck_mut();
        truck.set_air_ready(false);
        truck.engine_on = true;
        truck.velocity_mps = 20.0;
        truck.transmission.gear = 9;
        truck.rpm = truck.specs.peak_torque_rpm;
        truck.transmission.automatic = false;
        truck.transmission.shift_timer = 0.0;
        drive.engine_audio_throttle = 0.5;
        drive.truck_mut().throttle = 0.75;
    });
    update_audio(&mut harness, 0.1);
    let rising = last_rpm(&log).1;
    harness.with_drive(|drive, _| drive.truck_mut().throttle = 0.25);
    update_audio(&mut harness, 0.1);
    let falling = last_rpm(&log).1;

    // At peak torque with full grip, pedal and transmitted load agree.
    let step = 0.1 / ENGINE_LOAD_SMOOTH_S;
    assert!(close(rising, 0.5 + (0.75 - 0.5) * step), "{rising}");
    assert!(close(falling, rising + (0.25 - rising) * step), "{falling}");
    assert!(0.25 < falling && falling < rising && rising < 0.75);
}

#[test]
fn manual_neutral_plays_the_lever_once_without_engaging() {
    use freight_fate::states::base::Key;
    let (mut harness, log) = a_drive("Manual Neutral");
    for keyboard in [true, false] {
        harness.with_drive(|drive, _| {
            let tr = &mut drive.truck_mut().transmission;
            tr.automatic = false;
            tr.gear = 1;
            tr.clutch = 1.0;
        });
        log.borrow_mut().banks.clear();
        if keyboard {
            harness.press_key(Key::N, None);
            harness.press_key(Key::N, None);
        } else {
            use freight_fate::controller::ControllerButton;
            use freight_fate::states::base::InputEvent;
            harness.with_drive(|drive, ctx| {
                drive.handle_controller_event(
                    ctx,
                    &InputEvent::ControllerButtonDown {
                        button: ControllerButton::X,
                        instance_id: 0,
                    },
                );
            });
        }
        harness.with_drive(|drive, _| {
            let tr = &mut drive.truck_mut().transmission;
            assert!(tr.in_neutral());
            tr.clutch = 0.0;
            tr.shift_timer = 0.0;
        });
        update_audio(&mut harness, 0.0);
        assert_eq!(
            log.borrow().banks.as_slice(),
            &[("vehicle/shift_manual".to_string(), 1.0)]
        );
    }
}

#[test]
fn test_manual_shift_clunks_at_the_lever_and_again_when_the_gear_takes() {
    // Automatic shifts are kachunk -- sigh -- kachunk; a manual one used to
    // be a single clunk at the lever and silence when the clutch came back
    // in (tester ask, 2026-09-14). The second clunk waits for the gear to
    // actually take: clutch in, lever time over.
    let (mut harness, log) = a_drive("Manual Clunk");
    harness.with_drive(|drive, _| {
        let truck = drive.truck_mut();
        truck.set_air_ready(false);
        truck.start_engine();
        truck.transmission.automatic = false;
        truck.transmission.gear = 4;
        truck.velocity_mps = 12.0;
        truck.rpm = 1500.0;
        truck.transmission.clutch = 1.0; // pedal down
    });
    log.borrow_mut().banks.clear();
    log.borrow_mut().played.clear();
    harness.with_drive(|drive, ctx| drive.manual_shift(ctx, 5));
    assert_eq!(
        log.borrow().banks.as_slice(),
        &[("vehicle/shift_manual".to_string(), 1.0)],
        "the lever clunk, at full level"
    );
    assert!(
        !log.borrow()
            .played
            .iter()
            .any(|(k, _)| k == ff_core::cab_sounds::SPLITTER_CLICK_KEY),
        "low-range 4->5 shift does not cross the range split"
    );

    // Crossing the 10-speed range split (5 -> 6) adds the splitter click.
    log.borrow_mut().banks.clear();
    log.borrow_mut().played.clear();
    harness.with_drive(|drive, ctx| drive.manual_shift(ctx, 6));
    assert_eq!(
        log.borrow().banks.as_slice(),
        &[("vehicle/shift_manual".to_string(), 1.0)],
    );
    assert_eq!(
        log.borrow().played.as_slice(),
        &[(ff_core::cab_sounds::SPLITTER_CLICK_KEY.to_string(), 1.0)],
        "one quieter splitter click on entry to high range"
    );

    // Clutch still down through the lever time: nothing engages, nothing
    // plays.
    log.borrow_mut().banks.clear();
    update_audio(&mut harness, 0.0);
    assert!(log.borrow().banks.is_empty(), "{:#?}", log.borrow().banks);

    // Clutch back in and the lever time up: the gear takes.
    harness.with_drive(|drive, _| {
        drive.truck_mut().transmission.clutch = 0.0;
        drive.truck_mut().transmission.shift_timer = 0.0;
    });
    update_audio(&mut harness, 0.0);
    assert_eq!(
        log.borrow().banks.as_slice(),
        &[("vehicle/shift_manual".to_string(), SHIFT_END_CLUNK_VOLUME)],
        "the engagement clunk, softer"
    );

    // Once only.
    log.borrow_mut().banks.clear();
    update_audio(&mut harness, 0.0);
    assert!(log.borrow().banks.is_empty(), "{:#?}", log.borrow().banks);

    // A shift taken to neutral engages nothing, so it owes nothing.
    harness.with_drive(|drive, _| {
        drive.truck_mut().transmission.clutch = 1.0;
        drive.manual_engage_clunk_pending = true;
        drive.truck_mut().transmission.gear = 0;
        drive.truck_mut().transmission.clutch = 0.0;
        drive.truck_mut().transmission.shift_timer = 0.0;
    });
    log.borrow_mut().banks.clear();
    update_audio(&mut harness, 0.0);
    assert!(log.borrow().banks.is_empty(), "{:#?}", log.borrow().banks);
}

#[test]
fn test_manual_splitter_click_plays_when_shifting_through_neutral_between_5th_and_6th() {
    let (mut harness, log) = a_drive("Manual Splitter Neutral");
    harness.with_drive(|drive, _| {
        let truck = drive.truck_mut();
        truck.set_air_ready(false);
        truck.start_engine();
        truck.transmission.automatic = false;
        truck.transmission.gear = 5;
        truck.velocity_mps = 15.0;
        truck.rpm = 1600.0;
        truck.transmission.clutch = 1.0;
    });

    // 5 -> N -> 6 plays the splitter click on entering 6th, not on entering neutral.
    log.borrow_mut().played.clear();
    harness.with_drive(|drive, ctx| drive.manual_shift(ctx, 0));
    assert!(
        !log.borrow()
            .played
            .iter()
            .any(|(k, _)| k == ff_core::cab_sounds::SPLITTER_CLICK_KEY),
        "shifting 5 -> N should not click the splitter"
    );

    log.borrow_mut().played.clear();
    harness.with_drive(|drive, ctx| drive.manual_shift(ctx, 6));
    assert_eq!(
        log.borrow().played.as_slice(),
        &[(ff_core::cab_sounds::SPLITTER_CLICK_KEY.to_string(), 1.0)],
        "5 -> N -> 6 should play the splitter click on entering 6th"
    );

    // 6 -> N -> 5 plays the splitter click on entering 5th, not on entering neutral.
    log.borrow_mut().played.clear();
    harness.with_drive(|drive, ctx| drive.manual_shift(ctx, 0));
    assert!(
        !log.borrow()
            .played
            .iter()
            .any(|(k, _)| k == ff_core::cab_sounds::SPLITTER_CLICK_KEY),
        "shifting 6 -> N should not click the splitter"
    );

    log.borrow_mut().played.clear();
    harness.with_drive(|drive, ctx| drive.manual_shift(ctx, 5));
    assert_eq!(
        log.borrow().played.as_slice(),
        &[(ff_core::cab_sounds::SPLITTER_CLICK_KEY.to_string(), 1.0)],
        "6 -> N -> 5 should play the splitter click on entering 5th"
    );

    // Returning to the same range through neutral (5 -> N -> 5) does not click.
    log.borrow_mut().played.clear();
    harness.with_drive(|drive, ctx| {
        drive.manual_shift(ctx, 0);
        drive.manual_shift(ctx, 5);
    });
    assert!(
        !log.borrow()
            .played
            .iter()
            .any(|(k, _)| k == ff_core::cab_sounds::SPLITTER_CLICK_KEY),
        "5 -> N -> 5 stays in low range and should not click the splitter"
    );
}

#[test]
fn test_default_keyboard_neutral_shifts_between_5th_and_6th_and_plays_splitter_click() {
    use freight_fate::states::base::{InputEvent, Key, Mods};

    let (mut harness, log) = a_drive("Keyboard Neutral 5th 6th Splitter");
    harness.with_drive(|drive, _| {
        let truck = drive.truck_mut();
        truck.set_air_ready(false);
        truck.start_engine();
        truck.transmission.automatic = false;
        truck.transmission.gear = 5;
        truck.velocity_mps = 16.0 / 2.23694; // ~1755 RPM in 5th, ~1256 RPM in 6th
        truck.rpm = 1755.0;
    });

    // Press N -> Neutral (no splitter click).
    log.borrow_mut().played.clear();
    harness.press_key(Key::N, None);
    assert_eq!(
        harness.read_drive(|d| d.truck().transmission.gear),
        0,
        "N should enter neutral"
    );
    assert!(
        !log.borrow()
            .played
            .iter()
            .any(|(k, _)| k == ff_core::cab_sounds::SPLITTER_CLICK_KEY),
        "5 -> N should not click the splitter"
    );

    // Hold Shift and press W -> 6th gear with splitter click.
    log.borrow_mut().played.clear();
    harness.with_drive(|drive, ctx| {
        drive.handle_key_event(ctx, &InputEvent::key_mods(Key::W, Mods::SHIFT));
    });
    assert_eq!(
        harness.read_drive(|d| d.truck().transmission.gear),
        6,
        "Shift+W from neutral after 5th at 16 mph should engage 6th gear"
    );
    assert_eq!(
        log.borrow().played.as_slice(),
        &[(ff_core::cab_sounds::SPLITTER_CLICK_KEY.to_string(), 1.0)],
        "5 -> N -> 6 via default keyboard bindings should play the splitter click"
    );

    // Press N -> Neutral, then Shift+Q -> 5th gear with splitter click.
    log.borrow_mut().played.clear();
    harness.press_key(Key::N, None);
    assert_eq!(harness.read_drive(|d| d.truck().transmission.gear), 0);
    assert!(
        !log.borrow()
            .played
            .iter()
            .any(|(k, _)| k == ff_core::cab_sounds::SPLITTER_CLICK_KEY),
        "6 -> N should not click the splitter"
    );

    log.borrow_mut().played.clear();
    harness.with_drive(|drive, ctx| {
        drive.handle_key_event(ctx, &InputEvent::key_mods(Key::Q, Mods::SHIFT));
    });
    assert_eq!(
        harness.read_drive(|d| d.truck().transmission.gear),
        5,
        "Shift+Q from neutral after 6th at 16 mph should engage 5th gear"
    );
    assert_eq!(
        log.borrow().played.as_slice(),
        &[(ff_core::cab_sounds::SPLITTER_CLICK_KEY.to_string(), 1.0)],
        "6 -> N -> 5 via default keyboard bindings should play the splitter click"
    );
}
