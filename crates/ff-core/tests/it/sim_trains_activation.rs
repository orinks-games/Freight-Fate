//! Each train is its own activation (design rules, 2026-12-30): a truck
//! that runs one train's signal meets the next train afresh, is cited at
//! most once a train, when it is off the rails or the signal goes off, and
//! is never hit without a call for that train. A driver that can stop and
//! reverse, against one gated crossing on a line with no drawn trains, so
//! every train is one the test placed.

use ff_core::pyrandom::PyRandom;
use ff_core::sim::trains::route::{Horn, LineFacts, RouteCrossing, RouteRail, Traffic, Warning};
use ff_core::sim::trains::schedule::Plan;
use ff_core::sim::trains::signal::{Activation, CrossingSignal};
use ff_core::sim::trains::sim::{RailEvent, RailInput, RailSim};
use ff_core::sim::trains::train::Consist;

const FT: f64 = 5_280.0;
const FPS: f64 = 5_280.0 / 3_600.0;
const DT: f64 = 0.05;
const AT: f64 = 1.0;
const TRUCK_FT: f64 = 72.0;

fn quiet_crossing() -> RouteRail {
    RouteRail {
        crossings: vec![RouteCrossing {
            at_mi: AT,
            id: "test:gated".into(),
            warning: Warning::Gates,
            horn: Horn::Sounded,
            line: LineFacts {
                segment: "test:quiet".into(),
                traffic: Traffic::Freight,
                tracks: 1,
                trains_day: 0.0,
                trains_night: 0.0,
                speed_mph: 40.0,
                ..Default::default()
            },
            angle_deg: 90.0,
            devices: Vec::new(),
        }],
        ..Default::default()
    }
}

/// The truck at `pos_mi`, moving at `fps` feet a second (negative backs it).
struct Cab {
    sim: RailSim,
    pos_mi: f64,
    fps: f64,
    t: f64,
    log: Vec<(f64, RailEvent)>,
}

impl Cab {
    fn new(start_ft_short: f64) -> Self {
        let mut sim = RailSim::new(quiet_crossing(), 1);
        let pos_mi = AT - start_ft_short / FT;
        sim.place(pos_mi, 0.0);
        Cab {
            sim,
            pos_mi,
            fps: 0.0,
            t: 0.0,
            log: Vec::new(),
        }
    }

    /// A train due `arrive_s` real seconds from now, its signal on.
    fn train(&mut self, arrive_s: f64) {
        let plan = Plan {
            consist: Consist::Unit,
            speed_mph: 40.0,
            length_ft: 1_500.0,
            arrive_s,
            clear_s: 0.0,
            wait_s: 0.0,
        };
        self.sim.place_crossing_train(0, plan, true, 1.0);
        self.sim.force_signal(0, CrossingSignal::Warning);
    }

    fn step(&mut self) -> Vec<RailEvent> {
        self.pos_mi += self.fps * DT / FT;
        let input = RailInput {
            real_dt: DT,
            road_dt: DT,
            position_mi: self.pos_mi,
            speed_mph: self.fps.abs() / FPS,
            hour: 12.0,
            enforcement_near: false,
            vehicle_ahead_mi: None,
            truck_length_ft: TRUCK_FT,
        };
        let events = self.sim.tick(&input).to_vec();
        for e in &events {
            self.log.push((self.t, *e));
        }
        self.t += DT;
        events
    }

    fn run(&mut self, mph: f64, seconds: f64) {
        self.fps = mph * FPS;
        for _ in 0..(seconds / DT).round() as usize {
            self.step();
        }
    }

    /// Run at `mph` until `done`, at most `max_s`.
    fn run_until(&mut self, mph: f64, max_s: f64, done: impl Fn(&Cab) -> bool) {
        self.fps = mph * FPS;
        let end = self.t + max_s;
        while !done(self) && self.t < end {
            self.step();
        }
    }

    fn ahead_ft(&self) -> f64 {
        (AT - self.pos_mi) * FT
    }

    fn activation(&self) -> Activation {
        self.sim.crossings[0].activation
    }

    fn signal(&self) -> CrossingSignal {
        self.sim.crossings[0].signal
    }

    fn count(&self, want: fn(&RailEvent) -> bool) -> usize {
        self.log.iter().filter(|(_, e)| want(e)).count()
    }
}

fn is_call(e: &RailEvent) -> bool {
    matches!(e, RailEvent::MustStop { .. })
}
fn is_cited(e: &RailEvent) -> bool {
    matches!(e, RailEvent::RanSignal { .. })
}
fn is_hit(e: &RailEvent) -> bool {
    matches!(e, RailEvent::Collision { .. })
}

/// The reviewer's sequence (2026-12-30): run the signal, reverse off the
/// rails unhit, let the train pass; the second train's signal calls the
/// truck and holds it.
#[test]
fn a_truck_that_ran_and_reversed_off_is_called_and_held_for_the_next_train() {
    let mut cab = Cab::new(500.0);
    cab.train(40.0);
    cab.run(20.0, 0.1);
    assert_eq!(cab.count(is_call), 1, "the first train's call");
    cab.run_until(20.0, 30.0, |c| c.ahead_ft() < -10.0);
    assert_eq!(cab.activation(), Activation::Ran);
    assert_eq!(cab.count(is_cited), 0, "cited on entering");
    // Back off the rails with the signal still on: cited now, held short,
    // nothing said.
    cab.run_until(-3.0, 30.0, |c| c.ahead_ft() > 100.0);
    cab.run(0.0, 1.0);
    assert!(cab.signal().active());
    assert_eq!(cab.count(is_cited), 1, "cited once off the rails");
    assert_eq!(cab.activation(), Activation::Cited);
    assert_eq!(
        cab.sim.status(cab.pos_mi).activation,
        "cited for the signal"
    );
    assert!(cab.sim.holding(), "held short again");
    assert!(cab.sim.stop_at_mi().is_some(), "a stop point again");
    assert_eq!(cab.count(is_call), 1, "spoken to again for the same train");
    // The first train passes.
    cab.run_until(0.0, 240.0, |c| c.signal() == CrossingSignal::Idle);
    assert_eq!(cab.signal(), CrossingSignal::Idle);
    cab.run(0.0, 1.0);
    assert_eq!(cab.activation(), Activation::Idle);
    assert!(!cab.sim.holding());
    assert_eq!(cab.count(is_hit), 0);
    // The second train: called and held, its own activation.
    cab.train(40.0);
    cab.run(0.0, 0.5);
    assert_eq!(cab.count(is_call), 2, "the second train's call");
    assert_eq!(cab.activation(), Activation::Told);
    assert!(cab.sim.holding(), "held for the second train");
    assert!(
        cab.sim.stop_at_mi().is_some(),
        "a stop point for the second train"
    );
    // Driven onto the rails against it and stopped there: hit, after its
    // own call, and not cited again.
    cab.run_until(10.0, 30.0, |c| c.ahead_ft() < -10.0);
    cab.run_until(0.0, 120.0, |c| c.count(is_hit) > 0);
    assert_eq!(cab.count(is_hit), 1);
    assert_eq!(cab.count(is_cited), 1, "a hit is never cited");
}

/// Ran, backed off with the signal on, entered again: it can be hit, and it
/// is not cited twice for one train.
#[test]
fn a_truck_that_backs_off_and_enters_again_is_cited_once() {
    let mut cab = Cab::new(500.0);
    cab.train(90.0);
    cab.run_until(20.0, 30.0, |c| c.ahead_ft() < -10.0);
    cab.run_until(-3.0, 30.0, |c| c.ahead_ft() > 50.0);
    assert_eq!(cab.count(is_cited), 1);
    cab.run_until(15.0, 30.0, |c| c.ahead_ft() < -10.0);
    assert_eq!(cab.activation(), Activation::Cited);
    cab.run_until(-3.0, 30.0, |c| c.ahead_ft() > 50.0);
    cab.run_until(15.0, 30.0, |c| c.pos_mi > AT + 200.0 / FT);
    assert_eq!(cab.count(is_cited), 1, "cited twice for one train");
    assert_eq!(cab.count(is_call), 1, "spoken to again for one train");
}

/// Ran and stopped on the rails, and the signal goes off before the truck
/// moves: the citation comes with the signal, and clearing adds none.
#[test]
fn a_run_is_cited_when_the_signal_goes_off() {
    let mut cab = Cab::new(500.0);
    cab.train(200.0);
    cab.run_until(20.0, 30.0, |c| c.ahead_ft() < -10.0);
    cab.run(0.0, 1.0);
    assert_eq!(cab.activation(), Activation::Ran);
    cab.sim.trains.clear();
    cab.sim.crossings[0].train = None;
    cab.sim.force_signal(0, CrossingSignal::Idle);
    cab.step();
    assert_eq!(cab.count(is_cited), 1, "not cited as the signal went off");
    cab.run_until(15.0, 30.0, |c| c.pos_mi > AT + 200.0 / FT);
    assert_eq!(cab.count(is_cited), 1, "cited again on clearing");
}

/// Random play around one crossing: no hit without a call or a "clear the
/// crossing" for that same train before it, at most one citation a train,
/// and a run is never still waiting once the truck is off the rails or the
/// signal is off.
#[test]
fn random_play_keeps_the_crossing_fair() {
    let mut hits = 0;
    let mut cited = 0;
    for seed in 0..300 {
        let mut rng = PyRandom::new_from_str(&format!("activation-play:{seed}"));
        let mut cab = Cab::new(300.0 + rng.random() * 600.0);
        let mut called = false;
        let mut cites = 0;
        let mut was_active = false;
        let mut trains = 0;
        while cab.t < 600.0 && cab.pos_mi < AT + 0.1 {
            if !cab.signal().active() && trains < 4 && rng.random() < 0.3 {
                cab.train(5.0 + rng.random() * 80.0);
                trains += 1;
            }
            let roll = rng.random();
            cab.fps = if roll < 0.35 {
                (3.0 + rng.random() * 30.0) * FPS
            } else if roll < 0.6 {
                -(1.0 + rng.random() * 4.0) * FPS
            } else {
                0.0
            };
            // Stay within the approach.
            if cab.pos_mi < AT - 0.25 {
                cab.fps = cab.fps.abs();
            }
            let hold_s = 0.5 + rng.random() * 12.0;
            for _ in 0..(hold_s / DT) as usize {
                let before = cab.activation();
                let events = cab.step();
                let active = cab.signal().active();
                if was_active && !active {
                    called = false;
                    cites = 0;
                }
                if !was_active && active {
                    called = false;
                    cites = 0;
                }
                was_active = active;
                for e in &events {
                    match e {
                        RailEvent::MustStop { .. } | RailEvent::ClearTheCrossing { .. } => {
                            called = true
                        }
                        RailEvent::Collision { .. } => {
                            assert!(called, "seed {seed}: hit with no call at {:.1} s", cab.t);
                            hits += 1;
                        }
                        RailEvent::RanSignal { .. } => {
                            assert_eq!(
                                before,
                                Activation::Ran,
                                "seed {seed}: cited from {before:?}"
                            );
                            cites += 1;
                            cited += 1;
                            assert!(cites <= 1, "seed {seed}: cited twice for one train");
                        }
                        _ => {}
                    }
                }
                if cab.activation() == Activation::Ran {
                    let ahead = cab.ahead_ft();
                    let on_rails = ahead <= 0.0 && -ahead < TRUCK_FT;
                    assert!(
                        on_rails && active,
                        "seed {seed}: a run still waits at {ahead:.0} ft, signal {:?}",
                        cab.signal()
                    );
                }
                if cab.pos_mi >= AT + 0.1 {
                    break;
                }
            }
        }
    }
    // The play reached both outcomes.
    assert!(hits > 0 && cited > 0, "hits {hits}, citations {cited}");
}
