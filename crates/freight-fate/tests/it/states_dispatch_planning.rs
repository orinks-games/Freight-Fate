//! Integration tests for regional freight geography (Option B), planner
//! lookahead features (Option C), 34h/36h cycle-restart warnings, and
//! StopPlanPurpose::Sleep cycle-limit behavior across realistic and relaxed HOS modes.

use ff_core::models::business_constants::{COMPANY_DRIVER, INDEPENDENT_AUTHORITY};
use ff_core::models::dispatch_fit::FitReason;
use ff_core::models::freight_geography::{
    day_of_year_from_calendar_hours, regional_market_line, scale_board_offer_count,
};
use ff_core::models::jobs::tour::PlannedTourState;
use ff_core::models::jobs::{board_offer_count, cargo_type, Job};
use ff_core::models::profile::Profile;
use ff_core::sim::hos::{CycleEntry, HosRules};
use ff_core::sim::trip_models::RoadStop;
use freight_fate::app::testing::TestApp;
use freight_fate::states::base::{InputEvent, Key};
use freight_fate::states::city::{
    open_freight_market, JobBoardState, JobDetailState, TourOfferState,
};
use freight_fate::states::city_pickup::{PickupFacilityState, PickupOptions};
use freight_fate::states::driving_events::stop_plan::StopPlanPurpose;
use freight_fate::states::driving_menu_states::{ArrivalState, FacilityArrivalState};

use super::states_city_support::{index, labels, profile, with_state};
use super::states_driving_menus_support::{a_drive_between, drive_and_ctx};

fn make_load(origin: &str, destination: &str, miles: f64, pay: f64, deadline_h: f64) -> Job {
    let world = ff_core::data::world::get_world();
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
fn regional_board_scaling_and_market_watch_follow_parked_region() {
    let mut app = TestApp::new();
    let mut p = Profile::named_in("Geo Driver", "Miami");
    p.career.deliveries = 1;
    p.career.xp = ff_core::models::career::LEVEL_XP[9]; // Level 10
    p.market = ff_core::models::market::Market::with_seed(5);
    app.ctx.profile = Some(p);

    open_freight_market(&mut app.ctx);
    app.ctx.run_deferred();

    let p = profile(&app);
    let miami_key = app.ctx.world.resolve_city_key("Miami");
    let miami_region = app.ctx.world.cities[&miami_key].region.as_str();
    let doy = day_of_year_from_calendar_hours(p.calendar_game_hours());
    let base = board_offer_count(p.career.level());
    let expected =
        scale_board_offer_count(base, miami_region, doy, p.market.seed as u64, p.market.day);
    assert!(
        expected < base,
        "Florida should trim offer count below {base}, got {expected}"
    );
    assert_eq!(
        with_state::<JobBoardState, _>(&app, |b, _| b.jobs.len()),
        expected
    );

    // Tab market summary includes regional freight context in plain words.
    app.clear_speech();
    app.dispatch_to_state(&InputEvent::key(Key::Tab));
    let spoken = app.main_lines().join(" ");
    assert!(
        spoken.contains("Florida") && !spoken.to_lowercase().contains("backhaul"),
        "expected plain-English Florida market summary, got: {spoken}"
    );
}

#[test]
fn home_time_due_steers_board_toward_home_terminal_with_lane_note() {
    let mut app = TestApp::new();
    let mut p = Profile::named_in("Home Driver", "Minneapolis");
    p.business_status = COMPANY_DRIVER.to_string();
    p.carrier_key = "northstar".to_string();
    p.home_terminal_city = "chicago_il_us".to_string();
    p.career.deliveries = 12;
    p.career.reputation = 85.0;
    p.career.xp = ff_core::models::career::LEVEL_XP[9];
    // Burn 55 hours on the 70-hour cycle -> 15 hours left (<= 24h CYCLE_SPEAK_MIN).
    p.hos.cycle_entries.push(CycleEntry {
        end_min: p.hos.cycle_clock_min,
        on_duty_min: 55.0 * 60.0,
    });
    app.ctx.profile = Some(p);
    app.ctx.settings.hos_mode = "realistic".to_string();

    let away = make_load("minneapolis_mn_us", "fargo_nd_us", 240.0, 1450.0, 12.0);
    let home = make_load("minneapolis_mn_us", "chicago_il_us", 410.0, 2300.0, 18.0);
    let partway = make_load("minneapolis_mn_us", "milwaukee_wi_us", 340.0, 1750.0, 16.0);
    let board = JobBoardState::new(&app.ctx, vec![away, home, partway]);
    app.push_state(board);

    let rec = with_state::<JobBoardState, _>(&app, |b, _| b.dispatch_board().recommendation);
    assert_eq!(
        rec.map(|r| (r.index, r.reason)),
        Some((1, FitReason::TowardHome)),
        "homebound load should win when cycle is near home time: {rec:?}"
    );

    let rows = labels::<JobBoardState>(&app);
    assert!(
        rows[1].starts_with("Recommended dispatch, heads toward your home terminal:"),
        "{}",
        rows[1]
    );
    // The recommendation names the homeward heading, so the row does not
    // say it again; the partway load, not recommended, still carries it.
    assert!(
        !rows[1].contains("This load works you toward home."),
        "{}",
        rows[1]
    );
    assert!(
        rows[2].contains("This load works you toward home."),
        "{}",
        rows[2]
    );
    assert!(
        !rows[0].contains("This load works you toward home."),
        "{}",
        rows[0]
    );

    // JobDetailState carries "This load works you toward home." and destination note.
    assert_eq!(index::<JobBoardState>(&app), 1);
    app.dispatch_to_state(&InputEvent::key(Key::F1));
    let detail_lines = labels::<JobDetailState>(&app);
    assert!(
        detail_lines
            .iter()
            .any(|l| l == "This load works you toward home."),
        "{detail_lines:?}"
    );
    assert!(
        detail_lines
            .iter()
            .any(|l| l == "Ends at your home terminal."),
        "{detail_lines:?}"
    );
}

#[test]
fn a_homeward_note_every_row_shares_stays_off_the_rows() {
    // From Minneapolis with home in Chicago, two loads that both head home
    // and one that does not: the note marks the two. With only the two on
    // the board, it tells the driver nothing, and no row says it.
    let mut app = TestApp::new();
    let mut p = Profile::named_in("Home Driver", "Minneapolis");
    p.business_status = COMPANY_DRIVER.to_string();
    p.carrier_key = "northstar".to_string();
    p.home_terminal_city = "chicago_il_us".to_string();
    p.career.deliveries = 12;
    p.career.reputation = 85.0;
    p.career.xp = ff_core::models::career::LEVEL_XP[9];
    p.hos.cycle_entries.push(CycleEntry {
        end_min: p.hos.cycle_clock_min,
        on_duty_min: 55.0 * 60.0,
    });
    app.ctx.profile = Some(p);
    app.ctx.settings.hos_mode = "realistic".to_string();

    let home = make_load("minneapolis_mn_us", "chicago_il_us", 410.0, 1500.0, 18.0);
    let partway = make_load("minneapolis_mn_us", "milwaukee_wi_us", 340.0, 2600.0, 16.0);
    let board = JobBoardState::new(&app.ctx, vec![home, partway]);
    app.push_state(board);
    let rows = labels::<JobBoardState>(&app);
    for row in rows.iter().take(2) {
        assert!(!row.contains("This load works you toward home."), "{row}");
    }

    // Job details still read it.
    app.dispatch_to_state(&InputEvent::key(Key::F1));
    let detail_lines = labels::<JobDetailState>(&app);
    assert!(
        detail_lines
            .iter()
            .any(|l| l == "This load works you toward home."),
        "{detail_lines:?}"
    );
}

#[test]
fn two_load_tour_confirms_choice_stages_on_arrival_and_appears_at_destination() {
    let mut app = TestApp::new();
    let real_pickup = app.ctx.world.cities["chicago_il_us"]
        .locations
        .iter()
        .find(|l| !matches!(l.facility_type.as_str(), "travel_center" | "truck_parking"))
        .expect("Chicago shipper")
        .name
        .clone();
    let indy_pickup = app.ctx.world.cities["indianapolis_in_us"]
        .locations
        .iter()
        .find(|l| !matches!(l.facility_type.as_str(), "travel_center" | "truck_parking"))
        .expect("Indianapolis shipper")
        .name
        .clone();
    let mut leg2 = make_load("indianapolis_in_us", "columbus_oh_us", 175.0, 980.0, 10.0);
    leg2.origin_location = indy_pickup;
    let mut leg1 = make_load("chicago_il_us", "indianapolis_in_us", 185.0, 920.0, 10.0);
    leg1.origin_location = real_pickup;
    leg1.tour_next_leg = Some(Box::new(leg2.clone()));

    {
        let mut p = Profile::named_in("Tour Driver", "Chicago");
        p.career.deliveries = 12;
        p.career.reputation = 85.0;
        p.career.xp = ff_core::models::career::LEVEL_XP[9];
        app.ctx.profile = Some(p);
    }
    let board = JobBoardState::new(&app.ctx, vec![leg1]);
    app.push_state(board);
    let row = labels::<JobBoardState>(&app)[0].clone();
    assert!(row.contains("Planned two-load tour: next leg to "), "{row}");
    app.dispatch_to_state(&InputEvent::key(Key::F1));
    let detail_lines = labels::<JobDetailState>(&app);
    assert!(
        detail_lines
            .iter()
            .any(|l| l.starts_with("Planned two-load tour: next leg from ")),
        "{detail_lines:?}"
    );
    app.dispatch_to_state(&InputEvent::key(Key::Escape));

    // Pressing Enter on the tour offer opens TourOfferState with the two options.
    app.dispatch_to_state(&InputEvent::key(Key::Return));
    assert!(app
        .state()
        .is_some_and(|s| s.borrow().as_any().is::<TourOfferState>()));
    let tour_rows = labels::<TourOfferState>(&app);
    assert!(
        tour_rows[0].starts_with("Accept two-load tour ("),
        "{tour_rows:?}"
    );
    assert!(
        tour_rows[1].starts_with("Take first leg only ("),
        "{tour_rows:?}"
    );
    fn hours_state_of(app: &mut TestApp) -> String {
        let mut line = String::new();
        app.run_with_player_input(Some(1), |input, _| {
            line = input.hours_state();
            false
        });
        line
    }

    app.dispatch_to_state(&InputEvent::key(Key::Return));
    assert_eq!(
        ff_core::models::jobs::tour::planned_tour_state(profile(&app), None, Some(app.ctx.world)),
        PlannedTourState::FirstLegActive
    );
    assert!(hours_state_of(&mut app).contains("planned_tour=first_leg_active"));

    // Reset stack onto a real delivery drive between Chicago and Indianapolis with leg2 attached.
    let terminal = freight_fate::states::city::CityMenuState::new(&app.ctx, true);
    app.app.replace_state(terminal);
    let drive = a_drive_between(&mut app, "Chicago", "Indianapolis", "Tour Driver");
    drive_and_ctx(&drive, &mut app, |d, ctx| {
        d.job.tour_leg_number = 1;
        let mut raw_leg2 = leg2;
        raw_leg2.origin_spoken.clear();
        raw_leg2.destination_spoken.clear();
        d.job.tour_next_leg = Some(Box::new(raw_leg2));
        d.trip.truck.velocity_mps = 0.0;
        let p = ctx.profile.as_mut().unwrap();
        p.career.deliveries = 12;
        p.career.reputation = 85.0;
        p.career.xp = ff_core::models::career::LEVEL_XP[9];
    });

    app.app.push_state(FacilityArrivalState::with_drive(
        freight_fate::states::driving_menu_states::DriveRef::of(&drive),
    ));
    app.dispatch_to_state(&InputEvent::key(Key::Return));
    if app.state().is_some_and(|s| {
        s.borrow()
            .as_any()
            .is::<freight_fate::states::base::TimedMessageState>()
    }) {
        let remaining =
            with_state::<freight_fate::states::base::TimedMessageState, _>(&app, |s, _| {
                s.remaining
            });
        if let Some(state) = app.state() {
            state.borrow_mut().update(&mut app.ctx, remaining + 0.01);
        }
        app.ctx.run_deferred();
    }
    assert!(app
        .state()
        .is_some_and(|s| s.borrow().as_any().is::<ArrivalState>()));
    let arrival_lines = labels::<ArrivalState>(&app);
    assert!(
        arrival_lines
            .iter()
            .any(|l| l.contains("Second leg of your tour to ")
                && l.contains("Columbus")
                && !l.contains("columbus_oh_us")
                && l.contains("is waiting on the dispatch board.")),
        "{arrival_lines:?}"
    );
    assert!(hours_state_of(&mut app).contains("planned_tour=second_leg_waiting"));

    // Pop back to Indianapolis terminal and open the dispatch board: leg 2 is marked "Tour second leg:".
    app.dispatch_to_state(&InputEvent::key(Key::Escape));
    app.ctx.profile.as_mut().unwrap().hos.sleep();
    open_freight_market(&mut app.ctx);
    app.ctx.run_deferred();

    let board_rows = labels::<JobBoardState>(&app);
    assert!(
        board_rows
            .iter()
            .any(|row| row.starts_with("Tour second leg:")
                && row.contains("Columbus")
                && !row.contains("indianapolis_in_us")
                && !row.contains("columbus_oh_us")),
        "{board_rows:?}"
    );

    // Closing and reopening the board keeps the staged second leg waiting on the board.
    app.dispatch_to_state(&InputEvent::key(Key::Escape));
    assert!(hours_state_of(&mut app).contains("planned_tour=second_leg_waiting"));
    open_freight_market(&mut app.ctx);
    app.ctx.run_deferred();
    let reopened_rows = labels::<JobBoardState>(&app);
    assert!(
        reopened_rows
            .iter()
            .any(|row| row.starts_with("Tour second leg:") && row.contains("Columbus")),
        "{reopened_rows:?}"
    );

    app.dispatch_to_state(&InputEvent::key(Key::Return));
    assert!(hours_state_of(&mut app).contains("planned_tour=second_leg_active"));
}

#[test]
fn tomorrow_morning_pickup_guides_wait_at_facility_and_recovers_hos() {
    let mut app = TestApp::new();
    let mut p = Profile::named_in("Morning Waiter", "Chicago");
    p.business_status = COMPANY_DRIVER.to_string();
    p.game_hours = 19.0; // 6 PM Central
    p.fatigue = 50.0;
    p.hos.driving_min = 480.0;
    p.hos.duty_min = 600.0;
    app.ctx.profile = Some(p);

    let mut job = make_load("chicago_il_us", "milwaukee_wi_us", 92.0, 620.0, 8.0);
    job.ready_at_game_h = Some(32.0); // 7 AM Central tomorrow (13 hours later)

    let board = JobBoardState::new(&app.ctx, vec![job.clone()]);
    app.push_state(board);
    let row = labels::<JobBoardState>(&app)[0].clone();
    assert!(row.contains("Ready "), "{row}");
    app.dispatch_to_state(&InputEvent::key(Key::F1));
    let detail_lines = labels::<JobDetailState>(&app);
    assert!(
        detail_lines
            .iter()
            .any(|l| l.starts_with("Pickup window: ready ") && l.contains("13 hours")),
        "{detail_lines:?}"
    );

    let pickup = PickupFacilityState::new(&app.ctx, job, PickupOptions::default());
    app.app.replace_state(pickup);
    let rows = labels::<PickupFacilityState>(&app);
    assert!(
        rows[0].starts_with("Wait for pickup at "),
        "Wait row should lead pickup menu: {rows:?}"
    );

    app.clear_speech();
    app.dispatch_to_state(&InputEvent::key(Key::Down));
    app.dispatch_to_state(&InputEvent::key(Key::Return));
    assert!(
        app.main_lines()
            .iter()
            .any(|l| l.contains("freight is not ready until")),
        "{:?}",
        app.main_lines()
    );
    assert!(!with_state::<PickupFacilityState, _>(&app, |p, _| p.checked_in));

    app.clear_speech();
    app.dispatch_to_state(&InputEvent::key(Key::Up));
    app.dispatch_to_state(&InputEvent::key(Key::Return));
    let p = profile(&app);
    assert!((p.game_hours - 32.0).abs() < 1e-6);
    assert_eq!(p.hos.driving_min, 0.0);
    assert_eq!(p.hos.duty_min, 0.0);
    assert!(p.fatigue < 10.0);
    let rows_after = labels::<PickupFacilityState>(&app);
    assert_eq!(rows_after[0], "Check in at shipping office");
}

#[test]
fn owner_operator_job_details_carry_destination_market_and_lane_rate_off_the_row() {
    let mut app = TestApp::new();
    let mut p = Profile::named_in("Owner Board", "Chicago");
    p.business_status = INDEPENDENT_AUTHORITY.to_string();
    p.trailer_programs = vec!["dry_van".to_string()];
    p.market = ff_core::models::market::Market::with_seed(0);
    app.ctx.profile = Some(p);

    let mut job = make_load("chicago_il_us", "miami_fl_us", 1380.0, 8200.0, 36.0);
    job.lane_rate_mult = 1.15;
    let board = JobBoardState::new(&app.ctx, vec![job]);
    app.push_state(board);

    let row = labels::<JobBoardState>(&app)[0].clone();
    let expected_line = regional_market_line(
        "florida",
        day_of_year_from_calendar_hours(profile(&app).calendar_game_hours()),
        0,
        0,
    )
    .unwrap();
    // The row stays short: the market and lane rate are in Job details.
    assert!(!row.contains(&expected_line), "{row}");
    assert!(!row.contains("lane rate"), "{row}");

    app.dispatch_to_state(&InputEvent::key(Key::F1));
    let detail_lines = labels::<JobDetailState>(&app);
    assert!(
        detail_lines
            .iter()
            .any(|l| l == &format!("Destination market: {expected_line}")),
        "{detail_lines:?}"
    );
    assert!(
        detail_lines
            .iter()
            .any(|l| l == "Lane rate: pays about 15 percent above average for this corridor."),
        "{detail_lines:?}"
    );
    for line in &detail_lines {
        let lower = line.to_lowercase();
        assert!(
            !lower.contains("headhaul") && !lower.contains("backhaul") && !lower.contains("faf5"),
            "{line}"
        );
    }
}

#[test]
fn cycle_restart_warning_shows_only_under_realistic_and_adapts_to_canada() {
    let mut app = TestApp::new();
    let mut p = Profile::named_in("Cycle Restart", "Chicago");
    p.career.deliveries = 5;
    p.career.xp = ff_core::models::career::LEVEL_XP[9];
    // Only 3 hours left in 70h weekly cycle -> a 1,000-mile Denver run needs a 34h restart.
    p.hos.cycle_entries.push(CycleEntry {
        end_min: p.hos.cycle_clock_min,
        on_duty_min: 67.0 * 60.0,
    });
    app.ctx.profile = Some(p);
    app.ctx.settings.hos_mode = "realistic".to_string();

    let mut us_job = make_load("chicago_il_us", "denver_co_us", 1000.0, 5600.0, 60.0);
    us_job.deadline_covers_restart = true;
    let us_board = JobBoardState::new(&app.ctx, vec![us_job.clone()]);
    app.push_state(us_board);
    let row = labels::<JobBoardState>(&app)[0].clone();
    assert!(
        row.contains("Requires a 34-hour restart along the way."),
        "{row}"
    );
    app.dispatch_to_state(&InputEvent::key(Key::F1));
    let detail = labels::<JobDetailState>(&app);
    assert!(
        detail
            .iter()
            .any(|l| l == "Requires a 34-hour restart along the way."),
        "{detail:?}"
    );

    // Under Relaxed HOS, no 34-hour restart warning ever appears.
    app.ctx.settings.hos_mode = "relaxed".to_string();
    let relaxed_board = JobBoardState::new(&app.ctx, vec![us_job]);
    app.app.replace_state(relaxed_board);
    let relaxed_row = labels::<JobBoardState>(&app)[0].clone();
    assert!(
        !relaxed_row.contains("restart along the way"),
        "{relaxed_row}"
    );

    // Under Canadian rules in Realistic HOS, speaks 36-hour restart.
    app.ctx.settings.hos_mode = "realistic".to_string();
    let mut ca = Profile::named_in("Canada Restart", "Toronto");
    ca.career.deliveries = 5;
    ca.career.xp = ff_core::models::career::LEVEL_XP[9];
    ca.hos.rules = HosRules::CanadaSouth60;
    ca.hos.cycle_entries.push(CycleEntry {
        end_min: ca.hos.cycle_clock_min,
        on_duty_min: 67.0 * 60.0,
    });
    app.ctx.profile = Some(ca);
    let mut ca_job = make_load("toronto_on_ca", "winnipeg_mb_ca", 1300.0, 6800.0, 72.0);
    ca_job.deadline_covers_restart = true;
    let ca_board = JobBoardState::new(&app.ctx, vec![ca_job]);
    app.app.replace_state(ca_board);
    let ca_row = labels::<JobBoardState>(&app)[0].clone();
    assert!(
        ca_row.contains("Requires a 36-hour restart along the way."),
        "{ca_row}"
    );
}

#[test]
fn stop_plan_sleep_checks_cycle_limit_in_realistic_and_ignores_it_in_relaxed() {
    let mut app = TestApp::new();
    let drive = a_drive_between(&mut app, "Buffalo", "Albany", "Cycle Planner");
    app.ctx.settings.hos_planning_hints = true;
    app.ctx.settings.hos_mode = "realistic".to_string();

    let mut break_stop = RoadStop::new("Break Plaza", 30.0, "travel_center");
    break_stop.actions = vec!["break".into()];
    break_stop.parking = "confirmed".into();
    let mut comfort_sleep = RoadStop::new("Sleep Haven", 65.0, "travel_center");
    comfort_sleep.actions = vec!["sleep".into()];
    comfort_sleep.parking = "confirmed".into();
    let mut late_sleep = RoadStop::new("Last Chance", 105.0, "travel_center");
    late_sleep.actions = vec!["sleep".into()];
    late_sleep.parking = "confirmed".into();

    drive_and_ctx(&drive, &mut app, |d, ctx| {
        d.departure_checked = true;
        d.trip.position_mi = 10.0;
        d.trip.truck.velocity_mps = 25.0;
        d.trip.stops = vec![
            break_stop.clone(),
            comfort_sleep.clone(),
            late_sleep.clone(),
        ];
        let hos = &mut ctx.profile.as_mut().unwrap().hos;
        hos.since_break_min = 445.0;
        hos.driving_min = 60.0;
        hos.duty_min = 60.0;
        hos.cycle_entries.push(CycleEntry {
            end_min: hos.cycle_clock_min,
            on_duty_min: 70.0 * 60.0 - 110.0,
        });
        d.plan_stop_for(ctx, StopPlanPurpose::Sleep);
        assert_eq!(d.trip.planned_stop().unwrap().name, "Sleep Haven");
    });

    app.clear_speech();
    drive_and_ctx(&drive, &mut app, |d, ctx| {
        d.trip.planned_stop_key = None;
        d.selected_stop_key = None;
        let hos = &mut ctx.profile.as_mut().unwrap().hos;
        hos.cycle_entries[0].on_duty_min = 70.0 * 60.0 - 5.0;
        d.plan_stop_for(ctx, StopPlanPurpose::Sleep);
    });
    let realistic_said = app.main_lines().join(" ");
    assert!(
        realistic_said.contains("none is reachable before your weekly hours run out"),
        "{realistic_said}"
    );

    app.clear_speech();
    app.ctx.settings.hos_mode = "relaxed".to_string();
    drive_and_ctx(&drive, &mut app, |d, ctx| {
        d.trip.planned_stop_key = None;
        d.selected_stop_key = None;
        d.plan_stop_for(ctx, StopPlanPurpose::Sleep);
    });
    let relaxed_said = app.main_lines().join(" ");
    assert!(
        !relaxed_said.contains("cycle limit"),
        "relaxed mode must ignore cycle limit: {relaxed_said}"
    );
    assert!(
        relaxed_said.contains("Sleep stop planned"),
        "{relaxed_said}"
    );
}
