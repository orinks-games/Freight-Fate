//! Trains along the road (`ff_core::sim::trains`): the rules that keep a
//! train fair, against a hand-made `RouteRail`, with a simple driver that
//! brakes for the stop line the way the assists do.

use ff_core::sim::trains::route::{
    Horn, LineFacts, RouteBeside, RouteCrossing, RouteRail, RouteSeparation, SideCrossing, Traffic,
    Warning,
};
use ff_core::sim::trains::scene::SourceKind;
use ff_core::sim::trains::schedule;
use ff_core::sim::trains::signal::CrossingSignal;
use ff_core::sim::trains::sim::{RailEvent, RailInput, RailSim};

const FT: f64 = 5_280.0;
const FPS: f64 = 5_280.0 / 3_600.0;
const DT: f64 = 0.05;

fn busy_line() -> LineFacts {
    LineFacts {
        segment: "test:main".into(),
        traffic: Traffic::Freight,
        tracks: 2,
        // Enough trains that the chance sits at its cap.
        trains_day: 200.0,
        trains_night: 200.0,
        speed_mph: 50.0,
        ..Default::default()
    }
}

fn crossing(at_mi: f64, id: &str, warning: Warning, horn: Horn) -> RouteCrossing {
    RouteCrossing {
        at_mi,
        id: id.into(),
        warning,
        horn,
        line: busy_line(),
        angle_deg: 90.0,
        devices: Vec::new(),
    }
}

fn gated(at_mi: f64) -> RouteRail {
    RouteRail {
        crossings: vec![crossing(at_mi, "test:gated", Warning::Gates, Horn::Sounded)],
        ..Default::default()
    }
}

/// One drive: the truck cruises at `cruise_mph`, brakes to the stop line
/// while the simulation holds it, and pulls away when released.
struct Drive {
    sim: RailSim,
    pos_mi: f64,
    mph: f64,
    cruise_mph: f64,
    t: f64,
    enforcement_near: bool,
    vehicle_ahead_mi: Option<f64>,
    hour: f64,
    log: Vec<(f64, RailEvent)>,
    signal_log: Vec<(f64, CrossingSignal)>,
    stopped_at_mi: Option<f64>,
    drive_through: bool,
    /// Road seconds per real second: the time compression.
    scale: f64,
}

impl Drive {
    fn new(rail: RouteRail, seed: i64, cruise_mph: f64) -> Self {
        Drive {
            sim: RailSim::new(rail, seed),
            pos_mi: 0.0,
            mph: cruise_mph,
            cruise_mph,
            t: 0.0,
            enforcement_near: false,
            vehicle_ahead_mi: None,
            hour: 12.0,
            log: Vec::new(),
            signal_log: Vec::new(),
            stopped_at_mi: None,
            drive_through: false,
            scale: 1.0,
        }
    }

    fn step(&mut self) {
        let v = self.mph * FPS;
        let accel = match self.sim.stop_at_mi() {
            Some(stop) if !self.drive_through => {
                let d = (stop - self.pos_mi) * FT;
                if d <= 0.5 || v < 0.3 {
                    -v / DT
                } else {
                    let need = v * v / (2.0 * d);
                    if need > 2.5 {
                        -need
                    } else {
                        0.0
                    }
                }
            }
            _ if self.mph < self.cruise_mph => 2.0,
            _ => 0.0,
        };
        let v_next = (v + accel * DT).max(0.0);
        self.pos_mi += (v + v_next) / 2.0 * DT * self.scale / FT;
        self.mph = v_next / FPS;
        if self.mph < 0.5 && self.sim.holding() && self.stopped_at_mi.is_none() {
            self.stopped_at_mi = Some(self.pos_mi);
        }
        let input = RailInput {
            real_dt: DT,
            road_dt: DT * self.scale,
            position_mi: self.pos_mi,
            speed_mph: self.mph,
            hour: self.hour,
            enforcement_near: self.enforcement_near,
            vehicle_ahead_mi: self.vehicle_ahead_mi,
            truck_length_ft: 72.0,
        };
        let events = self.sim.tick(&input).to_vec();
        for e in events {
            if let RailEvent::Signal { to, .. } = e {
                self.signal_log
                    .push((self.t, CrossingSignal::from_name(to).unwrap()));
            }
            self.log.push((self.t, e));
        }
        self.t += DT;
    }

    fn run_to(&mut self, mile: f64, max_s: f64) {
        while self.pos_mi < mile && self.t < max_s {
            self.step();
        }
    }

    fn first(&self, want: fn(&RailEvent) -> bool) -> Option<f64> {
        self.log.iter().find(|(_, e)| want(e)).map(|(t, _)| *t)
    }
}

fn seeds_that_stop(rail: &RouteRail, mph: f64, n: i64) -> Vec<i64> {
    (0..n)
        .filter(|&seed| {
            let mut d = Drive::new(rail.clone(), seed, mph);
            let at = rail.crossings[0].at_mi;
            d.run_to(at - 0.02, 400.0);
            d.first(|e| matches!(e, RailEvent::MustStop { .. }))
                .is_some()
        })
        .collect()
}

#[test]
fn a_gated_crossing_stops_the_truck_with_room_and_lets_it_go() {
    let rail = gated(1.5);
    let seeds = seeds_that_stop(&rail, 55.0, 200);
    assert!(!seeds.is_empty(), "some seed commits a train");
    for &seed in seeds.iter().take(12) {
        let mut d = Drive::new(rail.clone(), seed, 55.0);
        d.run_to(2.0, 400.0);
        let must = d
            .first(|e| matches!(e, RailEvent::MustStop { .. }))
            .unwrap();
        let halted = d
            .first(|e| matches!(e, RailEvent::Halted { .. }))
            .expect("the truck stops");
        let released = d
            .first(|e| matches!(e, RailEvent::Released { .. }))
            .expect("the crossing clears");
        assert!(d
            .first(|e| matches!(e, RailEvent::RanSignal { .. }))
            .is_none());
        assert!(d
            .first(|e| matches!(e, RailEvent::Collision { .. }))
            .is_none());
        assert!(halted > must);
        let wait = released - halted;
        assert!(
            (schedule::STOP_MIN_S - 1.0..=schedule::STOP_MAX_S + 1.0).contains(&wait),
            "seed {seed}: waited {wait:.1} s"
        );
        let short_ft = (1.5 - d.stopped_at_mi.unwrap()) * FT;
        assert!(
            (15.0..=50.0).contains(&short_ft),
            "seed {seed}: stopped {short_ft:.1} ft short"
        );
        assert!(d.pos_mi >= 2.0, "seed {seed}: pulled away");
    }
}

#[test]
fn the_bell_rings_twenty_seconds_before_the_train() {
    let rail = gated(1.5);
    for seed in seeds_that_stop(&rail, 55.0, 300) {
        let mut d = Drive::new(rail.clone(), seed, 55.0);
        d.run_to(2.0, 400.0);
        let warning = d
            .signal_log
            .iter()
            .find(|(_, s)| *s == CrossingSignal::Warning);
        let occupied = d
            .signal_log
            .iter()
            .find(|(_, s)| *s == CrossingSignal::Occupied);
        if let (Some((w, _)), Some((o, _))) = (warning, occupied) {
            assert!(o - w >= 20.0, "seed {seed}: {:.1} s of warning", o - w);
        } else {
            // Drawn already across: the signal went straight to occupied
            // before the truck reached the crossing.
            assert!(occupied.is_some(), "seed {seed}: {:?}", d.signal_log);
        }
    }
}

#[test]
fn a_truck_too_close_to_stop_is_never_stopped() {
    let rail = gated(0.04);
    for seed in 0..400 {
        let mut d = Drive::new(rail.clone(), seed, 60.0);
        d.run_to(0.2, 30.0);
        assert!(
            d.first(|e| matches!(e, RailEvent::MustStop { .. }))
                .is_none(),
            "seed {seed}"
        );
        assert!(d
            .first(|e| matches!(e, RailEvent::Collision { .. }))
            .is_none());
    }
}

#[test]
fn the_chance_never_passes_twelve_in_a_hundred() {
    let rail = gated(1.0);
    let n = 1500;
    let stops = seeds_that_stop(&rail, 55.0, n).len() as f64;
    let share = stops / n as f64;
    assert!(share <= 0.12 + 0.025, "{share}");
    assert!(
        share >= 0.12 - 0.04,
        "{share}: the cap is reached on a busy line"
    );

    let mut quiet = rail.clone();
    quiet.crossings[0].line.trains_day = 1.0;
    quiet.crossings[0].line.trains_night = 0.0;
    let expected = schedule::active_chance(&quiet.crossings[0].line, 12.0);
    assert!(expected < 0.01, "{expected}");
}

#[test]
fn two_stops_are_ten_minutes_apart() {
    let mut rail = gated(1.0);
    for k in 1..12 {
        rail.crossings.push(crossing(
            1.0 + f64::from(k) * 0.6,
            &format!("test:{k}"),
            Warning::Gates,
            Horn::Sounded,
        ));
    }
    for seed in 0..80 {
        let mut d = Drive::new(rail.clone(), seed, 50.0);
        d.run_to(9.0, 2000.0);
        let stops: Vec<f64> = d
            .log
            .iter()
            .filter(|(_, e)| matches!(e, RailEvent::MustStop { .. }))
            .map(|(t, _)| *t)
            .collect();
        for w in stops.windows(2) {
            assert!(
                w[1] - w[0] >= schedule::STOP_SPACING_S,
                "seed {seed}: {stops:?}"
            );
        }
    }
}

#[test]
fn no_stop_near_a_booth_a_scale_or_with_a_vehicle_in_between() {
    let rail = gated(1.5);
    let seeds = seeds_that_stop(&rail, 55.0, 200);
    for &seed in &seeds {
        let mut d = Drive::new(rail.clone(), seed, 55.0);
        d.enforcement_near = true;
        d.run_to(2.0, 400.0);
        assert!(d
            .first(|e| matches!(e, RailEvent::MustStop { .. }))
            .is_none());

        let mut d = Drive::new(rail.clone(), seed, 55.0);
        d.vehicle_ahead_mi = Some(1.45);
        d.run_to(2.0, 400.0);
        assert!(d
            .first(|e| matches!(e, RailEvent::MustStop { .. }))
            .is_none());
    }
}

#[test]
fn a_train_that_waits_for_the_truck_crosses_after_it() {
    // With a vehicle in between, the draw that would have stopped the truck
    // runs a train behind it: heard, never blocking.
    let rail = gated(1.5);
    let seed = seeds_that_stop(&rail, 55.0, 200)[0];
    let mut d = Drive::new(rail, seed, 55.0);
    d.vehicle_ahead_mi = Some(1.45);
    d.run_to(1.6, 400.0);
    let passed_at = d.t;
    while d.t < passed_at + 60.0 {
        d.step();
    }
    let occupied = d
        .signal_log
        .iter()
        .find(|(_, s)| *s == CrossingSignal::Occupied);
    assert!(
        occupied.is_some_and(|(t, _)| *t > passed_at),
        "{:?}",
        d.signal_log
    );
}

#[test]
fn bridges_and_tracks_beside_the_road_never_stop_the_truck() {
    let line = busy_line();
    let rail = RouteRail {
        separations: vec![
            RouteSeparation {
                at_mi: 1.0,
                id: "test:over".into(),
                rail_over: true,
                line: line.clone(),
                angle_deg: 80.0,
            },
            RouteSeparation {
                at_mi: 3.0,
                id: "test:under".into(),
                rail_over: false,
                line: line.clone(),
                angle_deg: 90.0,
            },
        ],
        beside: vec![RouteBeside {
            from_mi: 4.0,
            to_mi: 9.0,
            left: false,
            offset_ft: 150.0,
            line,
            side_crossings: vec![
                SideCrossing {
                    at_mi: 5.0,
                    warning: Warning::Gates,
                    horn: Horn::Sounded,
                },
                SideCrossing {
                    at_mi: 7.5,
                    warning: Warning::Passive,
                    horn: Horn::Sounded,
                },
            ],
        }],
        ..Default::default()
    };
    let mut heard_beside = 0;
    let mut heard_below = 0;
    let mut horns = 0;
    for seed in 0..60 {
        let mut d = Drive::new(rail.clone(), seed, 60.0);
        while d.pos_mi < 9.5 && d.t < 1000.0 {
            d.step();
            assert!(d.sim.stop_at_mi().is_none());
            for s in &d.sim.scene.sources {
                if s.kind == SourceKind::Cars && s.place.right_ft > 100.0 {
                    heard_beside += 1;
                }
                if s.kind == SourceKind::Cars && s.place.up_ft < 0.0 {
                    heard_below += 1;
                }
                if s.kind == SourceKind::Horn {
                    horns += 1;
                }
            }
        }
        assert!(d.log.iter().all(|(_, e)| !matches!(
            e,
            RailEvent::MustStop { .. } | RailEvent::RanSignal { .. } | RailEvent::Collision { .. }
        )));
    }
    assert!(heard_beside > 0 && heard_below > 0 && horns > 0);
}

#[test]
fn driving_through_an_active_crossing_draws_the_citation() {
    let rail = gated(1.5);
    let seed = seeds_that_stop(&rail, 55.0, 200)[0];
    let mut d = Drive::new(rail, seed, 55.0);
    d.drive_through = true;
    d.run_to(1.6, 400.0);
    assert!(d
        .first(|e| matches!(e, RailEvent::RanSignal { .. }))
        .is_some());
}

#[test]
fn a_passive_crossing_has_the_horn_and_no_bell() {
    let rail = RouteRail {
        crossings: vec![crossing(
            1.5,
            "test:passive",
            Warning::Passive,
            Horn::Sounded,
        )],
        ..Default::default()
    };
    let (mut bell, mut horn) = (false, false);
    for seed in seeds_that_stop(&rail, 45.0, 300) {
        let mut d = Drive::new(rail.clone(), seed, 45.0);
        while d.t < 250.0 {
            d.step();
            for s in &d.sim.scene.sources {
                bell |= s.kind == SourceKind::CrossingBell;
                horn |= s.kind == SourceKind::Horn;
            }
        }
    }
    assert!(!bell && horn);
}

#[test]
fn the_same_seed_draws_the_same_trains() {
    let rail = gated(1.5);
    let run = |seed, hour| {
        let mut d = Drive::new(rail.clone(), seed, 55.0);
        d.hour = hour;
        d.run_to(2.0, 400.0);
        d.log
            .iter()
            .map(|(t, e)| format!("{t:.2} {e:?}"))
            .collect::<Vec<_>>()
    };
    for seed in 0..20 {
        assert_eq!(run(seed, 12.0), run(seed, 12.0));
    }
    let differ = (0..60).any(|seed| run(seed, 12.0) != run(seed, 13.0));
    assert!(differ, "the hour moves the draw");
}

#[test]
fn placing_the_truck_idles_every_crossing() {
    let rail = gated(1.5);
    let seed = seeds_that_stop(&rail, 55.0, 200)[0];
    let mut d = Drive::new(rail, seed, 55.0);
    while d.sim.stop_at_mi().is_none() && d.t < 200.0 {
        d.step();
    }
    assert!(d.sim.holding());
    d.sim.place(1.45, 0.0);
    assert!(!d.sim.holding());
    assert!(d.sim.trains.is_empty());
    assert!(d
        .sim
        .crossings
        .iter()
        .all(|c| c.signal == CrossingSignal::Idle));
    // And the crossing a quarter mile on is not drawn again.
    let mut d2 = Drive {
        pos_mi: 1.45,
        mph: 0.0,
        ..Drive::new(gated(1.5), seed, 55.0)
    };
    d2.sim.place(1.45, 0.0);
    d2.run_to(1.6, 100.0);
    assert!(d2
        .first(|e| matches!(e, RailEvent::MustStop { .. }))
        .is_none());
}

#[test]
fn a_tick_with_a_train_in_hearing_is_cheap() {
    let rail = gated(1.5);
    let seed = seeds_that_stop(&rail, 55.0, 200)[0];
    let mut d = Drive::new(rail, seed, 55.0);
    while d.sim.trains.is_empty() {
        d.step();
    }
    let start = std::time::Instant::now();
    let mut n = 0;
    while n < 2000 {
        d.step();
        n += 1;
    }
    let per_ms = start.elapsed().as_secs_f64() * 1000.0 / f64::from(n);
    eprintln!("train tick: {per_ms:.4} ms");
    // Debug builds are slow; the release figure is in the report.
    assert!(per_ms < 1.0, "{per_ms} ms a tick");
}

#[test]
fn the_scene_keeps_its_limits_and_names_each_owner() {
    use ff_core::sim::trains::scene::{MAX_EVENTS_PER_STEP, MAX_SOURCES};
    let rail = gated(1.5);
    for seed in seeds_that_stop(&rail, 55.0, 200).into_iter().take(6) {
        let mut d = Drive::new(rail.clone(), seed, 55.0);
        let mut gate_down = 0;
        let mut clacks = 0;
        let mut tires = 0;
        while d.pos_mi < 2.0 && d.t < 400.0 {
            d.step();
            let scene = &d.sim.scene;
            assert!(scene.sources.len() <= MAX_SOURCES);
            for s in &scene.sources {
                assert!(s.place.distance_ft() <= s.kind.hearing_ft() + 1e-6);
                assert!(
                    scene.train(s.owner).is_some() || scene.crossing(s.owner).is_some(),
                    "{s:?}"
                );
            }
            let events = d.sim.scene.take_events();
            assert!(events.len() <= MAX_EVENTS_PER_STEP);
            for e in events {
                use ff_core::sim::trains::scene::EventKind::*;
                match e.kind {
                    GateDown => gate_down += 1,
                    Clack => clacks += 1,
                    TireRail => tires += 1,
                    _ => {}
                }
            }
        }
        assert!(gate_down <= 1, "seed {seed}");
        assert!(clacks > 10, "seed {seed}: {clacks} clacks");
        assert_eq!(tires, 5, "seed {seed}: five axle groups over the rails");
    }
}

/// A signal that comes on with the cab already over the crossing never
/// calls a stop and never cites the truck for running it.
#[test]
fn a_signal_that_comes_on_over_the_truck_is_not_run() {
    let mut drive = Drive::new(gated(1.0), 1, 0.0);
    drive.mph = 0.0;
    drive.pos_mi = 1.0 + 20.0 / FT;
    drive.sim.place(drive.pos_mi, 0.0);
    drive.sim.force_signal(0, CrossingSignal::Warning);
    for _ in 0..200 {
        drive.step();
    }
    assert!(
        !drive
            .log
            .iter()
            .any(|(_, e)| matches!(e, RailEvent::MustStop { .. } | RailEvent::RanSignal { .. })),
        "{:?}",
        drive.log
    );
}

/// A truck staged or resumed inside a bridge's reach still meets its draw:
/// a bridge never stops the truck, so the draw is fair that close.
#[test]
fn a_start_near_a_bridge_still_draws_it() {
    let rail = RouteRail {
        separations: vec![RouteSeparation {
            at_mi: 0.3,
            id: "test:over".into(),
            rail_over: true,
            line: busy_line(),
            angle_deg: 90.0,
        }],
        ..Default::default()
    };
    let mut d = Drive::new(rail, 1, 35.0);
    d.sim.place(0.0, 35.0);
    d.sim.force_draw = true;
    d.step();
    assert!(!d.sim.trains.is_empty(), "the bridge drew no train");
}

/// Under time compression a train at a bridge meets the truck there, as it
/// does on the real clock: the draw's offset is road time.
#[test]
fn a_bridge_train_meets_the_truck_under_compression() {
    for seed in 0..20 {
        let rail = RouteRail {
            separations: vec![RouteSeparation {
                at_mi: 2.0,
                id: "test:under".into(),
                rail_over: false,
                line: busy_line(),
                angle_deg: 90.0,
            }],
            ..Default::default()
        };
        let mut d = Drive::new(rail, seed, 55.0);
        d.scale = 10.0;
        d.sim.force_draw = true;
        d.run_to(2.0, 100.0);
        let gap = d
            .sim
            .trains
            .iter()
            .map(|t| t.distance_ft(d.pos_mi))
            .fold(f64::INFINITY, f64::min);
        assert!(gap < 2_000.0, "seed {seed}: the train is {gap:.0} ft off");
    }
}

/// A truck parked with its trailer over the rails, and a train put on the
/// crossing on the road clock, as a train drawn "behind" is.
fn on_the_rails(scale: f64) -> Drive {
    let mut d = Drive::new(gated(1.0), 1, 0.0);
    d.scale = scale;
    d.mph = 0.0;
    d.pos_mi = 1.0 + 20.0 / FT;
    d.sim.place(d.pos_mi, 0.0);
    let plan = schedule::Plan {
        consist: ff_core::sim::trains::train::Consist::Unit,
        speed_mph: 50.0,
        length_ft: 4_000.0,
        arrive_s: 8.0,
        clear_s: 0.0,
        wait_s: 0.0,
    };
    d.sim.place_crossing_train(0, plan, false, 1.0);
    for _ in 0..(180.0 / DT) as usize {
        d.step();
    }
    d
}

#[test]
fn a_truck_on_the_rails_is_told_to_clear_and_warned_twenty_seconds() {
    for scale in [1.0, 10.0] {
        let d = on_the_rails(scale);
        let on = d
            .signal_log
            .iter()
            .find(|(_, s)| *s != CrossingSignal::Idle)
            .map(|(t, _)| *t)
            .expect("the signal came on");
        let told = d
            .first(|e| matches!(e, RailEvent::ClearTheCrossing { .. }))
            .expect("the cab was told to clear the crossing");
        let hit = d
            .first(|e| matches!(e, RailEvent::Collision { .. }))
            .expect("a truck left on the rails is hit");
        assert!(
            told <= on + 0.1,
            "scale {scale}: told at {told}, signal at {on}"
        );
        assert!(
            hit - on >= 20.0 - 1e-6,
            "scale {scale}: hit {:.1} s after the signal came on",
            hit - on
        );
        let hits = d
            .log
            .iter()
            .filter(|(_, e)| matches!(e, RailEvent::Collision { .. }))
            .count();
        assert_eq!(hits, 1);
    }
}

/// A driver who ignores "Train at the crossing." and holds 55 mph through a
/// gated crossing a mile up: the call was the warning, so a train on the
/// crossing as the truck crosses hits it, and the cab is never told to clear
/// a crossing it ran (reviewer's run, 2026-12-30).
#[test]
fn a_truck_that_runs_the_call_meets_the_train() {
    let (mut called, mut ran, mut hit, mut cleared) = (0, 0, 0, 0);
    for seed in 0..2_000 {
        let mut d = Drive::new(gated(1.0), seed, 55.0);
        d.drive_through = true;
        d.run_to(1.0 + 200.0 / FT, 200.0);
        let has = |want: fn(&RailEvent) -> bool| d.first(want).is_some();
        let told = has(|e| matches!(e, RailEvent::MustStop { .. }));
        called += usize::from(told);
        ran += usize::from(has(|e| matches!(e, RailEvent::RanSignal { .. })));
        cleared += usize::from(has(|e| matches!(e, RailEvent::ClearTheCrossing { .. })));
        if has(|e| matches!(e, RailEvent::Collision { .. })) {
            assert!(told, "seed {seed}: hit with no call");
            assert!(
                !has(|e| matches!(e, RailEvent::RanSignal { .. })),
                "seed {seed}: hit and cited"
            );
            hit += 1;
        }
    }
    eprintln!("2,000 seeds: {called} called, {ran} ran, {hit} hit, {cleared} told to clear");
    assert!(called > 0, "no seed drew a train");
    assert_eq!(
        ran + hit,
        called,
        "every called truck was cited or hit, never both"
    );
    assert_eq!(
        cleared, 0,
        "a truck that ran the signal is never told to clear it"
    );
    assert!(hit > 0, "a truck that ran the call never met the train");
}

/// The train already on the crossing, the truck 300 ft short at 40 mph and
/// never braking: the call and the hit, no citation, and no "clear the
/// crossing".
#[test]
fn a_truck_driven_into_a_train_on_the_crossing_is_hit() {
    let mut d = Drive::new(gated(1.0), 1, 40.0);
    d.drive_through = true;
    d.pos_mi = 1.0 - 300.0 / FT;
    d.sim.place(d.pos_mi, 40.0);
    let plan = schedule::Plan {
        consist: ff_core::sim::trains::train::Consist::Unit,
        speed_mph: 50.0,
        length_ft: 6_000.0,
        arrive_s: 0.0,
        clear_s: 0.0,
        wait_s: 0.0,
    };
    d.sim.place_crossing_train(0, plan, false, 1.0);
    d.run_to(1.0 + 200.0 / FT, 60.0);
    let order: Vec<&str> = d
        .log
        .iter()
        .filter_map(|(_, e)| match e {
            RailEvent::MustStop { .. } => Some("call"),
            RailEvent::RanSignal { .. } => Some("ran"),
            RailEvent::ClearTheCrossing { .. } => Some("clear"),
            RailEvent::Collision { .. } => Some("hit"),
            _ => None,
        })
        .collect();
    assert_eq!(order, ["call", "hit"]);
}

/// The frame cost on a real route: US-30 Columbus to Grand Island, beside
/// the Union Pacific main with its side crossings, at 60 mph under ten
/// times compression, a train drawn on every stretch. Prints the mean and
/// the worst tick with a train in hearing; the release figure is the one
/// the budget (0.1 ms) is about.
#[test]
fn a_tick_on_us_30_beside_the_main_is_cheap() {
    use ff_core::data::world::get_world;
    use ff_core::sim::trip::{Trip, TripOptions};
    use ff_core::sim::vehicle::TruckState;
    use ff_core::sim::weather::WeatherSystem;

    let route = get_world()
        .supported_route("columbus_ne_us", "grand_island_ne_us", None)
        .ok()
        .flatten()
        .expect("US-30 Columbus to Grand Island");
    let trip = Trip::new(
        route,
        TruckState::default(),
        WeatherSystem::new("heartland", Some(1), None, None, true),
        TripOptions {
            seed: Some(7),
            ..Default::default()
        },
    );
    let mut sim = trip.trains.sim.clone();
    assert!(
        !sim.rail.beside.is_empty(),
        "the route carries its railways"
    );
    let (mut pos, mut total, mut worst, mut n) = (4.0, 0.0f64, 0.0f64, 0u32);
    while pos < 40.0 {
        sim.force_draw = true;
        let input = RailInput {
            real_dt: DT,
            road_dt: DT * 10.0,
            position_mi: pos,
            speed_mph: 60.0,
            hour: 12.0,
            enforcement_near: false,
            vehicle_ahead_mi: None,
            truck_length_ft: 72.0,
        };
        let start = std::time::Instant::now();
        sim.tick(&input);
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        if !sim.scene.sources.is_empty() {
            total += ms;
            worst = worst.max(ms);
            n += 1;
        }
        pos += 60.0 * 10.0 * DT / 3600.0;
    }
    assert!(n > 0, "no train was ever in hearing");
    let mean = total / f64::from(n);
    eprintln!(
        "US-30 tick with a train in hearing: mean {mean:.4} ms, worst {worst:.4} ms, {n} ticks"
    );
    assert!(mean < 1.0, "{mean} ms a tick");
}

/// The consists drawn beside each stretch of a real route, one forced draw
/// per seed: (stretch's passenger figure, passenger trains, trains).
fn drawn_beside(origin: &str, destination: &str, seeds: i64) -> Vec<(Option<f64>, usize, usize)> {
    use ff_core::data::world::get_world;
    use ff_core::sim::trains::train::Consist;
    use ff_core::sim::trip::{Trip, TripOptions};
    use ff_core::sim::vehicle::TruckState;
    use ff_core::sim::weather::WeatherSystem;

    let route = get_world()
        .supported_route(origin, destination, None)
        .ok()
        .flatten()
        .unwrap_or_else(|| panic!("{origin} to {destination}"));
    let trip = Trip::new(
        route,
        TruckState::default(),
        WeatherSystem::new("heartland", Some(1), None, None, true),
        TripOptions::default(),
    );
    let beside = trip.trains.sim.rail.beside.clone();
    assert!(
        !beside.is_empty(),
        "{origin} to {destination} runs beside no railway"
    );
    beside
        .iter()
        .map(|b| {
            let (mut passenger, mut trains) = (0, 0);
            for seed in 0..seeds {
                let rail = RouteRail {
                    beside: vec![b.clone()],
                    ..Default::default()
                };
                let mut sim = RailSim::new(rail, seed);
                sim.force_draw = true;
                let input = RailInput {
                    real_dt: DT,
                    road_dt: DT,
                    position_mi: b.from_mi + 0.01,
                    speed_mph: 55.0,
                    hour: 12.0,
                    enforcement_near: false,
                    vehicle_ahead_mi: None,
                    truck_length_ft: 72.0,
                };
                sim.tick(&input);
                trains += sim.trains.len();
                passenger += sim
                    .trains
                    .iter()
                    .filter(|t| t.consist == Consist::Passenger)
                    .count();
            }
            (b.line.passenger_per_day, passenger, trains)
        })
        .collect()
}

/// I-95 from Newark beside the Northeast Corridor, where FRA's inventory
/// reads 173 passenger trains a day and more: nearly every train there is a
/// passenger train. A stretch of the same road with no figure, and the
/// Nebraska branch lines and main beside US-30, never draw one.
#[test]
fn passenger_trains_run_where_the_inventory_counts_them() {
    let corridor = drawn_beside("newark_nj_us", "philadelphia_pa_us", 100);
    let counted: Vec<_> = corridor
        .iter()
        .filter(|(p, _, _)| p.is_some_and(|p| p >= 100.0))
        .collect();
    assert!(
        !counted.is_empty(),
        "no Corridor stretch carries its count: {corridor:?}"
    );
    for (p, passenger, trains) in &counted {
        assert!(*trains > 0, "no train drawn beside the Corridor");
        assert!(
            *passenger * 100 >= *trains * 95,
            "{passenger} of {trains} passenger beside a line reading {p:?}"
        );
    }
    for (p, passenger, _) in corridor.iter().filter(|(p, _, _)| p.is_none()) {
        assert_eq!(
            *passenger, 0,
            "a stretch with no figure ({p:?}) drew a passenger train"
        );
    }
    for (p, passenger, trains) in drawn_beside("columbus_ne_us", "grand_island_ne_us", 100) {
        assert!(trains > 0);
        assert_eq!(
            passenger, 0,
            "Nebraska drew a passenger train (figure {p:?})"
        );
    }
}

/// Told to stop, the truck enters, stops on the rails, then drives on before
/// the train comes: nothing at the entry, one citation once it clears.
#[test]
fn a_truck_that_runs_and_stops_on_the_rails_is_cited_when_it_clears() {
    let mut d = Drive::new(gated(1.0), 1, 30.0);
    d.drive_through = true;
    d.pos_mi = 1.0 - 600.0 / FT;
    d.sim.place(d.pos_mi, 30.0);
    let plan = schedule::Plan {
        consist: ff_core::sim::trains::train::Consist::Unit,
        speed_mph: 40.0,
        length_ft: 4_000.0,
        arrive_s: 90.0,
        clear_s: 0.0,
        wait_s: 0.0,
    };
    d.sim.place_crossing_train(0, plan, true, 1.0);
    d.sim.force_signal(0, CrossingSignal::Warning);
    d.run_to(1.0 + 10.0 / FT, 60.0);
    let ran = |d: &Drive| {
        d.log
            .iter()
            .filter(|(_, e)| matches!(e, RailEvent::RanSignal { .. }))
            .count()
    };
    assert!(d
        .first(|e| matches!(e, RailEvent::MustStop { .. }))
        .is_some());
    assert_eq!(ran(&d), 0, "cited on entering");
    // Stopped on the rails for ten seconds.
    d.cruise_mph = 0.0;
    d.mph = 0.0;
    for _ in 0..(10.0 / DT) as usize {
        d.step();
    }
    assert_eq!(ran(&d), 0, "cited while stopped on the rails");
    assert_eq!(d.sim.status(d.pos_mi).activation, "ran the signal");
    d.cruise_mph = 20.0;
    d.run_to(1.0 + 200.0 / FT, 200.0);
    assert_eq!(ran(&d), 1, "one citation once clear");
    assert!(d
        .first(|e| matches!(e, RailEvent::Collision { .. }))
        .is_none());
}
