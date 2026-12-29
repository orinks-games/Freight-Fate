//! Opt-in desktop mixer timing. Set FREIGHT_FATE_MIX_PROFILE_DIR and run
//! just profile_drive_mixer with one test thread. This measures work on an
//! offline Kira renderer, excluding the sound device and the rest of the game.
//! Never use wall-clock limits to decide whether a CI run succeeds.

use std::fmt::Write as _;
use std::time::Instant;

use ff_core::settings::ListeningMode;
use ff_core::sim::cab::Wipers;
use ff_core::sim::traffic_manager::TrafficVehicle;
use ff_core::sim::weather::WeatherKind;

use super::{mechanical::rolling_mix, RATE};
use crate::audio::AudioView;

const FRAMES: usize = 256;
const HZ: usize = 60;
const DT: f64 = 1.0 / HZ as f64;
const SECONDS: usize = 22;
const BLOCKS: usize = SECONDS * RATE as usize / FRAMES;

#[test]
fn profile_drive_mixer() {
    let Some(dir) = std::env::var_os("FREIGHT_FATE_MIX_PROFILE_DIR") else {
        return;
    };
    let dir = std::path::Path::new(&dir);
    std::fs::create_dir_all(dir).unwrap();
    for mode in [
        ListeningMode::Headphones,
        ListeningMode::Speakers,
        ListeningMode::Mono,
    ] {
        let (mut app, mut drive, offline) = rolling_mix(mode);
        drive.trip.truck.grade = 0.016;
        drive.trip.set_npc_vehicles(Vec::new());
        drive.trip.traffic_manager.player_lane = 1;
        let speed = drive.trip.truck.speed_mph();
        // Two passes and the pickup ahead stay in earshot throughout the rain.
        let vehicles = [
            ("passing", 2, "car", 4.0),
            ("ahead", 1, "pickup", 0.0),
            ("slow", 0, "suv", -4.0),
        ];
        let mut times = Vec::with_capacity(BLOCKS);
        let mut samples = [0.0; FRAMES * 2];
        let mut next_tick = 0;
        let mut max_voices = 0;
        for block in 0..BLOCKS {
            let frame = block * FRAMES;
            let update = if frame * HZ >= next_tick * RATE as usize {
                let tick = next_tick;
                next_tick += 1;
                let t = tick as f64 * DT;
                let busy = tick >= 6 * HZ;
                if tick == 6 * HZ {
                    drive.trip.weather.current = WeatherKind::HeavyRain;
                    drive.cab.set_wipers(Wipers::High);
                    drive.trip.traffic_manager.vehicles = vehicles
                        .iter()
                        .map(|&(id, lane, kind, delta)| {
                            TrafficVehicle::new(
                                id,
                                20.0,
                                speed + delta,
                                speed + delta,
                                -lane,
                                "passing",
                                kind,
                            )
                            .with_lane(lane)
                        })
                        .collect();
                }
                drive.trip.position_mi = 20.0 + t * speed / 3600.0;
                for (car, &(_, _, _, delta)) in drive
                    .trip
                    .traffic_manager
                    .vehicles
                    .iter_mut()
                    .zip(&vehicles)
                {
                    car.position_mi = drive.trip.position_mi
                        + if delta == 0.0 {
                            0.018
                        } else {
                            (t - 14.0) * delta / 3600.0
                        };
                }
                let truck = &mut drive.trip.truck;
                truck.throttle = truck.hold_throttle();
                truck.update(DT);
                let start = Instant::now();
                let view = match tick / HZ {
                    14..=15 => AudioView::Hood,
                    16..=17 => AudioView::Chase,
                    _ => AudioView::Driver,
                };
                if drive.audio_view != view {
                    drive.audio_view = view;
                    app.ctx.audio.set_audio_view(view);
                }
                drive.update_audio(&mut app.ctx, DT);
                let drive_time = start.elapsed();
                drive.update_traffic_sounds(&mut app.ctx, DT);
                let traffic_time = start.elapsed() - drive_time;
                app.ctx.audio.update(DT);
                let elapsed = start.elapsed();
                if busy {
                    max_voices = max_voices.max(drive.traffic_sounds.iter().flatten().count());
                }
                Some((elapsed, drive_time, traffic_time))
            } else {
                None
            };
            let start = Instant::now();
            offline.render_into(&mut samples);
            let elapsed = start.elapsed();
            let peak = samples.iter().map(|v| v.abs()).fold(0.0f32, f32::max);
            assert!(samples.iter().all(|s| s.is_finite()) && peak < 1.0);
            if mode == ListeningMode::Mono {
                assert!(samples.as_chunks::<2>().0.iter().all(|[l, r]| l == r));
            }
            times.push((frame, update, elapsed, peak));
        }
        assert_eq!(max_voices, 3, "the profile needs all three traffic slots");
        assert_eq!(drive.cab.wipers(), Wipers::High);
        assert!(times.iter().any(|row| row.3 > 0.01));
        let mut csv = String::from("frame,update_ns,render_ns,peak,drive_ns,traffic_ns\n");
        for (frame, update, render, peak) in times {
            let (total, drive, traffic) = update.unwrap_or_default();
            writeln!(
                csv,
                "{frame},{},{},{peak:.6},{},{}",
                total.as_nanos(),
                render.as_nanos(),
                drive.as_nanos(),
                traffic.as_nanos()
            )
            .unwrap();
        }
        std::fs::write(dir.join(format!("mixer-{mode:?}.csv")), csv).unwrap();
    }
}
