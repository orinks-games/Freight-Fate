use std::cell::{Cell, RefCell};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ff_core::models::jobs::{Job, CARGO_CATALOG};
use ff_core::models::profile::Profile;
use ff_core::sim::cab::{Window, GLASS_TRAVEL_S};
use ff_core::sim::weather::WeatherKind;
use ff_core::wav::pcm16_wav;

use super::{Offline, OutputWidth, RATE};
use crate::app::testing::TestApp;
use crate::app::GameContext;
use crate::audio::{Audio, AudioEngine};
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
    for pair in events.chunks_exact(3) {
        let ((press, switch), (travel, motor), (stop, end)) = (pair[0], pair[1], pair[2]);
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
