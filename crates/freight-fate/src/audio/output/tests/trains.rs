//! Exercise the production trip, driving hooks and Kira main track with the
//! simulation's test placement API. No map record is added to the game.
use super::{cab_controls::stage_drive, AudioEngine, Offline, OutputWidth};
use ff_core::sim::trains::{
    route::{Horn, RouteCrossing, RouteRail, Warning},
    schedule::Plan,
    sim::RailInput,
    train::Consist,
};
use std::{cell::RefCell, rc::Rc};

#[test]
fn train_hooks_drain_once_and_reset_on_pause_and_mute() {
    let (mut app, mut drive) = stage_drive();

    app.ctx.settings.driving_speech = "quiet".into();
    app.ctx.settings.outside_volume = 0.0;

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
    app.ctx.audio = Box::new(AudioEngine::with_backend(Box::new(backend)));
    #[cfg(feature = "agent-server")]
    let _ears = crate::agent_server::install_ears(&mut app);
    let ctx = &mut app.ctx;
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
    let mut tick = |volume: f64, pause: bool| {
        ctx.settings.trains_volume = volume;
        drive.trip.trains.sim.tick(&RailInput {
            real_dt: dt,
            road_dt: dt,
            position_mi,
            speed_mph: 0.0,
            hour: 12.0,
            enforcement_near: false,
            vehicle_ahead_mi: None,
            truck_length_ft: 72.0,
        });
        if pause {
            drive.reset_train_sounds(ctx);
        } else {
            drive.update_train_sounds(ctx, dt);
        }
        assert!(
            !drive.train_sounds_audible,
            "an offline capture cannot replace speech"
        );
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
        peak = peak.max(tick(0.65, false));
    }
    assert!((0.001..0.9).contains(&peak), "{peak}");
    let count = |key: &str| starts.borrow().iter().filter(|k| k.as_str() == key).count();
    assert_eq!(count("train/crossing_gate_down"), 1);
    assert_eq!(count("train/crossing_ebell_loop"), 1);
    assert!(starts.borrow().iter().any(|k| k.starts_with("train/horn_")));
    for (volume, pause) in [(0.65, true), (0.0, false)] {
        for _ in 0..5 {
            tick(volume, pause);
        }
        assert!(tick(volume, pause) < 1e-6);
        for _ in 0..4 {
            tick(0.65, false);
        }
        assert!(tick(0.65, false) > 0.001);
    }
    assert_eq!(count("train/crossing_gate_down"), 1);
}

#[test]
fn train_speech_needs_live_render_progress_and_a_working_warning() {
    use crate::audio::{Audio, TrainMix, VolumeUpdate};
    use ff_core::sim::trains::scene_fixture::stopped_at_gated_crossing;
    let scene = stopped_at_gated_crossing(9.0, 9.1);
    let mix = TrainMix {
        volume: 0.65,
        ..Default::default()
    };
    let output = OutputWidth::default();
    let (offline, backend) = Offline::open(output.clone());
    let mut audio = AudioEngine::with_backend(Box::new(backend));
    assert!(!audio.train_scene(&scene, &[], mix));
    offline.render(2400);
    assert!(!audio.train_scene(&scene, &[], mix), "offline");
    // Inject just the device-open indication. The callback, voice starts,
    // gain and speaker mix are real. No physical device is needed.
    output.device_opened();
    offline.render(2400);
    assert!(audio.train_scene(&scene, &[], mix));
    assert!(!audio.train_scene(&scene, &[], mix), "renderer stalled");
    offline.render(2400);
    assert!(audio.train_scene(&scene, &[], mix));
    audio.hearken_mut().unwrap().no_device = true;
    offline.render(2400);
    assert!(!audio.train_scene(&scene, &[], mix), "device lost");
    audio.hearken_mut().unwrap().no_device = false;
    audio.hearken_mut().unwrap().opening = true;
    offline.render(2400);
    assert!(!audio.train_scene(&scene, &[], mix), "reopening");
    audio.hearken_mut().unwrap().opening = false;
    audio.set_volumes(&VolumeUpdate::default().master(0.0));
    offline.render(2400);
    assert!(!audio.train_scene(&scene, &[], mix));
    audio.set_volumes(&VolumeUpdate::default().master(1.0));
    audio.set_speech_duck(0.0);
    offline.render(2400);
    assert!(!audio.train_scene(&scene, &[], mix));
    audio.set_speech_duck(1.0);
    audio.stop_world();
    audio
        .hearken_mut()
        .unwrap()
        .set_key_filter(Some(Box::new(|key| {
            !key.starts_with("train/horn_") && !key.starts_with("train/crossing_")
        })));
    for _ in 0..3 {
        offline.render(2400);
        assert!(!audio.train_scene(&scene, &[], mix), "warnings missing");
    }
}

fn save_render(name: &str, pcm: &[[f32; 2]]) {
    let peak = pcm
        .iter()
        .flatten()
        .map(|v| v.abs())
        .fold(0.0_f32, f32::max);
    assert!(pcm.iter().flatten().all(|v| v.is_finite()));
    assert!((0.001..0.99).contains(&peak), "{name} peak {peak}");
    if let Some(path) = std::env::var_os("FREIGHT_FATE_AUDIT_DIR") {
        let path = std::path::PathBuf::from(path);
        std::fs::create_dir_all(&path).unwrap();
        let data: Vec<i16> = pcm.iter().flatten().map(|x| (32767.0 * x) as i16).collect();
        std::fs::write(
            path.join(format!("{name}.wav")),
            ff_core::wav::pcm16_wav(&data, 2, super::RATE),
        )
        .unwrap();
    }
}

#[test]
fn train_approach_over_diesel_rain_and_traffic() {
    use crate::audio::{TrainMix, CH_TRAFFIC_SOUNDS, CH_WEATHER};
    use ff_core::settings::ListeningMode::{Headphones, Mono};
    use ff_core::sim::trains::{scene::SourceKind, scene_fixture::stopped_at_gated_crossing};
    let mut scene = stopped_at_gated_crossing(9.0, 9.1);
    scene.sources.retain(|s| s.kind == SourceKind::Horn);
    let mut energy = vec![];
    for (name, mode, motor, other, horn, duck) in [
        ("engine", Headphones, true, false, false, 1.0),
        ("warning", Headphones, false, false, true, 1.0),
        ("road", Headphones, true, true, false, 1.0),
        ("together", Headphones, true, true, true, 1.0),
        ("duck", Headphones, true, true, true, 0.5),
        ("mono", Mono, true, true, true, 1.0),
    ] {
        let (mut app, _drive, offline) = super::mechanical::rolling_mix(mode);
        #[cfg(feature = "agent-server")]
        let _ears = crate::agent_server::install_ears(&mut app);
        let audio = &mut app.ctx.audio;
        if motor {
            audio.engine_start_with(false);
        }
        if other {
            audio.start_loop_with(CH_WEATHER, "weather/cab_roof_heavy", 0.42, 0);
            audio.start_loop_with(CH_TRAFFIC_SOUNDS[0], "traffic/distant_freeway", 0.35, 0);
        }
        audio.set_speech_duck(duck);
        let mut pcm = Vec::new();
        for _ in 0..48 {
            if motor {
                audio.set_engine_rpm_with(1350.0, 0.75);
            }
            if horn {
                audio.train_scene(
                    &scene,
                    &[],
                    TrainMix {
                        window: 0.0,
                        volume: 0.65,
                        ..Default::default()
                    },
                );
            }
            audio.update(0.05);
            pcm.extend(offline.render(2400));
        }
        if mode == Mono {
            assert!(pcm[24000..].iter().all(|x| (x[0] - x[1]).abs() < 1e-5));
        }
        energy.push(pcm[24000..].iter().flatten().map(|x| x * x).sum::<f32>());
        save_render(name, &pcm);
    }
    assert!(
        energy[1] > 0.12 * energy[0],
        "horn buried by the engine {energy:?}"
    );
    assert!(energy[3] > energy[2] && energy[4] < energy[3], "{energy:?}");
}

/// The map supplies the records. Only the train draw is forced, just as in
/// the agent server's "due" action. No staging overlay or synthetic railway.
#[test]
fn train_mapped_encounters_through_the_drive_and_main_track() {
    use crate::audio::Audio;
    use crate::playtest::breaker::{Rig, RigOptions};
    use ff_core::settings::ListeningMode;
    if std::env::var_os("FREIGHT_FATE_AUDIT_DIR").is_none() {
        return;
    }
    for (name, origin, destination, id) in [
        (
            "us77",
            "lincoln_ne_us",
            "junction_city_ks_us",
            "fra:813785H",
        ),
        (
            "us30",
            "columbus_ne_us",
            "grand_island_ne_us",
            "fra:920350G",
        ),
        ("us385", "scottsbluff_ne_us", "sidney_ne_us", "fra:089035A"),
    ] {
        let mut rig = Rig::new_for_route(RigOptions::default(), origin, destination);
        let grade = name == "us77";
        let rail = &rig.drive.trip.trains.sim.rail;
        let at = if grade {
            rail.crossings.iter().find(|r| r.id == id).unwrap().at_mi
        } else {
            rail.separations.iter().find(|r| r.id == id).unwrap().at_mi
        };
        // On US-385 a parallel railway enters range before the bridge.
        // Let the sim draw that first, then request a train on the bridge.
        let over = name == "us385";
        let start = if grade {
            71.6
        } else if over {
            at - 1.08
        } else {
            (at - 0.75).max(0.0)
        };
        rig.prepare(45.0, Some(10));
        rig.app.ctx.settings.lane_keeping = "full".into();
        rig.app.ctx.settings.destination_approach_assist = true;
        rig.app.ctx.settings.trains_volume = 0.65;
        rig.app.ctx.settings.driving_speech = "urgent_only".into();
        rig.app
            .ctx
            .settings
            .set_listening_mode(ListeningMode::Headphones);
        rig.drive.trip.position_mi = start;
        rig.drive.enforcement_prev_mi = start;
        rig.drive.trip.settle_road_behind();
        rig.drive.trip.settle_calls_in_hand();
        rig.drive.reset_trains();

        rig.drive.engage_cruise(&mut rig.app.ctx, 45.0, false);
        let (offline, mut backend) = Offline::open(OutputWidth::default());
        let starts = Rc::new(RefCell::new(Vec::new()));
        let log = Rc::clone(&starts);
        backend.set_key_filter(Some(Box::new(move |key| {
            if key.starts_with("train/") {
                log.borrow_mut().push(key.to_owned());
            }
            true
        })));
        let mut engine = AudioEngine::with_backend(Box::new(backend));
        engine.set_listening_mode(ListeningMode::Headphones);
        engine.select_truck_engine("interstate_condo");
        engine.engine_start_with(false);
        rig.app.ctx.audio = Box::new(engine);
        #[cfg(feature = "agent-server")]
        let _ears = crate::agent_server::install_ears(&mut rig.app);
        let mut samples = Vec::new();
        let mut heard_separation = false;
        let mut held = false;
        let mut stopped = None;
        let mut released = false;
        let mut resumed = false;
        let damage = rig.drive.trip.truck.damage_pct;
        let mut log = String::from("seconds,mile,mph,holding,cruise,target_distance_ft,sources\n");
        for tick in 0..3600 {
            if tick == usize::from(over) {
                rig.drive.trip.stage_train("due", None, None).unwrap();
            }
            rig.step(1, 0.05, None);
            rig.app.ctx.audio.update(0.05);
            samples.extend(offline.render(2400));
            let trip = &rig.drive.trip;
            heard_separation |= trip.train_scene().sources.iter().any(|s| {
                if over {
                    s.place.on_bridge
                } else {
                    s.place.cover == ff_core::sim::trains::scene::Cover::Below
                }
            });
            let mph = trip.truck.speed_mph();
            let distance = (at - trip.position_mi) * 5280.0;
            assert!(!rig.drive.train_sounds_audible);
            if trip.rail_holding() {
                held = true;
                assert!(grade && distance > 0.0);
                if mph < 0.5 {
                    stopped = Some(distance);
                }
            } else if held {
                released = true;
                resumed |= mph > 5.0 && rig.drive.cruise_mph.is_some();
            }
            use std::fmt::Write as _;
            writeln!(
                log,
                "{:.2},{:.6},{:.2},{},{},{:.1},{}",
                tick as f64 * 0.05,
                trip.position_mi,
                mph,
                trip.rail_holding(),
                rig.drive.cruise_mph.is_some(),
                distance,
                trip.train_scene().sources.len()
            )
            .unwrap();
            if trip.position_mi > at + 0.45 && (!grade || resumed) {
                break;
            }
        }
        let path = std::path::PathBuf::from(std::env::var_os("FREIGHT_FATE_AUDIT_DIR").unwrap());
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join(format!("{name}.csv")), log).unwrap();
        let calls = rig.said("Train at the crossing.");
        let starts = starts.borrow();
        eprintln!("{id} at {at:.3}, stopped {stopped:?}, released {released}, resumed {resumed}, calls {calls}, starts {}, {}",starts.len(),rig.drive.trains_status_line());
        save_render(name, &samples);
        assert!(!starts.is_empty());
        assert_eq!(rig.drive.trip.truck.damage_pct, damage);
        assert_eq!(rig.said("The train hit the truck."), 0);
        assert!(rig.drive.trip.position_mi > at);
        let gates = starts
            .iter()
            .filter(|key| key.contains("crossing_gate"))
            .count();
        assert_eq!(gates, if grade { 2 } else { 0 });
        if grade {
            assert!(stopped.is_some() && released && resumed);
            assert_eq!(calls, 1);
            assert!(starts.iter().any(|key| key.contains("horn_")));
            assert!(starts.iter().any(|key| key.contains("crossing_ebell")));
        } else {
            assert!(heard_separation, "no sound from {id}");
            assert!(!held && calls == 0);
            if over {
                assert!(starts.iter().any(|key| key.contains("overhead_loop")));
            }
            assert!(!starts.iter().any(|key| key.contains("crossing_")));
        }
    }
}
