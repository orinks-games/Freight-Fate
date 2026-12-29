//! Hold truck speed and load steady while only the road under it changes.
use std::path::Path;

use ff_core::data::pavement::{Pavement, Surface, SurfaceRun, Ways};
use ff_core::data::world_models::{CorridorDetail, Leg, Route};
use ff_core::settings::ListeningMode;
use ff_core::sim::river_crossing::RouteRiver;
use ff_core::sim::road_texture::joints::JointSpan;
use ff_core::sim::road_texture::song::{Grooves, Underfoot};
use ff_core::wav::pcm16_wav;

use super::{mechanical::rolling_mix, RATE};
use crate::audio::{CH_BRIDGE_DECK, CH_TIRE_MATERIAL, CH_WATER_SEALED};
use crate::states::driving::DrivingState;

const HZ: usize = 60;
const DT: f64 = 1.0 / HZ as f64;

fn surface_run(start: f64, end: f64, surface: Surface, built: Option<i64>) -> SurfaceRun {
    SurfaceRun {
        from_mi: start,
        to_mi: end,
        surface,
        ways: Ways::Both,
        iri: None,
        faulting: None,
        inventory_side: false,
        built,
        improved: None,
    }
}

fn road(drive: &mut DrivingState) {
    use Surface::*;
    let pavement = Pavement {
        surface: vec![
            surface_run(0.0, 20.3, Asphalt, None),
            surface_run(20.3, 20.6, ContinuousConcrete, Some(2018)),
            surface_run(20.6, 20.9, JointedPlainConcrete, Some(2018)),
            surface_run(20.9, 21.3, ContinuousConcrete, Some(1997)),
            surface_run(21.3, 22.6, Asphalt, None),
            surface_run(22.6, 23.0, Unpaved, None),
            surface_run(23.0, 80.0, Asphalt, None),
        ],
        mile_scale: 1.0,
        ..Default::default()
    };
    let leg = Leg::new("Buffalo", "Rochester", 80.0, "I-90", "flat", vec![]).with_detail(
        CorridorDetail {
            pavement: Some(pavement),
            ..Default::default()
        },
    );
    drive.trip.route = Route::new(vec!["Buffalo".into(), "Rochester".into()], vec![leg.into()]);
    drive.trip.rivers = vec![RouteRiver {
        at_mi: 21.7,
        to_mi: 22.2,
        ..Default::default()
    }];
    drive.road_texture.spans = vec![JointSpan::water(21.7, 22.2)];
    drive.road_texture.last_mi = 20.0;
    drive.trip.position_mi = 20.0;
    drive.trip.on_ramp = false;
    assert_eq!(
        drive.trip.underfoot_at(21.0),
        Underfoot::Grooved(Grooves::DerivedFromBuildYear)
    );
}

#[test]
fn the_bridge_takes_over_from_the_road_and_ramps_clear_the_material() {
    let (mut app, mut drive) = super::cab_controls::stage_drive();
    let log = app.record_audio();
    road(&mut drive);
    drive.trip.truck.velocity_mps = 26.0;
    for (mile, expected) in [
        (20.1, None),
        (20.4, Some("vehicle/concrete_roll")),
        (20.7, Some("vehicle/concrete_roll")),
        (21.0, Some("vehicle/grooved_roll")),
        (21.4, None),
        (21.8, None),
        (22.7, Some("vehicle/gravel_roll")),
    ] {
        drive.trip.position_mi = mile;
        drive.trip.check_rivers(DT);
        drive.update_audio(&mut app.ctx, DT);
        let tape = log.borrow();
        assert_eq!(
            tape.loops.get(&CH_TIRE_MATERIAL).map(|s| s.key.as_str()),
            expected,
            "mile {mile}"
        );
        assert_eq!(tape.loops.contains_key(&CH_BRIDGE_DECK), mile == 21.8);
        if mile == 21.8 {
            assert!(tape.loops.contains_key(&CH_WATER_SEALED));
        }
    }
    drive.trip.on_ramp = true;
    drive.update_audio(&mut app.ctx, DT);
    assert!(!log.borrow().loops.contains_key(&CH_TIRE_MATERIAL));
}

#[test]
fn render_rolling_surfaces_when_requested() {
    let Some(dir) = std::env::var_os("FREIGHT_FATE_AUDIT_DIR") else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    for (mode, down, name) in [
        (ListeningMode::Headphones, false, "road-cab"),
        (ListeningMode::Headphones, true, "road-open"),
        (ListeningMode::Speakers, false, "road-speakers"),
        (ListeningMode::Mono, false, "road-mono"),
    ] {
        let (mut app, mut drive, offline) = rolling_mix(mode);
        road(&mut drive);
        drive.cab.set_window(down);
        let mut samples = Vec::new();
        // Compressed route miles, real seconds between the steer, drives and trailer.
        for tick in 0..33 * HZ {
            drive.trip.position_mi = 20.0 + 0.1 * tick as f64 * DT;
            drive.trip.check_rivers(DT);
            let truck = &mut drive.trip.truck;
            truck.throttle = truck.hold_throttle();
            truck.update(DT);
            drive.update_audio(&mut app.ctx, DT);
            app.ctx.audio.update(DT);
            for frame in offline.render(RATE as usize / HZ) {
                if mode == ListeningMode::Mono {
                    assert_eq!(frame[0], frame[1]);
                }
                for sample in frame {
                    assert!(sample.is_finite() && sample.abs() < 1.0);
                    samples.push((sample * 32767.0).round() as i16);
                }
            }
        }
        let path = Path::new(&dir).join(format!("{name}.wav"));
        std::fs::write(path, pcm16_wav(&samples, 2, RATE)).unwrap();
    }
}
