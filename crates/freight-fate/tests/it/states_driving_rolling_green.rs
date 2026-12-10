//! A green at the ramp's end crossed on the move, with every assist on and
//! nobody touching the pedals: the truck is driven on to where it is going,
//! exactly as after a stop at a red.
//!
//! Only the release from a stop armed the pull-ahead, so a green crossed at
//! speed left nobody driving. The truck coasted to a stop in the road past
//! the light with the keeper and cruise both off and nothing said, at six
//! ramps out of six (facility streets playtest, 2026-12-09; Fort Worth exit
//! 16A stopped dead for 40 seconds).
//!
//! The streets case is the one that stalled: with the delivery's streets
//! past the light, the arrival assist leaves the ramp to the streets, and
//! nothing took the truck there. Without the fix it coasts from 9 mph to a
//! stop on the ramp. With no streets the arrival assist already drove the
//! last stretch; that case stays as the guard on it.

use freight_fate::playtest::harness::PlaytestHarness;
use freight_fate::states::driving_core::DOCKING_MAX_MPH;
use freight_fate::states::driving_menu_states::FacilityArrivalState;
use freight_fate::states::driving_rest_states::RestStopState;

use crate::states_driving_exit_assist_matrix::{start, Kind, Preset, DT};

#[derive(Debug, Default)]
struct HandsOff {
    arrived: bool,
    crossed_green_at_mph: Option<f64>,
    /// Fastest the truck went between the light and the end of the ramp.
    peak_past_light_mph: f64,
    worst_stand_s: f64,
    end: String,
    heard: Vec<String>,
}

/// Make the ramp's end a light, red while the truck is above `green_below`
/// mph and green from then until the truck is through it: the light
/// changes while the truck is still braking for it, so it crosses rolling
/// slowly with cruise already let go, as at Fort Worth exit 16A.
fn green_at_the_bar(harness: &mut PlaytestHarness, green_below: f64, turned: &mut bool) {
    harness.with_drive(|d, _| {
        if d.ramp_mi.is_none() {
            return;
        }
        if d.ramp_control != "signal" && !*turned {
            // A delivery's own exit, whatever its real terminal: a light.
            d.ramp_control = "signal".to_string();
            d.ramp_terminal_done = false;
        }
        if d.ramp_terminal_done {
            return;
        }
        *turned = *turned || d.truck().speed_mph() < green_below;
        d.ramp_light_offset_s = if *turned {
            d.ramp_light_red_s() + 1.0
        } else {
            0.0
        };
        d.ramp_light_timer = 0.0;
    });
}

fn drive_hands_off(kind: Kind, green_below: f64) -> HandsOff {
    let mut harness = start(Preset::All, kind);
    let mut run = HandsOff::default();
    let mut stood = 0.0;
    let mut was_done = false;
    let mut turned = false;
    for _ in 0..30 * 60 * 25 {
        if !harness.has_drive() {
            harness.finish_timed_state();
            run.arrived = harness.state_is::<FacilityArrivalState>();
            break;
        }
        if harness.state_is::<RestStopState>()
            || harness.read_drive(|d| d.arrival_menu_open)
            || harness
                .read_drive(|d| d.gate.stop_prompted() && d.truck().speed_mph() <= DOCKING_MAX_MPH)
        {
            run.arrived = true;
            break;
        }
        green_at_the_bar(&mut harness, green_below, &mut turned);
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
        let (done, speed, waiting) = harness.read_drive(|d| {
            (
                d.ramp_mi.is_some() && d.ramp_control == "signal" && d.ramp_terminal_done,
                d.truck().speed_mph(),
                d.ramp_waiting_at_light || d.ramp_waiting_at_sign || d.destination_arrival_active,
            )
        });
        if done && !was_done {
            run.crossed_green_at_mph = Some(speed);
        }
        was_done = was_done || done;
        if done {
            run.peak_past_light_mph = f64::max(run.peak_past_light_mph, speed);
        }
        if was_done && speed < 0.5 && !waiting {
            stood += DT;
            run.worst_stand_s = f64::max(run.worst_stand_s, stood);
        } else {
            stood = 0.0;
        }
    }
    if !run.arrived && harness.has_drive() {
        run.end = harness.read_drive(|d| {
            format!(
                "ramp {:?} speed {:.1} keeper {:?} cruise {:?} pull_ahead {} chain {} left {:.2}",
                d.ramp_mi,
                d.truck().speed_mph(),
                d.keeper_mph,
                d.cruise_mph,
                d.approach_pull_ahead,
                d.surface_chain,
                d.trip.remaining_miles(),
            )
        });
    }
    run.heard = harness.transcript();
    run
}

fn assert_driven_on(run: &HandsOff) {
    let heard = run.heard.join("\n");
    let crossed = run
        .crossed_green_at_mph
        .unwrap_or_else(|| panic!("never crossed the light\n{heard}"));
    assert!(
        crossed > 1.0,
        "stopped at the green, {crossed:.1} mph\n{heard}"
    );
    // Coasting only loses speed; something on the pedal gains it back.
    assert!(
        run.peak_past_light_mph > crossed + 3.0,
        "coasted from {crossed:.1} mph past the light, never above {:.1}\n{heard}",
        run.peak_past_light_mph
    );
    assert!(run.arrived, "never arrived: {}\n{heard}", run.end);
    assert!(
        run.worst_stand_s < 5.0,
        "stood {:.0} s in the road past the light\n{heard}",
        run.worst_stand_s
    );
}

#[test]
fn test_a_green_crossed_on_the_move_is_driven_on_to_the_entrance() {
    let run = drive_hands_off(Kind::SignalGreen, 9.0);
    assert_driven_on(&run);
    let heard = run.heard.join("\n");
    assert!(
        heard.contains("Through the intersection. Stop at the entrance."),
        "{heard}"
    );
}

#[test]
fn test_a_green_crossed_on_the_move_is_driven_on_to_the_streets() {
    let run = drive_hands_off(Kind::DestinationChain, 9.0);
    assert_driven_on(&run);
    let heard = run.heard.join("\n");
    assert!(heard.contains("Through the intersection."), "{heard}");
    assert!(!heard.contains("Stop at the entrance"), "{heard}");
    // The streets were driven, every corner of them, to the gate.
    assert!(heard.contains("Start on East Main Street"), "{heard}");
    assert!(heard.contains("Holding at the entrance."), "{heard}");
}
