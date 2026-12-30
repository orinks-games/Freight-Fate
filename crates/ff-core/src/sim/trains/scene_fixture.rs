//! One scripted train pass, in the shape the simulation will produce.
//!
//! This is a script, not the simulation. It exists so the audio side can be
//! built, measured and rendered before the simulation is wired into a trip,
//! and so its tests have a pass that never changes.
//!
//! The scene: the truck is stopped 40 feet short of a gated crossing. The
//! track crosses the road at a right angle. A freight train of 2 locomotives
//! and 30 cars comes from the left at 45 mph.
//!
//! | Second | What happens |
//! |---|---|
//! | 0 | The crossing bell starts. The signal is `Warning`. |
//! | 3 | The gates start down. |
//! | 5 | The locomotive's bell starts. |
//! | 8 to 25 | The horn: long, long, short, and a long held to the crossing. |
//! | 25 | The head reaches the road. The signal is `Occupied`. |
//! | 27 | The locomotive's bell stops. |
//! | 25 to 52.2 | One clack as each axle group crosses the road: 64 in all. |
//! | 52.2 | The tail clears. The signal is `Clearing`. |
//! | 53.2 | The gates start up. |
//! | 60.2 | The crossing bell stops and the crossing leaves the scene. |
//! | 75 | The script ends, with the train still within hearing. |

use super::route::Warning;
use super::scene::{
    BellKind, Cover, CrossingFacts, Event, EventKind, HornModel, Place, Service, SignalState,
    SoundScene, Source, SourceKind, TrainFacts, TrainPhase,
};

/// The script's length in seconds.
pub const DURATION_S: f64 = 75.0;

pub const CROSSING: u32 = 1;
pub const TRAIN: u32 = 2;

const SPEED_MPH: f64 = 45.0;
const SPEED_FPS: f64 = SPEED_MPH * 5280.0 / 3600.0;
const LOCOMOTIVES: u8 = 2;
const CARS: u16 = 30;
const LOCO_FT: f64 = 73.0;
const CAR_FT: f64 = 55.0;
const LENGTH_FT: f64 = LOCOMOTIVES as f64 * LOCO_FT + CARS as f64 * CAR_FT;
/// The rails are this far ahead of the driver.
const TRACK_AHEAD_FT: f64 = 40.0;
const HEAD_AT_ROAD_S: f64 = 25.0;
// 49 CFR 234.225: at least 20 seconds of warning before the train arrives.
const _: () = assert!(HEAD_AT_ROAD_S >= 20.0);
const TAIL_CLEAR_S: f64 = HEAD_AT_ROAD_S + LENGTH_FT / SPEED_FPS;
const GATE_DOWN_S: f64 = 3.0;
const GATE_UP_S: f64 = TAIL_CLEAR_S + 1.0;
const BELL_STOP_S: f64 = GATE_UP_S + 7.0;
const LOCO_BELL_S: (f64, f64) = (5.0, 27.0);
/// Long, long, short, long (49 CFR 222.21), begun 17 seconds out.
const HORN_BLASTS_S: [(f64, f64); 4] = [(8.0, 11.0), (12.0, 15.0), (16.0, 17.0), (18.0, 25.0)];

/// The scene at `to_s`, with the one-shots that start in `from_s..to_s`.
///
/// Step it with windows that touch (`0..dt`, `dt..2 dt`, and so on) and
/// every one-shot arrives exactly once.
pub fn stopped_at_gated_crossing(from_s: f64, to_s: f64) -> SoundScene {
    let now = to_s;
    let mut scene = SoundScene::default();
    if !(0.0..=DURATION_S).contains(&now) {
        return scene;
    }
    // Feet to the driver's right of the road's centre line; negative is left.
    let head_right_ft = (now - HEAD_AT_ROAD_S) * SPEED_FPS;

    let phase = if now < HEAD_AT_ROAD_S {
        TrainPhase::Approaching
    } else if now < TAIL_CLEAR_S {
        TrainPhase::Passing
    } else {
        TrainPhase::Departing
    };
    let crossing_live = now < BELL_STOP_S;
    scene.trains.push(TrainFacts {
        owner: TRAIN,
        service: Service::Freight,
        horn: HornModel::NathanK5la,
        locomotives: LOCOMOTIVES,
        cars: CARS,
        length_ft: LENGTH_FT,
        speed_mph: SPEED_MPH,
        phase,
        crossing: crossing_live.then_some(CROSSING),
    });
    if crossing_live {
        scene.crossings.push(CrossingFacts {
            owner: CROSSING,
            warning: Warning::Gates,
            bell: BellKind::Electronic,
            signal: match phase {
                TrainPhase::Approaching => SignalState::Warning,
                TrainPhase::Passing => SignalState::Occupied,
                TrainPhase::Departing => SignalState::Clearing,
            },
            on_route: true,
        });
        scene.sources.push(Source {
            kind: SourceKind::CrossingBell,
            owner: CROSSING,
            place: signal_mast(),
            effort: 1.0,
            line_source: false,
        });
    }

    // The lead locomotive's middle carries the engine, the horn and the bell.
    let loco = on_track(head_right_ft - LOCO_FT / 2.0, 8.0);
    let mut push = |kind, place: Place, effort, line_source| {
        if place.distance_ft() <= SourceKind::hearing_ft(kind) {
            scene.sources.push(Source {
                kind,
                owner: TRAIN,
                place,
                effort,
                line_source,
            });
        }
    };
    push(SourceKind::Engine, loco, 0.6, false);
    if HORN_BLASTS_S
        .iter()
        .any(|&(on, off)| now >= on && now < off)
    {
        push(SourceKind::Horn, loco, 1.0, false);
    }
    if now >= LOCO_BELL_S.0 && now < LOCO_BELL_S.1 {
        push(SourceKind::LocoBell, loco, 1.0, false);
    }
    // The cars: the point of them nearest the cab.
    let cars_front = head_right_ft - LOCOMOTIVES as f64 * LOCO_FT;
    let cars_back = head_right_ft - LENGTH_FT;
    let nearest = 0.0_f64.clamp(cars_back, cars_front);
    let mut cars = on_track(nearest, 0.0);
    // While the cars are passing in front, the nearest point does not move.
    if nearest == 0.0 {
        cars.closing_mph = 0.0;
    }
    push(SourceKind::Cars, cars, SPEED_MPH / 70.0, true);

    let mut event = |kind, at_s: f64, owner, place| {
        if at_s >= from_s && at_s < to_s {
            let effort = if kind == EventKind::Clack {
                SPEED_MPH / 70.0
            } else {
                1.0
            };
            scene.events.push(Event {
                kind,
                owner,
                place,
                effort,
            });
        }
    };
    event(EventKind::GateDown, GATE_DOWN_S, CROSSING, signal_mast());
    event(EventKind::GateUp, GATE_UP_S, CROSSING, signal_mast());
    for behind_head_ft in axle_groups() {
        let at_s = HEAD_AT_ROAD_S + behind_head_ft / SPEED_FPS;
        event(
            EventKind::Clack,
            at_s,
            TRAIN,
            Place {
                ahead_ft: TRACK_AHEAD_FT,
                up_ft: -6.0,
                ..Place::default()
            },
        );
    }
    scene
}

/// How far behind the head each axle group rides: two to a vehicle.
fn axle_groups() -> impl Iterator<Item = f64> {
    let locos = (0..LOCOMOTIVES).flat_map(|i| {
        let front = f64::from(i) * LOCO_FT;
        [front + 10.0, front + LOCO_FT - 10.0]
    });
    let cars = (0..CARS).flat_map(|i| {
        let front = f64::from(LOCOMOTIVES) * LOCO_FT + f64::from(i) * CAR_FT;
        [front + 5.0, front + CAR_FT - 5.0]
    });
    locos.chain(cars)
}

/// The bell and the gate motor: on the mast at the right of the road.
fn signal_mast() -> Place {
    Place {
        ahead_ft: TRACK_AHEAD_FT - 12.0,
        right_ft: 14.0,
        up_ft: 6.0,
        ..Place::default()
    }
}

/// A point on the track `right_ft` from the road, moving with the train.
fn on_track(right_ft: f64, up_ft: f64) -> Place {
    let place = Place {
        ahead_ft: TRACK_AHEAD_FT,
        right_ft,
        up_ft,
        cover: Cover::Open,
        ..Place::default()
    };
    let distance = place.distance_ft().max(1.0);
    // The train moves to the right, so it closes while it is on the left.
    let closing_fps = -right_ft * SPEED_FPS / distance;
    Place {
        closing_mph: closing_fps * 3600.0 / 5280.0,
        ..place
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::trains::scene::{MAX_EVENTS_PER_STEP, MAX_SOURCES};

    const DT: f64 = 1.0 / 60.0;

    fn steps() -> impl Iterator<Item = (f64, SoundScene)> {
        (0..(DURATION_S / DT) as u32).map(|i| {
            let (from, to) = (f64::from(i) * DT, f64::from(i + 1) * DT);
            (to, stopped_at_gated_crossing(from, to))
        })
    }

    #[test]
    fn every_one_shot_arrives_once() {
        let mut clacks = 0;
        let mut gates = Vec::new();
        for (at, scene) in steps() {
            assert!(scene.events.len() <= MAX_EVENTS_PER_STEP);
            for event in &scene.events {
                match event.kind {
                    EventKind::Clack => clacks += 1,
                    kind => gates.push((kind, at.round() as u32)),
                }
            }
        }
        assert_eq!(clacks, 2 * (usize::from(LOCOMOTIVES) + usize::from(CARS)));
        assert_eq!(
            gates,
            vec![(EventKind::GateDown, 3), (EventKind::GateUp, 53)]
        );
    }

    #[test]
    fn the_scene_stays_inside_its_limits_and_names_its_owners() {
        for (_, scene) in steps() {
            assert!(scene.sources.len() <= MAX_SOURCES);
            for source in &scene.sources {
                let known =
                    scene.train(source.owner).is_some() || scene.crossing(source.owner).is_some();
                assert!(known, "{source:?} has no owner in the scene");
                assert!(source.place.distance_ft() <= source.kind.hearing_ft());
            }
        }
    }

    #[test]
    fn the_horn_is_four_blasts_that_end_at_the_road() {
        let mut blasts = 0;
        let mut was_on = false;
        let mut last_on = 0.0;
        for (at, scene) in steps() {
            let on = scene
                .sources
                .iter()
                .any(|source| source.kind == SourceKind::Horn);
            if on && !was_on {
                blasts += 1;
            }
            if on {
                last_on = at;
            }
            was_on = on;
        }
        assert_eq!(blasts, 4);
        assert!(
            (last_on - HEAD_AT_ROAD_S).abs() < 2.0 * DT,
            "the horn stopped at {last_on}"
        );
    }

    #[test]
    fn the_signal_warns_for_twenty_seconds_and_clears_after_the_tail() {
        let scene = stopped_at_gated_crossing(0.0, DT);
        assert_eq!(
            scene.crossing(CROSSING).map(|c| c.signal),
            Some(SignalState::Warning)
        );
        let scene = stopped_at_gated_crossing(30.0, 30.0 + DT);
        assert_eq!(
            scene.crossing(CROSSING).map(|c| c.signal),
            Some(SignalState::Occupied)
        );
        assert_eq!(
            scene.train(TRAIN).map(|t| t.phase),
            Some(TrainPhase::Passing)
        );
        let scene = stopped_at_gated_crossing(55.0, 55.0 + DT);
        assert_eq!(
            scene.crossing(CROSSING).map(|c| c.signal),
            Some(SignalState::Clearing)
        );
        let scene = stopped_at_gated_crossing(62.0, 62.0 + DT);
        assert!(scene.crossings.is_empty());
        assert!(scene
            .sources
            .iter()
            .all(|source| source.kind != SourceKind::CrossingBell));
        assert_eq!(scene.train(TRAIN).and_then(|t| t.crossing), None);
    }

    #[test]
    fn the_engine_closes_then_opens() {
        let engine = |at: f64| {
            let scene = stopped_at_gated_crossing(at, at + DT);
            scene
                .sources
                .into_iter()
                .find(|source| source.kind == SourceKind::Engine)
                .expect("engine")
        };
        let before = engine(10.0);
        assert!(before.place.right_ft < 0.0 && before.place.closing_mph > 40.0);
        let after = engine(40.0);
        assert!(after.place.right_ft > 0.0 && after.place.closing_mph < -40.0);
        // The cars sit still in front of the cab while they pass.
        let scene = stopped_at_gated_crossing(40.0, 40.0 + DT);
        let cars = scene
            .sources
            .iter()
            .find(|source| source.kind == SourceKind::Cars)
            .expect("cars");
        assert_eq!((cars.place.right_ft, cars.place.closing_mph), (0.0, 0.0));
        assert!(cars.line_source);
    }

    #[test]
    fn a_scene_survives_json() {
        let scene = stopped_at_gated_crossing(24.9, 25.1);
        let text = serde_json::to_string(&scene).expect("to json");
        let back: SoundScene = serde_json::from_str(&text).expect("from json");
        assert_eq!(back, scene);
    }
}
