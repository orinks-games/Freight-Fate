//! An independent's Canadian authority on the profile: eligibility, the
//! clock, leaving own authority, old saves, and the boards it decides.

use serde_json::Value;

use super::tests::with_data_dir;
use super::*;
use crate::data::world::get_world;
use crate::models::border_authority::{
    BorderAuthority, BORDER_AUTHORITY_FEE, BORDER_AUTHORITY_WAIT_DAYS,
};
use crate::models::business_stage::{BusinessEvent, BusinessStage};
use crate::models::jobs::{reachable_cities_with, Job, JobBoard, OfferOptions};

/// An independent with plenty of cash, a clean record, out of `city`.
fn independent(carrier: &str, city: &str) -> Profile {
    let mut p = Profile::named_in("Indie", city);
    p.carrier_key = carrier.to_string();
    p.set_business_stage(BusinessStage::OwnAuthority);
    p.set_money(60_000.0);
    p
}

fn eligibility(p: &Profile) -> (bool, Vec<String>) {
    border_authority_eligibility(p)
}

#[test]
fn filing_rechecks_funds_before_starting_the_wait() {
    let mut p = independent("northstar", "Chicago");
    p.set_money(BORDER_AUTHORITY_FEE - 1.0);
    assert_eq!(p.apply_for_border_authority(), None);
    assert_eq!(p.border_authority, BorderAuthority::NotHeld);
    assert_eq!(p.money(), BORDER_AUTHORITY_FEE - 1.0);
}

#[test]
fn eligible_with_the_fee_a_clear_cdl_and_a_clean_record() {
    let p = independent("northstar", "seattle_wa_us");
    assert_eq!(eligibility(&p), (true, Vec::new()));
}

#[test]
fn short_of_the_fee_names_it() {
    let mut p = independent("northstar", "seattle_wa_us");
    p.set_money(BORDER_AUTHORITY_FEE - 1.0);
    let (ok, reasons) = eligibility(&p);
    assert!(!ok);
    assert_eq!(reasons, vec!["Have 2,500 dollars for the application."]);
}

#[test]
fn a_suspended_cdl_names_the_day_it_clears() {
    let mut p = independent("northstar", "seattle_wa_us");
    p.driving_record.suspended_until_h = p.game_hours + 72.0;
    let (ok, reasons) = eligibility(&p);
    assert!(!ok);
    assert_eq!(reasons.len(), 1, "{reasons:?}");
    assert!(
        reasons[0].starts_with("Your CDL is suspended until ") && reasons[0].ends_with('.'),
        "{reasons:?}"
    );
}

#[test]
fn a_major_offense_names_the_day_the_disqualification_clears() {
    let mut p = independent("northstar", "seattle_wa_us");
    p.driving_record.suspended_until_h = p.game_hours + 72.0;
    p.driving_record.suspension_reason = crate::models::enforcement::SUSPENSION_MAJOR.to_string();
    let (ok, reasons) = eligibility(&p);
    assert!(!ok);
    assert_eq!(reasons.len(), 1, "{reasons:?}");
    assert!(
        reasons[0].starts_with("Your CDL is disqualified until ") && reasons[0].ends_with('.'),
        "{reasons:?}"
    );
}

#[test]
fn a_lifetime_disqualification_names_no_day_and_never_opens_the_row() {
    let mut p = independent("northstar", "seattle_wa_us");
    p.driving_record.lifetime_disqualified = true;
    // No dated suspension at all: the lifetime flag alone keeps it closed.
    p.driving_record.suspended_until_h = 0.0;
    let (ok, reasons) = eligibility(&p);
    assert!(!ok);
    assert_eq!(reasons, vec!["Your CDL is disqualified for life."]);
}

#[test]
fn a_record_over_the_review_floor_names_the_day_it_clears() {
    let mut p = independent("northstar", "seattle_wa_us");
    for _ in 0..4 {
        p.driving_record.record_citation_at(100.0, p.game_hours);
    }
    let (ok, reasons) = eligibility(&p);
    assert!(!ok);
    assert_eq!(reasons.len(), 1, "{reasons:?}");
    assert!(
        reasons[0].starts_with("Your record holds the application back until "),
        "{reasons:?}"
    );
}

#[test]
fn every_reason_at_once_speaks_in_order() {
    let mut p = independent("northstar", "seattle_wa_us");
    p.set_money(0.0);
    p.driving_record.suspended_until_h = p.game_hours + 72.0;
    for _ in 0..4 {
        p.driving_record.record_citation_at(100.0, p.game_hours);
    }
    let (ok, reasons) = eligibility(&p);
    assert!(!ok);
    assert_eq!(reasons.len(), 3);
    assert!(reasons[0].starts_with("Have "));
    assert!(reasons[1].starts_with("Your CDL"));
    assert!(reasons[2].starts_with("Your record"));
}

#[test]
fn only_a_driver_at_own_authority_with_nothing_filed_may_apply() {
    let mut leased = independent("northstar", "seattle_wa_us");
    leased.set_business_stage(BusinessStage::LeasedOn);
    assert!(!eligibility(&leased).0);
    let mut filed = independent("northstar", "seattle_wa_us");
    filed.apply_for_border_authority().unwrap();
    assert!(!eligibility(&filed).0);
}

#[test]
fn applying_pays_the_fee_and_approval_comes_at_the_hour_once() {
    let mut p = independent("northstar", "seattle_wa_us");
    p.dispatch_board_cache = Some(Value::Null);
    let left = p.apply_for_border_authority().unwrap();
    assert_eq!(left, 60_000.0 - BORDER_AUTHORITY_FEE);
    assert!(p.dispatch_board_cache.is_none());
    let ready = p.game_hours + BORDER_AUTHORITY_WAIT_DAYS * 24.0;
    assert_eq!(
        p.border_authority,
        BorderAuthority::Pending { ready_at_h: ready }
    );
    // A second application changes nothing and charges nothing.
    assert_eq!(p.apply_for_border_authority(), None);
    assert_eq!(p.money(), left);

    p.game_hours = ready - 1.0;
    assert_eq!(p.approve_border_authority_if_due(false), None);
    assert!(matches!(
        p.border_authority,
        BorderAuthority::Pending { .. }
    ));

    p.game_hours = ready;
    p.dispatch_board_cache = Some(Value::Null);
    assert_eq!(
        p.approve_border_authority_if_due(false).as_deref(),
        Some("Canadian authority approved. Dispatch now lists loads into Canada.")
    );
    assert_eq!(p.border_authority, BorderAuthority::Held);
    assert!(p.dispatch_board_cache.is_none());
    assert_eq!(p.approve_border_authority_if_due(false), None);
}

#[test]
fn an_approval_heard_at_settlement_is_repeated_at_the_next_terminal() {
    let mut p = independent("northstar", "seattle_wa_us");
    p.apply_for_border_authority().unwrap();
    p.game_hours += BORDER_AUTHORITY_WAIT_DAYS * 24.0;
    assert!(p.approve_border_authority_if_due(true).is_some());
    assert_eq!(
        p.career.take_unacknowledged_grants(),
        vec!["Canadian authority approved. Dispatch now lists loads into Canada."]
    );
    assert!(p.career.take_unacknowledged_grants().is_empty());
}

#[test]
fn a_canadian_based_independent_hears_us_authority() {
    let mut p = independent("longspur_owner_operator", "regina_sk_ca");
    assert_eq!(p.base_country(), "CA");
    assert_eq!(p.border_authority_noun(), "US authority");
    p.apply_for_border_authority().unwrap();
    p.game_hours += BORDER_AUTHORITY_WAIT_DAYS * 24.0;
    assert_eq!(
        p.approve_border_authority_if_due(false).as_deref(),
        Some("US authority approved. Dispatch now lists loads into the United States.")
    );
}

#[test]
fn leaving_own_authority_ends_it_pending_or_held() {
    for event in [BusinessEvent::ReturnToCompany, BusinessEvent::Repossessed] {
        let mut pending = independent("northstar", "seattle_wa_us");
        pending.apply_for_border_authority().unwrap();
        pending.apply_business_event(event).unwrap();
        assert_eq!(
            pending.border_authority,
            BorderAuthority::NotHeld,
            "{event:?}"
        );

        let mut held = independent("northstar", "seattle_wa_us");
        held.border_authority = BorderAuthority::Held;
        held.apply_business_event(event).unwrap();
        assert_eq!(held.border_authority, BorderAuthority::NotHeld, "{event:?}");
    }
}

#[test]
fn activating_own_authority_starts_not_held() {
    let mut p = independent("northstar", "seattle_wa_us");
    p.set_business_stage(BusinessStage::LeasedOnPrepared);
    p.apply_business_event(BusinessEvent::ActivateAuthority)
        .unwrap();
    assert_eq!(p.border_authority, BorderAuthority::NotHeld);
    assert!(!p.lane_authority().crosses);
}

#[test]
fn the_lane_law_reads_the_profile_only_at_own_authority() {
    let mut p = independent("great_lakes_training", "seattle_wa_us");
    assert!(!p.lane_authority().crosses);
    p.border_authority = BorderAuthority::Held;
    assert!(p.lane_authority().crosses);
    // Leased, the carrier decides whatever the field says.
    let mut leased = independent("great_lakes_training", "seattle_wa_us");
    leased.set_business_stage(BusinessStage::LeasedOn);
    leased.border_authority = BorderAuthority::Held;
    assert!(!leased.lane_authority().crosses);
    let mut northstar = independent("northstar", "seattle_wa_us");
    northstar.set_business_stage(BusinessStage::LeasedOn);
    assert!(northstar.lane_authority().crosses);
}

// -- saves -------------------------------------------------------------------------------

fn round_trip_without_field(p: &Profile) -> Profile {
    let mut data = p.to_dict();
    data.remove("border_authority");
    data.remove("border_authority_ready_h");
    data.remove(SIGNATURE_FIELD);
    Profile::from_dict(&data)
}

#[test]
fn every_state_round_trips_through_a_save() {
    with_data_dir(|_| {
        for state in [
            BorderAuthority::NotHeld,
            BorderAuthority::Pending { ready_at_h: 321.5 },
            BorderAuthority::Held,
        ] {
            let mut p = independent("northstar", "seattle_wa_us");
            p.border_authority = state;
            let path = p.save().unwrap();
            assert_eq!(Profile::load(&path).unwrap().border_authority, state);
        }
    });
}

#[test]
fn an_old_save_at_own_authority_loads_held() {
    with_data_dir(|_| {
        let p = independent("great_lakes_training", "seattle_wa_us");
        assert_eq!(
            round_trip_without_field(&p).border_authority,
            BorderAuthority::Held
        );
    });
}

#[test]
fn an_old_save_leased_or_company_loads_not_held() {
    with_data_dir(|_| {
        let mut leased = independent("northstar", "seattle_wa_us");
        leased.set_business_stage(BusinessStage::LeasedOn);
        assert_eq!(
            round_trip_without_field(&leased).border_authority,
            BorderAuthority::NotHeld
        );
        let company = Profile::named("Company");
        assert_eq!(
            round_trip_without_field(&company).border_authority,
            BorderAuthority::NotHeld
        );
    });
}

#[test]
fn an_unknown_value_reads_as_absent() {
    with_data_dir(|_| {
        let p = independent("northstar", "seattle_wa_us");
        let mut data = p.to_dict();
        data.insert("border_authority".into(), Value::from("approved"));
        assert_eq!(
            Profile::from_dict(&data).border_authority,
            BorderAuthority::Held
        );
    });
}

// -- boards ------------------------------------------------------------------------------

/// Whether a load leaves the United States on the way: a Canadian end, or
/// a lower 48 to Alaska run (every road crosses Canada).
fn leaves_the_country(job: &Job, origin_in_alaska: bool) -> bool {
    let world = get_world();
    let country = |key: &str| {
        world
            .city(key)
            .map(|c| (c.country.clone(), c.state_code.clone()))
            .unwrap_or_default()
    };
    let (oc, os) = country(&job.origin);
    let (dc, ds) = country(&job.destination);
    oc != dc || ((os == "AK") != (ds == "AK")) || (origin_in_alaska && ds != "AK")
}

/// Loads that leave the country on 200 boards for this profile.
fn border_loads(p: &Profile, city: &str) -> usize {
    let world = get_world();
    let mut count = 0;
    for seed in 0..200 {
        let jobs = JobBoard::seeded(world, seed).offers(
            city,
            &["doubles", "tanker", "hazmat"],
            OfferOptions {
                count: 9,
                level: 20,
                carrier_key: Some(&p.carrier_key),
                direct_freight: true,
                lane_authority: Some(p.lane_authority()),
                ..Default::default()
            },
        );
        // The Alaska ferry from Bellingham sails to Ketchikan without
        // entering Canada, so its loads need no border authority.
        count += jobs
            .iter()
            .filter(|job| job.ferry.is_none() && leaves_the_country(job, false))
            .count();
    }
    count
}

#[test]
fn an_independent_board_lists_border_loads_only_when_held() {
    for city in ["seattle_wa_us", "bellingham_wa_us"] {
        let mut p = independent("northstar", city);
        assert_eq!(border_loads(&p, city), 0, "{city} not held");
        p.apply_for_border_authority().unwrap();
        assert_eq!(border_loads(&p, city), 0, "{city} pending");
        p.border_authority = BorderAuthority::Held;
        assert!(border_loads(&p, city) > 0, "{city} held");
    }
}

#[test]
fn a_leased_board_does_not_change_with_the_field() {
    let city = "bellingham_wa_us";
    let mut p = independent("northstar", city);
    p.set_business_stage(BusinessStage::LeasedOn);
    let before = border_loads(&p, city);
    assert!(before > 0);
    p.border_authority = BorderAuthority::Held;
    assert_eq!(border_loads(&p, city), before);
}

#[test]
fn the_bobtail_towns_follow_the_profile() {
    let world = get_world();
    let city = "bellingham_wa_us";
    let canadian = |p: &Profile| {
        reachable_cities_with(world, city, p.lane_authority())
            .iter()
            .filter(|c| c.0.ends_with("_ca"))
            .count()
    };
    let mut p = independent("northstar", city);
    assert_eq!(canadian(&p), 0);
    p.border_authority = BorderAuthority::Held;
    assert!(canadian(&p) > 0);
}
