//! Trains on a resumed drive: a save never holds a train, and a drive
//! resumed beside a railway or just short of a crossing starts with every
//! crossing idle and no stop it could not make, and a run of the signal
//! saved before it cleared is never cited.

use serde_json::{json, Value};

use ff_core::models::profile::Profile;
use freight_fate::app::testing::TestApp;
use freight_fate::states::driving::DrivingState;
use freight_fate::states::main_menu::enter_world;

const DT: f64 = 1.0 / 30.0;

fn active_trip(route_cities: &[&str], position_mi: f64) -> Value {
    json!({
        "job": {
            "cargo": "general",
            "weight_tons": 14.0,
            "origin": route_cities[0],
            "origin_location": "freight market",
            "destination": route_cities[route_cities.len() - 1],
            "distance_mi": 200.0,
            "pay": 900.0,
            "deadline_game_h": 31.0,
            "market_mult": 1.0,
        },
        "route_cities": route_cities,
        "trip_seed": 1234,
        "position_mi": position_mi,
        "game_minutes": 60.0,
        "start_damage": 0.0,
    })
}

/// Resume a saved trip at `position_mi`, then drive `seconds` at 55 mph,
/// returning whether a crossing ever held the truck.
fn resume_and_drive(route_cities: &[&str], position_mi: f64, seconds: f64) -> (bool, TestApp) {
    let mut app = TestApp::new();
    let mut p = Profile::named("Rail Resume");
    p.active_trip = Some(active_trip(route_cities, position_mi));
    app.ctx.profile = Some(p);
    enter_world(&mut app.ctx, false);
    let state = app.state().expect("a state");
    let mut held = false;
    {
        let mut state = state.borrow_mut();
        let drive = state
            .as_any_mut()
            .downcast_mut::<DrivingState>()
            .expect("the save resumes at the wheel");
        assert!(drive.resumed);
        assert!(
            !drive.trip.trains.sim.rail.is_empty(),
            "the route's railways are on the resumed trip"
        );
        assert!(drive.trip.trains.sim.trains.is_empty(), "no train is saved");
        assert!(drive
            .trip
            .trains
            .sim
            .crossings
            .iter()
            .all(|c| c.signal == ff_core::sim::trains::signal::CrossingSignal::Idle));
        drive.trip.truck.start_engine();
        drive.trip.truck.set_air_ready(false);
        drive.trip.truck.parking_brake = false;
        drive.trip.truck.transmission.automatic = true;
        drive.trip.truck.velocity_mps = 55.0 / 2.236_936;
        drive.trip.truck.transmission.gear = 10;
        for _ in 0..(seconds / DT) as usize {
            drive.trip.truck.throttle = 0.5;
            drive.update_frame(&mut app.ctx, DT);
            held |= drive.trip.rail_holding();
        }
    }
    app.ctx.run_deferred();
    (held, app)
}

#[test]
fn a_drive_resumed_beside_the_railway_starts_idle() {
    // US-30 beside the Union Pacific main, miles 4.35 to 39.7: it never
    // blocks, and the resume holds no train.
    let (held, _app) = resume_and_drive(&["columbus_ne_us", "grand_island_ne_us"], 20.0, 20.0);
    assert!(!held, "a stretch beside the road stopped the truck");
}

#[test]
fn a_drive_resumed_just_short_of_a_crossing_is_not_stopped_there() {
    // US-77, crossing fra:813785H at mile 73.1: resumed 300 feet short, too
    // close to stop from 55, so no train may be drawn to stop it.
    let at = 73.11 - 300.0 / 5_280.0;
    let (held, _app) = resume_and_drive(&["lincoln_ne_us", "junction_city_ks_us"], at, 10.0);
    assert!(
        !held,
        "the crossing held a truck that could not stop for it"
    );
}

#[test]
fn a_saved_drive_holds_no_train() {
    let mut app = TestApp::new();
    let mut p = Profile::named("Rail Save");
    p.active_trip = Some(active_trip(&["lincoln_ne_us", "junction_city_ks_us"], 72.0));
    app.ctx.profile = Some(p);
    enter_world(&mut app.ctx, false);
    let state = app.state().expect("a state");
    let mut state = state.borrow_mut();
    let drive = state
        .as_any_mut()
        .downcast_mut::<DrivingState>()
        .expect("the save resumes at the wheel");
    drive.trip.trains.sim.force_draw = true;
    let snapshot = drive.snapshot(&app.ctx);
    let keys: Vec<&String> = snapshot
        .as_object()
        .expect("a snapshot is an object")
        .keys()
        .filter(|k| k.starts_with("train") || k.starts_with("rail") || k.contains("crossing"))
        .collect();
    assert!(
        keys.is_empty(),
        "the snapshot carries railway state: {keys:?}"
    );
}

// -- the call at each speech level ------------------------------------------------

use ff_core::sim::trains::route::Warning;
use ff_core::sim::trains::staged::staged_rail;
use freight_fate::playtest::breaker::{Rig, RigOptions, DT as RIG_DT};

/// A rig on its default road with a gated crossing a mile up, a train due,
/// the truck at 45, at speech level `speech` and Trains volume `volume`.
fn crossing_rig(speech: &str, volume: f64) -> (Rig, f64) {
    let mut rig = Rig::new(RigOptions::default());
    rig.app.ctx.settings.driving_speech = speech.to_string();
    rig.app.ctx.settings.trains_volume = volume;
    let at = rig.drive.trip.position_mi + 1.0;
    let rail = staged_rail("rail_crossing", at, Warning::Gates).expect("a staged crossing");
    rig.drive.trip.set_route_rail(rail);
    rig.drive.trip.trains.sim.force_draw = true;
    rig.prepare(45.0, None);
    (rig, at)
}

fn calls_heard(speech: &str, volume: f64) -> usize {
    let (mut rig, at) = crossing_rig(speech, volume);
    rig.step(
        (120.0 / RIG_DT) as usize,
        RIG_DT,
        Some(&move |rig: &Rig| rig.drive.trip.position_mi > at + 0.05),
    );
    rig.said("Train at the crossing.")
}

#[test]
fn standard_speech_calls_the_crossing_once() {
    assert_eq!(calls_heard("standard", 0.65), 1);
}

#[test]
fn quiet_and_urgent_only_call_it_when_no_sound_can() {
    for speech in ["quiet", "urgent_only"] {
        assert_eq!(
            calls_heard(speech, 0.0),
            1,
            "{speech} with Trains volume at zero"
        );
    }
}

/// Held and stopped at a crossing, the Tab status opens with the wait.
#[test]
fn the_status_screen_leads_with_the_wait_at_a_crossing() {
    let (mut rig, _at) = crossing_rig("standard", 0.65);
    // Brake by hand from the call on, so the truck stops short of the line.
    rig.step(
        (120.0 / RIG_DT) as usize,
        RIG_DT,
        Some(&|rig: &Rig| rig.drive.trip.rail_holding()),
    );
    rig.hold(freight_fate::states::base::Key::Down);
    rig.step(
        (60.0 / RIG_DT) as usize,
        RIG_DT,
        Some(&|rig: &Rig| rig.drive.trip.truck.speed_mph() < 0.5),
    );
    assert!(
        rig.drive.trip.rail_holding(),
        "the crossing let the truck go before it stopped"
    );
    let lines = {
        let Rig { app, drive, .. } = &mut rig;
        drive.status_lines(&mut app.ctx)
    };
    assert_eq!(
        lines.first().map(String::as_str),
        Some("Waiting at a railroad crossing."),
        "{lines:?}"
    );
}

/// A rig on a real route, a mile short of the real crossing `id`, a train
/// drawn for it, the truck at 45.
fn real_crossing_rig(origin: &str, destination: &str, id: &str) -> Rig {
    let mut rig = Rig::new_for_route(RigOptions::default(), origin, destination);
    let at = rig
        .drive
        .trip
        .trains
        .sim
        .rail
        .crossings
        .iter()
        .find(|c| c.id == id)
        .map(|c| c.at_mi)
        .unwrap_or_else(|| panic!("{id} on {origin} to {destination}"));
    rig.drive.trip.position_mi = at - 1.0;
    rig.drive.reset_trains();
    rig.drive.trip.trains.sim.force_draw = true;
    rig.prepare(45.0, None);
    rig
}

/// Held and stopped at the crossing: the status screen's first line.
fn held_status_line(origin: &str, destination: &str, id: &str) -> String {
    let mut rig = real_crossing_rig(origin, destination, id);
    rig.step(
        (120.0 / RIG_DT) as usize,
        RIG_DT,
        Some(&|rig: &Rig| rig.drive.trip.rail_holding()),
    );
    rig.hold(freight_fate::states::base::Key::Down);
    rig.step(
        (60.0 / RIG_DT) as usize,
        RIG_DT,
        Some(&|rig: &Rig| rig.drive.trip.truck.speed_mph() < 0.5),
    );
    assert!(
        rig.drive.trip.rail_holding(),
        "{id} let the truck go before it stopped"
    );
    let Rig { app, drive, .. } = &mut rig;
    drive.status_lines(&mut app.ctx).remove(0)
}

/// The throttle held through the active signal, over trip seeds until a
/// patrol catches it (a run is caught about one time in three): every
/// citation line said on the first seed that was caught.
fn citations(origin: &str, destination: &str, id: &str) -> Vec<String> {
    for seed in 0..40 {
        let mut rig = real_crossing_rig(origin, destination, id);
        rig.drive.trip_seed = seed;
        rig.hold(freight_fate::states::base::Key::Up);
        let past = rig.drive.trip.position_mi + 1.3;
        rig.step(
            (180.0 / RIG_DT) as usize,
            RIG_DT,
            Some(&move |rig: &Rig| rig.drive.trip.position_mi > past),
        );
        assert!(
            rig.said("Train at the crossing.") > 0,
            "no train was drawn at {id}"
        );
        let cited = rig.lines_with("crossing signal");
        if !cited.is_empty() {
            return cited;
        }
    }
    panic!("no patrol caught the run at {id} in 40 trip seeds");
}

const SASKATCHEWAN: (&str, &str, &str) =
    ("north_battleford_sk_ca", "lloydminster_ab_ca", "tc:35559");
const KANSAS: (&str, &str, &str) = ("lincoln_ne_us", "junction_city_ks_us", "fra:813785H");

#[test]
fn a_canadian_crossing_is_a_railway_crossing() {
    let (o, d, id) = SASKATCHEWAN;
    assert_eq!(held_status_line(o, d, id), "Waiting at a railway crossing.");
    let cited = citations(o, d, id);
    assert_eq!(cited.len(), 1, "{cited:?}");
    assert!(cited[0].contains("a railway crossing signal"), "{cited:?}");
}

#[test]
fn a_united_states_crossing_is_a_railroad_crossing() {
    let (o, d, id) = KANSAS;
    assert_eq!(
        held_status_line(o, d, id),
        "Waiting at a railroad crossing."
    );
    let cited = citations(o, d, id);
    assert_eq!(cited.len(), 1, "{cited:?}");
    assert!(cited[0].contains("a railroad crossing signal"), "{cited:?}");
}

/// Saved while held at the stop line, resumed: the crossing is idle, no
/// train is waiting, nothing holds the truck, and pulling away across the
/// rails draws no citation for a signal that is no longer on.
#[test]
fn a_drive_saved_while_held_resumes_free_at_the_line() {
    let (o, d, id) = KANSAS;
    let (snapshot, held_at) = {
        let mut rig = real_crossing_rig(o, d, id);
        rig.step(
            (120.0 / RIG_DT) as usize,
            RIG_DT,
            Some(&|rig: &Rig| rig.drive.trip.rail_holding()),
        );
        rig.hold(freight_fate::states::base::Key::Down);
        rig.step(
            (60.0 / RIG_DT) as usize,
            RIG_DT,
            Some(&|rig: &Rig| rig.drive.trip.truck.speed_mph() < 0.5),
        );
        assert!(
            rig.drive.trip.rail_holding(),
            "the crossing let the truck go"
        );
        let Rig { app, drive, .. } = &mut rig;
        (drive.snapshot(&app.ctx), drive.trip.position_mi)
    };
    let at = 73.11;
    assert!(held_at < at, "held past the crossing at mile {held_at:.3}");

    let mut app = TestApp::new();
    let mut p = Profile::named("Rail Held");
    p.active_trip = Some(snapshot);
    app.ctx.profile = Some(p);
    enter_world(&mut app.ctx, false);
    let state = app.state().expect("a state");
    let mut state = state.borrow_mut();
    let drive = state
        .as_any_mut()
        .downcast_mut::<DrivingState>()
        .expect("the save resumes at the wheel");
    assert!(drive.resumed);
    assert!(
        (drive.trip.position_mi - held_at).abs() < 0.01,
        "resumed at mile {:.3}, saved at {held_at:.3}",
        drive.trip.position_mi
    );
    assert!(drive.trip.trains.sim.trains.is_empty(), "a train was saved");
    assert!(
        !drive.trip.rail_holding(),
        "the resumed truck is still held"
    );
    drive.trip.truck.start_engine();
    drive.trip.truck.set_air_ready(false);
    drive.trip.truck.parking_brake = false;
    drive.trip.truck.transmission.automatic = true;
    let mut held = false;
    let mut ran = false;
    for _ in 0..(40.0 / DT) as usize {
        drive.trip.truck.throttle = 0.5;
        drive.update_frame(&mut app.ctx, DT);
        held |= drive.trip.rail_holding();
        ran |= drive.trip.rail_status().approach.eq("ran");
    }
    assert!(!held, "a crossing held the resumed truck");
    assert!(!ran, "the resumed truck ran a signal");
    assert!(
        drive.trip.position_mi > at + 0.05,
        "the resumed truck never crossed: mile {:.3}",
        drive.trip.position_mi
    );
}

/// Ran the signal and stopped on the rails, saved there, resumed: no train
/// was saved, so nothing is waiting to be cited. Pulling away across the
/// rails says nothing about the run and charges nothing, on a trip seed
/// whose patrol would have caught it.
#[test]
fn a_drive_saved_after_running_the_signal_resumes_with_no_citation() {
    use ff_core::sim::trains::signal::Activation;
    use freight_fate::states::base::Key;
    let (o, d, id) = KANSAS;
    let ran = |rig: &Rig| {
        rig.drive
            .trip
            .trains
            .sim
            .crossings
            .iter()
            .any(|c| c.activation == Activation::Ran)
    };
    let mut saved = None;
    for seed in 0..40 {
        // The same seed driven through: the patrol catches this run.
        let caught = {
            let mut through = real_crossing_rig(o, d, id);
            through.drive.trip_seed = seed;
            through.hold(Key::Up);
            let past = through.drive.trip.position_mi + 1.3;
            through.step(
                (180.0 / RIG_DT) as usize,
                RIG_DT,
                Some(&move |rig: &Rig| rig.drive.trip.position_mi > past),
            );
            !through.lines_with("crossing signal").is_empty()
        };
        if !caught {
            continue;
        }
        let mut rig = real_crossing_rig(o, d, id);
        rig.drive.trip_seed = seed;
        rig.hold(Key::Up);
        rig.step((180.0 / RIG_DT) as usize, RIG_DT, Some(&ran));
        assert!(ran(&rig), "seed {seed}: the truck never ran the signal");
        // Stopped dead with the front on the rails, brake held a second.
        rig.release(Key::Up);
        rig.hold(Key::Down);
        for _ in 0..(1.0 / RIG_DT) as usize {
            rig.drive.trip.truck.throttle = 0.0;
            rig.drive.trip.truck.velocity_mps = 0.0;
            rig.step(1, RIG_DT, None);
        }
        if !ran(&rig) {
            continue; // the train came first; try another seed
        }
        assert!(rig.drive.trip.truck.speed_mph() < 0.5, "never stopped");
        assert!(
            rig.lines_with("crossing signal").is_empty(),
            "cited before clearing"
        );
        let Rig { app, drive, .. } = &mut rig;
        saved = Some((drive.snapshot(&app.ctx), drive.trip.position_mi));
        break;
    }
    let (snapshot, saved_at) = saved.expect("a seed that is caught and stops on the rails unhit");
    let at = 73.11;
    assert!(
        saved_at > at - 0.01,
        "stopped short of the rails at {saved_at:.3}"
    );

    let mut app = TestApp::new();
    let mut p = Profile::named("Rail Ran");
    p.active_trip = Some(snapshot);
    app.ctx.profile = Some(p);
    enter_world(&mut app.ctx, false);
    let money = app.ctx.profile.as_ref().expect("a profile").money();
    let state = app.state().expect("a state");
    let mut state = state.borrow_mut();
    let drive = state
        .as_any_mut()
        .downcast_mut::<DrivingState>()
        .expect("the save resumes at the wheel");
    assert!(drive.resumed);
    assert!(drive.trip.trains.sim.trains.is_empty(), "a train was saved");
    assert!(
        drive
            .trip
            .trains
            .sim
            .crossings
            .iter()
            .all(|c| c.activation == Activation::Idle),
        "a crossing remembers the run"
    );
    drive.trip.truck.start_engine();
    drive.trip.truck.set_air_ready(false);
    drive.trip.truck.parking_brake = false;
    drive.trip.truck.transmission.automatic = true;
    for _ in 0..(40.0 / DT) as usize {
        drive.trip.truck.throttle = 0.5;
        drive.update_frame(&mut app.ctx, DT);
    }
    assert!(
        drive.trip.position_mi > at + 0.05,
        "the resumed truck never cleared: mile {:.3}",
        drive.trip.position_mi
    );
    assert_eq!(drive.ticket_fines_paid, 0.0, "a fine was charged");
    drop(state);
    app.ctx.run_deferred();
    let said: Vec<String> = app
        .event_calls()
        .into_iter()
        .map(|(text, _)| text)
        .filter(|t| {
            let t = t.to_lowercase();
            t.contains("signal") || t.contains("train") || t.contains("crossing")
        })
        .collect();
    assert!(
        said.is_empty(),
        "the resumed drive spoke of the run: {said:?}"
    );
    let after = app.ctx.profile.as_ref().expect("a profile").money();
    assert!(
        (after - money).abs() < 1e-9,
        "money moved: {money} to {after}"
    );
}
