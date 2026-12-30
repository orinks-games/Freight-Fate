//! The simulation owns timing, including quiet zones and gaps between blasts.
//! Render only sources it supplied. No road or train is invented by this mixer.
use ff_core::settings::ListeningMode;
use ff_core::sim::trains::{
    route::Warning,
    scene::{
        BellKind, CarsBand, Cover, Event, EventKind, HornModel, Place, Service, SoundScene,
        SourceKind,
    },
};
use hearken::audio::{Bus, HeadphoneSource, Insert, LoopRegion, Sound, Start};
use EventKind::*;
use SourceKind::*;

use super::HearkenBackend;

#[derive(Debug, Default, Copy, Clone, PartialEq, Eq)]
pub enum Traction {
    #[default]
    TwoStroke,
    FourStroke,
    Electric,
}

/// The v1 contract has no traction field. The driving hook defaults to
/// two-stroke power. Only use another bank when the caller knows the type.
#[derive(Default, Clone, Copy)]
pub struct TrainMix {
    pub window: f64,
    pub volume: f64,
    pub traction: Traction,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Bed(SourceKind),
    Shot(EventKind),
    Release,
}
use Kind::*;

#[derive(Clone, Copy)]
struct Layer {
    owner: u32,
    kind: Kind,
    key: &'static str,
    pos: Position,
    gain: f32,
}

const LIMIT: usize = 24;
const BUS: Bus = Bus("train");

struct Voice {
    owner: u32,
    kind: Kind,
    pos: Position,
    key: &'static str,
    sound: Sound,
    ears: HeadphoneSource,
    gain: f32,
    priority: u8,
    looping: bool,
    seen: bool,
}

#[derive(Default)]
pub(super) struct Trains {
    active: Vec<Voice>,
    clack: usize,
    tire: usize,
    volume: f32,
    warning: Option<u32>,
}

#[derive(Clone, Copy)]
struct Position {
    gain: f32,
    pitch: f32,
    pan: f64,
    degrees: f32,
}

impl Position {
    fn new(s: &Place, line: bool) -> Option<Self> {
        let distance = s.ahead_ft.hypot(s.right_ft).hypot(s.up_ft);
        if !distance.is_finite() || !s.closing_mph.is_finite() {
            return None;
        }
        let cover = match s.cover {
            Cover::Tunnel => return None,
            Cover::Town => 0.63,
            Cover::Below => 0.52,
            _ => 1.0,
        };
        let point = 50.0 / distance.max(50.0);
        let gain = if line { point.sqrt() } else { point };
        let angle = s.right_ft.atan2(s.ahead_ft);
        Some(Self {
            gain: (cover * gain) as f32,
            pitch: (1.0 / (1.0 - s.closing_mph.clamp(-300.0, 300.0) / 767.0)).clamp(0.88, 1.12)
                as f32,
            pan: angle.sin(),
            degrees: angle.to_degrees() as f32,
        })
    }
}

// Model the much greater reach of a warning on the driver's own road.
// Preserve cover, the direction of movement and inverse-distance falloff
// beyond the warning radius. Other railways retain the ordinary point law.
fn warning_position(
    scene: &SoundScene,
    owner: u32,
    kind: SourceKind,
    place: &Place,
    mut pos: Position,
) -> (Position, bool) {
    let crossing = match kind {
        Horn => scene.train(owner).and_then(|t| t.crossing),
        CrossingBell => Some(owner),
        _ => None,
    };
    let on_route = crossing
        .and_then(|id| scene.crossing(id))
        .is_some_and(|c| c.on_route);
    if on_route {
        let radius: f64 = if kind == Horn { 1450.0 } else { 260.0 };
        let d = place.distance_ft();
        pos.gain *= (d.max(50.0) / 50.0 * radius / radius.hypot(d)) as f32;
    }
    (pos, on_route)
}

fn exposure(window: f32, below: bool, warning: bool) -> (f32, f32) {
    if below {
        (0.0, 0.73)
    } else if warning {
        // Keep some horn harmonics and bell attack through closed glass.
        (0.38 + 0.62 * window, (1.0 - window) * 0.58)
    } else {
        (window, (1.0 - window) * 0.73)
    }
}

fn horn_weight(warning: bool) -> f32 {
    if warning {
        1.03
    } else {
        0.52
    }
}

fn priority(kind: Kind) -> u8 {
    match kind {
        Bed(Horn | CrossingBell) => 4,
        Shot(GateDown | GateUp | TireRail) => 3,
        Bed(_) | Release => 2,
        Shot(_) => 1,
    }
}

fn horn_keys(model: HornModel) -> (&'static str, &'static str) {
    match model {
        HornModel::NathanK3la => ("train/horn_ca", "train/horn_ca_sealed"),
        HornModel::LeslieS3l => ("train/horn_s3l", "train/horn_s3l_sealed"),
        HornModel::LeslieS5t => ("train/horn_s5t", "train/horn_s5t_sealed"),
        HornModel::WabcoE2 => ("train/horn_e2", "train/horn_e2_sealed"),
        _ => ("train/horn_us", "train/horn_us_sealed"),
    }
}

fn release(key: &str) -> Option<&'static str> {
    match key {
        "train/horn_us" => Some("train/release_us"),
        "train/horn_us_sealed" => Some("train/release_us_sealed"),
        "train/horn_ca" => Some("train/release_ca"),
        "train/horn_ca_sealed" => Some("train/release_ca_sealed"),
        "train/horn_s3l" => Some("train/release_s3l"),
        "train/horn_s3l_sealed" => Some("train/release_s3l_sealed"),
        "train/horn_s5t" => Some("train/release_s5t"),
        "train/horn_s5t_sealed" => Some("train/release_s5t_sealed"),
        "train/horn_e2" => Some("train/release_e2"),
        "train/horn_e2_sealed" => Some("train/release_e2_sealed"),
        _ => None,
    }
}

impl HearkenBackend {
    pub(super) fn stop_trains(&mut self) {
        self.trains.warning = None;
        for v in self.trains.active.drain(..) {
            self.audio.stop(v.sound, 12);
        }
    }

    pub(super) fn train_levels(&mut self) -> f32 {
        // Limit the sum in busy scenes and leave the speech channel alone.
        let total: f32 = self.trains.active.iter().map(|v| v.gain).sum();
        let trim = self.trains.volume
            * (self.buses.master * self.buses.speech_duck) as f32
            * (1.9 / total.max(1.9));
        for v in &self.trains.active {
            self.audio.set_volume_over(v.sound, v.gain * trim, 24);
        }
        trim
    }

    pub(super) fn train_scene(
        &mut self,
        scene: &SoundScene,
        events: &[Event],
        mix: TrainMix,
    ) -> bool {
        let live = self.output_width.take_live_output() && !self.no_device && !self.opening;
        if !self.enabled || !mix.volume.is_finite() || mix.volume <= 0.0 || !mix.window.is_finite()
        {
            self.stop_trains();
            return false;
        }
        self.trains.volume = mix.volume.min(1.0) as f32;
        let window = if self.powertrain.view() == super::AudioView::Driver {
            mix.window.clamp(0.0, 1.0) as f32
        } else {
            1.0
        };
        self.trains.active.retain_mut(|v| {
            v.seen = false;
            self.audio.is_playing(v.sound)
        });
        for s in &scene.sources {
            let Some(pos) = Position::new(&s.place, s.line_source) else {
                continue;
            };
            if !s.effort.is_finite() {
                continue;
            }
            let train = scene.train(s.owner);
            let (pos, warning) = warning_position(scene, s.owner, s.kind, &s.place, pos);
            let (open, closed) = exposure(window, s.place.cover == Cover::Below, warning);
            let effort = s.effort.clamp(0.0, 1.0) as f32;
            let mut pair = |clear, sealed, weight: f32| {
                for (key, level) in [(clear, open), (sealed, closed)] {
                    self.train_voice(Layer {
                        owner: s.owner,
                        kind: Bed(s.kind),
                        key,
                        pos,
                        gain: pos.gain * weight * level,
                    });
                }
            };
            match s.kind {
                Engine if mix.traction == Traction::Electric => pair(
                    "train/electric_loop",
                    "train/electric_loop_sealed",
                    0.19 + 0.19 * effort,
                ),
                Engine => {
                    pair(
                        "train/loco_idle_loop",
                        "train/loco_idle_loop_sealed",
                        0.26 * (1.0 - effort),
                    );
                    if mix.traction == Traction::FourStroke {
                        pair(
                            "train/loco_four_loop",
                            "train/loco_four_loop_sealed",
                            0.38 * effort,
                        );
                    } else {
                        pair(
                            "train/loco_power_loop",
                            "train/loco_power_loop_sealed",
                            0.38 * effort,
                        );
                    }
                }
                Horn => {
                    let (a, b) = horn_keys(train.map(|f| f.horn).unwrap_or_default());
                    pair(a, b, horn_weight(warning));
                }
                LocoBell => pair("train/loco_bell_loop", "train/loco_bell_loop_sealed", 0.16),
                CrossingBell => {
                    let Some(c) = scene.crossing(s.owner) else {
                        continue;
                    };
                    if c.warning == Warning::Passive {
                        continue;
                    }
                    match c.bell {
                        BellKind::Mechanical => pair(
                            "train/crossing_mechanical_loop",
                            "train/crossing_mechanical_loop_sealed",
                            if warning { 0.46 } else { 0.31 },
                        ),
                        BellKind::Electronic => pair(
                            "train/crossing_ebell_loop",
                            "train/crossing_ebell_loop_sealed",
                            if warning { 0.46 } else { 0.31 },
                        ),
                    }
                }
                Cars if s.place.on_bridge => {
                    pair("train/overhead_loop", "train/overhead_loop_sealed", 0.39)
                }
                Cars if train.is_some_and(|t| t.service == Service::Passenger) => {
                    pair("train/passenger_loop", "train/passenger_loop_sealed", 0.39)
                }
                Cars => match train
                    .map(|t| t.cars_band())
                    .unwrap_or_else(|| CarsBand::for_speed(s.effort * 70.0))
                {
                    CarsBand::Slow => {
                        pair("train/cars_slow_loop", "train/cars_slow_loop_sealed", 0.28)
                    }
                    CarsBand::Mid => {
                        pair("train/cars_mid_loop", "train/cars_mid_loop_sealed", 0.35)
                    }
                    CarsBand::Fast => {
                        pair("train/cars_fast_loop", "train/cars_fast_loop_sealed", 0.39)
                    }
                },
                _ => continue,
            }
        }

        let mut tails = Vec::new();
        self.trains.active.retain(|v| {
            if !v.looping || v.seen {
                return true;
            }
            if v.kind == Bed(Horn)
                && !scene
                    .sources
                    .iter()
                    .any(|s| s.owner == v.owner && s.kind == Horn)
            {
                if let Some(key) = release(v.key) {
                    tails.push(Layer {
                        owner: v.owner,
                        kind: Release,
                        key,
                        pos: v.pos,
                        gain: v.gain,
                    });
                }
            }
            self.audio
                .stop(v.sound, if v.kind == Bed(Horn) { 25 } else { 75 });
            false
        });
        for layer in tails {
            self.train_voice(layer);
        }
        for e in events {
            let Some(mut pos) = Position::new(&e.place, false) else {
                continue;
            };
            if !e.effort.is_finite() {
                continue;
            }
            let mut gain = pos.gain * (0.6 + 0.4 * window);
            let key = match e.kind {
                GateDown | GateUp => {
                    if !scene
                        .crossing(e.owner)
                        .is_some_and(|c| c.warning == Warning::Gates)
                    {
                        continue;
                    }
                    self.trains.active.retain(|v| {
                        if v.owner == e.owner && matches!(v.kind, Shot(GateDown | GateUp)) {
                            self.audio.stop(v.sound, 30);
                            return false;
                        }
                        true
                    });
                    gain *= 0.28;
                    if e.kind == GateDown {
                        "train/crossing_gate_down"
                    } else {
                        "train/crossing_gate_up"
                    }
                }
                Clack => {
                    const BANK: [(&str, &str); 6] = [
                        ("train/axle_clack_1", "train/axle_clack_1_sealed"),
                        ("train/axle_clack_2", "train/axle_clack_2_sealed"),
                        ("train/axle_clack_3", "train/axle_clack_3_sealed"),
                        ("train/axle_clack_4", "train/axle_clack_4_sealed"),
                        ("train/axle_clack_5", "train/axle_clack_5_sealed"),
                        ("train/axle_clack_6", "train/axle_clack_6_sealed"),
                    ];
                    let (dry, filtered) = BANK[self.trains.clack];
                    self.trains.clack = (self.trains.clack + 1) % BANK.len();
                    gain *= 0.35;
                    pos.pitch *= 0.87 + 0.22 * e.effort.clamp(0.0, 1.0) as f32;
                    if e.place.cover == Cover::Below || window < 0.45 {
                        filtered
                    } else {
                        dry
                    }
                }
                TireRail => {
                    const BANK: [&str; 3] = [
                        "train/tire_rail_1",
                        "train/tire_rail_2",
                        "train/tire_rail_3",
                    ];
                    let key = BANK[self.trains.tire];
                    self.trains.tire = (self.trains.tire + 1) % BANK.len();
                    gain = pos.gain * 0.42;
                    key
                }
                _ => continue,
            };
            self.train_voice(Layer {
                owner: e.owner,
                kind: Shot(e.kind),
                key,
                pos,
                gain,
            });
        }
        self.follow_train_tails(scene, window);
        let trim = self.train_levels();
        // The output may stand in for speech only after a real callback has
        // had a chance to play this same crossing's warning. Fail closed on
        // absent assets, ambiguous crossings or a heavily ducked mix.
        let mut crossings = scene.crossings.iter().filter(|c| c.on_route);
        let warning = crossings
            .next()
            .filter(|c| {
                crossings.next().is_none()
                    && self.trains.active.iter().any(|v| {
                        let matches = match v.kind {
                            Bed(CrossingBell) => v.owner == c.owner,
                            Bed(Horn) => {
                                scene.train(v.owner).and_then(|t| t.crossing) == Some(c.owner)
                            }
                            _ => false,
                        };
                        matches && v.gain * trim >= 0.10 && self.audio.is_playing(v.sound)
                    })
            })
            .map(|c| c.owner);
        let heard = live && warning.is_some() && self.trains.warning == warning;
        self.trains.warning = warning;
        heard
    }

    /// A gate follows its signal mast. A horn release follows the locomotive,
    /// even though the simulation correctly stopped listing the horn.
    fn follow_train_tails(&mut self, scene: &SoundScene, window: f32) {
        let headphones = self.listening_mode == ListeningMode::Headphones;
        let mono = self.listening_mode == ListeningMode::Mono;
        for v in &mut self.trains.active {
            let anchor = match v.kind {
                Shot(GateDown | GateUp) => CrossingBell,
                Release => Engine,
                _ => continue,
            };
            let Some(source) = scene
                .sources
                .iter()
                .find(|s| s.kind == anchor && s.owner == v.owner)
            else {
                // The mast leaves the scene just before the motor stops.
                // Preserve its last measured position for the final tail.
                if v.kind != Release {
                    v.gain = if scene.crossing(v.owner).is_some() {
                        0.0
                    } else {
                        v.pos.gain * 0.28 * (0.6 + 0.4 * window)
                    };
                }
                continue;
            };
            let Some(mut pos) = Position::new(&source.place, false) else {
                v.gain = 0.0;
                continue;
            };
            if v.kind == Release {
                let (moving, warning) = warning_position(scene, v.owner, Horn, &source.place, pos);
                pos = moving;
                let (open, closed) = exposure(window, source.place.cover == Cover::Below, warning);
                v.gain = pos.gain
                    * horn_weight(warning)
                    * if v.key.ends_with("_sealed") {
                        closed
                    } else {
                        open
                    };
            } else {
                v.gain = pos.gain * 0.28 * (0.6 + 0.4 * window);
            }
            v.pos = pos;
            if headphones {
                v.ears.set_azimuth(pos.degrees);
            } else {
                v.ears.bypass();
            }
            self.audio.set_pitch_over(v.sound, pos.pitch, 32);
            self.audio.set_pan_over(
                v.sound,
                if headphones || mono {
                    0.0
                } else {
                    pos.pan as f32
                },
                32,
            );
        }
    }

    fn train_voice(&mut self, layer: Layer) {
        let Layer {
            owner,
            kind,
            key,
            pos,
            gain,
        } = layer;
        let looping = matches!(kind, Bed(_));
        let headphones = self.listening_mode == ListeningMode::Headphones;
        let pan = if headphones {
            0.0
        } else {
            self.output_pan(pos.pan)
        };

        if looping {
            if let Some(v) = self
                .trains
                .active
                .iter_mut()
                .find(|v| v.owner == owner && v.key == key)
            {
                v.seen = true;
                v.pos = pos;
                v.gain = gain;
                if headphones {
                    v.ears.set_azimuth(pos.degrees)
                } else {
                    v.ears.bypass()
                }
                self.audio.set_pitch_over(v.sound, pos.pitch, 32);
                self.audio.set_pan_over(v.sound, pan, 32);
                return;
            }
        }
        let rank = priority(kind);
        if self.trains.active.len() >= LIMIT {
            let Some((idx, old)) =
                self.trains
                    .active
                    .iter()
                    .enumerate()
                    .min_by(|(_, a), (_, b)| {
                        a.priority.cmp(&b.priority).then(a.gain.total_cmp(&b.gain))
                    })
            else {
                return;
            };
            if old.priority > rank || (old.priority == rank && old.gain >= gain) {
                return;
            }
            let old = self.trains.active.swap_remove(idx);
            self.audio.stop(old.sound, 20);
        }
        // Hearken snapshots the insert on start. Every source keeps its own
        // handle, including an outgoing tail after a slot is reused.
        let ears = HeadphoneSource::default();
        if headphones {
            ears.set_azimuth(pos.degrees);
        }
        self.audio
            .set_bus_insert(BUS, Some(Insert::Headphones(ears.clone())));
        let start = match key {
            "train/horn_us" | "train/horn_us_sealed" => Start::LOOP.region(LoopRegion::from(1.08)),
            "train/horn_ca" | "train/horn_ca_sealed" => Start::LOOP.region(LoopRegion::from(0.18)),
            "train/horn_s3l" | "train/horn_s3l_sealed" => {
                Start::LOOP.region(LoopRegion::from(23279.0 / 48000.0))
            }
            "train/horn_s5t" | "train/horn_s5t_sealed" => {
                Start::LOOP.region(LoopRegion::from(0.82))
            }
            "train/horn_e2" | "train/horn_e2_sealed" => Start::LOOP.region(LoopRegion::from(0.73)),
            _ if looping => Start::LOOP,
            _ => Start::ONCE,
        };
        // Preserve impact transients. Other sounds rise over the first ramp.
        let initial = if looping {
            0.0
        } else {
            gain * self.trains.volume * (self.buses.master * self.buses.speech_duck) as f32
        };
        let Some(sound) = self.start_sfx(key, BUS, start.pan(pan).pitch(pos.pitch).volume(initial))
        else {
            return;
        };
        self.trains.active.push(Voice {
            owner,
            kind,
            pos,
            key,
            sound,
            ears,
            gain,
            priority: rank,
            looping,
            seen: true,
        });
    }
}

#[cfg(test)]
mod tests;
