use ff_core::achievements::{increment_stat, int_stat};
use ff_core::models::business_constants::LEASED_OWNER_OPERATOR;
use ff_core::sim::booth::{BoothApproach, BoothEvent};
use ff_core::sim::trip_models::BorderBooth;

use freight_fate::playtest::{key_event, PlaytestHarness, RouteSetup};
use freight_fate::states::base::Key;
use freight_fate::states::driving::DrivingState;
use freight_fate::states::driving_border::{border_secondary_referral, BorderClearanceState};
use freight_fate::states::driving_core::{BORDER_PRIMARY_MIN, BORDER_SECONDARY_EXTRA_MIN};
use freight_fate::states::driving_rest_states::{EnforcementStopState, TrafficStopState};

const MPS_PER_MPH: f64 = 1.0 / 2.23694;

fn mph_to_mps(mph: f64) -> f64 {
    mph * MPS_PER_MPH
}

fn border_drive(origin: &str, destination: &str) -> PlaytestHarness {
    let mut harness = PlaytestHarness::new();
    // The Alaska Highway splits at Haines Junction (2026-11-22), so a Tok
    // to Whitehorse run is two legs.
    let setup = match (origin, destination) {
        ("tok_ak_us", "whitehorse_yt_ca") | ("whitehorse_yt_ca", "tok_ak_us") => {
            RouteSetup::default().cities(&[origin, "haines_junction_yt_ca", destination])
        }
        _ => RouteSetup::default(),
    };
    harness.start_route(origin, destination, setup);
    harness.prepare_for_driving(12.0);
    harness
}

/// An owner-operator is his own carrier: a port-running penalty comes out of
/// his money.
fn owner_operator_border_drive(origin: &str, destination: &str) -> PlaytestHarness {
    let mut harness = border_drive(origin, destination);
    harness
        .app
        .ctx
        .profile
        .as_mut()
        .expect("the drive has a profile")
        .business_status = LEASED_OWNER_OPERATOR.to_string();
    harness
}

fn booth_named(harness: &PlaytestHarness, name: &str) -> BorderBooth {
    harness.read_drive(|drive| {
        drive
            .trip
            .border_booths
            .iter()
            .find(|booth| booth.name == name)
            .unwrap_or_else(|| {
                let route: Vec<_> = drive
                    .trip
                    .route
                    .legs
                    .iter()
                    .map(|leg| {
                        (
                            leg.a.as_str(),
                            leg.b.as_str(),
                            leg.checkpoints()
                                .iter()
                                .map(|checkpoint| {
                                    (
                                        checkpoint.name.as_str(),
                                        checkpoint.checkpoint_type.as_str(),
                                        checkpoint.state.as_str(),
                                        checkpoint.at_mi,
                                    )
                                })
                                .collect::<Vec<_>>(),
                            leg.state_crossings()
                                .iter()
                                .map(|crossing| {
                                    (
                                        crossing.state.as_str(),
                                        crossing.from_state.as_str(),
                                        crossing.at_mi,
                                    )
                                })
                                .collect::<Vec<_>>(),
                        )
                    })
                    .collect();
                panic!(
                    "missing {name:?} booth: {:?}; route legs: {route:?}",
                    drive.trip.border_booths
                )
            })
            .clone()
    })
}

fn run_into_booth(harness: &mut PlaytestHarness, booth: &BorderBooth, mph: f64) {
    harness.with_drive(|drive, ctx| {
        drive.trip.position_mi = booth.at_mi;
        drive.trip.truck.velocity_mps = mph_to_mps(mph);
        assert!(
            drive.check_border_booth_crossing(ctx, booth.at_mi - 0.01),
            "crossing {booth:?} did not fire"
        );
    });
    harness.with_drive(|drive, ctx| {
        drive.trip.truck.velocity_mps = 0.0;
        drive.update_pull_over(ctx, 1.0, false);
    });
    harness.expect_state::<EnforcementStopState>("running a border booth");
}

fn arrive_at_booth_slowly(harness: &mut PlaytestHarness, booth: &BorderBooth) {
    harness.with_drive(|drive, ctx| {
        drive.trip.position_mi = booth.at_mi;
        drive.trip.truck.velocity_mps = mph_to_mps(12.0);
        assert!(
            drive.check_border_booth_crossing(ctx, booth.at_mi - 0.01),
            "slow crossing {booth:?} did not fire"
        );
    });
}

fn return_to_clearance(harness: &mut PlaytestHarness) {
    harness.select_menu_item("Pull back onto the highway");
    harness.expect_state::<BorderClearanceState>("returning from the port-running stop");
}

fn clear_booth(harness: &mut PlaytestHarness) {
    harness.select_menu_item("Answer the officer's questions and hand over your documents");
    harness.expect_state::<DrivingState>("clearing customs");
}

#[test]
fn beaver_creek_approach_and_clearance_charge_ten_on_duty_minutes() {
    let mut harness = border_drive("tok_ak_us", "whitehorse_yt_ca");
    harness.app.ctx.settings.place_callouts = "off".to_string();
    let booth = booth_named(&harness, "Beaver Creek Port of Entry");
    let no_referral_seed = (0..100)
        .find(|seed| !border_secondary_referral(*seed, &booth.key))
        .expect("a deterministic non-referral seed");

    harness.with_drive(|drive, ctx| {
        drive.trip_seed = no_referral_seed;
        drive.trip.position_mi = booth.at_mi - 2.0;
        drive.trip.truck.velocity_mps = mph_to_mps(12.0);
        drive.check_border_approach(ctx);
    });
    harness.drive_frames(1);
    let approach = harness.transcript_text();
    assert!(
        approach.contains("Beaver Creek Port of Entry in 2 miles, Canada Border Services Agency"),
        "{approach}"
    );

    arrive_at_booth_slowly(&mut harness, &booth);
    harness.expect_state::<BorderClearanceState>("rolling slowly into Beaver Creek");
    let opening = harness.transcript_text();
    assert!(
        opening.contains(
            "Beaver Creek Port of Entry, Canada Border Services Agency. The officer asks for your passport and checks the eManifest filed for this load."
        ),
        "{opening}"
    );

    let game_minutes_before = harness.read_drive(|drive| drive.trip.game_minutes);
    let duty_before = harness
        .app
        .ctx
        .profile
        .as_ref()
        .expect("the drive has a profile")
        .hos
        .duty_min;
    clear_booth(&mut harness);
    let game_minutes_after = harness.read_drive(|drive| drive.trip.game_minutes);
    let profile = harness
        .app
        .ctx
        .profile
        .as_ref()
        .expect("the drive has a profile");
    assert_eq!(game_minutes_after - game_minutes_before, BORDER_PRIMARY_MIN);
    assert_eq!(profile.hos.duty_min - duty_before, BORDER_PRIMARY_MIN);
    assert!(
        profile.duty_log.segments.iter().any(|segment| {
            segment.status == "on_duty_not_driving" && segment.note == "customs clearance"
        }),
        "{:?}",
        profile.duty_log.segments
    );
    assert!(harness.read_drive(|drive| drive.trip.truck.speed_mph()) <= 0.01);
}

#[test]
fn customs_secondary_referral_charges_forty_five_additional_on_duty_minutes() {
    let mut harness = border_drive("tok_ak_us", "whitehorse_yt_ca");
    let booth = booth_named(&harness, "Beaver Creek Port of Entry");
    let referral_seed = (0..100)
        .find(|seed| border_secondary_referral(*seed, &booth.key))
        .expect("a deterministic referral seed");
    harness.with_drive(|drive, _| {
        drive.trip_seed = referral_seed;
    });
    arrive_at_booth_slowly(&mut harness, &booth);
    harness.expect_state::<BorderClearanceState>("referring Beaver Creek to secondary");

    let game_minutes_before = harness.read_drive(|drive| drive.trip.game_minutes);
    let duty_before = harness
        .app
        .ctx
        .profile
        .as_ref()
        .expect("the drive has a profile")
        .hos
        .duty_min;
    clear_booth(&mut harness);
    let game_minutes_after = harness.read_drive(|drive| drive.trip.game_minutes);
    let profile = harness
        .app
        .ctx
        .profile
        .as_ref()
        .expect("the drive has a profile");
    let expected_minutes = BORDER_PRIMARY_MIN + BORDER_SECONDARY_EXTRA_MIN;
    assert_eq!(game_minutes_after - game_minutes_before, expected_minutes);
    assert_eq!(profile.hos.duty_min - duty_before, expected_minutes);
    assert!(
        harness.transcript_text().contains(
            "Referred to secondary inspection. Officers examine the trailer for 45 minutes, then clear you. Welcome to Canada."
        ),
        "{}",
        harness.transcript_text()
    );
}

#[test]
fn running_the_alcan_port_charges_the_first_us_penalty() {
    let mut harness = owner_operator_border_drive("whitehorse_yt_ca", "tok_ak_us");
    let booth = booth_named(&harness, "Alcan Port of Entry");
    let money_before = harness
        .app
        .ctx
        .profile
        .as_ref()
        .expect("the drive has a profile")
        .money();

    run_into_booth(&mut harness, &booth, 55.0);
    let money_after = harness
        .app
        .ctx
        .profile
        .as_ref()
        .expect("the drive has a profile")
        .money();
    assert_eq!(money_before - money_after, 5_000.0);
    let transcript = harness.transcript_text();
    assert!(transcript.contains("Alcan Port of Entry"), "{transcript}");
    assert!(
        transcript.contains("U.S. Customs and Border Protection"),
        "{transcript}"
    );
    assert!(transcript.contains("5,000"), "{transcript}");
    assert!(
        transcript.contains("A Border Patrol vehicle is behind you with its lights on."),
        "{transcript}"
    );
    assert!(!transcript.contains("your carrier pays"), "{transcript}");
    return_to_clearance(&mut harness);
    assert!(
        harness
            .transcript_text()
            .contains("Officers escort you and the truck back to the port."),
        "{}",
        harness.transcript_text()
    );
    clear_booth(&mut harness);
}

#[test]
fn a_company_drivers_carrier_pays_the_port_running_penalty() {
    let mut harness = border_drive("whitehorse_yt_ca", "tok_ak_us");
    let booth = booth_named(&harness, "Alcan Port of Entry");
    let profile = harness
        .app
        .ctx
        .profile
        .as_ref()
        .expect("the drive has a profile");
    let (money_before, reputation_before) = (profile.money(), profile.career.reputation);

    run_into_booth(&mut harness, &booth, 55.0);
    let profile = harness
        .app
        .ctx
        .profile
        .as_ref()
        .expect("the drive has a profile");
    assert_eq!(profile.money(), money_before);
    assert!(profile.career.reputation < reputation_before);
    let transcript = harness.transcript_text();
    assert!(
        transcript.contains("a 5,000 US dollar civil penalty."),
        "{transcript}"
    );
    assert!(
        !transcript.contains("which your carrier pays"),
        "{transcript}"
    );
    assert!(
        transcript
            .contains("Penalty: 5,000 dollars, paid by your carrier. You take the reputation hit."),
        "{transcript}"
    );
    assert!(!transcript.contains("paid on the spot"), "{transcript}");
    return_to_clearance(&mut harness);
    clear_booth(&mut harness);
}

#[test]
fn the_rcmp_follows_a_truck_that_runs_a_canadian_port() {
    let mut harness = owner_operator_border_drive("tok_ak_us", "whitehorse_yt_ca");
    let booth = booth_named(&harness, "Beaver Creek Port of Entry");
    run_into_booth(&mut harness, &booth, 55.0);
    let transcript = harness.transcript_text();
    assert!(
        transcript.contains("An RCMP cruiser is behind you with its lights on."),
        "{transcript}"
    );
    assert!(!transcript.contains("Border Patrol"), "{transcript}");
}

#[test]
fn northbound_blaine_trucks_stop_at_the_canadian_pacific_highway_port() {
    let mut harness = border_drive("blaine_wa_us", "surrey_bc_ca");
    harness.app.ctx.settings.place_callouts = "off".to_string();
    let booth = booth_named(&harness, "Pacific Highway Port of Entry");
    assert_eq!(booth.entering_country, "CA");
    assert_eq!(booth.agency, "Canada Border Services Agency");
    harness.with_drive(|drive, ctx| {
        drive.trip.position_mi = booth.at_mi - 2.0;
        drive.trip.truck.velocity_mps = mph_to_mps(12.0);
        drive.check_border_approach(ctx);
    });
    harness.drive_frames(1);
    let approach = harness.transcript_text();
    assert!(
        approach.contains("Pacific Highway Port of Entry in 2 miles"),
        "{approach}"
    );
    assert!(
        approach.contains("Canada Border Services Agency"),
        "{approach}"
    );
    arrive_at_booth_slowly(&mut harness, &booth);
    harness.expect_state::<BorderClearanceState>("rolling slowly into Pacific Highway");
    clear_booth(&mut harness);
    assert!(
        harness.transcript_text().contains("Welcome to Canada."),
        "{}",
        harness.transcript_text()
    );
}

#[test]
fn bypassed_border_running_does_not_increment_the_us_stat() {
    let mut harness = border_drive("whitehorse_yt_ca", "tok_ak_us");
    harness.app.ctx.settings.hos_mode = "debug_off".to_string();
    let booth = booth_named(&harness, "Alcan Port of Entry");

    harness.with_drive(|drive, ctx| {
        drive.trip.position_mi = booth.at_mi;
        drive.trip.truck.velocity_mps = mph_to_mps(55.0);
        assert!(drive.check_border_booth_crossing(ctx, booth.at_mi - 0.01));
    });

    harness.expect_state::<BorderClearanceState>("bypassing the Alcan running penalty");
    let profile = harness
        .app
        .ctx
        .profile
        .as_mut()
        .expect("the drive has a profile");
    assert_eq!(int_stat(profile, "border_reports_missed_us"), 0);
}

#[test]
fn active_speeding_stop_is_preserved_and_customs_opens_afterward() {
    let mut harness = border_drive("whitehorse_yt_ca", "tok_ak_us");
    let booth = booth_named(&harness, "Alcan Port of Entry");

    harness.with_drive(|drive, ctx| {
        drive.trip.position_mi = booth.at_mi - 0.01;
        drive.trip.truck.velocity_mps = mph_to_mps(55.0);
        drive.begin_pull_over(ctx, 45.0);
        assert_eq!(drive.pull_over_kind, "speeding");
        assert_eq!(drive.pull_over_fine, 0.0);

        drive.trip.position_mi = booth.at_mi;
        assert!(drive.check_border_booth_crossing(ctx, booth.at_mi - 0.01));
        assert_eq!(drive.pull_over_kind, "speeding");
        assert_eq!(drive.pull_over_fine, 0.0);
        assert!(drive
            .enforcement_events
            .contains(&format!("border-booth:{}", booth.key)));
        assert_eq!(
            drive
                .pending_border_clearance
                .as_ref()
                .map(|pending| pending.key.as_str()),
            Some(booth.key.as_str())
        );
        let snapshot = drive.snapshot(ctx);
        let back = DrivingState::from_snapshot(ctx, &snapshot).expect("resume the traffic stop");
        assert_eq!(back.pull_over_kind, "speeding");
        assert_eq!(
            back.pending_border_clearance.unwrap().approach,
            BoothApproach::Ran
        );
    });

    harness.with_drive(|drive, ctx| {
        drive.trip.truck.velocity_mps = 0.0;
        drive.update_pull_over(ctx, 1.0, false);
    });
    harness.expect_state::<TrafficStopState>("resolving the existing speeding stop");
    harness.select_menu_item("Pull back onto the highway");
    harness.expect_state::<BorderClearanceState>("opening customs after the speeding stop");
    let profile = harness
        .app
        .ctx
        .profile
        .as_mut()
        .expect("the drive has a profile");
    assert_eq!(int_stat(profile, "border_reports_missed_us"), 0);
}

#[test]
fn running_the_alcan_port_escalates_the_us_penalty_after_a_prior_offence() {
    let mut harness = owner_operator_border_drive("whitehorse_yt_ca", "tok_ak_us");
    increment_stat(
        harness
            .app
            .ctx
            .profile
            .as_mut()
            .expect("the drive has a profile"),
        "border_reports_missed_us",
    );
    let booth = booth_named(&harness, "Alcan Port of Entry");
    let money_before = harness
        .app
        .ctx
        .profile
        .as_ref()
        .expect("the drive has a profile")
        .money();

    run_into_booth(&mut harness, &booth, 55.0);
    let money_after = harness
        .app
        .ctx
        .profile
        .as_ref()
        .expect("the drive has a profile")
        .money();
    assert_eq!(money_before - money_after, 10_000.0);
}

#[test]
fn running_into_canada_charges_the_converted_amps_penalty() {
    let mut harness = owner_operator_border_drive("tok_ak_us", "whitehorse_yt_ca");
    let booth = booth_named(&harness, "Beaver Creek Port of Entry");
    let money_before = harness
        .app
        .ctx
        .profile
        .as_ref()
        .expect("the drive has a profile")
        .money();

    run_into_booth(&mut harness, &booth, 55.0);
    let money_after = harness
        .app
        .ctx
        .profile
        .as_ref()
        .expect("the drive has a profile")
        .money();
    assert_eq!(money_before - money_after, 1_431.0);
    let transcript = harness.transcript_text();
    assert!(
        transcript.contains("2,000 Canadian dollar penalty, charged as 1,431 US dollars"),
        "{transcript}"
    );
    return_to_clearance(&mut harness);
    clear_booth(&mut harness);
}

#[test]
fn customs_secondary_referral_has_both_seeded_outcomes() {
    assert!(border_secondary_referral(7, "alcan_port"));
    assert!(!border_secondary_referral(0, "alcan_port"));
}

#[test]
fn escape_before_customs_clearance_keeps_the_menu_open() {
    let mut harness = border_drive("tok_ak_us", "whitehorse_yt_ca");
    let booth = booth_named(&harness, "Beaver Creek Port of Entry");
    arrive_at_booth_slowly(&mut harness, &booth);
    harness.expect_state::<BorderClearanceState>("stopping at Beaver Creek");

    harness.key(key_event(Key::Escape, None));
    harness.expect_state::<BorderClearanceState>("refusing to leave customs uncleared");
    assert!(harness
        .transcript_text()
        .contains("Customs has to clear you before you drive on."));
}

/// From the half-mile reminder to the booth the clock runs real above the
/// bypass speed, so "Stop at the booth" leaves room to stop at a compressed
/// pacing. At ten times speed the half mile went by in three real seconds
/// and a truck braking on the reminder ran the booth (agent drive,
/// 2026-11-22).
#[test]
fn the_booth_reminder_holds_the_clock_to_real_time_until_the_booth() {
    let mut harness = border_drive("whitehorse_yt_ca", "tok_ak_us");
    let booth = booth_named(&harness, "Alcan Port of Entry");
    harness.with_drive(|drive, ctx| {
        drive.trip.time_scale = 10.0;
        drive.trip.position_mi = booth.at_mi - 0.499;
        // Under the call speed of the bends at the Alcan booth, so only the
        // booth pins the clock. The bends are real: the archived road turns
        // about 37 degrees at the 141st meridian (62.6146, -140.9996) and
        // about 50 more at the port (62.6205, -141.0072), both 50 mph signs.
        // The curve screen dropped them while Haines Junction to Tok read
        // level; the elevation model reads it mountainous.
        drive.trip.truck.velocity_mps = mph_to_mps(45.0);
        drive.check_border_approach(ctx);
        assert_eq!(drive.trip.border_reminder_hold_mi(), Some(booth.at_mi));
        assert_eq!(drive.trip.real_time_override(), Some("border booth"));
        assert!(drive.trip.effective_time_scale() <= 1.0);

        // Slowed under the bypass speed the booth stops the truck anyway,
        // so the ordinary low-speed pacing runs.
        drive.trip.truck.velocity_mps = mph_to_mps(10.0);
        assert_eq!(drive.trip.real_time_override(), None);
        drive.trip.truck.velocity_mps = mph_to_mps(45.0);
    });
    let transcript = harness.transcript_text();
    assert!(
        // Still in the Yukon, so Automatic units speak the half mile in meters.
        transcript.contains("Customs booth in 800 meters. Stop at the booth."),
        "{transcript}"
    );

    // Past the booth the hold is gone, even at speed.
    harness.with_drive(|drive, _| {
        drive.trip.position_mi = booth.at_mi + 0.01;
        assert_ne!(drive.trip.real_time_override(), Some("border booth"));
    });
}

/// A busy road voice can outlast the eight-second budget for ordinary
/// directions. When the short call is due it replaces a waiting port name.
#[test]
fn a_busy_voice_still_gets_the_current_customs_call_in_either_direction() {
    for (from, to, separate_voice, close) in [
        ("bellingham_wa_us", "abbotsford_bc_ca", true, true),
        ("bellingham_wa_us", "abbotsford_bc_ca", true, false),
        ("abbotsford_bc_ca", "bellingham_wa_us", false, true),
        ("abbotsford_bc_ca", "bellingham_wa_us", false, false),
    ] {
        let mut h = border_drive(from, to);
        h.app.ctx.settings.sapi_events = separate_voice;
        h.app.ctx.settings.driving_speech = "urgent_only".into();
        h.clear_speech();
        h.app.ctx.say_event("Limit 35.");
        h.app.speech_mut().set_voice_speaking(Some(true));
        h.app.ctx.update_event_voice_report();
        h.with_drive(|drive, ctx| {
            let booth = drive.trip.border_booths[0].at_mi;
            drive.trip.position_mi = booth - 0.55;
            drive.check_border_approach(ctx);
            if close {
                drive.trip.position_mi = booth - 0.49;
                drive.check_border_approach(ctx);
            }
        });
        assert!(h.app.ctx.held_event_count() > 0);
        for _ in 0..18 {
            h.advance_clock(0.5);
            h.app.ctx.update_event_voice_report();
        }
        let heard = h.transcript_text();
        let notice = heard
            .matches("Every truck stops at the customs booth.")
            .count();
        let stop = heard.matches("Stop at the booth.").count();
        assert_eq!(
            (notice, stop),
            if close { (0, 1) } else { (1, 0) },
            "{from}: {heard}"
        );
    }
}

#[test]
fn upcoming_gives_the_remaining_distance_to_an_uncleared_booth() {
    let mut h = border_drive("bellingham_wa_us", "abbotsford_bc_ca");
    h.clear_speech();
    h.with_drive(|drive, ctx| {
        drive.trip.position_mi = drive.trip.border_booths[0].at_mi - 0.05;
        drive.speak_upcoming(ctx, 15.0);
    });
    let heard = h.transcript_text();
    assert!(
        heard.contains("stop at the customs booth in 250 feet"),
        "{heard}"
    );
    h.clear_speech();
    h.with_drive(|drive, ctx| {
        // All assists can clear the booth just short of its map point.
        let booth = drive.trip.border_booths[0].clone();
        drive.trip.update_booth(&booth, BoothEvent::Stop);
        drive.trip.update_booth(&booth, BoothEvent::Clear);
        drive.speak_upcoming(ctx, 15.0);
    });
    assert!(!h.transcript_text().contains("customs booth"));
}

#[test]
fn resuming_inside_the_reminder_restores_the_warning_and_stopping_time() {
    let mut h = border_drive("bellingham_wa_us", "abbotsford_bc_ca");
    let snapshot = h.with_drive(|drive, ctx| {
        let booth = drive.trip.border_booths[0].at_mi;
        drive.trip.position_mi = booth - 0.49;
        drive.check_border_approach(ctx);
        drive.trip.position_mi = booth - 0.05;
        // Earlier builds saved both markers even if speech was waiting.
        let key = &drive.trip.border_booths[0].key;
        drive
            .enforcement_events
            .insert(format!("border-notice:{key}"));
        drive
            .enforcement_events
            .insert(format!("border-reminder:{key}"));
        drive.snapshot(ctx)
    });
    h.clear_speech();
    h.with_drive(|_, ctx| {
        let mut resumed = DrivingState::from_snapshot(ctx, &snapshot).expect("resume the approach");
        resumed.trip.truck.velocity_mps = mph_to_mps(25.0);
        resumed.check_border_approach(ctx);
        resumed.check_border_approach(ctx);
        assert_eq!(resumed.trip.real_time_override(), Some("border booth"));
    });
    let heard = h.transcript_text();
    assert_eq!(
        heard
            .matches("Customs booth in 250 feet. Stop at the booth.")
            .count(),
        1,
        "{heard}"
    );
}

#[test]
fn a_save_at_the_officer_still_owes_the_inspection_until_the_papers_are_handed_over() {
    let mut h = border_drive("bellingham_wa_us", "abbotsford_bc_ca");
    let booth = h.read_drive(|d| d.trip.border_booths[0].clone());
    arrive_at_booth_slowly(&mut h, &booth);
    h.expect_state::<BorderClearanceState>("at customs");
    let resumed = h.with_drive(|drive, ctx| {
        let snapshot = drive.snapshot(ctx);
        DrivingState::from_snapshot(ctx, &snapshot).expect("resume at the booth")
    });
    h.clear_speech();
    h.start_drive_state(resumed);
    h.advance_frame_clock();
    h.with_drive(|drive, ctx| drive.update_frame(ctx, 1.0 / 60.0));
    h.expect_state::<BorderClearanceState>("still at customs");
    assert!(h
        .transcript_text()
        .contains("The officer asks for your passport"));
    clear_booth(&mut h);
    h.with_drive(|drive, ctx| {
        let snapshot = drive.snapshot(ctx);
        let back = DrivingState::from_snapshot(ctx, &snapshot).expect("cleared");
        assert!(back.pending_border_clearance.is_none());
        assert_eq!(back.trip.border_booths[0].approach, BoothApproach::Cleared);
    });
}

#[test]
fn pausing_during_a_held_reminder_does_not_lose_it() {
    let mut h = border_drive("abbotsford_bc_ca", "bellingham_wa_us");
    h.app.ctx.settings.sapi_events = true;
    h.app.ctx.say_event("Limit 50.");
    h.app.speech_mut().set_voice_speaking(Some(true));
    h.app.ctx.update_event_voice_report();
    h.with_drive(|d, ctx| {
        d.trip.position_mi = d.trip.border_booths[0].at_mi - 0.49;
        d.check_border_approach(ctx);
        assert_eq!(ctx.held_event_count(), 1);
        d.prepare_warning_speech_pause(ctx);
        ctx.pause_event_speech();
        ctx.resume_event_speech();
    });
    h.clear_speech();
    h.app.speech_mut().set_voice_speaking(Some(false));
    h.advance_clock(1.0);
    h.app.ctx.update_event_voice_report();
    h.with_drive(|d, ctx| d.check_border_approach(ctx));
    h.advance_clock(1.0);
    h.app.ctx.update_event_voice_report();
    assert!(h.transcript_text().contains("Stop at the booth."));
}

#[test]
fn an_interrupted_port_name_cannot_follow_the_stop_instruction() {
    let mut h = border_drive("bellingham_wa_us", "abbotsford_bc_ca");
    h.app.ctx.settings.sapi_events = false;
    h.app.ctx.say_event("Limit 35.");
    h.app.speech_mut().set_voice_speaking(Some(false));
    h.advance_clock(3.0);
    h.app.ctx.update_event_voice_report();
    h.with_drive(|d, ctx| {
        d.trip.position_mi = d.trip.border_booths[0].at_mi - 0.52;
        d.check_border_approach(ctx);
    });
    assert!(h.transcript_text().contains("Every truck stops"));
    h.advance_clock(0.7);
    h.app.speech_mut().set_voice_speaking(Some(true));
    h.app.ctx.update_event_voice_report();
    h.with_drive(|d, ctx| {
        ctx.player_asked(|ctx| d.speak_upcoming(ctx, 15.0));
        assert_eq!(
            ctx.held_event_count(),
            1,
            "the readout interrupted the port name"
        );
        d.trip.position_mi = d.trip.border_booths[0].at_mi - 0.49;
        d.check_border_approach(ctx);
        assert_eq!(
            ctx.held_event_count(),
            1,
            "only the stop instruction is still due"
        );
        // Once U gives the same instruction at a fresher distance,
        // the voice should not read the older distance after it.
        d.trip.position_mi = d.trip.border_booths[0].at_mi - 0.2;
        ctx.player_asked(|ctx| d.speak_upcoming(ctx, 15.0));
        assert_eq!(ctx.held_event_count(), 0);
    });
    assert!(h
        .transcript_text()
        .contains("stop at the customs booth in 0.2 miles"));
}

/// Tok to Haines runs through the Yukon: a home load in bond, with the
/// in-transit lines at both booths, and the papers riding a save.
fn in_bond_drive() -> PlaytestHarness {
    let mut harness = PlaytestHarness::new();
    harness.start_route(
        "tok_ak_us",
        "haines_ak_us",
        RouteSetup::default().cities(&["tok_ak_us", "haines_junction_yt_ca", "haines_ak_us"]),
    );
    harness.prepare_for_driving(12.0);
    harness
}

fn booths_in_order(harness: &PlaytestHarness) -> Vec<BorderBooth> {
    let mut booths = harness.read_drive(|drive| drive.trip.border_booths.clone());
    booths.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi));
    booths
}

fn no_referral(harness: &mut PlaytestHarness, booths: &[BorderBooth]) {
    let seed = (0..200)
        .find(|seed| {
            booths
                .iter()
                .all(|b| !border_secondary_referral(*seed, &b.key))
        })
        .expect("a seed with no referral at either booth");
    harness.with_drive(|drive, _| drive.trip_seed = seed);
}

#[test]
fn a_load_through_the_yukon_is_cleared_in_bond_and_closed_at_home() {
    use ff_core::sim::bond::BondState;
    let mut harness = in_bond_drive();
    let booths = booths_in_order(&harness);
    assert_eq!(booths.len(), 2, "{booths:?}");
    assert_eq!(booths[0].entering_country, "CA");
    assert_eq!(booths[1].entering_country, "US");
    no_referral(&mut harness, &booths);
    assert_eq!(harness.read_drive(|d| d.trip.bond), BondState::Filed);

    arrive_at_booth_slowly(&mut harness, &booths[0]);
    harness.expect_state::<BorderClearanceState>("entering the Yukon in bond");
    let opening = harness.transcript_text();
    assert!(
        opening.contains(&format!(
            "{}, {}. The officer asks for your passport and checks the in-transit manifest and bond for this load.",
            booths[0].name, booths[0].agency
        )),
        "{opening}"
    );
    clear_booth(&mut harness);
    assert!(
        harness
            .transcript_text()
            .contains("Cleared in bond. Welcome to Canada."),
        "{}",
        harness.transcript_text()
    );
    assert_eq!(harness.read_drive(|d| d.trip.bond), BondState::InBond);

    // A save made in the Yukon resumes in bond, and so does one from
    // before the papers were kept.
    let snapshot = harness.with_drive(|drive, ctx| drive.snapshot(ctx));
    assert_eq!(snapshot["bond"], "in_bond");
    let mut legacy = snapshot.clone();
    legacy.as_object_mut().expect("an object").remove("bond");
    legacy["position_mi"] = serde_json::json!((booths[0].at_mi + booths[1].at_mi) / 2.0);
    for data in [snapshot, legacy] {
        let resumed = harness.with_drive(|_, ctx| DrivingState::from_snapshot(ctx, &data));
        let resumed = resumed.expect("the snapshot resumes");
        assert_eq!(resumed.trip.bond, BondState::InBond);
    }

    arrive_at_booth_slowly(&mut harness, &booths[1]);
    harness.expect_state::<BorderClearanceState>("coming home in bond");
    let opening = harness.transcript_text();
    assert!(
        opening.contains(&format!(
            "{}, {}. The officer asks for your passport and checks the in-transit manifest for this load.",
            booths[1].name, booths[1].agency
        )),
        "{opening}"
    );
    clear_booth(&mut harness);
    assert!(
        harness
            .transcript_text()
            .contains("Cleared. The bond is closed. Welcome to the United States."),
        "{}",
        harness.transcript_text()
    );
    assert_eq!(harness.read_drive(|d| d.trip.bond), BondState::Closed);
}

#[test]
fn every_clearance_line_reads_as_written() {
    use ff_core::sim::bond::BoothPapers;
    use freight_fate::states::driving_border::clearance_line;
    let table = [
        (BoothPapers::Ordinary, false, "Cleared. Welcome to Canada."),
        (BoothPapers::Ordinary, true, "Referred to secondary inspection. Officers examine the trailer for 45 minutes, then clear you. Welcome to Canada."),
        (BoothPapers::EnteringInBond, false, "Cleared in bond. Welcome to Canada."),
        (BoothPapers::EnteringInBond, true, "Referred to secondary inspection. Officers examine the trailer for 45 minutes, then clear you in bond. Welcome to Canada."),
        (BoothPapers::ClosingBond, false, "Cleared. The bond is closed. Welcome to Canada."),
        (BoothPapers::ClosingBond, true, "Referred to secondary inspection. Officers examine the trailer for 45 minutes, then clear you. The bond is closed. Welcome to Canada."),
    ];
    for (papers, referred, line) in table {
        assert_eq!(clearance_line(papers, referred, "Canada"), line);
    }
}

#[test]
fn a_limit_ahead_past_the_border_is_named_without_its_number() {
    // Northbound at Blaine, "24 miles per hour for the 19 limit ahead" named
    // Canada's 30 in miles. One unit per sentence, and a sign's number is
    // never converted (director, 2026-12-11).
    let mut harness = border_drive("tok_ak_us", "whitehorse_yt_ca");
    // The line itself, not the booth: Beaver Creek's booth stands some
    // twenty miles inside the Yukon.
    let line = harness.read_drive(|drive| {
        (0..)
            .map(|tenth| f64::from(tenth) / 10.0)
            .find(|mi| drive.trip.country_at(*mi) == "CA")
            .expect("the route enters Canada")
    });
    let (near, past) = harness.with_drive(|drive, ctx| {
        drive.trip.position_mi = 0.5;
        drive.acc_limit_ahead_mi = Some(1.0);
        let near = drive.limit_ahead_text(ctx, 25.0);
        drive.acc_limit_ahead_mi = Some(line + 1.0);
        let past = drive.limit_ahead_text(ctx, 25.0);
        (near, past)
    });
    assert_eq!(near, "for the 25 limit ahead");
    assert_eq!(past, "for the lower limit ahead");

    // Units the player fixed never change at the line, so the number stays.
    harness.app.ctx.settings.units = "imperial".to_string();
    let fixed = harness.with_drive(|drive, ctx| drive.limit_ahead_text(ctx, 25.0));
    assert_eq!(fixed, "for the 25 limit ahead");
}
