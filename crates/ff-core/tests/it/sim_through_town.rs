//! An Interstate route holds the Interstate's own limit past the towns it
//! passes, before the receiver's exit and past the origin's on-ramp
//! (`sim::through_town`).
//!
//! The owner, 2026-12-08: "I shouldn't be approaching a town going 25, or
//! leaving etc, not on the interstate." On Chicago to St. Louis the limit
//! dropped to 40 and then an assumed 30 at Joliet, Bloomington and
//! Springfield, because each leg's own route leaves I-55 on a ramp and runs
//! streets to the city centre.

use std::sync::Arc;

use ff_core::data::curves::route_curves;
use ff_core::data::world_models::{CorridorDetail, Leg, Route, SpeedLimitSample, StateMileage};
use ff_core::sim::through_town::{
    passed_window, Side, ThroughTownKind, THROUGH_TOWN_GAP_MI, THROUGH_TOWN_REACH_MI,
    THROUGH_TOWN_STREET_MPH,
};
use ff_core::sim::trip::destination_exit::{destination_arrival, DestinationArrival};
use ff_core::sim::trip::{is_town_bend, Trip, TripOptions};
use ff_core::sim::trip_models::highway_class;
use ff_core::sim::vehicle::TruckState;

use crate::sim_support::*;

// -- The scan, on made-up profiles ------------------------------------------

type Raw = Box<dyn Fn(f64) -> f64>;
type Bend = Box<dyn Fn(f64) -> bool>;

/// A side read from step postings `(from distance, mph)` and town bends
/// `(from, to)`, out to `limit_mi`.
fn scan(postings: &[(f64, f64)], bends: &[(f64, f64)], limit_mi: f64) -> (Raw, Bend, f64) {
    let postings = postings.to_vec();
    let bends = bends.to_vec();
    let raw = move |d: f64| {
        postings
            .iter()
            .rfind(|(at, _)| *at <= d + 1e-9)
            .map_or(70.0, |(_, mph)| *mph)
    };
    let bend = move |d: f64| bends.iter().any(|(a, b)| *a <= d && d <= *b);
    (Box::new(raw), Box::new(bend), limit_mi)
}

fn reach(postings: &[(f64, f64)], bends: &[(f64, f64)], limit_mi: f64) -> f64 {
    let (raw, bend, limit_mi) = scan(postings, bends, limit_mi);
    Side {
        limit_mi,
        street_mph: THROUGH_TOWN_STREET_MPH,
        raw: &*raw,
        town_bend: &*bend,
    }
    .reach(THROUGH_TOWN_GAP_MI)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.06
}

#[test]
fn a_short_stretch_of_interstate_between_two_ramps_stays_inside() {
    // Joliet's shape: streets, a ramp onto I-80, 1.5 miles at 55, the ramp
    // back off it.
    let got = reach(
        &[(0.0, 30.0), (1.0, 55.0)],
        &[(2.5, 2.8)],
        THROUGH_TOWN_REACH_MI,
    );
    assert!(near(got, 2.8), "{got}");
}

#[test]
fn a_gap_past_the_limit_ends_the_window() {
    let got = reach(
        &[(0.0, 30.0), (1.0, 65.0)],
        &[(3.5, 3.8)],
        THROUGH_TOWN_REACH_MI,
    );
    assert!(near(got, 0.95), "{got}");
}

#[test]
fn the_reach_caps_the_window() {
    let got = reach(&[(0.0, 30.0)], &[], THROUGH_TOWN_REACH_MI);
    assert!(near(got, THROUGH_TOWN_REACH_MI), "{got}");
    // And half the leg caps it sooner.
    let got = reach(&[(0.0, 30.0)], &[], 4.0);
    assert!(near(got, 4.0), "{got}");
}

#[test]
fn nothing_off_the_interstate_makes_no_window() {
    let (raw, bend, limit_mi) = scan(&[(0.0, 65.0)], &[], THROUGH_TOWN_REACH_MI);
    let side = Side {
        limit_mi,
        street_mph: THROUGH_TOWN_STREET_MPH,
        raw: &*raw,
        town_bend: &*bend,
    };
    assert_eq!(passed_window(&side, &side, THROUGH_TOWN_GAP_MI), None);
}

#[test]
fn a_posted_50_outside_the_window_is_kept_and_the_held_limit_follows_it() {
    // Streets to 1.0, then the Interstate's own urban 50 for four miles.
    let (raw, bend, limit_mi) = scan(&[(0.0, 30.0), (1.0, 50.0), (5.0, 70.0)], &[], 10.0);
    let on = Side {
        limit_mi,
        street_mph: THROUGH_TOWN_STREET_MPH,
        raw: &*raw,
        town_bend: &*bend,
    };
    let (back_raw, back_bend, _) = scan(&[(0.0, 30.0), (0.5, 70.0)], &[], 10.0);
    let back = Side {
        limit_mi,
        street_mph: THROUGH_TOWN_STREET_MPH,
        raw: &*back_raw,
        town_bend: &*back_bend,
    };
    let (behind, ahead, held, from_on) =
        passed_window(&back, &on, THROUGH_TOWN_GAP_MI).expect("a window");
    assert!(near(behind, 0.45), "{behind}");
    assert!(near(ahead, 0.95), "the 50 is outside: {ahead}");
    assert_eq!(held, 50.0);
    assert!(from_on);
}

#[test]
fn the_held_limit_follows_a_posted_55_on_one_side() {
    let (back_raw, back_bend, _) = scan(&[(0.0, 30.0), (1.2, 55.0)], &[], 10.0);
    let (on_raw, on_bend, _) = scan(&[(0.0, 35.0), (0.8, 70.0)], &[], 10.0);
    let back = Side {
        limit_mi: 10.0,
        street_mph: THROUGH_TOWN_STREET_MPH,
        raw: &*back_raw,
        town_bend: &*back_bend,
    };
    let on = Side {
        limit_mi: 10.0,
        street_mph: THROUGH_TOWN_STREET_MPH,
        raw: &*on_raw,
        town_bend: &*on_bend,
    };
    let (_, _, held, from_on) = passed_window(&back, &on, THROUGH_TOWN_GAP_MI).expect("a window");
    assert_eq!(held, 55.0);
    assert!(!from_on);
}

#[test]
fn a_45_near_the_city_is_a_street_and_a_50_is_the_interstate() {
    // No Interstate is designed for under 50, so a 45 a mile out is the
    // business route; a 50 is the Interstate's own and ends the window.
    assert!(near(reach(&[(0.0, 45.0), (3.0, 70.0)], &[], 10.0), 2.95));
    assert_eq!(reach(&[(0.0, 50.0), (3.0, 70.0)], &[], 10.0), 0.0);
    assert_eq!(THROUGH_TOWN_STREET_MPH, 50.0);
}

#[test]
fn a_street_posting_running_out_to_the_ramp_is_taken_in() {
    // Bloomington's shape, with the street posted 50: past the last corner
    // it runs on to where the Interstate's 70 begins, under the gap from the
    // corner.
    let got = reach(
        &[(0.0, 30.0), (0.65, 50.0), (3.45, 70.0)],
        &[(1.75, 1.93), (2.37, 2.43)],
        THROUGH_TOWN_REACH_MI,
    );
    assert!(near(got, 3.4), "{got}");
}

#[test]
fn each_side_reads_streets_at_its_own_threshold_and_floors_the_held_limit() {
    use ff_core::sim::through_town::{street_mph, CANADA_STREET_KMH, HIGHWAY_STREET_MPH};
    use ff_core::units::MILES_TO_KM;
    assert_eq!(street_mph(true, false), THROUGH_TOWN_STREET_MPH);
    assert_eq!(street_mph(false, false), HIGHWAY_STREET_MPH);
    assert_eq!(street_mph(false, true) * MILES_TO_KM, CANADA_STREET_KMH);
    let side = |postings: &[(f64, f64)], street: f64| {
        let (raw, bend, limit_mi) = scan(postings, &[], 10.0);
        (raw, bend, limit_mi, street)
    };
    let reach_of = |(raw, bend, limit_mi, street): &(Raw, Bend, f64, f64)| {
        Side {
            limit_mi: *limit_mi,
            street_mph: *street,
            raw: &**raw,
            town_bend: &**bend,
        }
        .reach(THROUGH_TOWN_GAP_MI)
    };
    // A 45 is a US route's own zone and an Interstate's street.
    assert_eq!(reach_of(&side(&[(0.0, 45.0), (3.0, 65.0)], 45.0)), 0.0);
    assert!(near(
        reach_of(&side(&[(0.0, 40.0), (3.0, 65.0)], 45.0)),
        2.95
    ));
    // In Canada a 70 km/h stays and a 60 km/h is a street.
    let kmh = |k: f64| k / MILES_TO_KM;
    let canada = street_mph(false, true);
    assert_eq!(
        reach_of(&side(&[(0.0, kmh(70.0)), (3.0, kmh(90.0))], canada)),
        0.0
    );
    assert!(near(
        reach_of(&side(&[(0.0, kmh(60.0)), (3.0, kmh(90.0))], canada)),
        2.95
    ));
    // Interstate behind, a US route on: each side's posting outside is
    // raised to its own floor, then the lower is held.
    let back = side(&[(0.0, 30.0), (1.0, 40.0)], THROUGH_TOWN_STREET_MPH);
    let on = side(&[(0.0, 30.0), (1.0, 40.0), (2.0, 60.0)], HIGHWAY_STREET_MPH);
    let back_side = Side {
        limit_mi: 1.5,
        street_mph: back.3,
        raw: &*back.0,
        town_bend: &*back.1,
    };
    let on_side = Side {
        limit_mi: 10.0,
        street_mph: on.3,
        raw: &*on.0,
        town_bend: &*on.1,
    };
    let (_, _, held, from_on) =
        passed_window(&back_side, &on_side, THROUGH_TOWN_GAP_MI).expect("a window");
    assert_eq!(
        held, THROUGH_TOWN_STREET_MPH,
        "the back side's 40 raised to 50"
    );
    assert!(!from_on);
    // A Canadian side raised to its floor holds a round 70 km/h.
    let (craw, cbend, _) = scan(&[(0.0, kmh(50.0)), (1.0, kmh(60.0))], &[], 10.0);
    let canada_side = Side {
        limit_mi: 1.5,
        street_mph: canada,
        raw: &*craw,
        town_bend: &*cbend,
    };
    let (_, _, held, _) =
        passed_window(&canada_side, &canada_side, THROUGH_TOWN_GAP_MI).expect("a window");
    assert_eq!(held * MILES_TO_KM, CANADA_STREET_KMH);
}

#[test]
fn a_bend_that_costs_at_the_held_limit_keeps_the_roads_posting() {
    use ff_core::sim::through_town::{reach_short_of_bends, SideBend};
    use ff_core::sim::trip_models::approach_shed_mi;
    let bend = |near_mi: f64, safe_mph: f64| SideBend {
        near_mi,
        far_mi: near_mi + 0.05,
        safe_mph,
        posting_mph: 35.0,
        town: false,
    };
    // A gentle bend changes nothing.
    assert_eq!(
        reach_short_of_bends(4.0, 55.0, &[bend(2.0, 80.0)], true),
        4.0
    );
    // Driving away from the node the truck sheds to it first.
    let got = reach_short_of_bends(4.0, 55.0, &[bend(3.0, 40.0)], true);
    let want = 3.0 - 0.1 - approach_shed_mi(55.0, 35.0);
    assert!((got - want).abs() < 1e-9, "{got} {want}");
    // Driving in, it meets the bend from the posting outside.
    let got = reach_short_of_bends(4.0, 55.0, &[bend(3.0, 40.0)], false);
    assert!((got - 2.9).abs() < 1e-9, "{got}");
    // One at the node leaves that side nothing; one past the reach, all.
    assert_eq!(
        reach_short_of_bends(4.0, 55.0, &[bend(0.0, 30.0)], false),
        0.0
    );
    assert_eq!(
        reach_short_of_bends(4.0, 55.0, &[bend(5.0, 30.0)], true),
        4.0
    );
    // A town bend inside the window leaves the road with it, until a cut
    // for a mainline bend leaves it outside; then it is kept too.
    let corner = SideBend {
        town: true,
        ..bend(2.97, 20.0)
    };
    assert_eq!(reach_short_of_bends(4.0, 55.0, &[corner], false), 4.0);
    let got = reach_short_of_bends(4.0, 55.0, &[corner, bend(3.0, 40.0)], false);
    assert!((got - 2.87).abs() < 1e-9, "{got}");
}

// -- Routes, synthetic -------------------------------------------------------

/// A two-leg trip through a middle city with the given highways and
/// profiles. The cities are real, so regions resolve; no leg between them is
/// baked, so no curve file answers for these legs.
fn two_leg_trip(
    highway: &str,
    first: Vec<SpeedLimitSample>,
    second: Vec<SpeedLimitSample>,
) -> Trip {
    let leg = |a: &str, b: &str, samples| {
        Arc::new(
            Leg::new(a, b, 60.0, highway, "flat", Vec::new()).with_detail(CorridorDetail {
                state_miles: vec![StateMileage::new("Illinois", 60.0)],
                speed_limits: samples,
                ..Default::default()
            }),
        )
    };
    let cities = ["peoria_il_us", "miami_fl_us", "seattle_wa_us"].map(str::to_string);
    let route = Route::new(
        cities.to_vec(),
        vec![
            leg(&cities[0], &cities[1], first),
            leg(&cities[1], &cities[2], second),
        ],
    );
    Trip::new(
        route,
        TruckState::default(),
        weather("heartland", 1),
        TripOptions {
            seed: Some(1),
            world: Some(world()),
            ..Default::default()
        },
    )
}

fn sample(at_mi: f64, mph: f64) -> SpeedLimitSample {
    SpeedLimitSample {
        at_mi,
        mph: Some(mph),
        source: String::new(),
        hgv: false,
    }
}

#[test]
fn a_town_on_a_us_route_gets_a_window_like_an_interstate() {
    // A 30 on either side of the city is its streets, on any highway.
    let into_town = || vec![sample(0.0, 65.0), sample(57.0, 30.0)];
    let out_of_town = || vec![sample(0.0, 30.0), sample(2.0, 65.0)];
    for highway in ["US-24", "I-74"] {
        let trip = two_leg_trip(highway, into_town(), out_of_town());
        assert_eq!(
            trip.through_towns.len(),
            1,
            "{highway}: {:?}",
            trip.through_towns
        );
        assert_eq!(trip.corridor_limit_at(59.0), 65.0, "{highway}");
        assert_eq!(trip.corridor_limit_at(61.0), 65.0, "{highway}");
        // Past the window the leg reads as it did.
        assert_eq!(trip.corridor_limit_at(70.0), 65.0, "{highway}");
    }
}

#[test]
fn a_45_near_the_city_is_a_us_routes_own_zone_and_an_interstates_street() {
    let into_town = || vec![sample(0.0, 65.0), sample(57.0, 45.0)];
    let out_of_town = || vec![sample(0.0, 45.0), sample(2.0, 65.0)];
    let us = two_leg_trip("US-24", into_town(), out_of_town());
    assert!(us.through_towns.is_empty(), "{:?}", us.through_towns);
    assert_eq!(us.corridor_limit_at(59.0), 45.0);
    assert_eq!(us.corridor_limit_at(61.0), 45.0);
    let interstate = two_leg_trip("I-74", into_town(), out_of_town());
    assert_eq!(interstate.corridor_limit_at(59.0), 65.0);
    assert_eq!(interstate.corridor_limit_at(61.0), 65.0);
}

// -- Routes, real ------------------------------------------------------------

fn chicago_st_louis() -> Trip {
    make_trip(world(), "chicago_il_us", "st_louis_mo_us", 1)
}

fn exit_mile(trip: &Trip) -> f64 {
    match destination_arrival(world(), trip, true) {
        DestinationArrival::Exit { at_mi, .. } => at_mi,
        other => panic!("expected a signed exit, got {other:?}"),
    }
}

#[test]
fn chicago_to_st_louis_holds_highway_speed_past_joliet_and_bloomington() {
    let trip = chicago_st_louis();
    assert_eq!(
        trip.route.cities,
        [
            "chicago_il_us",
            "joliet_il_us",
            "bloomington_il_us",
            "springfield_il_us",
            "st_louis_mo_us"
        ]
    );
    let exit = exit_mile(&trip);
    let mut mile = 0.0;
    let mut low = Vec::new();
    while mile < exit {
        let limit = trip.corridor_limit_at(mile);
        // The first mile is Chicago's own streets, driven to the on-ramp.
        if mile >= 1.0 && limit < THROUGH_TOWN_STREET_MPH {
            low.push(format!("{mile:.1}: {limit}"));
        }
        let open_road = (40.0..=56.0).contains(&mile) || (126.0..=146.0).contains(&mile);
        if open_road && limit < 55.0 {
            low.push(format!("{mile:.1}: {limit} past a town"));
        }
        mile += 0.1;
    }
    assert!(low.is_empty(), "{}", low.join("\n"));
    assert!(trip.town_limit_source_at(47.5).is_none());
}

#[test]
fn chicago_to_st_louis_holds_the_interstate_posting_at_springfield() {
    // A 45 business route runs four miles south of Springfield's centre;
    // I-55 there is posted 65.
    let trip = chicago_st_louis();
    let springfield = trip
        .through_towns
        .iter()
        .find(|w| w.node == 3)
        .expect("a window at Springfield");
    assert!(springfield.held_mph >= 55.0, "{springfield:?}");
    assert!(trip.corridor_limit_at(210.0) >= 55.0);
}

#[test]
fn the_continue_cue_follows_the_window_and_says_the_miles_left() {
    let trip = chicago_st_louis();
    let joliet = trip
        .through_towns
        .iter()
        .find(|w| w.node == 1)
        .expect("a window at Joliet")
        .clone();
    let cue = trip
        .navigation_cues
        .iter()
        .find(|c| c.key == "continue:1")
        .expect("the continue cue toward Bloomington");
    assert!((cue.at_mi - (joliet.to_mi + 0.1)).abs() < 1e-9, "{cue:?}");
    let left = trip.leg_starts[2] - cue.at_mi;
    assert!(
        cue.text.contains(&format!(
            "for {} toward Bloomington",
            trip.distance_text(left)
        )),
        "{} ({left:.2} miles left)",
        cue.text
    );
    // A metric driver hears the same cue, rebuilt.
    let mut metric = chicago_st_louis();
    metric.set_imperial(false);
    let metric_cue = metric
        .navigation_cues
        .iter()
        .find(|c| c.key == "continue:1")
        .expect("the metric cue");
    assert_eq!(metric_cue.at_mi, cue.at_mi);
    assert!(metric_cue.text.contains(&metric.distance_text(left)));
}

#[test]
fn a_trip_that_ends_in_joliet_holds_highway_speed_to_its_exit() {
    let trip = make_trip(world(), "chicago_il_us", "joliet_il_us", 1);
    let exit = exit_mile(&trip);
    let mut mile = 1.0;
    while mile < exit {
        assert!(trip.corridor_limit_at(mile) >= 55.0, "{mile:.1}");
        mile += 0.1;
    }
    // The ramp and the streets after the exit read what they always did.
    let mut mile = exit;
    while mile < trip.total_miles() {
        assert_eq!(
            trip.corridor_limit_at(mile),
            trip.raw_corridor_limit_at(mile),
            "{mile:.2}"
        );
        mile += 0.05;
    }
    assert!(trip.corridor_limit_at(trip.total_miles() - 0.5) < 45.0);
}

#[test]
fn a_trip_out_of_bloomington_reads_highway_speed_past_the_on_ramp() {
    let mut trip = make_trip(world(), "bloomington_il_us", "springfield_il_us", 1);
    // Leaving on the leg's own streets, they keep their limits.
    assert!(trip.corridor_limit_at(0.1) < 45.0);
    // The facility streets driven to the on-ramp replace them.
    trip.join_highway_after_streets();
    let (until_mi, highway) = trip.town_streets_driven.expect("streets driven");
    assert!(highway >= 55.0, "{highway}");
    let mut mile = 0.0;
    while mile < until_mi + 1.0 {
        assert!(trip.corridor_limit_at(mile) >= 55.0, "{mile:.2}");
        mile += 0.05;
    }
    let left: Vec<_> = trip
        .curves
        .iter()
        .filter(|c| is_town_bend(c) && c.start_mi.min(c.end_mi) < until_mi)
        .collect();
    assert!(left.is_empty(), "town bends past the on-ramp: {left:?}");
    // Traffic runs the same limit there.
    assert_eq!(
        trip.traffic_manager.posted_limit_at(0.5),
        trip.traffic_manager.posted_limit_at(until_mi)
    );
}

#[test]
fn an_in_town_arrival_keeps_its_town_limit() {
    for (from, to) in [
        ("casa_grande_az_us", "globe_az_us"),
        ("yuma_az_us", "buckeye_az_us"),
    ] {
        let trip = make_trip(world(), from, to, 1);
        assert!(
            matches!(
                destination_arrival(world(), &trip, true),
                DestinationArrival::InTown { .. }
            ),
            "{from} to {to}"
        );
        assert!(
            !trip
                .through_towns
                .iter()
                .any(|w| w.kind == ThroughTownKind::Arrival),
            "{from} to {to}"
        );
        let end = trip.total_miles() - 0.3;
        assert_eq!(trip.corridor_limit_at(end), trip.raw_corridor_limit_at(end));
        assert!(trip.corridor_limit_at(end) < 45.0, "{from} to {to}");
    }
    // Yuma to Buckeye is I-8 and I-10: an Interstate that ends in town.
    let trip = make_trip(world(), "yuma_az_us", "buckeye_az_us", 1);
    assert_eq!(highway_class(&trip.route.legs[0].highway), "interstate");
}

#[test]
fn a_town_between_two_us_routes_holds_the_highway_past_it() {
    // Clovis, New Mexico, between US-70 and US-84. It read 25 on its
    // streets at the node.
    let route = route_from_cities(world(), &["roswell_nm_us", "clovis_nm_us", "lubbock_tx_us"]);
    assert_ne!(highway_class(&route.legs[0].highway), "interstate");
    assert_ne!(highway_class(&route.legs[1].highway), "interstate");
    let trip = Trip::new(
        route,
        TruckState::default(),
        weather("heartland", 1),
        TripOptions {
            seed: Some(1),
            world: Some(world()),
            ..Default::default()
        },
    );
    let node = trip.leg_starts[1];
    assert!(trip.raw_corridor_limit_at(node + 0.1) < 45.0);
    let window = trip
        .through_towns
        .iter()
        .find(|w| w.kind == ThroughTownKind::Passed && w.node == 1)
        .expect("a window at Clovis");
    assert!(window.held_mph >= 45.0, "{window:?}");
    assert!(trip.corridor_limit_at(node + 0.1) >= 45.0);
}

#[test]
fn no_town_bend_is_left_inside_a_window_and_mainline_bends_stay() {
    let trip = chicago_st_louis();
    assert!(!trip.through_towns.is_empty());
    for curve in &trip.curves {
        if is_town_bend(curve) {
            assert!(
                !trip
                    .through_towns
                    .iter()
                    .any(|w| w.overlaps(curve.start_mi, curve.end_mi)),
                "{curve:?}"
            );
        }
    }
    // Every bend outside the windows, and every mainline bend, is where it
    // was.
    let before = route_curves(&trip.route, &trip.route.cities, false);
    for curve in before {
        let inside = trip
            .through_towns
            .iter()
            .any(|w| w.overlaps(curve.start_mi, curve.end_mi));
        if is_town_bend(&curve) && inside {
            continue;
        }
        assert!(trip.curves.contains(&curve), "{curve:?} went missing");
    }
}

#[test]
fn traffic_runs_the_held_limit_inside_a_window() {
    let trip = chicago_st_louis();
    for window in trip
        .through_towns
        .iter()
        .filter(|w| w.kind == ThroughTownKind::Passed)
    {
        let mid = (window.from_mi + window.to_mi) / 2.0;
        assert_eq!(
            trip.traffic_manager.posted_limit_at(mid),
            trip.traffic_manager.posted_limit_at(window.source_mi),
            "{window:?}"
        );
    }
    // Joliet and Bloomington: cars and the truck share the posting there.
    for mile in [47.0, 139.0] {
        assert_eq!(
            trip.traffic_manager.posted_limit_at(mile),
            trip.corridor_limit_at(mile),
            "{mile}"
        );
    }
}

// -- The sweep ---------------------------------------------------------------

/// Long Interstate routes across the map, for the sweep.
pub(crate) const LONG_ROUTES: &[(&str, &str)] = &[
    ("chicago_il_us", "st_louis_mo_us"),
    ("chicago_il_us", "dallas_tx_us"),
    ("atlanta_ga_us", "dallas_tx_us"),
    ("new_york_ny_us", "chicago_il_us"),
    ("los_angeles_ca_us", "denver_co_us"),
    ("seattle_wa_us", "salt_lake_city_ut_us"),
    ("houston_tx_us", "atlanta_ga_us"),
    ("minneapolis_mn_us", "chicago_il_us"),
    ("philadelphia_pa_us", "atlanta_ga_us"),
    ("boston_ma_us", "cleveland_oh_us"),
    ("jacksonville_fl_us", "richmond_va_us"),
    ("phoenix_az_us", "dallas_tx_us"),
    ("denver_co_us", "chicago_il_us"),
    ("salt_lake_city_ut_us", "denver_co_us"),
    ("baltimore_md_us", "charlotte_nc_us"),
    ("detroit_mi_us", "nashville_tn_us"),
    ("kansas_city_mo_us", "dallas_tx_us"),
    ("memphis_tn_us", "dallas_tx_us"),
    ("indianapolis_in_us", "memphis_tn_us"),
    ("pittsburgh_pa_us", "chicago_il_us"),
    ("el_paso_tx_us", "phoenix_az_us"),
    ("omaha_ne_us", "denver_co_us"),
    ("atlanta_ga_us", "jacksonville_fl_us"),
    ("los_angeles_ca_us", "sacramento_ca_us"),
];

/// Nothing left on the road inside a window costs a loaded truck anything at
/// the held limit; and the Interstate postings under 55 the sweep meets more
/// than 10 miles from a leg end, which stay, are counted.
#[test]
#[cfg_attr(
    not(feature = "slow-tests"),
    ignore = "a sweep over 24 long routes; cargo test-all runs it"
)]
fn nothing_left_inside_a_window_costs_the_truck_at_the_held_limit() {
    use ff_core::sim::vehicle::KG_PER_TON;
    let mut windows = 0;
    let mut nodes = 0;
    let mut bare_nodes = Vec::new();
    let mut costly = Vec::new();
    let mut mid_leg_slow = 0.0;
    let mut under_40 = Vec::new();
    for (from, to) in LONG_ROUTES {
        let mut trip = make_trip(world(), from, to, 1);
        trip.truck.trailer_attached = true;
        trip.truck.cargo_kg = 20.0 * KG_PER_TON;
        for k in 1..trip.route.legs.len() {
            let both = highway_class(&trip.route.legs[k - 1].highway) == "interstate"
                && highway_class(&trip.route.legs[k].highway) == "interstate";
            if !both {
                continue;
            }
            nodes += 1;
            if !trip.through_towns.iter().any(|w| w.node == k) {
                bare_nodes.push(format!("{from} to {to} at {}", trip.route.cities[k]));
            }
        }
        // The held stray postings are swept in `sim_stray_posting`, at each
        // bend's own leg; this sweep is the towns'.
        for window in trip
            .through_towns
            .iter()
            .filter(|w| w.kind != ThroughTownKind::StrayPosting)
        {
            windows += 1;
            for curve in trip
                .curves
                .iter()
                .filter(|c| window.overlaps(c.start_mi, c.end_mi))
            {
                let safe = trip.bend_costs_above_mph(curve);
                if safe < window.held_mph {
                    costly.push(format!(
                        "{from} to {to}: {curve:?} costs above {safe:.0}, held {}",
                        window.held_mph
                    ));
                }
            }
        }
        for (i, leg) in trip.route.legs.iter().enumerate() {
            if highway_class(&leg.highway) != "interstate" {
                continue;
            }
            let start = trip.leg_starts[i];
            let mut mile = start + 10.0;
            let mut run: Option<(f64, f64)> = None;
            while mile < start + leg.miles - 10.0 {
                let limit = trip.corridor_limit_at(mile);
                if limit < 55.0 {
                    mid_leg_slow += 0.1;
                }
                if limit < 40.0 {
                    run.get_or_insert((mile, limit));
                } else if let Some((at, mph)) = run.take() {
                    under_40.push(format!(
                        "{} to {} on {}: {mph} from mile {:.1} to {:.1} of the leg",
                        trip.route.cities[i],
                        trip.route.cities[i + 1],
                        leg.highway,
                        at - start,
                        mile - start
                    ));
                }
                mile += 0.1;
            }
            if let Some((at, mph)) = run {
                under_40.push(format!(
                    "{} to {} on {}: {mph} from mile {:.1} to {:.1} of the leg",
                    trip.route.cities[i],
                    trip.route.cities[i + 1],
                    leg.highway,
                    at - start,
                    mile - start
                ));
            }
        }
    }
    println!(
        "{windows} windows; {nodes} Interstate nodes, {} with none; \
         {mid_leg_slow:.1} Interstate miles under 55 past 10 miles from a leg end",
        bare_nodes.len()
    );
    for line in bare_nodes.iter().chain(&under_40) {
        println!("  {line}");
    }
    assert!(windows > 0);
    assert!(costly.is_empty(), "{}", costly.join("\n"));
}
