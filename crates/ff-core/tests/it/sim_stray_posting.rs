//! A posting under 50 in the middle of an Interstate leg is held at the
//! Interstate's own posting unless a bend gives the truck a reason to slow
//! there (`sim::stray_posting`).
//!
//! The owner, 2026-12-08: on an Interstate "speed decreases to 25 for
//! seemingly no reason" must stop. "For the vast majority of the time I
//! should be going at a decent clip, 55/70." Three cases were left after the
//! through-town windows: a 45 business route past Grand Junction, a 45 for
//! five miles leaving Chicago on I-65, and a 30 on I-70 between Silverthorne
//! and Denver.

use std::sync::Arc;

use ff_core::data::world_models::{CorridorDetail, Leg, Route, SpeedLimitSample, StateMileage};
use ff_core::sim::stray_posting::{
    first_costly_bend, low_runs, min_held_piece_mi, split_run, BendSpan, LeftFor, LowRun, Reading,
    Split, STRAY_JOIN_GAP_MI,
};
use ff_core::sim::through_town::{ThroughTownKind, THROUGH_TOWN_STREET_MPH};
use ff_core::sim::trip::{StrayRun, Trip, TripOptions};
use ff_core::sim::trip_models::{approach_shed_mi, highway_class};
use ff_core::sim::vehicle::{TruckState, KG_PER_TON};

use crate::sim_support::*;

// -- The run finder, on made-up profiles -------------------------------------

/// A leg read from step postings `(from mile, mph)`.
fn road(postings: &[(f64, f64)]) -> impl Fn(f64) -> Reading {
    let postings = postings.to_vec();
    move |m: f64| {
        Reading::Road(
            postings
                .iter()
                .rfind(|(at, _)| *at <= m + 1e-9)
                .map_or(70.0, |(_, mph)| *mph),
        )
    }
}

fn runs(postings: &[(f64, f64)]) -> Vec<LowRun> {
    low_runs(0.0, 60.0, STRAY_JOIN_GAP_MI, &road(postings))
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.002
}

#[test]
fn a_low_run_between_two_highway_postings_is_held_at_the_lower_one() {
    let got = runs(&[(0.0, 70.0), (20.0, 45.0), (23.5, 65.0)]);
    assert_eq!(got.len(), 1, "{got:?}");
    let run = &got[0];
    assert!(near(run.from_mi, 20.0) && near(run.to_mi, 23.5), "{run:?}");
    // The edges cover the whole posting.
    assert!(run.from_mi <= 20.0 && run.to_mi >= 23.5, "{run:?}");
    assert_eq!(run.lowest_mph, 45.0);
    let (held, at) = run.held.expect("held");
    assert_eq!(held, 65.0);
    assert!((23.5..23.6).contains(&at), "read just past the run: {at}");
}

#[test]
fn a_posted_50_is_the_interstate_and_is_kept() {
    assert!(runs(&[(0.0, 70.0), (20.0, 50.0), (23.5, 65.0)]).is_empty());
    assert_eq!(THROUGH_TOWN_STREET_MPH, 50.0);
}

#[test]
fn a_run_at_the_legs_street_end_is_left() {
    // The origin's streets, then the Interstate: nothing before the run.
    let got = runs(&[(0.0, 30.0), (1.3, 55.0)]);
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].held, None);
    // And the receiver's streets at the far end.
    let got = runs(&[(0.0, 70.0), (58.0, 25.0)]);
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].held, None);
}

#[test]
fn a_run_with_a_neighbour_under_50_or_none_is_left() {
    // A low run sits against held miles read under 50 on one side.
    let read = |m: f64| {
        if m < 10.0 {
            Reading::Held(45.0)
        } else if m < 12.0 {
            Reading::Road(40.0)
        } else {
            Reading::Road(70.0)
        }
    };
    let got = low_runs(0.0, 60.0, STRAY_JOIN_GAP_MI, &read);
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].held, None);
    // Or against miles that are no neighbour: past the receiver's exit.
    let read = |m: f64| {
        if m >= 40.0 {
            Reading::Off
        } else if m >= 38.0 {
            Reading::Road(45.0)
        } else {
            Reading::Road(70.0)
        }
    };
    let got = low_runs(0.0, 60.0, STRAY_JOIN_GAP_MI, &read);
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].held, None);
}

#[test]
fn a_window_beside_a_run_answers_with_its_held_limit() {
    let read = |m: f64| {
        if m < 5.0 {
            Reading::Held(60.0)
        } else if m < 8.0 {
            Reading::Road(45.0)
        } else {
            Reading::Road(70.0)
        }
    };
    let got = low_runs(0.0, 60.0, STRAY_JOIN_GAP_MI, &read);
    assert_eq!(got[0].held.map(|h| h.0), Some(60.0), "{got:?}");
}

#[test]
fn two_runs_across_a_short_gap_join_and_a_long_gap_does_not() {
    // A 70 for half a mile between two 45s: one run, held at 55, the lower
    // outside posting.
    let got = runs(&[
        (0.0, 55.0),
        (20.0, 45.0),
        (22.0, 70.0),
        (22.5, 45.0),
        (25.0, 65.0),
    ]);
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(near(got[0].from_mi, 20.0) && near(got[0].to_mi, 25.0));
    assert_eq!(got[0].held.map(|h| h.0), Some(55.0));
    // A 50 in the gap is never lifted: the joined run holds 50.
    let got = runs(&[
        (0.0, 70.0),
        (20.0, 45.0),
        (22.0, 50.0),
        (22.5, 45.0),
        (25.0, 65.0),
    ]);
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].held.map(|h| h.0), Some(50.0));
    // Past the join gap they are two runs, each held on its own.
    let got = runs(&[
        (0.0, 70.0),
        (20.0, 45.0),
        (22.0, 55.0),
        (25.0, 45.0),
        (27.0, 65.0),
    ]);
    assert_eq!(got.len(), 2, "{got:?}");
    assert_eq!(got[0].held.map(|h| h.0), Some(55.0));
    assert_eq!(got[1].held.map(|h| h.0), Some(55.0));
}

#[test]
fn a_run_with_a_costly_bend_is_left_and_a_gentle_one_is_not() {
    let run = LowRun {
        from_mi: 20.0,
        to_mi: 23.0,
        lowest_mph: 45.0,
        held: Some((65.0, 19.95)),
    };
    let bend = |from_mi: f64, safe_mph: f64| BendSpan {
        from_mi,
        to_mi: from_mi + 0.1,
        safe_mph,
    };
    // A ramp in the run that a loaded truck takes at 40.
    assert_eq!(first_costly_bend(&[bend(21.0, 40.0)], &run, 65.0), Some(0));
    // A sweeping one it takes at 80.
    assert_eq!(first_costly_bend(&[bend(21.0, 80.0)], &run, 65.0), None);
    // A ramp just past the run, inside the road the truck needs to shed 65
    // to 40, keeps the run; one two miles on does not.
    assert_eq!(first_costly_bend(&[bend(23.2, 40.0)], &run, 65.0), Some(0));
    assert_eq!(first_costly_bend(&[bend(25.0, 40.0)], &run, 65.0), None);
    // One behind the run is the truck's at the posting before it.
    assert_eq!(first_costly_bend(&[bend(18.0, 40.0)], &run, 65.0), None);
}

// -- Splitting a run at its costly bends ---------------------------------------

fn low_run(from_mi: f64, to_mi: f64) -> LowRun {
    LowRun {
        from_mi,
        to_mi,
        lowest_mph: 45.0,
        held: Some((65.0, from_mi - 0.05)),
    }
}

fn ramp(from_mi: f64, safe_mph: f64) -> BendSpan {
    BendSpan {
        from_mi,
        to_mi: from_mi + 0.1,
        safe_mph,
    }
}

/// A run posted 45 throughout, held at 65, split with the game's minimum.
fn split(run: &LowRun, bends: &[BendSpan]) -> Split {
    split_run(run, 65.0, bends, &|_| 45.0, &min_held_piece_mi)
}

/// The road a truck at 65 needs to come down to the run's 45.
fn shed() -> f64 {
    approach_shed_mi(65.0, 45.0)
}

#[test]
fn a_ramp_at_the_start_keeps_the_start_and_the_rest_is_held() {
    let run = low_run(20.0, 36.0);
    // The ramp's approach reaches back past the run's start.
    let got = split(&run, &[ramp(20.2, 40.0)]);
    assert_eq!(got.kept.len(), 1, "{got:?}");
    assert!(near(got.kept[0].from_mi, 20.0) && near(got.kept[0].to_mi, 20.3));
    assert_eq!(got.held.len(), 1);
    assert!(near(got.held[0].0, 20.3) && near(got.held[0].1, 36.0));
}

#[test]
fn a_ramp_at_the_end_keeps_its_approach_and_the_rest_is_held() {
    let run = low_run(20.0, 36.0);
    let got = split(&run, &[ramp(35.8, 40.0)]);
    assert_eq!(got.kept.len(), 1, "{got:?}");
    assert!(near(got.kept[0].from_mi, 35.8 - shed()), "{got:?}");
    assert!(near(got.kept[0].to_mi, 35.9));
    assert_eq!(got.held.len(), 2, "{got:?}");
    assert_eq!(got.held[0], (20.0, got.kept[0].from_mi));
    assert_eq!(got.held[1], (got.kept[0].to_mi, 36.0));
}

#[test]
fn a_ramp_in_the_middle_leaves_two_held_pieces() {
    let run = low_run(20.0, 40.0);
    let got = split(&run, &[ramp(30.0, 40.0)]);
    assert_eq!(got.held.len(), 2, "{got:?}");
    assert!(near(got.held[0].1, 30.0 - shed()));
    assert!(near(got.held[1].0, 30.1));
    // A gentle bend changes nothing.
    let got = split(&run, &[ramp(30.0, 80.0)]);
    assert_eq!(got.held, vec![(20.0, 40.0)]);
    assert!(got.kept.is_empty());
}

#[test]
fn two_ramps_whose_kept_pieces_touch_are_one() {
    let run = low_run(20.0, 40.0);
    // The second ramp's approach reaches back over the first.
    let got = split(&run, &[ramp(30.0, 40.0), ramp(30.2, 40.0)]);
    assert_eq!(got.kept.len(), 1, "{got:?}");
    assert!(near(got.kept[0].from_mi, 30.0 - shed()));
    assert!(near(got.kept[0].to_mi, 30.3));
    assert_eq!(got.kept[0].bend, 0);
}

#[test]
fn a_held_piece_too_short_for_its_two_lines_stays_low() {
    // Two ramps three miles apart: the piece between them is under the
    // minimum, so the truck stays at 45 from the first to the second.
    let run = low_run(20.0, 40.0);
    assert!(min_held_piece_mi(65.0) > 5.0 && min_held_piece_mi(65.0) < 6.0);
    let got = split(&run, &[ramp(25.0, 40.0), ramp(28.0, 40.0)]);
    assert_eq!(got.kept.len(), 1, "{got:?}");
    assert!(near(got.kept[0].from_mi, 25.0 - shed()) && near(got.kept[0].to_mi, 28.1));
    // Ten miles apart, the piece between is held.
    let got = split(&run, &[ramp(25.0, 40.0), ramp(35.0, 40.0)]);
    assert_eq!(got.held.len(), 3, "{got:?}");
    // A short piece at either end of the run is held: it has one line.
    let got = split(&run, &[ramp(39.0, 40.0)]);
    assert!(
        near(got.held[1].0, 39.1) && near(got.held[1].1, 40.0),
        "{got:?}"
    );
}

#[test]
fn a_ramp_past_the_run_keeps_the_runs_end() {
    let run = low_run(20.0, 30.0);
    let got = split(&run, &[ramp(30.1, 30.0)]);
    assert_eq!(got.kept.len(), 1, "{got:?}");
    let reach = approach_shed_mi(65.0, 30.0).max(shed());
    assert!(near(got.kept[0].from_mi, 30.1 - reach), "{got:?}");
    assert!(near(got.kept[0].to_mi, 30.0));
    assert_eq!(got.held, vec![(20.0, got.kept[0].from_mi)]);
    // Far enough past, it is the road's business after the run.
    let got = split(&run, &[ramp(33.0, 30.0)]);
    assert!(got.kept.is_empty());
}

// -- Routes, synthetic -------------------------------------------------------

/// A one-leg trip on `highway` with the given profile. The cities are real,
/// so regions resolve; no leg between them is baked, so no bend answers.
fn one_leg_trip(highway: &str, samples: Vec<SpeedLimitSample>) -> Trip {
    let cities = ["peoria_il_us", "miami_fl_us"].map(str::to_string);
    let leg = Arc::new(
        Leg::new(&cities[0], &cities[1], 60.0, highway, "flat", Vec::new()).with_detail(
            CorridorDetail {
                state_miles: vec![StateMileage::new("Illinois", 60.0)],
                speed_limits: samples,
                ..Default::default()
            },
        ),
    );
    Trip::new(
        Route::new(cities.to_vec(), vec![leg]),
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
fn a_us_route_keeps_its_low_run_and_an_interstate_does_not() {
    let profile = || vec![sample(0.0, 65.0), sample(25.0, 45.0), sample(28.0, 65.0)];
    let us = one_leg_trip("US-24", profile());
    assert!(us.through_towns.is_empty(), "{:?}", us.through_towns);
    assert_eq!(us.corridor_limit_at(26.0), 45.0);
    let interstate = one_leg_trip("I-74", profile());
    let held: Vec<_> = interstate
        .through_towns
        .iter()
        .filter(|w| w.kind == ThroughTownKind::StrayPosting)
        .collect();
    assert_eq!(held.len(), 1, "{:?}", interstate.through_towns);
    assert_eq!(interstate.corridor_limit_at(26.0), 65.0);
    assert_eq!(interstate.raw_corridor_limit_at(26.0), 45.0);
    assert_eq!(interstate.corridor_limit_at(30.0), 65.0);
}

// -- Routes, real ------------------------------------------------------------

/// A truck hauling 20 tons, as the game builds a trip with its load on.
fn loaded_truck() -> TruckState {
    let mut truck = TruckState::default();
    truck.transmission.automatic = true;
    truck.trailer_attached = true;
    truck.cargo_kg = 20.0 * KG_PER_TON;
    truck.start_engine();
    truck
}

fn loaded_trip(route: Route) -> Trip {
    let mut trip = Trip::new(
        route,
        loaded_truck(),
        weather("great_lakes", 1),
        TripOptions {
            seed: Some(1),
            world: Some(world()),
            ..Default::default()
        },
    );
    trip.traffic_manager.rolling_bubble = false;
    trip
}

fn loaded(from: &str, to: &str) -> Trip {
    loaded_trip(first_route_option(world(), from, to))
}

fn stray_runs(trip: &Trip) -> Vec<StrayRun> {
    let windows: Vec<_> = trip
        .through_towns
        .iter()
        .filter(|w| w.kind != ThroughTownKind::StrayPosting)
        .cloned()
        .collect();
    trip.stray_runs_with_gap(&windows, STRAY_JOIN_GAP_MI)
}

#[test]
fn chicago_to_indianapolis_holds_highway_speed_past_the_on_ramp() {
    // Facility streets off: the trip starts on the leg's own streets, which
    // keep their limits to the on-ramp at mile 1.3. I-65 past it was posted
    // 45 from mile 3.2 to 8.6 on four divided lanes.
    let trip = loaded("chicago_il_us", "indianapolis_in_us");
    assert!(trip.corridor_limit_at(0.5) < THROUGH_TOWN_STREET_MPH);
    assert_eq!(trip.raw_corridor_limit_at(5.0), 45.0);
    let mut low = Vec::new();
    let mut mile = 1.4;
    while mile <= 15.0 {
        let limit = trip.corridor_limit_at(mile);
        if limit < THROUGH_TOWN_STREET_MPH {
            low.push(format!("{mile:.2}: {limit}"));
        }
        mile += 0.05;
    }
    assert!(low.is_empty(), "{}", low.join("\n"));
    assert_eq!(trip.corridor_limit_at(5.0), 55.0);
    // The bends there stay on the road.
    let before = ff_core::data::curves::route_curves(&trip.route, &trip.route.cities, false);
    for curve in before.iter().filter(|c| c.start_mi > 3.0 && c.end_mi < 9.0) {
        assert!(trip.curves.contains(curve), "{curve:?} went missing");
    }
}

#[test]
fn traffic_runs_the_held_limit_inside_a_held_run() {
    let trip = loaded("chicago_il_us", "indianapolis_in_us");
    let held = trip
        .through_towns
        .iter()
        .find(|w| w.kind == ThroughTownKind::StrayPosting)
        .expect("the run past the on-ramp is held");
    let mid = (held.from_mi + held.to_mi) / 2.0;
    assert_eq!(trip.traffic_manager.posted_limit_at(mid), held.held_mph);
    assert_eq!(trip.corridor_limit_at(mid), held.held_mph);
    // The lanes are the Interstate's where the held limit was read.
    assert_eq!(
        trip.lanes_at(Some(mid)),
        trip.lanes_at(Some(held.source_mi))
    );
}

#[test]
fn silverthorne_to_denver_reads_highway_speed_unless_the_trip_ends_in_denver() {
    // From leg mile 55.75 the leg leaves I-70 on a ramp onto US 6, the 6th
    // Avenue Freeway, into Denver. The map read Denver's 30 for those 11
    // miles; CDOT's layer reads 65, then 55 and 45 coming into town, and
    // the stage 3 ledger (2026-12-10) carries it. Denver's 30 is the last
    // 2.25 miles. A trip that ends in Denver reads the freeway's 65 past
    // the ramp, and nothing there is a stray run.
    let trip = loaded("silverthorne_co_us", "denver_co_us");
    assert_eq!(trip.route.cities.len(), 2);
    assert_eq!(trip.raw_corridor_limit_at(56.0), 65.0);
    assert_eq!(trip.corridor_limit_at(56.0), 65.0);
    assert_eq!(trip.corridor_limit_at(trip.total_miles() - 1.0), 30.0);
    let runs = stray_runs(&trip);
    assert!(
        !runs
            .iter()
            .any(|s| s.run.from_mi <= 56.0 && 56.0 <= s.run.to_mi),
        "{runs:?}"
    );
    // A trip that passes Denver on the Interstate reads the leg's own
    // posting at the ramp onto US 6, 65 (CDOT reads 65 on both roads it
    // joins). Nothing is held there; the ramp's bend stays on the road, and
    // its advisory and curve assistance slow the truck for it.
    let route = route_from_cities(
        world(),
        &["silverthorne_co_us", "denver_co_us", "fort_collins_co_us"],
    );
    assert_eq!(highway_class(&route.legs[1].highway), "interstate");
    let trip = loaded_trip(route);
    let mut mile = 55.5;
    while mile <= 57.0 {
        assert!(
            trip.corridor_limit_at(mile) >= THROUGH_TOWN_STREET_MPH,
            "{mile:.2}: {}",
            trip.corridor_limit_at(mile)
        );
        mile += 0.05;
    }
    let ramp = trip
        .curves
        .iter()
        .find(|c| c.connector && c.start_mi > 55.4 && c.start_mi < 55.8)
        .expect("the ramp's bend stays");
    assert!(
        !trip
            .through_towns
            .iter()
            .any(|w| w.overlaps(ramp.start_mi, ramp.end_mi) || w.contains(55.6)),
        "{:?}",
        trip.through_towns
    );
    assert_eq!(
        trip.corridor_limit_at(55.6),
        trip.raw_corridor_limit_at(55.6)
    );
}

#[test]
fn past_grand_junction_the_business_route_reads_the_interstates_50() {
    // On the way to Denver, I-70 past Grand Junction reads 50 and then a
    // business route posted 45 from route mile 784.85 to 788.15, then 75.
    // No bend there costs the truck at 50, so the run holds 50.
    let trip = loaded("los_angeles_ca_us", "denver_co_us");
    let node = trip
        .route
        .cities
        .iter()
        .position(|c| c == "grand_junction_co_us")
        .expect("passes Grand Junction");
    let city = trip.leg_starts[node];
    assert!((city - 782.0).abs() < 0.5, "{city}");
    assert_eq!(trip.raw_corridor_limit_at(786.0), 45.0);
    let mut mile = city;
    while mile <= 790.0 {
        assert!(
            trip.corridor_limit_at(mile) >= THROUGH_TOWN_STREET_MPH,
            "{mile:.2}: {}",
            trip.corridor_limit_at(mile)
        );
        mile += 0.05;
    }
    let held = trip
        .through_towns
        .iter()
        .find(|w| w.kind == ThroughTownKind::StrayPosting && w.contains(786.0))
        .expect("held");
    assert_eq!(held.held_mph, 50.0);
}

#[test]
fn new_orleans_to_houston_stays_on_i10_past_beaumont_with_no_stray_run() {
    // Until 2026-12-09 the leg left I-10 near Beaumont for US 90 through
    // China, where a stray 45 ran from mile 268.1 to 281.4 and TxDOT's
    // readings for US 90 replaced it. The leg now stays on I-10. Read
    // along the road (2026-12-10), Beaumont's 55 is at mile 262 and the 75
    // starts at 267.1, through mile 281. Neither is held as a stray run.
    let trip = loaded("new_orleans_la_us", "houston_tx_us");
    assert_eq!(trip.route.cities.len(), 2);
    for (mile, mph) in [(262.0, 55.0), (270.5, 75.0), (278.5, 75.0), (281.35, 75.0)] {
        assert_eq!(trip.raw_corridor_limit_at(mile), mph, "raw {mile}");
        assert_eq!(trip.corridor_limit_at(mile), mph, "{mile}");
    }
    let runs = stray_runs(&trip);
    assert!(
        !runs
            .iter()
            .any(|s| s.run.to_mi > 269.0 && s.run.from_mi < 281.5),
        "{runs:?}"
    );
}

// -- The sweep ---------------------------------------------------------------

/// Long Interstate routes across the map: the through-town sweep's 24 and
/// thirty more.
const LONG_ROUTES: &[(&str, &str)] = &[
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
    ("seattle_wa_us", "portland_or_us"),
    ("portland_or_us", "sacramento_ca_us"),
    ("san_diego_ca_us", "phoenix_az_us"),
    ("albuquerque_nm_us", "oklahoma_city_ok_us"),
    ("oklahoma_city_ok_us", "memphis_tn_us"),
    ("nashville_tn_us", "atlanta_ga_us"),
    ("charlotte_nc_us", "richmond_va_us"),
    ("columbus_oh_us", "indianapolis_in_us"),
    ("louisville_ky_us", "nashville_tn_us"),
    ("cincinnati_oh_us", "atlanta_ga_us"),
    ("st_louis_mo_us", "kansas_city_mo_us"),
    ("des_moines_ia_us", "omaha_ne_us"),
    ("minneapolis_mn_us", "fargo_nd_us"),
    ("billings_mt_us", "salt_lake_city_ut_us"),
    ("boise_id_us", "portland_or_us"),
    ("las_vegas_nv_us", "salt_lake_city_ut_us"),
    ("houston_tx_us", "san_antonio_tx_us"),
    ("san_antonio_tx_us", "el_paso_tx_us"),
    ("new_orleans_la_us", "houston_tx_us"),
    ("jacksonville_fl_us", "miami_fl_us"),
    ("tampa_fl_us", "orlando_fl_us"),
    ("buffalo_ny_us", "albany_ny_us"),
    ("albany_ny_us", "hartford_ct_us"),
    ("washington_dc_us", "richmond_va_us"),
    ("milwaukee_wi_us", "minneapolis_mn_us"),
    ("tallahassee_fl_us", "jacksonville_fl_us"),
    ("little_rock_ar_us", "memphis_tn_us"),
    ("birmingham_al_us", "knoxville_tn_us"),
    ("cheyenne_wy_us", "salt_lake_city_ut_us"),
    ("tucson_az_us", "el_paso_tx_us"),
];

#[derive(Default)]
struct Tally {
    runs: usize,
    held_whole: usize,
    split: usize,
    bend: usize,
    neighbour: usize,
    held_mi: f64,
    /// Interstate miles still read under 50, and those more than 10 miles
    /// from a leg end.
    low_mi: f64,
    mid_leg_low_mi: f64,
    longest: Vec<(f64, String)>,
    costly: Vec<String>,
}

impl Tally {
    fn add(&mut self, label: &str, trip: &mut Trip) {
        for s in stray_runs(trip) {
            self.runs += 1;
            match (s.left, s.kept.is_empty()) {
                (None, true) => self.held_whole += 1,
                (None, false) => self.split += 1,
                (Some(LeftFor::Bend), _) => self.bend += 1,
                (Some(LeftFor::Neighbour), _) => self.neighbour += 1,
            }
            self.held_mi += s.held.iter().map(|(a, b)| b - a).sum::<f64>();
            let held = s.run.held.map_or(0.0, |h| h.0);
            // What still reads under 50: the kept pieces, or the whole run.
            let low: Vec<(f64, f64, String)> = if s.run.held.is_none() {
                vec![(
                    s.run.from_mi,
                    s.run.to_mi,
                    "no neighbour at 50 or more".to_string(),
                )]
            } else {
                s.kept
                    .iter()
                    .map(|(a, b, c)| {
                        (
                            *a,
                            *b,
                            format!(
                                "a bend at {:.2} (radius {} ft{}) costs above {:.0}, held {held}",
                                c.start_mi,
                                c.min_radius_ft,
                                if c.connector { ", a ramp" } else { "" },
                                trip.stray_bend_safe_mph(c),
                            ),
                        )
                    })
                    .collect()
            };
            let start = trip.leg_starts[s.leg];
            let end = start + trip.route.legs[s.leg].miles;
            for (a, b, why) in low {
                self.low_mi += b - a;
                if a - start > 10.0 && end - b > 10.0 {
                    self.mid_leg_low_mi += b - a;
                    self.longest.push((
                        b - a,
                        format!(
                            "{label}, {} to {} on {}: {} from leg mile {:.2} to {:.2}: {why}",
                            trip.route.cities[s.leg],
                            trip.route.cities[s.leg + 1],
                            trip.route.legs[s.leg].highway,
                            s.run.lowest_mph,
                            a - start,
                            b - start
                        ),
                    ));
                }
            }
            // A truck entering a kept piece from the held limit has the road
            // to shed to the kept posting before the bend.
            for (a, _, c) in &s.kept {
                let bend_at = c.start_mi.min(c.end_mi);
                if *a <= s.run.from_mi + 1e-9 {
                    continue; // entered from the neighbour, as the map has it
                }
                let kept_mph = trip.raw_corridor_limit_at(bend_at.min(s.run.to_mi));
                let need = approach_shed_mi(held, kept_mph);
                if bend_at - a < need - 1e-6 {
                    self.costly.push(format!(
                        "{label}: kept piece from {a:.2} gives {:.2} miles to shed {held} to {kept_mph} for {c:?}, needs {need:.2}",
                        bend_at - a
                    ));
                }
            }
        }
        // Nothing left on the road inside a held piece costs the truck at the
        // held limit, read the way the game reads it on that leg. Inside: a
        // bend that ends where a held piece starts only touches it.
        let held: Vec<_> = trip
            .through_towns
            .iter()
            .filter(|w| w.kind == ThroughTownKind::StrayPosting)
            .cloned()
            .collect();
        for piece in held {
            let inside: Vec<_> = trip
                .curves
                .iter()
                .filter(|c| {
                    let (lo, hi) = (c.start_mi.min(c.end_mi), c.start_mi.max(c.end_mi));
                    hi > piece.from_mi + 1e-6 && lo < piece.to_mi - 1e-6
                })
                .copied()
                .collect();
            for curve in inside {
                trip.position_mi = curve.start_mi.min(curve.end_mi).max(0.0);
                let safe = trip.bend_costs_above_mph(&curve);
                if safe < piece.held_mph {
                    self.costly.push(format!(
                        "{label}: {curve:?} costs above {safe:.0}, held {}",
                        piece.held_mph
                    ));
                }
            }
        }
        trip.position_mi = 0.0;
    }

    fn print(&mut self, what: &str) {
        println!(
            "{what}: {} runs under 50; {} held whole, {} split, {} left for a bend, \
             {} left for a neighbour; {:.1} miles held; {:.1} Interstate miles still \
             under 50, {:.1} of them more than 10 miles from a leg end",
            self.runs,
            self.held_whole,
            self.split,
            self.bend,
            self.neighbour,
            self.held_mi,
            self.low_mi,
            self.mid_leg_low_mi
        );
        self.longest.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (len, line) in self.longest.iter().take(5) {
            println!("  {len:.2} miles: {line}");
        }
    }
}

/// Over the long routes and over every Interstate leg as a one-leg trip:
/// what is held, what is left and why, and that no bend left inside a held
/// run costs the truck at the held limit.
#[test]
#[cfg_attr(
    not(feature = "slow-tests"),
    ignore = "a sweep over 54 routes and every Interstate leg; cargo test-all runs it"
)]
fn no_bend_inside_a_held_run_costs_the_truck_at_the_held_limit() {
    let mut routes = Tally::default();
    for (from, to) in LONG_ROUTES {
        let mut trip = loaded(from, to);
        routes.add(&format!("{from} to {to}"), &mut trip);
    }
    routes.print(&format!("{} long routes", LONG_ROUTES.len()));
    let mut legs = Tally::default();
    let mut count = 0;
    for leg in &world().legs {
        if highway_class(&leg.highway) != "interstate" {
            continue;
        }
        count += 1;
        let route = Route::new(vec![leg.a.clone(), leg.b.clone()], vec![Arc::clone(leg)]);
        let mut trip = loaded_trip(route);
        legs.add("one leg", &mut trip);
    }
    legs.print(&format!("{count} Interstate legs"));
    assert!(routes.held_whole + routes.split > 0 && legs.split > 0);
    let costly: Vec<&str> = routes
        .costly
        .iter()
        .chain(&legs.costly)
        .map(String::as_str)
        .collect();
    assert!(costly.is_empty(), "{}", costly.join("\n"));
}

#[test]
fn only_the_interstate_side_of_a_mixed_leg_holds_a_low_run() {
    // Same two artificial postings on each real road, either side of its exit.
    for (a, b, exit) in [
        ("bangor_me_us", "madawaska_me_us", 119.5),
        ("grenada_ms_us", "oxford_ms_us", 22.6),
        ("watertown_ny_us", "ogdensburg_ny_us", 16.1),
    ] {
        let route = route_from_cities(world(), &[a, b]);
        let leg = Arc::new(with_corridor(&route.legs[0], |detail| {
            detail.speed_limits = vec![
                sample(0.0, 55.0),
                sample(exit - 6.0, 45.0),
                sample(exit - 3.0, 55.0),
                sample(exit + 3.0, 45.0),
                sample(exit + 6.0, 55.0),
            ];
        }));
        for reverse in [false, true] {
            let mut cities = route.cities.clone();
            if reverse {
                cities.reverse();
            }
            let trip = loaded_trip(Route::new(cities, vec![leg.clone()]));
            let offset = |mile| if reverse { leg.miles - mile } else { mile };
            let interstate = offset(exit - 4.5);
            let surface = offset(exit + 4.5);
            assert_eq!(
                trip.raw_corridor_limit_at(interstate),
                45.0,
                "{a} reverse={reverse}"
            );
            assert_eq!(
                trip.corridor_limit_at(interstate),
                55.0,
                "{a} reverse={reverse}"
            );
            assert_eq!(
                trip.corridor_limit_at(surface),
                45.0,
                "{a} reverse={reverse}"
            );
        }
    }
}
