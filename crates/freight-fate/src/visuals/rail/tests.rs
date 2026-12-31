//! Set FF_RAIL_FRAMES to an existing directory to save the actual SDL frames.
use super::*;
use crate::visuals::{create_atlas, draw_frame, screens, Scene, Screen, Visuals};
use ff_core::{
    message_log::MessageLog,
    sim::trains::{
        scene::{EventKind, SourceKind},
        schedule::Plan,
        sim::RailInput,
        staged::staged_rail,
    },
};
use sdl2::{pixels::PixelFormatEnum, surface::Surface};

fn input() -> RailInput {
    RailInput {
        real_dt: 0.25,
        road_dt: 0.25,
        position_mi: 10.,
        speed_mph: 0.,
        hour: 12.,
        enforcement_near: false,
        vehicle_ahead_mi: None,
        truck_length_ft: 72.,
    }
}
fn staged(feature: &str, warning: Warning) -> RailSim {
    RailSim::new(
        staged_rail(feature, 10. + STOP_SHORT_FT / FT_PER_MI, warning).unwrap(),
        42,
    )
}
fn pass(dir: f64, warning: Warning) -> RailSim {
    let mut sim = staged("rail_crossing", warning);
    sim.crossings[0].drawn = true;
    sim.place_crossing_train(
        0,
        Plan {
            consist: Consist::Local,
            speed_mph: 30.,
            length_ft: 374.,
            arrive_s: 23.,
            clear_s: 31.5,
            wait_s: 37.5,
        },
        true,
        dir,
    );
    sim
}

fn scene(sim: &RailSim, night: bool) -> Scene {
    let mut view = screens::showcase();
    view.traffic.clear();
    view.signs.clear();
    view.lanes.count = 1;
    view.lanes.divided = false;
    view.lanes.shoulder_right_ft = 5.;
    view.weather.hour = if night { 23. } else { 12. };
    view.hud.clock = if night { "23:00" } else { "12:00" }.into();
    view.hud.gear = "N".into();
    view.hud.rpm = 650.;
    view.rail = capture(sim, 10.);
    Scene {
        screen: Screen::Drive {
            view: Box::new(view),
            overlay: None,
        },
        achievement: None,
    }
}

fn frame(sim: &RailSim, name: &str, night: bool) {
    let mut visuals = Visuals::new();
    let size = (1280, 720);
    let view = scene(sim, night);
    let log = MessageLog::new();
    assert!(visuals.build(view.clone(), &log, size, false));
    let vertices: usize = visuals.batches().iter().map(|b| b.vertices.len()).sum();
    assert!(vertices < 200_000);
    for batch in visuals.batches() {
        assert!(batch
            .vertices
            .iter()
            .all(|v| v.position.x.is_finite() && v.position.y.is_finite()));
    }
    let Some(path) = std::env::var_os("FF_RAIL_FRAMES") else {
        return;
    };
    let start = std::time::Instant::now();
    for _ in 0..60 {
        visuals.build(view.clone(), &log, size, true);
    }
    println!(
        "{name} at {:.2}s: {vertices} vertices, {:?} per build",
        sim.clock_s,
        start.elapsed() / 60
    );
    let mut canvas = Surface::new(size.0, size.1, PixelFormatEnum::ARGB8888)
        .unwrap()
        .into_canvas()
        .unwrap();
    let mut atlas = create_atlas(&canvas.texture_creator()).unwrap();
    draw_frame(&mut canvas, &mut atlas, &mut visuals).unwrap();
    canvas.present();
    canvas
        .surface()
        .save_bmp(std::path::PathBuf::from(path).join(format!("{name}.bmp")))
        .unwrap();
}

#[test]
fn stopped_crossing_matches_sound_in_both_directions() {
    for dir in [1., -1.] {
        let mut sim = pass(dir, Warning::Gates);
        let mut phases = Vec::new();
        for tick in 1..=156 {
            sim.tick(&input());
            let sound = sim.scene.clone();
            let items = capture(&sim, 10.);
            assert_eq!(items, capture(&sim, 10.));
            assert_eq!(sim.scene, sound);
            let state = sim.crossings[0];
            let engine = sound
                .sources
                .iter()
                .find(|s| s.kind == SourceKind::Engine)
                .unwrap()
                .place;
            let mut cars = items.iter().filter_map(|item| match item {
                Item::Car { a, b, .. } => Some((*a, *b)),
                _ => None,
            });
            let (head, _) = cars.next().unwrap();
            let (_, tail) = cars.next_back().unwrap();
            assert_eq!(head.s, engine.ahead_ft as f32);
            assert_eq!(head.r, engine.right_ft as f32);
            assert_eq!(
                head.r - tail.r,
                dir as f32 * sound.trains[0].length_ft as f32
            );
            let (down, flash) = items
                .iter()
                .find_map(|item| match item {
                    Item::Mast { down, flash, .. } => Some((*down, *flash)),
                    _ => None,
                })
                .unwrap();
            assert_eq!(
                flash.is_some(),
                sound
                    .sources
                    .iter()
                    .any(|s| s.kind == SourceKind::CrossingBell)
            );
            if phases.last() != Some(&state.signal) {
                phases.push(state.signal);
                println!(
                    "{dir} t={} {:?}, engine={} nose={} tail={} down={down} flash={flash:?}",
                    sim.clock_s, state.signal, engine.right_ft, head.r, tail.r
                );
                match state.signal {
                    CrossingSignal::Idle => assert_eq!(down, 0.),
                    CrossingSignal::Warning => {
                        assert!(sound.events.iter().any(|e| e.kind == EventKind::GateDown))
                    }
                    CrossingSignal::Occupied => assert_eq!(down, 1.),
                    CrossingSignal::Clearing => {
                        assert!(sound.events.iter().any(|e| e.kind == EventKind::GateUp))
                    }
                }
            }
            if dir > 0. {
                match tick {
                    1 => frame(&sim, "idle", false),
                    18 => {
                        assert_eq!(down, 0.5);
                        frame(&sim, "warning", false)
                    }
                    90 => frame(&sim, "approach", false),
                    96 => frame(&sim, "engine", false),
                    108 => frame(&sim, "freight", true),
                    139 => {
                        assert_eq!(down, 0.5);
                        frame(&sim, "clearing", false)
                    }
                    155 => frame(&sim, "clear", false),
                    _ => {}
                }
            } else if tick == 96 {
                frame(&sim, "reverse", true)
            }
            sim.scene.take_events();
        }
        use CrossingSignal::{Clearing, Idle, Occupied};
        assert_eq!(
            phases,
            [Idle, CrossingSignal::Warning, Occupied, Clearing, Idle]
        );
    }
}

#[test]
fn warning_equipment_and_separations() {
    assert!(capture(&RailSim::default(), 10.).is_empty());
    for warning in [Warning::Passive, Warning::Lights] {
        let mut sim = pass(1., warning);
        for _ in 0..16 {
            sim.tick(&input());
        }
        let items = capture(&sim, 10.);
        assert!(items.iter().any(|i|matches!(i,Item::Mast{warning:w,flash,..} if *w==warning && flash.is_some()==(warning==Warning::Lights))));
        frame(
            &sim,
            if warning == Warning::Passive {
                "passive"
            } else {
                "lights"
            },
            false,
        );
    }
    for feature in ["rail_bridge", "rail_beside"] {
        let mut sim = staged(feature, Warning::Gates);
        sim.force_draw = true;
        sim.tick(&input());
        let t = &mut sim.trains[0];
        t.head_s = if feature == "rail_bridge" {
            t.dir * 40.
        } else {
            260.
        };
        sim.tick(&input());
        let items = capture(&sim, 10.);
        assert!(items.iter().any(|i| matches!(i, Item::Car { .. })));
        assert!(!items
            .iter()
            .any(|i| matches!(i, Item::Mast { .. } | Item::Stop(_))));
        frame(&sim, feature, false);
        if feature == "rail_bridge" {
            let mut below = staged(feature, Warning::Gates);
            below.rail.separations[0].rail_over = false;
            assert!(matches!(capture(&below, 10.).as_slice(), [Item::Bridge(_)]));
            frame(&below, "below", false);
        }
    }
}

#[test]
fn mapped_us77_and_reversed_devices() {
    use ff_core::{
        data::{rail::for_direction, world::get_world},
        sim::trains::route::{DeviceKind, WarningDevice},
    };
    let leg = get_world()
        .legs
        .iter()
        .find(|l| l.a == "lincoln_ne_us" && l.b == "junction_city_ks_us")
        .unwrap();
    let c = leg
        .rail()
        .rail
        .crossings
        .iter()
        .find(|c| c.id == "fra:813785H")
        .unwrap();
    let mut sim = pass(1., Warning::Gates);
    // Rebase just the record to the fixture's stop line. Keep its actual skew.
    sim.rail.crossings[0] = ff_core::sim::trains::route::RouteCrossing {
        at_mi: sim.rail.crossings[0].at_mi,
        ..c.clone()
    };
    sim.trains[0].track.angle_deg = c.angle_deg;
    for _ in 0..96 {
        sim.tick(&input());
    }
    let items = capture(&sim, 10.);
    let source = sim
        .scene
        .sources
        .iter()
        .find(|s| s.kind == SourceKind::Engine)
        .unwrap();
    assert!(items.iter().any(|i| matches!(i,Item::Car{index:0,a,..}
        if a.r==source.place.right_ft as f32 && a.s==source.place.ahead_ft as f32)));
    frame(&sim, "mapped", false);
    // Synthetic device offsets, to exercise both directions independently
    // of changes in the inventory.
    sim.rail.crossings[0].devices = vec![
        WarningDevice {
            kind: DeviceKind::Gate,
            right_ft: Some(25.),
            along_ft: -15.,
            ..Default::default()
        },
        WarningDevice {
            kind: DeviceKind::Bell,
            right_ft: Some(24.),
            along_ft: -15.,
            ..Default::default()
        },
    ];
    for forward in [true, false] {
        let rail = for_direction(&sim.rail, 2. * sim.rail.crossings[0].at_mi, forward, 0.);
        let items = capture(&RailSim::new(rail, 1), 10.);
        let masts: Vec<_> = items
            .iter()
            .filter_map(|i| match i {
                Item::Mast { s, right, .. } => Some((*s, *right)),
                _ => None,
            })
            .collect();
        assert_eq!(
            masts,
            if forward {
                vec![(15., Some(25.))]
            } else {
                vec![(45., Some(-25.))]
            }
        );
    }
}

#[test]
fn stopped_weather_and_lane_geometry() {
    use ff_core::sim::weather::WeatherKind;
    let mut sim = pass(-1., Warning::Gates);
    for _ in 0..96 {
        sim.tick(&input());
    }
    let mut visuals = Visuals::new();
    let log = MessageLog::new();
    for kind in [WeatherKind::Fog, WeatherKind::HeavyRain] {
        for bend in [-0.0006, 0.0006] {
            let mut snapshot = scene(&sim, true);
            let Screen::Drive { view, .. } = &mut snapshot.screen else {
                unreachable!()
            };
            view.weather.kind = kind;
            view.weather.visibility_ft = 350.;
            view.weather.wet = true;
            view.road.grade.fill(0.04);
            view.road.curvature.fill(bend);
            view.lanes.count = 2;
            view.lanes.truck_lane = 1;
            assert!(visuals.build(snapshot.clone(), &log, (640, 360), false));
            assert_eq!(
                visuals.build(snapshot, &log, (640, 360), false),
                kind == WeatherKind::HeavyRain
            );
        }
    }
}

#[test]
fn muted_drive_capture_leaves_warning_and_audio_intact() {
    use crate::{
        playtest::breaker::{Rig, RigOptions, DT},
        visuals::DriveView,
    };
    let mut rig = Rig::new(RigOptions::default());
    rig.app.ctx.settings.trains_volume = 0.;
    rig.app.ctx.settings.driving_speech = "quiet".into();
    let at = rig.drive.trip.position_mi + 1.;
    rig.drive
        .trip
        .set_route_rail(staged_rail("rail_crossing", at, Warning::Gates).unwrap());
    rig.drive.trip.trains.sim.force_draw = true;
    rig.prepare(45., None);
    let mut saw = false;
    for _ in 0..(120. / DT) as usize {
        rig.step(1, DT, None);
        let trip = &rig.drive.trip;
        if trip.trains.sim.crossings[0].signal.active()
            && (at - trip.position_mi) * FT_PER_MI < 1200.
        {
            let before = trip.train_scene().clone();
            let view = DriveView::capture(&rig.drive, &rig.app.ctx);
            assert_eq!(trip.train_scene(), &before);
            assert!(view
                .rail
                .iter()
                .any(|i| matches!(i, Item::Mast { flash: Some(_), .. })));
            saw = true;
            if rig.said("Train at the crossing.") > 0 {
                break;
            }
        }
    }
    assert!(saw);
    assert_eq!(rig.said("Train at the crossing."), 1);
}

#[test]
fn narrow_parallel_offsets_stay_off_both_carriageways() {
    let geom = Geom::new(&screens::showcase().lanes);
    for left in [true, false] {
        let mut sim = staged("rail_beside", Warning::Passive);
        sim.rail.beside[0].offset_ft = 7.;
        sim.rail.beside[0].left = left;
        for item in capture(&sim, 10.) {
            let Item::Bed { a, b, .. } = item else {
                panic!("unexpected device beside road")
            };
            let u = track_origin(&geom, a, b) + a.r;
            assert!(if left {
                u + 5. < geom.left_outer()
            } else {
                u - 5. > geom.right_outer()
            });
        }
    }
}
