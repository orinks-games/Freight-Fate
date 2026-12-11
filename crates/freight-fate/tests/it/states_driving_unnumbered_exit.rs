//! An exit with no number as the destination exit. A signed one nearer the
//! town than the last numbered exit is where the delivery leaves the
//! highway, but only once a street chain from its ramp to the facility is
//! baked: the chains were baked from numbered exits, so a trip with no chain
//! from the unnumbered exit keeps the numbered one, exactly as before. Toms
//! River to Trenton called I-295's exit 1A-B, 3.4 miles short of the
//! unnumbered exit for NJ 129 into Trenton, and the truck drove past its
//! real exit (2026-12-11).

use std::sync::Arc;

use ff_core::data::world::get_world;
use ff_core::data::world_models::{Interchange, Leg};
use ff_core::models::jobs::{Job, CARGO_CATALOG};
use ff_core::models::profile::Profile;
use ff_core::sim::weather::WeatherKind;

use freight_fate::playtest::harness::PlaytestHarness;
use freight_fate::states::driving::DrivingState;
use freight_fate::states::driving_core::DRIVE_PHASE_DELIVERY;

const MPH_PER_MPS: f64 = 2.23694;
const ROCHESTER: &str = "rochester_ny_us";

/// A Rochester facility with a baked street chain, and the ramp terminal
/// that chain starts from.
fn a_chained_facility() -> (String, i64) {
    let world = get_world();
    let approaches = world
        .facility_approaches()
        .expect("facility approaches load");
    let city = world.city(ROCHESTER).expect("Rochester is a city");
    for location in &city.locations {
        let Some(approach) = approaches.get(&location.id) else {
            continue;
        };
        if let Some(chain) = approach
            .exit_chains
            .iter()
            .find(|chain| !chain.segments.is_empty())
        {
            return (location.name.clone(), chain.terminal_node);
        }
    }
    panic!("no Rochester facility has a baked street chain");
}

/// A Buffalo to Rochester delivery to `facility` whose last leg carries a
/// numbered exit five miles out and a signed exit with no number a mile and
/// a half out, its ramp ending at `terminal`.
fn a_run(harness: &mut PlaytestHarness, facility: &str, terminal: i64) -> (f64, f64) {
    let world = get_world();
    harness.app.ctx.profile = Some(Profile::named_in("Unnumbered Exit", "Buffalo"));
    harness.app.ctx.settings.lane_keeping = "full".to_string();
    let mut route = world
        .supported_route("Buffalo", "Rochester", None)
        .expect("the world routes")
        .expect("Buffalo to Rochester has a route");
    let last = route.legs.len() - 1;
    let leg = &route.legs[last];
    let forward = route.cities[last] == leg.a;
    let along = |miles_out: f64| {
        if forward {
            leg.miles - miles_out
        } else {
            miles_out
        }
    };
    let numbered = Interchange {
        at_mi: along(5.0),
        exit_ref: "45".to_string(),
        destinations: vec!["Lyell Avenue".to_string()],
        via: "NY 31".to_string(),
        highway: leg.highway.clone(),
        source: "test".to_string(),
        ramp_far_end: "surface".to_string(),
        state: "NY".to_string(),
        ..Default::default()
    };
    let unnumbered = Interchange {
        at_mi: along(1.5),
        exit_ref: String::new(),
        destinations: vec!["Rochester".to_string()],
        via: "NY 129 North".to_string(),
        highway: leg.highway.clone(),
        source: "test".to_string(),
        ramp_far_end: "surface".to_string(),
        ramp_terminal_node_forward: Some(terminal),
        ramp_terminal_node_backward: Some(terminal),
        state: "NY".to_string(),
        ..Default::default()
    };
    let mut detail = leg.corridor().clone();
    detail.interchanges = vec![numbered, unnumbered];
    let replaced = Leg::new(
        &leg.a,
        &leg.b,
        leg.miles,
        &leg.highway,
        &leg.terrain,
        leg.stops.clone(),
    )
    .with_detail(detail);
    route.legs[last] = Arc::new(replaced);
    let total = route.miles();
    let mut job = Job::new(
        &CARGO_CATALOG["general"],
        12.0,
        "Buffalo",
        "company yard",
        "Rochester",
        total,
        1000.0,
        12.0,
    );
    job.destination_location = facility.to_string();
    let drive = DrivingState::new(
        &mut harness.app.ctx,
        job,
        route,
        Some(11),
        DRIVE_PHASE_DELIVERY,
        None,
    );
    harness.start_drive_state(drive);
    harness.with_drive(|drive, _| {
        drive.tutorial = None;
        drive.departure_checked = true;
        drive.trip.hazard_check_mi = 1e9;
        drive.trip.inspection_check_mi = 1e9;
        drive.trip.weather.current = WeatherKind::Clear;
        drive.truck_mut().set_air_ready(false);
    });
    let total = harness.read_drive(|d| d.trip.total_miles());
    (total - 5.0, total - 1.5)
}

fn spoken(harness: &PlaytestHarness) -> Vec<String> {
    harness.app.event_lines()
}

#[test]
fn an_unnumbered_exit_with_its_chain_is_called_answered_and_taken() {
    let (facility, terminal) = a_chained_facility();
    let mut harness = PlaytestHarness::new();
    let (_, unnumbered_mi) = a_run(&mut harness, &facility, terminal);

    // The call names the exit by its sign.
    let stop = harness
        .with_drive(|d, ctx| d.destination_exit_stop(ctx))
        .expect("the delivery has a destination exit");
    assert!((stop.at_mi - unnumbered_mi).abs() < 0.01, "{stop:?}");
    assert!(stop.exit_label.is_empty(), "{stop:?}");
    harness.with_drive(move |d, _| {
        d.trip.position_mi = unnumbered_mi - 3.0;
        d.truck_mut().start_engine();
        d.truck_mut().velocity_mps = 55.0 / MPH_PER_MPS;
    });
    harness.clear_speech();
    harness.with_drive(|d, ctx| d.check_destination_exit(ctx));
    let call = spoken(&harness)
        .into_iter()
        .find(|line| line.contains("destination exit"))
        .expect("the destination exit is called");
    assert_eq!(
        call,
        "In 3 miles, exit for New York 129 North toward Rochester, destination exit."
    );

    // The answer window is open for it, and lane keeping arms it.
    harness.read_drive(|d| {
        assert!(d.destination_exit_response_s > 0.0);
        let armed = d.exit_stop.as_ref().expect("the exit is armed");
        assert!((armed.at_mi - unnumbered_mi).abs() < 0.01);
    });

    // Past the gore the truck is on its ramp.
    harness.with_drive(move |d, ctx| {
        d.trip.position_mi = unnumbered_mi + 0.01;
        d.truck_mut().velocity_mps = 15.0;
        d.update_exit(ctx, 0.01, 1.0 / 60.0);
    });
    assert!(harness.read_drive(|d| d.destination_exit_taken));
    assert!(harness.read_drive(|d| d.ramp_mi.is_some()));
    let node = harness.with_drive(|d, ctx| d.destination_terminal_node(ctx));
    assert_eq!(node, Some(terminal));
}

#[test]
fn without_a_chain_from_it_the_numbered_exit_stays() {
    let (facility, _) = a_chained_facility();
    let mut harness = PlaytestHarness::new();
    // A ramp end no chain starts from.
    let (numbered_mi, _) = a_run(&mut harness, &facility, 1);

    let stop = harness
        .with_drive(|d, ctx| d.destination_exit_stop(ctx))
        .expect("the delivery has a destination exit");
    assert!((stop.at_mi - numbered_mi).abs() < 0.01, "{stop:?}");
    assert_eq!(stop.exit_label, "exit 45");
}
