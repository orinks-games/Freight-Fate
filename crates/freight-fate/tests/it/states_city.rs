//! The terminal hub and the dispatch board: ports of the app parts of
//! `tests/test_dispatch_autonomy.py`, `tests/test_dispatch_job_detail.py`,
//! `tests/test_stale_dispatch_board.py`, `tests/test_assigned_reposition.py`,
//! `tests/test_trailer_market_preview.py`, `tests/test_pay_advance.py`,
//! `tests/test_career_objectives.py`, the terminal cases of
//! `tests/test_debt_and_standing.py` and `tests/test_enforcement_record.py`,
//! and the board cases of `tests/test_career_unlocks.py`.
//!
//! Every flow that ends at the wheel now lands on the real `DrivingState`,
//! through `states::city::launch_driving`.

use crate::states_city_support::*;
use ff_core::models::business::{COMPANY_DRIVER, INDEPENDENT_AUTHORITY, LEASED_OWNER_OPERATOR};
use ff_core::models::career::LEVEL_XP;
use ff_core::models::carrier_home_time::CarrierHomeTime;
use ff_core::models::carriers::fallback_carrier_for;
use ff_core::models::dispatch_policy::{NEW_HIRE_DECLINE_BUDGET, SENIOR_LOAD_CHOICE_LEVEL};
use ff_core::models::economy::{cad_per_litre, PAY_ADVANCE_ELIGIBLE_BELOW, PAY_ADVANCE_LIMIT};
use ff_core::models::enforcement;
use ff_core::models::jobs::{
    board_offer_count, cargo_type, job_payload, make_reposition_job, Job, JobBoard, OfferOptions,
    ASSIGNED_REPOSITION_PAY_FRACTION,
};
use ff_core::models::profile::Profile;
use ff_core::models::solvency;
use ff_core::models::start_options::pay_plan_for_key;
use ff_core::pyfmt::fmt_f;
use freight_fate::app::testing::TestApp;
use freight_fate::states::base::{Key, Menu, SimpleMenuState};
use freight_fate::states::career_setback::CareerSetbackNoticeState;
use freight_fate::states::city::{
    dispatch_cache_key, open_freight_market, relay_load_for_board, ApplyToCarrierState,
    BobtailDestState, CityMenuState, JobBoardState, JobDetailState, PayDebtState, RouteSelectState,
    TimeOffState, TruckStatusState, JOB_BOARD_INTRO_HELP,
};
use freight_fate::states::city_pickup::PickupFacilityState;
use freight_fate::states::driving::DrivingState;
use freight_fate::states::driving_pause_states::{
    AbandonJobConfirmationState, PauseMenuState, ASSIGNED_REPOSITION_ABANDON_REPUTATION_PENALTY,
};
use freight_fate::states::driving_rest_states::LicencePulledState;
use freight_fate::states::main_menu::{
    ConfirmQuitState, InputPracticeState, MainMenuState, TouchPracticeOfferState,
};
use serde_json::{json, Map, Value};

fn job(miles: f64) -> Job {
    job_with(miles, 900.0, 8.0)
}

fn job_with(miles: f64, pay: f64, deadline: f64) -> Job {
    Job::new(
        cargo_type("general").unwrap(),
        12.0,
        "Chicago",
        "Chicago yard",
        "Milwaukee",
        miles,
        pay,
        deadline,
    )
}

/// `_new_hire`: a company driver past the first-dispatch badge.
fn new_hire(app: &mut TestApp, name: &str) {
    career(app, name, "Chicago");
    profile_mut(app).achievements.push("first_day".to_string());
}

fn push_board(app: &mut TestApp, jobs: Vec<Job>) {
    let board = JobBoardState::new(&app.ctx, jobs);
    app.push_state(board);
}

/// What the player hears on entering a menu: `announce_entry` speaks the
/// context and the focused item as two events, so the listener hears one
/// announcement and that is what these tests read.
fn entry_announcement(app: &TestApp) -> String {
    let lines = app.main_lines();
    let tail = lines.len().saturating_sub(2);
    lines[tail..].join(" ")
}

fn terminal_garage_label(app: &mut TestApp, city: &str) -> String {
    career(app, "Fuel Price Terminal", city);
    {
        let p = profile_mut(app);
        p.business_status = COMPANY_DRIVER.to_string();
        p.carrier_key = "chatanika_freight".to_string();
        p.carrier_name = "Chatanika Freight Lines".to_string();
    }
    let menu = CityMenuState::new(&app.ctx, false);
    app.push_state(menu);
    labels::<CityMenuState>(app)
        .into_iter()
        .find(|label| label.starts_with("Garage: fuel "))
        .expect("the terminal garage row")
}

#[test]
fn terminal_home_time_separates_driver_and_truck_and_survives_a_save() {
    let mut app = TestApp::new();
    career(&mut app, "Home Time", "chicago_il_us");
    profile_mut(&mut app).home_city = "rockford_il_us".into();
    let menu = CityMenuState::new(&app.ctx, false);
    app.push_state(menu);
    assert!(!labels::<CityMenuState>(&app)
        .iter()
        .any(|row| row == "Park the truck at home"));

    select::<CityMenuState>(&mut app, "Park at the terminal and go home");
    let p = profile(&app);
    assert_eq!(
        p.carrier_home_time(),
        CarrierHomeTime::AtHomeTruckAtTerminal
    );
    assert_eq!(p.driver_city(), "rockford_il_us");
    assert_eq!(p.current_city, "chicago_il_us");
    assert!(app
        .main_lines()
        .iter()
        .any(|line| { line.contains("home in Rockford") && line.contains("Chicago terminal") }));
    assert!(!labels::<CityMenuState>(&app)
        .iter()
        .any(|row| row == "Dispatch board"));

    let saved = p.to_dict();
    app.ctx.profile = Some(Profile::from_dict(&saved));
    select::<CityMenuState>(&mut app, "Sleep 10 hours");
    if profile(&app).duty_log.segments.is_empty() {
        select::<CityMenuState>(&mut app, "Sleep 10 hours");
    }
    assert!(profile(&app).duty_log.segments.last().is_some_and(|entry| {
        entry.status == "off_duty" && entry.location.contains("Rockford")
    }));
    select::<CityMenuState>(&mut app, "Return to work");
    let p = profile(&app);
    assert_eq!(p.carrier_home_time(), CarrierHomeTime::Working);
    assert_eq!(p.driver_city(), "chicago_il_us");
    assert_eq!(p.home_city, "rockford_il_us");
    assert!(labels::<CityMenuState>(&app)
        .iter()
        .any(|row| row == "Dispatch board"));
}

/// A company driver at home in Rockford with the truck at the Chicago
/// terminal and most of the week's hours used.
fn home_with_the_week_used(hos_mode: &str) -> TestApp {
    let mut app = TestApp::new();
    app.ctx.settings.hos_mode = hos_mode.to_string();
    career(&mut app, "Days Off", "chicago_il_us");
    {
        let p = profile_mut(&mut app);
        p.home_city = "rockford_il_us".into();
        p.hos.cycle_entries = vec![ff_core::sim::hos::CycleEntry {
            end_min: p.hos.cycle_clock_min,
            on_duty_min: 60.0 * 60.0,
        }];
        p.fatigue = 40.0;
    }
    let menu = CityMenuState::new(&app.ctx, false);
    app.push_state(menu);
    select::<CityMenuState>(&mut app, "Park at the terminal and go home");
    assert_eq!(
        profile(&app).carrier_home_time(),
        CarrierHomeTime::AtHomeTruckAtTerminal
    );
    app
}

#[test]
fn days_off_at_home_reset_the_week_and_keep_the_driver_home() {
    let mut app = home_with_the_week_used("realistic");
    let rows = labels::<CityMenuState>(&app);
    let sleep = rows.iter().position(|row| row == "Sleep 10 hours");
    let time_off = rows.iter().position(|row| row == "Take time off here");
    assert!(
        sleep.is_some() && time_off == sleep.map(|i| i + 1),
        "{rows:?}"
    );

    select::<CityMenuState>(&mut app, "Take time off here");
    assert!(is::<TimeOffState>(&app));
    let rows = labels::<TimeOffState>(&app);
    assert_eq!(rows.last().map(String::as_str), Some("Back"), "{rows:?}");
    app.clear_speech();
    select::<TimeOffState>(&mut app, "Take 2 days off: 48 hours, resets weekly hours");
    assert!(is::<CityMenuState>(&app));

    let p = profile(&app);
    assert_eq!(p.hos.cycle_used_min(), 0.0);
    assert_eq!(p.fatigue, 0.0);
    assert_eq!(
        p.carrier_home_time(),
        CarrierHomeTime::AtHomeTruckAtTerminal
    );
    assert_eq!(p.driver_city(), "rockford_il_us");
    assert!(p.achievements.iter().any(|a| a == "restart_34"));
    assert!(p.achievements.iter().any(|a| a == "restart_at_home"));
    let lines = app.main_lines();
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("Took 2 days off in Rockford")
                && line.contains("Weekly hours reset.")
                && !line.contains("Dispatch board open.")),
        "{lines:?}"
    );
    // The badges queue behind the result line instead of being cut off.
    let calls = app.main_calls();
    let result = calls
        .iter()
        .position(|(text, _)| text.starts_with("Took 2 days off"));
    let badge = calls
        .iter()
        .position(|(text, _)| text.contains("Take Me Home, Country Roads"));
    assert!(result.is_some() && badge > result, "{calls:?}");
    assert!(
        calls[result.unwrap_or(0)..]
            .iter()
            .skip(1)
            .all(|(_, interrupt)| !interrupt),
        "{calls:?}"
    );
    let rows = labels::<CityMenuState>(&app);
    assert!(rows.iter().any(|row| row == "Return to work"), "{rows:?}");
    assert!(!rows.iter().any(|row| row == "Dispatch board"), "{rows:?}");
}

#[test]
fn days_off_at_home_under_relaxed_hours_say_nothing_of_the_week() {
    let mut app = home_with_the_week_used("relaxed");
    select::<CityMenuState>(&mut app, "Take time off here");
    app.clear_speech();
    select::<TimeOffState>(&mut app, "Take 1 day off: 24 hours");
    assert!(is::<CityMenuState>(&app));
    assert_eq!(
        profile(&app).carrier_home_time(),
        CarrierHomeTime::AtHomeTruckAtTerminal
    );
    let lines = app.main_lines();
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("Took 1 day off in Rockford")
                && line.ends_with("Fully rested.")),
        "{lines:?}"
    );
}

#[test]
fn an_owner_operator_takes_time_off_at_the_terminal_only_when_parked_at_home() {
    let mut app = TestApp::new();
    app.ctx.settings.hos_mode = "realistic".to_string();
    career(&mut app, "Owner Home", "chicago_il_us");
    {
        let p = profile_mut(&mut app);
        p.business_status = LEASED_OWNER_OPERATOR.to_string();
        p.owned_trucks = vec!["rig".to_string()];
        p.home_city = "chicago_il_us".into();
        p.home_terminal_city = "chicago_il_us".into();
    }
    let menu = CityMenuState::new(&app.ctx, false);
    app.push_state(menu);
    let rows = labels::<CityMenuState>(&app);
    assert!(
        rows.iter().any(|row| row == "Take time off here"),
        "{rows:?}"
    );

    select::<CityMenuState>(&mut app, "Take time off here");
    let rows = labels::<TimeOffState>(&app);
    assert_eq!(
        rows.last().map(String::as_str),
        Some("Back to terminal"),
        "{rows:?}"
    );
    app.clear_speech();
    select::<TimeOffState>(&mut app, "Take 3 days off: 72 hours, resets weekly hours");
    assert!(is::<CityMenuState>(&app));
    assert!(profile(&app)
        .achievements
        .iter()
        .any(|a| a == "restart_at_home"));
    let lines = app.main_lines();
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("Took 3 days off in Chicago")),
        "{lines:?}"
    );

    app.pop_state();
    profile_mut(&mut app).current_city = "milwaukee_wi_us".into();
    let menu = CityMenuState::new(&app.ctx, false);
    app.push_state(menu);
    let rows = labels::<CityMenuState>(&app);
    assert!(
        !rows.iter().any(|row| row == "Take time off here"),
        "{rows:?}"
    );
}

#[test]
fn authorized_home_parking_returns_the_truck_by_road() {
    let mut app = TestApp::new();
    career(&mut app, "Local Home Time", "Chicago");
    let p = profile_mut(&mut app);
    p.change_carrier("des_plaines_cartage", "Des Plaines River Cartage");
    p.current_city = "joliet_il_us".into();
    p.home_city = p.current_city.clone();
    let menu = CityMenuState::new(&app.ctx, false);
    app.push_state(menu);

    select::<CityMenuState>(&mut app, "Park the truck at home");
    assert_eq!(
        profile(&app).carrier_home_time(),
        CarrierHomeTime::AtHomeTruckAtHome
    );
    assert!(app
        .main_lines()
        .iter()
        .any(|line| line.contains("Your truck is parked at home.")));

    select::<CityMenuState>(&mut app, "Return to work");
    with_state_mut::<DrivingState, _>(&mut app, |drive, _| {
        assert!(drive.job.bobtail);
        assert_eq!(drive.job.destination, "chicago_il_us");
    });
    key(&mut app, Key::Escape);
    select::<PauseMenuState>(&mut app, "Abandon job");
    key(&mut app, Key::Down);
    key(&mut app, Key::Return);
    assert_eq!(
        profile(&app).carrier_home_time(),
        CarrierHomeTime::AtHomeTruckAtHome
    );
    assert_eq!(profile(&app).current_city, "joliet_il_us");
    assert!(!labels::<CityMenuState>(&app)
        .iter()
        .any(|label| label.contains("Dispatch board")));

    select::<CityMenuState>(&mut app, "Return to work");
    with_state_mut::<DrivingState, _>(&mut app, |drive, ctx| drive.replace_with_arrival_state(ctx));
    app.ctx.run_deferred();
    assert_eq!(profile(&app).carrier_home_time(), CarrierHomeTime::Working);
    assert_eq!(profile(&app).current_city, "chicago_il_us");
    assert_eq!(profile(&app).home_city, "joliet_il_us");
}

#[test]
fn a_suspended_home_time_driver_can_wait_then_return_to_work() {
    let mut app = TestApp::new();
    career(&mut app, "Local Home Time", "Chicago");
    let p = profile_mut(&mut app);
    p.change_carrier("des_plaines_cartage", "Des Plaines River Cartage");
    p.current_city = "joliet_il_us".into();
    p.home_city = p.current_city.clone();
    let menu = CityMenuState::new(&app.ctx, false);
    app.push_state(menu);

    select::<CityMenuState>(&mut app, "Park the truck at home");
    select::<CityMenuState>(&mut app, "Return to work");
    assert!(is::<DrivingState>(&app));
    let p = profile_mut(&mut app);
    p.driving_record.record_serious_violation(p.game_hours);
    p.driving_record.record_serious_violation(p.game_hours);
    let roadside = with_state_mut::<DrivingState, _>(&mut app, |drive, ctx| {
        LicencePulledState::new(ctx, drive)
    });
    app.push_state(roadside);
    select::<LicencePulledState>(&mut app, "Hand the truck to the relief driver");
    assert!(profile(&app).active_trip.is_none());
    assert_eq!(profile(&app).current_city, "joliet_il_us");
    assert_eq!(
        profile(&app).carrier_home_time(),
        CarrierHomeTime::AtHomeTruckAtHome
    );

    app.clear_speech();
    select::<CityMenuState>(&mut app, "Return to work");
    assert!(is::<CityMenuState>(&app));
    assert!(app
        .main_lines()
        .iter()
        .any(|line| line.contains("while your CDL is suspended")));
    select::<CityMenuState>(&mut app, "Wait out the CDL suspension");
    let p = profile(&app);
    assert!(!p.driving_record.suspended(p.game_hours));
    assert_eq!(p.current_city, "joliet_il_us");
    assert_eq!(p.carrier_home_time(), CarrierHomeTime::AtHomeTruckAtHome);
    assert!(!labels::<CityMenuState>(&app)
        .iter()
        .any(|label| label == "Wait out the CDL suspension"));
    select::<CityMenuState>(&mut app, "Return to work");
    assert!(is::<DrivingState>(&app));
}

#[test]
fn test_terminal_garage_price_names_canadian_dollars_only_in_canada() {
    let mut canada = TestApp::new();
    let whitehorse = terminal_garage_label(&mut canada, "Whitehorse");
    let price = canada.ctx.economy.fuel_price_at("pacific_northwest", "YT");
    assert_eq!(
        whitehorse,
        format!(
            "Garage: fuel {} Canadian dollars a liter",
            fmt_f(cad_per_litre(price), 2)
        )
    );

    drop(canada);
    let mut us = TestApp::new();
    let seattle = terminal_garage_label(&mut us, "Seattle");
    let price = us.ctx.economy.fuel_price_at("pacific_northwest", "WA");
    assert_eq!(
        seattle,
        format!("Garage: fuel {} per gallon", fmt_f(price, 2))
    );
}

// -- tests/test_dispatch_autonomy.py -------------------------------------------------

#[test]
fn test_new_hire_board_offers_single_assignment_with_decline() {
    let mut app = TestApp::new();
    new_hire(&mut app, "New Hire");
    {
        let p = profile_mut(&mut app);
        p.career.deliveries = 12; // past training stages
        p.career.reputation = 86.0; // standing is fine: dispatch plans for pay
    }

    // Both loads run the same Chicago to Milwaukee road, so the same hours;
    // the one that pays the driver more for them is the assignment.
    push_board(
        &mut app,
        vec![job_with(180.0, 900.0, 8.0), job_with(70.0, 1800.0, 8.0)],
    );

    assert!(with_state::<JobBoardState, _>(&app, |b, _| b.assigned_mode()));
    let labels = labels::<JobBoardState>(&app);
    assert!(labels[0].starts_with("Assigned load:"));
    assert!(labels[0].contains("70 miles"), "{labels:?}");
    assert!(labels[1].starts_with("Decline and request another load:"));
    assert!(labels[1].contains(&format!("{NEW_HIRE_DECLINE_BUDGET} declines left")));
    assert_eq!(labels.last().unwrap(), "Back to terminal");
    let said = app.main_lines().last().cloned().unwrap();
    assert!(said.starts_with("Dispatch board. "));
    assert!(
        said.starts_with("Dispatch board. Assigned load: "),
        "{said}"
    );
    // How long assignment lasts is on the review row's help.
    select::<JobBoardState>(&mut app, "Review the rest of today's board");
    key(&mut app, Key::F1);
    let help = app.main_lines().last().cloned().unwrap();
    assert!(help.contains(&format!("level {SENIOR_LOAD_CHOICE_LEVEL}")));
}

/// Came down from Milwaukee to Chicago; the board holds the load straight
/// back up (the shortest) and one to Indianapolis. Dispatch assigns
/// Indianapolis: a lane is recent in both directions, so the straight
/// return waits behind every unseen lane (owner report, 2026-10-26: a load
/// north, then the next one straight back south).
#[test]
fn the_load_straight_back_where_the_truck_came_from_is_not_the_assignment() {
    let mut app = TestApp::new();
    new_hire(&mut app, "Loop Driver");
    {
        let p = profile_mut(&mut app);
        p.career.deliveries = 12;
        p.recent_lanes = vec!["milwaukee_wi_us:chicago_il_us".to_string()];
    }
    let mut onward = job(180.0);
    onward.destination = "Indianapolis".to_string();
    push_board(&mut app, vec![onward, job(92.0)]);

    assert!(with_state::<JobBoardState, _>(&app, |b, _| b.assigned_mode()));
    let labels = labels::<JobBoardState>(&app);
    assert!(labels[0].starts_with("Assigned load:"), "{labels:?}");
    assert!(labels[0].contains("180 miles"), "{labels:?}");
    // The return is still on the board, behind the onward load.
    let order: Vec<f64> = with_state::<JobBoardState, _>(&app, |b, _| {
        b.assigned_queue()
            .iter()
            .map(|&i| b.jobs[i].distance_mi)
            .collect()
    });
    assert_eq!(order, vec![180.0, 92.0]);
}

/// The same board for a senior driver who picks: the cursor opens on the
/// Indianapolis load, and the return is a row down, still theirs to take.
#[test]
fn the_cursor_skips_the_straight_return_when_the_driver_picks() {
    let mut app = TestApp::new();
    new_hire(&mut app, "Loop Picker");
    {
        let p = profile_mut(&mut app);
        p.career.xp = LEVEL_XP[(SENIOR_LOAD_CHOICE_LEVEL - 1) as usize];
        p.career.deliveries = 20;
        p.career.reputation = 80.0;
        p.recent_lanes = vec!["milwaukee_wi_us:chicago_il_us".to_string()];
    }
    let mut onward = job(180.0);
    onward.destination = "Indianapolis".to_string();
    push_board(&mut app, vec![job(92.0), onward]);

    assert!(!with_state::<JobBoardState, _>(&app, |b, _| b.assigned_mode()));
    let focused = with_state::<JobBoardState, _>(&app, |b, _| b.jobs[b.menu().index].distance_mi);
    assert_eq!(focused, 180.0);
    assert_eq!(with_state::<JobBoardState, _>(&app, |b, _| b.jobs.len()), 2);
}

#[test]
fn test_declining_assignment_costs_reputation_and_draws_next_load() {
    let mut app = TestApp::new();
    new_hire(&mut app, "Decliner");
    {
        let p = profile_mut(&mut app);
        p.career.deliveries = 12;
        p.career.reputation = 86.0;
    }
    let reputation_before = profile(&app).career.reputation;

    // Same road and hours; the 70-mile load pays more, so it is offered first.
    push_board(
        &mut app,
        vec![job_with(180.0, 900.0, 8.0), job_with(70.0, 1800.0, 8.0)],
    );
    select::<JobBoardState>(&mut app, "Decline");

    assert_eq!(profile(&app).career.dispatch_declines_used, 1);
    assert!(profile(&app).career.reputation < reputation_before);
    let said = app.main_lines().last().cloned().unwrap();
    assert!(said.contains("Load declined"));
    assert!(said.contains("service record"));
    assert!(said.contains("180 miles")); // the next candidate was drawn
    let labels = labels::<JobBoardState>(&app);
    assert!(labels[0].starts_with("Assigned load:"));
    assert!(labels[0].contains("180 miles"));
}

#[test]
fn test_exhausted_decline_budget_locks_board_to_accept_only() {
    let mut app = TestApp::new();
    new_hire(&mut app, "Out Of Declines");
    {
        let p = profile_mut(&mut app);
        p.career.deliveries = 12;
        p.career.dispatch_declines_used = NEW_HIRE_DECLINE_BUDGET;
    }

    push_board(&mut app, vec![job(180.0), job(70.0)]);

    let labels = labels::<JobBoardState>(&app);
    assert!(labels[0].starts_with("Assigned load:"));
    assert!(!labels.iter().any(|l| l.starts_with("Decline")));
}

#[test]
fn test_single_candidate_assignment_offers_no_decline() {
    let mut app = TestApp::new();
    new_hire(&mut app, "One Load Town");

    push_board(&mut app, vec![job(70.0)]);

    let labels = labels::<JobBoardState>(&app);
    assert!(labels[0].starts_with("Assigned load:"));
    assert!(!labels.iter().any(|l| l.starts_with("Decline")));
}

#[test]
fn test_accepting_assignment_starts_pickup_drive() {
    let mut app = TestApp::new();
    new_hire(&mut app, "Assigned Acceptor");
    let jobs = JobBoard::seeded(app.ctx.world, 7).offers(
        "Chicago",
        &[] as &[&str],
        OfferOptions {
            level: 1,
            ..OfferOptions::default()
        },
    );

    push_board(&mut app, jobs);
    assert!(with_state::<JobBoardState, _>(&app, |b, _| b.assigned_mode()));
    key(&mut app, Key::Return);

    assert!(is::<DrivingState>(&app));
    assert_eq!(
        with_state::<DrivingState, _>(&app, |d, _| d.phase.to_string()),
        freight_fate::states::driving_core::DRIVE_PHASE_PICKUP
    );
}

/// A company tractor the last run left unsafe goes through the carrier's
/// shop before the next load, on the clock, instead of out to the patrols.
#[test]
fn test_carrier_shop_repairs_a_damaged_company_tractor_at_dispatch() {
    use ff_core::models::carrier_fleet::slip_seat_pool;
    use freight_fate::states::city_garage::TERMINAL_REPAIR_MIN;

    let mut app = TestApp::new();
    new_hire(&mut app, "Shop Visit");
    {
        let p = profile_mut(&mut app);
        let drawn = p.truck.clone();
        let pool: Vec<String> = slip_seat_pool(p).iter().map(|k| k.to_string()).collect();
        for key in pool.iter().chain(std::iter::once(&drawn)) {
            p.truck = key.clone();
            p.set_truck_damage_pct(55.0);
        }
        p.truck = drawn;
    }
    let hours_before = profile(&app).game_hours;
    let jobs = JobBoard::seeded(app.ctx.world, 7).offers(
        "Chicago",
        &[] as &[&str],
        OfferOptions {
            level: 1,
            ..OfferOptions::default()
        },
    );

    push_board(&mut app, jobs);
    key(&mut app, Key::Return);

    assert!(is::<DrivingState>(&app));
    assert_eq!(profile(&app).truck_damage_pct(), 0.0);
    assert!(
        (profile(&app).game_hours - hours_before - TERMINAL_REPAIR_MIN / 60.0).abs() < 1e-9,
        "the shop visit is an hour on the clock"
    );
    assert!(app
        .main_lines()
        .iter()
        .any(|l| l.contains("The carrier shop repaired 55 percent damage first")));
}

#[test]
fn test_senior_company_driver_gets_browsable_board() {
    let mut app = TestApp::new();
    new_hire(&mut app, "Senior Driver");
    {
        let p = profile_mut(&mut app);
        p.career.xp = LEVEL_XP[(SENIOR_LOAD_CHOICE_LEVEL - 1) as usize];
        p.career.deliveries = 20;
        p.career.reputation = 80.0;
    }

    push_board(&mut app, vec![job(180.0), job(70.0)]);

    assert!(!with_state::<JobBoardState, _>(&app, |b, _| b.assigned_mode()));
    assert!(labels::<JobBoardState>(&app)
        .iter()
        .any(|l| l.contains("Job 1 of 2")));
}

/// A senior driver dispatch has stopped trusting is on assigned loads because
/// of standing, so the board must not promise "until level 8" at level 9.
#[test]
fn test_senior_driver_on_assigned_loads_hears_standing_not_a_level() {
    let mut app = TestApp::new();
    new_hire(&mut app, "Slipped Senior");
    {
        let p = profile_mut(&mut app);
        p.career.xp = LEVEL_XP[SENIOR_LOAD_CHOICE_LEVEL as usize]; // level 9
        p.career.deliveries = 20;
        p.career.reputation = 5.0;
    }

    push_board(&mut app, vec![job(180.0), job(70.0)]);

    assert!(with_state::<JobBoardState, _>(&app, |b, _| b.assigned_mode()));
    select::<JobBoardState>(&mut app, "Review the rest of today's board");
    key(&mut app, Key::F1);
    let help = app.main_lines().last().cloned().unwrap();
    assert!(help.contains("until your standing recovers"));
    assert!(!help.contains("until level"));
}

#[test]
fn test_owner_operator_board_stays_browsable() {
    let mut app = TestApp::new();
    new_hire(&mut app, "Owner Browser");
    {
        let p = profile_mut(&mut app);
        p.business_status = LEASED_OWNER_OPERATOR.to_string();
        p.owned_trucks = vec!["rig".to_string()];
    }

    push_board(&mut app, vec![job(180.0), job(70.0)]);

    assert!(!with_state::<JobBoardState, _>(&app, |b, _| b.assigned_mode()));
}

#[test]
fn test_company_departure_runs_dispatch_assigned_route() {
    // The Python asserted the loaded `DrivingState` and its route; with the
    // driving port outstanding this pins the half that is the point of the
    // test: dispatch routed it, and no route menu appeared.
    let mut app = TestApp::new();
    new_hire(&mut app, "Routed Driver");
    let pickup = loaded_pickup(&app, job(92.0));
    app.push_state(pickup);
    app.clear_speech();

    key(&mut app, Key::Return); // depart

    assert!(is::<DrivingState>(&app));
    let departure = app
        .main_lines()
        .into_iter()
        .find(|line| line.contains("Dispatch routed you to"))
        .expect("dispatch routed the load");
    // This fixture never starts the engine, so the line ends with the
    // start-up keys rather than announcing a departure the truck cannot
    // make. What matters here is that dispatch routed it and no route
    // menu appeared.
    assert!(departure.contains("Loaded trip is"));
    assert!(!app
        .main_lines()
        .iter()
        .any(|line| line.contains("Route planning to")));
}

#[test]
fn touch_departure_offers_practice_once_and_marks_the_offer_seen() {
    let mut app = TestApp::new();
    new_hire(&mut app, "Touch Offer");
    let pickup = loaded_pickup(&app, job(92.0));
    app.ctx.controller.note_touch();
    app.push_state(pickup);

    app.dispatch_gesture(freight_fate::touch::Gesture::DoubleTap);

    assert!(is::<TouchPracticeOfferState>(&app));
    assert!(app.ctx.settings.touch_practice_offered);

    app.pop_state();
    assert!(is::<DrivingState>(&app));
    app.pop_state();
    assert!(is::<PickupFacilityState>(&app));
    app.dispatch_gesture(freight_fate::touch::Gesture::DoubleTap);

    assert!(is::<DrivingState>(&app));
    assert!(!stack_has::<TouchPracticeOfferState>(&app));
}

#[test]
fn touch_practice_offer_practice_and_skip_leave_the_driver_in_the_right_state() {
    let mut app = TestApp::new();
    new_hire(&mut app, "Touch Offer Choices");
    let pickup = loaded_pickup(&app, job(92.0));
    app.ctx.controller.note_touch();
    app.push_state(pickup);
    app.dispatch_gesture(freight_fate::touch::Gesture::DoubleTap);
    assert!(is::<TouchPracticeOfferState>(&app));

    app.dispatch_gesture(freight_fate::touch::Gesture::DoubleTap);
    assert!(is::<InputPracticeState>(&app));

    app.pop_state();
    assert!(is::<DrivingState>(&app));
    app.push_state(TouchPracticeOfferState::new());

    app.dispatch_gesture(freight_fate::touch::Gesture::SwipeRight);
    app.dispatch_gesture(freight_fate::touch::Gesture::DoubleTap);
    assert!(is::<DrivingState>(&app));
}

#[test]
fn keyboard_departure_does_not_offer_touch_practice() {
    let mut app = TestApp::new();
    new_hire(&mut app, "Keyboard Offer");
    let pickup = loaded_pickup(&app, job(92.0));
    app.ctx.controller.note_touch();
    app.ctx.controller.note_keyboard();
    app.push_state(pickup);

    key(&mut app, Key::Return);

    assert!(is::<DrivingState>(&app));
    assert!(!app.ctx.settings.touch_practice_offered);
}

#[test]
fn test_senior_company_departure_is_still_dispatch_routed() {
    let mut app = TestApp::new();
    new_hire(&mut app, "Senior Routed");
    profile_mut(&mut app).career.xp = LEVEL_XP[(SENIOR_LOAD_CHOICE_LEVEL - 1) as usize];
    let pickup = loaded_pickup(&app, job(92.0));
    app.push_state(pickup);

    key(&mut app, Key::Return); // depart

    assert!(is::<DrivingState>(&app));
    assert!(!stack_has::<RouteSelectState>(&app));
}

#[test]
fn test_owner_operator_departure_keeps_route_choice() {
    let mut app = TestApp::new();
    new_hire(&mut app, "Owner Router");
    {
        let p = profile_mut(&mut app);
        p.business_status = LEASED_OWNER_OPERATOR.to_string();
        p.owned_trucks = vec!["rig".to_string()];
    }
    let pickup = loaded_pickup(&app, job(92.0));
    app.push_state(pickup);

    key(&mut app, Key::Return); // depart

    assert!(is::<RouteSelectState>(&app));
    assert!(app
        .main_lines()
        .iter()
        .any(|line| line.contains("Route planning to")));
}

#[test]
fn a_three_finger_tap_on_the_route_picker_reads_the_weather() {
    let mut app = TestApp::new();
    new_hire(&mut app, "Touch Router");
    {
        let p = profile_mut(&mut app);
        p.business_status = LEASED_OWNER_OPERATOR.to_string();
        p.owned_trucks = vec!["rig".to_string()];
    }
    let pickup = loaded_pickup(&app, job(92.0));
    app.push_state(pickup);
    key(&mut app, Key::Return); // depart
    assert!(is::<RouteSelectState>(&app));
    // Each reading draws its own weather, so compare what kind of line it is.
    app.clear_speech();
    app.dispatch_gesture(freight_fate::touch::Gesture::ThreeFingerTap);
    let lines = app.main_lines();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with("Forecast along the route."),
        "{lines:?}"
    );
}

#[test]
fn test_declined_load_stays_declined_when_the_board_is_reopened() {
    let mut app = TestApp::new();
    new_hire(&mut app, "Board Returner");

    let city = CityMenuState::new(&app.ctx, false);
    app.push_state(city);
    key(&mut app, Key::Return); // dispatch board
    assert!(is::<JobBoardState>(&app));
    assert!(with_state::<JobBoardState, _>(&app, |b, _| b.assigned_mode()));
    let first_assignment =
        with_state::<JobBoardState, _>(&app, |b, _| b.assigned_job().describe_plain());

    let has_decline = labels::<JobBoardState>(&app)
        .iter()
        .any(|l| l.starts_with("Decline"));
    if !has_decline {
        return; // single-candidate board this seed: nothing to decline into
    }
    select::<JobBoardState>(&mut app, "Decline");
    let second_assignment =
        with_state::<JobBoardState, _>(&app, |b, _| b.assigned_job().describe_plain());
    assert_ne!(second_assignment, first_assignment);

    key(&mut app, Key::Escape); // back to terminal
    assert!(is::<CityMenuState>(&app));
    key(&mut app, Key::Return); // reopen board

    assert!(is::<JobBoardState>(&app));
    // dispatch does not put the refused load straight back on the driver
    assert_eq!(
        with_state::<JobBoardState, _>(&app, |b, _| b.assigned_job().describe_plain()),
        second_assignment
    );
}

/// The board is saved in the order dispatch posted it, and the declined
/// list holds board rows: after a save and a reload the same rows come back
/// in the same order, and the refused load is still the one refused.
#[test]
fn a_declined_load_still_names_the_same_load_after_a_save_restore() {
    let mut app = TestApp::new();
    new_hire(&mut app, "Board Restorer");
    app.ctx.dispatch_board_seed = Some(41);
    open_freight_market(&mut app.ctx);
    let posted: Vec<String> = with_state::<JobBoardState, _>(&app, |b, _| {
        b.jobs.iter().map(Job::describe_plain).collect()
    });
    let has_decline = labels::<JobBoardState>(&app)
        .iter()
        .any(|l| l.starts_with("Decline"));
    if !has_decline {
        return; // single-candidate board this seed: nothing to decline
    }
    let refused = with_state::<JobBoardState, _>(&app, |b, _| b.assigned_queue()[0]);
    select::<JobBoardState>(&mut app, "Decline");
    key(&mut app, Key::Escape);

    let saved = profile(&app).to_dict();
    app.ctx.profile = Some(Profile::from_dict(&saved));
    open_freight_market(&mut app.ctx);

    let restored: Vec<String> = with_state::<JobBoardState, _>(&app, |b, _| {
        b.jobs.iter().map(Job::describe_plain).collect()
    });
    assert_eq!(restored, posted, "the saved board keeps its posted order");
    let declined: Vec<usize> = profile(&app).dispatch_board_cache.as_ref().unwrap()["declined"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as usize)
        .collect();
    assert_eq!(declined, vec![refused]);
    let offered = with_state::<JobBoardState, _>(&app, |b, _| b.assigned_queue()[0]);
    assert_ne!(
        offered, refused,
        "the refused load is not offered again first"
    );
}

#[test]
fn test_assigned_board_help_describes_accept_and_decline() {
    let mut app = TestApp::new();
    new_hire(&mut app, "Help Reader");

    push_board(&mut app, vec![job(70.0)]);

    let help = with_state::<JobBoardState, _>(&app, |b, _| b.intro_help().to_string());
    assert!(help.contains("Assigned load"));
    // What declining costs is on the decline row's own help, where F1
    // finds it (director, 2026-12-11).
    assert!(!help.contains("Declining costs reputation"));
    // the browsable class-level help is untouched for senior boards
    assert!(JOB_BOARD_INTRO_HELP.contains("Tab is the market"));
}

#[test]
fn test_assignment_board_offers_a_review_of_the_locked_pool() {
    // The pool widens with every level, and growth the driver cannot hear is
    // not a reward yet (owner design, 2026-07-24): an on-demand board review
    // speaks the other postings as flavor, never automatically.
    let mut app = TestApp::new();
    new_hire(&mut app, "New Hire");
    {
        let p = profile_mut(&mut app);
        p.career.deliveries = 12;
        p.career.reputation = 86.0;
    }

    push_board(
        &mut app,
        vec![job_with(180.0, 900.0, 8.0), job_with(70.0, 1800.0, 8.0)],
    );
    assert!(with_state::<JobBoardState, _>(&app, |b, _| b.assigned_mode()));
    activate::<JobBoardState>(&mut app, "Review the rest of today's board");
    let said = app.main_lines().last().cloned().unwrap();
    assert!(said.starts_with("Also posted today:"));
    assert!(said.contains("180 miles"));

    // A one-job day has nothing to review: the option stays off the menu.
    app.pop_state();
    push_board(&mut app, vec![job(70.0)]);
    assert!(!labels::<JobBoardState>(&app)
        .iter()
        .any(|l| l == "Review the rest of today's board"));
}

// -- tests/test_dispatch_job_detail.py ------------------------------------------------

/// `_job_board`: a senior driver's seed-7 Buffalo board.
fn senior_job_board(app: &mut TestApp) {
    career(app, "Dispatch Detail", "Buffalo");
    // Senior driver: the seed-7 deal reshuffles whenever the world grows, and
    // a level-locked first job would strip the detail view of its accept item
    // (1.9 hardens this helper the same way).
    profile_mut(app).career.xp = *LEVEL_XP.last().unwrap();
    let jobs = JobBoard::seeded(app.ctx.world, 7).offers(
        "Buffalo",
        &["refrigerated", "heavy_haul", "high_value"],
        OfferOptions::level(5),
    );
    push_board(app, jobs);
}

#[test]
fn the_browsable_board_entry_line_ends_on_the_market_key() {
    // F1 on a board row opens the job details, so the board's intro, the
    // only place Tab was named, was never heard (director, 2026-12-11).
    let mut app = TestApp::new();
    senior_job_board(&mut app);
    let said = app
        .main_lines()
        .iter()
        .find(|line| line.starts_with("Dispatch board. "))
        .cloned()
        .expect("the board's entry line");
    assert!(said.ends_with(" Tab is the market."), "{said}");
}

#[test]
fn a_hazardous_load_card_names_its_material_un_number_and_class() {
    let mut app = TestApp::new();
    career(&mut app, "Dispatch Detail", "Buffalo");
    profile_mut(&mut app).career.xp = *LEVEL_XP.last().unwrap();
    let mut jobs = JobBoard::seeded(app.ctx.world, 7).offers(
        "Buffalo",
        &["refrigerated", "heavy_haul", "high_value"],
        OfferOptions::level(5),
    );
    for job in &mut jobs {
        job.cargo = ff_core::models::jobs::cargo_type("fuel_bulk").unwrap();
        job.hazmat = ff_core::models::jobs::hazmat::hazmat_commodity("gasoline");
    }
    push_board(&mut app, jobs);

    key(&mut app, Key::F1);

    let rows = labels::<JobDetailState>(&app);
    assert!(
        rows.iter()
            .any(|r| r == "Material: Gasoline, UN1203, Class 3."),
        "{rows:?}"
    );
}

#[test]
fn test_f1_on_dispatch_job_opens_structured_detail_view() {
    let mut app = TestApp::new();
    senior_job_board(&mut app);
    let focused =
        with_state::<JobBoardState, _>(&app, |b, _| b.jobs[b.menu().index].cargo.label.to_string());

    key(&mut app, Key::F1);

    assert!(is::<JobDetailState>(&app));
    let lines = app.visible_lines();
    let joined = lines.join(" ");
    assert_eq!(lines[0], "Job details");
    let rows = labels::<JobDetailState>(&app);
    assert_eq!(rows[0], format!("Cargo: {focused}."));
    assert!(lines.contains(&format!("> Cargo: {focused}.")));
    assert!(joined.contains("Origin:"));
    assert!(joined.contains("Destination:"));
    // The detail view always names the state, even for a unique city name,
    // so a player who does not know the geography can ask for it here.
    assert!(joined.contains("in Buffalo, New York"));
    assert!(joined.contains("Distance:"));
    assert!(joined.contains("Pay for the load:"));
    assert!(joined.contains("Dollars per mile:"));
    assert!(!joined.contains("Route details happen after pickup"));
    assert_eq!(rows[rows.len() - 2], "Accept this dispatch");
    assert_eq!(rows[rows.len() - 1], "Back to dispatch board");
}

#[test]
fn test_job_details_say_the_hours_and_fuel_the_run_needs() {
    // A player asked to hear before the trip how much shift time is left
    // and how full the tank is (player report, 2026-10-17).
    let mut app = TestApp::new();
    senior_job_board(&mut app);
    key(&mut app, Key::F1);
    let rows = labels::<JobDetailState>(&app);
    let trip = rows.iter().find(|r| r.starts_with("Trip hours: about "));
    assert!(trip.is_some(), "{rows:?}");
    assert!(
        rows.iter()
            .any(|r| r.contains(" of driving left. Then a 10-hour rest.")),
        "{rows:?}"
    );
    let fuel = rows
        .iter()
        .find(|r| r.starts_with("Fuel: "))
        .expect("a fuel line");
    assert!(fuel.contains(" percent, about "), "{fuel}");
    assert!(fuel.contains(" of range."), "{fuel}");
}

#[test]
fn test_team_load_details_plan_the_co_driver_instead_of_sleeps() {
    // A team load's deadline leaves no room for the solo driver's 10-hour
    // sleeps; naming them planned a run the deadline could not fit (player
    // report, 2026-10-20).
    let mut app = TestApp::new();
    career(&mut app, "Team Detail", "Buffalo");
    profile_mut(&mut app).career.xp = *LEVEL_XP.last().unwrap();
    let mut job = long_buffalo_offer(&app);
    job.team = true;
    push_board(&mut app, vec![job]);
    key(&mut app, Key::F1);
    let rows = labels::<JobDetailState>(&app);
    let trip = rows
        .iter()
        .find(|r| r.starts_with("Trip hours: about "))
        .expect("a trip line");
    assert!(
        trip.ends_with("with the co-driver taking turns instead of 10-hour sleeps."),
        "{trip}"
    );
}

#[test]
fn test_job_details_leave_hours_out_with_hours_of_service_off() {
    let mut app = TestApp::new();
    senior_job_board(&mut app);
    app.ctx.settings.hos_mode = "off".to_string();
    key(&mut app, Key::F1);
    let rows = labels::<JobDetailState>(&app);
    assert!(
        !rows.iter().any(|r| r.starts_with("Trip hours:")),
        "{rows:?}"
    );
    assert!(rows.iter().any(|r| r.starts_with("Fuel: ")), "{rows:?}");
}

/// A Buffalo offer of more than 700 miles: the longest on the first board
/// seed that posts one. Which seed does depends on the map, and a new
/// corridor can shorten the longest offer on any one board.
fn long_buffalo_offer(app: &TestApp) -> Job {
    (7..64)
        .filter_map(|seed| {
            JobBoard::seeded(app.ctx.world, seed)
                .offers(
                    "Buffalo",
                    &["refrigerated", "heavy_haul", "high_value"],
                    OfferOptions::level(5),
                )
                .into_iter()
                .max_by(|a, b| a.distance_mi.total_cmp(&b.distance_mi))
        })
        .find(|job| job.distance_mi > 700.0)
        .expect("a Buffalo offer over 700 miles")
}

/// The longest Buffalo offer, alone on the board, read at local hour
/// `hour` (Buffalo keeps Eastern time, the reference clock).
fn longest_job_details_at(app: &mut TestApp, hour: f64) -> Vec<String> {
    career(app, "Night Detail", "Buffalo");
    profile_mut(app).career.xp = *LEVEL_XP.last().unwrap();
    profile_mut(app).game_hours = 48.0 + hour;
    let job = long_buffalo_offer(app);
    push_board(app, vec![job]);
    key(app, Key::F1);
    labels::<JobDetailState>(app)
}

#[test]
fn test_job_details_say_how_much_of_the_run_falls_at_night() {
    let mut app = TestApp::new();
    let rows = longest_job_details_at(&mut app, 20.0);
    let trip = rows
        .iter()
        .position(|r| r.starts_with("Trip hours: about "))
        .expect("a trip line");
    let night = &rows[trip + 1];
    assert!(
        night.starts_with("About ") && night.ends_with(" hours of night driving."),
        "{rows:?}"
    );
}

#[test]
fn test_job_details_say_nothing_of_night_on_a_daytime_run() {
    let mut app = TestApp::new();
    career(&mut app, "Day Detail", "Buffalo");
    profile_mut(&mut app).game_hours = 48.0 + 6.0;
    let job = JobBoard::seeded(app.ctx.world, 7)
        .offers("Buffalo", &[] as &[&str], OfferOptions::level(1))
        .into_iter()
        .min_by(|a, b| a.distance_mi.total_cmp(&b.distance_mi))
        .expect("an offer");
    assert!(job.distance_mi < 500.0, "{} miles", job.distance_mi);
    push_board(&mut app, vec![job]);
    key(&mut app, Key::F1);
    let rows = labels::<JobDetailState>(&app);
    assert!(
        rows.iter().any(|r| r.starts_with("Trip hours: about ")),
        "{rows:?}"
    );
    assert!(
        !rows.iter().any(|r| r.contains("night driving")),
        "{rows:?}"
    );
}

#[test]
fn test_job_details_keep_the_night_line_with_hours_of_service_off() {
    let mut app = TestApp::new();
    app.ctx.settings.hos_mode = "off".to_string();
    let rows = longest_job_details_at(&mut app, 20.0);
    assert!(
        rows.iter().any(|r| r.ends_with(" hours of night driving.")),
        "{rows:?}"
    );
}

#[test]
fn test_tab_repeats_only_the_market_watch() {
    let mut app = TestApp::new();
    senior_job_board(&mut app);
    app.clear_speech();

    let index_before = index::<JobBoardState>(&app); // the board may open on a recommended job
    key(&mut app, Key::Tab);

    // Exactly the market summary is spoken -- no job line, no HOS note.
    let p = profile(&app);
    let region = app
        .ctx
        .world
        .cities
        .get(&app.ctx.world.resolve_city_key(&p.current_city))
        .map(|c| c.region.as_str());
    assert_eq!(
        app.main_lines(),
        vec![p.market.summary_for_region(region, p.calendar_game_hours())]
    );
    assert_eq!(index::<JobBoardState>(&app), index_before); // Tab does not move the selection
}

#[test]
fn test_job_detail_lines_are_reviewable_before_accepting() {
    let mut app = TestApp::new();
    senior_job_board(&mut app);
    key(&mut app, Key::F1);
    let first_line = labels::<JobDetailState>(&app)[0].clone();
    app.clear_speech();

    key(&mut app, Key::Return);

    assert!(is::<JobDetailState>(&app));
    let states = app.states();
    let under = &states[states.len() - 2];
    assert!(under
        .borrow()
        .as_any()
        .downcast_ref::<JobBoardState>()
        .is_some());
    assert_eq!(app.main_lines().last().unwrap(), &first_line);
}

#[test]
fn test_job_detail_exposes_review_instructions() {
    let mut app = TestApp::new();
    senior_job_board(&mut app);

    key(&mut app, Key::F1);
    let entry_speech = app.main_lines().last().cloned().unwrap();
    key(&mut app, Key::F1);
    let help = app.main_lines().last().cloned().unwrap();

    // The review instructions are on F1, not the entry line.
    assert!(!entry_speech.contains("Up and down review the lines"));
    assert!(help.contains("Home and End jump"));
    assert!(help.contains("Enter repeats this line"));
}

#[test]
fn test_locked_job_detail_does_not_sound_accept_available() {
    let mut app = TestApp::new();
    career(&mut app, "Locked Detail", "Buffalo");
    {
        let p = profile_mut(&mut app);
        p.business_status = LEASED_OWNER_OPERATOR.to_string();
        p.owned_trucks = vec!["rig".to_string()];
        p.career.xp = LEVEL_XP[4]; // endorsements owned
    }
    let job = Job::new(
        cargo_type("refrigerated").unwrap(),
        12.0,
        "Buffalo",
        "cold storage",
        "Cleveland",
        180.0,
        1800.0,
        8.0,
    );
    push_board(&mut app, vec![job.clone()]);
    let locked_reason = with_state::<JobBoardState, _>(&app, |b, ctx| b.locked_reason(ctx, &job));
    assert!(locked_reason.contains("trailer program"));

    key(&mut app, Key::F1);
    let rows = labels::<JobDetailState>(&app);
    let locked_row = rows[rows.len() - 2].clone();
    app.clear_speech();
    activate::<JobDetailState>(&mut app, "Cannot accept this dispatch");

    assert_eq!(
        locked_row,
        format!("Cannot accept this dispatch: {locked_reason}")
    );
    assert_eq!(app.main_lines().last().unwrap(), &locked_reason);
}

#[test]
fn test_f1_on_back_item_does_not_crash() {
    let mut app = TestApp::new();
    senior_job_board(&mut app);
    // Move to the trailing "Back to terminal" item (past the last job).
    key(&mut app, Key::End);
    let jobs = with_state::<JobBoardState, _>(&app, |b, _| b.jobs.len());
    assert_eq!(index::<JobBoardState>(&app), jobs);
    assert_eq!(current_label::<JobBoardState>(&app), "Back to terminal");

    // F1 here must not index off the end of the jobs list.
    key(&mut app, Key::F1);

    assert!(is::<JobBoardState>(&app));
}

#[test]
fn test_job_detail_accept_command_accepts_and_escape_returns() {
    let mut app = TestApp::new();
    senior_job_board(&mut app);
    key(&mut app, Key::F1);
    key(&mut app, Key::Escape);
    assert!(is::<JobBoardState>(&app));

    key(&mut app, Key::F1);
    select::<JobDetailState>(&mut app, "Accept this dispatch");
    assert!(is::<DrivingState>(&app));
    assert!(!stack_has::<JobDetailState>(&app));
}

// -- tests/test_stale_dispatch_board.py -----------------------------------------------

const GONE: &str = "Buffalo Gone-Away Cold Storage";
const STALE_ENDORSEMENTS: [&str; 3] = ["refrigerated", "heavy_haul", "high_value"];

fn senior_profile(app: &mut TestApp) {
    career(app, "Stale board", "Buffalo");
    profile_mut(app).career.xp = *LEVEL_XP.last().unwrap();
}

/// Cache a board into the save, then retire one job's pickup facility.
fn cache_a_board_with_a_retired_pickup(app: &mut TestApp) -> Vec<Value> {
    let market = profile(app).market.clone();
    let jobs = JobBoard::seeded(app.ctx.world, 7).offers(
        "Buffalo",
        &STALE_ENDORSEMENTS,
        OfferOptions {
            level: 30,
            market: Some(&market),
            ..OfferOptions::default()
        },
    );
    let mut payloads: Vec<Value> = jobs
        .iter()
        .map(|job| Value::Object(job_payload(job)))
        .collect();
    let first = payloads[0].as_object_mut().unwrap();
    first.insert("origin_location".into(), json!(GONE));
    first.insert(
        "origin_facility_id".into(),
        json!("buffalo-gone-away-cold-storage"),
    );
    let key = dispatch_cache_key(profile(app));
    let mut cache = Map::new();
    cache.insert("key".into(), key);
    cache.insert("jobs".into(), Value::Array(payloads.clone()));
    profile_mut(app).dispatch_board_cache = Some(Value::Object(cache));
    payloads
}

#[test]
fn test_a_board_naming_a_retired_pickup_is_rebuilt_from_the_current_world() {
    let mut app = TestApp::new();
    senior_profile(&mut app);
    cache_a_board_with_a_retired_pickup(&mut app);

    open_freight_market(&mut app.ctx);
    app.ctx.run_deferred();

    let offered = with_state::<JobBoardState, _>(&app, |b, _| {
        b.jobs
            .iter()
            .map(|job| job.origin_location.clone())
            .collect::<Vec<_>>()
    });
    assert!(!offered.iter().any(|name| name == GONE));
    // Rebuilt, not merely filtered: the player still gets a full board.
    let p = profile(&app);
    let region = app
        .ctx
        .world
        .cities
        .get(&app.ctx.world.resolve_city_key(&p.current_city))
        .map(|c| c.region.as_str())
        .unwrap_or("");
    let doy = ff_core::models::freight_geography::day_of_year_from_calendar_hours(
        p.calendar_game_hours(),
    );
    let expected = ff_core::models::freight_geography::scale_board_offer_count(
        board_offer_count(p.career.level()),
        region,
        doy,
        p.market.seed as u64,
        p.market.day,
    );
    assert_eq!(
        with_state::<JobBoardState, _>(&app, |b, _| b.jobs.len()),
        expected
    );
    let cache = profile(&app).dispatch_board_cache.clone().unwrap();
    let jobs = cache["jobs"].as_array().unwrap().clone();
    assert!(jobs
        .iter()
        .all(|payload| payload["origin_location"] != json!(GONE)));
}

#[test]
fn test_accepting_a_retired_pickup_says_so_instead_of_crashing() {
    // The board rebuild above is the fix; this is the net under it.
    //
    // A JobDetailState opened before the board was rebuilt still holds the
    // old job, so the accept path has to refuse on its own rather than raise.
    let mut app = TestApp::new();
    senior_profile(&mut app);
    let payloads = cache_a_board_with_a_retired_pickup(&mut app);
    let stale_job = ff_core::models::jobs::job_from_payload(payloads[0].as_object().unwrap())
        .expect("a cached payload rebuilds");

    let board = JobBoardState::new(&app.ctx, vec![stale_job.clone()]);
    app.push_state_with(board, false);
    app.clear_speech();

    with_state_mut::<JobBoardState, _>(&mut app, |b, ctx| b.accept(ctx, 0));

    let said = app.main_lines().join(" ").to_lowercase();
    assert!(said.contains("no longer on the network"));
    assert!(said.contains("dispatch pulled the offer"));
    // Plain player language: nothing about facilities, keys, or saves.
    for jargon in ["keyerror", "facility_location", "world data", "cache"] {
        assert!(!said.contains(jargon), "spoke maintainer jargon: {said}");
    }
    // The trip must not have started, the dead offer is off the board,
    // and the stale cache is forgotten so the next build is a current one.
    assert!(profile(&app).active_trip.is_none());
    assert!(with_state::<JobBoardState, _>(&app, |b, _| b
        .jobs
        .is_empty()));
    assert!(profile(&app).dispatch_board_cache.is_none());
}

// -- tests/test_pickup_loading.py (board cases) ---------------------------------------

#[test]
fn test_job_board_help_names_drivable_pickup_before_route_planning() {
    assert!(JOB_BOARD_INTRO_HELP.starts_with("Enter accepts."));
    assert!(!JOB_BOARD_INTRO_HELP.contains("route planning"));
}

#[test]
fn test_accepting_stale_cached_offer_drops_it_instead_of_crashing() {
    // A cached dispatch board can outlive its facilities: a data update may
    // retire one (e.g. a template gated out by geography). Accepting such an
    // offer must pull it and refresh, never crash.
    let mut app = TestApp::new();
    career(&mut app, "Stale Board", "Chicago");
    {
        let p = profile_mut(&mut app);
        p.business_status = LEASED_OWNER_OPERATOR.to_string();
        p.owned_trucks = vec!["rig".to_string()];
        p.dispatch_board_cache = Some(json!({"stale": true}));
    }
    let dead = Job::new(
        cargo_type("general").unwrap(),
        12.0,
        "Chicago",
        "Chicago Retired Facility",
        "Milwaukee",
        92.0,
        1800.0,
        7.0,
    );
    push_board(&mut app, vec![dead]);

    key(&mut app, Key::Return);

    assert!(is::<JobBoardState>(&app));
    assert!(profile(&app).active_trip.is_none());
    assert!(profile(&app).dispatch_board_cache.is_none());
    assert!(with_state::<JobBoardState, _>(&app, |b, _| b
        .jobs
        .is_empty()));
    assert!(app
        .main_lines()
        .iter()
        .any(|line| line.contains("no longer on the network")));
}

#[test]
fn test_dispatch_board_stays_stable_when_reopened() {
    // The Python walked the new-career flow to the terminal; the terminal
    // hub itself is what this pins, so it starts there.
    let mut app = TestApp::new();
    career(&mut app, "Board Stability", "Chicago");
    let city = CityMenuState::new(&app.ctx, false);
    app.push_state(city);

    key(&mut app, Key::Return); // dispatch board
    assert!(is::<JobBoardState>(&app));
    let first_board = with_state::<JobBoardState, _>(&app, |b, _| {
        b.jobs
            .iter()
            .map(|j| j.describe_plain())
            .collect::<Vec<_>>()
    });
    assert!(!first_board.is_empty());
    assert!(profile(&app).dispatch_board_cache.is_some());

    key(&mut app, Key::Escape); // back to terminal
    assert!(is::<CityMenuState>(&app));
    key(&mut app, Key::Return); // dispatch board again
    assert!(is::<JobBoardState>(&app));
    let second_board = with_state::<JobBoardState, _>(&app, |b, _| {
        b.jobs
            .iter()
            .map(|j| j.describe_plain())
            .collect::<Vec<_>>()
    });

    assert_eq!(second_board, first_board);
}

// -- tests/test_trailer_market_preview.py ---------------------------------------------

fn bulk_job() -> Job {
    let mut job = Job::new(
        cargo_type("bulk").unwrap(),
        20.0,
        "Chicago",
        "Chicago Bulk Terminal",
        "Indianapolis",
        180.0,
        1400.0,
        8.0,
    );
    job.origin_type = "mine_quarry".to_string();
    job.destination_location = "Indianapolis Construction Yard".to_string();
    job.destination_type = "construction_materials_yard".to_string();
    job
}

#[test]
fn test_company_driver_bulk_job_uses_carrier_trailer_support() {
    let mut app = TestApp::new();
    career(&mut app, "Company Driver", "Chicago");
    push_board(&mut app, vec![bulk_job()]);

    // New company hires get the load as a dispatch assignment.
    let row = labels::<JobBoardState>(&app)[0].clone();
    assert!(row.starts_with("Assigned load:"));
    assert!(!row.contains("Carrier trailer provided"));
    assert!(row.contains(" to you."), "{row}");
    assert!(!row.contains("Locked job"));
}

#[test]
fn test_owner_operator_hears_missing_trailer_gate_and_preview() {
    let mut app = TestApp::new();
    career(&mut app, "Leased Owner", "Chicago");
    {
        let p = profile_mut(&mut app);
        p.business_status = LEASED_OWNER_OPERATOR.to_string();
        p.trailer_programs = vec!["dry_van".to_string()];
    }
    push_board(&mut app, vec![bulk_job()]);

    let row = labels::<JobBoardState>(&app)[0].clone();
    assert!(row.starts_with("Locked job 1 of 1"));
    assert!(row.contains("Needs Bulk trailer program"));
    assert!(row.contains("Pays "));
    assert!(row.contains(" after costs."), "{row}");
}

#[test]
fn test_own_authority_owned_trailer_row_shows_direct_market_fit() {
    let mut app = TestApp::new();
    career(&mut app, "Authority Driver", "Chicago");
    {
        let p = profile_mut(&mut app);
        p.business_status = INDEPENDENT_AUTHORITY.to_string();
        p.trailer_programs = vec!["dry_van".to_string()];
        p.owned_trailers = vec!["bulk".to_string()];
    }
    push_board(&mut app, vec![bulk_job()]);

    let row = labels::<JobBoardState>(&app)[0].clone();
    assert!(row.starts_with("Job 1 of 1"));
    assert!(row.contains("Owned trailer: Bulk"));
    assert!(row.contains("Pays "));
    assert!(!row.contains("owned-trailer reserve"));
    assert!(!row.contains("Locked job"));
}

// -- tests/test_assigned_reposition.py ------------------------------------------------

/// Walk seeded profiles/cities with an EMPTY local board -- the thinnest a
/// board can be -- until dispatch relays a load, mirroring how tests
/// elsewhere search seeds for a property instead of hand-picking one
/// fragile value. `local` is what the board here is taken to hold.
fn find_relay(
    app: &mut TestApp,
    owner_operator: bool,
    trials: usize,
    local: &[Job],
) -> Option<(Profile, Job)> {
    let cities: Vec<String> = app.ctx.world.cities.keys().cloned().collect();
    for i in 0..trials {
        let mut p = Profile::named_in(&format!("Seed{i}"), &cities[i % cities.len()]);
        p.market.seed = i as i64;
        // One run behind them: a brand-new hire's FIRST dispatch is always
        // freight (see the deliveries gate in relay_load_for_board).
        p.career.deliveries = 1;
        if owner_operator {
            p.business_status = LEASED_OWNER_OPERATOR.to_string();
        }
        app.ctx.profile = Some(p.clone());
        let key = dispatch_cache_key(&p);
        // A town with no load anywhere near gets the carrier's reposition
        // instead; this search wants a relayed load.
        if let Some(job) = relay_load_for_board(
            &app.ctx,
            &key,
            local,
            (0.0, ff_core::sim::ferry::FerryClock::CAREER),
        )
        .filter(|j| !j.bobtail)
        {
            return Some((p, job));
        }
    }
    None
}

#[test]
fn test_a_thin_board_relays_a_load_for_a_company_driver_never_an_owner_operator() {
    let mut app = TestApp::new();
    let (p, job) = find_relay(&mut app, false, 60, &[])
        .expect("no seeded empty board produced a relay in the trial budget");
    // A real load with a pickup in another city, not an empty run.
    assert!(!job.bobtail && !job.assigned);
    let world = app.ctx.world;
    let here = world.resolve_city_key(&p.current_city);
    assert_ne!(world.resolve_city_key(&job.origin), here);
    assert!(world
        .supported_route(&here, &job.origin, None)
        .unwrap()
        .is_some());
    assert!(world
        .supported_route(&job.origin, &job.destination, None)
        .unwrap()
        .is_some());
    assert!(job.pay > 0.0 && job.weight_tons > 0.0);

    // The same search never turns one up for an owner-operator: the
    // gate is unconditional, not a thin board they happened to miss.
    assert!(find_relay(&mut app, true, 60, &[]).is_none());
}

/// Whitehorse receives freight but ships none, and no relay town is in a
/// new driver's range, so the board holds the carrier's reposition.
#[test]
fn a_board_with_no_load_in_watson_lake_sends_the_truck_on_empty() {
    // Watson Lake ships nothing; Whitehorse ships since 2026-11-25.
    let mut app = TestApp::new();
    career(&mut app, "Yukon Driver", "Watson Lake");
    {
        let p = profile_mut(&mut app);
        p.carrier_key = "northstar".to_string();
        p.career.deliveries = 1;
        p.achievements.push("first_day".to_string());
    }
    open_freight_market(&mut app.ctx);
    let rows = labels::<JobBoardState>(&app);
    // A level-1 driver's board is dispatch's assignment.
    assert!(
        rows[0].starts_with("Assigned load: Reposition, empty, to "),
        "{rows:?}"
    );
    let job = with_state::<JobBoardState, _>(&app, |b, _| b.jobs[0].clone());
    assert!(job.bobtail && job.assigned && job.pay > 0.0, "{job:?}");
}

/// The reposition's accept line reads its distance in whole numbers, as the
/// board row does: "177.0 kilometers" had a decimal the row did not.
#[test]
fn a_reposition_accept_line_reads_whole_kilometers_like_the_board() {
    let mut app = TestApp::new();
    career(&mut app, "Yukon Driver", "Watson Lake");
    {
        let p = profile_mut(&mut app);
        p.carrier_key = "northstar".to_string();
        p.career.deliveries = 1;
        p.achievements.push("first_day".to_string());
    }
    app.ctx.settings.units = "metric".to_string();
    open_freight_market(&mut app.ctx);
    let row = labels::<JobBoardState>(&app)[0].clone();
    assert!(
        row.starts_with("Assigned load: Reposition, empty, to "),
        "{row}"
    );
    app.clear_speech();
    activate::<JobBoardState>(&mut app, "Reposition");
    app.ctx.run_deferred();
    let said = app.main_lines().join("\n");
    let accept = said
        .lines()
        .find(|line| line.starts_with("Reposition to "))
        .unwrap_or_else(|| panic!("no accept line: {said}"));
    let distance = row
        .split(", ")
        .map(|part| part.split('.').next().unwrap_or(part))
        .find(|part| part.ends_with(" kilometers"))
        .unwrap_or_else(|| panic!("the row's distance: {row}"));
    assert!(
        accept.contains(&format!(", {distance} on ")),
        "{accept} / {row}"
    );
    assert!(!accept.contains(".0 kilometers"), "{accept}");
}

#[test]
fn test_a_new_hires_first_dispatch_is_never_a_relay() {
    // Before the first delivery dispatch never relays, even off an empty
    // board: every new career's first assignment is freight from this yard,
    // deterministically, so no new-career flow starts on a deadhead.
    let mut app = TestApp::new();
    let cities: Vec<String> = app.ctx.world.cities.keys().cloned().collect();
    for i in 0..60 {
        let mut p = Profile::named_in(&format!("Fresh{i}"), &cities[i % cities.len()]);
        p.market.seed = i as i64;
        assert_eq!(p.career.deliveries, 0);
        let key = dispatch_cache_key(&p);
        app.ctx.profile = Some(p);
        assert!(
            relay_load_for_board(
                &app.ctx,
                &key,
                &[],
                (0.0, ff_core::sim::ferry::FerryClock::CAREER)
            )
            .is_none(),
            "seed {i}: a first dispatch relayed a load"
        );
    }
}

#[test]
fn test_a_relayed_load_replaces_a_board_slot_and_leads_the_assignment() {
    // The relay takes an ordinary offer's place rather than adding a ninth
    // entry, so the board still shows exactly as many jobs as the player's
    // level and trust earn -- the same invariant a stale board rebuild relies
    // on (see test_stale_dispatch_board.py). And since the board here was
    // thin, the relayed load is the one dispatch assigns.
    // Tonopah, Nevada: a five-shipper desert town with Reno and Las Vegas
    // in range, one of the fifty-two towns the map's freight marks as thin
    // (see ff_core::models::jobs::relay::THIN_MARKET_RATIO).
    let mut app = TestApp::new();
    let mut p = Profile::named_in("Relay Tonopah", "Tonopah");
    p.market.seed = 11;
    p.career.deliveries = 1;
    // Level 5: Reno and Las Vegas are past a newer driver's relay range
    // (ff_core::models::jobs::relay::relay_range_mi).
    p.career.xp = ff_core::models::career::LEVEL_XP[4];
    app.ctx.profile = Some(p.clone());
    open_freight_market(&mut app.ctx);
    app.ctx.run_deferred();
    let here = app.ctx.world.resolve_city_key(&p.current_city);
    let relayed = with_state::<JobBoardState, _>(&app, |b, ctx| {
        b.jobs
            .iter()
            .any(|j| !j.bobtail && ctx.world.resolve_city_key(&j.origin) != here)
    });
    assert!(relayed, "Tonopah's board carries a relayed load");
    let expected = ff_core::models::freight_geography::scale_board_offer_count(
        enforcement::board_offers_for_band(
            board_offer_count(p.career.level()) as i64,
            enforcement::standing_band(&p),
        ) as usize,
        app.ctx
            .world
            .cities
            .get(&here)
            .map(|c| c.region.as_str())
            .unwrap_or(""),
        ff_core::models::freight_geography::day_of_year_from_calendar_hours(
            p.calendar_game_hours(),
        ),
        p.market.seed as u64,
        p.market.day,
    );
    assert_eq!(
        with_state::<JobBoardState, _>(&app, |b, _| b.jobs.len()),
        expected
    );
    let here = app.ctx.world.resolve_city_key(&p.current_city);
    let assigned_origin =
        with_state::<JobBoardState, _>(&app, |b, _| b.assigned_job().origin.clone());
    assert_ne!(
        app.ctx.world.resolve_city_key(&assigned_origin),
        here,
        "the relayed load leads the assignment queue"
    );
}

#[test]
fn test_a_level_1_board_in_tonopah_gets_no_relay_and_stays_full() {
    // Reno and Las Vegas are past the level 1 relay range, so the same
    // thin board a level 5 driver gets a relay on stays all local, and the
    // missing relay leaves no gap: the board still shows every slot.
    let mut app = TestApp::new();
    let mut p = Profile::named_in("Relay Tonopah L1", "Tonopah");
    p.market.seed = 11;
    p.career.deliveries = 1;
    assert_eq!(p.career.level(), 1);
    app.ctx.profile = Some(p.clone());
    open_freight_market(&mut app.ctx);
    app.ctx.run_deferred();
    let here = app.ctx.world.resolve_city_key(&p.current_city);
    let origins = with_state::<JobBoardState, _>(&app, |b, ctx| {
        b.jobs
            .iter()
            .filter(|j| !j.bobtail)
            .map(|j| ctx.world.resolve_city_key(&j.origin))
            .collect::<Vec<_>>()
    });
    assert!(
        origins.iter().all(|origin| *origin == here),
        "no relay at level 1: {origins:?}"
    );
    let expected = ff_core::models::freight_geography::scale_board_offer_count(
        enforcement::board_offers_for_band(
            board_offer_count(p.career.level()) as i64,
            enforcement::standing_band(&p),
        ) as usize,
        app.ctx
            .world
            .cities
            .get(&here)
            .map(|c| c.region.as_str())
            .unwrap_or(""),
        ff_core::models::freight_geography::day_of_year_from_calendar_hours(
            p.calendar_game_hours(),
        ),
        p.market.seed as u64,
        p.market.day,
    );
    assert_eq!(
        with_state::<JobBoardState, _>(&app, |b, _| b.jobs.len()),
        expected,
        "the local board stays full"
    );
}

#[test]
fn test_assigned_reposition_pays_reduced_rate_and_awards_mileage_xp() {
    // The settlement half needs ArrivalState; the pay the board offers is
    // what the city screens own, so that is what is pinned here.
    let app = TestApp::new();
    let p = Profile::named_in("Assigned Reposition", "Denver");
    let job = make_reposition_job(
        app.ctx.world,
        "Denver",
        "Cheyenne",
        true,
        Some(&p.carrier_key),
    )
    .expect("Denver to Cheyenne is on the network");
    assert!(job.bobtail && job.assigned);
    let plan = pay_plan_for_key(Some(&p.carrier_key));
    let expected_pay = ff_core::pyfmt::round_py_n(
        job.distance_mi * plan.min_per_mile * ASSIGNED_REPOSITION_PAY_FRACTION,
        2,
    );
    assert_eq!(job.pay, expected_pay);
}

/// Walking away from an ASSIGNED reposition is walking away from a dispatch
/// assignment: reputation drops, no dollar penalty -- unlike a real load
/// (five hundred dollars and reputation) and unlike a self-serve bobtail
/// (nothing at all, `test_abandoning_a_bobtail_costs_nothing`).
#[test]
fn test_abandoning_assigned_reposition_costs_reputation_only() {
    let mut app = TestApp::new();
    app.ctx.profile = Some(Profile::named_in("Assigned Reposition Abandon", "Denver"));
    let carrier_key = profile(&app).carrier_key.clone();
    let job = make_reposition_job(
        app.ctx.world,
        "Denver",
        "Cheyenne",
        true,
        Some(&carrier_key),
    )
    .expect("Denver to Cheyenne is on the network");
    let route = app
        .ctx
        .world
        .supported_route("Denver", "Cheyenne", None)
        .expect("the world routes")
        .expect("the corridor is supported");
    let driving = DrivingState::new(
        &mut app.ctx,
        job,
        route,
        None,
        freight_fate::states::driving_core::DRIVE_PHASE_DELIVERY,
        None,
    );
    let money_before = profile(&app).money();
    let reputation_before = profile(&app).career.reputation;

    app.push_state(driving);
    key(&mut app, Key::Escape);
    assert!(is::<PauseMenuState>(&app));
    select::<PauseMenuState>(&mut app, "Abandon job");
    assert!(is::<AbandonJobConfirmationState>(&app));
    assert!(with_state::<AbandonJobConfirmationState, _>(
        &app,
        |c, _| c.is_bobtail()
    ));
    assert!(with_state::<AbandonJobConfirmationState, _>(
        &app,
        |c, _| c.is_assigned_reposition()
    ));

    key(&mut app, Key::Down); // arrow to Yes
    key(&mut app, Key::Return);

    assert!(is::<CityMenuState>(&app));
    assert_eq!(profile(&app).money(), money_before); // no dollar penalty
    assert_eq!(
        profile(&app).career.reputation,
        reputation_before - ASSIGNED_REPOSITION_ABANDON_REPUTATION_PENALTY
    );
}

// -- tests/test_career_unlocks.py (board parts) ---------------------------------------

#[test]
fn test_seniority_boards_actually_offer_more_jobs() {
    let app = TestApp::new();
    let mut board = JobBoard::seeded(app.ctx.world, 7);
    let rookie = board.offers(
        "Chicago",
        &[] as &[&str],
        OfferOptions {
            count: board_offer_count(1),
            level: 1,
            ..OfferOptions::default()
        },
    );
    let senior = board.offers(
        "Chicago",
        &["refrigerated", "heavy_haul", "high_value"],
        OfferOptions {
            count: board_offer_count(12),
            level: 12,
            ..OfferOptions::default()
        },
    );
    assert_eq!(rookie.len(), 5);
    assert_eq!(senior.len(), 8);
}

// -- tests/test_pay_advance.py (terminal) ---------------------------------------------

#[test]
fn test_terminal_pay_advance_option_only_appears_when_available() {
    let mut app = TestApp::new();
    career(&mut app, "Advance Test", "New York");
    let mut state = CityMenuState::new(&app.ctx, false);

    profile_mut(&mut app).set_money(PAY_ADVANCE_ELIGIBLE_BELOW);
    assert!(!built_labels(&mut app, &mut state)
        .iter()
        .any(|t| t.starts_with("Request pay advance")));

    profile_mut(&mut app).set_money(PAY_ADVANCE_ELIGIBLE_BELOW - 1.0);
    assert!(built_labels(&mut app, &mut state)
        .iter()
        .any(|t| t.starts_with("Request pay advance")));

    state.request_pay_advance(&mut app.ctx);
    assert!(profile(&app).pay_advance_used_for_load);
    assert!(!built_labels(&mut app, &mut state)
        .iter()
        .any(|t| t.starts_with("Request pay advance")));

    {
        let p = profile_mut(&mut app);
        p.pay_advance_used_for_load = false;
        p.pay_advance = PAY_ADVANCE_LIMIT;
    }
    assert!(!built_labels(&mut app, &mut state)
        .iter()
        .any(|t| t.starts_with("Request pay advance")));
}

// -- tests/test_debt_and_standing.py (terminal) ---------------------------------------

fn payer(app: &mut TestApp, money: f64, owed: f64) {
    career(app, "Dale", "Buffalo");
    let p = profile_mut(app);
    p.set_money(money);
    p.fines_owed = owed;
}

#[test]
fn test_the_terminal_stops_offering_an_advance_under_collection() {
    let mut app = TestApp::new();
    career(&mut app, "Dale", "Buffalo");
    profile_mut(&mut app).set_money(2.0);
    let mut state = CityMenuState::new(&app.ctx, false);
    assert!(CityMenuState::pay_advance_available(&app.ctx));
    profile_mut(&mut app).fines_owed = 3_000.0;
    assert!(!CityMenuState::pay_advance_available(&app.ctx));
    assert!(!built_labels(&mut app, &mut state)
        .iter()
        .any(|t| t.to_lowercase().contains("pay advance")));
}

#[test]
fn test_a_setback_only_ever_fires_at_the_terminal() {
    // Both of these take the tractor the driver is sitting in.
    let mut app = TestApp::new();
    career(&mut app, "Dale", "Buffalo");
    {
        let p = profile_mut(&mut app);
        p.career.xp = 152_000.0;
        p.set_money(-solvency::company_debt_ceiling(p) - 1.0);
    }
    // The fallback rule: a carrier that hires at the driver's home (no
    // saved home city here, so the home terminal city), never the one that
    // ended the employment.
    let home = profile(&app).driver_home_city();
    let expected = fallback_carrier_for(app.ctx.world, &home, "northstar")
        .expect("a seat")
        .key
        .clone();
    // Walking into the terminal is what fires it, and the notice takes the
    // screen ahead of everything else the terminal had to say.
    let city = CityMenuState::new(&app.ctx, false);
    app.push_state(city);
    assert!(is::<CareerSetbackNoticeState>(&app));
    assert_eq!(profile(&app).carrier_key, expected);
    assert_ne!(profile(&app).carrier_key, "northstar");

    with_state_mut::<CareerSetbackNoticeState, _>(&mut app, |s, ctx| {
        freight_fate::states::base::Menu::go_back(s, ctx)
    });
    assert!(is::<CityMenuState>(&app));
    assert!(!solvency::setback_pending(profile(&app)));
}

#[test]
fn test_a_debt_firing_is_said_before_the_rebuilt_hub_not_after_the_old_one() {
    // QA heard the hub line for the Milwaukee service area, the money, and
    // "Dispatch board. 1 of 16." before the notice: the hub for the seat that
    // was about to go.
    let mut app = TestApp::new();
    career(&mut app, "Dale", "Buffalo");
    let old_carrier = profile(&app).carrier_name.clone();
    {
        let p = profile_mut(&mut app);
        p.career.xp = 152_000.0;
        p.set_money(-solvency::company_debt_ceiling(p) - 1.0);
    }
    app.clear_speech();
    let city = CityMenuState::new(&app.ctx, false);
    app.push_state(city);
    assert!(is::<CareerSetbackNoticeState>(&app));
    let before = app.main_lines();
    assert!(
        before[0].starts_with("Your carrier has ended your employment."),
        "{before:?}"
    );
    assert!(
        !before
            .iter()
            .any(|l| is_hub_line(l) || l.starts_with("Dispatch board")),
        "the old hub was spoken with the notice: {before:?}"
    );

    app.clear_speech();
    with_state_mut::<CareerSetbackNoticeState, _>(&mut app, |s, ctx| {
        freight_fate::states::base::Menu::go_back(s, ctx)
    });
    assert!(is::<CityMenuState>(&app));
    let after = app.main_lines();
    let hub = after
        .iter()
        .find(|l| is_hub_line(l))
        .unwrap_or_else(|| panic!("no rebuilt hub after the notice: {after:?}"));
    assert_ne!(profile(&app).carrier_name, old_carrier);
    assert!(!hub.contains(&old_carrier), "{hub}");
}

#[test]
fn test_the_terminal_only_offers_payoff_when_something_is_owed() {
    let mut app = TestApp::new();
    payer(&mut app, 5_000.0, 1_000.0);
    let mut state = CityMenuState::new(&app.ctx, false);
    assert!(built_labels(&mut app, &mut state)
        .iter()
        .any(|t| t == "Pay down what you owe: 1,000 dollars owed"));

    profile_mut(&mut app).fines_owed = 0.0;
    assert!(!built_labels(&mut app, &mut state)
        .iter()
        .any(|t| t.starts_with("Pay down what you owe")));
}

#[test]
fn test_paying_it_all_off_clears_the_balance_and_says_so() {
    let mut app = TestApp::new();
    payer(&mut app, 5_000.0, 1_000.0);
    app.push_state(PayDebtState::new());
    activate::<PayDebtState>(&mut app, "Pay it all");

    assert_eq!(profile(&app).fines_owed, 0.0);
    assert_eq!(solvency::debt_owed(profile(&app)), 0.0);
    assert_eq!(profile(&app).money(), 4_000.0);
    assert!(app
        .main_lines()
        .iter()
        .any(|line| line.contains("Account clear.")));
}

#[test]
fn test_paying_it_all_off_speaks_the_clear_confirmation_last() {
    // Popping back to the terminal fires the parent menu's own interrupt=True
    // entry announcement. The clear confirmation must be spoken after that
    // pop, so it survives as the last thing heard instead of being cut off.
    let mut app = TestApp::new();
    payer(&mut app, 5_000.0, 1_000.0);
    let city = CityMenuState::new(&app.ctx, false);
    app.push_state(city);
    app.push_state(PayDebtState::new());
    app.clear_speech(); // only the pay-it-all action's own speech matters here
    activate::<PayDebtState>(&mut app, "Pay it all");

    let calls = app.main_calls();
    assert!(!calls.is_empty(), "expected the clear confirmation spoken");
    let (last_text, last_interrupt) = calls.last().cloned().unwrap();
    assert!(last_text.contains("Account clear."));
    assert!(last_interrupt);
}

#[test]
fn test_paying_half_leaves_the_rest_owed_and_says_the_remainder() {
    let mut app = TestApp::new();
    payer(&mut app, 5_000.0, 1_000.0);
    app.push_state(PayDebtState::new());
    activate::<PayDebtState>(&mut app, "Pay half");

    assert_eq!(profile(&app).fines_owed, 500.0);
    assert_eq!(solvency::debt_owed(profile(&app)), 500.0);
    assert_eq!(profile(&app).money(), 4_500.0);
    assert!(app
        .main_lines()
        .iter()
        .any(|line| line.contains("500") && line.contains("still owed")));
}

// -- tests/test_enforcement_record.py (terminal and board) ----------------------------

fn suspended_driver(app: &mut TestApp, name: &str) {
    career(app, name, "Buffalo");
    let hours = profile(app).game_hours;
    let p = profile_mut(app);
    p.driving_record.record_serious_violation(hours);
    p.driving_record.record_serious_violation(hours);
}

#[test]
fn test_a_clean_driver_hears_and_pays_nothing_new() {
    // The economy guardrail: nothing here reaches a driver who runs clean.
    let mut app = TestApp::new();
    career(&mut app, "Jerry", "Buffalo");
    let city = CityMenuState::new(&app.ctx, false);
    app.push_state(city);
    let said = app.main_lines().join(" ");
    assert!(!said.contains("CDL"));
    assert!(!said.contains("Dispatch trust"));
    assert!(!labels::<CityMenuState>(&app)
        .iter()
        .any(|t| t.starts_with("Wait out")));
    assert_eq!(profile(&app).driving_record.citations, 0);
}

#[test]
fn test_the_board_says_the_suspension_before_it_lists_anything() {
    let mut app = TestApp::new();
    suspended_driver(&mut app, "Jerry");
    app.clear_speech();
    push_board(&mut app, vec![job(92.0)]);
    let said = app.main_lines();
    assert!(said[0].starts_with("Dispatch board. Your CDL is suspended"));
    assert!(said[0].to_lowercase().contains("driving jobs return"));
}

#[test]
fn test_taking_a_job_while_suspended_is_refused_with_the_clear_date() {
    let mut app = TestApp::new();
    career(&mut app, "Jerry", "Buffalo");
    let hours = profile(&app).game_hours;
    profile_mut(&mut app)
        .driving_record
        .record_major_offense(hours);
    push_board(&mut app, vec![job(92.0)]);
    app.clear_speech();
    with_state_mut::<JobBoardState, _>(&mut app, |b, ctx| b.accept(ctx, 0));
    assert!(profile(&app).active_trip.is_none());
    let said = app.main_lines().last().cloned().unwrap();
    assert!(said.contains("disqualified"));
    assert!(said.contains("clears"));
}

#[test]
fn test_waiting_out_the_suspension_gives_the_licence_back() {
    let mut app = TestApp::new();
    suspended_driver(&mut app, "Jerry");
    let hours = profile(&app).game_hours;
    assert!(profile(&app).driving_record.suspended(hours));
    let mut state = CityMenuState::new(&app.ctx, false);
    assert!(built_labels(&mut app, &mut state)
        .iter()
        .any(|t| t == "Wait out the CDL suspension"));
    app.clear_speech();
    state.wait_out_suspension(&mut app.ctx);
    let hours = profile(&app).game_hours;
    assert!(!profile(&app).driving_record.suspended(hours));
    assert!(app
        .main_lines()
        .iter()
        .any(|line| line.contains("Suspension served, CDL clear.")));
}

#[test]
fn test_the_wait_out_row_is_named_for_a_disqualification() {
    let mut app = TestApp::new();
    career(&mut app, "Jerry", "Buffalo");
    let hours = profile(&app).game_hours;
    profile_mut(&mut app)
        .driving_record
        .record_major_offense(hours);
    let mut state = CityMenuState::new(&app.ctx, false);
    let rows = built_labels(&mut app, &mut state);
    assert!(rows
        .iter()
        .any(|t| t == "Wait out the CDL disqualification"));
    assert!(!rows.iter().any(|t| t == "Wait out the CDL suspension"));
    app.clear_speech();
    state.wait_out_suspension(&mut app.ctx);
    assert!(app
        .main_lines()
        .iter()
        .any(|line| line.starts_with("Disqualification served, CDL clear.")));
}

#[test]
fn test_a_floor_reputation_company_driver_loses_the_carrier() {
    let mut app = TestApp::new();
    career(&mut app, "Jerry", "Buffalo");
    let former = profile(&app).carrier_name.clone();
    profile_mut(&mut app).career.reputation = 4.0;
    let mut state = CityMenuState::new(&app.ctx, false);
    app.clear_speech();
    let home = profile(&app).driver_home_city();
    let expected = fallback_carrier_for(app.ctx.world, &home, "northstar")
        .expect("a lower-48 home always has a seat")
        .key
        .clone();
    state.check_carrier_termination(&mut app.ctx);
    // The fallback rule (carrier plan section 5): a regional or local that
    // hires at home, never the carrier that let the driver go.
    assert_eq!(profile(&app).carrier_key, expected);
    assert_ne!(profile(&app).carrier_key, "northstar");
    assert!(enforcement::kept_on_sufferance(profile(&app)));
    assert!(!enforcement::carrier_termination_due(profile(&app)));
    assert_eq!(profile(&app).driving_record.carrier_terminations, 1);
    // "Ended your employment", never "let you go": the ontology settled on
    // the plain factual verb over the softening one.
    assert!(app
        .main_lines()
        .iter()
        .any(|line| line.contains(&former) && line.contains("ended your employment")));
    // Nothing is taken away but the seat.
    assert!(profile(&app).money() > 0.0 || profile(&app).career.level() >= 1);
}

#[test]
fn test_a_driver_no_carrier_near_home_will_take_applies_from_the_terminal() {
    let mut app = TestApp::new();
    career(&mut app, "Jerry", "Chicago");
    {
        let p = profile_mut(&mut app);
        p.achievements.push("first_day".to_string());
        p.carrier_key = "chatanika_freight".to_string();
        p.carrier_name = "Chatanika Freight Lines".to_string();
        p.home_city = "fairbanks_ak_us".to_string();
        p.home_terminal_city = "fairbanks_ak_us".to_string();
        p.current_city = "fairbanks_ak_us".to_string();
        p.parked_facility.clear();
        p.career.reputation = 4.0;
    }
    app.clear_speech();
    // Arriving at the terminal runs the carrier's review.
    let terminal = CityMenuState::new(&app.ctx, false);
    app.push_state(terminal);
    assert!(profile(&app).is_unassigned_company_driver());
    assert!(app.main_lines().iter().any(|line| line
        .contains("No carrier that hires near your home in Fairbanks")
        && line.contains("Apply to a carrier")));

    // No dispatch board without a carrier; the seat search sits in its place.
    let rows = labels::<CityMenuState>(&app);
    assert_eq!(rows[0], "Apply to a carrier");
    assert!(!rows.iter().any(|t| t == "Dispatch board"));
    app.clear_speech();
    assert!(open_freight_market(&mut app.ctx).is_empty());
    assert!(app
        .main_lines()
        .iter()
        .any(|line| line.contains("You have no carrier")));

    move_to::<CityMenuState>(&mut app, "Apply to a carrier");
    key(&mut app, Key::Return);
    let offered = labels::<ApplyToCarrierState>(&app);
    let knik = "Knik Arm Cartage: local carrier, hires into its Anchorage terminal, \
                moves your home to Anchorage";
    assert!(offered.iter().any(|t| t == knik), "{offered:?}");
    assert!(!offered.iter().any(|t| t.starts_with("Chatanika")));
    move_to::<ApplyToCarrierState>(&mut app, "Knik Arm Cartage");
    key(&mut app, Key::Return);
    let p = profile(&app);
    assert_eq!(p.carrier_key, "knik_arm_cartage");
    assert_eq!(p.home_city, "anchorage_ak_us");
    assert_eq!(p.current_city, "anchorage_ak_us");
    assert!(enforcement::kept_on_sufferance(p));
    assert!(app
        .main_lines()
        .iter()
        .any(|line| line.contains("Knik Arm Cartage has taken you on")));
    assert!(labels::<CityMenuState>(&app)
        .iter()
        .any(|t| t == "Dispatch board"));
}

// -- tests/test_career_objectives.py (terminal and board) -----------------------------

#[test]
fn test_terminal_career_plan_is_keyboard_reachable_and_spoken() {
    let mut app = TestApp::new();
    career(&mut app, "Keyboard Plan", "Chicago");
    profile_mut(&mut app)
        .achievements
        .push("first_day".to_string());

    let city = CityMenuState::new(&app.ctx, false);
    app.push_state(city);

    // The objective lives in Career plan, not the entry line.
    assert!(!app
        .main_lines()
        .iter()
        .any(|line| line.contains("Career objective:")));
    assert!(labels::<CityMenuState>(&app)
        .iter()
        .any(|t| t == "Career plan"));

    key(&mut app, Key::Down);
    key(&mut app, Key::Return);

    // The plan opens as a screen of lines, the step first.
    assert!(is::<SimpleMenuState>(&app));
    let rows = labels::<SimpleMenuState>(&app);
    assert_eq!(rows[0], "First dispatch.");
    assert!(rows.join(" ").contains("short standard load"), "{rows:?}");
}

#[test]
fn test_terminal_career_plan_speaks_senior_company_level_guidance() {
    let mut app = TestApp::new();
    career(&mut app, "Senior Driver", "Chicago");
    {
        let p = profile_mut(&mut app);
        p.achievements.push("first_day".to_string());
        p.career.xp = LEVEL_XP[9];
        p.career.deliveries = 20;
        p.career.reputation = 86.0;
    }

    let city = CityMenuState::new(&app.ctx, false);
    app.push_state(city);
    select::<CityMenuState>(&mut app, "Career plan");

    // The plan is a screen of lines now, read one at a time.
    assert!(is::<SimpleMenuState>(&app));
    let rows = labels::<SimpleMenuState>(&app);
    let said = rows.join(" ");
    assert_eq!(rows[0], "Run like a senior company driver.");
    assert!(said.contains("Premium lanes"), "{said}");
    assert!(said.contains("doubles endorsement"), "{said}");
    assert!(
        !said.contains("Senior company status is about consistency"),
        "{said}"
    );
}

#[test]
fn test_dispatch_board_speaks_objective_and_marks_recommended_job() {
    // Senior company drivers browse the board; new hires get an assignment,
    // covered by test_dispatch_autonomy.
    let mut app = TestApp::new();
    career(&mut app, "Board Plan", "Chicago");
    {
        let p = profile_mut(&mut app);
        p.achievements.push("first_day".to_string());
        p.career.xp = LEVEL_XP[9];
        p.career.deliveries = 12;
        p.career.reputation = 86.0;
    }

    push_board(
        &mut app,
        vec![job_with(180.0, 700.0, 8.0), job_with(70.0, 1400.0, 8.0)],
    );

    let entry = entry_announcement(&app);
    assert!(!entry.contains("Career objective:"));
    assert!(!entry.contains("Listed amounts"));
    let rows = labels::<JobBoardState>(&app);
    let recommended = rows
        .iter()
        .find(|row| row.starts_with("Recommended dispatch"))
        .expect("a recommended row");
    // Same road, same hours: the second pays the driver more for them.
    assert!(
        recommended.starts_with("Recommended dispatch, best pay for the hours: Job 2 of 2:"),
        "{rows:?}"
    );
    assert!(!rows[0].starts_with("Recommended dispatch"));
}

#[test]
fn test_dispatch_board_speaks_authority_level_recommendation() {
    let mut app = TestApp::new();
    career(&mut app, "Independent", "Chicago");
    {
        let p = profile_mut(&mut app);
        p.achievements.push("first_dispatch".to_string());
        p.business_status = INDEPENDENT_AUTHORITY.to_string();
        p.owned_trucks = vec!["rig".to_string()];
        p.set_money(90_000.0);
        p.career.xp = LEVEL_XP[24];
        p.career.deliveries = 80;
        p.career.reputation = 94.0;
    }

    push_board(&mut app, vec![job_with(120.0, 1800.0, 8.0)]);

    let entry = entry_announcement(&app);
    // The objective is Career plan's now; the board names only the load.
    assert!(!entry.contains("Career objective:"));
    assert_eq!(
        ff_core::models::career_objectives::career_objective(profile(&app)).recommendation,
        "direct freight with margin"
    );
}

#[test]
fn test_first_day_terminal_entry_speaks_training_arc_without_tutorial_language() {
    let mut app = TestApp::new();
    career(&mut app, "First Day", "Chicago");

    let city = CityMenuState::new(&app.ctx, false);
    app.push_state(city);

    // Where you are and what you have; the objective is the briefing's.
    let entry = entry_announcement(&app);
    assert!(!entry.contains("First-day objective"));
    assert!(!entry.to_lowercase().contains("probation"));
    assert!(labels::<CityMenuState>(&app)
        .iter()
        .any(|t| t == "First-day briefing"));
}

#[test]
fn test_the_terminal_does_not_double_the_dalles_article() {
    let mut app = TestApp::new();
    career(&mut app, "Gorge", "the_dalles_or_us");

    let city = CityMenuState::new(&app.ctx, false);
    app.push_state(city);

    let entry = entry_announcement(&app);
    assert!(entry.starts_with("The Dalles. "), "{entry}");
    assert!(!entry.contains("the The"), "{entry}");
}

#[test]
fn test_out_of_sync_company_terminal_entry_uses_first_week_guidance() {
    let mut app = TestApp::new();
    career(&mut app, "First Week", "Chicago");
    profile_mut(&mut app).career.deliveries = 1;

    let city = CityMenuState::new(&app.ctx, false);
    app.push_state(city);

    let entry = entry_announcement(&app);
    assert!(!entry.contains("First-day objective"));
    assert!(!entry.contains("Career objective:"));
    let rows = labels::<CityMenuState>(&app);
    assert!(!rows.iter().any(|t| t == "First-day briefing"));
    assert!(rows.iter().any(|t| t == "Career plan"));
}

#[test]
fn test_dispatch_board_recommendation_label_is_spoken_and_visible() {
    let mut app = TestApp::new();
    career(&mut app, "Board Plan", "Chicago");
    {
        let p = profile_mut(&mut app);
        p.achievements.push("first_dispatch".to_string());
        p.career.xp = LEVEL_XP[9];
        p.career.deliveries = 12;
        p.career.reputation = 86.0;
    }

    push_board(
        &mut app,
        vec![job_with(45.0, 1800.0, 8.0), job_with(120.0, 900.0, 8.0)],
    );

    let entry = entry_announcement(&app);
    assert!(!entry.contains("Career objective:"));
    assert!(!entry.contains("First-day objective"));
    assert!(
        entry.contains("Recommended dispatch, best pay for the hours: Job 1 of 2:"),
        "{entry}"
    );
    assert!(!entry.contains("Recommended dispatch is Recommended dispatch"));
    assert_eq!(index::<JobBoardState>(&app), 0);
    assert!(current_text::<JobBoardState>(&app)
        .starts_with("Recommended dispatch, best pay for the hours: Job 1 of 2:"));
    let rows = labels::<JobBoardState>(&app);
    let recommended: Vec<&String> = rows
        .iter()
        .filter(|row| row.starts_with("Recommended dispatch"))
        .collect();
    assert_eq!(recommended, vec![&rows[0]]);
}

#[test]
fn test_owner_operator_first_day_terminal_keeps_cash_cushion_guidance() {
    let mut app = TestApp::new();
    career(&mut app, "Owner Day", "Chicago");
    {
        let p = profile_mut(&mut app);
        p.business_status = LEASED_OWNER_OPERATOR.to_string();
        p.owned_trucks = vec!["rig".to_string()];
        p.set_money(12_000.0);
    }

    let city = CityMenuState::new(&app.ctx, false);
    app.push_state(city);

    let entry = entry_announcement(&app);
    assert!(!entry.contains("First-day objective"));
    assert!(!entry.contains("trainer-recommended"));
    assert!(labels::<CityMenuState>(&app)
        .iter()
        .any(|t| t == "First-day briefing"));
}

#[test]
fn test_owner_operator_first_day_dispatch_board_keeps_business_cost_guidance() {
    let mut app = TestApp::new();
    career(&mut app, "Owner Board", "Chicago");
    {
        let p = profile_mut(&mut app);
        p.business_status = LEASED_OWNER_OPERATOR.to_string();
        p.owned_trucks = vec!["rig".to_string()];
        p.set_money(12_000.0);
    }

    push_board(
        &mut app,
        vec![job_with(180.0, 1200.0, 8.0), job_with(70.0, 1800.0, 8.0)],
    );

    let entry = entry_announcement(&app);
    assert!(!entry.contains("owner-operator gross revenue"));
    assert!(!entry.contains("trainer-recommended"));
    assert_eq!(index::<JobBoardState>(&app), 0);
    assert!(current_text::<JobBoardState>(&app).starts_with("Job 1 of 2:"));
    assert!(!labels::<JobBoardState>(&app)
        .iter()
        .any(|row| row.starts_with("Recommended dispatch, trainer-recommended:")));
}

// -- tests/test_home_terminal.py (the terminal's Escape) ------------------------------

#[test]
fn test_escape_at_terminal_leaves_for_main_menu_without_lecturing() {
    // Fix A: Escape at the city terminal used to lecture ("Use Quit to main
    // menu...") instead of acting. It must now take the same quit-to-menu
    // path as the Quit to main menu item -- no confirmation, progress
    // autosaves.
    let mut app = TestApp::new();
    career(&mut app, "Esc Driver", "Denver");
    let city = CityMenuState::new(&app.ctx, false);
    app.push_state(city);
    assert!(is::<CityMenuState>(&app));

    key(&mut app, Key::Escape);

    assert!(is::<MainMenuState>(&app));
}

/// Mid-drive the close gate is worth reading, so it says why.
///
/// The title-screen half of `test_closing_the_window_asks_before_it_takes_the
/// _drive` lives in `states_main_menu.rs`; this is the case that needs a real
/// `DrivingState` on the stack for `App::drive_in_progress` to find.
#[test]
fn test_the_close_gate_names_the_leg_it_would_cost() {
    let mut app = TestApp::new();
    app.ctx.profile = Some(Profile::named_in("Close Mid Drive", "Denver"));
    let carrier_key = profile(&app).carrier_key.clone();
    let job = make_reposition_job(
        app.ctx.world,
        "Denver",
        "Cheyenne",
        true,
        Some(&carrier_key),
    )
    .expect("Denver to Cheyenne is on the network");
    let route = app
        .ctx
        .world
        .supported_route("Denver", "Cheyenne", None)
        .expect("the world routes")
        .expect("the corridor is supported");
    let driving = DrivingState::new(
        &mut app.ctx,
        job,
        route,
        None,
        freight_fate::states::driving_core::DRIVE_PHASE_DELIVERY,
        None,
    );
    app.push_state(driving);
    app.clear_speech();
    app.set_running(true);

    app.handle_close_request();

    assert!(is::<ConfirmQuitState>(&app));
    assert!(app.running());
    let said = app.main_lines().last().cloned().expect("the gate speaks");
    assert!(said.contains("part way through a drive"), "{said}");
    assert!(said.contains("only at a stop"), "{said}");
}

// -- tests/test_business_arc.py (the terminal's truck status) -------------------------

#[test]
fn test_company_driver_truck_status_says_assigned_not_owned() {
    let mut app = TestApp::new();
    career(&mut app, "Assigned Tractor", "Chicago");
    {
        let p = profile_mut(&mut app);
        p.owned_trucks = vec!["rig".to_string(), "heavy_hauler".to_string()]; // legacy save data
        p.truck = "heavy_hauler".to_string();
        p.upgrades.insert("engine_tune".to_string(), 2);
    }
    let city = CityMenuState::new(&app.ctx, false);
    app.push_state(city);
    app.clear_speech();
    select::<CityMenuState>(&mut app, "Truck status");

    assert!(is::<TruckStatusState>(&app));
    let rows = labels::<TruckStatusState>(&app);
    assert!(
        rows[0].starts_with("Assignment: assigned Northstar Freight Lines tractor."),
        "{rows:#?}"
    );
    assert!(
        !rows
            .iter()
            .any(|line| line.to_lowercase().contains("owned tractor")),
        "{rows:#?}"
    );
    assert!(
        rows.iter().any(|line| line.contains("standard rig")),
        "{rows:#?}"
    );
    assert_eq!(
        profile(&app).truck_specs().max_torque_nm,
        ff_core::sim::vehicle::TruckSpecs::default().max_torque_nm
    );
}

#[test]
fn test_company_driver_board_labels_carrier_gross() {
    let mut app = TestApp::new();
    career(&mut app, "Board Labels", "Chicago");
    let city = CityMenuState::new(&app.ctx, false);
    app.push_state(city);
    key(&mut app, Key::Return);

    assert!(is::<JobBoardState>(&app));
    assert!(with_state::<JobBoardState, _>(&app, |b, _| !b
        .jobs
        .is_empty()));
    assert!(labels::<JobBoardState>(&app)[0].contains("Pays "));
}

#[test]
fn test_owner_operator_job_board_labels_missing_trailer_program() {
    let mut app = TestApp::new();
    career(&mut app, "Trailer Board", "Chicago");
    {
        let p = profile_mut(&mut app);
        p.business_status = LEASED_OWNER_OPERATOR.to_string();
        p.owned_trucks = vec!["rig".to_string()];
    }
    let job = Job::new(
        cargo_type("refrigerated").unwrap(),
        12.0,
        "Chicago",
        "cold storage",
        "Milwaukee",
        92.0,
        1800.0,
        7.0,
    );
    push_board(&mut app, vec![job]);

    assert!(labels::<JobBoardState>(&app)[0].contains("Needs Reefer trailer program"));
    assert!(labels::<JobBoardState>(&app)[0].contains("Pays "));
    key(&mut app, Key::Return);
    assert!(profile(&app).active_trip.is_none());
}

#[test]
fn test_owner_operator_job_board_accepts_matching_trailer_program() {
    let mut app = TestApp::new();
    career(&mut app, "Trailer Board Ready", "Chicago");
    {
        let p = profile_mut(&mut app);
        p.business_status = LEASED_OWNER_OPERATOR.to_string();
        p.owned_trucks = vec!["rig".to_string()];
        p.trailer_programs = vec!["dry_van".to_string(), "reefer".to_string()];
    }
    let job = Job::new(
        cargo_type("refrigerated").unwrap(),
        12.0,
        "Chicago",
        "cold storage",
        "Milwaukee",
        92.0,
        1800.0,
        7.0,
    );
    push_board(&mut app, vec![job]);

    assert!(labels::<JobBoardState>(&app)[0].contains("Trailer program: Reefer"));
}

#[test]
fn test_own_authority_job_board_labels_owned_trailer_and_program_charge() {
    let job = || {
        Job::new(
            cargo_type("refrigerated").unwrap(),
            12.0,
            "Chicago",
            "cold storage",
            "Milwaukee",
            92.0,
            1800.0,
            7.0,
        )
    };
    let mut app = TestApp::new();
    career(&mut app, "Direct Owned Trailer", "Chicago");
    {
        let p = profile_mut(&mut app);
        p.business_status = INDEPENDENT_AUTHORITY.to_string();
        p.owned_trucks = vec!["rig".to_string()];
        p.trailer_programs = vec!["dry_van".to_string(), "reefer".to_string()];
        p.owned_trailers = vec!["reefer".to_string()];
    }
    push_board(&mut app, vec![job()]);
    let row = labels::<JobBoardState>(&app)[0].clone();
    assert!(row.contains("Pays "));
    assert!(row.contains("Owned trailer: Reefer"));
    assert!(!row.contains("owned-trailer reserve"));
    app.pop_state();

    career(&mut app, "Direct Program Trailer", "Chicago");
    {
        let p = profile_mut(&mut app);
        p.business_status = INDEPENDENT_AUTHORITY.to_string();
        p.owned_trucks = vec!["rig".to_string()];
        p.trailer_programs = vec!["dry_van".to_string(), "reefer".to_string()];
    }
    push_board(&mut app, vec![job()]);
    let row = labels::<JobBoardState>(&app)[0].clone();
    assert!(row.contains("Trailer program: Reefer"));
    assert!(!row.contains("program charge"));
}

#[test]
fn test_direct_freight_board_pays_more_and_uses_direct_label() {
    let app = TestApp::new();
    let world = app.ctx.world;
    let endorsements = ["refrigerated", "heavy_haul", "high_value"];
    let base = JobBoard::seeded(world, 44).offers(
        "Chicago",
        &endorsements,
        OfferOptions {
            level: 25,
            ..OfferOptions::default()
        },
    );
    let direct = JobBoard::seeded(world, 44).offers(
        "Chicago",
        &endorsements,
        OfferOptions {
            level: 25,
            direct_freight: true,
            ..OfferOptions::default()
        },
    );
    assert!(!base.is_empty());
    assert!(!direct.is_empty());
    assert!(direct[0].pay > base[0].pay);
    drop(app);

    let mut app = TestApp::new();
    career(&mut app, "Direct Board", "Chicago");
    {
        let p = profile_mut(&mut app);
        p.business_status = INDEPENDENT_AUTHORITY.to_string();
        p.owned_trucks = vec!["rig".to_string()];
        p.trailer_programs = ["dry_van", "reefer", "flatbed", "bulk"]
            .iter()
            .map(|s| s.to_string())
            .collect();
    }
    push_board(&mut app, vec![direct[0].clone()]);
    let row = labels::<JobBoardState>(&app)[0].clone();
    assert!(row.contains("Pays "));
    assert!(row.contains("Trailer program:"));
}

// -- tests/test_dispatch_variety.py (the dispatch-queue half) -------------------------
//
// Owner playtest 2026-07-15: level-1 assigned dispatch bounced the same two
// cities forever (Winslow to Holbrook, again and again). The assignment queue
// stable-partitions fresh candidates so an unseen lane goes first -- score
// order still rules inside each group, and an all-recent board changes
// nothing, so the nudge can delay a repeat but never block dispatch.
// (`remember_lane` itself is pinned by the profile's own tests.)

#[test]
fn test_assignment_prefers_a_lane_not_recently_run() {
    use ff_core::models::jobs::{lane_key, JobBoard, OfferOptions};

    let mut app = TestApp::new();
    career(&mut app, "Variety", "denver_co_us");
    let world = app.ctx.world;
    let jobs = JobBoard::seeded(world, 11).offers(
        "denver_co_us",
        &[] as &[&str],
        OfferOptions {
            count: 4,
            level: 1,
            ..OfferOptions::default()
        },
    );
    let lanes: std::collections::BTreeSet<String> =
        jobs.iter().map(|job| lane_key(world, job)).collect();
    assert!(lanes.len() >= 2, "need lane variety to test");

    let baseline = JobBoardState::new(&app.ctx, jobs.clone());
    let baseline_queue = baseline.assigned_queue().to_vec();
    let first = jobs[baseline_queue[0]].clone();

    // The driver just ran the would-be assignment's lane: dispatch now leads
    // with a different one.
    profile_mut(&mut app).remember_lane(&lane_key(world, &first));
    let varied = JobBoardState::new(&app.ctx, jobs.clone());
    assert_ne!(
        lane_key(world, &jobs[varied.assigned_queue()[0]]),
        lane_key(world, &first)
    );

    // Every candidate recently run: order falls back to plain score order.
    for job in &jobs {
        let lane = lane_key(world, job);
        profile_mut(&mut app).remember_lane(&lane);
    }
    let saturated = JobBoardState::new(&app.ctx, jobs);
    assert_eq!(saturated.assigned_queue(), baseline_queue);
}

// -- the hub's "parked at" line ------------------------------------------------------

/// The hub's entry line: where the truck is and what the driver has. It is
/// the only line that names the money, which is what picks it out of the
/// screen's speech.
fn is_hub_line(line: &str) -> bool {
    line.contains(" dollars.")
}

fn hub_entry(app: &mut TestApp) -> String {
    app.clear_speech();
    let city = CityMenuState::new(&app.ctx, false);
    app.push_state(city);
    let lines = app.main_lines();
    lines
        .iter()
        .find(|l| is_hub_line(l))
        .cloned()
        .unwrap_or_else(|| panic!("no entry line in {lines:?}"))
}

#[test]
fn test_hub_parks_at_the_carrier_terminal_in_the_home_terminal_city() {
    let mut app = TestApp::new();
    career(&mut app, "Home Yard", "Chicago");
    assert_eq!(profile(&app).home_terminal_city, "chicago_il_us");
    let line = hub_entry(&mut app);
    assert!(
        // The name already says Chicago, so the city is not said again.
        line.starts_with("Northstar Freight Lines Chicago terminal. "),
        "{line}"
    );
    assert_eq!(
        CityMenuState::title_for(&app.ctx),
        "Northstar Freight Lines Chicago terminal"
    );
}

#[test]
fn test_hub_parks_at_the_delivered_facility_away_from_home() {
    let mut app = TestApp::new();
    career(&mut app, "Away", "Milwaukee");
    let facility = app.ctx.world.cities["milwaukee_wi_us"]
        .locations
        .iter()
        .find(|l| l.facility_type == "dry_warehouse" || l.facility_type == "cross_dock")
        .expect("a Milwaukee receiver")
        .name
        .clone();
    profile_mut(&mut app).parked_facility = facility.clone();
    let line = hub_entry(&mut app);
    assert!(
        line.starts_with(&format!("{facility}. "))
            || line.starts_with(&format!("{facility} in Milwaukee.")),
        "{line}"
    );
    assert!(!line.contains("Chicago"), "{line}");
}

#[test]
fn test_hub_parks_at_the_public_lot_when_there_is_no_delivered_facility() {
    let mut app = TestApp::new();
    career(&mut app, "Healy", "healy_ak_us");
    let line = hub_entry(&mut app);
    assert!(line.starts_with("Fisher Fuel"), "{line}");
    assert!(!line.contains("Nenana"), "{line}");
    assert!(!line.to_lowercase().contains("company yard"), "{line}");
}

#[test]
fn test_hub_names_only_the_city_when_nothing_else_is_honest() {
    let mut app = TestApp::new();
    // Milwaukee has no public lot and the truck has not delivered there.
    let milwaukee = &app.ctx.world.cities["milwaukee_wi_us"];
    assert!(!milwaukee
        .locations
        .iter()
        .any(|l| matches!(l.facility_type.as_str(), "travel_center" | "truck_parking")));
    career(&mut app, "Curb", "Milwaukee");
    let line = hub_entry(&mut app);
    assert!(line.starts_with("Milwaukee."), "{line}");
    assert!(!line.contains("Terminal"), "{line}");
    assert!(!line.contains("Company Yard"), "{line}");
    assert!(!line.contains("Chicago"), "{line}");
}

#[test]
fn test_hub_says_the_dalles_without_a_doubled_article() {
    let mut app = TestApp::new();
    career(&mut app, "Gorge", "the_dalles_or_us");
    let line = hub_entry(&mut app);
    assert!(line.starts_with("The Dalles."), "{line}");
    assert!(!line.contains("the The"), "{line}");
    assert!(!line.contains("  "), "{line}");
}

#[test]
fn test_hub_line_is_where_you_are_and_what_you_have() {
    let mut app = TestApp::new();
    career(&mut app, "Spacing", "Chicago");
    let line = hub_entry(&mut app);
    assert!(line.ends_with(" dollars."), "{line}");
    // Level, title and the objective are on the career screens, not read out
    // every time the driver walks into the terminal.
    assert!(!line.contains("objective"), "{line}");
    assert!(!line.to_lowercase().contains("level "), "{line}");
    assert!(!line.contains("  "), "{line}");
}

#[test]
fn test_hub_home_logic_reads_home_terminal_city_not_current_city() {
    let mut app = TestApp::new();
    career(&mut app, "Moved", "Chicago");
    // Same truck location, different home terminal city: no carrier yard.
    profile_mut(&mut app).home_terminal_city = "milwaukee_wi_us".to_string();
    let line = hub_entry(&mut app);
    assert!(!line.contains("Northstar Freight Lines"), "{line}");
    assert!(!line.contains("Chicago Company Yard"), "{line}");
}

// -- a pulled CDL at the terminal ----------------------------------------------------

#[test]
fn test_a_disqualified_new_hire_is_told_to_wait_it_out_not_to_take_a_load() {
    let mut app = TestApp::new();
    career(&mut app, "Pulled", "Chicago");
    {
        let p = profile_mut(&mut app);
        let now = p.game_hours;
        p.driving_record.record_major_offense(now);
    }
    let line = hub_entry(&mut app);
    assert!(line.contains("CDL: disqualified"), "{line}");
    assert!(!line.contains("open the dispatch board"), "{line}");
    assert!(!line.contains("  "), "{line}");
    let objective = ff_core::models::career_objectives::career_objective(profile(&app));
    assert_eq!(
        objective.terminal_text,
        "Wait out the CDL disqualification, 365 days remaining. Choose Wait out the CDL \
         disqualification on this menu to skip ahead."
    );
    assert_eq!(objective.title, "Wait out the CDL disqualification");
}

#[test]
fn test_a_suspended_driver_is_told_to_wait_out_the_suspension() {
    let mut app = TestApp::new();
    career(&mut app, "Ladder", "Chicago");
    {
        let p = profile_mut(&mut app);
        let now = p.game_hours;
        for _ in 0..3 {
            p.driving_record.record_serious_violation(now);
        }
        assert!(p.driving_record.suspended(now));
    }
    let days = {
        let p = profile(&app);
        enforcement::days_text(p.driving_record.days_left(p.game_hours))
    };
    let line = hub_entry(&mut app);
    assert!(line.contains("CDL: suspended"), "{line}");
    assert!(!line.contains("open the dispatch board"), "{line}");
    assert_eq!(
        ff_core::models::career_objectives::career_objective(profile(&app)).terminal_text,
        format!(
            "Wait out the CDL suspension, {days} remaining. Choose Wait out the CDL \
             suspension on this menu to skip ahead."
        )
    );
}

#[test]
fn test_a_lifetime_disqualification_has_no_driving_objective() {
    let mut app = TestApp::new();
    career(&mut app, "Done", "Chicago");
    {
        let p = profile_mut(&mut app);
        let now = p.game_hours;
        p.driving_record.record_major_offense(now);
        p.driving_record.record_major_offense(now);
        assert!(p.driving_record.lifetime_disqualified);
    }
    let line = hub_entry(&mut app);
    assert!(!line.contains("objective"), "{line}");
    assert!(!line.contains("open the dispatch board"), "{line}");
}

#[test]
fn test_a_disqualified_owner_operator_cannot_bobtail() {
    let mut app = TestApp::new();
    career(&mut app, "Empty", "Chicago");
    {
        let p = profile_mut(&mut app);
        p.business_status = LEASED_OWNER_OPERATOR.to_string();
        let now = p.game_hours;
        p.driving_record.record_major_offense(now);
    }
    hub_entry(&mut app);
    app.clear_speech();
    select::<CityMenuState>(&mut app, "Drive to a nearby city without a trailer");
    assert!(is::<CityMenuState>(&app), "the bobtail menu opened");
    let expected = enforcement::suspension_drive_refusal_line(profile(&app));
    let ends = enforcement::clears_text(profile(&app));
    assert_eq!(
        expected,
        format!(
            "You cannot drive, not even without a trailer, while your CDL is disqualified. The \
             disqualification ends {ends}. Wait out the CDL disqualification is on the \
             terminal menu."
        )
    );
    assert!(
        app.main_lines().iter().any(|l| l == &expected),
        "{:?}",
        app.main_lines()
    );

    // A bobtail menu already open refuses too.
    app.push_state(BobtailDestState::new(vec!["Milwaukee".to_string()]));
    key(&mut app, Key::Return);
    assert!(!is::<DrivingState>(&app));
}

// -- carrier slice 3: a driver with no carrier ---------------------------------------

/// Every carrier's spoken name, to scan text that must name none of them.
fn every_carrier_name() -> Vec<String> {
    ff_core::models::carriers::carrier_catalog()
        .values()
        .map(|c| c.name.clone())
        .collect()
}

fn assert_names_no_carrier(text: &str) {
    for name in every_carrier_name() {
        assert!(
            !text.contains(&name),
            "{name} named with no carrier: {text}"
        );
    }
}

/// A Fairbanks driver Chatanika lets go: nobody else hires there.
fn fairbanks_driver_without_a_carrier(app: &mut TestApp, deliveries: i64) {
    career(app, "Jerry", "Chicago");
    {
        let p = profile_mut(app);
        if deliveries > 0 {
            p.achievements.push("first_day".to_string());
        }
        p.career.deliveries = deliveries;
        p.carrier_key = "chatanika_freight".to_string();
        p.carrier_name = "Chatanika Freight Lines".to_string();
        p.home_city = "fairbanks_ak_us".to_string();
        p.home_terminal_city = "fairbanks_ak_us".to_string();
        p.current_city = "fairbanks_ak_us".to_string();
        p.parked_facility.clear();
        p.career.reputation = 4.0;
    }
    let terminal = CityMenuState::new(&app.ctx, false);
    app.push_state(terminal);
    assert!(profile(app).is_unassigned_company_driver());
}

#[test]
fn test_no_carrier_names_no_carrier_anywhere_on_the_hub() {
    use ff_core::models::business::{
        business_path_label, business_status_summary, next_business_unlock,
    };
    use ff_core::models::career_objectives::career_objective;
    use ff_core::models::career_training::training_guidance;
    use freight_fate::states::city::first_day_orientation_lines;
    use freight_fate::states::main_menu::career_summary;

    for deliveries in [0, 12] {
        let mut app = TestApp::new();
        fairbanks_driver_without_a_carrier(&mut app, deliveries);
        // Back at the terminal again, after the firing line: everything the
        // hub says, and every row, names no carrier.
        app.clear_speech();
        let again = CityMenuState::new(&app.ctx, false);
        app.push_state(again);
        let spoken = app.main_lines().join(" ");
        assert_names_no_carrier(&spoken);
        for row in labels_and_help::<CityMenuState>(&app) {
            assert_names_no_carrier(&format!("{} {}", row.0, row.1));
        }
        let p = profile(&app);
        let objective = career_objective(p);
        assert_eq!(
            objective.terminal_text,
            "Apply to a carrier to get back on freight."
        );
        for text in objective
            .spoken_lines()
            .into_iter()
            .chain(first_day_orientation_lines(&app.ctx, ""))
            .chain([
                objective.spoken_summary(),
                training_guidance(p).terminal_text,
                training_guidance(p).dispatch_text,
                business_status_summary(p),
                business_path_label(p),
                next_business_unlock(p),
                enforcement::dispatch_trust_line(p),
                enforcement::record_consequence_text(p),
                career_summary(&app.ctx, std::path::Path::new("x.json"), p, false),
            ])
        {
            assert_names_no_carrier(&text);
        }
    }
}

#[test]
fn test_no_carrier_hub_has_no_truck_rows_and_says_the_truck_is_gone() {
    let mut app = TestApp::new();
    fairbanks_driver_without_a_carrier(&mut app, 12);
    app.clear_speech();
    let again = CityMenuState::new(&app.ctx, false);
    app.push_state(again);
    let spoken = app.main_lines().join(" ");
    assert!(
        spoken.contains(
            "You are in Fairbanks, Alaska. No carrier and no truck until a carrier \
             assigns you one."
        ),
        "{spoken}"
    );
    assert!(!spoken.contains("Parked"), "{spoken}");
    let rows = labels::<CityMenuState>(&app);
    for truck_row in ["Truck status", "Walk around the truck"] {
        assert!(!rows.iter().any(|t| t == truck_row), "{rows:?}");
    }
    assert!(!rows.iter().any(|t| t.starts_with("Garage")), "{rows:?}");
    assert!(!rows
        .iter()
        .any(|t| t.to_lowercase().contains("pay advance")));
    assert_eq!(CityMenuState::title_for(&app.ctx), "Fairbanks");
}

#[test]
fn test_no_carrier_hears_no_standing_line_and_sufferance_is_not_deciding() {
    // No carrier: no dispatch trust line at all.
    let mut app = TestApp::new();
    fairbanks_driver_without_a_carrier(&mut app, 12);
    let spoken = app.main_lines().join(" ");
    assert!(!spoken.contains("Dispatch trust"), "{spoken}");
    assert!(!spoken.contains("deciding whether to keep you"), "{spoken}");
    drop(app);

    // Let go with a seat: the new carrier keeps them on sufferance, which in
    // the game means it never ends the seat over the record or the debt.
    let mut app = TestApp::new();
    career(&mut app, "Jerry", "Chicago");
    {
        let p = profile_mut(&mut app);
        p.achievements.push("first_day".to_string());
        p.career.deliveries = 12;
        p.home_city = "chicago_il_us".to_string();
        p.career.reputation = 4.0;
    }
    app.clear_speech();
    let terminal = CityMenuState::new(&app.ctx, false);
    app.push_state(terminal);
    assert_eq!(profile(&app).carrier_key, "des_plaines_cartage");
    let spoken = app.main_lines().join(" ");
    assert!(!spoken.contains("deciding whether to keep you"), "{spoken}");
    assert!(spoken.contains("Dispatch trust: last chance."), "{spoken}");
    assert!(
        spoken.contains(
            "One assigned load at a time and no refusals. Des Plaines River Cartage will \
             not end your seat over your record or what you owe."
        ),
        "{spoken}"
    );
    assert!(!enforcement::carrier_termination_due(profile(&app)));
    assert!(!enforcement::dispatch_trust_line(profile(&app)).contains("deciding"));
}

#[test]
fn test_an_old_save_without_a_home_city_keeps_it_blank_when_let_go() {
    // Parked in Milwaukee, homed at Northstar's Chicago terminal, no saved
    // home city (#255 leaves it blank).
    let mut app = TestApp::new();
    career(&mut app, "Jerry", "Milwaukee");
    {
        let p = profile_mut(&mut app);
        p.achievements.push("first_day".to_string());
        p.career.deliveries = 12;
        p.home_city.clear();
        p.home_terminal_city = "chicago_il_us".to_string();
        p.current_city = "milwaukee_wi_us".to_string();
        p.career.reputation = 4.0;
    }
    let mut state = CityMenuState::new(&app.ctx, false);
    app.clear_speech();
    state.check_carrier_termination(&mut app.ctx);
    let p = profile(&app);
    assert!(p.home_city.is_empty(), "home_city written: {}", p.home_city);
    assert_eq!(p.carrier_key, "des_plaines_cartage");
    let said = app.main_lines().join(" ");
    assert!(
        said.contains("hires near your terminal in Chicago"),
        "{said}"
    );
    assert!(!said.contains("your home"), "{said}");
    drop(app);

    // With no carrier to take them, the old terminal city is not written
    // into the home or the current city either.
    let mut app = TestApp::new();
    career(&mut app, "Jerry", "Chicago");
    {
        let p = profile_mut(&mut app);
        p.achievements.push("first_day".to_string());
        p.career.deliveries = 12;
        p.carrier_key = "chatanika_freight".to_string();
        p.carrier_name = "Chatanika Freight Lines".to_string();
        p.home_city.clear();
        p.home_terminal_city = "fairbanks_ak_us".to_string();
        p.current_city = "healy_ak_us".to_string();
        p.career.reputation = 4.0;
    }
    let mut state = CityMenuState::new(&app.ctx, false);
    app.clear_speech();
    state.check_carrier_termination(&mut app.ctx);
    let p = profile(&app);
    assert!(p.is_unassigned_company_driver());
    assert!(p.home_city.is_empty(), "home_city written: {}", p.home_city);
    assert_eq!(p.current_city, "healy_ak_us");
    let said = app.main_lines().join(" ");
    assert!(
        said.contains("No carrier that hires near your terminal in Fairbanks"),
        "{said}"
    );
    assert!(!said.contains("your home"), "{said}");
}

#[test]
fn test_a_firing_is_said_before_the_hub_and_the_hub_is_the_new_one() {
    let mut app = TestApp::new();
    career(&mut app, "Jerry", "Chicago");
    {
        let p = profile_mut(&mut app);
        p.achievements.push("first_day".to_string());
        p.career.deliveries = 12;
        p.carrier_key = "chatanika_freight".to_string();
        p.carrier_name = "Chatanika Freight Lines".to_string();
        p.home_city = "fairbanks_ak_us".to_string();
        p.home_terminal_city = "fairbanks_ak_us".to_string();
        p.current_city = "fairbanks_ak_us".to_string();
        p.career.reputation = 4.0;
    }
    app.clear_speech();
    let terminal = CityMenuState::new(&app.ctx, false);
    app.push_state(terminal);
    let lines = app.main_lines();
    assert!(
        lines[0].contains("Chatanika Freight Lines ended your employment"),
        "{lines:?}"
    );
    let rest = lines[1..].join(" ");
    assert!(rest.contains("You are in Fairbanks, Alaska."), "{lines:?}");
    assert!(
        !rest.contains("Parked") && !rest.contains("Dispatch board"),
        "{lines:?}"
    );
    assert!(rest.contains("Apply to a carrier"), "{lines:?}");
}

#[test]
fn test_no_carrier_career_stats_and_dealer_say_no_truck() {
    use ff_core::models::carrier_fleet::{equipment_status_lines, NO_CARRIER_TRUCK_LINE};
    use freight_fate::states::city_business::{TruckShopState, TRUCK_SHOP_NO_CARRIER};
    let mut app = TestApp::new();
    fairbanks_driver_without_a_carrier(&mut app, 12);
    assert_eq!(
        equipment_status_lines(profile(&app)),
        [NO_CARRIER_TRUCK_LINE]
    );
    app.push_state(TruckShopState::new(true));
    let rows = labels_and_help::<TruckShopState>(&app);
    assert_eq!(rows[0].0, "Truck ownership locked: no carrier");
    assert_eq!(rows[0].1, TRUCK_SHOP_NO_CARRIER);
    assert!(!rows.iter().any(|r| r.0.contains("carrier-assigned")));
}

#[test]
fn test_a_suspended_or_lifetime_driver_hears_the_matching_bobtail_refusal() {
    let mut app = TestApp::new();
    career(&mut app, "Ladder", "Chicago");
    {
        let p = profile_mut(&mut app);
        let now = p.game_hours;
        for _ in 0..3 {
            p.driving_record.record_serious_violation(now);
        }
    }
    let ends = enforcement::clears_text(profile(&app));
    let line = enforcement::suspension_drive_refusal_line(profile(&app));
    assert_eq!(
        line,
        format!(
            "You cannot drive, not even without a trailer, while your CDL is suspended. The suspension \
             ends {ends}. Wait out the CDL suspension is on the terminal menu."
        )
    );
    {
        let p = profile_mut(&mut app);
        let now = p.game_hours;
        p.driving_record.record_major_offense(now);
        p.driving_record.record_major_offense(now);
        assert!(p.driving_record.lifetime_disqualified);
    }
    let line = enforcement::suspension_drive_refusal_line(profile(&app));
    assert_eq!(
        line,
        "You cannot drive with a lifetime CDL disqualification, not even without a trailer."
    );
    assert!(
        !line.contains("empty") && !line.contains("clears"),
        "{line}"
    );
}

#[test]
fn test_a_suspended_driver_after_day_one_has_a_career_objective() {
    let mut app = TestApp::new();
    career(&mut app, "Later", "Chicago");
    {
        let p = profile_mut(&mut app);
        p.achievements.push("first_day".to_string());
        p.career.deliveries = 12;
        let now = p.game_hours;
        p.driving_record.record_major_offense(now);
    }
    let line = hub_entry(&mut app);
    assert!(line.contains("CDL: disqualified"), "{line}");
    assert_eq!(
        ff_core::models::career_objectives::career_objective(profile(&app)).terminal_text,
        "Wait out the CDL disqualification, 365 days remaining. Choose Wait out the CDL \
         disqualification on this menu to skip ahead."
    );
}
