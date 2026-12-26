use std::cell::{Cell, RefCell};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ff_core::cab_sounds::WIND_RUSH_KEY;
use ff_core::models::jobs::{Job, CARGO_CATALOG};
use ff_core::models::profile::Profile;
use ff_core::sim::cab::{Window, Wipers, GLASS_TRAVEL_S};
use ff_core::sim::turbo::TURBO_SPOOL_KEY;
use ff_core::sim::weather::WeatherKind;
use ff_core::wav::pcm16_wav;

use super::{Offline, OutputWidth, RATE};
use crate::app::testing::TestApp;
use crate::app::GameContext;
use crate::audio::{Audio, AudioEngine, AudioView, HearkenBackend};
use crate::states::base::{InputEvent, Key};
use crate::states::driving::DrivingState;
use crate::states::driving_core::DRIVE_PHASE_DELIVERY;

const FRAME_RATE: usize = 60;
const DT: f64 = 1.0 / FRAME_RATE as f64;
const BLOCK: usize = RATE as usize / FRAME_RATE;

fn audit_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("FREIGHT_FATE_AUDIT_DIR")?);
    std::fs::create_dir_all(&dir).expect("create cab control audit directory");
    Some(dir)
}

struct CabAudition {
    offline: Offline,
    app: TestApp,
    drive: DrivingState,
    sample: Rc<Cell<usize>>,
    events: Rc<RefCell<Vec<(usize, &'static str)>>>,
    frames: Vec<[f32; 2]>,
}

impl CabAudition {
    fn new(keys: &'static [&'static str]) -> Self {
        Self::for_truck(keys, None)
    }

    fn for_truck(keys: &'static [&'static str], truck: Option<&str>) -> Self {
        let (mut app, drive) = stage_drive();
        let (offline, mut backend) = Offline::open(OutputWidth::default());
        let sample = Rc::new(Cell::new(0));
        let events = Rc::new(RefCell::new(Vec::new()));
        let (clock, tape) = (Rc::clone(&sample), Rc::clone(&events));
        backend.set_key_filter(Some(Box::new(move |key| {
            let Some(&recording) = keys.iter().find(|&&recording| recording == key) else {
                return false;
            };
            tape.borrow_mut().push((clock.get(), recording));
            true
        })));
        let mut engine = AudioEngine::with_backend(Box::new(backend));
        if let Some(truck) = truck {
            engine.select_truck_engine(truck);
        }
        for key in keys {
            assert!(engine.has_asset(key), "missing cab audit recording {key}");
        }
        app.ctx.audio = Box::new(engine);
        Self {
            offline,
            app,
            drive,
            sample,
            events,
            frames: Vec::new(),
        }
    }

    fn until(&mut self, seconds: f64, update: fn(&mut DrivingState, &mut GameContext, f64)) {
        let target = (seconds * f64::from(RATE)).round() as usize;
        while self.frames.len() < target {
            update(&mut self.drive, &mut self.app.ctx, DT);
            self.app.ctx.audio.update(DT);
            self.frames.extend(self.offline.render(BLOCK));
            self.sample.set(self.frames.len());
        }
        assert_eq!(self.frames.len(), target);
    }

    fn assert_audible(&self, first: usize, last: usize, label: &str) {
        let peak = self.frames[first..last]
            .iter()
            .flatten()
            .map(|sample| sample.abs())
            .fold(0.0f32, f32::max);
        assert!(peak > 0.001, "{label} was silent (peak {peak:.5})");
    }

    fn write(&self, dir: &Path, stem: &str, caption: &str) {
        let pcm: Vec<i16> = self
            .frames
            .iter()
            .flatten()
            .map(|sample| (sample.clamp(-1.0, 1.0) * 32767.0).round() as i16)
            .collect();
        std::fs::write(dir.join(format!("{stem}.wav")), pcm16_wav(&pcm, 2, RATE))
            .expect("write cab control audition");
        let mut map = format!("{caption}\n");
        for &(frame, key) in self.events.borrow().iter() {
            writeln!(map, "{:.3} s  {key}", frame as f64 / f64::from(RATE)).unwrap();
        }
        std::fs::write(dir.join(format!("{stem}.txt")), map).expect("write cab control map");
    }
}

const WINDOW_KEYS: &[&str] = &[
    "cab/window_lower_switch",
    "cab/window_lower",
    "cab/window_bottom",
    "cab/window_raise_switch",
    "cab/window_raise",
    "cab/window_seal",
];

#[test]
fn modern_and_older_windows_reverse_using_the_selected_mechanism() {
    use crate::audio::backend::AudioBackend;
    use crate::audio::hearken_clips::FfClips;
    use crate::audio::power_window::PowerWindow;
    use hearken::audio::{Call, RecordingBackend};
    use std::sync::Arc;

    let modern: Arc<[u8]> = pcm16_wav(&vec![1_000; 110_400], 1, RATE).into();
    for truck in ["interstate_condo", "old_longnose"] {
        let (mut app, mut drive) = stage_drive();
        let (backend, tape) = RecordingBackend::new();
        let mut backend = HearkenBackend::with_backend(Box::new(backend));
        backend.select_truck_engine(truck);
        if truck == "interstate_condo" {
            backend.power_window = PowerWindow::load_with(|_| Some(Arc::clone(&modern)));
        }
        backend.set_engine_voice_mode(ff_core::settings::EngineVoiceMode::Classic);
        app.ctx.audio = Box::new(AudioEngine::with_backend(Box::new(backend)));

        drive.handle_key_event(&mut app.ctx, &InputEvent::key(Key::Z));
        drive.update_cab_audio(&mut app.ctx, 0.65);
        assert!((0.1..0.9).contains(&drive.cab.glass()));
        drive.handle_key_event(&mut app.ctx, &InputEvent::key(Key::Z));
        drive.update_cab_audio(&mut app.ctx, 0.7);
        assert_eq!(drive.cab.window(), Window::Up);

        let mut plays = Vec::new();
        for call in tape.calls() {
            if let Call::Play {
                key,
                clip: Some(bytes),
                ..
            } = call
            {
                if WINDOW_KEYS.contains(&key.as_str()) {
                    if truck == "interstate_condo" {
                        assert_eq!(bytes, modern, "{key}");
                    } else {
                        assert_eq!(bytes, FfClips::sfx(&key).unwrap().0, "{key}");
                    }
                    plays.push(key);
                }
            }
        }
        assert_eq!(
            plays,
            [
                "cab/window_lower_switch",
                "cab/window_lower",
                "cab/window_raise_switch",
                "cab/window_raise",
                "cab/window_seal",
            ]
        );
        let motor = tape.channel_of("cab/window_lower").unwrap();
        assert!(tape.calls().contains(&Call::Stop {
            channel: motor,
            fade_ms: 25
        }));
        assert_eq!(tape.last_mix(motor).unwrap().pan, -0.5);
    }
}

#[test]
fn render_window_mechanisms_when_requested() {
    let Some(dir) = audit_dir() else {
        return;
    };
    let dir = dir.join("window_mechanisms");
    std::fs::create_dir_all(&dir).unwrap();
    for (truck, electric) in [("old_longnose", false), ("interstate_condo", true)] {
        let mut audit = CabAudition::for_truck(WINDOW_KEYS, Some(truck));
        assert_eq!(
            crate::audio::power_window::PowerWindow::load(truck).is_some(),
            electric,
            "{truck}: install the full recorded window set before this audition",
        );
        let update = DrivingState::update_cab_audio;
        for (time, end) in [(0.5, Window::Down), (3.0, Window::Up)] {
            audit.until(time, update);
            audit
                .drive
                .handle_key_event(&mut audit.app.ctx, &InputEvent::key(Key::Z));
            audit.until(time + 2.25, update);
            assert_eq!(audit.drive.cab.window(), end);
        }
        audit.until(5.5, update);
        audit
            .drive
            .handle_key_event(&mut audit.app.ctx, &InputEvent::key(Key::Z));
        audit.until(6.25, update);
        audit
            .drive
            .handle_key_event(&mut audit.app.ctx, &InputEvent::key(Key::Z));
        audit.until(8.0, update);
        assert_eq!(audit.drive.cab.window(), Window::Up);
        audit.write(
            &dir,
            truck,
            "Full down at 0.50 s, full up at 3.00 s, lower at 5.50 s, reverse at 6.25 s.",
        );
    }
}

pub(super) fn stage_drive() -> (TestApp, DrivingState) {
    let mut app = TestApp::new();
    let mut profile = Profile::named_in("Cab audio audit", "Buffalo");
    profile.tutorial_done = true;
    app.ctx.profile = Some(profile);
    let route = app
        .ctx
        .world
        .supported_route("Buffalo", "Rochester", None)
        .expect("route lookup")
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
    drive.trip.truck.velocity_mps = 0.0;
    drive.trip.truck.engine_on = false;
    drive.trip.weather.current = WeatherKind::Clear;
    drive.cab.set_window(false);
    app.ctx.settings.auto_wipers = false;
    app.ctx.settings.auto_climate = false;

    (app, drive)
}

#[test]
fn render_driver_window_travel_when_requested() {
    let Some(dir) = audit_dir() else {
        return;
    };
    const KEYS: &[&str] = &[
        "cab/window_lower_switch",
        "cab/window_lower",
        "cab/window_bottom",
        "cab/window_raise_switch",
        "cab/window_raise",
        "cab/window_seal",
    ];
    let mut audit = CabAudition::new(KEYS);
    let update = DrivingState::update_cab_audio;
    assert_eq!(audit.drive.cab.window(), Window::Up);
    for (pressed, stop_position) in [(0.5, Window::Down), (5.0, Window::Up)] {
        audit.until(pressed, update);
        audit
            .drive
            .handle_key_event(&mut audit.app.ctx, &InputEvent::key(Key::Z));
        audit.until(pressed + GLASS_TRAVEL_S + 0.5, update);
        assert_eq!(audit.drive.cab.window(), stop_position);
    }
    audit.until(10.0, update);
    let events = audit.events.borrow();
    let heard: Vec<_> = events.iter().map(|&(_, key)| key).collect();
    assert_eq!(heard, KEYS);
    for &[(press, switch), (travel, motor), (stop, end)] in events.as_chunks::<3>().0 {
        assert_eq!(press, travel, "switch and motor should start together");
        let motion = (stop - press) as f64 / f64::from(RATE);
        assert!((motion - GLASS_TRAVEL_S).abs() <= DT + 1e-9);
        audit.assert_audible(press, press + RATE as usize / 5, switch);
        audit.assert_audible(travel + RATE as usize / 4, stop - BLOCK, motor);
        audit.assert_audible(stop + BLOCK * 2, stop + RATE as usize / 4, end);
    }
    audit.write(
        &dir,
        "driver_window_travel",
        "Parked cab. Driver's window down at 0.50 s and up at 5.00 s.",
    );
}

#[test]
fn render_steering_signals_when_requested() {
    let Some(dir) = audit_dir() else {
        return;
    };
    const KEYS: &[&str] = &[
        "action/signal_engage",
        "vehicle/turn_signal",
        "vehicle/turn_signal_off",
    ];
    let mut audit = CabAudition::new(KEYS);
    audit.app.ctx.settings.lane_keeping = "off".to_owned();
    audit.drive.trip.truck.velocity_mps = 25.0;
    let update = DrivingState::update_steering_lane_cue;
    for (start, release, direction) in [(0.5, 3.5, -1.0), (5.0, 8.0, 1.0)] {
        audit.until(start, update);
        audit.drive.lane.steering = direction;
        audit.drive.lane.offset = direction * 0.6;
        audit.until(release, update);
        audit.drive.lane.steering = 0.0;
    }
    audit.until(10.0, update);
    let events = audit.events.borrow();
    let heard: Vec<_> = events.iter().map(|&(_, key)| key).collect();
    let mut signals = heard.split_inclusive(|&key| key == "vehicle/turn_signal_off");
    for _ in 0..2 {
        let signal = signals.next().expect("complete signal sequence");
        assert_eq!(signal.first(), Some(&"action/signal_engage"));
        assert_eq!(signal.last(), Some(&"vehicle/turn_signal_off"));
        assert!(signal.len() >= 4);
        assert!(signal[1..signal.len() - 1]
            .iter()
            .all(|&key| key == "vehicle/turn_signal"));
    }
    assert!(signals.next().is_none());
    for &(frame, key) in events.iter() {
        audit.assert_audible(frame, frame + RATE as usize / 5, key);
    }
    audit.write(
        &dir,
        "steering_signals",
        "Sustained left steering 0.50–3.50 s, right 5.00–8.00 s. No engine bed.",
    );
}

#[test]
fn driving_window_changes_the_driver_mix_and_keeps_exterior_beds_and_wipers() {
    use hearken::audio::RecordingBackend;

    const WORLD: [&str; 6] = [
        "vehicle/road",
        "vehicle/tread_hum",
        "vehicle/tire_spray",
        "weather/rain_heavy",
        "weather/wind",
        TURBO_SPOOL_KEY,
    ];
    let (mut app, mut drive) = stage_drive();
    let (backend, recording) = RecordingBackend::new();
    app.ctx.audio = Box::new(AudioEngine::with_backend(Box::new(
        HearkenBackend::with_backend(Box::new(backend)),
    )));
    drive.radio.enabled = false;
    drive.trip.weather.current = WeatherKind::HeavyRain;
    drive.cab.set_wipers(Wipers::Low);
    let truck = &mut drive.trip.truck;
    truck.start_engine();
    truck.set_air_ready(false);
    truck.transmission.gear = truck.transmission.num_gears();
    truck.transmission.clutch = 0.0;
    truck.velocity_mps = 27.0;
    truck.throttle = 1.0;
    truck.rpm = 1_480.0;
    assert!(truck.transmitted_load() > 0.5);

    let tick = |drive: &mut DrivingState, app: &mut TestApp, count| {
        for _ in 0..count {
            drive.update_audio(&mut app.ctx, 0.1);
            app.ctx.audio.update(0.1);
        }
    };
    let snapshot = || {
        WORLD.map(|key| {
            let channel = recording
                .channel_of(key)
                .unwrap_or_else(|| panic!("missing {key}"));
            (channel, recording.last_mix(channel).unwrap().gain)
        })
    };
    let press_z = |drive: &mut DrivingState, app: &mut TestApp| {
        drive.handle_key_event(&mut app.ctx, &InputEvent::key(Key::Z));
        tick(drive, app, 23);
    };
    tick(&mut drive, &mut app, 140);
    let driver_closed = snapshot();
    press_z(&mut drive, &mut app);
    assert_eq!(drive.cab.window(), Window::Down);
    let driver_open = snapshot();
    for (key, ((_, closed), (_, open))) in WORLD
        .into_iter()
        .zip(driver_closed.into_iter().zip(driver_open))
    {
        assert!(
            closed > 0.01 && open > closed * 1.15,
            "{key}: {closed} to {open}"
        );
    }

    for view in [AudioView::Hood, AudioView::Chase] {
        drive.cycle_audio_view(&mut app.ctx);
        assert_eq!(drive.audio_view, view);
        let first_event = recording.played().len();
        tick(&mut drive, &mut app, 4);
        let exterior = snapshot();
        press_z(&mut drive, &mut app);
        assert_eq!(drive.cab.window(), Window::Up);
        let after = snapshot();
        press_z(&mut drive, &mut app);
        assert_eq!(drive.cab.window(), Window::Down);
        for (((first_id, before), (after_id, shut)), (restored_id, open)) in
            exterior.into_iter().zip(after).zip(snapshot())
        {
            assert_eq!((after_id, restored_id), (first_id, first_id));
            assert!((before - shut).abs() < 0.0001 && (before - open).abs() < 0.0001);
        }
        let played = recording.played();
        let events = &played[first_event..];
        assert!(
            events.iter().any(|key| key.starts_with("cab/wiper")),
            "{view:?}"
        );
        assert!(
            events.iter().any(|key| key == "cab/window_lower_switch"),
            "{view:?}"
        );
    }
    let exterior_reference = snapshot();
    app.ctx.audio.stop_world();
    drive.forget_stopped_loops();
    drive.trip.truck.velocity_mps = 0.0;
    tick(&mut drive, &mut app, 4);
    assert_eq!(drive.cab.window(), Window::Down);
    assert_eq!(drive.audio_view, AudioView::Chase);
    drive.trip.truck.velocity_mps = 27.0;
    tick(&mut drive, &mut app, 30);
    for ((_, resumed), (_, reference)) in snapshot().into_iter().zip(exterior_reference) {
        assert!(
            (resumed - reference).abs() < 0.003,
            "{resumed} vs {reference}"
        );
    }
    drive.cycle_audio_view(&mut app.ctx);
    tick(&mut drive, &mut app, 4);
    for ((_, restored), (_, expected)) in snapshot().into_iter().zip(driver_open) {
        assert!(
            (restored - expected).abs() < 0.003,
            "{restored} vs {expected}"
        );
    }
}

#[test]
fn render_wet_road_window_views_when_requested() {
    let Some(dir) = audit_dir() else {
        return;
    };
    use ff_core::cab_sounds::register_cab_sounds;
    register_cab_sounds();
    let dir = dir.join("wet_road_window_views");
    std::fs::create_dir_all(&dir).unwrap();
    const KEYS: &[&str] = &[
        "vehicle/road",
        "vehicle/tread_hum",
        "vehicle/tire_spray",
        "weather/rain_heavy",
        "weather/wind",
        WIND_RUSH_KEY,
        "cab/window_lower_switch",
        "cab/window_lower",
        "cab/window_bottom",
    ];
    for (name, view) in [
        ("driver", AudioView::Driver),
        ("hood", AudioView::Hood),
        ("chase", AudioView::Chase),
    ] {
        let mut audit = CabAudition::new(KEYS);
        audit.drive.radio.enabled = false;
        audit.drive.trip.truck.velocity_mps = 27.0;
        audit.drive.trip.weather.current = WeatherKind::HeavyRain;
        audit.drive.audio_view = view;
        audit.app.ctx.audio.set_audio_view(view);
        let update = DrivingState::update_audio;
        audit.until(4.0, update);
        audit
            .drive
            .handle_key_event(&mut audit.app.ctx, &InputEvent::key(Key::Z));
        audit.until(8.0, update);
        assert_eq!(audit.drive.cab.window(), Window::Down);
        audit.write(
            &dir,
            name,
            "Wet interstate at 60 mph in heavy rain. Driver's window lowered at 4 seconds.",
        );
    }
}
