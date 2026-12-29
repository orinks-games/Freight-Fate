//! Cab equipment audio follows real power and thermostat changes at the wheel.

use ff_core::cab_sounds::FAN_KEY;
use ff_core::sim::cab::FanSpeed;
use ff_core::sim::vehicle::{ReeferMode, TruckState};

use crate::audio::{
    Audio, CH_APU, CH_APU_TRANSITION, CH_CAB_FAN, CH_REEFER, CH_REEFER_COMPRESSOR, CH_REEFER_ENGAGE,
};

const LOOP_FADE_MS: u32 = 400;
const APU_FIRE_S: f64 = 1.05;
const BLOWER_CHANGE_S: f64 = 0.34;
const APU_START: &str = "vehicle/apu_start";
const APU_STOP: &str = "vehicle/apu_stop";
const REEFER_ENGAGE: &str = "vehicle/reefer_engage";

#[derive(Debug, Default, PartialEq)]
enum Apu {
    // The first listen can join a truck loaded from a save or come from a menu.
    #[default]
    Unobserved,
    Off,
    Cranking(f64),
    Running,
}

#[derive(Debug)]
struct Blower {
    current: (f64, f64),
    from: (f64, f64),
    target: FanSpeed,
    elapsed: f64,
}

impl Blower {
    fn new(target: FanSpeed, mix: (f64, f64)) -> Self {
        Self {
            current: mix,
            from: mix,
            target,
            elapsed: BLOWER_CHANGE_S,
        }
    }

    fn follow(&mut self, target: FanSpeed, mix: (f64, f64), dt: f64) -> (f64, f64) {
        if self.target != target {
            self.target = target;
            self.from = self.current;
            self.elapsed = 0.0;
        }
        self.elapsed = (self.elapsed + dt).min(BLOWER_CHANGE_S);
        let progress = self.elapsed / BLOWER_CHANGE_S;
        self.current = (
            self.from.0 + (mix.0 - self.from.0) * progress,
            self.from.1 + (mix.1 - self.from.1) * progress,
        );
        self.current
    }
}

#[derive(Debug, Default)]
pub(crate) struct CabEquipmentAudio {
    apu: Apu,
    compressor: Option<bool>,
    blower: Option<Blower>,
}

impl CabEquipmentAudio {
    /// Only the confirmed APU switch plays a starter. Loading an already
    /// powered truck just joins its steady loop.
    pub(crate) fn apu_switched(&mut self, audio: &mut dyn Audio, on: bool) {
        if on {
            audio.stop_loop_with(CH_APU_TRANSITION, 0);
            if audio.has_asset(APU_START) {
                audio.start_tracked_once(CH_APU_TRANSITION, APU_START, 0.35);
                self.apu = Apu::Cranking(APU_FIRE_S);
            } else {
                self.apu = Apu::Running;
            }
        } else {
            self.stop_apu(audio);
        }
    }

    fn stop_apu(&mut self, audio: &mut dyn Audio) {
        audio.stop_loop_with(CH_APU_TRANSITION, 0);
        // A crank cut before the engine catches has no running diesel to
        // wind down. Once caught, the shutdown replaces the starter tail.
        if !matches!(self.apu, Apu::Off | Apu::Cranking(_)) && audio.has_asset(APU_STOP) {
            audio.stop_loop_with(CH_APU, 45);
            audio.start_tracked_once(CH_APU_TRANSITION, APU_STOP, 0.35);
        } else {
            audio.stop_loop_with(CH_APU, LOOP_FADE_MS);
        }
        self.apu = Apu::Off;
    }

    /// A player's own restart arms the next real compressor engagement.
    pub(crate) fn reefer_switched(&mut self, audio: &mut dyn Audio) {
        audio.stop_loop_with(CH_REEFER_ENGAGE, 0);
        self.compressor = Some(false);
    }

    pub(crate) fn suspend(&mut self, audio: &mut dyn Audio) {
        if self.apu != Apu::Unobserved || self.compressor.is_some() {
            audio.stop_loop_with(CH_APU_TRANSITION, 35);
            audio.stop_loop_with(CH_REEFER_ENGAGE, 35);
            self.apu = Apu::Unobserved;
            self.compressor = None;
        }
    }

    pub(crate) fn sync(
        &mut self,
        audio: &mut dyn Audio,
        truck: &TruckState,
        fan: FanSpeed,
        dt: f64,
    ) {
        let dt = dt.max(0.0);
        match (&mut self.apu, truck.apu_on) {
            (Apu::Cranking(remaining), true) => {
                *remaining -= dt;
                if *remaining <= 0.0 {
                    self.apu = Apu::Running;
                }
            }
            (Apu::Unobserved | Apu::Off, true) => self.apu = Apu::Running,
            (Apu::Cranking(_) | Apu::Running, false) => self.stop_apu(audio),
            (Apu::Unobserved, false) => self.apu = Apu::Off,
            _ => {}
        }

        sync_loop(
            audio,
            CH_APU,
            "vehicle/apu_diesel",
            0.235,
            self.apu == Apu::Running,
        );
        sync_loop(
            audio,
            CH_REEFER,
            "vehicle/reefer_unit",
            0.18,
            truck.reefer_on,
        );
        let working = truck.reefer_on
            && matches!(
                truck.reefer_mode(),
                ReeferMode::Cooling | ReeferMode::Heating
            );
        if self.compressor == Some(false) && working && audio.has_asset(REEFER_ENGAGE) {
            audio.start_tracked_once(CH_REEFER_ENGAGE, REEFER_ENGAGE, 0.22);
        } else if self.compressor == Some(true) && !working {
            audio.stop_loop_with(CH_REEFER_ENGAGE, 35);
        }
        self.compressor = Some(working);
        sync_loop(
            audio,
            CH_REEFER_COMPRESSOR,
            "vehicle/reefer_compressor",
            0.26,
            working,
        );

        match fan.mix().filter(|_| truck.cab_blower_powered()) {
            Some(mix) => {
                let blower = self.blower.get_or_insert_with(|| Blower::new(fan, mix));
                let (gain, rate) = blower.follow(fan, mix, dt);
                audio.start_loop_with(CH_CAB_FAN, FAN_KEY, gain, LOOP_FADE_MS);
                audio.set_loop_rate(CH_CAB_FAN, rate);
            }
            None => {
                audio.stop_loop_with(CH_CAB_FAN, LOOP_FADE_MS);
                self.blower = None;
            }
        }
    }
}

fn sync_loop(audio: &mut dyn Audio, channel: u32, key: &str, gain: f64, running: bool) {
    if running && audio.has_asset(key) {
        audio.start_loop_with(channel, key, gain, LOOP_FADE_MS);
    } else {
        audio.stop_loop_with(channel, LOOP_FADE_MS);
    }
}
