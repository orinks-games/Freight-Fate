//! The speed keeper's corner approach on a delivery's streets: arrival at
//! each corner, hands off, at pacing 1, 10 and 20.
//!
//! The keeper used to hold a corner's advise speed flat from the moment
//! the corner came in range, so the truck crawled 10 to 16 real seconds at
//! 9 mph before every turn (facility streets playtest, 2026-12-09). The
//! approach profile (`ff_core::sim::limit_ease::corner_profile_mph`) caps
//! the keeper's demand on a curve that meets the advise speed a settle
//! before the corner. What it must not do is arrive hot: at every corner
//! the truck is at or under advise plus 1 mph, and no turn is missed.
//! Each run also prints a per-corner table (speed at the corner, seconds
//! at advise before it) for the director's report.

use ff_core::data::world_models::GradeSegment;
use ff_core::sim::surge::LiquidLoad;
use ff_core::sim::weather::WeatherKind;
use freight_fate::playtest::harness::PlaytestHarness;
use freight_fate::states::driving_core::DOCKING_MAX_MPH;
use freight_fate::states::driving_menu_states::FacilityArrivalState;

use crate::states_driving_exit_assist_matrix::{start, Kind, Preset, DT};

/// What a run is staged with, beyond the delivery itself.
#[derive(Clone, Copy, Debug)]
struct Case {
    pacing: f64,
    tanker: bool,
    /// Percent grade on every street, signed downhill negative.
    street_grade_pct: f64,
    weather: WeatherKind,
}

impl Case {
    fn plain(pacing: f64) -> Self {
        Case {
            pacing,
            tanker: false,
            street_grade_pct: 0.0,
            weather: WeatherKind::Clear,
        }
    }
}

#[derive(Debug)]
struct Corner {
    at_mi: f64,
    advise: f64,
    speed: f64,
    at_advise_s: f64,
    /// Where the keeper's hold for this corner ended, past the corner.
    hold_until_mi: Option<f64>,
}

struct Run {
    corners: Vec<Corner>,
    heard: String,
    arrived: bool,
}

/// Put `pct` on every leg of the street route, downhill in the direction
/// the truck drives it.
fn grade_the_streets(harness: &mut PlaytestHarness, pct: f64) {
    harness.with_drive(|d, _| {
        let cities = d.trip.route.cities.clone();
        for (i, leg) in d.trip.route.legs.iter_mut().enumerate() {
            let forward = cities[i] == leg.a;
            let mut detail = leg.corridor().clone();
            let signed = if forward { pct } else { -pct };
            detail.grade_segments = vec![GradeSegment::new(
                0.0,
                leg.miles.max(0.01),
                signed,
                "flat",
                "test bench",
            )];
            *leg = std::sync::Arc::new((**leg).clone().with_detail(detail));
        }
    });
}

fn drive(case: Case) -> Run {
    let mut harness = start(Preset::All, Kind::DestinationChain);
    harness.app.ctx.settings.time_scale = case.pacing;
    harness.with_drive(move |d, _| {
        d.trip.time_scale = case.pacing;
        if case.tanker {
            d.truck_mut().liquid = Some(LiquidLoad::new(0.5, false));
        }
    });
    let mut graded = false;
    let mut corners = Vec::new();
    let mut held: Option<(f64, f64)> = None;
    let mut at_advise_s = 0.0;
    let mut arrived = false;
    for _ in 0..60 * 60 * 30 {
        if !harness.has_drive() {
            harness.finish_timed_state();
            arrived = harness.state_is::<FacilityArrivalState>();
            break;
        }
        if harness.read_drive(|d| {
            d.arrival_menu_open
                || (d.gate.stop_prompted() && d.truck().speed_mph() <= DOCKING_MAX_MPH)
        }) {
            arrived = true;
            break;
        }
        let (on_streets, past_first_corner) =
            harness.read_drive(|d| (d.surface_chain, d.surface_chain && d.trip.position_mi > 0.1));
        if !graded && case.street_grade_pct != 0.0 && on_streets {
            grade_the_streets(&mut harness, case.street_grade_pct);
            graded = true;
        }
        // The weather is the streets' own, from past the first corner on.
        // An icy exit ramp is a separate fault (the truck stalls on it), and
        // this delivery's first corner is 0.05 mile past the ramp's end,
        // where the truck still comes off it at 45: ice switched on there
        // meets it at 40 with or without the profile. The weather system
        // would also change the weather on its own part way through.
        let weather = if past_first_corner {
            case.weather
        } else {
            WeatherKind::Clear
        };
        harness.with_drive(move |d, _| d.weather_mut().current = weather);
        harness.advance_clock(DT);
        harness.with_drive(|d, ctx| {
            let cut_out = d.truck().specs.air_governor_cut_out_psi;
            d.truck_mut().set_air_pressure_psi(cut_out);
            d.update_frame(ctx, DT);
        });
        harness.finish_timed_state();
        if !harness.has_drive() {
            continue;
        }
        let (position, speed, cue, easing_until) = harness.with_drive(|d, _| {
            let cue = d
                .surface_chain
                .then(|| d.turn_cue_in_play())
                .flatten()
                .map(|cue| (cue.at_mi, d.turn_speed_mph(&cue)));
            let until = d
                .keeper_ease_target
                .as_ref()
                .filter(|(_, _, why)| why == "turn")
                .map(|(until, _, _)| *until);
            (d.trip.position_mi, d.truck().speed_mph(), cue, until)
        });
        if let (Some(until), Some(last)) = (easing_until, corners.last_mut()) {
            let last: &mut Corner = last;
            if until > last.at_mi && until < last.at_mi + 0.2 {
                last.hold_until_mi = Some(until);
            }
        }
        if let Some((at_mi, advise)) = held {
            if position >= at_mi {
                corners.push(Corner {
                    at_mi,
                    advise,
                    speed,
                    at_advise_s,
                    hold_until_mi: easing_until.filter(|until| *until > at_mi),
                });
                held = None;
            }
        }
        if held.is_none() {
            if let Some((at_mi, advise)) = cue.filter(|(at, _)| *at > position) {
                held = Some((at_mi, advise));
                at_advise_s = 0.0;
            }
        }
        if let Some((_, advise)) = held {
            if speed <= advise + 1.0 {
                at_advise_s += DT;
            } else {
                at_advise_s = 0.0;
            }
        }
    }
    Run {
        corners,
        heard: harness.transcript().join("\n"),
        arrived,
    }
}

fn check(case: Case) -> Run {
    let run = drive(case);
    eprintln!("{case:?}");
    eprintln!("  corner_mi  advise  speed_at_corner  s_at_advise_before  hold_past_ft");
    for corner in &run.corners {
        eprintln!(
            "  {:9.3}  {:6.0}  {:15.1}  {:18.1}  {:12.0}",
            corner.at_mi,
            corner.advise,
            corner.speed,
            corner.at_advise_s,
            corner
                .hold_until_mi
                .map_or(f64::NAN, |until| (until - corner.at_mi) * 5280.0)
        );
    }
    assert!(run.arrived, "never reached the gate\n{}", run.heard);
    assert!(
        !run.heard.contains("Missed the turn"),
        "missed a turn\n{}",
        run.heard
    );
    assert!(
        run.corners.len() >= 3,
        "a delivery's streets have corners: {:?}",
        run.corners
    );
    for corner in &run.corners {
        // The hold ends where the rear of the combination clears the
        // corner, 73.5 feet past it, not 0.15 mile on.
        if let Some(until) = corner.hold_until_mi {
            let past_ft = (until - corner.at_mi) * 5280.0;
            assert!(
                (past_ft - 73.5).abs() < 1.0,
                "the hold for the corner at {:.3} ran {past_ft:.0} ft past it",
                corner.at_mi
            );
        }
        assert!(
            corner.speed <= corner.advise + 1.0,
            "hot at the corner at {:.3}: {:.1} mph for advise {:.0}\n{}",
            corner.at_mi,
            corner.speed,
            corner.advise,
            run.heard
        );
    }
    run
}

#[test]
fn test_corners_are_met_at_advise_at_every_pacing() {
    for pacing in [1.0, 10.0, 20.0] {
        check(Case::plain(pacing));
    }
}

#[test]
fn test_a_half_full_tanker_meets_its_corners_at_advise() {
    for pacing in [1.0, 20.0] {
        check(Case {
            tanker: true,
            ..Case::plain(pacing)
        });
    }
}

#[test]
fn test_corners_down_a_grade_are_met_at_advise() {
    for pacing in [1.0, 20.0] {
        check(Case {
            street_grade_pct: -5.0,
            ..Case::plain(pacing)
        });
    }
}

#[test]
fn test_corners_on_a_slick_road_are_met_at_advise() {
    for pacing in [1.0, 20.0] {
        check(Case {
            weather: WeatherKind::Ice,
            ..Case::plain(pacing)
        });
    }
}
