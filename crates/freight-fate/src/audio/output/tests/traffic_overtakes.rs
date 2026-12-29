use std::fmt::Write as _;
use std::path::PathBuf;

use ff_core::models::jobs::{Job, CARGO_CATALOG};
use ff_core::models::profile::Profile;
use ff_core::sim::traffic_manager::TrafficVehicle;

use super::{Offline, OutputWidth, RATE};
use crate::app::testing::TestApp;
use crate::audio::{Audio, AudioEngine, Buses, CH_TRAFFIC_SOUNDS};
use crate::states::driving::DrivingState;
use crate::states::driving_core::DRIVE_PHASE_DELIVERY;
use crate::states::driving_traffic_sounds::{
    traffic_headphone_gain, HeardVehicle, LANE_WIDTH_FT, TRAFFIC_SOUND_PEAK, TRAFFIC_SOUND_REF_FT,
};
use ff_core::settings::ListeningMode;
use ff_core::wav::pcm16_wav;

const CAR_KEY: &str = "traffic/car_loop";
const TRUCK_MPH: f64 = 62.0;
const FT_PER_MILE: f64 = 5280.0;
const FRAME_RATE: usize = 60;
const DT: f64 = 1.0 / FRAME_RATE as f64;
const SECONDS: usize = 10;

#[derive(Clone, Copy)]
struct Overtake {
    name: &'static str,
    truck_lane: i64,
    car_lane: i64,
    car_mph: f64,
}

const PASSES: [Overtake; 2] = [
    Overtake {
        name: "car_overtakes_on_left",
        truck_lane: 0,
        car_lane: 1,
        car_mph: 79.0,
    },
    Overtake {
        name: "truck_overtakes_car_on_right",
        truck_lane: 1,
        car_lane: 0,
        car_mph: 45.0,
    },
];

impl Overtake {
    fn drive(self, app: &mut TestApp) -> DrivingState {
        let mut profile = Profile::named_in("Traffic audit", "Buffalo");
        profile.tutorial_done = true;
        app.ctx.profile = Some(profile);
        let route = app
            .ctx
            .world
            .supported_route("Buffalo", "Rochester", None)
            .expect("the world routes")
            .expect("the Thruway route exists");
        let job = Job::new(
            &CARGO_CATALOG["general"],
            12.0,
            "Buffalo",
            "yard",
            "Rochester",
            route.miles(),
            900.0,
            12.0,
        );
        let mut drive = DrivingState::new(
            &mut app.ctx,
            job,
            route,
            Some(99),
            DRIVE_PHASE_DELIVERY,
            Some(10.0),
        );
        drive.trip.set_npc_vehicles(Vec::new());
        drive.trip.truck.velocity_mps = TRUCK_MPH * 0.44704;
        drive.trip.traffic_manager.player_lane = self.truck_lane;
        drive.trip.traffic_manager.vehicles = vec![TrafficVehicle::new(
            "overtaking",
            20.0,
            self.car_mph,
            self.car_mph,
            -self.car_lane,
            "passing",
            "car",
        )
        .with_lane(self.car_lane)];
        drive
    }

    fn place(self, drive: &mut DrivingState, seconds: f64) -> (f64, HeardVehicle) {
        let pass_seconds = SECONDS as f64 / 2.0;
        let along_mi = (seconds - pass_seconds) * (self.car_mph - TRUCK_MPH) / 3600.0;
        // Fix the lanes and road speeds. The production frame's traffic
        // mixer still derives the relative position, gain and Doppler.
        drive.trip.position_mi = 20.0 + seconds * TRUCK_MPH / 3600.0;
        drive.trip.traffic_manager.vehicles[0].position_mi = drive.trip.position_mi + along_mi;

        let heard = drive.heard_traffic();
        assert_eq!(heard.len(), 1);
        let vehicle = heard.into_iter().next().unwrap();
        assert_eq!(vehicle.key, CAR_KEY);
        let side = (self.truck_lane - self.car_lane) as f64;
        assert!(vehicle.pan * side > 0.0, "{vehicle:?}");
        assert!(vehicle.azimuth * side > 0.0, "{vehicle:?}");
        if along_mi > 0.0 {
            assert!(vehicle.azimuth.abs() < 90.0, "{vehicle:?}");
        } else if along_mi < 0.0 {
            assert!(vehicle.azimuth.abs() > 90.0, "{vehicle:?}");
        } else {
            assert_eq!(vehicle.azimuth, 90.0 * side);
        }
        (along_mi * FT_PER_MILE, vehicle)
    }
}

#[test]
fn same_direction_overtakes_keep_their_lane_and_change_front_back() {
    let mut app = TestApp::new();
    for pass in PASSES {
        let mut drive = pass.drive(&mut app);
        let log = app.record_audio();
        let fifty_ft_seconds = 50.0 * 3600.0 / (FT_PER_MILE * (pass.car_mph - TRUCK_MPH).abs());
        let [approach, near_first, level, near_last, depart] = [
            0.0,
            5.0 - fifty_ft_seconds,
            5.0,
            5.0 + fifty_ft_seconds,
            10.0,
        ]
        .map(|seconds| {
            let (_, heard) = pass.place(&mut drive, seconds);
            drive.update_traffic_sounds(&mut app.ctx, DT);
            let recorded = log.borrow();
            let slot = &recorded.loops[&CH_TRAFFIC_SOUNDS[0]];
            assert_eq!(slot.key, CAR_KEY);
            assert_eq!(slot.pan, heard.pan);
            assert_eq!(slot.rate, heard.rate);
            let gain = heard.effective_gain(1.0);
            assert!((slot.volume - gain).abs() < 1e-9);
            heard
        });
        assert!(approach.rate > level.rate && level.rate > depart.rate);
        assert!(level.distance_ft < approach.distance_ft.min(depart.distance_ft));
        let peak = level.effective_gain(1.0);
        assert!((peak - TRAFFIC_SOUND_PEAK).abs() < 1e-9);
        assert!(
            peak > near_first
                .effective_gain(1.0)
                .max(near_last.effective_gain(1.0))
        );
        // Even the car ahead, without trailer attenuation, must already
        // be receding at 50 feet. Check before either ear is panned.
        for near in [near_first, near_last] {
            assert!(near.volume > 0.0 && near.volume < peak);
        }
        let boundary_ft = (TRAFFIC_SOUND_REF_FT.powi(2) - LANE_WIDTH_FT.powi(2)).sqrt();
        let boundary_time = boundary_ft * 3600.0 / (FT_PER_MILE * (pass.car_mph - TRUCK_MPH).abs());
        let (_, boundary) = pass.place(&mut drive, 5.0 + boundary_time);
        assert!((boundary.distance_ft - TRAFFIC_SOUND_REF_FT).abs() < 1e-8);
        assert!(boundary.effective_gain(1.0) > depart.effective_gain(1.0));
        assert!(depart.effective_gain(1.0) > 0.0);
        for distant in [approach, boundary, depart] {
            let legacy = distant.volume * traffic_headphone_gain(distant.pan);
            assert!((distant.effective_gain(1.0) - legacy).abs() < 1e-9);
        }
        assert!((level.effective_gain(1.1) - peak * 1.1).abs() < 1e-9);
    }
}

#[test]
fn render_same_direction_overtakes_when_requested() {
    let Some(dir) = std::env::var_os("FREIGHT_FATE_AUDIT_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir).join("traffic_overtakes");
    std::fs::create_dir_all(&dir).expect("create overtaking audit directory");
    let buses = Buses::new();
    let mut map = format!(
        "10 s continuous overtakes at default master {:.2} and SFX {:.2}.\n\
         Player truck: {TRUCK_MPH:.0} mph. Only the passing car source is enabled.\n\
         Longitudinal distance is positive ahead. Azimuth: 0 front, 180 rear, negative left.\n\
         Gain is after production distance, rear attenuation and close-pass pan compensation; before buses.\n",
        buses.master, buses.sfx,
    );
    for pass in PASSES {
        writeln!(
            map,
            "\n{}: car {:.0} mph ({CAR_KEY})",
            pass.name, pass.car_mph
        )
        .unwrap();
        for (mode, label) in [
            (ListeningMode::Headphones, "headphones"),
            (ListeningMode::Speakers, "speakers"),
            (ListeningMode::Mono, "mono"),
        ] {
            let mut app = TestApp::new();
            let mut drive = pass.drive(&mut app);
            let (offline, mut backend) = Offline::open(OutputWidth::default());
            backend.set_key_filter(Some(Box::new(|key| key == CAR_KEY)));
            let mut engine = AudioEngine::with_backend(Box::new(backend));
            assert!(engine.has_asset(CAR_KEY), "missing authored clip {CAR_KEY}");
            engine.set_listening_mode(mode);
            // Settle the output mode during silence before starting the car.
            offline.render(RATE as usize / 10);
            app.ctx.audio = Box::new(engine);

            let mut frames = Vec::with_capacity(RATE as usize * SECONDS);
            for step in 0..=SECONDS * FRAME_RATE {
                let seconds = step as f64 * DT;
                let (along_ft, heard) = pass.place(&mut drive, seconds);
                if mode == ListeningMode::Headphones && step % (FRAME_RATE / 2) == 0 {
                    let gain = heard.effective_gain(1.0);
                    writeln!(
                        map,
                        "{seconds:5.2} s  along {along_ft:+6.1} ft  range {:5.1} ft  azimuth {:+6.1}°  pan {:+.3}  gain {gain:.3}  rate {:.3}",
                        heard.distance_ft, heard.azimuth, heard.pan, heard.rate,
                    )
                    .unwrap();
                }
                if step == SECONDS * FRAME_RATE {
                    break;
                }
                drive.update_traffic_sounds(&mut app.ctx, DT);
                app.ctx.audio.update(DT);
                frames.extend(offline.render(RATE as usize / FRAME_RATE));
            }
            let middle = &frames[RATE as usize * 9 / 2..RATE as usize * 11 / 2];
            let energy = |ear: usize| middle.iter().map(|frame| frame[ear].powi(2)).sum::<f32>();
            assert!(
                energy(0) > 0.001 && energy(1) > 0.001,
                "{} {label} silent",
                pass.name
            );
            if mode == ListeningMode::Mono {
                assert!(frames
                    .iter()
                    .all(|[left, right]| (left - right).abs() < 1e-6));
            } else {
                let near = usize::from(pass.car_lane < pass.truck_lane);
                assert!(
                    energy(near) > energy(1 - near),
                    "{} {label} on the wrong side",
                    pass.name
                );
            }
            let pcm: Vec<i16> = frames
                .into_iter()
                .flatten()
                .map(|sample| (sample.clamp(-1.0, 1.0) * 32767.0).round() as i16)
                .collect();
            std::fs::write(
                dir.join(format!("{}_{label}.wav", pass.name)),
                pcm16_wav(&pcm, 2, RATE),
            )
            .expect("write overtaking audition");
        }
    }
    std::fs::write(dir.join("positions.txt"), map).expect("write overtaking listening map");
}
