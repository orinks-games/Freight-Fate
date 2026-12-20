//! A slept co-driver shift passed as time in snow, over chain law areas
//! with nothing to judge, and on to the receiver's gate (owner report,
//! 2026-12-08: a player sat through a minute of the sleeper music).

use ff_core::sim::enforcement_posts::{EnforcementPost, KIND_FIXED_SCALE};
use ff_core::sim::trip_models::RoadStop;
use ff_core::sim::weather::WeatherKind;
use freight_fate::playtest::harness::{PlaytestHarness, RouteSetup};
use freight_fate::states::driving::DrivingState;
use freight_fate::states::driving_menu_states::FacilityArrivalState;
use freight_fate::states::driving_team::TeamMode;

const DT: f64 = 1.0 / 60.0;
const MPS_PER_MPH: f64 = 1.0 / 2.236_936;

/// October 15 on the career calendar: Colorado's chain carry season.
const OCTOBER_HOURS: f64 = (288.0 - 80.0) * 24.0 + 12.0;

/// A quiet road from `from` to `to` (no traffic, hazards, inspections,
/// patrols, posts or scales), the truck at mile 3 at `mph` with the cruise
/// set, under `weather`. The wheel is not handed over yet.
fn quiet_road(name: &str, from: &str, to: &str, weather: WeatherKind, mph: f64) -> PlaytestHarness {
    let mut harness = PlaytestHarness::new();
    harness.start_route(from, to, RouteSetup::seeded(7).named(name));
    harness.with_drive(|d, _| {
        d.tutorial = None;
        d.departure_checked = true;
        d.trip.hazard_check_mi = 1e9;
        d.trip.inspection_check_mi = 1e9;
        d.trip.traffic_manager.rolling_bubble = false;
        d.trip.set_npc_vehicles(Vec::new());
        d.trip.traffic_pressures.clear();
        d.trip.zones.retain(|z| z.aadt.is_none());
        d.weather_mut().forced = Some(weather);
        d.weather_mut().current = weather;
        d.trip.set_patrols(Vec::new());
        d.trip.posts.clear();
        d.trip
            .stops
            .retain(|stop| stop.stop_type != "weigh_station");
        d.truck_mut().start_engine();
        d.truck_mut().set_air_ready(false);
        d.trip.position_mi = 3.0;
        d.enforcement_prev_mi = 3.0;
        d.truck_mut().velocity_mps = mph * MPS_PER_MPH;
        d.cruise_mph = Some(mph);
    });
    harness
}

fn sleep(harness: &mut PlaytestHarness) {
    harness.with_drive(|d, ctx| {
        d.hand_wheel_to_co_driver(ctx, TeamMode::SleepThrough);
        d.truck_mut().parking_brake = false;
    });
}

fn tail(harness: &PlaytestHarness) -> String {
    let lines = harness.transcript();
    let from = lines.len().saturating_sub(30);
    lines[from..].join("\n")
}

#[test]
fn in_snow_a_slept_shift_jumps_at_the_weathers_pace() {
    // Snow holds the co-driver at 35: the jump starts from there, and its
    // minutes are the weather's pace, not the posted limit's.
    let mut harness = quiet_road(
        "Jump Snow",
        "Chicago",
        "Indianapolis",
        WeatherKind::Snow,
        34.0,
    );
    sleep(&mut harness);
    let (jump, start) = harness.with_drive(|d, ctx| {
        let start = d.trip.position_mi;
        (d.sleep_ahead(ctx), start)
    });
    let jump = jump.expect("a jump in snow");
    assert!(jump.miles > 10.0, "{jump:?}");
    // At most 35 times the 0.96 the cruise holds over a stretch, and never
    // the posted 55 to 70 of the road.
    let mph = jump.miles / (jump.minutes / 60.0);
    assert!(mph <= 35.0 * 0.96 + 0.01, "{mph:.1} mph over {jump:?}");
    assert!(mph > 25.0, "{mph:.1} mph over {jump:?} from mile {start}");
}

#[test]
fn in_clear_weather_the_same_road_jumps_at_the_posted_pace() {
    let mut harness = quiet_road(
        "Jump Clear",
        "Chicago",
        "Indianapolis",
        WeatherKind::Clear,
        60.0,
    );
    sleep(&mut harness);
    let jump = harness
        .with_drive(|d, ctx| d.sleep_ahead(ctx))
        .expect("a jump in clear weather");
    let mph = jump.miles / (jump.minutes / 60.0);
    assert!(mph > 45.0, "{mph:.1} mph over {jump:?}");
}

/// Denver to Silverthorne over I-70 in October, a chain law area 20 to 30
/// miles on. Returns the harness and the area.
fn over_the_pass(name: &str, weather: WeatherKind, chains: bool) -> (PlaytestHarness, (f64, f64)) {
    let mut harness = quiet_road(name, "Denver", "Silverthorne", weather, 60.0);
    {
        let profile = harness.app.ctx.profile.as_mut().expect("a career");
        profile.set_chains_owned(chains);
        profile.set_chain_wear_pct(0.0);
    }
    let area = harness.with_drive(|d, _| {
        d.trip.career_hours = Some(OCTOBER_HOURS);
        d.trip.truck.chain_wear_pct = 0.0;
        // An area on I-70 in Colorado: the route's own first one ahead,
        // moved to a known place.
        let here = d.trip.position_mi;
        let area = (here + 20.0, here + 30.0);
        d.trip.chain_law_areas = vec![area];
        area
    });
    sleep(&mut harness);
    (harness, area)
}

fn after_jump(harness: &mut PlaytestHarness) -> (f64, bool) {
    harness.with_drive(|d, ctx| {
        d.sleep_ahead(ctx);
        (d.trip.position_mi, d.trip.finished)
    })
}

#[test]
fn a_chain_law_area_with_nothing_to_judge_is_passed_in_the_jump() {
    let (mut harness, (start, end)) = over_the_pass("Jump Chains Aboard", WeatherKind::Clear, true);
    let on_corridor = harness.read_drive(|d| d.trip.on_co_chain_carry_corridor(start + 1.0));
    assert!(on_corridor, "the area is on I-70 in Colorado in season");
    let (at, finished) = after_jump(&mut harness);
    assert!(
        finished || at > end,
        "stopped at {at}, short of {end}: {}",
        tail(&harness)
    );
}

#[test]
fn a_chain_law_in_force_ends_the_jump_short_of_the_area() {
    let (mut harness, (start, _)) = over_the_pass("Jump Chain Law", WeatherKind::Snow, true);
    let level = harness.read_drive(|d| d.trip.chain_law_level());
    assert!(level > 0, "snow posts the chain law");
    let (at, finished) = after_jump(&mut harness);
    assert!(
        !finished && at < start,
        "at {at}, the area starts at {start}"
    );
}

#[test]
fn a_chain_law_area_is_judged_on_the_weather_at_its_edge() {
    // Clear where the jump starts: the jump may go no further than the
    // area's edge, and no run to the gate is offered past it.
    let (mut harness, (start, end)) = over_the_pass("Jump Chain Edge", WeatherKind::Clear, true);
    let (limit, window) =
        harness.with_drive(|d, ctx| (d.sleep_jump_limit(ctx), d.exit_window_mi()));
    let limit = limit.expect("a jump to the edge");
    let edge = start - window;
    assert!(
        (limit.mile - edge).abs() < 1e-9,
        "{limit:?}, the edge at {edge}"
    );
    assert!(limit.gate_exit.is_none(), "{limit:?}");
    // At the edge, snow with the law in force: the area is driven live.
    harness.with_drive(|d, _| {
        d.trip.position_mi = edge;
        d.enforcement_prev_mi = edge;
        d.weather_mut().forced = Some(WeatherKind::Snow);
        d.weather_mut().current = WeatherKind::Snow;
    });
    assert!(harness.read_drive(|d| d.trip.chain_law_level() > 0));
    let jump = harness.with_drive(|d, ctx| d.sleep_ahead(ctx));
    let at = harness.read_drive(|d| d.trip.position_mi);
    assert_eq!(jump, None, "the area is driven live");
    assert!((at - edge).abs() < 1e-9, "{at} from {edge}");
    // At the edge in clear weather, the area has nothing to judge: the
    // jump goes on through it.
    harness.with_drive(|d, _| {
        d.weather_mut().forced = Some(WeatherKind::Clear);
        d.weather_mut().current = WeatherKind::Clear;
    });
    let (at, finished) = after_jump(&mut harness);
    assert!(
        finished || at > end,
        "stopped at {at}, short of {end}: {}",
        tail(&harness)
    );
}

#[test]
fn a_colorado_carry_corridor_without_chains_ends_the_jump_short_of_it() {
    let (mut harness, (start, _)) = over_the_pass("Jump No Chains", WeatherKind::Clear, false);
    let (at, finished) = after_jump(&mut harness);
    assert!(
        !finished && at < start,
        "at {at}, the area starts at {start}"
    );
}

/// Hand over asleep and count the frames to the receiver's dock screen.
fn frames_to_the_gate(harness: &mut PlaytestHarness, max: usize) -> Option<usize> {
    for frame in 0..max {
        harness.advance_frame_clock();
        harness.app.frame(DT);
        if harness.state_is::<FacilityArrivalState>() {
            return Some(frame);
        }
    }
    None
}

fn a_clear_road_to_the_gate(streets: bool) {
    let name = if streets {
        "Jump Gate Streets"
    } else {
        "Jump Gate"
    };
    let mut harness = quiet_road(name, "Chicago", "Indianapolis", WeatherKind::Clear, 60.0);
    harness.with_drive(|d, _| {
        d.facility_streets_on = streets;
        d.destination_chain_ahead = None;
    });
    sleep(&mut harness);
    // The hand-over, the pull-in's second and the dock screen: no exit,
    // ramp or streets driven, which took thousands of frames.
    let frames = frames_to_the_gate(&mut harness, 600);
    assert!(
        frames.is_some_and(|frames| frames < 300),
        "{frames:?}: {}",
        tail(&harness)
    );
    assert!(
        !harness.app.ctx.co_driver_away,
        "the wheel came back at the gate"
    );
    let said = harness.transcript().join("\n");
    assert!(said.contains("You slept"), "{said}");
    assert!(
        said.contains("has the truck at the receiver's gate"),
        "{said}"
    );
}

#[test]
fn a_slept_shift_with_a_clear_road_ends_at_the_gate() {
    a_clear_road_to_the_gate(false);
}

#[test]
fn a_slept_shift_with_a_clear_road_ends_at_the_gate_with_facility_streets_on() {
    a_clear_road_to_the_gate(true);
}

/// An open scale at mile `at` that wants the truck in: driven live, so a
/// slept shift's jump ends short of it. A case about the road before the
/// receiver puts one there to keep the shift from passing on to the gate.
pub(crate) fn a_scale_wanting_the_truck_in(d: &mut DrivingState, at: f64) {
    let mut stop = RoadStop::new("Test Scale", at, "weigh_station");
    stop.actions = vec!["inspect".to_string()];
    stop.parking = "none".to_string();
    let mut post = EnforcementPost::new(at, KIND_FIXED_SCALE);
    post.anchor = stop.key();
    post.staffed = true;
    d.trip.posts.push(post);
    d.trip.stops.push(stop);
    d.trip.stops.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi));
}

#[test]
fn a_scale_that_wants_the_truck_in_still_ends_the_jump_short_of_it() {
    let mut harness = quiet_road(
        "Jump Scale",
        "Chicago",
        "Indianapolis",
        WeatherKind::Clear,
        60.0,
    );
    let scale_at = harness.with_drive(|d, ctx| {
        let exit = d.destination_exit_stop(ctx).expect("a receiver's exit");
        let at = (3.0 + exit.at_mi) / 2.0;
        a_scale_wanting_the_truck_in(d, at);
        at
    });
    sleep(&mut harness);
    let (at, finished) = after_jump(&mut harness);
    assert!(
        !finished && at < scale_at,
        "at {at}, the scale at {scale_at}"
    );
}
