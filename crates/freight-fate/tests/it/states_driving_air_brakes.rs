//! The air system at the wheel: the cold-start sequence, the low-air and
//! spring-brake warnings, the lane-departure call that shares their interrupt
//! guarantee, the pull-over that replaced the old speeding strike, and pulling
//! the parking valve at speed.
//!
//! Ported from `tests/test_driving_features.py` (the air-brake block from
//! `test_terse_air_brake_startup_omits_control_instructions` through
//! `test_a_pull_over_flushes_event_voice`, plus
//! `test_setting_the_parking_brake_at_speed_dynamites_the_brakes`).
//!
//! Two Python seams have no Rust equivalent and are arranged for real here:
//! `monkeypatch.setattr(pygame.key, "get_pressed", ...)` is `ctx.input.press`,
//! the same held-key store the shipped input loop writes; and the pair
//! `monkeypatch.setattr(driving.lane, "update"/"describe", ...)` is replaced
//! by putting the truck genuinely off the pavement and letting the real lane
//! model time out its own grace period -- which also means the line under
//! test is the real `LaneKeeping::describe`, not the invented "Right rumble
//! strip." the Python stub returned.

use ff_core::sim::enforcement_observe::OBSERVE_HOLD_MI;
use ff_core::sim::enforcement_posts::{method_by_kind, EnforcementPost, KIND_MEDIAN};
use ff_core::sim::lane::MAX_OFFSET;
use ff_core::sim::weather::WeatherKind;

use freight_fate::playtest::harness::{key_event, PlaytestHarness, StartDelivery};
use freight_fate::states::base::{InputEvent, Key, Mods};

const DT: f64 = 1.0 / 60.0;
const MPH_PER_MPS: f64 = 2.2369362920544;

// -- rigging -------------------------------------------------------------------------

/// `start_drive(app)` plus `quiet_trip(driving)`: a loaded delivery on an
/// empty road under a clear sky, with the walkthrough already finished.
fn a_drive(name: &str) -> PlaytestHarness {
    let mut harness = PlaytestHarness::new();
    harness.start_delivery(StartDelivery::named(name));
    harness.with_drive(|drive, _| {
        // First-run guidance ignores verbosity (R15), so a terse case has to
        // silence the walkthrough the honest way: this driver has finished it.
        drive.tutorial = None;
        drive.departure_checked = true;
        drive.trip.hazard_check_mi = 1e9;
        drive.trip.inspection_check_mi = 1e9;
        drive.trip.traffic_manager.rolling_bubble = false;
        drive.trip.set_npc_vehicles(Vec::new());
        drive.trip.traffic_pressures.clear();
        // Congestion zones re-inject slow NPC traffic when entered.
        drive.trip.zones.retain(|z| z.aadt.is_none());
        drive.trip.weather.current = WeatherKind::Clear;
    });
    harness.clear_speech();
    harness
}

/// One plain frame of the drive: no harness throttle policy, just the clock
/// and `update_frame`, so what the truck does is what the held keys ask for.
fn frame(harness: &mut PlaytestHarness) {
    harness.advance_clock(DT);
    harness.with_drive(|drive, ctx| drive.update_frame(ctx, DT));
}

fn press(harness: &mut PlaytestHarness, key: Key) {
    harness.with_drive(move |drive, ctx| drive.handle_key_event(ctx, &key_event(key, None)));
}

fn main_lines(harness: &PlaytestHarness) -> Vec<String> {
    harness.app.main_lines()
}

fn event_calls(harness: &PlaytestHarness) -> Vec<(String, bool)> {
    harness.app.event_calls()
}

// -- the cold start -------------------------------------------------------------------

#[test]
fn test_terse_air_brake_startup_omits_control_instructions() {
    let mut harness = a_drive("Terse Air");
    harness.app.ctx.settings.driving_speech = "quiet".to_string();
    harness.with_drive(|drive, _| drive.truck_mut().set_cold_air_start());
    harness.app.ctx.input.press(Key::Up, Mods::NONE);
    harness.clear_speech();

    press(&mut harness, Key::E);
    for _ in 0..60 {
        frame(&mut harness);
    }

    let spoken = main_lines(&harness);
    assert!(
        spoken
            .last()
            .expect("the start-up says something")
            .ends_with("Air 55 psi."),
        "{spoken:#?}"
    );
    let event_texts: Vec<String> = event_calls(&harness).into_iter().map(|(t, _)| t).collect();
    assert!(
        event_texts.iter().any(|t| t == "Air pressure 55 psi."),
        "{event_texts:#?}"
    );
    assert!(
        event_texts.iter().all(|t| !t.contains("Wait for")),
        "{event_texts:#?}"
    );
    assert!(
        event_texts.iter().all(|t| !t.contains("press P")),
        "{event_texts:#?}"
    );

    press(&mut harness, Key::P);
    // The exact psi depends on how much rpm the first second of running
    // banked (shift timing shifts it by one); terseness is the assertion.
    let last = main_lines(&harness).last().cloned().unwrap_or_default();
    assert!(
        last.starts_with("Parking brake set. Air pressure"),
        "{last}"
    );
    assert!(last.ends_with("psi."), "{last}");
    assert!(!last.to_lowercase().contains("wait for"), "{last}");

    for _ in 0..(60 * 15) {
        frame(&mut harness);
        if harness.read_drive(|d| d.truck().air_ready()) {
            break;
        }
    }

    let last_event = event_calls(&harness)
        .last()
        .cloned()
        .expect("the air-ready cue speaks");
    assert_eq!(last_event.0, "Air ready.", "{last_event:?}");
    assert!(!last_event.0.contains("Press P"), "{last_event:?}");
}

#[test]
fn test_air_brake_startup_blocks_movement_until_ready_and_released() {
    let mut harness = a_drive("Air Start");
    let log = harness.app.record_audio();
    harness.with_drive(|drive, _| drive.truck_mut().set_cold_air_start());
    harness.app.ctx.input.press(Key::Up, Mods::NONE);
    harness.clear_speech();

    press(&mut harness, Key::E);
    for _ in 0..60 {
        frame(&mut harness);
    }

    assert_eq!(harness.read_drive(|d| d.truck().speed_mph()), 0.0);
    assert!(harness.read_drive(|d| d.truck().parking_brake));
    assert!(
        event_calls(&harness)
            .iter()
            .any(|(t, _)| t.starts_with("Air pressure")),
        "{:#?}",
        event_calls(&harness)
    );

    press(&mut harness, Key::P);
    assert!(harness.read_drive(|d| d.truck().parking_brake));
    let last = main_lines(&harness).last().cloned().unwrap_or_default();
    assert!(last.starts_with("Parking brake set. Air "), "{last}");

    for _ in 0..(60 * 15) {
        frame(&mut harness);
        if harness.read_drive(|d| d.truck().air_ready()) {
            break;
        }
    }

    assert!(harness.read_drive(|d| d.truck().air_ready()));
    assert!(
        event_calls(&harness).iter().any(|(t, _)| t == "Air ready."),
        "{:#?}",
        event_calls(&harness)
    );
    // The recording fixture reports the optional cab purge as available.
    assert!(
        log.borrow()
            .played
            .iter()
            .any(|(key, _, _)| key == "vehicle/air_dryer_purge_cab"),
        "{:#?}",
        log.borrow().played
    );

    press(&mut harness, Key::P);
    assert!(!harness.read_drive(|d| d.truck().parking_brake));
    assert!(
        log.borrow()
            .played
            .iter()
            .any(|(key, volume, _)| key == "vehicle/brake_release" && *volume == 0.65),
        "{:#?}",
        log.borrow().played
    );

    for _ in 0..(60 * 5) {
        frame(&mut harness);
        if harness.read_drive(|d| d.truck().speed_mph()) > 1.0 {
            break;
        }
    }
    assert!(harness.read_drive(|d| d.truck().speed_mph()) > 1.0);

    press(&mut harness, Key::P);
    assert!(harness.read_drive(|d| d.truck().parking_brake));
    assert!(
        log.borrow()
            .played
            .iter()
            .any(|(key, volume, _)| key == "vehicle/brake_set" && *volume == 0.65),
        "{:#?}",
        log.borrow().played
    );
}

#[test]
fn test_held_parking_brake_key_toggles_once_until_pressed_again() {
    let mut harness = a_drive("Parking brake key repeat");
    let log = harness.app.record_audio();
    harness.with_drive(|drive, _| {
        let truck = drive.truck_mut();
        truck.set_parking_brake();
        truck.set_air_pressure_psi(120.0);
        truck.velocity_mps = 0.0;
    });

    let key_down = |repeat| InputEvent::KeyDown {
        key: Key::P,
        mods: Mods::NONE,
        text: Some('p'),
        repeat,
    };
    let pressure = |h: &PlaytestHarness| h.read_drive(|drive| drive.truck().air_pressure_psi());
    let initially = pressure(&harness);

    harness.app.handle_event(&key_down(false));
    assert!(harness.app.ctx.input.physically_down(Key::P));
    assert!(!harness.read_drive(|drive| drive.truck().parking_brake));
    let released = pressure(&harness);
    assert!(released < initially, "the fresh press spent release air");

    for _ in 0..3 {
        harness.app.handle_event(&key_down(true));
        assert!(harness.app.ctx.input.physically_down(Key::P));
        assert!(!harness.read_drive(|drive| drive.truck().parking_brake));
        assert_eq!(pressure(&harness), released);
    }

    harness.app.handle_event(&InputEvent::KeyUp {
        key: Key::P,
        mods: Mods::NONE,
    });
    assert!(!harness.app.ctx.input.physically_down(Key::P));
    harness.app.handle_event(&key_down(false));
    assert!(harness.read_drive(|drive| drive.truck().parking_brake));
    assert_eq!(pressure(&harness), released);

    let logged = log.borrow();
    let brake_sounds: Vec<_> = logged
        .played
        .iter()
        .map(|(key, _, _)| key.as_str())
        .filter(|&key| matches!(key, "vehicle/brake_release" | "vehicle/brake_set"))
        .collect();
    assert_eq!(brake_sounds, ["vehicle/brake_release", "vehicle/brake_set"]);
}

#[test]
fn test_parking_secure_keeps_only_the_real_service_brake_release() {
    use std::cell::RefCell;
    use std::rc::Rc;

    const HISS: &str = "vehicle/brake_hiss_bed";
    const SET: &str = "vehicle/brake_set";

    for hold_pedal_while_setting in [false, true] {
        let mut harness = a_drive("Parking brake sound");
        let events = Rc::new(RefCell::new(Vec::new()));
        let observed = Rc::clone(&events);
        let mut rig = crate::audio_support::hearken_rig();
        rig.engine
            .set_asset_probe(Some(Box::new(|key| key == HISS)));
        // Observe the actual backend requests, including a hiss that starts
        // and starts fading on the same frame. No sound pack is needed.
        rig.hearken_mut().set_key_filter(Some(Box::new(move |key| {
            if matches!(key, HISS | SET) {
                observed.borrow_mut().push(key.to_owned());
            }
            false
        })));
        harness.app.ctx.audio = Box::new(rig.engine);
        harness.with_drive(|drive, _| {
            drive.trip.waiting = false;
            let truck = drive.truck_mut();
            truck.engine_on = true;
            truck.set_air_pressure_psi(120.0);
            assert!(truck.release_parking_brake());
            truck.velocity_mps = 4.0;
            truck.brake = 0.0;
        });

        harness.app.ctx.input.press(Key::Down, Mods::NONE);
        for _ in 0..180 {
            frame(&mut harness);
        }
        assert!(harness.read_drive(|drive| drive.truck().velocity_mps.abs() < 0.01));
        assert!(harness.read_drive(|drive| drive.brake_peak_application) >= 0.15);

        if !hold_pedal_while_setting {
            harness.app.ctx.input.release(Key::Down, Mods::NONE);
            for _ in 0..75 {
                frame(&mut harness);
            }
            assert_eq!(*events.borrow(), [HISS]);
        }

        press(&mut harness, Key::P);
        assert!(harness.read_drive(|drive| drive.truck().parking_brake));
        assert_eq!(harness.read_drive(|drive| drive.truck().brake), 1.0);
        if hold_pedal_while_setting {
            for _ in 0..10 {
                frame(&mut harness);
            }
            assert_eq!(*events.borrow(), [SET]);
            harness.app.ctx.input.release(Key::Down, Mods::NONE);
        }
        for _ in 0..75 {
            frame(&mut harness);
        }
        let expected = if hold_pedal_while_setting {
            [SET, HISS]
        } else {
            [HISS, SET]
        };
        assert_eq!(*events.borrow(), expected);
    }
}

// -- low air --------------------------------------------------------------------------

#[test]
fn test_low_air_warning_flushes_event_voice() {
    let mut harness = a_drive("Low Air");
    harness.with_drive(|drive, ctx| {
        let truck = drive.truck_mut();
        truck.set_cold_air_start();
        truck.engine_on = true;
        truck.set_air_pressure_psi(50.0);
        // A fresh episode: the cold-start narration latch is for the
        // start-of-drive announcement, and this case pins the flush of a NEW
        // warning.
        drive.low_air_said = false;
        drive.update_air_brake_announcements(ctx, true, false, false, false);
    });

    let last = event_calls(&harness)
        .last()
        .cloned()
        .expect("the low-air warning speaks");
    assert!(last.0.starts_with("Low air warning"), "{last:?}");
    assert!(last.1, "the low-air warning has to flush the event voice");
}

// -- lane departure -------------------------------------------------------------------

/// Put the truck genuinely off the right-hand edge at highway speed and run
/// frames until the lane model's own off-road grace period fires the warning.
fn drift_off_the_pavement(harness: &mut PlaytestHarness) {
    harness.app.ctx.settings.lane_keeping = "off".to_string();
    harness.with_drive(|drive, _| {
        drive.truck_mut().start_engine();
        drive.truck_mut().velocity_mps = 20.0;
        drive.lane.lane = 0; // the right-hand lane: past its edge is the shoulder
        drive.lane.offset = MAX_OFFSET;
    });
    for _ in 0..(60 * 4) {
        harness.advance_clock(DT);
        let fired = harness.with_drive(|drive, ctx| {
            drive.truck_mut().velocity_mps = 20.0;
            drive.lane.offset = MAX_OFFSET;
            drive.update_lane(ctx, DT);
            drive.off_pavement_said.is_some()
        });
        if fired {
            return;
        }
    }
    panic!("the truck never registered as off the pavement");
}

#[test]
fn test_terse_lane_departure_omits_recovery_instruction() {
    let mut harness = a_drive("Terse Lane");
    harness.app.ctx.settings.driving_speech = "quiet".to_string();
    harness.clear_speech();

    drift_off_the_pavement(&mut harness);

    let last = event_calls(&harness)
        .last()
        .cloned()
        .expect("going off the pavement speaks");
    assert_eq!(
        last,
        (
            "Off the road on the right! Damage 1 percent.".to_string(),
            true
        )
    );
}

#[test]
fn test_lane_departure_warning_flushes_event_voice() {
    let mut harness = a_drive("Lane Flush");
    harness.clear_speech();

    drift_off_the_pavement(&mut harness);

    let last = event_calls(&harness)
        .last()
        .cloned()
        .expect("going off the pavement speaks");
    assert_eq!(
        last,
        (
            "Off the road on the right! Damage 1 percent.".to_string(),
            true
        )
    );
}

// -- the pull-over --------------------------------------------------------------------

#[test]
fn test_a_pull_over_flushes_event_voice() {
    // Lights behind you interrupts whatever the event voice was saying. This
    // used to pin the silent "Speeding strike" line, which was the loudest
    // thing speeding could produce; that line is gone, so the interrupt
    // guarantee moved to the call that replaced it.
    let mut harness = a_drive("Pull Over");
    harness.with_drive(|drive, ctx| {
        drive.trip.position_mi = drive.trip.total_miles() / 2.0;
        drive.enforcement_prev_mi = drive.trip.position_mi;
        let at = drive.trip.position_mi + 0.2;
        drive.trip.posts = vec![EnforcementPost {
            method: method_by_kind(KIND_MEDIAN).to_string(),
            reach_mi: 1.0,
            facing: "both".to_string(),
            staffed: true,
            notice: 1.0,
            announced: true,
            ..EnforcementPost::new(at, KIND_MEDIAN)
        }];
        // Well over the real posted limit here rather than a faked 25: the
        // margin is what earns the stop, and the road's own number is fine
        // for that.
        let (limit, _) = drive.trip.speed_limit_at(drive.trip.position_mi);
        drive.truck_mut().start_engine();
        drive.truck_mut().velocity_mps = (limit + 30.0) / MPH_PER_MPS;
        drive.over_limit_mi = OBSERVE_HOLD_MI * 2.0;
        drive.update_enforcement_watch(ctx, 0.1);
    });

    let last = event_calls(&harness)
        .last()
        .cloned()
        .expect("the pull-over speaks");
    assert!(
        last.0.starts_with("Lights and siren behind you."),
        "{last:?}"
    );
    assert!(last.1, "the pull-over has to flush the event voice");
}

// -- the parking valve ----------------------------------------------------------------

#[test]
fn test_setting_the_parking_brake_at_speed_dynamites_the_brakes() {
    // Not impossible -- violent (owner design, 2026-07-24): the real valve is
    // the emergency backup, so at speed the set slams on, flat-spots the
    // tires by speed, warns out loud, and never arms the waiting
    // fast-forward while rolling. A stopped set stays calm and quiet.
    let mut harness = a_drive("Dynamite");
    harness.with_drive(|drive, _| {
        drive.truck_mut().set_air_ready(false);
        drive.truck_mut().velocity_mps = 55.0 / MPH_PER_MPS;
    });
    let wear_before = harness.read_drive(|d| d.truck().tire_wear_pct);
    harness.clear_speech();

    harness.with_drive(|drive, ctx| drive.toggle_parking_brake(ctx));

    assert!(harness.read_drive(|d| d.truck().parking_brake));
    assert!(harness.read_drive(|d| d.truck().tire_wear_pct) > wear_before + 1.0);
    assert!(!harness.read_drive(|d| d.trip.waiting));
    let last = main_lines(&harness).last().cloned().unwrap_or_default();
    assert!(last.contains("pulled the parking brake"), "{last}");

    // Release, stop, set again: the calm path, no extra tread cost.
    harness.with_drive(|drive, _| {
        drive.truck_mut().release_parking_brake();
        drive.truck_mut().velocity_mps = 0.0;
    });
    let wear_stopped = harness.read_drive(|d| d.truck().tire_wear_pct);
    harness.with_drive(|drive, ctx| drive.toggle_parking_brake(ctx));

    assert!(harness.read_drive(|d| d.truck().parking_brake));
    assert_eq!(
        harness.read_drive(|d| d.truck().tire_wear_pct),
        wear_stopped
    );
    assert!(harness.read_drive(|d| d.trip.waiting));
    let last = main_lines(&harness).last().cloned().unwrap_or_default();
    assert!(last.starts_with("Parking brake set."), "{last}");
}

// -- the assists spend air like a driver would ---------------------------------------

#[test]
fn test_cruise_easing_for_an_exit_keeps_the_air_up() {
    // Agent drive D, 2026-09-24: I-20 into Birmingham on the realistic
    // preset, cruise set at 70, and air ready went false at 62 mph on the
    // mainline. Cruise was gliding its target down for the exit; the service
    // trim switched on at 2 over at a fifteenth of the pedal, so the truck
    // rode that edge and cruise pumped the brake about fifteen times a
    // second. Air is charged per application, and the tanks lost to the
    // compressor. Pinned on the pedal's total rise as well as on the gauge,
    // so the mechanism fails the test and not only its worst case.
    let mut harness = PlaytestHarness::new();
    assert!(harness
        .app
        .ctx
        .settings
        .apply_driving_assistance_preset("realistic"));
    harness.start_route(
        "Tuscaloosa",
        "Birmingham",
        freight_fate::playtest::harness::RouteSetup::seeded(7).named("Air Glide"),
    );
    harness.with_drive(|d, ctx| {
        if let Some(profile) = ctx.profile.as_mut() {
            profile.tutorial_done = true;
        }
        d.tutorial = None;
        d.departure_checked = true;
        d.weather_mut().current = WeatherKind::Clear;
        d.trip.position_mi = 19.9;
        d.truck_mut().start_engine();
        d.truck_mut().set_air_ready(false);
        d.truck_mut().transmission.automatic = true;
        d.truck_mut().transmission.gear = 10;
        d.truck_mut().rpm = 1500.0;
        d.truck_mut().velocity_mps = 62.0 / MPH_PER_MPS;
    });
    press(&mut harness, Key::K);
    harness.with_drive(|d, _| d.cruise_mph = Some(70.0));

    let mut min_psi = f64::MAX;
    let mut rises = 0.0;
    let mut last_brake = 0.0;
    let mut eased_for_the_exit = false;
    for _ in 0..(60 * 60 * 8) {
        frame(&mut harness);
        harness.finish_timed_state();
        if !harness.has_drive() {
            break;
        }
        let (psi, brake, cruising, exit) = harness.read_drive(|d| {
            (
                d.truck().air_pressure_psi(),
                d.truck().brake,
                d.cruise_mph.is_some(),
                d.cruise_held_reason == "for the exit",
            )
        });
        if !cruising {
            break; // off the mainline: the exit's own assists own the pedals
        }
        eased_for_the_exit |= exit;
        rises += (brake - last_brake).max(0.0);
        last_brake = brake;
        min_psi = min_psi.min(psi);
    }
    assert!(eased_for_the_exit, "the drive never reached its exit glide");
    assert!(rises < 2.0, "the pedal rose {rises:.2} full applications");
    assert!(min_psi > 110.0, "the tanks fell to {min_psi:.1} psi");
}

#[test]
fn test_exit_speed_assist_does_not_pump_on_a_downgrade() {
    // The same class, in the exit speed assist with nobody else on the
    // pedals: it pressed a full 0.35 the moment the truck crossed what the
    // gore accepts, so down a grade gravity put the truck straight back over
    // after every application and the pedal pumped.
    use crate::transcript_cruise_support::bench_road;
    use ff_core::sim::trip_models::RoadStop;

    let mut harness = a_drive("Exit Edge");
    harness.app.ctx.settings.exit_speed_assist = true;
    harness.with_drive(|d, _| {
        bench_road(d, 60.0, -4.0, 1.0);
        d.trip.position_mi = 200.0;
        d.truck_mut().start_engine();
        d.truck_mut().set_air_ready(false);
        d.truck_mut().transmission.automatic = true;
        d.truck_mut().transmission.gear = 10;
        let stop = RoadStop::new("Downgrade Travel Plaza", 201.5, "truck_stop");
        let gate = d.gore_acceptance_mph(Some(&stop));
        d.exit_stop = Some(stop);
        d.exit_signal_on = true;
        d.truck_mut().velocity_mps = (gate - 0.5) / MPH_PER_MPS;
    });
    let mut rises = 0.0;
    let mut last_brake = 0.0;
    for _ in 0..(60 * 20) {
        frame(&mut harness);
        let brake = harness.read_drive(|d| d.truck().brake);
        rises += (brake - last_brake).max(0.0);
        last_brake = brake;
    }
    let (ahead, braked) = harness.read_drive(|d| (201.5 - d.trip.position_mi, d.truck().brake));
    assert!(ahead > 0.0, "the bench ran past its exit");
    assert!(braked > 0.0, "the assist never held the grade");
    assert!(rises < 2.0, "the pedal rose {rises:.2} full applications");
}

/// The speed keeper in a 30 mph zone with `car_mph` traffic half a mile up
/// the truck's lane, two minutes on the All assists preset. Returns the
/// pedal's total rise in full applications, the lowest gauge reading, and
/// the speed at the end.
fn keeper_behind_a_slower_car(name: &str, car_mph: f64) -> (f64, f64, f64) {
    use crate::transcript_cruise_support::{bench_road_segments, BENCH_MILES, START_MI};
    use ff_core::sim::traffic_manager::TrafficVehicle;
    use ff_core::sim::trip_models::Zone;

    let mut harness = a_drive(name);
    assert!(harness
        .app
        .ctx
        .settings
        .apply_driving_assistance_preset("all"));
    harness.app.ctx.settings.speed_keeper = true;
    harness.with_drive(move |d, _| {
        bench_road_segments(d, &[(0.0, 70.0)], &[(0.0, BENCH_MILES, 0.0)], 4.0);
        d.trip.zones = vec![Zone::new(
            START_MI - 0.5,
            START_MI + 20.0,
            30.0,
            "facility access road",
        )];
        d.trip.position_mi = START_MI;
        d.truck_mut().transmission.automatic = true;
        d.truck_mut().cargo_kg = 12_700.0;
        d.truck_mut().start_engine();
        d.truck_mut().set_air_ready(false);
        d.truck_mut().velocity_mps = 30.0 / MPH_PER_MPS;
        d.truck_mut().transmission.gear = 6;
        let mut car = TrafficVehicle::new(
            "slow-car",
            START_MI + 0.5,
            car_mph,
            car_mph,
            0,
            "cruising",
            "car",
        );
        car.lane = d.lane.lane;
        d.trip.traffic_manager.vehicles.push(car);
    });
    harness
        .with_drive(|d, ctx| d.engage_keeper(ctx, 30.0, "facility access road", Some(30.0), false));
    let (mut rises, mut last_brake, mut min_psi) = (0.0, 0.0, f64::MAX);
    for _ in 0..(60 * 120) {
        frame(&mut harness);
        let (psi, brake, keeper) = harness.read_drive(|d| {
            (
                d.truck().air_pressure_psi(),
                d.truck().brake,
                d.keeper_mph.is_some(),
            )
        });
        assert!(keeper, "the keeper let go of the zone");
        rises += (brake - last_brake).max(0.0);
        last_brake = brake;
        min_psi = min_psi.min(psi);
    }
    let speed = harness.read_drive(|d| d.truck().speed_mph());
    (rises, min_psi, speed)
}

#[test]
fn test_the_speed_keeper_follows_a_slower_car_on_one_application() {
    // Issue 520, a 1.9.5 log at Waco: the keeper held 30 through a work zone
    // behind a car doing 21, and the spring brakes came on from low air twice
    // in two minutes. The keeper matched the car only while the gap was
    // inside a window priced from the truck's speed now, so its own brake
    // shrank the window back past the car: let go, throttle up, brake again,
    // 34 applications and 125 psi to 40 in fifteen seconds on this bench.
    // Highway work zones are cruise's now, but the keeper still runs
    // streets, approaches and merges, where a slow car is just as common.
    let (rises, min_psi, speed) = keeper_behind_a_slower_car("Keeper Follow", 21.0);
    assert!(rises < 1.0, "the pedal rose {rises:.2} full applications");
    assert!(min_psi > 115.0, "the tanks fell to {min_psi:.1} psi");
    assert!(
        (speed - 21.0).abs() < 1.5,
        "the truck ended at {speed:.1} mph"
    );
}

#[test]
fn test_the_speed_keeper_stops_for_a_stopped_car_without_draining_the_air() {
    // The same cycle braking for a stopped car: every release and re-press on
    // the way down was charged, and the bench reached 41 psi before the stop.
    let (rises, min_psi, speed) = keeper_behind_a_slower_car("Keeper Queue", 0.0);
    assert!(rises < 1.0, "the pedal rose {rises:.2} full applications");
    assert!(min_psi > 110.0, "the tanks fell to {min_psi:.1} psi");
    assert!(speed < 0.5, "the truck ended at {speed:.1} mph");
}

/// A button name that opens a sentence opens it with a capital, as a key
/// name already does: "Air ready. Right bumper plus Y releases the parking
/// brake.", not "Air ready. right bumper plus Y ...".
#[test]
fn on_a_controller_a_button_name_opening_a_sentence_takes_a_capital() {
    use freight_fate::controller::fakes::FakePad;
    let mut harness = a_drive("Air Pad Capitals");
    harness.app.ctx.settings.driving_hints = true;
    let c = &mut harness.app.ctx.controller;
    c.set_enabled(true);
    c.bind_device(Box::new(FakePad::new(0)), "test pad");
    c.set_id_pending(false);
    c.note_controller();
    let (air, cruise) = harness.with_drive(|drive, ctx| {
        drive.trip.truck.parking_brake = true;
        drive.trip.truck.set_air_pressure_psi(120.0);
        drive.speed_control_armed = true;
        (
            drive.air_start_instruction(ctx),
            drive.resumed_speed_control_status(ctx),
        )
    });
    assert_eq!(
        air,
        "Air ready. Right bumper plus Y releases the parking brake."
    );
    assert_eq!(cruise, "Cruise paused. The Y button cancels it. ");
}
