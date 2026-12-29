//! Traffic under time compression. The truck's physics and every vehicle's
//! braking run on the real clock, and only the road is compressed, so at
//! twenty times a gap to a slower vehicle closes twenty times faster than
//! the brakes can answer it. An agent drive at pacing 20 with all assists
//! hit a semi doing 26 on the climb past Silverthorne, three real seconds
//! after "Slow semi, 0.5 miles" (2026-12-09).
//!
//! Each case meets one kind of traffic with no lane open, hands off, under
//! all assists, at pacing 1, 10 and 20, and counts collisions.

use ff_core::sim::traffic_manager::TrafficVehicle;

use crate::transcript_cruise_support::*;

/// What the truck meets.
#[derive(Clone, Copy, Debug)]
pub enum Meet {
    /// A vehicle holding `mph`, `gap_mi` ahead in the truck's lane.
    Slow { mph: f64, gap_mi: f64 },
    /// A vehicle stopped in the lane `gap_mi` ahead.
    Stopped { gap_mi: f64 },
    /// A vehicle `under_mph` slower than the truck appearing `gap_mi` ahead.
    CutIn { under_mph: f64, gap_mi: f64 },
    /// The truck settles behind a vehicle doing `mph`, which then brakes
    /// as hard as traffic brakes to `to_mph`.
    Braking { mph: f64, to_mph: f64 },
    /// [`Meet::Slow`] on a road with a second lane open, for lane keeping
    /// to go round.
    Passable { mph: f64, gap_mi: f64 },
    /// A vehicle on the on-ramp beside the truck doing `mph`, `gap_mi` ahead.
    Merging { mph: f64, gap_mi: f64 },
}

/// What one run measured.
#[derive(Debug)]
pub struct Outcome {
    pub collisions: usize,
    /// "Brake!" calls: the warning the approach should have made needless.
    pub hazards: usize,
    pub real_s: f64,
    pub game_s: f64,
    pub min_same_lane_gap_mi: f64,
    pub overtook_in_other_lane: bool,
    /// Real seconds from the first spoken traffic line to the hazard call
    /// ("Brake!"), or None when either never came.
    pub call_to_hazard_s: Option<f64>,
    pub lines: Vec<String>,
}

const LIMIT_MPH: f64 = 75.0;

fn lead(position_mi: f64, mph: f64, intent: &str, lane: i64) -> TrafficVehicle {
    let mut v = TrafficVehicle::new("bench:lead", position_mi, mph, mph, 0, intent, "semi");
    v.lane = lane;
    v
}

/// Run `meet` at `scale` on a road of `grade_pct`, loaded or empty.
pub fn run(name: &str, meet: Meet, scale: f64, grade_pct: f64, loaded: bool) -> Outcome {
    let mut harness = start_drive_scaled(name, Some(scale));
    harness
        .app
        .ctx
        .settings
        .apply_driving_assistance_preset("all");
    harness.app.ctx.settings.automatic_transmission = true;
    harness.with_drive(move |d, ctx| {
        bench_corridor_segments(
            d,
            &[(0.0, LIMIT_MPH)],
            &[(0.0, BENCH_MILES, grade_pct)],
            scale,
        );
        // One lane this side: nowhere to go around.
        let lanes = if matches!(meet, Meet::Passable { .. }) {
            2
        } else {
            1
        };
        let mut route = d.trip.route.clone();
        let mut leg = (*route.legs[0]).clone();
        leg.lanes = lanes;
        leg.divided = Some(lanes >= 2);
        route.legs[0] = std::sync::Arc::new(leg);
        d.trip.route = route;
        let starts = d.trip.leg_starts.clone();
        d.trip.traffic_manager.set_route(&d.trip.route, &starts);
        d.reset_turn_state_for_trip();
        d.trip.position_mi = START_MI;
        d.truck_mut().transmission.automatic = true;
        d.truck_mut().cargo_kg = if loaded { 18_000.0 } else { 0.0 };
        d.truck_mut().start_engine();
        d.truck_mut().set_air_ready(false);
        let start_mph = match meet {
            Meet::Braking { mph, .. } => mph,
            _ => 65.0,
        };
        d.truck_mut().velocity_mps = start_mph * MPS_PER_MPH;
        d.truck_mut().transmission.gear = d.truck().transmission.num_gears();
        if let Some(profile) = ctx.profile.as_mut() {
            profile.tutorial_done = true;
        }
        d.tutorial = None;
    });
    let lanes = if matches!(meet, Meet::Passable { .. }) {
        2
    } else {
        1
    };
    assert_eq!(harness.read_drive(|d| d.trip.lane_count_at(None)), lanes);
    harness.with_drive(|d, ctx| d.engage_cruise(ctx, LIMIT_MPH, false));
    // Let cruise take the hill before anything appears.
    frames(&mut harness, 60 * 20, DT);
    harness.clear_speech();
    let (lead_mph, lead_lane, intent, gap_mi) = match meet {
        Meet::Slow { mph, gap_mi } | Meet::Passable { mph, gap_mi } => {
            (mph, 0, "following", gap_mi)
        }
        Meet::Stopped { gap_mi } => (0.0, 0, "following", gap_mi),
        Meet::CutIn { under_mph, gap_mi } => {
            let truck = harness.read_drive(|d| d.truck().speed_mph());
            ((truck - under_mph).max(0.0), 0, "following", gap_mi)
        }
        // Settle at the follow gap first; the brake comes later.
        Meet::Braking { mph, .. } => (mph, 0, "following", 0.25),
        Meet::Merging { mph, gap_mi } => (mph, -1, "merging", gap_mi),
    };
    harness.with_drive(move |d, _| {
        let at = d.trip.position_mi + gap_mi;
        d.trip
            .set_npc_vehicles(vec![lead(at, lead_mph, intent, lead_lane)]);
    });
    let mut real_s = 0.0;
    let game_s0 = harness.read_drive(|d| d.trip.game_minutes * 60.0);
    let mut first_call: Option<f64> = None;
    let mut hazard_at: Option<f64> = None;
    let mut braking_started: Option<f64> = None;
    let mut min_same_lane_gap_mi = gap_mi;
    let mut overtook_in_other_lane = false;
    let mut seen = 0usize;
    let limit_s = 600.0;
    while real_s < limit_s {
        frame(&mut harness, DT);
        real_s += DT;
        let lines = spoken(&harness);
        for line in &lines[seen..] {
            let traffic = line.starts_with("Slow ")
                || line.contains("Slowing for traffic")
                || line.contains("Brake lights")
                || line.contains("merging")
                || line.contains("Merging")
                || line.contains("Stopped traffic");
            if traffic && first_call.is_none() {
                first_call = Some(real_s);
            }
            if line.contains("Brake!") && hazard_at.is_none() {
                hazard_at = Some(real_s);
                first_call.get_or_insert(real_s);
            }
        }
        seen = lines.len();
        if std::env::var("BENCH_TRACE").is_ok() && (real_s * 60.0).round() as i64 % 120 == 0 {
            let row = harness.read_drive(|d| {
                let c = d.trip.traffic_context();
                format!(
                    "t {real_s:6.1} scale {:5.2} {:?} truck {:5.1} gap {:.3} closing {:.1} held {:.1}",
                    d.trip.effective_time_scale(),
                    d.trip.traffic_clock.label(),
                    d.truck().speed_mph(),
                    c.as_ref().map_or(-1.0, |c| c.gap_mi),
                    c.as_ref().map_or(-1.0, |c| c.closing_mph),
                    d.cruise_held_mph.unwrap_or(-1.0),
                )
            });
            println!("{row}");
        }
        // The lead keeps its own number: the case is about the truck.
        let target = match meet {
            Meet::Braking { mph, to_mph } => {
                let settled = harness.read_drive(|d| d.acc_following)
                    && harness.read_drive(|d| (d.truck().speed_mph() - mph).abs() < 1.5);
                if settled && braking_started.is_none() {
                    braking_started = Some(real_s + 5.0);
                }
                if braking_started.is_some_and(|at| real_s >= at) {
                    to_mph
                } else {
                    mph
                }
            }
            _ => lead_mph,
        };
        let hold_speed = !matches!(meet, Meet::Braking { .. });
        let traffic = harness.with_drive(move |d, _| {
            let position = d.trip.position_mi;
            let lane = d.lane.lane;
            let v = d.trip.traffic_manager.vehicles.first_mut()?;
            let gap = v.position_mi - position;
            let same_lane = v.lane == lane;
            v.target_speed_mph = target;
            v.limit_share = None;
            if hold_speed {
                v.speed_mph = target;
            }
            if !matches!(meet, Meet::Merging { .. }) {
                v.lane = 0;
            }
            Some((gap, same_lane))
        });
        let Some((gap, same_lane)) = traffic else {
            break;
        };
        if same_lane && !overtook_in_other_lane {
            min_same_lane_gap_mi = min_same_lane_gap_mi.min(gap);
        } else if !same_lane && gap < 0.0 {
            overtook_in_other_lane = true;
        }
        if gap < -0.3 {
            break;
        }
        // Once settled behind the lead, the case has said what it can.
        let done = harness.read_drive(|d| {
            d.hazard_deadline.is_none()
                && d.trip
                    .traffic_context()
                    .is_some_and(|c| c.closing_mph < 0.5 && c.gap_mi > 0.0 && c.gap_seconds() < 8.0)
                && d.truck().speed_mph() > 0.5
        });
        let braking_case = matches!(meet, Meet::Braking { .. });
        if done && (!braking_case || braking_started.is_some_and(|at| real_s > at + 20.0)) {
            break;
        }
        if harness.read_drive(|d| d.truck().speed_mph() < 0.5) && hazard_at.is_some() {
            frames(&mut harness, 120, DT);
            break;
        }
    }
    let lines = spoken(&harness);
    let game_s = harness.read_drive(|d| d.trip.game_minutes * 60.0) - game_s0;
    Outcome {
        collisions: lines.iter().filter(|l| l.contains("Collision")).count(),
        hazards: lines.iter().filter(|l| l.contains("Brake!")).count(),
        real_s,
        game_s,
        min_same_lane_gap_mi,
        overtook_in_other_lane,
        call_to_hazard_s: first_call.zip(hazard_at).map(|(a, b)| b - a),
        lines,
    }
}

fn cases() -> Vec<(&'static str, Meet)> {
    vec![
        (
            "slow 26",
            Meet::Slow {
                mph: 26.0,
                gap_mi: 2.0,
            },
        ),
        (
            "slow 45",
            Meet::Slow {
                mph: 45.0,
                gap_mi: 2.0,
            },
        ),
        ("stopped", Meet::Stopped { gap_mi: 2.0 }),
        (
            "cut-in",
            Meet::CutIn {
                under_mph: 15.0,
                gap_mi: 0.08,
            },
        ),
        (
            "braking lead",
            Meet::Braking {
                mph: 55.0,
                to_mph: 20.0,
            },
        ),
        (
            "passable",
            Meet::Passable {
                mph: 45.0,
                gap_mi: 2.0,
            },
        ),
        (
            "merging",
            Meet::Merging {
                mph: 40.0,
                gap_mi: 0.1,
            },
        ),
    ]
}

/// The whole table, printed. `cargo test -p freight-fate --test it
/// traffic_pacing_table -- --ignored --nocapture`.
#[test]
#[ignore = "bench table: prints every case at every pacing"]
fn traffic_pacing_table() {
    for (label, meet) in cases() {
        if std::env::var("BENCH_CASE").is_ok_and(|case| case != label) {
            continue;
        }
        for grade in [0.0, 3.2] {
            for loaded in [true, false] {
                for scale in [1.0, 10.0, 20.0] {
                    let out = run(&format!("Bench {label}"), meet, scale, grade, loaded);
                    println!(
                        "{label:>13} grade {grade:>3.1} {:>6} x{scale:>4.0}: collisions {} brake calls {} real {:>6.1}s game {:>7.1}s call->brake {}",
                        if loaded { "loaded" } else { "empty" },
                        out.collisions,
                        out.hazards,
                        out.real_s,
                        out.game_s,
                        out.call_to_hazard_s
                            .map_or("-".to_string(), |s| format!("{s:.1}s")),
                    );
                    if out.collisions > 0 || std::env::var("BENCH_LINES").is_ok() {
                        for line in &out.lines {
                            println!("      {line}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn at_twenty_times_cruise_settles_behind_a_slow_semi_on_a_climb_without_a_brake_call() {
    // The Silverthorne case: a loaded truck on a 3.2 percent climb meets a
    // semi doing 26 with no lane open. At real time cruise eases in behind
    // it without a word of alarm; at twenty times it must do the same.
    for scale in [1.0, 20.0] {
        let out = run(
            "Pacing Slow Semi",
            Meet::Slow {
                mph: 26.0,
                gap_mi: 2.0,
            },
            scale,
            3.2,
            true,
        );
        let transcript = out.lines.join("\n");
        assert_eq!(out.collisions, 0, "x{scale}:\n{transcript}");
        assert_eq!(out.hazards, 0, "x{scale}:\n{transcript}");
    }
}

#[test]
fn at_ten_times_a_stopped_queue_is_met_without_a_brake_call() {
    let out = run(
        "Pacing Stopped",
        Meet::Stopped { gap_mi: 2.0 },
        10.0,
        0.0,
        false,
    );
    let transcript = out.lines.join("\n");
    assert_eq!(out.collisions, 0, "{transcript}");
    assert_eq!(out.hazards, 0, "{transcript}");
}

#[test]
fn a_slow_vehicle_lane_keeping_will_pass_does_not_hold_the_clock() {
    // This approach used to stay at pace even without the hazard call that
    // would have started the move. Cruise drove through the back of the lead.
    for (mph, gap_mi) in [(45.0, 2.0), (66.0, 0.42)] {
        let out = run(
            "Pacing Passable",
            Meet::Passable { mph, gap_mi },
            20.0,
            0.0,
            true,
        );
        let transcript = out.lines.join("\n");
        assert_eq!(out.collisions, 0, "{transcript}");
        assert!(
            out.overtook_in_other_lane && out.min_same_lane_gap_mi > 0.0,
            "the truck did not clear the original lane before overtaking: {out:?}"
        );
        assert!(
            out.game_s / out.real_s > 15.0,
            "the clock was held for a vehicle the truck passed: {:.0} game s in {:.0} real s\n{transcript}",
            out.game_s,
            out.real_s
        );
    }
}

#[test]
fn at_twenty_times_cruise_follows_when_there_is_no_passing_lane() {
    let out = run(
        "Pacing Follow",
        Meet::Slow {
            mph: 66.0,
            gap_mi: 0.42,
        },
        20.0,
        0.0,
        true,
    );
    assert_eq!(out.collisions, 0, "{out:?}");
    assert!(
        !out.overtook_in_other_lane
            && out.min_same_lane_gap_mi > 0.0
            && out.min_same_lane_gap_mi < 0.15,
        "the truck did not close and settle without touching the lead: {out:?}"
    );
}
