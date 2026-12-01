//! Business status: moving between carriers.

use crate::states_city_support::*;
use ff_core::models::business::LEASED_OWNER_OPERATOR;
use ff_core::models::career::LEVEL_XP;
use ff_core::models::carrier_move::MOVE_UP_LEVEL;
use ff_core::models::enforcement::{LAST_CHANCE_CARRIER_KEY, LAST_CHANCE_CARRIER_NAME};
use freight_fate::app::testing::TestApp;
use freight_fate::states::base::Key;
use freight_fate::states::city::{BusinessStatusState, CityMenuState};
use freight_fate::states::city_business::CarrierMoveState;

fn at_training_fleet(app: &mut TestApp, level: i64) {
    career(app, "Trainee", "Milwaukee");
    let p = profile_mut(app);
    p.carrier_key = LAST_CHANCE_CARRIER_KEY.to_string();
    p.carrier_name = LAST_CHANCE_CARRIER_NAME.to_string();
    p.career.xp = LEVEL_XP[(level - 1) as usize];
    p.career.reputation = 50.0;
}

#[test]
fn a_new_trainee_hears_what_the_move_still_needs() {
    let mut app = TestApp::new();
    at_training_fleet(&mut app, 1);
    app.push_state(BusinessStatusState::new());
    let rows = labels::<BusinessStatusState>(&app);
    assert!(
        !rows.iter().any(|t| t.starts_with("Move to Northstar")),
        "{rows:?}"
    );
    app.clear_speech();
    select::<BusinessStatusState>(&mut app, "Move to another carrier: locked");
    assert!(app
        .main_lines()
        .iter()
        .any(|l| l == "Move to another carrier. Reach level 4: Regional Company Driver."));
    assert_eq!(profile(&app).carrier_key, LAST_CHANCE_CARRIER_KEY);
}

#[test]
fn a_qualified_trainee_can_review_and_accept_an_offer() {
    let mut app = TestApp::new();
    at_training_fleet(&mut app, MOVE_UP_LEVEL);
    profile_mut(&mut app).dispatch_board_cache = Some(serde_json::json!({"old": true}));
    let terminal = CityMenuState::new(&app.ctx, false);
    app.push_state(terminal);
    select::<CityMenuState>(&mut app, "Business status");
    select::<BusinessStatusState>(&mut app, "Move to another carrier");
    let rows = labels::<CarrierMoveState>(&app);
    for carrier in [
        "Northstar Freight Lines",
        "Des Plaines River Cartage",
        "Summit Value Logistics",
    ] {
        assert!(
            rows.iter()
                .any(|t| t.starts_with(&format!("Move to {carrier}"))),
            "{rows:?}"
        );
    }
    // Only carriers that hire where the driver lives, and never the fleet
    // they are leaving.
    assert!(
        !rows
            .iter()
            .any(|t| t.contains(LAST_CHANCE_CARRIER_NAME) || t.contains("Prairie Link")),
        "{rows:?}"
    );

    app.clear_speech();
    select::<CarrierMoveState>(&mut app, "Move to Summit Value Logistics");
    assert_eq!(profile(&app).carrier_key, LAST_CHANCE_CARRIER_KEY);
    // The first press names where the truck will start, before a move that
    // cannot be undone (R1 review, 2026-11-22).
    assert!(
        app.main_lines()
            .iter()
            .any(|l| l
                .contains("Summit Value Logistics: national carrier, hires into its Milwaukee")),
        "{:?}",
        app.main_lines()
    );
    assert!(current_label::<CarrierMoveState>(&app).contains("Keep my current carrier"));

    app.clear_speech();
    select::<CarrierMoveState>(&mut app, "Accept offer and move");
    let p = profile(&app);
    assert_eq!(p.carrier_key, "summit_value");
    assert_eq!(p.carrier_name, "Summit Value Logistics");
    assert!(p.dispatch_board_cache.is_none());
    assert!(app
        .main_lines()
        .iter()
        .any(|l| l.starts_with("Summit Value Logistics hires you away from Great Lakes")));
    select::<CityMenuState>(&mut app, "Business status");
    select::<BusinessStatusState>(&mut app, "Move to another carrier");
    let rows = labels::<CarrierMoveState>(&app);
    assert!(
        !rows.iter().any(|t| t.contains("Summit Value Logistics")),
        "{rows:?}"
    );
}

#[test]
fn a_driver_at_another_carrier_can_cancel_then_accept_a_cross_border_offer() {
    let mut app = TestApp::new();
    career(&mut app, "Northstar Driver", "Chicago");
    let original_home = profile(&app).driver_home_city();
    let terminal = CityMenuState::new(&app.ctx, false);
    app.push_state(terminal);
    select::<CityMenuState>(&mut app, "Business status");
    select::<BusinessStatusState>(&mut app, "Move to another carrier");
    let rows = labels::<CarrierMoveState>(&app);
    assert!(
        !rows.iter().any(|t| t.contains("Speed River Freight")),
        "{rows:?}"
    );
    select::<CarrierMoveState>(&mut app, "Look for work with relocation");
    app.clear_speech();
    select::<CarrierMoveState>(&mut app, "Speed River Freight");
    assert!(
        app.main_lines()
            .iter()
            .any(|l| l.contains("moves your home to")),
        "{:?}",
        app.main_lines()
    );
    key(&mut app, Key::Return);
    assert_eq!(profile(&app).carrier_key, "northstar");
    assert_eq!(profile(&app).driver_home_city(), original_home);
    select::<CarrierMoveState>(&mut app, "Speed River Freight");
    select::<CarrierMoveState>(&mut app, "Accept offer and move");
    assert_eq!(profile(&app).carrier_key, "speed_river_freight");
    assert_eq!(profile(&app).base_country(), "CA");
    assert_ne!(profile(&app).driver_home_city(), original_home);
}

#[test]
fn an_active_load_locks_the_carrier_move() {
    let mut app = TestApp::new();
    career(&mut app, "Northstar Driver", "Chicago");
    profile_mut(&mut app).active_trip = Some(serde_json::json!({}));
    app.push_state(BusinessStatusState::new());
    app.clear_speech();
    select::<BusinessStatusState>(&mut app, "Move to another carrier: locked");
    assert!(app
        .main_lines()
        .iter()
        .any(|l| l.contains("Finish your current load before changing carriers.")));
}

#[test]
fn an_owner_operator_leased_to_the_training_fleet_sees_no_move_rows() {
    let mut app = TestApp::new();
    at_training_fleet(&mut app, MOVE_UP_LEVEL);
    {
        let p = profile_mut(&mut app);
        p.business_status = LEASED_OWNER_OPERATOR.to_string();
        p.owned_trucks = vec!["rig".to_string()];
    }
    app.push_state(BusinessStatusState::new());
    let rows = labels::<BusinessStatusState>(&app);
    assert!(!rows.iter().any(|t| t.starts_with("Move to")), "{rows:?}");
}
