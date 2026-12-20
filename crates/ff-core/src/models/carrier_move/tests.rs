use super::*;
use crate::data::world::get_world;
use crate::models::business_constants::LEASED_OWNER_OPERATOR;
use crate::models::career::LEVEL_XP;
use crate::models::enforcement::LAST_CHANCE_CARRIER_NAME;
use crate::models::profile::Profile;
use crate::models::start_options::DEFAULT_START_KEY;
use CarrierMoveStatus::{Available, Blocked, Unavailable};

fn trainee(level: i64) -> Profile {
    let mut p = Profile::named_in("Trainee", "Milwaukee");
    p.carrier_key = LAST_CHANCE_CARRIER_KEY.to_string();
    p.carrier_name = LAST_CHANCE_CARRIER_NAME.to_string();
    p.career.xp = LEVEL_XP[(level - 1) as usize];
    p.career.reputation = 50.0;
    p
}

#[test]
fn a_new_trainee_is_told_the_level_it_takes() {
    assert_eq!(
        carrier_move_status(&trainee(1)),
        Blocked(vec!["Reach level 4: Regional Company Driver.".to_string()])
    );
}

#[test]
fn a_trainee_at_the_regional_level_in_good_standing_can_move() {
    assert_eq!(carrier_move_status(&trainee(MOVE_UP_LEVEL)), Available);
}

#[test]
fn a_driver_let_go_must_rebuild_trust_first() {
    let mut p = trainee(12);
    p.career.reputation = 20.0;
    assert_eq!(
        carrier_move_status(&p),
        Blocked(vec![
            "Bring dispatch trust back to full with clean on-time runs.".to_string()
        ])
    );
}

#[test]
fn an_unsettled_pay_advance_holds_the_move() {
    let mut p = trainee(MOVE_UP_LEVEL);
    p.pay_advance = 400.0;
    assert_eq!(
        carrier_move_status(&p),
        Blocked(vec![
            "Settle the pay advance on your current load.".to_string()
        ])
    );
}

#[test]
fn any_employed_company_driver_can_look_for_work() {
    let mut northstar = trainee(1);
    northstar.carrier_key = DEFAULT_START_KEY.to_string();
    assert_eq!(carrier_move_status(&northstar), Available);

    let mut leased = trainee(MOVE_UP_LEVEL);
    leased.business_status = LEASED_OWNER_OPERATOR.to_string();
    assert_eq!(carrier_move_status(&leased), Unavailable);
    northstar.carrier_key.clear();
    northstar.carrier_name.clear();
    assert_eq!(carrier_move_status(&northstar), Unavailable);
}

#[test]
fn the_move_up_list_is_the_other_carriers_that_hire_at_home() {
    let world = get_world();
    let openings = carrier_move_openings(&trainee(MOVE_UP_LEVEL), world);
    let keys: Vec<&str> = openings
        .iter()
        .filter(|o| !o.moves_home)
        .map(|o| o.carrier.key.as_str())
        .collect();
    // The other nationals and the regionals whose radius reaches
    // Milwaukee; never the training fleet, Prairie Link (out of range) or a
    // local or Alaska carrier.
    for key in [
        "northstar",
        "summit_value",
        "olentangy_valley",
        "loonwater_regional",
        "winterset_refrigerated",
        "double_springs_linehaul",
        "open_hearth_flatbed",
        "tahquamenon_freight",
        "kishwaukee_transport",
        "shiawassee_freight",
    ] {
        assert!(keys.contains(&key), "missing {key}: {keys:?}");
    }
    assert!(!keys.contains(&"prairie_link"));
    assert!(!openings
        .iter()
        .any(|o| o.carrier.key == LAST_CHANCE_CARRIER_KEY));
}

#[test]
fn moving_changes_the_carrier_and_keeps_the_career() {
    let world = get_world();
    let mut p = trainee(6);
    p.home_city = "milwaukee_wi_us".to_string();
    p.set_money(3_210.0);
    let xp = p.career.xp;
    let option = carrier_move_openings(&p, world)
        .into_iter()
        .find(|o| o.carrier.key == "loonwater_regional")
        .unwrap();
    let terminal = &option.terminal_city;
    let line = apply_carrier_move(&mut p, world, &option).unwrap();
    assert_eq!(p.carrier_key, "loonwater_regional");
    assert_eq!(p.carrier_name, option.carrier.name);
    assert!(p.dispatch_board_cache.is_none());
    assert_eq!(p.career.xp, xp);
    assert_eq!(p.money(), 3_210.0);
    assert_eq!(&p.home_terminal_city, terminal);
    assert_eq!(&p.current_city, terminal);
    assert_eq!(p.driver_home_city(), option.home_city);
    assert_eq!(
        line,
        format!(
            "{} hires you away from Great Lakes Training Transport. Your level and record \
             come with you. You start at their {} terminal, where your assigned truck is \
             waiting.",
            option.carrier.name,
            world.spoken_city(terminal, None)
        )
    );
}

#[test]
fn a_move_starts_with_a_fresh_truck_even_if_both_carriers_use_the_same_model() {
    let world = get_world();
    let mut p = Profile::named_in("Driver", "Chicago");
    let truck = p.active_truck_key();
    let opening = carrier_move_openings(&p, world)
        .into_iter()
        .find(|o| {
            let mut hired = p.clone();
            hired.join_carrier_opening(o);
            hired.active_truck_key() == truck
        })
        .unwrap();
    p.provision_truck_condition(&truck, None);
    let full_tank = p.truck_fuel_gal();
    p.set_truck_fuel_gal(1.0);
    p.set_tire_wear_pct(40.0);
    p.set_truck_damage_pct(25.0);

    assert!(apply_carrier_move(&mut p, world, &opening).is_some());
    assert_eq!(p.active_truck_key(), truck);
    assert_eq!(p.truck_fuel_gal(), full_tank);
    assert_eq!(p.tire_wear_pct(), 0.0);
    assert_eq!(p.truck_damage_pct(), 0.0);
}

#[test]
fn a_nearby_move_keeps_a_legacy_drivers_effective_home() {
    let world = get_world();
    let mut p = Profile::named_in("Driver", "Chicago");
    assert!(p.home_city.is_empty());
    let home = p.driver_home_city();
    let opening = carrier_move_openings(&p, world)
        .into_iter()
        .find(|o| !o.moves_home && o.terminal_city != home)
        .unwrap();
    assert!(apply_carrier_move(&mut p, world, &opening).is_some());
    assert_eq!(p.driver_home_city(), home);
    assert_eq!(p.home_terminal_city, opening.terminal_city);
}

#[test]
fn a_fallback_driver_needs_to_rebuild_reputation_before_leaving() {
    let world = get_world();
    let mut p = Profile::named_in("Driver", "Chicago");
    p.career.reputation = REPUTATION_TERMINATION - 1.0;
    p.take_fallback_after_let_go(DEFAULT_START_KEY).unwrap();
    assert_ne!(p.carrier_key, LAST_CHANCE_CARRIER_KEY);
    assert!(!crate::models::enforcement::carrier_termination_due(&p));
    assert_eq!(
        carrier_move_status(&p),
        Blocked(vec![
            "Rebuild dispatch trust with clean on-time runs.".to_string()
        ])
    );
    p.career.reputation = REPUTATION_TERMINATION;
    let opening = carrier_move_openings(&p, world).remove(0);
    assert!(apply_carrier_move(&mut p, world, &opening).is_some());
    assert!(p.driving_record.sufferance_carrier_key.is_empty());
}

#[test]
fn a_fallback_driver_at_the_debt_ceiling_cannot_accept_a_reviewed_offer() {
    use crate::models::solvency::company_termination_due;

    let world = get_world();
    let mut p = Profile::named_in("Driver", "Chicago");
    p.take_fallback_after_let_go(DEFAULT_START_KEY).unwrap();
    assert_ne!(p.carrier_key, LAST_CHANCE_CARRIER_KEY);
    let opening = carrier_move_openings(&p, world).remove(0);
    let ceiling = company_debt_ceiling(&p);
    p.set_money(-ceiling);
    assert!(!company_termination_due(&p));
    let mut unprotected = p.clone();
    unprotected.join_carrier_opening(&opening);
    assert!(company_termination_due(&unprotected));

    assert_eq!(
        carrier_move_status(&p),
        Blocked(vec!["Pay down what you owe.".to_string()])
    );
    assert!(apply_carrier_move(&mut p, world, &opening).is_none());
    assert_eq!(p.driving_record.sufferance_carrier_key, p.carrier_key);

    p.set_money(-(ceiling - 1.0));
    assert!(apply_carrier_move(&mut p, world, &opening).is_some());
    assert!(!company_termination_due(&p));
}

#[test]
fn a_load_or_suspended_cdl_blocks_even_an_offer_already_reviewed() {
    let world = get_world();
    let mut p = Profile::named_in("Driver", "Chicago");
    let opening = carrier_move_openings(&p, world).remove(0);
    p.active_trip = Some(serde_json::json!({}));
    assert_eq!(
        carrier_move_status(&p),
        Blocked(vec![
            "Finish your current load before changing carriers.".to_string()
        ])
    );
    assert_eq!(apply_carrier_move(&mut p, world, &opening), None);
    p.active_trip = None;
    p.driving_record.suspended_until_h = p.game_hours + 100.0;
    assert_eq!(
        carrier_move_status(&p),
        Blocked(vec!["Hold a clear CDL.".to_string()])
    );
    assert_eq!(apply_carrier_move(&mut p, world, &opening), None);
    assert_eq!(p.carrier_key, DEFAULT_START_KEY);
}

#[test]
fn a_cross_border_move_uses_the_new_terminal_restart_rules_immediately() {
    use crate::sim::hos::{HosRules, RestartOffer};

    let world = get_world();
    let mut p = Profile::named_in("Driver", "Chicago");
    p.hos.on_duty(60.0 * 60.0);
    assert_eq!(
        p.hos.restart_offer("realistic"),
        RestartOffer::Fresh { hours: 34 }
    );
    let canada = carrier_move_openings(&p, world)
        .into_iter()
        .find(|o| o.carrier.key == "speed_river_freight")
        .unwrap();
    assert!(apply_carrier_move(&mut p, world, &canada).is_some());
    assert_eq!(p.hos.rules, HosRules::CanadaSouth60);
    assert_eq!(p.hos.cycle_used_min(), 60.0 * 60.0);
    assert_eq!(
        p.hos.restart_offer("realistic"),
        RestartOffer::Fresh { hours: 36 }
    );
}

#[test]
fn a_driver_can_relocate_across_the_border_in_both_directions() {
    let world = get_world();
    let mut p = Profile::named_in("Driver", "Chicago");
    let from_us = carrier_move_openings(&p, world);
    let canada = from_us
        .iter()
        .find(|o| o.carrier.key == "speed_river_freight")
        .unwrap();
    assert!(canada.moves_home);
    assert!(apply_carrier_move(&mut p, world, canada).is_some());
    assert_eq!(p.base_country(), "CA");
    assert_eq!(p.home_city, canada.home_city);
    assert_eq!(p.current_city, canada.terminal_city);
    let from_ca = carrier_move_openings(&p, world);
    let us = from_ca
        .iter()
        .find(|o| o.carrier.key == DEFAULT_START_KEY)
        .unwrap();
    assert!(us.moves_home);
    assert!(apply_carrier_move(&mut p, world, us).is_some());
    assert_eq!(p.base_country(), "US");
    assert_eq!(p.home_city, us.home_city);
}

#[test]
fn carrier_picker_transitions_keep_review_and_relocation_separate() {
    use CarrierMoveEvent::*;
    use CarrierMovePage::{Browse, Confirm};
    use OpeningScope::{KeepHome, Relocate as Moving};

    let p = trainee(MOVE_UP_LEVEL);
    let openings = carrier_move_openings(&p, get_world());
    let nearby = openings.iter().find(|o| !o.moves_home).unwrap();
    let distant = openings.iter().find(|o| o.moves_home).unwrap();
    for (page, event, expected) in [
        (Browse(KeepHome), Relocate, Some(Browse(Moving))),
        (Browse(Moving), Back, Some(Browse(KeepHome))),
        (Browse(KeepHome), Back, None),
        (Browse(KeepHome), Review(distant.clone()), None),
        (
            Browse(KeepHome),
            Review(nearby.clone()),
            Some(Confirm(KeepHome, nearby.clone())),
        ),
        (
            Browse(Moving),
            Review(distant.clone()),
            Some(Confirm(Moving, distant.clone())),
        ),
        (Confirm(Moving, distant.clone()), Back, Some(Browse(Moving))),
    ] {
        assert_eq!(page.next(event), expected);
    }
}
