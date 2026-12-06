//! Arriving: the gate that will not open until the truck stops, the reminder
//! that keeps talking after an overshoot, the stopped truck that has not set
//! its parking brake, what the trailer weighs on each leg of a run, and the
//! settlement a tolled route records.
//!
//! Ported from `tests/test_driving_features.py`:
//! `test_delivery_requires_parking_at_destination`,
//! `test_arrival_gate_repeats_after_overshoot`,
//! `test_cargo_mass_is_loaded_on_delivery_and_empty_on_pickup` and
//! `test_toll_route_delivery_settlement_records_expense`.

use ff_core::data::world::get_world;
use ff_core::models::business::{build_business_settlement, SettlementTerms};
use ff_core::models::jobs::{Job, CARGO_CATALOG};
use ff_core::models::profile::Profile;
use ff_core::sim::vehicle::KG_PER_TON;
use ff_core::sim::weather::WeatherKind;

use freight_fate::app::testing::TestApp;
use freight_fate::controller::ControllerButton;
use freight_fate::playtest::harness::{key_event, PlaytestHarness, RouteSetup, StartDelivery};
use freight_fate::states::base::{InputEvent, Key, Menu, State};
use freight_fate::states::driving::DrivingState;
use freight_fate::states::driving_core::{
    DRIVE_PHASE_DELIVERY, DRIVE_PHASE_PICKUP, GATE_BRAKE_PROMPT_S, GATE_REMINDER_INTERVAL_S,
};
use freight_fate::states::driving_menu_states::{
    settlement_hours, ArrivalState, FacilityArrivalState,
};

const DT: f64 = 1.0 / 60.0;
const DELIVERY_ACTIONS: [&str; 2] = [
    "Dock and deliver",
    "Drop the loaded trailer and hook an empty",
];

// -- rigging -------------------------------------------------------------------------

fn a_drive(name: &str) -> PlaytestHarness {
    let mut harness = PlaytestHarness::new();
    harness.start_delivery(StartDelivery::named(name));
    harness.with_drive(|drive, _| {
        drive.tutorial = None;
        drive.departure_checked = true;
        drive.trip.hazard_check_mi = 1e9;
        drive.trip.inspection_check_mi = 1e9;
        drive.trip.traffic_manager.rolling_bubble = false;
        drive.trip.set_npc_vehicles(Vec::new());
        drive.trip.traffic_pressures.clear();
        drive.trip.zones.retain(|z| z.aadt.is_none());
        drive.trip.weather.current = WeatherKind::Clear;
        // Somebody else's roadside log check is ambient colour landing
        // between the gate lines these cases read.
        drive.trip.set_patrols(Vec::new());
        drive.trip.posts.clear();
    });
    harness.clear_speech();
    harness
}

/// `driving_feature_helpers.mark_destination_exit_taken`.
fn mark_destination_exit_taken(drive: &mut DrivingState) {
    drive.destination_exit_taken = true;
    drive.trip.finished = true;
    drive.trip.position_mi = drive.trip.total_miles();
}

fn frame(harness: &mut PlaytestHarness) {
    harness.advance_clock(DT);
    harness.with_drive(|drive, ctx| drive.update_frame(ctx, DT));
}

/// The one event line containing `needle`, or a failure naming everything
/// that was said instead.
fn an_event_containing(harness: &PlaytestHarness, needle: &str) -> String {
    harness
        .app
        .event_lines()
        .into_iter()
        .find(|line| line.contains(needle))
        .unwrap_or_else(|| panic!("nothing said {needle:?}: {:#?}", harness.app.event_lines()))
}

fn last_main(harness: &PlaytestHarness) -> String {
    harness.app.main_lines().last().cloned().unwrap_or_default()
}

// -- the gate ---------------------------------------------------------------------------

#[test]
fn test_delivery_requires_parking_at_destination() {
    let mut harness = a_drive("Park To Deliver");
    harness.with_drive(|drive, _| {
        // Pinned to a receiver that unloads live: this case is about having
        // to stop before the dock will take you, and it reads the unload back.
        drive.job.destination_type = "mine_quarry".to_string();
        mark_destination_exit_taken(drive);
        drive.truck_mut().velocity_mps = 26.8;
    });
    harness.clear_speech();

    frame(&mut harness);

    assert!(harness.state_is::<DrivingState>());
    // Looked up rather than assumed last: whatever the posted limit is on the
    // route dispatch drew, sixty may be over it, and the speeding warning
    // that earns lands in the same frame.
    let said = an_event_containing(&harness, "Destination");
    assert!(said.to_lowercase().contains("stop at the gate"), "{said}");
    let hud = harness.with_drive(|d, ctx| d.lines(ctx));
    assert!(
        hud.last()
            .is_some_and(|line| line.to_lowercase().contains("stop at the gate")),
        "{hud:#?}"
    );

    harness.with_drive(|drive, _| drive.truck_mut().velocity_mps = 0.0);
    frame(&mut harness);
    harness.finish_timed_state();

    assert!(harness.state_is::<FacilityArrivalState>());
    // Either delivery is a valid arrival: a dock if this receiver unloads
    // live, dropping the loaded box if they have a yard for it.
    let focused = harness.focused_label().expect("a focused row");
    assert!(DELIVERY_ACTIONS.contains(&focused.as_str()), "{focused}");
    let lines = harness
        .app
        .ctx
        .state()
        .expect("a state")
        .borrow()
        .lines(&harness.app.ctx);
    assert!(
        lines
            .iter()
            .any(|l| l == "Stopping required before delivery settlement."),
        "{lines:#?}"
    );
    assert_eq!(
        harness
            .app
            .ctx
            .profile
            .as_ref()
            .expect("a career")
            .career
            .deliveries,
        0
    );

    harness.clear_speech();
    harness.key(key_event(Key::Return, None));
    harness.finish_timed_state();

    assert!(harness.state_is::<ArrivalState>());
    assert!(
        harness
            .app
            .main_lines()
            .iter()
            .any(|line| line.contains("Unloading")),
        "{:#?}",
        harness.app.main_lines()
    );
}

#[test]
fn test_arrival_gate_repeats_after_overshoot() {
    // Rolling past the destination gate keeps the stop instruction alive.
    //
    // Regression for the 2026-07-22 playtest: the gate warnings latched after
    // one announcement, so a driver who overshot the entrance at speed -- with
    // cruise re-armed -- heard silence for six minutes and lost the on-time
    // bonus, with S still answering speed limits for a route that had already
    // ended.
    let mut harness = a_drive("Gate Overshoot");
    harness.with_drive(|drive, _| {
        mark_destination_exit_taken(drive);
        drive.truck_mut().velocity_mps = 26.8; // ~60 mph, blowing past the gate
    });
    harness.clear_speech();

    frame(&mut harness);
    assert!(harness.state_is::<DrivingState>());
    an_event_containing(&harness, "Destination");
    let announced = harness.app.event_lines().len();

    // Inside the reminder interval the gate stays quiet.
    for _ in 0..30 {
        frame(&mut harness);
    }
    assert_eq!(harness.app.event_lines().len(), announced);

    // Interval elapsed and cruise re-armed: the reminder re-speaks the
    // instruction and drops the cruise again.
    harness.with_drive(|drive, _| {
        drive.cruise_mph = Some(41.0);
        drive.gate_reminder_s = 0.0;
    });
    frame(&mut harness);
    let said = an_event_containing(&harness, "Still at");
    assert!(said.to_lowercase().contains("stop to dock"), "{said}");
    assert!(harness.read_drive(|d| d.cruise_mph).is_none());

    // S answers with the gate, not the posted limit of the ended route.
    harness.clear_speech();
    harness.with_drive(|drive, ctx| drive.speak_speed_limit(ctx));
    let said = last_main(&harness);
    assert!(said.contains("Stop to dock"), "{said}");
    assert!(!said.contains("miles per hour"), "{said}");

    // R answers with the arrival too, not the abandoned highway route with
    // its frozen "3 miles remaining".
    harness.clear_speech();
    harness.with_drive(|drive, ctx| drive.speak_route_status(ctx));
    let said = last_main(&harness);
    assert!(said.to_lowercase().contains("you have arrived"), "{said}");
    assert!(said.contains("Stop to dock"), "{said}");
    assert!(!said.contains("remaining"), "{said}");
}

// -- stopped at the gate with the parking brake off (first player report, 1.9.6) -----------

/// At the gate, at rest, brake released with the tanks charged, assist off.
fn stopped_at_gate(name: &str, pickup: bool) -> PlaytestHarness {
    let mut harness = a_drive(name);
    harness.app.ctx.settings.destination_approach_assist = false;
    harness.with_drive(|drive, ctx| {
        if pickup {
            drive.phase = DRIVE_PHASE_PICKUP;
        }
        mark_destination_exit_taken(drive);
        drive.truck_mut().engine_on = true;
        drive.truck_mut().set_air_ready(false);
        drive.truck_mut().velocity_mps = 0.0;
        // A truck that drove here idled the whole way: its glass is clear.
        // Without this the parked cold start's frost clears at the gate and
        // its "Windshield clear." restarts the quiet the brake line waits on.
        drive.reset_cab_for_outside(ctx);
    });
    harness.clear_speech();
    harness
}

/// `seconds` of frames with the truck held at `mph`.
fn hold_at(harness: &mut PlaytestHarness, mph: f64, seconds: f64) {
    for _ in 0..(seconds / DT).round() as usize {
        if !harness.has_drive() || harness.read_drive(|d| d.arrival_menu_open) {
            return;
        }
        harness.with_drive(|drive, _| drive.truck_mut().velocity_mps = mph / 2.23694);
        frame(harness);
    }
}

/// Frames at rest until the driving voice has finished what it was saying;
/// the seconds that took.
fn hold_until_quiet(harness: &mut PlaytestHarness) -> f64 {
    let mut seconds = 0.0;
    while harness.app.ctx.event_voice_busy() {
        hold_at(harness, 0.0, DT);
        seconds += DT;
        assert!(seconds < 60.0, "the driving voice never went quiet");
    }
    seconds
}

fn said_count(harness: &PlaytestHarness, needle: &str) -> usize {
    harness
        .app
        .event_lines()
        .iter()
        .filter(|line| line.contains(needle))
        .count()
}

#[test]
fn test_enter_or_a_at_rest_opens_the_gate_without_the_parking_brake() {
    // "I arrived at my destination, pressed enter but could not dock."
    // Stopped, brake off, assist off: Enter did nothing and said nothing.
    for pickup in [false, true] {
        for controller in [false, true] {
            let mut harness = stopped_at_gate("Enter Opens The Gate", pickup);
            frame(&mut harness);
            assert!(!harness.read_drive(|d| d.arrival_menu_open));
            harness.with_drive(|drive, ctx| {
                if controller {
                    drive.handle_controller_event(ctx, &InputEvent::button(ControllerButton::A));
                } else {
                    drive.handle_key_event(ctx, &key_event(Key::Return, None));
                }
            });
            assert!(
                harness.read_drive(|d| d.arrival_menu_open),
                "pickup {pickup}, controller {controller}"
            );
            assert!(harness.read_drive(|d| d.truck().parking_brake));
            if !pickup {
                harness.finish_timed_state();
                assert!(harness.state_is::<FacilityArrivalState>());
            }
        }
    }
}

#[test]
fn test_stopped_without_the_brake_hears_what_is_missing_once() {
    for pickup in [false, true] {
        let mut harness = stopped_at_gate("Brake Line Once", pickup);
        let key = harness.app.ctx.control_hint("parking_brake");
        let action = if pickup { "check in" } else { "dock" };
        let expected = format!("Set the parking brake to {action}. Press {key}.");

        // The truck is at rest under the stop line, which outlasts the
        // delay. The delay is quiet seconds, so it has not started: counted
        // under the line, the brake was named twice back to back (recorded
        // drive, 2026-11-14).
        frame(&mut harness);
        let stop_line_s = hold_until_quiet(&mut harness);
        assert!(stop_line_s > GATE_BRAKE_PROMPT_S, "{stop_line_s}");
        assert_eq!(said_count(&harness, "Set the parking brake"), 0);
        // Inside the delay: nothing about the brake yet.
        hold_at(&mut harness, 0.0, GATE_BRAKE_PROMPT_S - 0.5);
        assert_eq!(said_count(&harness, "Set the parking brake"), 0);
        hold_at(&mut harness, 0.0, 1.0);
        assert_eq!(
            harness
                .app
                .event_lines()
                .iter()
                .filter(|line| **line == expected)
                .count(),
            1,
            "{:#?}",
            harness.app.event_lines()
        );
        // Ten more seconds at rest: still once.
        hold_at(&mut harness, 0.0, 10.0);
        assert_eq!(said_count(&harness, "Set the parking brake"), 1);
        assert!(!harness.read_drive(|d| d.arrival_menu_open));

        // Rolled off above the park speed and stopped again: once more.
        hold_at(&mut harness, 8.0, 0.5);
        hold_until_quiet(&mut harness);
        hold_at(&mut harness, 0.0, GATE_BRAKE_PROMPT_S + 0.5);
        assert_eq!(said_count(&harness, "Set the parking brake"), 2);
    }
}

#[test]
fn test_the_brake_line_drops_the_key_with_driving_hints_off() {
    let mut harness = stopped_at_gate("Brake Line No Hints", false);
    harness.app.ctx.settings.driving_hints = false;
    frame(&mut harness);
    hold_until_quiet(&mut harness);
    hold_at(&mut harness, 0.0, GATE_BRAKE_PROMPT_S + 0.5);
    let lines: Vec<String> = harness
        .app
        .event_lines()
        .into_iter()
        .filter(|line| line.contains("Set the parking brake"))
        .collect();
    assert_eq!(lines, vec!["Set the parking brake to dock.".to_string()]);
}

#[test]
fn test_brake_or_enter_inside_the_delay_never_hears_the_brake_line() {
    for enter in [false, true] {
        let mut harness = stopped_at_gate("Quick Hands", false);
        hold_at(&mut harness, 0.0, 1.0);
        harness.with_drive(|drive, ctx| {
            if enter {
                drive.handle_key_event(ctx, &key_event(Key::Return, None));
            } else {
                drive.truck_mut().set_parking_brake();
            }
        });
        frame(&mut harness);
        harness.finish_timed_state();
        assert!(harness.state_is::<FacilityArrivalState>(), "enter {enter}");
        assert_eq!(said_count(&harness, "Set the parking brake to"), 0);
    }
}

#[test]
fn test_setting_the_brake_after_the_brake_line_does_not_hear_it_again() {
    // 2.0 sync drive, 2026-11-21: "Set the parking brake to check in. Press
    // P." was cut by the driver's own P press and handed back right after
    // "Parking brake set."
    for pickup in [false, true] {
        let mut harness = stopped_at_gate("Brake After The Line", pickup);
        frame(&mut harness);
        hold_until_quiet(&mut harness);
        while said_count(&harness, "Set the parking brake to") == 0 {
            hold_at(&mut harness, 0.0, DT);
        }
        // The line has just started; the driver presses P under it.
        harness.with_drive(|drive, ctx| drive.toggle_parking_brake(ctx));
        assert!(harness.read_drive(|d| d.truck().parking_brake));
        for _ in 0..(10.0 / DT) as usize {
            if !harness.has_drive() {
                break;
            }
            frame(&mut harness);
        }
        assert_eq!(
            said_count(&harness, "Set the parking brake to"),
            1,
            "pickup {pickup}: {:#?}",
            harness.app.event_lines()
        );
    }
}

#[test]
fn test_the_creep_line_restarts_the_reminder() {
    // The reminder landed 4.5 seconds after the creep line and cut the only
    // line that names the parking brake.
    let mut harness = stopped_at_gate("Creep Then Roll", false);
    hold_at(&mut harness, 20.0, 4.5);
    an_event_containing(&harness, "Destination");
    hold_at(&mut harness, 2.0, 0.1);
    an_event_containing(&harness, "Stop and set the parking brake.");
    // Back above the park speed: quiet until the interval has run from the
    // creep line, not from the first line.
    hold_at(&mut harness, 8.0, GATE_REMINDER_INTERVAL_S - 1.0);
    assert_eq!(said_count(&harness, "Still at"), 0);
    hold_at(&mut harness, 8.0, 1.5);
    assert_eq!(said_count(&harness, "Still at"), 1);
}

#[test]
fn test_the_readouts_at_rest_name_the_parking_brake() {
    let mut harness = stopped_at_gate("Readouts At Rest", false);
    frame(&mut harness);
    harness.with_drive(|drive, ctx| drive.speak_speed_limit(ctx));
    let said = last_main(&harness);
    assert!(said.ends_with(". Set the parking brake to dock."), "{said}");
    harness.with_drive(|drive, ctx| drive.speak_route_status(ctx));
    let said = last_main(&harness);
    assert!(said.starts_with("You have arrived. At "), "{said}");
    assert!(said.ends_with("Set the parking brake to dock."), "{said}");
    // The Tab status screen says the same, not "0 miles remaining".
    let lines = harness.with_drive(|drive, ctx| drive.status_lines(ctx));
    let route = lines
        .iter()
        .find(|line| line.starts_with("Route: "))
        .expect("a route row");
    assert!(route.starts_with("Route: You have arrived. At "), "{route}");
    assert!(!route.contains("remaining"), "{route}");
    // And the pause menu's Trip status, where the reporter went looking.
    let trip = harness.with_drive(|drive, ctx| {
        freight_fate::states::driving_pause_states::trip_status_lines(drive, ctx)
    });
    assert!(
        trip.iter()
            .any(|line| line.ends_with("Set the parking brake to dock.")),
        "{trip:#?}"
    );
    assert!(
        !trip.iter().any(|line| line.contains("remaining")),
        "{trip:#?}"
    );
    // Brake set (still on the gate frame's way to the dock): the old text.
    harness.with_drive(|drive, ctx| {
        drive.truck_mut().set_parking_brake();
        drive.speak_speed_limit(ctx);
    });
    assert!(last_main(&harness).ends_with(". Stop to dock."));
}

#[test]
fn test_with_the_assist_enter_waits_for_the_hold() {
    let mut harness = stopped_at_gate("Assist Enter", false);
    harness.app.ctx.settings.destination_approach_assist = true;
    // At rest before the assist's frame has held the truck.
    harness.with_drive(|drive, ctx| drive.handle_key_event(ctx, &key_event(Key::Return, None)));
    assert!(!harness.read_drive(|d| d.arrival_menu_open));
    assert!(harness.app.event_lines().is_empty());
    frame(&mut harness);
    assert!(harness.read_drive(|d| d.gate.is_holding()));
    harness.with_drive(|drive, ctx| drive.handle_key_event(ctx, &key_event(Key::Return, None)));
    assert!(harness.read_drive(|d| d.arrival_menu_open));
}

#[test]
fn test_waiting_at_the_assisted_gate_counts_toward_hours_and_fatigue() {
    let mut harness = stopped_at_gate("Gate Duty", false);
    harness.app.ctx.settings.destination_approach_assist = true;
    frame(&mut harness);
    assert!(harness.read_drive(|d| d.trip.finished && d.gate.is_holding()));
    let (clock, duty, driving, fatigue) = harness.with_drive(|drive, ctx| {
        let p = ctx.profile.as_ref().unwrap();
        (
            drive.trip.game_minutes,
            p.hos.duty_min,
            p.hos.driving_min,
            p.fatigue,
        )
    });

    frame(&mut harness);

    harness.with_drive(|drive, ctx| {
        let p = ctx.profile.as_ref().unwrap();
        assert!(drive.gate.is_holding() && !drive.arrival_menu_open);
        assert_eq!(drive.trip.game_minutes, clock);
        assert_eq!(p.hos.driving_min, driving);
        let expected = DT * drive.trip.effective_time_scale() / 60.0;
        assert!((p.hos.duty_min - duty - expected).abs() < 1e-9);
        assert!(p.fatigue > fatigue);
    });
}

// -- what the trailer weighs ---------------------------------------------------------------

#[test]
fn test_cargo_mass_is_loaded_on_delivery_and_empty_on_pickup() {
    let mut app = TestApp::new();
    app.ctx.profile = Some(Profile::named_in("Load Mass", "Buffalo"));
    let world = get_world();
    let route = world
        .supported_route("Buffalo", "Rochester", None)
        .expect("the world routes")
        .expect("Buffalo to Rochester has a route");
    let mut job = Job::new(
        &CARGO_CATALOG["general"],
        18.0,
        "Buffalo",
        "company yard",
        "Rochester",
        route.miles(),
        1000.0,
        12.0,
    );
    job.destination_location = "Rochester freight market".to_string();

    let loaded = DrivingState::new(
        &mut app.ctx,
        job.clone(),
        route.clone(),
        Some(7),
        DRIVE_PHASE_DELIVERY,
        None,
    );
    assert!((loaded.truck().cargo_kg - 18.0 * KG_PER_TON).abs() < 1e-6);
    assert!(loaded.truck().gross_mass_kg() > loaded.truck().tare_kg());

    // The pickup deadhead runs empty: no payload aboard yet.
    let empty = DrivingState::new(&mut app.ctx, job, route, Some(7), DRIVE_PHASE_PICKUP, None);
    assert_eq!(empty.truck().cargo_kg, 0.0);
    assert!((empty.truck().gross_mass_kg() - empty.truck().tare_kg()).abs() < 1e-6);
}

// -- the settlement -------------------------------------------------------------------------

#[test]
fn test_toll_route_delivery_settlement_records_expense() {
    let mut app = TestApp::new();
    app.ctx.profile = Some(Profile::named_in("Toll Test", "New York"));
    let world = get_world();
    let mut job = Job::new(
        &CARGO_CATALOG["electronics"],
        18.0,
        "New York",
        "JFK Air Cargo",
        "Philadelphia",
        78.0,
        2500.0,
        12.0,
    );
    job.origin_type = "air_cargo".to_string();
    job.destination_location = "Philadelphia Distribution Center".to_string();
    job.destination_type = "retail_distribution".to_string();
    let route = world
        .route_from_cities(&["New York", "Philadelphia"])
        .expect("New York to Philadelphia is a route");
    let mut driving = DrivingState::new(
        &mut app.ctx,
        job.clone(),
        route,
        Some(5),
        DRIVE_PHASE_DELIVERY,
        None,
    );
    // Southbound the truck pays the NJ Turnpike where it leaves it (mi 76.4)
    // and the Delaware River bridge (mi 86.1); drive past both.
    driving.trip.position_mi = 90.0;
    driving.trip.update(0.0);
    assert!((driving.trip.toll_expense() - 74.51).abs() < 1e-9);

    app.ctx
        .profile
        .as_mut()
        .expect("a career")
        .set_money(1000.0);
    let hours = settlement_hours(&driving);
    let gross = job.payout_default(hours, 0.0);
    let status = app
        .ctx
        .profile
        .as_ref()
        .expect("a career")
        .business_status
        .clone();
    let carrier_key = app
        .ctx
        .profile
        .as_ref()
        .expect("a career")
        .carrier_key
        .clone();
    let owned: Vec<&str> = Vec::new();
    let expected = build_business_settlement(
        &status,
        &job,
        gross,
        true,
        0.0,
        &SettlementTerms {
            carrier_key: if carrier_key.is_empty() {
                None
            } else {
                Some(carrier_key.as_str())
            },
            owned_trailers: &owned,
            reputation: None,
            transponder: false,
            record_surcharge: 1.0,
            level: None,
        },
    );

    let arrival = ArrivalState::new(&mut app.ctx, &mut driving);
    let money = app.ctx.profile.as_ref().expect("a career").money();
    assert!(
        (money - (1000.0 + expected.net_before_advance)).abs() < 0.5,
        "{money}"
    );
    assert!(
        (app.ctx
            .profile
            .as_ref()
            .expect("a career")
            .career
            .total_earnings
            - expected.net_before_advance)
            .abs()
            < 0.5
    );
    let text = arrival.summary_parts.join(" ");
    for phrase in [
        "Charges 260: ",
        "tolls 75",
        "extra charges carrier-authorized unloading service 185 dollars",
        "not deducted from driver pay",
        "Fines 0.",
    ] {
        assert!(text.contains(phrase), "{text}");
    }
    assert!(text.contains("Pay for the load"), "{text}");
    assert!(text.contains("Net "), "{text}");

    assert_eq!(arrival.title(), "Delivery complete");
    let mut arrival = arrival;
    let summary_lines: Vec<String> = arrival
        .build_items(&mut app.ctx)
        .iter()
        .map(|item| item.text(&arrival, &app.ctx))
        .collect();
    assert!(
        summary_lines
            .iter()
            .any(|line| line.starts_with("On time in Philadelphia. Net ")),
        "{summary_lines:#?}"
    );
    assert!(
        summary_lines
            .iter()
            .any(|line| line.starts_with("Pay for the load:")),
        "{summary_lines:#?}"
    );
    assert!(
        summary_lines
            .iter()
            .any(|line| line.starts_with("Business status:")),
        "{summary_lines:#?}"
    );
    assert!(
        summary_lines
            .iter()
            .any(|line| line.starts_with("Route: New York to Philadelphia")),
        "{summary_lines:#?}"
    );

    // Right does nothing here: the arrival summary has no screen carousel.
    let old_index = arrival.menu().index;
    State::handle_event(&mut arrival, &mut app.ctx, &key_event(Key::Right, None));
    assert_eq!(arrival.menu().index, old_index);
    let rebuilt: Vec<String> = arrival
        .build_items(&mut app.ctx)
        .iter()
        .map(|item| item.text(&arrival, &app.ctx))
        .collect();
    assert_eq!(rebuilt, summary_lines);
}

// -- the manual-spec differential ---------------------------------------------------------

/// A New York to Philadelphia delivery held by a manual-trained driver,
/// parked at the receiver in manual.
fn manual_run(drove_automatic: bool) -> String {
    let mut app = TestApp::new();
    let mut profile = Profile::named_in("Manual Test", "New York");
    profile
        .career
        .purchased_endorsements
        .push("manual_transmission".to_string());
    app.ctx.profile = Some(profile);
    let job = Job::new(
        &CARGO_CATALOG["electronics"],
        18.0,
        "New York",
        "JFK Air Cargo",
        "Philadelphia",
        78.0,
        2500.0,
        12.0,
    );
    let route = get_world()
        .route_from_cities(&["New York", "Philadelphia"])
        .expect("New York to Philadelphia is a route");
    let mut driving = DrivingState::new(
        &mut app.ctx,
        job,
        route,
        Some(5),
        DRIVE_PHASE_DELIVERY,
        None,
    );
    driving.trip.truck.transmission.automatic = false;
    driving.drove_automatic = drove_automatic;
    let arrival = ArrivalState::new(&mut app.ctx, &mut driving);
    arrival.summary_parts.join(" ")
}

#[test]
fn test_the_manual_differential_pays_only_a_run_driven_in_manual() {
    assert!(manual_run(false).contains("Manual transmission bonus"));
    // Switched to manual for the last stretch: the gate sees manual, the
    // run was automatic.
    assert!(!manual_run(true).contains("Manual transmission bonus"));
}

#[test]
fn test_moving_in_automatic_marks_the_run_and_a_save_keeps_it() {
    let mut harness = a_drive("Automatic Run");
    harness.with_drive(|drive, ctx| {
        ctx.settings.automatic_transmission = true;
        drive.trip.truck.velocity_mps = 20.0;
    });
    frame(&mut harness);
    let resumed = harness.with_drive(|drive, ctx| {
        assert!(drive.drove_automatic);
        let snapshot = drive.snapshot(ctx);
        DrivingState::from_snapshot(ctx, &snapshot)
            .expect("the snapshot resumes")
            .drove_automatic
    });
    assert!(resumed);
}

fn joliet_approach_drive(name: &str) -> PlaytestHarness {
    let mut harness = PlaytestHarness::new();
    harness.start_route("Chicago", "Joliet", RouteSetup::seeded(7).named(name));
    harness.with_drive(|drive, _| {
        drive.tutorial = None;
        drive.departure_checked = true;
        drive.trip.hazard_check_mi = 1e9;
        drive.trip.inspection_check_mi = 1e9;
        drive.trip.traffic_manager.rolling_bubble = false;
        drive.trip.set_npc_vehicles(Vec::new());
        drive.trip.traffic_pressures.clear();
        drive.trip.zones.retain(|z| z.aadt.is_none());
        drive.trip.weather.current = WeatherKind::Clear;
        drive.trip.set_patrols(Vec::new());
        drive.trip.posts.clear();
    });
    harness.clear_speech();
    harness
}

#[test]
fn test_s_off_the_destination_exit_reads_the_approach_not_the_interstate() {
    // R1 review drive, Chicago to Gary, 2026-11-22: off exit 14A, S said
    // "Truck limit 65 miles per hour." with the gate 0.1 miles ahead at 15.
    // Since the town limits at leg ends (dev PR 811) the approach reads
    // the destination town's figure, not the 45 the last highway posting
    // ran on with. Joliet's end of the leg posts a read 40 on the street the
    // route leaves on (OpenStreetMap, 2026-11-16), so the town stretch ends
    // there rather than taking the state's assumed 30.
    let mut harness = joliet_approach_drive("Approach Limit");
    harness.with_drive(|drive, _| {
        mark_destination_exit_taken(drive);
        drive.ramp_mi = Some(1.5);
        drive.truck_mut().velocity_mps = 30.0 / freight_fate::states::driving_core::MPH_PER_MPS;
    });
    harness.clear_speech();
    harness.with_drive(|drive, ctx| drive.speak_speed_limit(ctx));
    assert_eq!(last_main(&harness), "Speed limit 40 miles per hour.");

    // Close to the ramp's end the number is still the ramp's: the stop at
    // the end is the ramp's own rule, and the gate's half mile would reach
    // back over the bar a plain ramp ends with.
    harness.with_drive(|drive, _| drive.ramp_mi = Some(0.1));
    harness.clear_speech();
    harness.with_drive(|drive, ctx| drive.speak_speed_limit(ctx));
    assert_eq!(last_main(&harness), "Speed limit 40 miles per hour.");
}

#[test]
fn test_off_the_destination_exit_the_dash_and_ramp_cap_go_by_the_number_s_speaks() {
    // R1 follow-up, 2026-11-22: past the destination exit S gave the
    // approach's 45, while the ramp cap held the ramp's design speed and the
    // dash, off for every ramp, said nothing at any speed.
    let mut harness = joliet_approach_drive("Approach Enforced");
    harness.with_drive(|drive, _| {
        mark_destination_exit_taken(drive);
        drive.ramp_mi = Some(0.6);
        drive.truck_mut().velocity_mps = 29.0 / freight_fate::states::driving_core::MPH_PER_MPS;
        drive.after_exit_limit_mph = drive.approach_limit_after_exit();
        assert_eq!(drive.after_exit_limit_mph, Some(40.0));
        assert!(drive.ramp_cap_here_mph() <= 40.0);
    });
    harness.clear_speech();
    // At 29 on the approach: under the 40, and the dash stays quiet.
    harness.with_drive(|drive, ctx| drive.update_speeding(ctx, DT, false));
    harness.with_drive(|drive, _| assert!(!drive.overspeed_active));

    harness.with_drive(|drive, ctx| {
        drive.truck_mut().velocity_mps = 60.0 / freight_fate::states::driving_core::MPH_PER_MPS;
        drive.update_speeding(ctx, DT, false);
        assert!(drive.overspeed_active);
    });
    an_event_containing(&harness, "Over the limit of 40 miles per hour.");

    // Off the ramp there is no approach number: the gate's 15 is back on
    // the map, and the trip's own limit answers.
    harness.with_drive(|drive, _| {
        drive.ramp_mi = None;
        assert_eq!(drive.approach_limit_after_exit(), None);
    });
}
