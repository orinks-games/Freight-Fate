//! The terminal's Ferry sailings row and the passage it boards.

use crate::states_city_support::*;
use ff_core::models::business::{COMPANY_DRIVER, LEASED_OWNER_OPERATOR};
use freight_fate::app::testing::TestApp;
use freight_fate::states::base::Key;
use freight_fate::states::city::{CityMenuState, FerrySailingsState, JobBoardState};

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
    assert_eq!(rows.len(), 3, "{rows:?}");
    assert_eq!(rows[2], ("Back to terminal".to_string(), String::new()));
    // Nearest sailing first: the day boat to Skagway before the Bellingham ship.
    assert!(
        rows[0].0.starts_with("Skagway, Alaska: sails Friday"),
        "{rows:?}"
    );
    let bel = &rows[1];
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
    assert_eq!(labels::<FerrySailingsState>(&app).len(), 3);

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
        docked.contains(" off duty. Cycle clock reset. Pacific Time. US hours rules"),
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

#[test]
fn a_drive_saved_at_the_terminal_resumes_in_the_lanes_on_the_same_sailing() {
    use ff_core::sim::ferry::FerryPassage;
    use freight_fate::playtest::ferry_stage::stage_ferry_load;
    use freight_fate::playtest::road::{build_driving, find_feature, RoadOptions};
    use freight_fate::states::driving_menu_states::FerryTerminalState;

    let mut app = TestApp::new();
    career(&mut app, "Ferry", "anchorage_ak_us");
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
    stage_ferry_load(&mut app.ctx, &mut drive, "seattle_wa_us", false).unwrap();
    // Checked in: the passage the terminal saves before it speaks.
    let ferry = drive.job.ferry.as_mut().unwrap();
    let FerryPassage::Booked(sailing) = ferry.passage.clone() else {
        panic!("staged without a booking: {:?}", ferry.passage);
    };
    ferry.passage = FerryPassage::Waiting(sailing.clone());
    let snapshot = drive.snapshot(&app.ctx);
    profile_mut(&mut app).active_trip = Some(snapshot);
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
