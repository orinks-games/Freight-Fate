//! Exercise the production trip, driving hooks and Kira main track with the
//! simulation's test placement API. No map record is added to the game.
use super::{cab_controls::stage_drive, AudioEngine, Offline, OutputWidth};
use ff_core::sim::trains::{
    route::{Horn, RouteCrossing, RouteRail, Warning},
    schedule::Plan,
    sim::{RailInput, TrainsMode},
    train::Consist,
};
use std::{cell::RefCell, rc::Rc};

#[test]
fn train_hooks_drain_once_and_reset_on_pause_mute_and_off() {
    let (mut app, mut drive) = stage_drive();
    let ctx = &mut app.ctx;
    ctx.settings.driving_speech = "quiet".into();
    ctx.settings.outside_volume = 0.0;
    ctx.settings.trains_volume = 0.65;
    let (offline, mut backend) = Offline::open(OutputWidth::default());
    let starts = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&starts);
    backend.set_key_filter(Some(Box::new(move |key| {
        if key.starts_with("train/") {
            log.borrow_mut().push(key.to_owned());
            true
        } else {
            false
        }
    })));
    ctx.audio = Box::new(AudioEngine::with_backend(Box::new(backend)));
    let position_mi = drive.trip.position_mi;
    drive.trip.set_route_rail(RouteRail {
        crossings: vec![RouteCrossing {
            at_mi: position_mi + 40.0 / 5280.0,
            angle_deg: 90.0,
            id: "test:audio".into(),
            line: Default::default(),
            warning: Warning::Gates,
            horn: Horn::Sounded,
        }],
        ..Default::default()
    });
    drive.trip.trains.sim.place_crossing_train(
        0,
        Plan {
            consist: Consist::Mixed,
            speed_mph: 45.0,
            length_ft: 1320.0,
            arrive_s: 17.0,
            clear_s: 37.0,
            wait_s: 45.0,
        },
        true,
        1.0,
    );
    let dt = 0.05;
    let mut tick = |mode: TrainsMode, volume: f64, pause: bool| {
        ctx.settings.trains = mode.key().into();
        ctx.settings.trains_volume = volume;
        drive.trip.trains.sim.tick(&RailInput {
            real_dt: dt,
            road_dt: dt,
            position_mi,
            speed_mph: 0.0,
            hour: 12.0,
            mode,
            enforcement_near: false,
            vehicle_ahead_mi: None,
            truck_length_ft: 72.0,
        });
        if pause {
            drive.reset_train_sounds(ctx);
        } else {
            drive.update_train_sounds(ctx, dt);
        }
        assert!(drive.trip.train_scene().events.is_empty());
        ctx.audio.update(dt);
        offline
            .render(2400)
            .into_iter()
            .flatten()
            .map(f32::abs)
            .fold(0.0_f32, f32::max)
    };
    let mut peak = 0.0_f32;
    for _ in 0..65 {
        peak = peak.max(tick(TrainsMode::On, 0.65, false));
    }
    assert!((0.001..0.9).contains(&peak), "{peak}");
    let count = |key: &str| starts.borrow().iter().filter(|k| k.as_str() == key).count();
    assert_eq!(count("train/crossing_gate_down"), 1);
    assert_eq!(count("train/crossing_ebell_loop"), 1);
    assert!(starts.borrow().iter().any(|k| k.starts_with("train/horn_")));
    for (mode, volume, pause) in [
        (TrainsMode::On, 0.65, true),
        (TrainsMode::SoundsOnly, 0.0, false),
        (TrainsMode::Off, 0.65, false),
    ] {
        for _ in 0..5 {
            tick(mode, volume, pause);
        }
        assert!(tick(mode, volume, pause) < 1e-6);
        if mode != TrainsMode::Off {
            for _ in 0..4 {
                tick(TrainsMode::SoundsOnly, 0.65, false);
            }
            assert!(tick(TrainsMode::SoundsOnly, 0.65, false) > 0.001);
        }
    }
    assert_eq!(count("train/crossing_gate_down"), 1);
}
