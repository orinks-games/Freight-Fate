//! Integration tests for personal destination requests ("Work me toward a city"),
//! chill time off, owner-operator open-map travel (`Browse by region`),
//! off-duty personal road trips (`PersonalTravelState`), and own-authority
//! home-base relocation.

use crate::states_city_support::*;
use ff_core::data::world::get_world;
use ff_core::models::business::{COMPANY_DRIVER, INDEPENDENT_AUTHORITY, LEASED_OWNER_OPERATOR};
use ff_core::models::career::LEVEL_XP;
use ff_core::models::destination_goal::{DestinationGoalEvent, DestinationGoalState};
use ff_core::models::dispatch_fit::FitReason;
use ff_core::models::dispatch_policy::SENIOR_LOAD_CHOICE_LEVEL;
use ff_core::models::home_base::DOMICILE_RELOCATION_FEE;
use ff_core::models::jobs::{cargo_type, Job};
use ff_core::sim::hos::{CycleEntry, PersonalTravelState};
use freight_fate::app::testing::TestApp;
use freight_fate::states::base::Key;
use freight_fate::states::city::{
    BobtailCityPickerState, BobtailDestState, BobtailModeState, BobtailRegionPickerState,
    BusinessStatusState, CityMenuState, DestinationCityPickerState, DestinationGoalMenuState,
    DestinationRegionPickerState, JobBoardState, TimeOffState,
};
use freight_fate::states::driving::DrivingState;
use freight_fate::states::driving_menu_states::ArrivalState;

fn make_load(origin: &str, destination: &str, miles: f64, pay: f64, deadline_h: f64) -> Job {
    let world = get_world();
    let mut job = Job::new(
        cargo_type("general").expect("general"),
        20.0,
        origin,
        &format!("{origin} terminal"),
        destination,
        miles,
        pay,
        deadline_h,
    );
    job.origin_spoken = world.spoken_city(origin, Some(true));
    job.destination_spoken = world.spoken_city(destination, Some(true));
    job
}

#[test]
fn destination_request_picker_steers_dispatch_and_time_off_resets_goal() {
    let mut app = TestApp::new();
    career(&mut app, "Goal Driver", "Denver");
    {
        let p = profile_mut(&mut app);
        p.business_status = COMPANY_DRIVER.to_string();
        p.achievements.push("first_day".to_string());
        p.career.deliveries = 12;
        p.career.reputation = 85.0;
        p.career.xp = LEVEL_XP[(SENIOR_LOAD_CHOICE_LEVEL - 1) as usize];
    }

    let terminal = CityMenuState::new(&app.ctx, false);
    app.push_state(terminal);
    let initial_rows = labels::<CityMenuState>(&app);
    assert!(
        initial_rows
            .iter()
            .any(|l| l == "Destination request: none"),
        "{initial_rows:?}"
    );
    assert!(
        !initial_rows.iter().any(|l| l == "Take time off here"),
        "{initial_rows:?}"
    );

    select::<CityMenuState>(&mut app, "Destination request: none");
    assert!(is::<DestinationRegionPickerState>(&app));
    select::<DestinationRegionPickerState>(&mut app, "Southwest");
    assert!(is::<DestinationCityPickerState>(&app));
    app.clear_speech();
    select::<DestinationCityPickerState>(&mut app, "Phoenix");
    assert!(is::<CityMenuState>(&app));

    assert_eq!(
        profile(&app).hos.destination_goal,
        DestinationGoalState::WorkingToward {
            city: "phoenix_az_us".to_string(),
        }
    );
    let set_lines = app.main_lines();
    assert!(
        set_lines
            .iter()
            .any(|l| l.contains("Destination request set to Phoenix")),
        "{set_lines:?}"
    );
    let route = app
        .ctx
        .world
        .supported_route(&profile(&app).current_city, "phoenix_az_us", None)
        .unwrap()
        .unwrap();
    let distance = app.ctx.settings.distance_text(route.miles(), false);
    let request = format!("Destination request: Phoenix ({distance} away)");
    move_to::<CityMenuState>(&mut app, "Destination request: Phoenix");
    key(&mut app, Key::Up);
    app.clear_speech();
    key(&mut app, Key::Down);
    assert_eq!(current_label::<CityMenuState>(&app), request);
    let spoken = app.main_lines();
    assert!(
        spoken.iter().any(|line| line.contains(&request)),
        "{spoken:?}"
    );

    // Changing/clearing submenu opens and backs cleanly.
    select::<CityMenuState>(&mut app, "Destination request: Phoenix");
    assert!(is::<DestinationGoalMenuState>(&app));
    key(&mut app, Key::Escape);
    assert!(is::<CityMenuState>(&app));

    // Real dispatch board surfaces at least one load toward Phoenix.
    select::<CityMenuState>(&mut app, "Dispatch board");
    assert!(is::<JobBoardState>(&app));
    // A row says it, or the recommendation does (the recommended row then
    // leaves its own note out).
    let board_rows = labels::<JobBoardState>(&app);
    assert!(
        board_rows.iter().any(|l| {
            let l = l.to_lowercase();
            l.contains("works you toward phoenix") || l.contains("takes you to phoenix")
        }),
        "{board_rows:?}"
    );
    app.pop_state();

    // A note every row shares stays off the rows; Job details read it once,
    // with the distance left.
    let near = make_load("denver_co_us", "albuquerque_nm_us", 450.0, 2000.0, 18.0);
    let direct = make_load("denver_co_us", "phoenix_az_us", 820.0, 3500.0, 30.0);
    let board = JobBoardState::new(&app.ctx, vec![near, direct]);
    app.push_state(board);
    for row in labels::<JobBoardState>(&app) {
        assert!(
            !row.contains("This load works you toward Phoenix."),
            "{row}"
        );
        assert!(!row.contains("This load takes you to Phoenix."), "{row}");
    }
    // F1 reads the focused row's details.
    app.dispatch_to_state(&freight_fate::states::base::InputEvent::key(Key::F1));
    let detail_lines = labels::<freight_fate::states::city::JobDetailState>(&app);
    app.pop_state();
    let goal_lines: Vec<&String> = detail_lines
        .iter()
        .filter(|l| l.contains("Phoenix") && l.contains("This load"))
        .collect();
    assert_eq!(goal_lines.len(), 1, "{detail_lines:?}");
    assert!(
        goal_lines[0] == "This load takes you to Phoenix."
            || goal_lines[0].starts_with("This load works you toward Phoenix, leaving you about"),
        "{detail_lines:?}"
    );
    app.pop_state();

    // Synthetic board recommendation prefers TowardDestination over an away load.
    let away = make_load("denver_co_us", "minneapolis_mn_us", 900.0, 3500.0, 32.0);
    let to_phoenix = make_load("denver_co_us", "phoenix_az_us", 820.0, 3500.0, 30.0);
    let board = JobBoardState::new(&app.ctx, vec![away, to_phoenix]);
    app.push_state(board);
    let rec = with_state::<JobBoardState, _>(&app, |b, _| b.dispatch_board().recommendation);
    assert_eq!(
        rec.map(|r| r.reason),
        Some(FitReason::TowardDestination),
        "{rec:?}"
    );
    app.pop_state();

    // Arrive in Phoenix with cycle hours spent and fatigue accrued.
    let hours_before = {
        let p = profile_mut(&mut app);
        p.current_city = "phoenix_az_us".to_string();
        p.hos
            .apply_destination_goal_event(DestinationGoalEvent::ArrivedInCity {
                city: "phoenix_az_us".to_string(),
            });
        p.hos.cycle_entries = vec![CycleEntry {
            end_min: p.hos.cycle_clock_min,
            on_duty_min: 40.0 * 60.0,
        }];
        p.fatigue = 55.0;
        p.game_hours
    };
    app.pop_state();
    let terminal = CityMenuState::new(&app.ctx, false);
    app.push_state(terminal);

    let arrived_rows = labels::<CityMenuState>(&app);
    assert!(
        arrived_rows.iter().any(|l| l == "Take time off here"),
        "{arrived_rows:?}"
    );
    assert!(
        arrived_rows
            .iter()
            .any(|l| l == "Destination request: arrived in Phoenix"),
        "{arrived_rows:?}"
    );

    select::<CityMenuState>(&mut app, "Take time off here");
    assert!(is::<TimeOffState>(&app));
    let time_off_rows = labels::<TimeOffState>(&app);
    assert!(
        !time_off_rows.iter().any(|l| l.contains("Move home base")),
        "company driver must not see home-base relocation: {time_off_rows:?}"
    );

    app.clear_speech();
    select::<TimeOffState>(&mut app, "Take 2 days off: 48 hours, resets weekly hours");
    assert!(is::<CityMenuState>(&app));

    let p = profile(&app);
    assert!(
        (p.game_hours - hours_before - 48.0).abs() < 1e-6,
        "{} -> {}",
        hours_before,
        p.game_hours
    );
    assert_eq!(p.fatigue, 0.0);
    assert_eq!(p.hos.cycle_used_min(), 0.0);
    assert_eq!(p.hos.destination_goal, DestinationGoalState::None);
    let took_off = app.main_lines();
    assert!(
        took_off
            .iter()
            .any(|l| l.contains("Took 2 days off in Phoenix")),
        "{took_off:?}"
    );
}

#[test]
fn owner_operator_browse_by_region_personal_road_trip_burns_zero_hos_and_gates_dispatch() {
    let mut app = TestApp::new();
    career(&mut app, "Road Tripper", "Denver");
    app.ctx.settings.hos_mode = "realistic".to_string();
    app.ctx.settings.time_scale = 20.0;
    {
        let p = profile_mut(&mut app);
        p.business_status = LEASED_OWNER_OPERATOR.to_string();
        p.carrier_key = "northstar".to_string();
        p.carrier_name = "Northstar Freight Lines".to_string();
        p.achievements.push("first_day".to_string());
        p.career.xp = LEVEL_XP[19];
    }

    let terminal = CityMenuState::new(&app.ctx, false);
    app.push_state(terminal);
    select::<CityMenuState>(&mut app, "Drive to a nearby city without a trailer");
    assert!(is::<BobtailDestState>(&app));
    assert!(
        labels::<BobtailDestState>(&app)
            .iter()
            .any(|l| l == "Browse by region"),
        "{:?}",
        labels::<BobtailDestState>(&app)
    );

    select::<BobtailDestState>(&mut app, "Browse by region");
    assert!(is::<BobtailRegionPickerState>(&app));
    select::<BobtailRegionPickerState>(&mut app, "Southwest");
    assert!(is::<BobtailCityPickerState>(&app));
    select::<BobtailCityPickerState>(&mut app, "Phoenix");
    assert!(is::<BobtailModeState>(&app));

    let modes = labels::<BobtailModeState>(&app);
    assert!(
        modes
            .iter()
            .any(|l| l == "Empty reposition, uses driving hours"),
        "{modes:?}"
    );
    assert!(
        modes
            .iter()
            .any(|l| l == "Personal road trip, uses no hours"),
        "{modes:?}"
    );

    // Phoenix is past the one-day cap, so the road trip is refused there.
    app.clear_speech();
    select::<BobtailModeState>(&mut app, "Personal road trip, uses no hours");
    assert!(is::<BobtailModeState>(&app));
    assert!(
        app.main_lines().iter().any(|l| l.starts_with(
            "Personal road trips go up to 600 miles, about a day's drive. Phoenix, Arizona is"
        )),
        "{:?}",
        app.main_lines()
    );
    assert_eq!(
        profile(&app).hos.personal_travel,
        PersonalTravelState::Inactive
    );
    app.pop_state();
    app.pop_state();
    assert!(is::<BobtailRegionPickerState>(&app));
    select::<BobtailRegionPickerState>(&mut app, "Southwest");
    select::<BobtailCityPickerState>(&mut app, "Albuquerque");
    select::<BobtailModeState>(&mut app, "Personal road trip, uses no hours");
    assert!(is::<DrivingState>(&app));
    assert_eq!(
        profile(&app).hos.personal_travel,
        PersonalTravelState::RoadTripActive
    );

    let arrival_summary = with_state_mut::<DrivingState, _>(&mut app, |d, ctx| {
        assert!(d.job.personal_road_trip);
        assert_eq!(d.job.deadline_game_h, 0.0);
        d.departure_checked = true;
        d.trip.truck.engine_on = true;
        d.trip.truck.parking_brake = false;
        d.trip.truck.velocity_mps = 25.0;
        let fatigue_before = ctx.profile.as_ref().unwrap().fatigue;
        d.update_hours_and_fatigue(ctx, 9.0);
        let p = ctx.profile.as_ref().unwrap();
        assert_eq!(p.hos.driving_min, 0.0);
        assert_eq!(p.hos.duty_min, 0.0);
        assert_eq!(p.hos.cycle_used_min(), 0.0);
        assert!(p.driving_record.entries.is_empty());
        assert!(
            p.fatigue > fatigue_before,
            "fatigue should accrue on personal road trip: {} vs {}",
            p.fatigue,
            fatigue_before
        );
        let arrival = ArrivalState::new(ctx, d);
        arrival.summary_parts.join(" ")
    });

    assert_eq!(profile(&app).current_city, "albuquerque_nm_us");
    assert_eq!(
        profile(&app).hos.personal_travel,
        PersonalTravelState::RestRequiredBeforeDispatch
    );
    assert!(
        arrival_summary
            .contains("Take a sleep or time off here before opening the dispatch board."),
        "{arrival_summary}"
    );

    app.pop_state();
    app.clear_speech();
    let terminal = CityMenuState::new(&app.ctx, false);
    app.push_state(terminal);
    // The arrival summary already said it; the terminal does not repeat it.
    assert!(
        !app.main_lines()
            .iter()
            .any(|l| l.contains("before opening the dispatch board")),
        "{:?}",
        app.main_lines()
    );
    assert!(
        labels::<CityMenuState>(&app)
            .iter()
            .any(|l| l == "Take time off here"),
        "{:?}",
        labels::<CityMenuState>(&app)
    );

    // Commercial dispatch board stays gated until resting.
    app.clear_speech();
    select::<CityMenuState>(&mut app, "Dispatch board");
    assert!(is::<CityMenuState>(&app));
    assert!(
        app.main_lines()
            .iter()
            .any(|l| l.to_lowercase().contains("rest") || l.to_lowercase().contains("sleep")),
        "{:?}",
        app.main_lines()
    );

    // An on-duty empty move is refused too: it would make the personal
    // road trip the commercial reposition it may not be.
    select::<CityMenuState>(&mut app, "Drive to a nearby city without a trailer");
    select::<BobtailDestState>(&mut app, "Browse by region");
    select::<BobtailRegionPickerState>(&mut app, "Southwest");
    select::<BobtailCityPickerState>(&mut app, "Tucson");
    app.clear_speech();
    select::<BobtailModeState>(&mut app, "Empty reposition, uses driving hours");
    assert!(is::<BobtailModeState>(&app));
    assert!(
        app.main_lines()
            .iter()
            .any(|l| l.contains("Sleep or take time off here before you drive for work.")),
        "{:?}",
        app.main_lines()
    );
    // A second road trip waits for the same rest, so trips cannot chain
    // past the one-day cap.
    app.clear_speech();
    select::<BobtailModeState>(&mut app, "Personal road trip, uses no hours");
    assert!(is::<BobtailModeState>(&app));
    assert!(
        app.main_lines()
            .iter()
            .any(|l| l.contains("Sleep or take time off here before another road trip.")),
        "{:?}",
        app.main_lines()
    );
    assert_eq!(
        profile(&app).hos.personal_travel,
        PersonalTravelState::RestRequiredBeforeDispatch
    );
    while !is::<CityMenuState>(&app) {
        app.pop_state();
    }

    // A single press on Sleep 10 hours while rested clears the personal-travel gate without confirmation trap.
    profile_mut(&mut app).fatigue = 0.0;
    app.clear_speech();
    select::<CityMenuState>(&mut app, "Sleep 10 hours");
    assert_eq!(
        profile(&app).hos.personal_travel,
        PersonalTravelState::Inactive
    );
    assert!(
        app.main_lines()
            .iter()
            .any(|l| l.contains("Dispatch board open.")),
        "{:?}",
        app.main_lines()
    );

    select::<CityMenuState>(&mut app, "Dispatch board");
    assert!(is::<JobBoardState>(&app));
}

#[test]
fn company_driver_has_no_browse_by_region_and_own_authority_relocates_home_base() {
    let mut app = TestApp::new();
    career(&mut app, "Company Driver", "Chicago");
    app.push_state(BobtailDestState::new(vec!["milwaukee_wi_us".to_string()]));
    assert!(
        !labels::<BobtailDestState>(&app)
            .iter()
            .any(|l| l == "Browse by region"),
        "{:?}",
        labels::<BobtailDestState>(&app)
    );
    app.pop_state();

    // Leased owner-operator cannot relocate domicile.
    career(&mut app, "Leased Driver", "Phoenix");
    {
        let p = profile_mut(&mut app);
        p.business_status = LEASED_OWNER_OPERATOR.to_string();
        p.carrier_key = "northstar".to_string();
        p.carrier_name = "Northstar Freight Lines".to_string();
        p.home_city = "chicago_il_us".to_string();
        p.home_terminal_city = "chicago_il_us".to_string();
        p.set_money(5000.0);
    }
    app.push_state(BusinessStatusState::new());
    assert!(
        !labels::<BusinessStatusState>(&app)
            .iter()
            .any(|l| l.contains("Move home base")),
        "{:?}",
        labels::<BusinessStatusState>(&app)
    );
    app.pop_state();
    app.push_state(TimeOffState::new());
    assert!(
        !labels::<TimeOffState>(&app)
            .iter()
            .any(|l| l.contains("Move home base")),
        "{:?}",
        labels::<TimeOffState>(&app)
    );
    app.pop_state();

    // Own authority in Phoenix with Chicago home base sees two-press relocation.
    {
        let p = profile_mut(&mut app);
        p.business_status = INDEPENDENT_AUTHORITY.to_string();
        p.home_city = "chicago_il_us".to_string();
        p.home_terminal_city = "chicago_il_us".to_string();
        p.set_money(5000.0);
    }
    app.push_state(BusinessStatusState::new());
    let rows = labels::<BusinessStatusState>(&app);
    assert!(
        rows.iter()
            .any(|l| l == "Move home base to Phoenix: 1,500 dollars"),
        "{rows:?}"
    );

    // First press arms without moving or charging; cursor movement disarms.
    select::<BusinessStatusState>(&mut app, "Move home base to Phoenix");
    assert_eq!(profile(&app).money(), 5000.0);
    assert_eq!(profile(&app).home_city, "chicago_il_us");
    assert!(
        labels::<BusinessStatusState>(&app)
            .iter()
            .any(|l| l == "Move home base to Phoenix: press Enter again to confirm"),
        "{:?}",
        labels::<BusinessStatusState>(&app)
    );
    key(&mut app, Key::Down);
    assert!(
        labels::<BusinessStatusState>(&app)
            .iter()
            .any(|l| l == "Move home base to Phoenix: 1,500 dollars"),
        "{:?}",
        labels::<BusinessStatusState>(&app)
    );

    // Confirming with two presses relocates domicile and terminal.
    select::<BusinessStatusState>(&mut app, "Move home base to Phoenix");
    select::<BusinessStatusState>(&mut app, "Move home base to Phoenix");
    let p = profile(&app);
    assert_eq!(p.home_city, "phoenix_az_us");
    assert_eq!(p.home_terminal_city, "phoenix_az_us");
    assert!((p.money() - (5000.0 - DOMICILE_RELOCATION_FEE)).abs() < 1e-6);
}
