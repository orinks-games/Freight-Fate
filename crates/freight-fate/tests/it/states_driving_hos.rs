//! Hours of service at the wheel: the warnings the drive speaks, the rest
//! stop menu, a full overnight lot, the emergency shoulder, and what a blown
//! clock costs at an inspection.
//!
//! These are the `tests/test_hos.py` cases that drive a real `DrivingState`
//! and the screens it pushes. They spent the port as `#[ignore]`d stubs in
//! `crates/ff-core/src/sim/hos/tests.rs`, where they could never run at all:
//! `ff-core` cannot depend on the game crate, so `RestStopState`,
//! `ParkingFullState` and the pause menu are invisible from there. The clock
//! arithmetic they sat beside stays in `ff-core`; these live here.
//!
//! `start_drive(app)` -- new career, accept the assigned dispatch, depart --
//! is [`PlaytestHarness::start_delivery`], which walks the same menus.
//!
//! # What replaced the monkeypatches
//!
//! | Python | here |
//! |---|---|
//! | `monkeypatch.setattr(ctx, "say"/"say_event", stub)` | the harness records at `ctx.speech`, one rung lower |
//! | `hos.parking_is_full -> True`, `hos.shoulder_fine_due / shoulder_damage_due -> True` | [`a_full_lot_and_ticketed_mile`] searches the real rules for a mile and hour where all three really do fire |
//! | `park_at_first_stop(driving)` | [`sleep_stop_here`], which is the deterministic stop that helper injects when the drawn route has none |
//! | `park_away_from_stops(driving, ...)` | the road is left with the one stop BEHIND the truck, which is the condition that helper hunts for |

use ff_core::models::enforcement;
use ff_core::sim::driving_modes::tuning_for_time_scale;
use ff_core::sim::hos::{self, HosRules, SafeParkingGrace};
use ff_core::sim::roadside_inspection::InspectionLevel;
use ff_core::sim::trip_models::{RoadStop, TripEvent, TripEventData, TripEventKind};
use ff_core::sim::weather::WeatherKind;
use ff_core::speech_pacing::SpeechCategory;
use freight_fate::controller::ControllerButton;
use freight_fate::playtest::harness::{PlaytestHarness, RouteSetup, StartDelivery};
use freight_fate::states::base::{InputEvent, Key, Menu};
use freight_fate::states::driving::DrivingState;
use freight_fate::states::driving_core::HAZARD_MIN_REACTION_S;
use freight_fate::states::driving_menu_states::{ArrivalState, DriveRef, FacilityArrivalState};
use freight_fate::states::driving_pause_states::PauseMenuState;
use freight_fate::states::driving_rest_states::{
    ParkingFullState, RestStopState, RoadsideSleepKind, ShoulderSleepConfirmationState,
};

const MPS_PER_MPH: f64 = 1.0 / 2.23694;

fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * b.abs().max(1.0)
}

/// `start_drive(app)` on a quiet road.
fn a_drive(name: &str) -> PlaytestHarness {
    a_drive_scaled(name, None)
}

/// [`a_drive`] with `settings.time_scale` set before the trip is built -- the
/// trip takes its pacing at construction, so a later assignment lasts a tick.
fn a_drive_scaled(name: &str, time_scale: Option<f64>) -> PlaytestHarness {
    let mut harness = PlaytestHarness::new();
    if let Some(scale) = time_scale {
        harness.app.ctx.settings.time_scale = scale;
    }
    harness.start_delivery(StartDelivery::named(name));
    harness.with_drive(|d, _| {
        // `quiet_trip(driving)`: an empty road and a pinned sky. An unseeded
        // trip draws fresh weather, and an ice day quietly caps the advisory
        // speeds these cases measure around.
        d.trip.set_npc_vehicles(Vec::new());
        d.trip.traffic_manager.rolling_bubble = false;
        d.trip.zones.retain(|zone| zone.aadt.is_none());
        d.weather_mut().current = WeatherKind::Clear;
        // The origin yard may carry a turn-level street chain; none of these
        // cases is about the departure chain.
        d.departure_checked = true;
        d.truck_mut().set_air_ready(false);
    });
    harness.clear_speech();
    harness
}

/// The truck's own mile.
fn here(harness: &PlaytestHarness) -> f64 {
    harness.read_drive(|d| d.trip.position_mi)
}

/// `park_at_first_stop(driving)`.
///
/// The Python helper hunts the drawn route for a sleep-capable stop the truck
/// can actually open and injects a deterministic one when there is none. Which
/// route dispatch drew is not what any of these cases is about, so this always
/// takes the injected road: one travel center, right where the truck is.
fn sleep_stop_here(harness: &mut PlaytestHarness) -> RoadStop {
    let at_mi = here(harness).max(1.0);
    let mut stop = RoadStop::new("Test Travel Center", at_mi, "travel_center");
    stop.actions = ["park", "save", "fuel", "food", "break", "sleep"]
        .iter()
        .map(|a| a.to_string())
        .collect();
    stop.services = ["diesel", "food", "parking"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    stop.parking = "confirmed".to_string();
    let staged = stop.clone();
    harness.with_drive(move |d, _| {
        d.trip.stops = vec![staged];
        d.trip.position_mi = at_mi;
    });
    stop
}

/// `park_away_from_stops(driving, after_stop=stop)`: stopped clear of every
/// route point, with none ahead either.
///
/// The Python helper walks the route looking for such a gap and drops the
/// other stops when the drawn route has none. Leaving the one stop behind the
/// truck IS that condition, and it is the same every run.
fn park_away_from_stops(harness: &mut PlaytestHarness, after_stop: &RoadStop) {
    let position = after_stop.at_mi + 4.0;
    let stop = after_stop.clone();
    harness.with_drive(move |d, _| {
        d.trip.stops = vec![stop];
        d.trip.position_mi = position;
        assert!(
            d.trip.nearest_stop_within(1.5).is_none(),
            "the truck is still on top of a route point"
        );
        assert!(
            d.upcoming_stop_with_action("sleep", 500.0).is_none(),
            "a sleep-capable stop is still ahead"
        );
    });
}

/// A mile where the lot really is full at `hour`, and where the shoulder
/// really does draw both a ticket and minor damage.
///
/// Python patched `hos.parking_is_full`, `hos.shoulder_fine_due` and
/// `hos.shoulder_damage_due` all to True. Each is a deterministic roll on
/// `(trip_seed, mile)` compared against its own chance, so the honest
/// arrangement is to put the stop on a mile where this seed really does roll
/// all three -- and to fail loudly if no such mile exists rather than pass on
/// a lot that has room.
fn a_full_lot_and_ticketed_mile(trip_seed: i64, hour: f64, from_mi: f64, to_mi: f64) -> f64 {
    let mut mi = from_mi;
    while mi < to_mi {
        if hos::parking_is_full(trip_seed, mi, hour, 0)
            && hos::shoulder_fine_due(trip_seed, mi)
            && hos::shoulder_damage_due(trip_seed, mi)
        {
            return mi;
        }
        mi += 0.1;
    }
    panic!(
        "no mile between {from_mi} and {to_mi} fills the lot AND draws both a shoulder ticket          and shoulder damage on seed {trip_seed}"
    );
}

/// Put the trip clock at `target` local hours, which is what the parking and
/// sleep rules read.
fn set_local_hour(harness: &mut PlaytestHarness, target: f64) -> f64 {
    // `local_hour` is `start_hour` plus the miles already driven and the
    // corridor's zone offset, all modulo a day: read the offset once at zero
    // and solve for the start hour that lands on the wanted clock.
    let base = harness.with_drive(|d, _| {
        d.trip.start_hour = 0.0;
        d.trip.local_hour()
    });
    let start = (target - base).rem_euclid(24.0);
    harness.with_drive(move |d, _| d.trip.start_hour = start);
    let hour = harness.with_drive(|d, _| d.trip.local_hour());
    assert!(
        (hour - target).abs() < 1e-6,
        "the trip clock did not land on {target}: {hour}"
    );
    hour
}

/// Every line said so far, both channels, in submission order.
fn spoken(harness: &PlaytestHarness) -> Vec<String> {
    harness.app.speech().lines()
}

fn last(harness: &PlaytestHarness) -> String {
    spoken(harness).last().cloned().unwrap_or_default()
}

/// T while rolling plans a sleep stop, the purpose these drives are about.
fn press_t(harness: &mut PlaytestHarness) {
    harness.plan_stop("Sleep");
}

/// `driving._update_hours_and_fatigue(dt)`.
fn hours_frame(harness: &mut PlaytestHarness, dt: f64) {
    harness.advance_clock(dt);
    harness.with_drive(move |d, ctx| {
        d.update_hours_and_fatigue(ctx, dt);
        d.update_after_crossing(ctx, dt);
    });
}

fn whitehorse_tok_drive() -> PlaytestHarness {
    let mut harness = PlaytestHarness::new();
    harness.start_route(
        "whitehorse_yt_ca",
        "tok_ak_us",
        RouteSetup::seeded(2202).cities(&[
            "whitehorse_yt_ca",
            "haines_junction_yt_ca",
            "tok_ak_us",
        ]),
    );
    harness.with_drive(|drive, _| {
        drive.departure_checked = true;
        // Just short of the Yukon-Alaska line at mile 297.0; the Alcan port
        // sits 0.4 mi past it, inside Alaska.
        drive.trip.position_mi = 296.9;
    });
    harness.clear_speech();
    harness
}

#[test]
fn hos_jurisdiction_switches_at_alcan_checkpoint_and_announces_once() {
    let mut harness = whitehorse_tok_drive();
    harness.with_drive(|drive, ctx| drive.update_hours_and_fatigue(ctx, 0.0));
    assert_eq!(
        harness.app.ctx.profile.as_ref().unwrap().hos.rules,
        HosRules::CanadaNorth60
    );
    assert!(harness
        .app
        .event_calls()
        .iter()
        .all(|(text, _)| !text.contains("hours rules")));

    harness.with_drive(|drive, ctx| {
        drive.trip.position_mi = 297.6;
        drive.update_hours_and_fatigue(ctx, 0.0);
        drive.update_after_crossing(ctx, 0.0);
        drive.update_hours_and_fatigue(ctx, 0.0);
        drive.update_after_crossing(ctx, 0.0);
    });
    assert_eq!(
        harness.app.ctx.profile.as_ref().unwrap().hos.rules,
        HosRules::Alaska
    );
    let announcements: Vec<_> = harness
        .app
        .event_calls()
        .into_iter()
        .filter(|(text, _)| {
            text == "Alaska hours rules: 15 hours of driving and 20 on duty, with no 30-minute break."
        })
        .collect();
    assert_eq!(
        announcements,
        vec![(
            "Alaska hours rules: 15 hours of driving and 20 on duty, with no 30-minute break."
                .to_string(),
            false,
        )]
    );
}

/// Enter a jurisdiction from a different rule set and return the one
/// announcement the switch speaks.
fn switch_announcement(mut harness: PlaytestHarness, from: HosRules, to: HosRules) -> String {
    harness.with_drive(|drive, ctx| drive.update_hours_and_fatigue(ctx, 0.0));
    assert_eq!(harness.app.ctx.profile.as_ref().unwrap().hos.rules, to);
    harness
        .app
        .ctx
        .profile
        .as_mut()
        .unwrap()
        .hos
        .set_rules(from);
    harness.clear_speech();
    harness.with_drive(|drive, ctx| {
        drive.update_hours_and_fatigue(ctx, 0.0);
        drive.update_after_crossing(ctx, 0.0);
    });
    assert_eq!(harness.app.ctx.profile.as_ref().unwrap().hos.rules, to);
    let spoken: Vec<_> = harness
        .app
        .event_calls()
        .into_iter()
        .map(|(text, _)| text)
        .filter(|text| text.contains("hours rules"))
        .collect();
    assert_eq!(spoken.len(), 1, "{spoken:?}");
    spoken[0].clone()
}

/// The order at a line is a rule: the crossing call is spoken and finishes,
/// then the time zone, then the units (Automatic), then the hours line. Spoken the moment the rules
/// changed, the hours line flushed the crossing call mid-sentence at the
/// Yukon line, and the time zone line was dropped as stale behind it.
#[test]
fn hours_line_follows_the_crossing_call_once_it_finishes() {
    let mut harness = whitehorse_tok_drive();
    hours_frame(&mut harness, 0.0);
    harness.with_drive(|drive, _| drive.trip.truck.velocity_mps = 45.0 * 0.44704);
    harness.clear_speech();
    let hours_line =
        "Alaska hours rules: 15 hours of driving and 20 on duty, with no 30-minute break.";
    // When each line was handed to the voice, on the harness clock. The
    // harness frame drains the queue, as the real frame does.
    let mut handed_at: Vec<(String, f64)> = Vec::new();
    for _ in 0..60 * 60 {
        let before = harness.app.event_calls().len();
        harness.drive_frames(1);
        harness.with_drive(|drive, ctx| drive.update_hours_and_fatigue(ctx, 1.0 / 60.0));
        let now = harness.clock_now();
        let calls = harness.app.event_calls();
        handed_at.extend(calls[before..].iter().map(|(text, _)| (text.clone(), now)));
        if calls[before..].iter().any(|(text, _)| text == hours_line) {
            break;
        }
    }
    let at = |prefix: &str| {
        handed_at
            .iter()
            .find(|(text, _)| text.starts_with(prefix))
            .map(|(_, at)| *at)
            .unwrap_or_else(|| panic!("no {prefix:?}: {handed_at:?}"))
    };
    // A line of a dozen words takes seconds to say; handed over in the
    // same frame, the next one cut it.
    assert!(
        at("Crossing into Alaska Time") - at("Crossing into Alaska near") >= 1.0,
        "{handed_at:?}"
    );
    assert!(
        at(hours_line) - at("Crossing into Alaska Time") >= 1.0,
        "{handed_at:?}"
    );
    let calls = harness.app.event_calls();
    let crossing = calls
        .iter()
        .position(|(text, _)| text.starts_with("Crossing into Alaska near"))
        .unwrap_or_else(|| panic!("no crossing call: {calls:?}"));
    let hours = calls
        .iter()
        .position(|(text, _)| text == hours_line)
        .unwrap_or_else(|| panic!("no hours line: {calls:?}"));
    let time_zone = calls
        .iter()
        .position(|(text, _)| text.starts_with("Crossing into Alaska Time"))
        .unwrap_or_else(|| panic!("no time zone line: {calls:?}"));
    // Automatic units leave kilometers at the Alaska line: that line comes
    // after the time zone and before the hours rules, and cuts neither.
    let units = calls
        .iter()
        .position(|(text, _)| text == "Speeds and distances are in miles now.")
        .unwrap_or_else(|| panic!("no units line: {calls:?}"));
    assert!(
        crossing < time_zone && time_zone < units && units < hours,
        "{calls:?}"
    );
    assert!(!calls[units].1, "the units line must not cut in: {calls:?}");
    assert!(
        at("Speeds and distances") - at("Crossing into Alaska Time") >= 1.0,
        "{handed_at:?}"
    );
    assert!(!calls[hours].1, "the hours line must not cut in: {calls:?}");
    assert_eq!(
        calls
            .iter()
            .filter(|(text, _)| text.starts_with("Crossing into Alaska near"))
            .count(),
        1,
        "{calls:?}"
    );
}

/// A time zone line keeps the default priority it had before the queue,
/// and nothing leaves the queue while the voice is speaking, so it waits
/// behind a navigation call rather than cut it. It is spoken at every zone
/// change in the lower 48, where an exit call can be on the voice.
#[test]
fn a_queued_time_zone_line_does_not_cut_a_navigation_call() {
    use freight_fate::app::SayEvent;
    use freight_fate::speech::EventPriority;
    use freight_fate::states::driving_updates::after_crossing::AfterCrossing;
    let mut harness = whitehorse_tok_drive();
    let exit_call = "In half a mile, take exit 12 on the right for Route 9 toward \
                     Fairbanks, then keep left at the fork and merge onto the \
                     highway heading north toward the city.";
    let time_zone = "Crossing into Alaska Time. It is now 2 AM.";
    harness.with_drive(|drive, ctx| {
        ctx.say_event_with(
            exit_call,
            SayEvent::queued()
                .priority(EventPriority::Important)
                .category(SpeechCategory::Navigation),
        );
        // A second line behind it, so the voice holds a backlog that a line
        // pushed in early would flush, exit call and all.
        ctx.say_event_with(
            "Speed limit 45 in one mile.",
            SayEvent::queued()
                .priority(EventPriority::Important)
                .category(SpeechCategory::Navigation),
        );
        drive.queue_after_crossing(AfterCrossing::TimeZone, time_zone, None);
    });
    let mut spoke_while_busy = false;
    for _ in 0..60 * 30 {
        harness.advance_clock(1.0 / 60.0);
        let before = harness.app.event_calls().len();
        harness.with_drive(|drive, ctx| {
            let busy = ctx.event_voice_busy();
            drive.update_after_crossing(ctx, 1.0 / 60.0);
            spoke_while_busy |= busy && drive.after_crossing.is_empty();
        });
        if harness.app.event_calls().len() > before {
            break;
        }
    }
    let calls = harness.app.event_calls();
    assert!(!spoke_while_busy, "{calls:?}");
    assert_eq!(
        calls.last(),
        Some(&(time_zone.to_string(), false)),
        "{calls:?}"
    );
    assert!(
        calls.iter().all(|(_, interrupting)| !interrupting),
        "the time zone line cut the exit call: {calls:?}"
    );
    assert_eq!(
        calls.iter().filter(|(text, _)| text == exit_call).count(),
        1,
        "the exit call was cut and handed back: {calls:?}"
    );
    // Every line at a crossing is released at Important since the Blaine
    // playtest (2026-12-11); the queue still waits for a quiet voice.
    assert_eq!(
        AfterCrossing::TimeZone.priority(),
        Some(EventPriority::Important)
    );
    assert_eq!(
        AfterCrossing::Units.priority(),
        Some(EventPriority::Important)
    );
    assert_eq!(
        AfterCrossing::Crossing.priority(),
        Some(EventPriority::Important)
    );
    assert_eq!(
        AfterCrossing::HoursRules.priority(),
        Some(EventPriority::Important)
    );
}

/// A line is never dropped, however long the channel is held. An ice
/// hazard held the ambient queue past its 12-second age limit and "Crossing
/// into Yukon" was never said (brief 5 drives, 2026-11-22). Held for 30
/// seconds across the Yukon-Alaska line, the crossing call, the time zone
/// and the hours rules all wait, then play once each, in order.
#[test]
fn a_crossing_held_thirty_seconds_still_plays_in_order() {
    let mut harness = whitehorse_tok_drive();
    hours_frame(&mut harness, 0.0);
    harness.with_drive(|drive, _| drive.trip.position_mi = 296.99);
    harness.clear_speech();
    let dt = 1.0 / 60.0;
    let frame = |harness: &mut PlaytestHarness, hold: bool| {
        harness.advance_clock(dt);
        harness.with_drive(|drive, ctx| {
            drive.hazard_deadline = hold.then_some(60.0);
            drive.trip.truck.velocity_mps = 45.0 * 0.44704;
            let events = drive.trip.update(dt);
            for event in &events {
                drive.handle_trip_event(ctx, event);
            }
            drive.update_hours_and_fatigue(ctx, dt);
            drive.update_after_crossing(ctx, dt);
            drive.update_ambient_events(ctx, dt);
        });
    };
    for _ in 0..60 * 30 {
        frame(&mut harness, true);
    }
    let position = harness.read_drive(|drive| drive.trip.position_mi);
    assert!(position > 297.1, "the truck crossed the line: {position}");
    let held = harness.app.event_calls();
    assert!(
        held.iter()
            .all(|(text, _)| !text.starts_with("Crossing into Alaska")
                && !text.contains("hours rules")),
        "spoken during the hold: {held:?}"
    );
    for _ in 0..60 * 60 {
        frame(&mut harness, false);
    }
    let calls = harness.app.event_calls();
    let position_of = |prefix: &str| {
        let found: Vec<_> = calls
            .iter()
            .enumerate()
            .filter(|(_, (text, _))| text.starts_with(prefix))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(found.len(), 1, "{prefix:?} once: {calls:?}");
        found[0]
    };
    let crossing = position_of("Crossing into Alaska near");
    let time_zone = position_of("Crossing into Alaska Time");
    let hours = position_of("Alaska hours rules");
    assert!(crossing < time_zone && time_zone < hours, "{calls:?}");
}

#[test]
fn hos_north_of_60_notice_names_the_federal_canadian_rules() {
    let spoken = switch_announcement(
        whitehorse_tok_drive(),
        HosRules::Alaska,
        HosRules::CanadaNorth60,
    );
    assert_eq!(
        spoken,
        "North of 60 hours rules: 15 hours of driving and 18 on duty in a 20-hour work day."
    );
    assert!(!spoken.contains("Yukon"), "{spoken}");
}

#[test]
fn hos_south_of_60_notice_counts_sixteen_hours_from_the_break() {
    let mut harness = PlaytestHarness::new();
    harness.start_route(
        "dawson_creek_bc_ca",
        "fort_st_john_bc_ca",
        RouteSetup::seeded(2203).cities(&["dawson_creek_bc_ca", "fort_st_john_bc_ca"]),
    );
    harness.with_drive(|drive, _| {
        drive.departure_checked = true;
        drive.trip.position_mi = 10.0;
    });
    let spoken = switch_announcement(harness, HosRules::Us, HosRules::CanadaSouth60);
    assert_eq!(
        spoken,
        "Canadian hours rules: 13 hours of driving and 14 on duty in a 16-hour work day."
    );
}

#[test]
fn hos_jurisdiction_switches_silently_when_not_enforced() {
    let mut harness = whitehorse_tok_drive();
    harness.app.ctx.settings.hos_mode = "off".to_string();
    harness.with_drive(|drive, ctx| drive.update_hours_and_fatigue(ctx, 0.0));
    assert_eq!(
        harness.app.ctx.profile.as_ref().unwrap().hos.rules,
        HosRules::CanadaNorth60
    );
    harness.with_drive(|drive, ctx| {
        drive.trip.position_mi = 297.6;
        drive.update_hours_and_fatigue(ctx, 0.0);
    });
    assert_eq!(
        harness.app.ctx.profile.as_ref().unwrap().hos.rules,
        HosRules::Alaska
    );
    assert!(harness
        .app
        .event_calls()
        .iter()
        .all(|(text, _)| !text.contains("hours rules")));
}

// -- the warnings the drive speaks ---------------------------------------------------

#[test]
fn test_hos_violation_speech_interrupts_but_threshold_warning_does_not() {
    let mut harness = a_drive("HOS Interrupt");
    harness.app.ctx.settings.hos_mode = "realistic".to_string();
    harness.app.ctx.settings.time_scale = 60.0;
    let drive_limit = hos::limits("realistic").expect("realistic has limits").0;
    harness.with_drive(|d, _| {
        d.trip.time_scale = 60.0;
        d.truck_mut().velocity_mps = 25.0; // past 50 mph: full compression
    });

    {
        let p = harness.app.ctx.profile.as_mut().expect("a career");
        // Less left than the drive needs, so the countdown has a reason
        // to speak.
        p.hos.driving_min = drive_limit - 31.0;
        p.hos.duty_min = p.hos.driving_min;
        p.hos.since_break_min = 0.0;
    }
    let audio = harness.app.record_audio();
    let played = |key: &str| audio.borrow().played.iter().any(|(k, _, _)| k == key);
    harness.clear_speech();
    hours_frame(&mut harness, 1.0);
    let calls = harness.app.event_calls();
    let warning = calls
        .iter()
        .find(|(text, _)| text.starts_with("30 minutes of driving left."))
        .unwrap_or_else(|| panic!("the countdown was never spoken: {calls:?}"));
    assert!(!warning.1, "the countdown must not cut the driver off");
    assert!(
        played("ui/warning"),
        "the countdown sounds the warning tone, as it did through 1.9.4"
    );
    assert!(!played("ui/notify"), "not the menu notice chime");
    audio.borrow_mut().played.clear();

    {
        let p = harness.app.ctx.profile.as_mut().expect("a career");
        p.hos.driving_min = drive_limit - 0.5;
        p.hos.duty_min = p.hos.driving_min;
        p.hos.since_break_min = 0.0;
        p.hos.warned.clear();
    }
    harness.clear_speech();
    hours_frame(&mut harness, 1.0);
    // Python read `spoken[-1]` because its stub replaced `ctx.say_event`
    // outright, so the pacer never ran. Here it does, and cutting the
    // countdown off mid-sentence requeues it BEHIND the violation -- the
    // interrupted line comes back rather than being lost. So the violation is
    // looked up by name instead of by position.
    let calls = harness.app.event_calls();
    let violation = calls
        .iter()
        .find(|(text, _)| text.ends_with("Driving on risks fines at inspections."))
        .unwrap_or_else(|| panic!("the violation was never spoken: {calls:?}"));
    assert!(violation.1, "a violation interrupts");
    assert!(played("ui/warning"), "a violation sounds the alarm");
}

#[test]
fn test_severe_fatigue_drift_warning_is_urgent() {
    let mut harness = a_drive("Drowsy");
    // The drift line belongs to Realistic: Chill has no nod-offs to drift.
    harness
        .app
        .ctx
        .settings
        .set_physics_mode(ff_core::settings::DrivingPhysicsMode::Realistic);
    harness.with_drive(|d, _| {
        d.truck_mut().physics_mode = ff_core::settings::DrivingPhysicsMode::Realistic
    });
    harness.app.ctx.profile.as_mut().expect("a career").fatigue = hos::FATIGUE_SEVERE;
    harness.with_drive(|d, _| d.truck_mut().velocity_mps = 20.0);
    harness.clear_speech();

    hours_frame(&mut harness, 1.0);

    let warning = harness
        .app
        .event_calls()
        .last()
        .cloned()
        .expect("the drowsiness warning is spoken");
    assert!(warning.0.starts_with("Dangerously drowsy"), "{warning:?}");
    assert!(warning.1, "dangerous drowsiness interrupts");
}

#[test]
fn test_fatigued_driver_gets_a_shorter_hazard_window() {
    let mut harness = a_drive_scaled("Tired Reactions", Some(20.0));
    let hazard = |deadline_s: f64| TripEvent {
        kind: TripEventKind::Hazard,
        message: "Brake now!".into(),
        data: TripEventData {
            deadline_s: Some(deadline_s),
            ..Default::default()
        },
    };

    harness.app.ctx.profile.as_mut().expect("a career").fatigue = 0.0;
    let event = hazard(6.0);
    harness.with_drive(move |d, ctx| d.handle_trip_event(ctx, &event));
    let fresh = harness
        .read_drive(|d| d.hazard_deadline)
        .expect("a hazard deadline");

    harness.app.ctx.profile.as_mut().expect("a career").fatigue = 100.0;
    let event = hazard(6.0);
    harness.with_drive(move |d, ctx| d.handle_trip_event(ctx, &event));
    let tired = harness
        .read_drive(|d| d.hazard_deadline)
        .expect("a hazard deadline");
    assert!(approx(tired, fresh - 2.4), "{tired} vs {fresh}");

    // ...but never below the floor no human reacts under, whatever the rolled
    // slack says: a drowsy driver reacts late, not instantly.
    let event = hazard(1.5);
    harness.with_drive(move |d, ctx| d.handle_trip_event(ctx, &event));
    let floor = harness.with_drive(|d, _| {
        d.hazard_deadline.expect("a hazard deadline") - d.aeb_engage_s(d.hazard_target_mph(None))
    });
    assert!(approx(floor, HAZARD_MIN_REACTION_S), "{floor}");
}

// -- the rest stop menu ---------------------------------------------------------------

#[test]
fn test_rest_stop_menu_break_and_sleep() {
    let mut harness = a_drive("Rest Menu");
    sleep_stop_here(&mut harness);
    harness.with_drive(|d, _| {
        d.trip.weather.climate = "pacific_northwest".to_string();
        d.trip.weather.game_hours = Some(120.0 * 24.0 + 15.0);
        assert!((0.0..=30.0).contains(&d.trip.weather.parked_temperature_c().unwrap()));
    });
    {
        let p = harness.app.ctx.profile.as_mut().expect("a career");
        p.hos.drive(490.0); // past the break rule
        p.fatigue = 50.0;
    }

    press_t(&mut harness);
    assert!(harness.state_is::<RestStopState>());
    let rows = harness.menu_labels();
    assert!(
        rows.iter().any(|row| row == "Take a 30-minute break"),
        "{rows:?}"
    );
    assert!(rows.iter().any(|row| row == "Sleep 10 hours"), "{rows:?}");

    let minutes_before = harness.read_drive(|d| d.trip.game_minutes);
    harness.select_menu_item("Take a 30-minute break");
    assert!(approx(
        harness.read_drive(|d| d.trip.game_minutes),
        minutes_before + 30.0
    ));
    {
        let p = harness.app.ctx.profile.as_ref().expect("a career");
        assert_eq!(p.hos.since_break_min, 0.0);
        assert!(approx(p.fatigue, 15.0), "{}", p.fatigue);
    }

    // The break is the first half hour of the ten.
    harness.select_menu_item("Sleep 9.5 hours more to finish a 10-hour reset");
    harness.select_menu_item("Sleep 9.5 hours more to finish a 10-hour reset");
    assert!(approx(
        harness.read_drive(|d| d.trip.game_minutes),
        minutes_before + 600.0
    ));
    {
        let p = harness.app.ctx.profile.as_ref().expect("a career");
        assert_eq!(p.hos.driving_min, 0.0);
        assert_eq!(p.hos.duty_min, 0.0);
        assert_eq!(p.fatigue, 0.0);
    }

    harness.key(InputEvent::key(Key::Escape));
    assert!(harness.state_is::<DrivingState>());
}

#[test]
fn test_food_and_coffee_break_boosts_alertness_without_resetting_break_rule() {
    let mut harness = a_drive("Coffee");
    sleep_stop_here(&mut harness);
    {
        let p = harness.app.ctx.profile.as_mut().expect("a career");
        p.hos.drive(100.0);
        p.fatigue = 55.0;
    }

    press_t(&mut harness);
    assert!(harness.state_is::<RestStopState>());
    let help = harness.with_state::<RestStopState, _>(|state, ctx| {
        let items = state.build_items(ctx);
        items
            .iter()
            .find(|item| item.text(state, ctx) == "Food and coffee break")
            .map(|item| item.help_text(state, ctx))
            .expect("the coffee row")
    });
    assert!(help.contains("Coffee eases fatigue a little"), "{help}");
    assert!(
        help.contains(
            "the lift wears off in two hours, and a second coffee before then adds nothing"
        ),
        "{help}"
    );
    assert!(
        help.contains("Does not satisfy the 30-minute break rule"),
        "{help}"
    );

    let minutes_before = harness.read_drive(|d| d.trip.game_minutes);
    harness.clear_speech();
    harness.select_menu_item("Food and coffee break");

    assert!(approx(
        harness.read_drive(|d| d.trip.game_minutes),
        minutes_before + 15.0
    ));
    {
        let p = harness.app.ctx.profile.as_ref().expect("a career");
        assert!(
            approx(p.hos.since_break_min, 100.0),
            "{}",
            p.hos.since_break_min
        );
        assert!(approx(p.fatigue, 47.0), "{}", p.fatigue);
    }
    let said = last(&harness);
    assert!(said.contains("Eases fatigue"), "{said}");
    assert!(
        said.contains("Does not count as your 30-minute break"),
        "{said}"
    );
}

#[test]
fn test_sleep_capable_stop_offers_sleeper_split_choices() {
    let mut harness = a_drive("Split Choices");
    sleep_stop_here(&mut harness);

    press_t(&mut harness);
    assert!(harness.state_is::<RestStopState>());
    let rows = harness.menu_labels();
    for hours in [2, 3, 7, 8] {
        assert!(
            rows.contains(&format!("Sleep {hours} hours in sleeper berth")),
            "{rows:?}"
        );
    }
    assert!(rows.contains(&"Sleep 10 hours".to_string()), "{rows:?}");
    let back_help = harness.with_state::<RestStopState, _>(|state, ctx| {
        let items = state.build_items(ctx);
        items
            .iter()
            .find(|item| item.text(state, ctx) == "Back to the road")
            .map(|item| item.help_text(state, ctx))
            .expect("the row that leaves the stop")
    });
    assert!(!back_help.is_empty(), "the way out must say what it does");
}

#[test]
fn test_split_sleeper_rest_action_advances_clock_and_speaks_status() {
    let mut harness = a_drive("Split Rest");
    sleep_stop_here(&mut harness);
    press_t(&mut harness);
    assert!(harness.state_is::<RestStopState>());
    let before = harness.read_drive(|d| d.trip.game_minutes);
    {
        let p = harness.app.ctx.profile.as_mut().expect("a career");
        p.achievements.retain(|id| id != "slept_on_route");
    }
    harness.clear_speech();

    harness.select_menu_item("Sleep 8 hours in sleeper berth");
    harness.select_menu_item("Sleep 8 hours in sleeper berth");

    assert!(approx(
        harness.read_drive(|d| d.trip.game_minutes),
        before + 480.0
    ));
    assert_eq!(
        harness
            .app
            .ctx
            .profile
            .as_ref()
            .expect("a career")
            .hos
            .status,
        "sleeper_berth"
    );
    // A split rest is not the full ten hours, so Five-by-Two stays locked.
    let lines = spoken(&harness);
    assert!(
        lines.iter().any(|line| line.contains("Split rest started")),
        "no pending-split status line: {lines:#?}"
    );
    assert!(
        !lines.iter().any(|line| line.contains("New achievement!")),
        "{lines:#?}"
    );
    assert!(!harness
        .app
        .ctx
        .profile
        .as_ref()
        .expect("a career")
        .achievements
        .iter()
        .any(|id| id == "slept_on_route"));

    harness.clear_speech();
    harness
        .app
        .ctx
        .profile
        .as_mut()
        .expect("a career")
        .hos
        .drive(300.0);
    harness.select_menu_item("Sleep 2 hours in sleeper berth");
    harness.select_menu_item("Sleep 2 hours in sleeper berth");

    let completed = spoken(&harness)
        .into_iter()
        .find(|line| line.contains("Sleeper split credited"))
        .unwrap_or_else(|| {
            panic!(
                "the completed split was never spoken: {:#?}",
                spoken(&harness)
            )
        });
    assert!(completed.contains("of driving left"), "{completed}");
    assert!(completed.contains("Then a 10-hour rest."), "{completed}");
}

/// The long half of a split stops the duty window while it runs. A tester
/// with 7 hours of duty on the clock slept 8 in the berth and woke to a
/// closed window (2026-09-11); now the window waits, and the wake-up line
/// says so.
#[test]
fn test_long_sleeper_period_pauses_duty_window_and_says_so() {
    let mut harness = a_drive("Split Pause");
    sleep_stop_here(&mut harness);
    press_t(&mut harness);
    assert!(harness.state_is::<RestStopState>());
    harness
        .app
        .ctx
        .profile
        .as_mut()
        .expect("a career")
        .hos
        .drive(420.0);
    // The drive so far already put some duty on the clock; the window must
    // read exactly the same after the sleep as before it.
    let before = harness
        .app
        .ctx
        .profile
        .as_ref()
        .expect("a career")
        .hos
        .clone();
    harness.clear_speech();

    harness.select_menu_item("Sleep 8 hours in sleeper berth");
    harness.select_menu_item("Sleep 8 hours in sleeper berth");

    let hos = harness
        .app
        .ctx
        .profile
        .as_ref()
        .expect("a career")
        .hos
        .clone();
    assert!(
        approx(hos.duty_min, before.duty_min),
        "duty window ran on: {} -> {}",
        before.duty_min,
        hos.duty_min
    );
    assert!(
        approx(hos.driving_min, before.driving_min),
        "{}",
        hos.driving_min
    );
    assert!(!hos.in_violation("realistic"));
    let woke = spoken(&harness)
        .into_iter()
        .find(|line| line.contains("You slept 8 hours"))
        .unwrap_or_else(|| panic!("no wake-up line: {:#?}", spoken(&harness)));
    let left = ff_core::sim::hos::hours_text(14.0 * 60.0 - before.duty_min);
    assert!(
        woke.contains(&format!(
            "your work day paused while you slept. It ends in {left}, at "
        )),
        "{woke}"
    );
    assert!(woke.contains("Split rest started"), "{woke}");
}

#[test]
fn bunk_sleep_preserves_an_idling_engine_and_a_driver_can_shut_it_off() {
    let mut harness = a_drive("Choose Overnight Power");
    sleep_stop_here(&mut harness);
    let starting_fuel = 60.0;
    let expected_burn = harness.with_drive(|d, _| {
        let truck = d.truck_mut();
        truck.fuel_gal = starting_fuel;
        truck.set_air_ready(true);
        truck.start_engine();
        truck.idle_fuel_burn_rate() * 36000.0
    });
    press_t(&mut harness);
    assert!(harness.state_is::<RestStopState>());
    harness.clear_speech();

    harness.select_menu_item("Sleep 10 hours");
    let forecast = harness.transcript_text();
    assert!(forecast.contains("Engine idling."), "{forecast}");
    assert!(forecast.contains("Expect to use"), "{forecast}");
    assert_eq!(harness.read_drive(|d| d.truck().fuel_gal), starting_fuel);
    harness.select_menu_item("Sleep 10 hours");
    assert!(harness.read_drive(|d| d.truck().engine_on && d.truck().air_ready()));
    assert!(approx(
        harness.read_drive(|d| d.truck().fuel_gal),
        starting_fuel - expected_burn
    ));
    assert!(harness.transcript_text().contains("You slept 10 hours"));

    harness.select_menu_item("Shut down the engine");
    let remaining = harness.read_drive(|d| d.truck().fuel_gal);
    harness.clear_speech();
    harness.select_menu_item("Sleep 10 hours");
    harness.select_menu_item("Sleep 10 hours");
    let wake = harness.transcript_text();
    assert!(wake.contains("Engine off, air 55 psi."), "{wake}");
    assert!(!wake.contains("You shut down the engine."), "{wake}");
    assert_eq!(harness.read_drive(|d| d.truck().fuel_gal), remaining);
    assert!(harness.read_drive(|d| !d.truck().engine_on && !d.truck().air_ready()));

    harness.select_menu_item("Back to the road");
    assert!(harness.state_is::<DrivingState>());
    harness.press_key(Key::E, Some('e'));
    assert!(harness.read_drive(|d| d.trip.truck.engine_on));
    for _ in 0..200 {
        harness.advance_clock(0.2);
        harness.with_drive(|d, ctx| d.update_frame(ctx, 0.2));
        if harness.read_drive(|d| d.trip.truck.air_ready()) {
            break;
        }
    }
    assert!(harness.read_drive(|d| d.trip.truck.air_ready()));
    harness.press_key(Key::P, Some('p'));
    assert!(!harness.read_drive(|d| d.trip.truck.parking_brake));
}

#[test]
fn a_fuel_only_stop_offers_no_lot_sleep_and_no_motel() {
    let mut harness = a_drive("Cardlock");
    let at_mi = here(&harness);
    // A cardlock is pumps and nothing else: no lot to sleep in, no motel.
    let mut cardlock = RoadStop::new("AFD Wonowon cardlock", at_mi, "fuel_station");
    cardlock.actions = vec!["fuel".to_string()];
    let rows = rest_rows(&mut harness, cardlock);
    assert!(
        rows.iter()
            .any(|row| row.starts_with("Refuel") || row.starts_with("Fuel")),
        "{rows:?}"
    );
    assert!(
        !rows
            .iter()
            .any(|row| row.contains("Sleep") || row.starts_with("Motel room")),
        "{rows:?}"
    );
}

#[test]
fn test_break_only_stop_always_offers_emergency_lot_sleep() {
    let mut harness = a_drive("Lot Sleep"); // fresh hours, not tired
    let at_mi = here(&harness);

    // A break/fuel stop (no sleeper) still offers a lot sleep -- you can
    // always choose to sleep, even with hours to spare.
    let mut break_only = RoadStop::new("Roadside Rest", at_mi, "rest_area");
    break_only.actions = ["break", "fuel"].iter().map(|a| a.to_string()).collect();
    break_only.parking = "day_only".to_string();
    let rows = rest_rows(&mut harness, break_only);
    assert!(
        rows.contains(&"Sleep 10 hours in the lot".to_string()),
        "{rows:?}"
    );
    assert!(
        !rows.contains(&"Emergency sleep in the lot".to_string()),
        "{rows:?}"
    );
    assert!(!rows.contains(&"Sleep 10 hours".to_string()), "{rows:?}");
    assert!(
        !rows.iter().any(|row| row.contains("sleeper berth")),
        "{rows:?}"
    );

    // A sleeper stop offers the full sleep instead, not the lot fallback.
    let mut sleeper = RoadStop::new("Big Truck Stop", at_mi, "truck_stop");
    sleeper.actions = ["break", "fuel", "sleep"]
        .iter()
        .map(|a| a.to_string())
        .collect();
    sleeper.parking = "overnight".to_string();
    let rows = rest_rows(&mut harness, sleeper);
    assert!(rows.contains(&"Sleep 10 hours".to_string()), "{rows:?}");
    assert!(
        !rows.contains(&"Emergency sleep in the lot".to_string()),
        "{rows:?}"
    );
}

/// `[i.text for i in RestStopState(ctx, driving, stop).build_items()]`.
fn rest_rows(harness: &mut PlaytestHarness, stop: RoadStop) -> Vec<String> {
    use freight_fate::states::driving_menu_states::DriveRef;
    let drive = harness.shared_driving().expect("a drive on the stack");
    let mut state = RestStopState::with_drive(DriveRef::of(&drive), stop, false);
    let items = state.build_items(&mut harness.app.ctx);
    items
        .iter()
        .map(|item| item.text(&state, &harness.app.ctx))
        .collect()
}

#[test]
fn test_parking_never_full_during_the_day() {
    let mut harness = a_drive("Daylight Lot");
    sleep_stop_here(&mut harness);
    let hour = harness.read_drive(|d| d.trip.local_hour());
    assert!(
        (4.0..20.0).contains(&hour),
        "a career starts in daylight; this one started at {hour}"
    );

    press_t(&mut harness); // the lot has room at this hour

    assert!(harness.state_is::<RestStopState>());
}

// -- the full lot and the shoulder -------------------------------------------------------

#[test]
fn test_full_parking_offers_drive_on_and_shoulder() {
    // A seeded corridor rather than whatever dispatch drew: the lot, the
    // ticket and the damage are three independent rolls on `(trip_seed,
    // mile)`, and a 30-mile assigned run does not always contain a mile that
    // wins all three. This one is long enough that it always does, and it is
    // the same road every run.
    use freight_fate::playtest::harness::RouteSetup;
    let mut harness = PlaytestHarness::new();
    harness.start_route(
        "Chicago",
        "Indianapolis",
        RouteSetup::seeded(7).named("Full Lot"),
    );
    harness.with_drive(|d, _| {
        d.trip.set_npc_vehicles(Vec::new());
        d.trip.traffic_manager.rolling_bubble = false;
        d.trip.zones.retain(|zone| zone.aadt.is_none());
        d.weather_mut().current = WeatherKind::Clear;
        d.departure_checked = true;
        d.truck_mut().set_air_ready(false);
    });
    let seed = harness.read_drive(|d| d.trip_seed);
    // The real rules fill a lot only in the small hours: park the clock at the
    // deepest crunch and put the stop on a mile where this seed rolls all three.
    let hour = set_local_hour(&mut harness, 3.5);
    let total = harness.read_drive(|d| d.trip.total_miles());
    let at_mi = a_full_lot_and_ticketed_mile(seed, hour, 1.0, total - 1.0);
    let mut stop = RoadStop::new("Test Travel Center", at_mi, "travel_center");
    stop.actions = ["park", "save", "fuel", "food", "break", "sleep"]
        .iter()
        .map(|a| a.to_string())
        .collect();
    stop.parking = "confirmed".to_string();
    let staged = stop.clone();
    harness.with_drive(move |d, _| {
        d.trip.stops = vec![staged];
        d.trip.position_mi = at_mi;
        d.truck_mut().velocity_mps = 0.0;
    });
    harness.clear_speech();

    press_t(&mut harness);
    assert!(harness.state_is::<ParkingFullState>());
    let rows = harness.menu_labels();
    assert!(
        rows.iter().any(|row| row.starts_with("Drive on")),
        "{rows:?}"
    );
    assert!(rows.iter().any(|row| row.contains("shoulder")), "{rows:?}");

    harness.select_menu_item("Park on the shoulder and sleep");
    assert!(harness.state_is::<ShoulderSleepConfirmationState>());
    let said = last(&harness);
    assert!(said.contains("Emergency shoulder sleep:"), "{said}");
    assert!(
        said.contains("possible") || said.contains("may be ticketed"),
        "{said}"
    );

    // shoulder parking: HOS reset, fatigue floor 30, deadline kept counting
    let money_before = {
        let p = harness.app.ctx.profile.as_mut().expect("a career");
        p.hos.drive(700.0);
        p.fatigue = 95.0;
        p.money()
    };
    let damage_before = harness_damage(&harness);
    let minutes_before = harness.read_drive(|d| d.trip.game_minutes);
    let construction = harness.with_drive(|d, _| d.trip.in_construction_zone());
    harness.clear_speech();
    harness.select_menu_item("Sleep on the shoulder anyway");

    assert!(harness.state_is::<DrivingState>());
    assert!(approx(
        harness.read_drive(|d| d.trip.game_minutes),
        minutes_before + 600.0
    ));
    {
        let p = harness.app.ctx.profile.as_ref().expect("a career");
        assert_eq!(p.hos.driving_min, 0.0);
        // Poor sleep: 5 points an hour off 95.
        assert_eq!(p.fatigue, hos::rest_poor_sleep(95.0, hos::SLEEP_MIN));
        assert_eq!(p.fatigue, 45.0);
        // A clean career parked clear of roadwork pays the base amount; the
        // helper is asked so a rebalance moves one number, not this test.
        let expected = enforcement::citation_fine(hos::SHOULDER_FINE, 0, construction, None);
        assert!(approx(p.money(), money_before - expected), "{}", p.money());
        assert!(p.active_trip.is_some());
    }
    assert!(approx(
        harness_damage(&harness),
        damage_before + hos::SHOULDER_DAMAGE_PCT
    ));
    let wake = spoken(&harness)
        .into_iter()
        .find(|line| line.contains("sleep poorly on the shoulder"))
        .unwrap_or_else(|| panic!("no shoulder wake line: {:#?}", spoken(&harness)));
    assert!(wake.contains("Engine off, air 55 psi."), "{wake}");
    assert!(
        !wake.contains("Back to the road"),
        "there is no stop menu to go back to: {wake}"
    );
}

fn harness_damage(harness: &PlaytestHarness) -> f64 {
    harness.read_drive(|d| d.trip.truck.damage_pct)
}

#[test]
fn test_emergency_shoulder_sleep_pause_menu_constraints() {
    let mut harness = a_drive("Pause Shoulder");
    let stop = sleep_stop_here(&mut harness);
    harness
        .app
        .ctx
        .profile
        .as_mut()
        .expect("a career")
        .hos
        .drive(500.0);
    assert!(
        harness
            .with_drive(|d, ctx| d.emergency_shoulder_sleep_reason(ctx))
            .is_none(),
        "a route point is right here; its own menu is the answer"
    );

    park_away_from_stops(&mut harness, &stop);
    harness.with_drive(|d, _| d.truck_mut().velocity_mps = 15.0);
    assert!(
        harness
            .with_drive(|d, ctx| d.emergency_shoulder_sleep_reason(ctx))
            .is_none(),
        "you cannot sleep while rolling"
    );

    harness.with_drive(|d, _| d.truck_mut().velocity_mps = 0.0);
    let reason = harness
        .with_drive(|d, ctx| d.emergency_shoulder_sleep_reason(ctx))
        .expect("a reason once stopped and out of hours");
    assert!(
        reason.contains("past your hours-of-service limit"),
        "{reason}"
    );

    harness.press_key(Key::Escape, None);
    assert!(harness.state_is::<PauseMenuState>());
    let rows = harness.menu_labels();
    assert!(
        rows.iter().any(|row| row == "Emergency shoulder sleep"),
        "{rows:?}"
    );

    harness.clear_speech();
    harness.select_menu_item("Emergency shoulder sleep");
    assert!(harness.state_is::<ShoulderSleepConfirmationState>());
    let said = spoken(&harness)
        .into_iter()
        .find(|line| line.contains("Emergency shoulder sleep:"))
        .unwrap_or_default();
    assert!(
        said.contains("hours of service reset if enforced"),
        "{:?}",
        spoken(&harness)
    );
    assert!(said.contains("light damage possible"), "{said}");
    assert_eq!(
        harness.focused_label().expect("a focused row"),
        "Cancel and keep looking for a safe stop"
    );
    let intro = harness.with_state::<ShoulderSleepConfirmationState, _>(|state, _| {
        Menu::menu(state).intro_help.clone()
    });
    assert!(intro.contains("Escape cancels"), "{intro}");
    assert!(!intro.contains("road"), "{intro}");
}

#[test]
fn test_t_opens_roadside_sleep_confirmation_at_safe_stop() {
    // Python parametrized over (0.0 mph, Return) and (0.5 mph, Escape).
    for (speed_mph, cancel) in [(0.0, Key::Return), (0.5, Key::Escape)] {
        let mut harness = a_drive("Roadside Sleep");
        let stop = sleep_stop_here(&mut harness);
        park_away_from_stops(&mut harness, &stop);
        let planned_key = stop.key();
        harness.with_drive(move |d, _| {
            d.truck_mut().velocity_mps = speed_mph * MPS_PER_MPH;
            d.truck_mut().throttle = 0.4;
            d.trip.planned_stop_key = Some(planned_key.clone());
            d.selected_stop_key = Some(planned_key);
            d.selected_stop_assist_armed = true;
        });
        harness.clear_speech();

        press_t(&mut harness);

        assert!(
            harness.state_is::<ShoulderSleepConfirmationState>(),
            "at {speed_mph} mph"
        );
        assert!(harness
            .focused_label()
            .expect("a focused row")
            .starts_with("Cancel"));
        let said = last(&harness);
        assert!(said.contains("poor rest"), "{said}");
        assert!(said.contains("light damage possible"), "{said}");
        harness.with_drive(|d, _| {
            assert!(d.trip.planned_stop_key.is_some());
            assert!(d.selected_stop_key.is_some());
            assert_eq!(d.trip.truck.velocity_mps, 0.0);
            assert_eq!(d.trip.truck.throttle, 0.0);
            assert_eq!(d.trip.truck.brake, 1.0);
            assert!(d.trip.truck.parking_brake);
        });

        harness.clear_speech();
        harness.key(InputEvent::key(cancel));
        assert!(harness.state_is::<DrivingState>());
        let said = last(&harness);
        assert!(
            said.starts_with("Shoulder sleep canceled. Back on the road."),
            "{said}"
        );
        assert!(said.contains("Parking brake set"), "{said}");
        assert!(said.contains("P releases it"), "{said}");
        drop(harness);
    }
}

#[test]
fn test_t_plans_rest_instead_of_opening_roadside_sleep_while_moving() {
    // Python parametrized over three rolling speeds either side of the
    // docking threshold.
    for speed_mph in [0.5001, 1.0, 3.0] {
        let mut harness = a_drive("Rolling Rest");
        let stop = sleep_stop_here(&mut harness);
        park_away_from_stops(&mut harness, &stop);
        harness.with_drive(move |d, _| d.truck_mut().velocity_mps = speed_mph * MPS_PER_MPH);
        let minutes_before = harness.read_drive(|d| d.trip.game_minutes);
        harness.clear_speech();

        press_t(&mut harness);

        assert!(harness.state_is::<DrivingState>(), "at {speed_mph} mph");
        // Python allowed either the plan or the decline, because which one it
        // got depended on the drawn route. This road has its one stop behind
        // the truck, so the decline is the only honest answer -- and what T
        // must never do while rolling is open roadside sleep.
        let said = last(&harness);
        assert_eq!(said, "No sleep stop ahead. Shoulder sleep available.");
        assert_eq!(harness.read_drive(|d| d.trip.game_minutes), minutes_before);
        assert!(!harness.read_drive(|d| d.trip.truck.parking_brake));
        drop(harness);
    }
}

#[test]
fn test_parking_brake_settles_walking_pace_before_pause() {
    let mut harness = a_drive("Walking Pace");
    let stop = sleep_stop_here(&mut harness);
    // The lot has room at this hour: `parking_is_full` never fires before 8 PM
    // (Python monkeypatched it to False for the same reason).
    let hour = harness.read_drive(|d| d.trip.local_hour());
    assert!((4.0..20.0).contains(&hour), "{hour}");
    assert!(!hos::parking_is_full(
        harness.read_drive(|d| d.trip_seed),
        stop.at_mi,
        hour,
        stop.parking_spaces
    ));
    harness.with_drive(|d, _| d.truck_mut().velocity_mps = 1.0 * MPS_PER_MPH);

    harness.press_key(Key::P, Some('p'));
    harness.with_drive(|d, _| {
        assert_eq!(d.trip.truck.velocity_mps, 0.0);
        assert!(d.trip.truck.parking_brake);
    });

    harness.press_key(Key::Escape, None);
    assert!(harness.state_is::<PauseMenuState>());
    assert!(
        !harness
            .menu_labels()
            .iter()
            .any(|row| row == "Emergency shoulder sleep"),
        "a route point is right here: {:?}",
        harness.menu_labels()
    );

    harness.key(InputEvent::key(Key::Escape));
    press_t(&mut harness);
    assert!(harness.state_is::<RestStopState>());
    harness.with_drive(|d, _| {
        assert_eq!(d.trip.truck.velocity_mps, 0.0);
        assert_eq!(d.trip.truck.brake, 1.0);
        assert!(d.trip.truck.parking_brake);
    });
}

#[test]
fn test_shoulder_sleep_revalidates_stop_and_unwinds_without_stale_pause_speech() {
    let mut harness = a_drive("Revalidate");
    let stop = sleep_stop_here(&mut harness);
    park_away_from_stops(&mut harness, &stop);
    harness.with_drive(|d, _| d.truck_mut().velocity_mps = 0.0);
    harness.press_key(Key::Escape, None);
    assert!(harness.state_is::<PauseMenuState>());
    harness.select_menu_item("Emergency shoulder sleep");
    assert!(harness.state_is::<ShoulderSleepConfirmationState>());

    harness.with_drive(|d, _| d.truck_mut().velocity_mps = 0.5001 * MPS_PER_MPH);
    let minutes_before = harness.read_drive(|d| d.trip.game_minutes);
    harness.clear_speech();
    harness.select_menu_item("Sleep on the shoulder anyway");
    assert!(harness.state_is::<ShoulderSleepConfirmationState>());
    assert_eq!(harness.read_drive(|d| d.trip.game_minutes), minutes_before);
    assert!(
        last(&harness)
            .to_lowercase()
            .contains("complete stop first"),
        "{}",
        last(&harness)
    );

    harness.with_drive(|d, _| d.truck_mut().velocity_mps = 0.0);
    harness.clear_speech();
    harness.select_menu_item("Sleep on the shoulder anyway");
    assert!(harness.state_is::<DrivingState>());
    assert!(approx(
        harness.read_drive(|d| d.trip.game_minutes),
        minutes_before + hos::SLEEP_MIN
    ));
    harness.with_drive(|d, _| {
        assert_eq!(d.trip.truck.velocity_mps, 0.0);
        assert!(d.trip.truck.parking_brake);
    });
    assert!(
        !spoken(&harness).iter().any(|line| line == "Paused."),
        "the unwound pause menu must not speak on its way out: {:#?}",
        spoken(&harness)
    );
    assert!(
        last(&harness).contains("Engine off, air"),
        "{}",
        last(&harness)
    );
}

#[test]
fn test_controller_rest_binding_opens_roadside_sleep_confirmation() {
    let mut harness = a_drive("Pad Rest");
    let stop = sleep_stop_here(&mut harness);
    park_away_from_stops(&mut harness, &stop);
    harness.with_drive(|d, _| d.truck_mut().velocity_mps = 0.0);
    harness.app.ctx.controller.modifier = true;

    let event = InputEvent::button(ControllerButton::DPadDown);
    harness.with_drive(move |d, ctx| d.handle_controller_event(ctx, &event));

    assert!(harness.state_is::<ShoulderSleepConfirmationState>());
}

#[test]
fn test_hos_off_still_allows_fatigue_emergency_shoulder_sleep() {
    let mut harness = PlaytestHarness::new();
    harness.app.ctx.settings.hos_mode = "debug_off".to_string();
    harness.start_delivery(StartDelivery::named("HOS Off"));
    harness.with_drive(|d, _| {
        d.trip.set_npc_vehicles(Vec::new());
        d.trip.traffic_manager.rolling_bubble = false;
        d.trip.zones.retain(|zone| zone.aadt.is_none());
        d.weather_mut().current = WeatherKind::Clear;
        d.departure_checked = true;
        d.truck_mut().set_air_ready(false);
    });
    let stop = sleep_stop_here(&mut harness);
    park_away_from_stops(&mut harness, &stop);
    harness.with_drive(|d, _| d.truck_mut().velocity_mps = 0.0);

    // Stopped with no POI nearby: shoulder sleep is always an option now,
    // even rested and with HOS enforcement off -- you can choose to rest.
    harness.app.ctx.profile.as_mut().expect("a career").fatigue = 20.0;
    let reason = harness
        .with_drive(|d, ctx| d.emergency_shoulder_sleep_reason(ctx))
        .expect("shoulder sleep is offered stopped and clear of stops");
    assert!(reason.contains("pull over and rest"), "{reason}");

    // Severe fatigue escalates the wording but it was already available.
    harness.app.ctx.profile.as_mut().expect("a career").fatigue = hos::FATIGUE_SEVERE;
    let reason = harness
        .with_drive(|d, ctx| d.emergency_shoulder_sleep_reason(ctx))
        .expect("severe fatigue still offers it");
    assert!(reason.contains("Fatigue is severe"), "{reason}");

    // Moving, it is not offered -- you cannot sleep while rolling.
    harness.with_drive(|d, _| d.truck_mut().velocity_mps = 12.0);
    assert!(harness
        .with_drive(|d, ctx| d.emergency_shoulder_sleep_reason(ctx))
        .is_none());
    harness.with_drive(|d, _| d.truck_mut().velocity_mps = 0.0);

    harness.press_key(Key::Escape, None);
    assert!(harness.state_is::<PauseMenuState>());
    assert!(
        harness
            .menu_labels()
            .iter()
            .any(|row| row == "Emergency shoulder sleep"),
        "{:?}",
        harness.menu_labels()
    );

    harness.clear_speech();
    harness.select_menu_item("Emergency shoulder sleep");
    assert!(harness.state_is::<ShoulderSleepConfirmationState>());
    let said = last(&harness);
    assert!(said.contains("poor rest"), "{said}");
    assert!(
        said.contains("hours of service reset if enforced"),
        "{said}"
    );

    let minutes_before = harness.read_drive(|d| d.trip.game_minutes);
    harness.key(InputEvent::key(Key::Return)); // the focused Cancel row
    assert!(harness.state_is::<PauseMenuState>());
    assert_eq!(harness.read_drive(|d| d.trip.game_minutes), minutes_before);
}

#[test]
fn test_departure_yard_offers_full_ten_hour_sleep_before_moving() {
    let mut harness = a_drive("Yard Sleep");
    let (money_before, damage_before, minutes_before) = {
        let p = harness.app.ctx.profile.as_mut().expect("a career");
        p.hos.drive(640.0);
        p.fatigue = 95.0;
        let money = p.money();
        let damage = harness_damage(&harness);
        let minutes = harness.read_drive(|d| d.trip.game_minutes);
        (money, damage, minutes)
    };
    assert!(harness.read_drive(|d| d.in_departure_yard()));
    assert!(
        harness
            .with_drive(|d, ctx| d.emergency_shoulder_sleep_reason(ctx))
            .is_none(),
        "still in the yard, never emergency shoulder sleep"
    );

    // Pressing T before moving opens full yard sleep confirmation, not shoulder sleep.
    harness.clear_speech();
    press_t(&mut harness);
    assert!(harness.state_is::<ShoulderSleepConfirmationState>());
    assert_eq!(
        harness.with_state::<ShoulderSleepConfirmationState, _>(|s, _| s.kind),
        RoadsideSleepKind::DepartureYard
    );
    let said = last(&harness);
    assert!(said.contains("Sleep in the yard"), "{said}");
    assert!(said.contains("Full 10-hour rest"), "{said}");
    assert!(!said.contains("poor rest"), "{said}");
    assert_eq!(harness.focused_label().as_deref(), Some("Cancel"));

    // Canceling returns to the drive with yard-sleep wording.
    harness.clear_speech();
    harness.key(InputEvent::key(Key::Escape));
    assert!(harness.state_is::<DrivingState>());
    let cancel_line = last(&harness);
    assert!(
        cancel_line.starts_with("Yard sleep canceled."),
        "{cancel_line}"
    );

    // Pause menu offers yard sleep and omits emergency shoulder sleep.
    harness.press_key(Key::Escape, None);
    assert!(harness.state_is::<PauseMenuState>());
    let rows = harness.menu_labels();
    assert!(
        rows.iter().any(|row| row == "Sleep 10 hours in the yard"),
        "{rows:?}"
    );
    assert!(
        !rows.iter().any(|row| row == "Emergency shoulder sleep"),
        "{rows:?}"
    );

    // Confirming yard sleep gives a full 10-hour rest with no ticket or damage.
    harness.select_menu_item("Sleep 10 hours in the yard");
    assert!(harness.state_is::<ShoulderSleepConfirmationState>());
    harness.clear_speech();
    harness.select_menu_item("Sleep 10 hours in the yard");
    assert!(harness.state_is::<DrivingState>());
    assert!(approx(
        harness.read_drive(|d| d.trip.game_minutes),
        minutes_before + hos::SLEEP_MIN
    ));
    {
        let p = harness.app.ctx.profile.as_ref().expect("a career");
        assert_eq!(p.hos.driving_min, 0.0);
        assert_eq!(p.hos.duty_min, 0.0);
        assert_eq!(p.fatigue, hos::rest_sleep(95.0, hos::SLEEP_MIN));
        assert!(approx(p.money(), money_before), "{}", p.money());
    }
    assert!(approx(harness_damage(&harness), damage_before));
    let wake = spoken(&harness)
        .into_iter()
        .find(|line| line.contains("You slept 10 hours in the yard"))
        .unwrap_or_else(|| panic!("no yard wake line: {:#?}", spoken(&harness)));
    assert!(wake.contains("woke rested"), "{wake}");
    assert!(!wake.contains("shoulder"), "{wake}");
}

#[test]
fn test_moving_out_of_yard_switches_to_emergency_shoulder_sleep() {
    let mut harness = a_drive("Left Yard");
    let stop = sleep_stop_here(&mut harness);
    // Still at mile 0.0 -> in yard.
    harness.with_drive(|d, _| {
        d.trip.stops.clear();
        d.trip.position_mi = 0.0;
        d.truck_mut().velocity_mps = 0.0;
    });
    assert!(harness.read_drive(|d| d.in_departure_yard()));

    // Once the truck has moved out of the yard and stopped away from stops,
    // yard sleep is gone and emergency shoulder sleep takes over.
    park_away_from_stops(&mut harness, &stop);
    harness.with_drive(|d, _| d.truck_mut().velocity_mps = 0.0);
    assert!(!harness.read_drive(|d| d.in_departure_yard()));
    assert!(harness
        .with_drive(|d, ctx| d.emergency_shoulder_sleep_reason(ctx))
        .is_some());

    harness.press_key(Key::Escape, None);
    assert!(harness.state_is::<PauseMenuState>());
    let rows = harness.menu_labels();
    assert!(
        rows.iter().any(|row| row == "Emergency shoulder sleep"),
        "{rows:?}"
    );
    assert!(
        !rows.iter().any(|row| row.contains("in the yard")),
        "{rows:?}"
    );
}

#[test]
fn test_pre_pickup_rest_never_announces_past_delivery_deadline() {
    use freight_fate::states::driving_core::{DRIVE_PHASE_DELIVERY, DRIVE_PHASE_PICKUP};
    use freight_fate::states::driving_dispatch_call::{
        dispatch_request, local_dispatch_response, CALL_DELAY,
    };
    use freight_fate::states::driving_menu_states::{DriveRef, DrivingStatusScreenState};

    let mut harness = a_drive("Pre-Pickup Rest");
    let stop = sleep_stop_here(&mut harness);
    harness.with_drive(|d, _| {
        d.phase = DRIVE_PHASE_PICKUP;
        d.job.deadline_game_h = 3.0;
        d.trip.stops.clear();
        d.trip.position_mi = 0.0;
        d.trip.game_minutes = 12.0;
        d.truck_mut().velocity_mps = 0.0;
    });

    // 1. Yard sleep confirmation and wake-up before pickup never say the
    // delivery deadline is running or past due.
    harness.clear_speech();
    press_t(&mut harness);
    assert!(harness.state_is::<ShoulderSleepConfirmationState>());
    let confirm = last(&harness);
    assert!(
        !confirm.contains("The deadline keeps running"),
        "pre-pickup yard sleep confirmation should not say deadline is running: {confirm}"
    );
    harness.clear_speech();
    harness.select_menu_item("Sleep 10 hours in the yard");
    assert!(harness.state_is::<DrivingState>());
    let yard_wake = spoken(&harness)
        .into_iter()
        .find(|line| line.contains("You slept 10 hours in the yard"))
        .unwrap_or_else(|| panic!("no yard wake line: {:#?}", spoken(&harness)));
    assert!(
        !yard_wake.contains("past the deadline"),
        "pre-pickup yard sleep should not announce past deadline: {yard_wake}"
    );
    assert!(
        yard_wake.contains("Delivery deadline starts after loading, 3.0 hours to deliver."),
        "{yard_wake}"
    );

    // 2. Moving out of the yard and taking shoulder sleep before pickup also
    // reports that the delivery deadline starts after loading.
    park_away_from_stops(&mut harness, &stop);
    harness.with_drive(|d, _| d.truck_mut().velocity_mps = 0.0);
    harness.clear_speech();
    press_t(&mut harness);
    assert!(harness.state_is::<ShoulderSleepConfirmationState>());
    let shoulder_confirm = last(&harness);
    assert!(
        !shoulder_confirm.contains("The deadline keeps running"),
        "pre-pickup shoulder sleep confirmation should not say deadline is running: {shoulder_confirm}"
    );
    harness.clear_speech();
    harness.select_menu_item("Sleep on the shoulder anyway");
    assert!(harness.state_is::<DrivingState>());
    let shoulder_wake = spoken(&harness)
        .into_iter()
        .find(|line| line.contains("You sleep poorly on the shoulder"))
        .unwrap_or_else(|| panic!("no shoulder wake line: {:#?}", spoken(&harness)));
    assert!(
        !shoulder_wake.contains("past the deadline"),
        "pre-pickup shoulder sleep should not announce past deadline: {shoulder_wake}"
    );
    assert!(
        shoulder_wake.contains("Delivery deadline starts after loading, 3.0 hours to deliver."),
        "{shoulder_wake}"
    );

    // 3. Driver status screen and dispatch delay call during pickup agree.
    let drive_ref = DriveRef::active(&harness.app.ctx);
    harness
        .app
        .push_state(DrivingStatusScreenState::new(drive_ref, "driver"));
    let driver_rows = harness.menu_labels();
    let time_row = driver_rows
        .iter()
        .find(|row| row.starts_with("Time:"))
        .unwrap_or_else(|| panic!("no Time row: {driver_rows:#?}"));
    assert!(
        !time_row.contains("past the deadline"),
        "driver status during pickup should not say past deadline: {time_row}"
    );
    assert!(
        time_row.contains("delivery deadline starts after loading, 3.0 hours to deliver"),
        "{time_row}"
    );
    harness.key(InputEvent::key(Key::Escape));
    assert!(harness.state_is::<DrivingState>());

    let reply = harness.with_drive(|d, ctx| {
        let req = dispatch_request(d, ctx, CALL_DELAY);
        local_dispatch_response(&req, d, ctx).message
    });
    assert!(
        !reply.contains("already late"),
        "dispatch delay call during pickup should not say already late: {reply}"
    );
    assert!(reply.contains("You have not loaded yet."), "{reply}");

    // 4. Rest-stop sleep preview during pickup does not forecast being past
    // the delivery deadline.
    let rest_stop = sleep_stop_here(&mut harness);
    harness.with_drive(|d, _| {
        d.truck_mut().velocity_mps = 0.0;
    });
    let drive_ref = DriveRef::active(&harness.app.ctx);
    harness.clear_speech();
    harness
        .app
        .push_state(RestStopState::with_drive(drive_ref, rest_stop, false));
    assert!(harness.state_is::<RestStopState>());
    harness.clear_speech();
    harness.select_menu_item("Sleep 10 hours");
    let preview = last(&harness);
    assert!(
        !preview.contains("past the delivery deadline"),
        "pre-pickup sleep preview should not forecast past deadline: {preview}"
    );
    assert!(
        preview.contains("Delivery deadline starts after loading, 3.0 hours to deliver."),
        "{preview}"
    );
    harness.key(InputEvent::key(Key::Escape));
    assert!(harness.state_is::<DrivingState>());

    // 5. Once in the delivery phase, sleeping past the 3-hour deadline still
    // announces how many hours past the deadline the driver is.
    harness.with_drive(|d, _| {
        d.phase = DRIVE_PHASE_DELIVERY;
        d.trip.stops.clear();
        d.trip.position_mi = 0.0;
        d.trip.game_minutes = 12.0;
        d.truck_mut().velocity_mps = 0.0;
    });
    harness.clear_speech();
    press_t(&mut harness);
    assert!(harness.state_is::<ShoulderSleepConfirmationState>());
    assert!(
        last(&harness).contains("The deadline keeps running."),
        "loaded yard sleep confirmation should still note the deadline: {}",
        last(&harness)
    );
    harness.clear_speech();
    harness.select_menu_item("Sleep 10 hours in the yard");
    let loaded_wake = spoken(&harness)
        .into_iter()
        .find(|line| line.contains("You slept 10 hours in the yard"))
        .unwrap_or_else(|| panic!("no loaded yard wake line: {:#?}", spoken(&harness)));
    assert!(
        loaded_wake.contains("You are now 7.2 hours past the deadline."),
        "{loaded_wake}"
    );
}

#[test]
fn test_canadian_departure_chain_on_us_bound_load_offers_ten_hour_yard_sleep() {
    let mut harness = PlaytestHarness::new();
    let setup = RouteSetup::seeded(4242)
        .named("Canada Departure US Bound")
        .origin_location("Carlisle Dry Warehouse");
    harness.start_route("Carlisle", "Pittsburgh", setup);
    let ca_city = harness
        .app
        .ctx
        .world
        .cities
        .iter()
        .find(|(_, c)| c.country.eq_ignore_ascii_case("CA"))
        .map(|(k, _)| k.clone())
        .expect("world has a Canadian city");
    let us_city = harness
        .app
        .ctx
        .world
        .cities
        .iter()
        .find(|(_, c)| c.country.eq_ignore_ascii_case("US"))
        .map(|(k, _)| k.clone())
        .expect("world has a US city");
    {
        let p = harness.app.ctx.profile.as_mut().expect("a career");
        p.hos.rules = HosRules::CanadaSouth60;
        p.hos.drive(640.0);
        p.fatigue = 95.0;
    }
    let began = harness.with_drive(|d, ctx| {
        d.departure_checked = true;
        d.begin_departure_chain(ctx, false)
    });
    assert!(began, "test drive should have a departure chain");
    harness.with_drive(|d, _| {
        let highway = d
            .highway_trip
            .as_mut()
            .expect("departure chain stashed highway");
        highway.route.cities = vec![ca_city.clone(), us_city.clone()];
        d.trip.route.cities = vec![ca_city.clone()];
        d.trip.border_booths.clear();
        d.trip.stops.clear();
        d.trip.position_mi = 0.0;
        d.truck_mut().velocity_mps = 0.0;
    });
    assert!(harness.read_drive(|d| d.trip.road_ahead_stays_in_canada()));
    assert_eq!(
        harness.with_drive(|d, ctx| freight_fate::states::driving_core::full_night_of(ctx, d)),
        ff_core::sim::hos::FullNight::TenHours
    );

    harness.clear_speech();
    press_t(&mut harness);
    assert!(harness.state_is::<ShoulderSleepConfirmationState>());
    let said = last(&harness);
    assert!(said.contains("Full 10-hour rest"), "{said}");
    assert!(!said.contains("8-hour"), "{said}");
}

#[test]
fn test_departure_yard_t_opens_nearby_stop_menu_when_in_range() {
    let mut harness = a_drive("Yard Near Stop");
    let mut stop = RoadStop::new("Yard Gate Travel Center", 0.5, "travel_center");
    stop.actions = ["park", "save", "fuel", "food", "break", "sleep"]
        .iter()
        .map(|a| a.to_string())
        .collect();
    stop.services = ["diesel", "food", "parking"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    stop.parking = "confirmed".to_string();
    harness.with_drive(move |d, _| {
        d.trip.stops = vec![stop];
        d.trip.position_mi = 0.0;
        d.truck_mut().velocity_mps = 0.0;
    });
    assert!(harness.read_drive(|d| d.in_departure_yard()));

    press_t(&mut harness);
    assert!(
        harness.state_is::<RestStopState>(),
        "nearby route stop services must not be hidden by yard sleep"
    );
}

#[test]
fn test_departure_yard_t_wins_over_gate_short_hint_on_short_route() {
    let mut harness = a_drive("Short Yard Pickup");
    harness.with_drive(|d, _| {
        d.phase = "pickup";
        d.trip.stops.clear();
        d.trip.position_mi = 0.0;
        if let Some(leg) = d.trip.route.legs.first_mut() {
            std::sync::Arc::make_mut(leg).miles = 0.4;
        }
        d.trip.route.legs.truncate(1);
        d.truck_mut().velocity_mps = 0.0;
    });
    assert!(harness.read_drive(|d| d.in_departure_yard()));
    assert!(
        harness
            .with_drive(|d, ctx| d.gate_short_hint(ctx))
            .is_some(),
        "short pickup route triggers gate_short_hint"
    );

    press_t(&mut harness);
    assert!(
        harness.state_is::<ShoulderSleepConfirmationState>(),
        "yard sleep should open before gate_short_hint while still at mile 0.0"
    );
    assert_eq!(
        harness.with_state::<ShoulderSleepConfirmationState, _>(|s, _| s.kind),
        RoadsideSleepKind::DepartureYard
    );
}

// -- the snapshot the drive carries ---------------------------------------------------

#[test]
fn test_snapshot_roundtrip_preserves_hos_fatigue_and_fines() {
    let mut harness = a_drive("Snapshot Hours");
    {
        let p = harness.app.ctx.profile.as_mut().expect("a career");
        p.hos.drive(372.0);
        p.hos.check_warnings("realistic");
        p.fatigue = 41.5;
    }
    harness.with_drive(|d, _| d.hos_fine_count = 2);

    let snap = harness.with_drive(|d, ctx| d.snapshot(ctx));
    let resumed = DrivingState::from_snapshot(&mut harness.app.ctx, &snap)
        .expect("the snapshot the drive just wrote reloads");
    assert_eq!(resumed.hos_fine_count, 2);
    let p = harness.app.ctx.profile.as_ref().expect("a career");
    assert_eq!(p.hos.driving_min, 372.0);
    assert!(!p.hos.warned.is_empty());
    assert_eq!(p.fatigue, 41.5);
}

// -- inspections ------------------------------------------------------------------------

#[test]
fn test_inspection_fines_escalate_and_hit_reputation() {
    let mut harness = a_drive("Inspection Fines");
    let (rep, money) = {
        let p = harness.app.ctx.profile.as_ref().expect("a career");
        (p.career.reputation, p.money())
    };
    for key in ["scale:1", "scale:2"] {
        let event = TripEvent {
            kind: TripEventKind::Inspection,
            message: "Weigh station.".into(),
            data: TripEventData {
                key: Some(key.to_string()),
                ..Default::default()
            },
        };
        harness.with_drive(move |d, ctx| d.handle_inspection(ctx, &event));
    }

    let p = harness.app.ctx.profile.as_ref().expect("a career");
    assert!(
        approx(p.money(), money - hos::HOS_FINES[0] - hos::HOS_FINES[1]),
        "{}",
        p.money()
    );
    assert!(
        approx(p.career.reputation, rep - 2.0 * hos::HOS_REPUTATION_HIT),
        "{}",
        p.career.reputation
    );
    assert_eq!(harness.read_drive(|d| d.hos_fine_count), 2);
}

#[test]
fn test_serious_hos_inspection_orders_out_of_service_reset() {
    let mut harness = a_drive("Out Of Service");
    harness.app.ctx.settings.hos_mode = "realistic".to_string();
    harness
        .app
        .ctx
        .profile
        .as_mut()
        .expect("a career")
        .hos
        .drive(481.0);
    let money = harness.app.ctx.profile.as_ref().expect("a career").money();
    let minutes = harness.read_drive(|d| d.trip.game_minutes);
    let event = TripEvent {
        kind: TripEventKind::Inspection,
        message: "Inspection station open.".into(),
        data: TripEventData {
            key: Some("scale:1".to_string()),
            evidence: Some(vec!["hours-of-service violation".to_string()]),
            ..Default::default()
        },
    };

    let staged = event.clone();
    harness.with_drive(move |d, ctx| d.handle_inspection(ctx, &staged));

    // A serious violation is a REAL stop now: lights come on and nothing is
    // charged or reset until the truck is actually on the shoulder (the old
    // instant path teleported the clock mid-drive).
    harness.with_drive(|d, _| {
        assert_eq!(d.pull_over.as_deref(), Some("lights"));
        assert_eq!(d.pull_over_kind, "hos_out_of_service");
        assert_eq!(d.out_of_service_count, 0);
    });
    assert_eq!(
        harness.app.ctx.profile.as_ref().expect("a career").money(),
        money
    );
    assert_eq!(harness.read_drive(|d| d.trip.game_minutes), minutes);

    // 481 driving minutes is a missed 30-minute break, not a 10-hour reset.
    harness.with_drive(|d, ctx| {
        assert!(
            d.pull_over_summary.contains("thirty minutes"),
            "{}",
            d.pull_over_summary
        );
        assert!(
            !d.pull_over_summary.contains("ten hours"),
            "{}",
            d.pull_over_summary
        );
        d.pull_over_signaled = true;
        d.truck_mut().velocity_mps = 0.0;
        d.open_traffic_stop(ctx);
    });
    {
        let p = harness.app.ctx.profile.as_ref().expect("a career");
        assert!(
            approx(p.money(), money - hos::HOS_FINES[0]),
            "{}",
            p.money()
        );
        assert_eq!(p.hos.driving_min, 481.0);
        assert_eq!(p.hos.since_break_min, 0.0);
        // The order reaches the career record the safety record scores, not
        // only the trip tally: it never did, so a scale kept waving a driver
        // with out-of-service history through as clean.
        assert_eq!(p.out_of_service_events, 1);
        assert_eq!(p.driving_record.citations, 1);
    }
    assert!(approx(
        harness.read_drive(|d| d.trip.game_minutes),
        minutes + hos::BREAK_MIN
    ));
    assert_eq!(harness.read_drive(|d| d.out_of_service_count), 1);
    harness.app.ctx.pop_state();
    harness.app.ctx.run_deferred();

    let staged = event.clone();
    harness.with_drive(move |d, ctx| d.handle_inspection(ctx, &staged));
    assert!(approx(
        harness.app.ctx.profile.as_ref().expect("a career").money(),
        money - hos::HOS_FINES[0]
    ));
    assert_eq!(harness.read_drive(|d| d.out_of_service_count), 1);
    assert_eq!(
        harness
            .app
            .ctx
            .profile
            .as_ref()
            .expect("a career")
            .out_of_service_events,
        1
    );
}

#[test]
fn test_drive_limit_inspection_still_orders_ten_hours() {
    let mut harness = a_drive("Drive Limit Oos");
    harness.app.ctx.settings.hos_mode = "realistic".to_string();
    harness
        .app
        .ctx
        .profile
        .as_mut()
        .expect("a career")
        .hos
        .drive(11.0 * 60.0 + 1.0);
    let minutes = harness.read_drive(|d| d.trip.game_minutes);
    let event = TripEvent {
        kind: TripEventKind::Inspection,
        message: "Inspection station open.".into(),
        data: TripEventData {
            key: Some("scale:drive".to_string()),
            evidence: Some(vec!["hours-of-service violation".to_string()]),
            ..Default::default()
        },
    };
    let staged = event.clone();
    harness.with_drive(move |d, ctx| d.handle_inspection(ctx, &staged));
    harness.with_drive(|d, ctx| {
        assert!(
            d.pull_over_summary.contains("ten hours"),
            "{}",
            d.pull_over_summary
        );
        assert!(
            !d.pull_over_summary.contains("thirty minutes"),
            "{}",
            d.pull_over_summary
        );
        d.pull_over_signaled = true;
        d.truck_mut().velocity_mps = 0.0;
        d.open_traffic_stop(ctx);
    });
    let p = harness.app.ctx.profile.as_ref().expect("a career");
    assert_eq!(p.hos.driving_min, 0.0);
    assert!(approx(
        harness.read_drive(|d| d.trip.game_minutes),
        minutes + hos::SLEEP_MIN
    ));
}

/// Driving under an out-of-service order is a disqualifying offense (49 CFR
/// 383.51 Table 4) the game has no path to: the order is written only once
/// the truck is stopped on the shoulder, and served in full in the same call,
/// so the truck is legal again before it can roll. Equipment orders are fixed
/// on the spot (`test_bald_tires_in_the_lane_are_out_of_service_until_replaced`).
/// If this ever fails, the offense needs modelling, not this test.
#[test]
fn test_the_truck_never_rolls_under_an_out_of_service_order() {
    let mut harness = a_drive("Order Served");
    harness.app.ctx.settings.hos_mode = "realistic".to_string();
    harness
        .app
        .ctx
        .profile
        .as_mut()
        .expect("a career")
        .hos
        .drive(11.0 * 60.0 + 1.0);
    let minutes = harness.read_drive(|d| d.trip.game_minutes);
    let career_h = harness
        .app
        .ctx
        .profile
        .as_ref()
        .expect("a career")
        .game_hours;
    let event = TripEvent {
        kind: TripEventKind::Inspection,
        message: "Inspection station open.".into(),
        data: TripEventData {
            key: Some("scale:served".to_string()),
            evidence: Some(vec!["hours-of-service violation".to_string()]),
            ..Default::default()
        },
    };
    harness.with_drive(move |d, ctx| d.handle_inspection(ctx, &event));
    // Lights on and still rolling: no order has been written yet.
    harness.with_drive(|d, ctx| {
        assert_eq!(d.pull_over.as_deref(), Some("lights"));
        assert_eq!(d.out_of_service_count, 0);
        let record = &ctx.profile.as_ref().expect("a career").driving_record;
        assert!(record.out_of_service_times.is_empty());
        d.pull_over_signaled = true;
        d.truck_mut().velocity_mps = 0.0;
        d.open_traffic_stop(ctx);
    });
    // Stopped: the order is written and already served when control returns.
    let p = harness.app.ctx.profile.as_ref().expect("a career");
    assert!(!p.hos.in_violation("realistic"));
    assert_eq!(
        p.driving_record.out_of_service_times,
        vec![career_h + minutes / 60.0]
    );
    harness.with_drive(|d, _| {
        assert_eq!(d.out_of_service_count, 1);
        assert_eq!(d.trip.truck.velocity_mps, 0.0);
        assert!(approx(d.trip.game_minutes, minutes + hos::SLEEP_MIN));
    });
}

// -- the clock the shift runs on --------------------------------------------------------

#[test]
fn test_hos_clock_runs_on_game_time() {
    let mut harness = a_drive("Game Time");
    harness.app.ctx.settings.hos_mode = "realistic".to_string();
    harness.with_drive(|d, _| d.truck_mut().velocity_mps = 10.0); // rolling: counts as driving

    let before = harness
        .app
        .ctx
        .profile
        .as_ref()
        .expect("a career")
        .hos
        .driving_min;
    hours_frame(&mut harness, 1.0); // one real second
    let gained = harness
        .app
        .ctx
        .profile
        .as_ref()
        .expect("a career")
        .hos
        .driving_min
        - before;
    // Below cruise speed the clock compresses less than the configured
    // pacing, and the HOS ledger follows the same effective scale.
    let (effective, configured) =
        harness.read_drive(|d| (d.trip.effective_time_scale(), d.trip.time_scale));
    assert!(approx(gained, effective / 60.0), "{gained}");
    assert!(gained < configured / 60.0, "{gained}");

    harness.with_drive(|d, _| d.truck_mut().velocity_mps = 27.0); // ~60 mph: full pacing
    let before = harness
        .app
        .ctx
        .profile
        .as_ref()
        .expect("a career")
        .hos
        .driving_min;
    hours_frame(&mut harness, 1.0);
    let gained = harness
        .app
        .ctx
        .profile
        .as_ref()
        .expect("a career")
        .hos
        .driving_min
        - before;
    assert!(approx(gained, configured / 60.0), "{gained}");
}

#[test]
fn test_players_own_parking_brake_press_arms_waiting() {
    // Only the player's P press fast-forwards the wait; the auto-set brake at
    // trip start must not, or pre-trip setup would burn game time.
    use ff_core::sim::trip_models::PARKED_TIME_SCALE_MULT;

    let mut harness = a_drive("Deliberate Wait");
    harness.with_drive(|d, _| {
        d.truck_mut().velocity_mps = 0.0;
        d.truck_mut().parking_brake = false;
    });

    harness.with_drive(|d, ctx| d.toggle_parking_brake(ctx)); // the player parks deliberately

    harness.with_drive(|d, _| {
        assert!(d.trip.truck.parking_brake);
        assert!(d.trip.waiting);
        assert!(approx(
            d.trip.effective_time_scale(),
            d.trip.time_scale * PARKED_TIME_SCALE_MULT
        ));
    });

    harness.with_drive(|d, ctx| d.toggle_parking_brake(ctx)); // trying to leave always disarms

    assert!(!harness.read_drive(|d| d.trip.waiting));
}

/// A drive at Standard pacing with the duty window 31 minutes short of
/// its limit, the truck `parked` with the driver's own brake or rolling.
fn a_window_near_its_mark(name: &str, parked: bool) -> PlaytestHarness {
    let mut harness = a_drive(name);
    harness.app.ctx.settings.hos_mode = "realistic".to_string();
    harness.app.ctx.settings.time_scale = 60.0;
    let duty_limit = hos::limits("realistic").expect("realistic has limits").1;
    harness.with_drive(|d, _| {
        d.trip.time_scale = 60.0;
        d.truck_mut().velocity_mps = if parked { 0.0 } else { 25.0 };
        d.truck_mut().parking_brake = false;
    });
    if parked {
        harness.with_drive(|d, ctx| d.toggle_parking_brake(ctx));
        assert!(harness.read_drive(|d| d.trip.waiting));
    }
    {
        let p = harness.app.ctx.profile.as_mut().expect("a career");
        p.hos.duty_min = duty_limit - 31.0;
        p.hos.driving_min = 60.0;
        p.hos.since_break_min = 0.0;
        p.hos.warned.clear();
    }
    harness
}

#[test]
fn test_an_hours_notice_in_a_parked_wait_drops_the_clock_to_normal_speed() {
    // Owner ruling, 2026-11-26: the double-pace wait could spend a limit
    // before the driver looked up, so the notice ends the fast wait.
    let mut harness = a_window_near_its_mark("Parked Notice", true);
    harness.clear_speech();
    hours_frame(&mut harness, 2.0);
    let calls = harness.app.event_calls();
    let notice = calls
        .iter()
        .find(|(text, _)| text.starts_with("30 minutes left in your work day."))
        .unwrap_or_else(|| panic!("the countdown was never spoken: {calls:?}"));
    assert!(
        notice.0.ends_with(" The clock is back to normal speed."),
        "{}",
        notice.0
    );
    harness.with_drive(|d, _| {
        assert!(!d.trip.waiting);
        assert!(d.trip.truck.parking_brake, "the brake stays set");
        // Ordinary parked pace: never past the configured pacing.
        assert!(d.trip.effective_time_scale() <= d.trip.time_scale);
    });

    drop(harness);

    // Rolling, the same notice has nothing to add.
    let mut harness = a_window_near_its_mark("Rolling Notice", false);
    harness.clear_speech();
    hours_frame(&mut harness, 2.0);
    let calls = harness.app.event_calls();
    let notice = calls
        .iter()
        .find(|(text, _)| text.starts_with("30 minutes left in your work day."))
        .unwrap_or_else(|| panic!("the countdown was never spoken: {calls:?}"));
    assert!(!notice.0.contains("normal speed"), "{}", notice.0);
}

// `test_pre_1_5_snapshot_resumes_with_fresh_clock` runs in
// `crates/freight-fate/tests/states_driving_trip_resume.rs`, beside the other
// old-snapshot resume cases it shares its fixture with.

/// A drive from Anchorage into the Whittier tunnel's gate at 6:20 AM
/// Alaska time on May 1: open for the season, with a wait for the next
/// opening toward Whittier. The truck starts `short_mi` before the gate.
fn a_whittier_approach(short_mi: f64) -> PlaytestHarness {
    use chrono::NaiveDate;
    use ff_core::data::world::get_world;
    use ff_core::data::world_models::Route;
    use ff_core::sim::trip::{Trip, TripOptions};
    use ff_core::sim::weather::WeatherSystem;

    let mut harness = a_drive("Whittier Gate");
    harness.app.ctx.settings.sapi_events = true;
    let world = get_world();
    let leg = |a: &str, b: &str| {
        world
            .legs
            .iter()
            .find(|leg| leg.a == a && leg.b == b)
            .unwrap_or_else(|| panic!("{a} to {b} leg"))
            .as_ref()
            .clone()
    };
    let route = Route::from_legs(
        vec![
            "anchorage_ak_us".into(),
            "bear_valley_ak_us".into(),
            "whittier_ak_us".into(),
        ],
        vec![
            leg("anchorage_ak_us", "bear_valley_ak_us"),
            leg("bear_valley_ak_us", "whittier_ak_us"),
        ],
    );
    let mut truck = harness.read_drive(|d| d.trip.truck.clone());
    truck.trailer_attached = false;
    truck.cargo_key = String::new();
    truck.cargo_kg = 0.0;
    truck.placarded_hazmat = false;
    truck.velocity_mps = 25.0 * MPS_PER_MPH;
    // 10:20 AM Eastern is 6:20 AM at the tunnel.
    let may = ff_core::sim::season::real_clock_game_hours(Some(
        NaiveDate::from_ymd_opt(2026, 5, 1)
            .unwrap()
            .and_hms_opt(10, 20, 0)
            .unwrap(),
    ));
    let mut weather = WeatherSystem::new("alaska", Some(3), None, None, true);
    weather.current = WeatherKind::Clear;
    let mut trip = Trip::new(
        route,
        truck,
        weather,
        TripOptions {
            world: Some(world),
            career_hours: Some(may),
            start_hour: 10.0 + 20.0 / 60.0,
            ..TripOptions::seeded(91)
        },
    );
    trip.set_npc_vehicles(Vec::new());
    trip.position_mi = trip.leg_starts[1] - short_mi;
    harness.with_drive(move |d, _| {
        d.trip = trip;
        d.reset_turn_state_for_trip();
    });
    harness.clear_speech();
    harness
}

fn event_lines(harness: &PlaytestHarness) -> Vec<String> {
    harness
        .app
        .event_calls()
        .into_iter()
        .map(|(text, _)| text)
        .collect()
}

#[test]
fn test_whittier_gate_speaks_the_tunnel_and_its_wait_once() {
    // In-game tests, 2026-10-11. First the gate's "Next opening ... You wait
    // about ..." line never reached the voice: chatter queued behind the
    // tunnel's name, dropped as stale while the truck sat out the wait. Then,
    // as two route lines in one tick, the name was flushed and handed back
    // in front of the wait. Now one line: the name, then the verdict.
    //
    // The road's next route line ("Speed limit reduced to 25") can still
    // flush the voice while the gate line waits its turn, unheard; the
    // pacer then reissues it, interrupting, which purges the waiting copy.
    // That is one hearing, so a reissue is counted out (`handed_back_count`).
    let mut harness = a_whittier_approach(0.3);
    harness.drive_frames(60 * 40);
    let calls = harness.app.event_calls();
    let spoken = event_lines(&harness);
    let heard = |phrase: &str| {
        let delivered = spoken.iter().filter(|line| line.contains(phrase)).count();
        delivered - harness.app.ctx.handed_back_count(phrase)
    };
    let gate = "Anton Anderson Memorial Tunnel. One lane shared with the railroad. Gates run on a published schedule. Next opening toward Whittier at 6:30 AM. You wait about";
    assert_eq!(heard(gate), 1, "the gate line, heard once: {calls:?}");
    assert!(
        !spoken
            .iter()
            .any(|line| line == "Anton Anderson Memorial Tunnel. One lane shared with the railroad. Gates run on a published schedule."),
        "the name is not a line of its own: {calls:?}"
    );
    assert!(
        calls
            .iter()
            .filter(|(line, _)| line.contains(gate))
            .skip(1)
            .all(|(_, interrupt)| *interrupt),
        "a reissue purges the waiting copy: {calls:?}"
    );
    assert_eq!(
        heard("Tunnel toll, 137 dollars"),
        1,
        "the toll, once: {calls:?}"
    );
    harness.read_drive(|d| {
        assert!(
            d.trip.position_mi > d.trip.leg_starts[1],
            "the truck drove through the gate"
        );
    });
}

#[test]
fn test_relaxed_hos_allows_14h_duty_enforces_11h_drive_and_separates_road_hazards() {
    let mut harness = a_drive("Relaxed Split");
    harness.app.ctx.settings.hos_mode = "relaxed".to_string();
    harness.app.ctx.settings.road_hazards = "normal".to_string();
    harness.with_drive(|d, ctx| d.update_frame(ctx, 1.0 / 60.0));
    let tuning = tuning_for_time_scale(harness.read_drive(|d| d.trip.time_scale));
    assert!(approx(
        harness.read_drive(|d| d.trip.hazard_scale),
        tuning.hazard_frequency
    ));

    harness.app.ctx.settings.road_hazards = "rare".to_string();
    harness.with_drive(|d, ctx| d.update_frame(ctx, 1.0 / 60.0));
    assert!(approx(
        harness.read_drive(|d| d.trip.hazard_scale),
        hos::RELAXED_HAZARD_SCALE * tuning.hazard_frequency
    ));

    // Past 14h duty window and 70h weekly cycle, but driving and break are legal.
    {
        let p = harness.app.ctx.profile.as_mut().expect("a career");
        p.hos.cycle_entries = vec![hos::CycleEntry {
            end_min: p.hos.cycle_clock_min,
            on_duty_min: 72.0 * 60.0,
        }];
        p.hos.on_duty(15.0 * 60.0);
        p.hos.drive(60.0);
    }
    harness.clear_speech();
    hours_frame(&mut harness, 1.0);
    assert!(!harness.read_drive(|d| d.trip.hos_violation));
    assert!(!harness
        .app
        .ctx
        .profile
        .as_ref()
        .unwrap()
        .hos
        .in_violation("relaxed"));
    assert!(harness
        .app
        .event_calls()
        .iter()
        .all(|(text, _)| !text.ends_with("Driving on risks fines at inspections.")));

    // 11h driving limit IS enforced in relaxed mode.
    {
        let p = harness.app.ctx.profile.as_mut().expect("a career");
        p.hos.take_break(30.0);
        p.hos.drive(10.0 * 60.0 + 5.0);
    }
    harness.clear_speech();
    hours_frame(&mut harness, 1.0);
    assert!(harness.read_drive(|d| d.trip.hos_violation));
    assert!(harness
        .app
        .event_calls()
        .iter()
        .any(|(text, _)| text.ends_with("Driving on risks fines at inspections.")));

    // 10h sleep resets driving hours in relaxed mode.
    harness.app.ctx.profile.as_mut().unwrap().hos.sleep();
    hours_frame(&mut harness, 1.0);
    assert!(!harness.read_drive(|d| d.trip.hos_violation));
}

#[test]
fn test_rest_preview_in_relaxed_mode_omits_window_and_never_speaks_nan() {
    let mut harness = a_drive("Relaxed Preview");
    harness.app.ctx.settings.hos_mode = "relaxed".to_string();
    sleep_stop_here(&mut harness);
    harness.app.ctx.profile.as_mut().unwrap().hos.drive(120.0);
    press_t(&mut harness);
    assert!(harness.state_is::<RestStopState>());
    harness.clear_speech();

    // First selection opens the spoken forecast (sleep_preview).
    harness.select_menu_item("Sleep 10 hours");
    let preview = last(&harness);
    assert!(
        preview.contains("A full 10-hour sleep resets your driving hours."),
        "{preview}"
    );
    assert!(
        preview.contains("Afterward, 11 hours of driving left."),
        "{preview}"
    );
    assert!(!preview.contains("legal driving window"), "{preview}");
    assert!(!preview.contains("NaN"), "{preview}");
    assert!(!preview.contains("inf"), "{preview}");
}

#[test]
fn test_safe_parking_grace_after_unload_protects_empty_return_until_passed_stop_or_rest() {
    let mut harness = a_drive("Safe Grace");
    harness.app.ctx.settings.hos_mode = "realistic".to_string();
    let drive = harness.shared_driving().expect("active drive");
    {
        let p = harness.app.ctx.profile.as_mut().expect("a career");
        // The grace covers an empty drive, which only an owner-operator makes.
        p.business_status = ff_core::models::business::LEASED_OWNER_OPERATOR.to_string();
        // Leave 5 minutes in the 14-hour window so receiver unloading runs
        // past the limit on duty.
        p.hos.on_duty(14.0 * 60.0 - 5.0);
    }
    harness.with_drive(|d, _| {
        d.trip.truck.velocity_mps = 0.0;
    });
    harness
        .app
        .replace_state(FacilityArrivalState::with_drive(DriveRef::of(&drive)));
    harness.clear_speech();
    let primary = harness.menu_labels()[0].clone();
    harness.select_menu_item(&primary);
    harness.finish_timed_state();

    assert!(harness.state_is::<ArrivalState>());
    {
        let p = harness.app.ctx.profile.as_ref().expect("a career");
        assert_eq!(p.hos.safe_parking_grace, SafeParkingGrace::Active);
        assert!(p.hos.raw_in_violation("realistic"));
        assert!(!p.hos.in_violation("realistic"));
    }
    assert!(
        spoken(&harness)
            .iter()
            .any(|line| line.contains("Safe-parking grace active to the nearest rest stop.")),
        "{:?}",
        spoken(&harness)
    );

    // Pop ArrivalState back to city.
    harness.key(InputEvent::key(Key::Escape));

    // Start an empty self-serve bobtail run: grace stays Active!
    let mut bobtail_job = ff_core::models::jobs::Job::new(
        ff_core::models::jobs::cargo_type("food").expect("food"),
        0.0,
        "chicago_il_us",
        "company yard",
        "milwaukee_wi_us",
        90.0,
        0.0,
        10.0,
    );
    bobtail_job.bobtail = true;
    bobtail_job.assigned = false;
    let route = harness
        .app
        .ctx
        .world
        .supported_route("chicago_il_us", "milwaukee_wi_us", None)
        .unwrap()
        .unwrap();
    let mut bobtail = DrivingState::new(
        &mut harness.app.ctx,
        bobtail_job.clone(),
        route.clone(),
        Some(77),
        freight_fate::states::driving_core::DRIVE_PHASE_DELIVERY,
        None,
    );
    bobtail.departure_checked = true;
    let mut sleep_stop = RoadStop::new("Grace Truck Stop", 10.0, "travel_center");
    sleep_stop.actions = vec!["park".into(), "sleep".into()];
    sleep_stop.parking = "confirmed".into();
    bobtail.trip.stops = vec![sleep_stop];
    bobtail.trip.position_mi = 5.0;
    bobtail.trip.truck.velocity_mps = 20.0;

    assert_eq!(
        harness
            .app
            .ctx
            .profile
            .as_ref()
            .unwrap()
            .hos
            .safe_parking_grace,
        SafeParkingGrace::Active
    );

    // Frame update while under grace suppresses violation alarms and keeps
    // inspection clean of over_hours.
    harness.clear_speech();
    bobtail.update_hours_and_fatigue(&mut harness.app.ctx, 1.0);
    assert!(!bobtail.trip.hos_violation);
    assert!(harness
        .app
        .event_calls()
        .iter()
        .all(|(text, _)| !text.ends_with("Driving on risks fines at inspections.")));
    let report = bobtail.inspection_report(&harness.app.ctx, InspectionLevel::Full);
    assert!(
        report
            .findings
            .iter()
            .all(|f| !f.what.contains("hours-of-service")),
        "{:?}",
        report.findings
    );

    let money_before = harness.app.ctx.profile.as_ref().unwrap().money();
    let scale_event = TripEvent {
        kind: TripEventKind::Inspection,
        message: "Weigh station open.".into(),
        data: TripEventData {
            key: Some("weigh:grace".into()),
            evidence: Some(vec!["hours-of-service violation".into()]),
            ..Default::default()
        },
    };
    bobtail.handle_inspection(&mut harness.app.ctx, &scale_event);
    assert!(bobtail.pull_over.is_none());
    assert!(approx(
        harness.app.ctx.profile.as_ref().unwrap().money(),
        money_before
    ));

    // Driving past stop.at_mi + 0.5 without stopping ends grace and speaks.
    harness.clear_speech();
    bobtail.trip.position_mi = 10.6;
    bobtail.update_hours_and_fatigue(&mut harness.app.ctx, 1.0);
    assert_eq!(
        harness
            .app
            .ctx
            .profile
            .as_ref()
            .unwrap()
            .hos
            .safe_parking_grace,
        SafeParkingGrace::Inactive
    );
    assert!(bobtail.trip.hos_violation);
    assert!(
        harness.app.event_calls().iter().any(|(text, _)| {
            text == "Passed safe parking without stopping. Safe-parking grace ended."
        }),
        "{:?}",
        harness.app.event_calls()
    );

    // Commercial dispatch clears active grace immediately.
    harness
        .app
        .ctx
        .profile
        .as_mut()
        .unwrap()
        .hos
        .safe_parking_grace = SafeParkingGrace::Active;
    let mut loaded_job = bobtail_job;
    loaded_job.bobtail = false;
    let _commercial = DrivingState::new(
        &mut harness.app.ctx,
        loaded_job,
        route,
        Some(78),
        freight_fate::states::driving_core::DRIVE_PHASE_DELIVERY,
        None,
    );
    assert_eq!(
        harness
            .app
            .ctx
            .profile
            .as_ref()
            .unwrap()
            .hos
            .safe_parking_grace,
        SafeParkingGrace::Inactive
    );
}

/// A lot full tonight is no safe parking. Driving on from one, or past one,
/// keeps safe-parking grace; passing a lot with room ends it.
#[test]
fn test_a_company_driver_unloading_past_hours_gets_no_grace_line() {
    // A company driver cannot drive empty from the terminal, so a grace to
    // the nearest rest stop would offer a drive with no row to start it.
    let mut harness = a_drive("Company Grace");
    harness.app.ctx.settings.hos_mode = "realistic".to_string();
    let drive = harness.shared_driving().expect("active drive");
    {
        let p = harness.app.ctx.profile.as_mut().expect("a career");
        p.business_status = ff_core::models::business::COMPANY_DRIVER.to_string();
        p.hos.on_duty(14.0 * 60.0 - 5.0);
    }
    harness.with_drive(|d, _| {
        d.trip.truck.velocity_mps = 0.0;
    });
    harness
        .app
        .replace_state(FacilityArrivalState::with_drive(DriveRef::of(&drive)));
    harness.clear_speech();
    let primary = harness.menu_labels()[0].clone();
    harness.select_menu_item(&primary);
    harness.finish_timed_state();

    assert!(harness.state_is::<ArrivalState>());
    let p = harness.app.ctx.profile.as_ref().expect("a career");
    assert!(p.hos.raw_in_violation("realistic"));
    assert_eq!(p.hos.safe_parking_grace, SafeParkingGrace::Inactive);
    assert!(
        !spoken(&harness)
            .iter()
            .any(|line| line.contains("Safe-parking grace")),
        "{:?}",
        spoken(&harness)
    );
}

#[test]
fn test_safe_parking_grace_survives_a_full_lot() {
    let mut harness = a_drive("Grace Full Lot");
    harness.app.ctx.settings.hos_mode = "realistic".to_string();
    let found = harness.with_drive(|d, _| {
        d.departure_chain = false;
        d.surface_chain = false;
        d.stop_chain = None;
        d.exit_stop = None;
        d.ramp_stop = None;
        let mut full = None;
        let mut open = None;
        // 2 AM local at a small lot is the busiest the lots get; walk the
        // stop's mile marker until the draw comes up full, and one that has
        // room at the same hour.
        d.trip.game_minutes = 0.0;
        d.trip.start_hour = (2.0 - d.trip.current_timezone().offset_h).rem_euclid(24.0);
        for tenth in 0..400 {
            let mut stop = RoadStop::new("Grace Lot", 10.0 + f64::from(tenth) / 10.0, "rest_area");
            stop.actions = vec!["park".into(), "sleep".into()];
            stop.parking = "confirmed".into();
            stop.parking_spaces = 10;
            if d.lot_at(&stop).is_full() {
                full.get_or_insert(stop);
            } else {
                open.get_or_insert(stop);
            }
        }
        (
            full.expect("a full lot at 2 AM"),
            open.expect("a lot with room"),
        )
    });
    let (full, open) = found;
    for (stop, keeps) in [(full, true), (open, false)] {
        harness
            .app
            .ctx
            .profile
            .as_mut()
            .expect("a career")
            .hos
            .safe_parking_grace = SafeParkingGrace::Active;
        harness.with_drive(|d, ctx| {
            d.trip.position_mi = stop.at_mi + 0.6;
            d.trip.stops = vec![stop.clone()];
            d.check_safe_parking_grace_passed(ctx);
        });
        let grace = harness
            .app
            .ctx
            .profile
            .as_ref()
            .expect("a career")
            .hos
            .safe_parking_grace;
        assert_eq!(
            grace == SafeParkingGrace::Active,
            keeps,
            "lot full: {keeps}, grace {grace:?}"
        );
    }
}

/// Out of hours under safe-parking grace, the nearest sleep stop is where
/// the driver is going. The legal-reach planner measured it against hours
/// already spent, so planning a sleep stop said none was reachable and sent
/// the driver to the shoulder (agent drive, 2026-12-07).
#[test]
fn test_safe_parking_grace_silences_the_legal_reach_planner() {
    let mut harness = a_drive("Grace Planner");
    harness.app.ctx.settings.hos_mode = "realistic".to_string();
    harness.app.ctx.settings.hos_planning_hints = true;
    {
        let p = harness.app.ctx.profile.as_mut().expect("a career");
        p.hos.driving_min = 11.0 * 60.0 + 10.0;
        p.hos.duty_min = 11.0 * 60.0 + 10.0;
    }
    let before = harness.with_drive(|d, ctx| d.hos_sleep_stop_advice(ctx).is_some());
    assert!(before, "out of hours, the planner has advice to give");
    harness
        .app
        .ctx
        .profile
        .as_mut()
        .expect("a career")
        .hos
        .safe_parking_grace = SafeParkingGrace::Active;
    let (sleep, any) = harness.with_drive(|d, ctx| {
        (
            d.hos_sleep_stop_advice(ctx).is_none(),
            d.hos_stop_advice(ctx).is_none(),
        )
    });
    assert!(sleep && any, "grace leaves the planner silent");
}

#[test]
fn test_hours_state_and_scenario_report_safe_parking_grace() {
    use freight_fate::app::testing::TestApp;
    use freight_fate::playtest::scenario::{apply, Scenario};

    let mut app = TestApp::new();
    let args: serde_json::Map<String, serde_json::Value> = serde_json::from_str(
        r#"{"city": "Chicago", "hos_driving_min": 670, "safe_parking_grace": "active"}"#,
    )
    .unwrap();
    let staged = Scenario::from_json(&args).unwrap();
    let notes = apply(&mut app.ctx, &staged).unwrap();
    assert!(
        notes.iter().any(|n| n == "Safe-parking grace active."),
        "{notes:?}"
    );
    let mut active_state = String::new();
    app.run_with_player_input(Some(1), |input, _| {
        active_state = input.hours_state();
        false
    });
    assert!(
        active_state.contains("safe_parking_grace=active"),
        "{active_state}"
    );
    drop(app);

    let mut app = TestApp::new();
    let args: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(r#"{"city": "Chicago", "safe_parking_grace": "inactive"}"#).unwrap();
    let staged = Scenario::from_json(&args).unwrap();
    apply(&mut app.ctx, &staged).unwrap();
    let mut inactive_state = String::new();
    app.run_with_player_input(Some(1), |input, _| {
        inactive_state = input.hours_state();
        false
    });
    assert!(
        inactive_state.contains("safe_parking_grace=inactive"),
        "{inactive_state}"
    );
}
