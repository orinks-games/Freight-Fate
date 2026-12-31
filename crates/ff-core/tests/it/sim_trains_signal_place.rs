//! Where a crossing's signal sounds from (design rules, 2026-12-31): from a
//! mapped device, turned for the direction of travel, or from the crossing
//! itself, labelled an approximation. Never an assumed side.

use ff_core::data::rail::for_direction;
use ff_core::sim::trains::route::{
    DeviceKind, Horn, LineFacts, RouteBeside, RouteCrossing, RouteRail, RouteSeparation, Traffic,
    Warning, WarningDevice,
};
use ff_core::sim::trains::scene::{EventKind, Place, SourceKind};
use ff_core::sim::trains::schedule::Plan;
use ff_core::sim::trains::signal::CrossingSignal;
use ff_core::sim::trains::sim::{RailEvent, RailInput, RailSim};
use ff_core::sim::trains::train::Consist;

const FT: f64 = 5_280.0;
const FPS: f64 = 5_280.0 / 3_600.0;
const DT: f64 = 0.05;
const AT: f64 = 2.0;

fn line(trains: f64) -> LineFacts {
    LineFacts {
        segment: "test:line".into(),
        traffic: Traffic::Freight,
        tracks: 1,
        trains_day: trains,
        trains_night: trains,
        speed_mph: 40.0,
        ..Default::default()
    }
}

fn device(kind: DeviceKind, along_ft: f64, right_ft: Option<f64>, source: &str) -> WarningDevice {
    WarningDevice {
        kind,
        lat: 40.0,
        lon: -96.0,
        source: source.into(),
        read_on: "2026-12-31".into(),
        along_ft,
        right_ft,
        derived: "derived: hand-made for the test".into(),
    }
}

fn gated(devices: Vec<WarningDevice>) -> RouteRail {
    RouteRail {
        crossings: vec![RouteCrossing {
            at_mi: AT,
            id: "test:gated".into(),
            warning: Warning::Gates,
            horn: Horn::Sounded,
            line: line(0.0),
            angle_deg: 90.0,
            devices,
        }],
        ..Default::default()
    }
}

/// The truck holding still `short_ft` before the crossing, its signal on
/// with a train due well after the test.
struct Bench {
    sim: RailSim,
    pos_mi: f64,
    mph: f64,
    log: Vec<RailEvent>,
}

impl Bench {
    fn new(rail: RouteRail, short_ft: f64) -> Self {
        let pos_mi = rail.crossings[0].at_mi - short_ft / FT;
        let mut sim = RailSim::new(rail, 1);
        sim.place(pos_mi, 0.0);
        Bench {
            sim,
            pos_mi,
            mph: 0.0,
            log: Vec::new(),
        }
    }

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
    }

    fn signal_on(&mut self) {
        self.train(300.0);
        self.sim.force_signal(0, CrossingSignal::Warning);
    }

    fn step(&mut self) {
        self.pos_mi += self.mph * FPS * DT / FT;
        let input = RailInput {
            real_dt: DT,
            road_dt: DT,
            position_mi: self.pos_mi,
            speed_mph: self.mph,
            hour: 12.0,
            enforcement_near: false,
            vehicle_ahead_mi: None,
            truck_length_ft: 72.0,
        };
        let events = self.sim.tick(&input).to_vec();
        self.log.extend(events);
    }

    fn track_ahead_ft(&self) -> f64 {
        (self.sim.rail.crossings[0].at_mi - self.pos_mi) * FT
    }

    fn bell(&self) -> Option<Place> {
        self.sim
            .scene
            .sources
            .iter()
            .find(|s| s.kind == SourceKind::CrossingBell)
            .map(|s| s.place)
    }

    fn place_line(&self) -> String {
        self.sim
            .status(self.pos_mi)
            .signal_place
            .unwrap_or_default()
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.01
}

/// The bell's place and the status line, the signal on with the cab
/// `short_ft` short of the track.
fn heard_from(rail: RouteRail, short_ft: f64) -> (Place, f64, String) {
    let mut b = Bench::new(rail, short_ft);
    b.signal_on();
    b.step();
    let place = b.bell().expect("the bell sounds");
    (place, b.track_ahead_ft(), b.place_line())
}

#[test]
fn a_device_on_the_right_sounds_from_the_right() {
    let rail = gated(vec![device(
        DeviceKind::Lights,
        -30.0,
        Some(14.0),
        "osm:node/1",
    )]);
    let (place, track, line) = heard_from(rail, 500.0);
    assert!(close(place.right_ft, 14.0), "{place:?}");
    assert!(close(place.ahead_ft, track - 30.0), "{place:?}");
    assert!(
        line.starts_with("test:gated mapped device (lights osm:node/1"),
        "{line}"
    );
    assert!(line.ends_with("470 ft ahead, 14 ft right"), "{line}");
}

#[test]
fn the_same_record_driven_the_other_way_sounds_from_the_left() {
    // The leg's own record: the device short of the track on the right as
    // the leg runs. A trip driving the leg backwards meets it past the
    // track on its left.
    let leg = gated(vec![device(
        DeviceKind::Lights,
        -30.0,
        Some(14.0),
        "osm:node/1",
    )]);
    let back = for_direction(&leg, 10.0, false, 0.0);
    assert!(close(back.crossings[0].at_mi, 8.0));
    let d = &back.crossings[0].devices[0];
    assert!(
        close(d.along_ft, 30.0) && d.right_ft == Some(-14.0),
        "{d:?}"
    );
    let (place, track, line) = heard_from(back, 500.0);
    assert!(close(place.right_ft, -14.0), "{place:?}");
    assert!(close(place.ahead_ft, track + 30.0), "{place:?}");
    assert!(line.ends_with("530 ft ahead, 14 ft left"), "{line}");
    // Driven its own way, the same leg's record is on the right.
    let fwd = for_direction(&leg, 10.0, true, 0.0);
    assert_eq!(fwd.crossings[0].devices, leg.crossings[0].devices);
}

#[test]
fn a_device_on_the_left_sounds_from_the_left() {
    let rail = gated(vec![device(
        DeviceKind::Bell,
        -20.0,
        Some(-16.0),
        "osm:node/2",
    )]);
    let (place, track, line) = heard_from(rail, 400.0);
    assert!(close(place.right_ft, -16.0), "{place:?}");
    assert!(close(place.ahead_ft, track - 20.0), "{place:?}");
    assert!(line.ends_with("380 ft ahead, 16 ft left"), "{line}");
}

#[test]
fn a_crossing_with_no_device_sounds_from_its_centre() {
    let (place, track, line) = heard_from(gated(Vec::new()), 500.0);
    assert_eq!(place.right_ft, 0.0, "never an assumed side");
    assert!(close(place.ahead_ft, track), "{place:?}");
    assert_eq!(
        line,
        "test:gated approximate: crossing centre, 500 ft ahead, 0 ft right"
    );
}

#[test]
fn a_centre_line_gate_with_no_side_sounds_on_the_road_at_its_place() {
    let rail = gated(vec![device(DeviceKind::Gate, -40.0, None, "osm:node/3")]);
    let (place, track, line) = heard_from(rail, 500.0);
    assert_eq!(place.right_ft, 0.0);
    assert!(close(place.ahead_ft, track - 40.0), "{place:?}");
    assert!(
        line.starts_with("test:gated mapped device, side unknown (gate osm:node/3"),
        "{line}"
    );
    assert!(line.ends_with("460 ft ahead, 0 ft right"), "{line}");
}

#[test]
fn a_device_past_the_track_sounds_from_past_it() {
    let rail = gated(vec![device(
        DeviceKind::Lights,
        35.0,
        Some(-14.0),
        "osm:node/4",
    )]);
    let (place, track, _) = heard_from(rail, 300.0);
    assert!(close(place.ahead_ft, track + 35.0), "{place:?}");
    assert!(place.ahead_ft > track, "on the far side of the track");
    assert!(close(place.right_ft, -14.0));
}

/// Two devices, one each side of the track. The near one is chosen as the
/// signal comes on, and the bell stays at it while the cab drives across,
/// even once the other is nearer. The next pass chooses afresh.
#[test]
fn two_devices_and_the_bell_never_jumps_during_a_pass() {
    let rail = gated(vec![
        device(DeviceKind::Lights, -30.0, Some(14.0), "osm:node/near"),
        device(DeviceKind::Lights, 30.0, Some(-14.0), "osm:node/far"),
    ]);
    let mut b = Bench::new(rail, 400.0);
    b.signal_on();
    b.mph = 15.0;
    let mut frames = 0;
    // To 30 ft past the track, the rear still on the crossing: by then the
    // other device is the nearer.
    while b.track_ahead_ft() > -30.0 {
        b.step();
        frames += 1;
        assert!(b.sim.crossings[0].signal.active());
        if let Some(place) = b.bell() {
            assert!(
                close(place.right_ft, 14.0),
                "jumped at frame {frames}: {place:?}"
            );
            assert!(close(place.ahead_ft, b.track_ahead_ft() - 30.0));
        }
    }
    // The status names the pass's device while the signal is on.
    let line = b.place_line();
    assert!(line.contains("osm:node/near"), "{line}");
    // The signal goes off; the next train's pass, with the cab past the
    // track, chooses the device past it.
    b.mph = 0.0;
    b.sim.trains.clear();
    b.sim.crossings[0].train = None;
    b.sim.force_signal(0, CrossingSignal::Idle);
    b.step();
    assert_eq!(b.sim.crossings[0].signal_source, None);
    // With no signal on, the status names no device.
    let line = b.place_line();
    assert_eq!(line, "test:gated 2 mapped devices, no signal on");
    b.signal_on();
    b.step();
    let place = b.bell().expect("the bell sounds");
    assert!(close(place.right_ft, -14.0), "{place:?}");
    assert!(
        b.place_line().contains("osm:node/far"),
        "{}",
        b.place_line()
    );
}

/// Devices move the signal and nothing else: the calls, the stop, the
/// hold, the citation and the hit come at the same frames, and every other
/// sound stands where it stood.
#[test]
fn devices_change_no_call_stop_citation_or_other_sound() {
    let run = |devices: Vec<WarningDevice>| {
        let mut rail = gated(devices);
        rail.crossings[0].line = line(200.0);
        rail.separations.push(RouteSeparation {
            at_mi: AT + 0.5,
            id: "test:over".into(),
            rail_over: true,
            line: line(200.0),
            angle_deg: 80.0,
        });
        rail.beside.push(RouteBeside {
            from_mi: AT + 0.6,
            to_mi: AT + 2.0,
            left: false,
            offset_ft: 150.0,
            line: line(200.0),
            side_crossings: Vec::new(),
        });
        let mut b = Bench::new(rail, 3_000.0);
        b.train(60.0);
        b.mph = 40.0;
        let mut others = Vec::new();
        let mut stops = Vec::new();
        for frame in 0..(240.0 / DT) as usize {
            // Brake to the stop line while held, then drive on through.
            b.mph = match b.sim.stop_at_mi() {
                Some(stop) if (stop - b.pos_mi) * FT < 60.0 => 0.0,
                Some(_) => b.mph.min(25.0),
                None => 40.0,
            };
            b.step();
            stops.push((b.sim.holding(), b.sim.stop_at_mi()));
            for s in &b.sim.scene.sources {
                if s.kind != SourceKind::CrossingBell {
                    others.push((frame, s.kind, s.owner, s.place));
                }
            }
            for e in b.sim.scene.take_events() {
                if !matches!(e.kind, EventKind::GateDown | EventKind::GateUp) {
                    others.push((frame, SourceKind::Horn, e.owner, e.place));
                }
            }
        }
        (format!("{:?}", b.log), stops, others)
    };
    let plain = run(Vec::new());
    let mapped = run(vec![
        device(DeviceKind::Lights, -30.0, Some(14.0), "osm:node/1"),
        device(DeviceKind::Gate, 25.0, None, "osm:node/2"),
    ]);
    assert!(
        plain.0.contains("MustStop"),
        "the drive met a train: {}",
        plain.0
    );
    assert_eq!(plain.0, mapped.0, "the calls, citation or hit moved");
    assert_eq!(plain.1, mapped.1, "the stop or the hold moved");
    assert_eq!(plain.2, mapped.2, "another sound moved");
}

/// The gates' one-shots sound from the signal's place too.
#[test]
fn the_gates_sound_from_the_signal_place() {
    let rail = gated(vec![device(
        DeviceKind::Gate,
        -25.0,
        Some(18.0),
        "osm:node/5",
    )]);
    let mut b = Bench::new(rail, 500.0);
    // A train due inside the warning time: the signal comes on by itself.
    b.train(10.0);
    b.step();
    let down = b
        .sim
        .scene
        .take_events()
        .into_iter()
        .find(|e| e.kind == EventKind::GateDown)
        .expect("the gates start down");
    assert!(close(down.place.right_ft, 18.0), "{:?}", down.place);
}
