//! The terminal's Ferry sailings row and the passage it boards.

use crate::states_city_support::*;
use ff_core::models::business::{COMPANY_DRIVER, LEASED_OWNER_OPERATOR};
use ff_core::pyfmt::fmt_grouped;
use ff_core::sim::ferry::FerryPassage;
use freight_fate::app::share;
use freight_fate::app::testing::TestApp;
use freight_fate::playtest::ferry_stage::stage_ferry_load;
use freight_fate::playtest::road::{build_driving, find_feature, RoadOptions};
use freight_fate::states::base::Key;
use freight_fate::states::city::{
    open_freight_market, CityMenuState, FerrySailingsState, JobBoardState, DRIVE_PHASE_DELIVERY,
};
use freight_fate::states::driving::DrivingState;
use freight_fate::states::driving_menu_states::{ArrivalState, DriveRef, FerryTerminalState};

/// Career hours for a 2026 date and an Alaska wall-clock hour, on the
/// career's third lap of the year, where the game names each day as 2026
/// does.
fn alaska_time(ordinal: f64, hour: f64) -> f64 {
    (ordinal - 80.0 + 3.0 * 365.0) * 24.0 + hour + 4.0
}

fn owner_in(app: &mut TestApp, city: &str, money: f64) {
    career(app, "Ferry", city);
    let p = profile_mut(app);
    p.business_status = LEASED_OWNER_OPERATOR.to_string();
    p.set_money(money);
    // Friday 10 July 2026, 9 AM Alaska time.
    p.game_hours = alaska_time(191.0, 9.0);
}

fn hub(app: &mut TestApp) -> Vec<(String, String)> {
    let terminal = CityMenuState::new(&app.ctx, false);
    app.push_state(terminal);
    labels_and_help::<CityMenuState>(app)
}

#[test]
fn the_row_is_there_at_every_port_for_an_owner_operator() {
    for (city, town) in [
        ("haines_ak_us", "Haines"),
        ("skagway_ak_us", "Skagway"),
        ("bellingham_wa_us", "Bellingham"),
        ("whittier_ak_us", "Whittier"),
        ("valdez_ak_us", "Valdez"),
    ] {
        let mut app = TestApp::new();
        owner_in(&mut app, city, 6_000.0);
        let rows = hub(&mut app);
        let row = rows
            .iter()
            .find(|(label, _)| label == "Ferry sailings")
            .unwrap_or_else(|| panic!("no ferry row in {city}: {rows:?}"));
        assert_eq!(
            row.1,
            format!("Sailings from {town} and the fare for your truck.")
        );
        let bobtail = rows
            .iter()
            .position(|(l, _)| l == "Drive to a nearby city without a trailer");
        let ferry = rows.iter().position(|(l, _)| l == "Ferry sailings");
        assert_eq!(ferry, bobtail.map(|i| i + 1), "{city}");
    }
}

#[test]
fn no_row_for_a_company_driver_or_away_from_a_port() {
    let mut app = TestApp::new();
    owner_in(&mut app, "skagway_ak_us", 6_000.0);
    profile_mut(&mut app).business_status = COMPANY_DRIVER.to_string();
    assert!(!hub(&mut app).iter().any(|(l, _)| l == "Ferry sailings"));
    drop(app);

    let mut app = TestApp::new();
    owner_in(&mut app, "anchorage_ak_us", 6_000.0);
    assert!(!hub(&mut app).iter().any(|(l, _)| l == "Ferry sailings"));
}

#[test]
fn haines_lists_its_sailings_and_boards_for_bellingham() {
    let mut app = TestApp::new();
    owner_in(&mut app, "haines_ak_us", 6_000.0);
    {
        // Drove in under Alaska rules, with a week's work on the cycle.
        let p = profile_mut(&mut app);
        p.hos.set_rules(ff_core::sim::hos::HosRules::Alaska);
        p.hos.on_duty(600.0);
    }
    hub(&mut app);
    select::<CityMenuState>(&mut app, "Ferry sailings");
    assert!(is::<FerrySailingsState>(&app));
    let rows = labels_and_help::<FerrySailingsState>(&app);
    assert_eq!(rows.len(), 5, "{rows:?}");
    assert_eq!(rows[4], ("Back to terminal".to_string(), String::new()));
    // Nearest sailing first: the day boats to Skagway and Juneau, then the
    // Bellingham ship's calls at Ketchikan and Bellingham.
    assert!(
        rows[0].0.starts_with("Skagway, Alaska: sails Friday"),
        "{rows:?}"
    );
    assert!(rows[1].0.starts_with("Juneau, Alaska: sails "), "{rows:?}");
    assert!(
        rows[2].0.starts_with("Ketchikan, Alaska: sails "),
        "{rows:?}"
    );
    let bel = &rows[3];
    assert!(
        bel.0.starts_with("Bellingham, Washington: sails ") && bel.0.ends_with(" dollars"),
        "{bel:?}"
    );
    assert!(bel.0.contains(", arrives Friday "), "{bel:?}");
    assert!(bel.1.starts_with("Alaska Marine Highway. "), "{bel:?}");
    assert!(bel.1.ends_with(" aboard."), "{bel:?}");

    select::<FerrySailingsState>(&mut app, "Bellingham");
    let confirm = labels_and_help::<FerrySailingsState>(&app);
    assert!(confirm[0].0.starts_with("Board for "), "{confirm:?}");
    assert!(confirm[0].1.starts_with("Sails "), "{confirm:?}");
    assert!(confirm[0].1.contains(". You arrive Friday "), "{confirm:?}");
    assert!(confirm[0].1.ends_with(" off duty."), "{confirm:?}");
    assert_eq!(confirm[1].0, "Back");
    key(&mut app, Key::Escape);
    assert_eq!(labels::<FerrySailingsState>(&app).len(), 5);

    let start = profile(&app).game_hours;
    select::<FerrySailingsState>(&mut app, "Bellingham");
    app.clear_speech();
    select::<FerrySailingsState>(&mut app, "Board for");
    assert!(is::<CityMenuState>(&app));
    let p = profile(&app);
    assert_eq!(p.current_city, "bellingham_wa_us");
    assert_eq!(p.parked_facility, "Bellingham Cruise Terminal");
    assert!(p.game_hours > start + 48.0);
    assert!(p.money() < 6_000.0);
    let lines = app.main_lines();
    let docked = lines
        .iter()
        .find(|l| l.starts_with("Docked in Bellingham, Washington. Friday, 8 AM. "))
        .unwrap_or_else(|| panic!("{lines:?}"));
    assert!(
        docked.contains(" off duty. Weekly hours reset. Pacific Time. US hours rules"),
        "{docked}"
    );
}

#[test]
fn not_enough_cash_for_the_fare_is_refused() {
    let mut app = TestApp::new();
    owner_in(&mut app, "skagway_ak_us", 300.0);
    hub(&mut app);
    select::<CityMenuState>(&mut app, "Ferry sailings");
    select::<FerrySailingsState>(&mut app, "Bellingham");
    app.clear_speech();
    select::<FerrySailingsState>(&mut app, "Board for");
    assert!(is::<FerrySailingsState>(&app));
    let lines = app.main_lines();
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("The fare is ") && l.ends_with(" You have 300 dollars.")),
        "{lines:?}"
    );
    assert_eq!(profile(&app).current_city, "skagway_ak_us");
}

#[test]
fn in_alaska_the_bobtail_row_names_the_ferry_ports() {
    let hint = "The ferry to Bellingham sails from Haines and Skagway.";
    let bobtail = |rows: &[(String, String)]| {
        rows.iter()
            .find(|(l, _)| l == "Drive to a nearby city without a trailer")
            .map(|(_, help)| help.clone())
            .expect("the bobtail row")
    };
    let mut app = TestApp::new();
    owner_in(&mut app, "anchorage_ak_us", 6_000.0);
    let help = bobtail(&hub(&mut app));
    assert!(help.ends_with(&format!("no pay. {hint}")), "{help}");
    drop(app);

    let mut app = TestApp::new();
    owner_in(&mut app, "bellingham_wa_us", 6_000.0);
    assert!(!bobtail(&hub(&mut app)).contains(hint));
    drop(app);

    // The board says nothing about the ferry.
    let mut app = TestApp::new();
    owner_in(&mut app, "haines_ak_us", 6_000.0);
    hub(&mut app);
    select::<CityMenuState>(&mut app, "Dispatch board");
    assert!(is::<JobBoardState>(&app));
    let rows = labels_and_help::<JobBoardState>(&app);
    assert!(
        !rows.iter().any(|(_, help)| help.contains("ferry")),
        "{rows:?}"
    );
}

/// A drive from Anchorage staged two miles short of the Haines terminal,
/// under a load booked across the water to `receiver`; `late` books the
/// sailing whose check-in has just closed.
fn staged_ferry_drive(app: &mut TestApp, receiver: &str, late: bool) -> DrivingState {
    let opts = RoadOptions {
        feature: "destination".to_string(),
        lead: Some(2.0),
        trip_seed: Some(7),
        ..Default::default()
    };
    let pairs = vec![("anchorage_ak_us".to_string(), "haines_ak_us".to_string())];
    let hit = find_feature(app.ctx.world, &pairs, "destination", &opts, Some(7))
        .into_iter()
        .next()
        .expect("the Haines terminal exit");
    let (mut drive, _) = build_driving(&mut app.ctx, &hit, &opts);
    stage_ferry_load(&mut app.ctx, &mut drive, receiver, late).unwrap();
    drive
}

/// The terminal opened over `drive`, as a pull-in opens it, on top of the
/// stack.
fn terminal_over(app: &mut TestApp, drive: DrivingState) {
    let shared = share(drive);
    let terminal = {
        let mut borrowed = shared.borrow_mut();
        let d = borrowed
            .as_any_mut()
            .downcast_mut::<DrivingState>()
            .unwrap();
        FerryTerminalState::open(&mut app.ctx, DriveRef::of(&shared), d)
    };
    app.push_state(terminal);
}

#[test]
fn the_terminal_checks_in_and_offers_the_sailing_to_a_company_driver() {
    let mut app = TestApp::new();
    career(&mut app, "Ferry", "anchorage_ak_us");
    let drive = staged_ferry_drive(&mut app, "seattle_wa_us", false);
    app.clear_speech();
    terminal_over(&mut app, drive);
    let lines = app.main_lines();
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("Checked in for the ferry to Bellingham, Washington. Sails ")),
        "{lines:?}"
    );
    let rows = labels_and_help::<FerryTerminalState>(&app);
    assert_eq!(rows[0].0, "Board the ferry");
    assert!(rows[0].1.starts_with("Sails "), "{rows:?}");
    assert!(rows[0].1.contains(". You arrive "), "{rows:?}");
    assert!(rows[0].1.ends_with(" off duty."), "{rows:?}");
}

#[test]
fn an_owner_operator_hears_the_fare_comes_out_of_the_load() {
    let mut app = TestApp::new();
    career(&mut app, "Ferry", "anchorage_ak_us");
    {
        let p = profile_mut(&mut app);
        p.business_status = LEASED_OWNER_OPERATOR.to_string();
        p.set_money(300.0);
    }
    let drive = staged_ferry_drive(&mut app, "seattle_wa_us", false);
    let fare = drive.job.ferry_fare_usd();
    terminal_over(&mut app, drive);
    let rows = labels_and_help::<FerryTerminalState>(&app);
    // The same row for everyone: under a load nothing is paid at the window.
    assert_eq!(rows[0].0, "Board the ferry");
    assert!(
        rows[0].1.ends_with(&format!(
            " off duty. The fare, {} dollars, comes out of this load's pay.",
            fmt_grouped(fare, 0)
        )),
        "{rows:?}"
    );
    select::<FerryTerminalState>(&mut app, "Board the ferry");
    app.ctx.run_deferred();
    // Nothing left the cash at the terminal.
    assert_eq!(profile(&app).money(), 300.0);
}

#[test]
fn arriving_after_check_in_closed_rebooks_with_a_warning() {
    let mut app = TestApp::new();
    career(&mut app, "Ferry", "anchorage_ak_us");
    let drive = staged_ferry_drive(&mut app, "seattle_wa_us", true);
    app.clear_speech();
    terminal_over(&mut app, drive);
    let lines = app.main_lines();
    let line = lines
        .iter()
        .find(|l| l.starts_with("The ferry to Bellingham, Washington sailed "))
        .unwrap_or_else(|| panic!("{lines:?}"));
    assert!(line.contains(". Rebooked for "), "{line}");
    assert_eq!(labels::<FerryTerminalState>(&app)[0], "Board the ferry");
}

#[test]
fn the_fare_settles_on_its_own_line_and_never_as_a_toll() {
    for owner in [false, true] {
        let mut app = TestApp::new();
        career(&mut app, "Ferry", "anchorage_ak_us");
        if owner {
            profile_mut(&mut app).business_status = LEASED_OWNER_OPERATOR.to_string();
        }
        let staged = staged_ferry_drive(&mut app, "seattle_wa_us", false);
        let mut job = staged.job.clone();
        let fare = job.ferry_fare_usd();
        let ferry = job.ferry.as_mut().unwrap();
        let sailing = ferry.sailing().unwrap().clone();
        ferry.passage = FerryPassage::Landed(sailing);
        job.restore_final_stop();
        let route = app
            .ctx
            .world
            .supported_route_options("bellingham_wa_us", &job.destination, 1)
            .expect("the world routes")
            .into_iter()
            .next()
            .expect("Bellingham to Seattle");
        let mut driving = DrivingState::new(
            &mut app.ctx,
            job,
            route,
            Some(4),
            DRIVE_PHASE_DELIVERY,
            None,
        );
        driving.trip.game_minutes = 60.0;
        let arrival = ArrivalState::new(&mut app.ctx, &mut driving);
        app.push_state(arrival);
        let rows = &labels::<ArrivalState>(&app);
        assert!(
            rows.iter()
                .any(|l| l == &format!("Ferry fare: {} dollars.", fmt_grouped(fare, 0))),
            "owner {owner}: {rows:?}"
        );
        assert!(
            !rows.iter().any(|l| l.starts_with("Tolls: ")),
            "owner {owner}: {rows:?}"
        );
    }
}

#[test]
fn a_drive_saved_at_the_terminal_resumes_in_the_lanes_on_the_same_sailing() {
    let mut app = TestApp::new();
    career(&mut app, "Ferry", "anchorage_ak_us");
    let mut drive = staged_ferry_drive(&mut app, "seattle_wa_us", false);
    // Checked in: the passage the terminal saves before it speaks.
    let ferry = drive.job.ferry.as_mut().unwrap();
    let FerryPassage::Booked(sailing) = ferry.passage.clone() else {
        panic!("staged without a booking: {:?}", ferry.passage);
    };
    ferry.passage = FerryPassage::Waiting(sailing.clone());
    let snapshot = drive.snapshot(&app.ctx);
    profile_mut(&mut app).active_trip = Some(snapshot);
    let place = freight_fate::states::main_menu::career_location(&app.ctx, profile(&app));
    assert_eq!(place, "at Haines Ferry Terminal in Haines, Alaska");
    app.clear_speech();

    let state = freight_fate::states::main_menu::world_entry_state(&mut app.ctx, false);
    let resumed = state.borrow();
    let terminal = resumed
        .as_any()
        .downcast_ref::<FerryTerminalState>()
        .expect("resumed in the terminal lanes");
    let passage = terminal
        .drive()
        .read(|d| d.job.ferry.as_ref().map(|f| f.passage.clone()))
        .flatten();
    assert_eq!(passage, Some(FerryPassage::Waiting(sailing)));
    let lines = app.main_lines();
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("Checked in for the ferry to Bellingham, Washington. Sails ")),
        "{lines:?}"
    );
    assert!(
        !lines
            .iter()
            .any(|l| l.contains("Missed the destination exit")),
        "{lines:?}"
    );
}

fn company_in_skagway(app: &mut TestApp) {
    career(app, "Ferry", "skagway_ak_us");
    let p = profile_mut(app);
    p.business_status = COMPANY_DRIVER.to_string();
    // A carrier without Canadian authority: no road out of Skagway.
    p.carrier_key = "great_lakes_training".to_string();
    p.career.deliveries = 20;
    p.achievements.push("first_day".to_string());
    p.game_hours = alaska_time(191.0, 9.0);
}

#[test]
fn a_company_driver_stuck_in_skagway_is_sent_to_bellingham_by_ferry() {
    let mut app = TestApp::new();
    company_in_skagway(&mut app);
    open_freight_market(&mut app.ctx);
    let rows = labels::<JobBoardState>(&app);
    assert_eq!(
        rows[0], "Assigned load: Reposition to Bellingham, Washington by ferry.",
        "{rows:?}"
    );
    // F1 reads the sailing, not job details.
    app.clear_speech();
    key(&mut app, Key::F1);
    assert!(is::<JobBoardState>(&app));
    let lines = app.main_lines();
    let help = lines
        .iter()
        .find(|l| l.starts_with("Dispatch has no load for you here. "))
        .unwrap_or_else(|| panic!("{lines:?}"));
    assert!(
        help.starts_with(
            "Dispatch has no load for you here. The carrier pays your ferry to Bellingham, \
             Washington. Sails "
        ),
        "{help}"
    );
    assert!(help.ends_with(" off duty."), "{help}");

    let cash = profile(&app).money();
    app.clear_speech();
    activate::<JobBoardState>(&mut app, "Reposition to");
    app.ctx.run_deferred();
    let p = profile(&app);
    assert_eq!(p.current_city, "bellingham_wa_us");
    assert_eq!(p.money(), cash, "the carrier pays");
    let lines = app.main_lines();
    let docked = lines
        .iter()
        .position(|l| l.starts_with("Docked in Bellingham, Washington. "))
        .unwrap_or_else(|| panic!("{lines:?}"));
    assert!(
        !lines[docked..].iter().any(|l| l.starts_with("Skagway")),
        "Skagway's menu spoke after the docking: {lines:?}"
    );
}

#[test]
fn an_owner_operator_with_no_way_out_boards_on_what_they_owe() {
    for (cash, tail) in [
        (
            300.0,
            " off duty. You have 300 dollars. The rest of the fare goes on what you owe.",
        ),
        (0.0, " off duty. The fare goes on what you owe."),
    ] {
        let mut app = TestApp::new();
        owner_in(&mut app, "skagway_ak_us", cash);
        profile_mut(&mut app).carrier_key = "great_lakes_training".to_string();
        hub(&mut app);
        select::<CityMenuState>(&mut app, "Ferry sailings");
        select::<FerrySailingsState>(&mut app, "Bellingham");
        let confirm = labels_and_help::<FerrySailingsState>(&app);
        assert!(confirm[0].0.starts_with("Board for "), "{confirm:?}");
        assert!(confirm[0].1.ends_with(tail), "{confirm:?}");
        let fare: f64 = confirm[0]
            .0
            .trim_start_matches("Board for ")
            .trim_end_matches(" dollars")
            .replace(',', "")
            .parse()
            .unwrap();
        select::<FerrySailingsState>(&mut app, "Board for");
        let p = profile(&app);
        assert_eq!(p.current_city, "bellingham_wa_us");
        assert_eq!(p.money(), cash - fare);
    }
}

#[test]
fn a_ship_that_docks_in_the_receivers_town_leaves_no_exit_to_miss() {
    // Haines to Ketchikan: the Ketchikan receiver is a mile of town street
    // from the terminal, with no highway and no exit on the way.
    let mut app = TestApp::new();
    career(&mut app, "Ferry", "anchorage_ak_us");
    let drive = staged_ferry_drive(&mut app, "ketchikan_ak_us", false);
    terminal_over(&mut app, drive);
    select::<FerryTerminalState>(&mut app, "Board the ferry");
    app.ctx.run_deferred();
    with_state_mut::<DrivingState, _>(&mut app, |d, ctx| {
        assert_eq!(d.job.destination, "ketchikan_ak_us");
        assert!(d.destination_exit_stop(ctx).is_none());
        assert!(d.destination_exit_taken);
        assert!(d.trip.gate_zone().is_some());
    });
}

#[test]
fn a_drive_on_the_receivers_town_streets_resumes_from_a_save() {
    let mut app = TestApp::new();
    career(&mut app, "Ferry", "anchorage_ak_us");
    let drive = staged_ferry_drive(&mut app, "ketchikan_ak_us", false);
    terminal_over(&mut app, drive);
    select::<FerryTerminalState>(&mut app, "Board the ferry");
    app.ctx.run_deferred();
    let (snapshot, miles) = with_state_mut::<DrivingState, _>(&mut app, |d, ctx| {
        (d.snapshot(ctx), d.trip.total_miles())
    });
    let resumed = DrivingState::from_snapshot(&mut app.ctx, &snapshot)
        .expect("a town-street delivery resumes");
    assert_eq!(resumed.job.destination, "ketchikan_ak_us");
    assert!((resumed.trip.total_miles() - miles).abs() < 1e-6);
}

#[test]
fn a_shipper_beside_the_terminal_is_a_quarter_mile_not_zero() {
    let app = TestApp::new();
    let route = app
        .ctx
        .world
        .facility_approach_route_with("juneau_ak_us", "Alaska Glacier Seafoods Juneau", false)
        .expect("the plant's approach from the terminal");
    let line =
        freight_fate::states::city_pickup::route_departure_summary(&route, &app.ctx.settings);
    // The plant has had a street chain since 2026-12-09, so the trip is the
    // chain's last stretch on Glacier Highway, no longer the quarter-mile floor.
    assert_eq!(
        line,
        "Loaded trip is 2 miles via Glacier Highway (Alaska 7)."
    );
    assert!(!line.contains(" 0 miles"));
}
