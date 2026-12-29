//! The Hearken backend's truck engine: stereo cab recordings with bounded
//! RPM tracking, the synchronized ignition handoff, and per-frame updates.

use std::rc::Rc;

use ff_core::audio_fades::Fade;
use ff_core::engine_audio::{IgnitionEvent, IgnitionPlayback};
use hearken::audio::{Bus, LoopRegion, Sound, Start};

use super::assets::{asset_bytes, stereo_engine_available};
use super::backend::Category;
use super::hearken_backend::{bus_of, level, BandRole, EngineBand, HearkenBackend};
use super::hearken_clips::{cab_loop_native, cab_loop_wav, cab_start_frames, CAB_SAMPLE_RATE};
use super::hearken_ladder::ladder_loops;
use super::hearken_powertrain::DIESEL_BUS;
use super::{
    engine_band_weights, engine_load_gain, is_stereo_cab_loop, ENGINE_CLASSIC_LOOP_KEY,
    ENGINE_LOOP_GAIN, ENGINE_RESUME_FADE_S, ENGINE_RPM_IDLE, SFX_EXTENSIONS, STEREO_COAST_NATIVES,
    STEREO_ENGINE_BANDS, STEREO_ENGINE_PAIRS, STEREO_ENGINE_SHUTDOWN_KEY, STEREO_ENGINE_START_KEY,
};

// Wide enough for the first working loop to reach down into the early
// idle hand-off (~650-700 RPM from a 1050 RPM recording) and for adjacent
// spaced anchors to sweep cleanly without clamping.
const STEREO_RATE_MIN: f64 = 0.62;
const STEREO_RATE_MAX: f64 = 1.46;
const STEREO_RATE_SLIDE_MS: u32 = 65;
const STEREO_GAIN_SLIDE_MS: u32 = 80;
const IGNITION_HANDOFF_GAIN_MS: u32 = 10;
const SHUTDOWN_HANDOFF_MS: u32 = 80;

enum EngineLoopEntry {
    AfterIgnition,
    Resume,
}

/// One loop the cab engine will play: its key, recorded RPM, band and role.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct CabLoop {
    pub key: &'static str,
    pub native: f64,
    pub band: usize,
    pub role: BandRole,
}

/// The loops on hand, the five bands first (index = band) and then each
/// band's coast. A band's pull recording stands in for its plain loop, and
/// is a pull only while its coast is also here.
fn stereo_bands() -> Vec<CabLoop> {
    let usable = |key| {
        asset_bytes(key, &["wav"]).and_then(|(bytes, _)| {
            cab_loop_wav(key, &bytes)?;
            Some(cab_loop_native(key, &bytes))
        })
    };
    let mut loops = Vec::new();
    let mut coasts = Vec::new();
    for (band, (&(plain, default_native), &(pull, coast))) in STEREO_ENGINE_BANDS
        .iter()
        .zip(&STEREO_ENGINE_PAIRS)
        .enumerate()
    {
        let (key, native) = match usable(pull) {
            Some(native) => (pull, native.unwrap_or(default_native)),
            None => (
                plain,
                asset_bytes(plain, &["wav"])
                    .and_then(|(bytes, _)| cab_loop_native(plain, &bytes))
                    .unwrap_or(default_native),
            ),
        };
        let coast = usable(coast).map(|native| CabLoop {
            key: coast,
            native: native.unwrap_or(STEREO_COAST_NATIVES[band]),
            band,
            role: BandRole::Coast,
        });
        loops.push(CabLoop {
            key,
            native,
            band,
            role: if coast.is_some() {
                BandRole::Pull
            } else {
                BandRole::Solo
            },
        });
        coasts.extend(coast);
    }
    loops.extend(coasts);
    loops
}

/// A pull whose coast did not start plays alone.
fn settle_roles(bands: &mut [EngineBand]) {
    let paired: Vec<usize> = bands
        .iter()
        .filter(|band| band.role == BandRole::Coast)
        .map(|band| band.band)
        .collect();
    for band in bands.iter_mut().filter(|band| band.role != BandRole::Coast) {
        band.role = if paired.contains(&band.band) {
            BandRole::Pull
        } else {
            BandRole::Solo
        };
    }
}

impl HearkenBackend {
    /// One engine loop, silent, at the engine's pan.
    fn start_engine_loop(&mut self, key: &str) -> Option<Sound> {
        self.start_engine_loop_on(key, bus_of(Category::Engine))
    }

    pub(super) fn start_engine_loop_on(&mut self, key: &str, bus: Bus) -> Option<Sound> {
        let start = Start::LOOP
            .volume(0.0)
            .pan(self.output_pan(self.engine_pan));
        if is_stereo_cab_loop(key) {
            let data = self.sfx_bytes(key)?;
            let data = cab_loop_wav(key, &data).unwrap_or(data);
            let sound = self.audio.play_clip(key, data, bus, start);
            if sound == Sound::NONE {
                log::warn!("Could not play {key}");
                return None;
            }
            return Some(sound);
        }
        self.start_sfx(key, bus, start)
    }

    fn start_engine_bands(&mut self, bands: &[CabLoop]) {
        for cab in bands {
            let Some(sound) = self.start_engine_loop(cab.key) else {
                if cab.role == BandRole::Coast {
                    continue;
                }
                for band in self.engine_bands.drain(..) {
                    self.audio.stop(band.sound, 0);
                }
                return;
            };
            self.engine_bands.push(EngineBand {
                native: cab.native,
                sound,
                last_rate: 1.0,
                last_volume: 0.0,
                band: cab.band,
                role: cab.role,
            });
        }
        settle_roles(&mut self.engine_bands);
    }

    pub(super) fn engine_start(&mut self, play_start_sound: bool) {
        if self.engine_running {
            return;
        }
        self.engine_running = true;
        self.fades.clear();
        self.engine_last_rpm = ENGINE_RPM_IDLE;
        self.engine_last_throttle = 0.0;
        if play_start_sound {
            let bus = bus_of(Category::Engine);
            let start = Start::ONCE.volume(level(&self.buses, Category::Engine, 1.0));
            if self.engine_voice_mode == ff_core::settings::EngineVoiceMode::TruckSpecific
                && !self.opening
                && self.start_bank(Some(start))
            {
                self.set_engine_rpm(self.engine_last_rpm, self.engine_last_throttle);
                return;
            }
            if self.engine_voice_mode != ff_core::settings::EngineVoiceMode::Classic
                && stereo_engine_available()
            {
                if self.start_stereo_ignition(bus, start) {
                    return;
                }
                if asset_bytes(STEREO_ENGINE_START_KEY, SFX_EXTENSIONS).is_some() {
                    if let Some(sound) = self.start_sfx(STEREO_ENGINE_START_KEY, bus, start) {
                        self.engine_ignition =
                            self.engine_ignition.next(IgnitionEvent::PlayOneShot(sound));
                        self.engine_intro_gain.set(0.0);
                        return;
                    }
                }
            }
            if self.engine_voice_mode != ff_core::settings::EngineVoiceMode::Classic {
                log::error!(
                    "licensed stereo engine starter is unavailable; starting the engine silently"
                );
                self.start_running_engine(EngineLoopEntry::Resume);
                return;
            }
            if let Some(sound) = self.start_sfx("engine/start", bus, start) {
                self.engine_ignition = self.engine_ignition.next(IgnitionEvent::PlayOneShot(sound));
                self.engine_intro_gain.set(0.0);
                return;
            }
        }
        self.start_running_engine(EngineLoopEntry::Resume);
    }

    fn start_stereo_ignition(&mut self, bus: Bus, start: Start) -> bool {
        // A deferred device can re-create long-lived loops from their
        // starting positions. Keep that path on the ordinary one-shot.
        if self.opening || self.key_filter.is_some() {
            return false;
        }
        let Some(frames) = asset_bytes(STEREO_ENGINE_START_KEY, SFX_EXTENSIONS)
            .and_then(|(bytes, _)| cab_start_frames(&bytes))
        else {
            return false;
        };
        let loop_start = frames as f64 / f64::from(CAB_SAMPLE_RATE);
        let loop_config = Start::LOOP
            .volume(0.0)
            .pan(self.output_pan(self.engine_pan))
            .region(LoopRegion::from(loop_start));
        if let Some(loops) = ladder_loops() {
            return self.start_ladder_ignition(loops, bus, start, frames, loop_config);
        }
        self.engine_ladder.clear();
        let bands = stereo_bands();
        let keys: Vec<_> = bands
            .iter()
            .map(|cab| format!("{}@{frames}", cab.key))
            .collect();
        let mut starts = vec![(STEREO_ENGINE_START_KEY, bus, start)];
        starts.extend(keys.iter().map(|key| (key.as_str(), bus, loop_config)));
        // These WAVs carry exactly the starter's length in silence. Start
        // them on the same sample so the handoff happens in the mixer.
        let sounds = self.audio.start_together(&starts);
        let main_loops = bands
            .iter()
            .filter(|cab| cab.role != BandRole::Coast)
            .count();
        if sounds[..=main_loops].contains(&Sound::NONE) {
            for sound in sounds {
                self.audio.stop(sound, 0);
            }
            return false;
        }
        if let Some(requested) = self.requested_keys.as_mut() {
            requested.push(STEREO_ENGINE_START_KEY.into());
            requested.extend(bands.iter().map(|cab| cab.key.to_string()));
        }
        self.engine_ignition = self
            .engine_ignition
            .next(IgnitionEvent::PlayCabStarter(sounds[0]));
        self.engine_bands.extend(
            bands
                .iter()
                .zip(&sounds[1..])
                .filter(|(_, sound)| **sound != Sound::NONE)
                .map(|(cab, &sound)| EngineBand {
                    native: cab.native,
                    sound,
                    last_rate: 1.0,
                    last_volume: 0.0,
                    band: cab.band,
                    role: cab.role,
                }),
        );
        settle_roles(&mut self.engine_bands);
        self.engine_stereo_ring = true;
        self.engine_intro_gain.set(1.0);
        self.set_engine_rpm(self.engine_last_rpm, self.engine_last_throttle);
        true
    }

    fn start_cab_diesel(&mut self) {
        if self.running_bank.is_none() && self.cab_diesel.is_none() && !self.engine_bands.is_empty()
        {
            self.cab_diesel = self.start_engine_loop("cab/diesel");
        }
    }

    fn start_running_engine(&mut self, entry: EngineLoopEntry) {
        let initial_gain_ms = match entry {
            EngineLoopEntry::AfterIgnition => {
                // Send the running gain this frame. A single audio-thread ramp
                // avoids waiting for a second game update after the crank ends.
                self.engine_intro_gain.set(1.0);
                Some(IGNITION_HANDOFF_GAIN_MS)
            }
            EngineLoopEntry::Resume => {
                let gain = Rc::clone(&self.engine_intro_gain);
                self.fades.add(Fade::new(
                    move |value| gain.set(value),
                    0.0,
                    1.0,
                    ENGINE_RESUME_FADE_S,
                ));
                None
            }
        };
        self.engine_stereo_ring = false;
        if self.engine_voice_mode == ff_core::settings::EngineVoiceMode::Classic {
            self.engine_sound = self.start_engine_loop(ENGINE_CLASSIC_LOOP_KEY);
            if self.engine_sound.is_none() {
                log::warn!("Classic engine cut {ENGINE_CLASSIC_LOOP_KEY} is not in this build");
            }
        } else if self.engine_voice_mode == ff_core::settings::EngineVoiceMode::TruckSpecific
            && self.start_bank(None)
        {
            self.apply_engine_rpm(
                self.engine_last_rpm,
                self.engine_last_throttle,
                initial_gain_ms,
            );
            return;
        } else if stereo_engine_available() {
            if let Some(loops) = ladder_loops() {
                self.prepare_ladder(loops);
            } else {
                self.engine_ladder.clear();
                self.start_engine_bands(&stereo_bands());
            }
            self.engine_stereo_ring = !self.engine_bands.is_empty();
            self.start_cab_diesel();
            if !self.engine_stereo_ring {
                log::error!("Licensed stereo engine ring could not be started");
            }
        } else {
            log::error!(
                "Licensed stereo engine ring is missing; the default engine will remain silent"
            );
        }
        self.apply_engine_rpm(
            self.engine_last_rpm,
            self.engine_last_throttle,
            initial_gain_ms,
        );
    }

    pub(super) fn update(&mut self, dt: f64) {
        // First, so `is_playing` and every handle below answer for this
        // frame.
        self.update_scene();
        self.follow_open();
        self.collect_radio_stream();
        self.retire_outgoing_music();
        self.advance_weather_transitions(dt);
        self.powertrain.advance_diesel_view_ramp(dt);
        self.fades.update(dt);
        let rpm = self.engine_last_rpm;
        let load = self.engine_last_throttle;
        match self.engine_ignition {
            IgnitionPlayback::OneShot(sound) | IgnitionPlayback::CabStarter(sound)
                if !self.audio.is_playing(sound) =>
            {
                self.engine_ignition = self.engine_ignition.next(IgnitionEvent::StarterFinished);
                if matches!(self.engine_ignition, IgnitionPlayback::CabIdleRise { .. })
                    && !self.engine_bands.is_empty()
                {
                    self.start_cab_diesel();
                    self.set_engine_rpm(rpm, load);
                } else {
                    // The fallback may also be needed if the device lost a
                    // prepared band while the starter was still running.
                    self.engine_ignition = self.engine_ignition.next(IgnitionEvent::Stop);
                    self.start_running_engine(EngineLoopEntry::AfterIgnition);
                }
            }
            IgnitionPlayback::CabIdleRise { .. } => {
                self.engine_ignition =
                    self.engine_ignition
                        .next(IgnitionEvent::Update { dt, rpm, load });
                self.set_engine_rpm(rpm, load);
            }
            _ if self.engine_running && self.engine_intro_gain.get() != self.intro_applied => {
                self.set_engine_rpm(rpm, load);
            }
            _ => {}
        }
    }

    pub(super) fn engine_stop(&mut self, shutdown_sound: bool) {
        self.reverse_stop();
        if !self.engine_running {
            return;
        }
        let stereo_shutdown = shutdown_sound && self.engine_stereo_ring;
        let bank_stop = self.running_bank.map(|bank| bank.stop());
        self.engine_running = false;
        self.running_bank = None;
        self.clear_bank_turbo();
        self.fades.clear();
        self.engine_intro_gain.set(1.0);
        let intro = self.engine_ignition.starter();
        self.engine_ignition = self.engine_ignition.next(IgnitionEvent::Stop);
        if let Some(sound) = intro {
            self.audio.stop(sound, 0);
        }
        let fade_ms = if stereo_shutdown {
            SHUTDOWN_HANDOFF_MS
        } else if shutdown_sound || intro.is_some() {
            0
        } else {
            250
        };
        self.engine_ladder.clear();
        for band in std::mem::take(&mut self.engine_bands) {
            if band.sound != Sound::NONE {
                self.audio.stop(band.sound, fade_ms);
            }
        }
        if let Some(sound) = self.cab_diesel.take() {
            self.audio.stop(sound, fade_ms);
        }
        if let Some(foundation) = self.diesel_foundation.take() {
            foundation.stop(&mut self.audio, fade_ms);
        }
        if let Some(sound) = self.engine_sound.take() {
            self.audio.stop(sound, fade_ms);
        }
        if shutdown_sound {
            if stereo_shutdown {
                let bank_bus = DIESEL_BUS;
                let fallback_bus = bus_of(Category::Engine);
                let start = Start::ONCE
                    .volume(0.0)
                    .pan(self.output_pan(self.engine_pan));
                let bank_sound = bank_stop.and_then(|key| self.start_sfx(key, bank_bus, start));
                let bank_stop_used = bank_sound.is_some();
                if let Some(sound) = bank_sound
                    .or_else(|| self.start_sfx(STEREO_ENGINE_SHUTDOWN_KEY, fallback_bus, start))
                {
                    self.audio.set_volume_over(
                        sound,
                        level(&self.buses, Category::Engine, 1.0),
                        if bank_stop_used {
                            8
                        } else {
                            SHUTDOWN_HANDOFF_MS
                        },
                    );
                } else {
                    log::error!(
                        "licensed stereo engine shutdown is unavailable; stopping silently"
                    );
                }
            } else {
                self.play("engine/shutdown", 1.0, 0.0);
            }
        }
        self.engine_stereo_ring = false;
    }

    /// Update only pan; retain it across stops and voice changes.
    pub(super) fn set_engine_pan(&mut self, pan: f64) {
        self.engine_pan = pan.clamp(-1.0, 1.0);
        self.apply_engine_pan(0);
    }

    pub(super) fn apply_engine_pan(&mut self, ramp_ms: u32) {
        let pan = self.output_pan(self.engine_pan);
        let sounds: Vec<_> = self
            .engine_bands
            .iter()
            .map(|band| band.sound)
            .chain(self.engine_sound)
            .chain(self.cab_diesel)
            .chain(
                self.diesel_foundation
                    .iter()
                    .flat_map(|layer| layer.sounds()),
            )
            .collect();
        for sound in sounds {
            self.audio.set_pan_over(sound, pan, ramp_ms);
        }
    }

    /// Track RPM through the nearest cab recordings.
    pub(super) fn set_engine_rpm(&mut self, rpm: f64, throttle: f64) {
        self.apply_engine_rpm(rpm, throttle, None);
    }

    fn apply_engine_rpm(&mut self, rpm: f64, throttle: f64, gain_ramp_ms: Option<u32>) {
        if !self.engine_running {
            return;
        }
        self.engine_last_rpm = rpm;
        self.engine_last_throttle = throttle;
        self.engine_ignition = self.engine_ignition.next(IgnitionEvent::Update {
            dt: 0.0,
            rpm,
            load: throttle,
        });
        let rpm = self.engine_ignition.audible_rpm(rpm, throttle);
        let intro_gain = self.engine_intro_gain.get();
        self.intro_applied = intro_gain;
        let level = (ENGINE_LOOP_GAIN
            * engine_load_gain(throttle)
            * self.engine_duck
            * self.buses.engine
            * self.buses.speech_duck
            * self.buses.master
            * intro_gain)
            .clamp(0.0, 1.0);
        if !self.engine_bands.is_empty() {
            let gain_ms = gain_ramp_ms.unwrap_or(if self.engine_stereo_ring {
                STEREO_GAIN_SLIDE_MS
            } else {
                0
            });
            if self.running_bank.is_some() {
                self.mix_bank(rpm, throttle, level, gain_ramp_ms.unwrap_or(85));
                return;
            }
            let rate_ms = STEREO_RATE_SLIDE_MS;
            // Keep the firing rhythm audible for manual shifts. The steadier
            // cab rumble carries idle, then yields to the recorded pull bands.
            let mut level = level;
            if let Some(sound) = self.cab_diesel {
                if self.audio.is_playing(sound) {
                    let fade = ((1450.0 - rpm) / 450.0).clamp(0.0, 1.0);
                    let angle = fade * (1.36 - 0.20 * throttle.clamp(0.0, 1.0));
                    let rate = (rpm / 850.0).clamp(0.86, 1.35);
                    self.audio.set_pitch_over(sound, rate as f32, rate_ms);
                    self.audio
                        .set_volume_over(sound, (level * angle.sin()) as f32, gain_ms);
                    level *= angle.cos();
                } else {
                    self.cab_diesel = None;
                }
            }
            if !self.engine_ladder.is_empty() {
                self.apply_ladder_rpm(
                    rpm,
                    throttle,
                    level,
                    gain_ms,
                    rate_ms,
                    (STEREO_RATE_MIN, STEREO_RATE_MAX),
                );
                return;
            }
            // A coast that stopped on its own (a lost device voice) leaves
            // its pull to carry the band alone.
            let before = self.engine_bands.len();
            let audio = &self.audio;
            self.engine_bands
                .retain(|band| band.role != BandRole::Coast || audio.is_playing(band.sound));
            if self.engine_bands.len() != before {
                settle_roles(&mut self.engine_bands);
            }
            let pull = throttle.clamp(0.0, 1.0);
            let natives: Vec<f64> = self
                .engine_bands
                .iter()
                .filter(|band| band.role != BandRole::Coast)
                .map(|band| band.native)
                .collect();
            let weights = engine_band_weights(rpm, &natives);
            let mut failed = false;
            for band in self.engine_bands.iter_mut() {
                if !self.audio.is_playing(band.sound) {
                    failed = true;
                    break;
                }
                let band_weight = weights.get(band.band).copied().unwrap_or(0.0);
                let w = match band.role {
                    BandRole::Solo => band_weight,
                    BandRole::Pull => band_weight * pull.sqrt(),
                    BandRole::Coast => band_weight * (1.0 - pull).sqrt(),
                };
                let volume = level * w;
                let rate = if band.band == 0 && rpm <= band.native {
                    1.0
                } else {
                    (rpm / band.native).clamp(STEREO_RATE_MIN, STEREO_RATE_MAX)
                };
                if self.engine_ignition.starter().is_none() {
                    self.audio.set_pitch_over(band.sound, rate as f32, rate_ms);
                    band.last_rate = rate;
                }
                self.audio
                    .set_volume_over(band.sound, volume as f32, gain_ms);
                band.last_volume = volume;
            }
            if failed {
                if let Some(sound) = self.cab_diesel.take() {
                    self.audio.stop(sound, 0);
                }
                for band in self.engine_bands.drain(..) {
                    self.audio.stop(band.sound, 0);
                }
            }
            return;
        }
        let Some(sound) = self.engine_sound else {
            return;
        };
        if !self.audio.is_playing(sound) {
            self.engine_sound = None;
            return;
        }
        self.audio
            .set_volume_over(sound, level as f32, gain_ramp_ms.unwrap_or(0));
    }

    /// Shift-gap disengage: scale the engine bed below the load floor.
    pub(super) fn set_engine_duck(&mut self, duck: f64) {
        let duck = duck.clamp(0.0, 1.0);
        if duck == self.engine_duck {
            return;
        }
        self.engine_duck = duck;
        self.set_engine_rpm(self.engine_last_rpm, self.engine_last_throttle);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use ff_core::assets_pack::{register_generated_sound, unregister_generated_sound};
    use ff_core::wav::pcm16_wav;
    use hearken::audio::{Call, RecordingBackend};

    use super::*;

    static ENGINE_FIXTURES: Mutex<()> = Mutex::new(());

    fn cab_source(frames: usize) -> Vec<u8> {
        pcm16_wav(&[512, -256, -512, 256].repeat(frames / 2), 2, 48_000)
    }

    /// Every cab key, so a test hears only what it registered: an unusable
    /// generated sound hides the pack's own recording under the same key.
    fn all_cab_keys() -> Vec<&'static str> {
        STEREO_ENGINE_BANDS
            .iter()
            .map(|(key, _)| *key)
            .chain(
                STEREO_ENGINE_PAIRS
                    .iter()
                    .flat_map(|(pull, coast)| [*pull, *coast]),
            )
            .chain([STEREO_ENGINE_START_KEY, STEREO_ENGINE_SHUTDOWN_KEY])
            .collect()
    }

    /// Register the five plain bands, and pulls and coasts where asked.
    fn register_ring(frames: usize, pulls: bool, coasts: bool) {
        let source = cab_source(frames);
        for (band, (&(plain, _), &(pull, coast))) in STEREO_ENGINE_BANDS
            .iter()
            .zip(&STEREO_ENGINE_PAIRS)
            .enumerate()
        {
            register_generated_sound(plain, source.clone(), "wav");
            let pair = band > 0;
            let unusable = b"not a recording".to_vec();
            register_generated_sound(
                pull,
                if pulls && pair {
                    source.clone()
                } else {
                    unusable.clone()
                },
                "wav",
            );
            register_generated_sound(
                coast,
                if coasts && pair {
                    source.clone()
                } else {
                    unusable
                },
                "wav",
            );
        }
        register_generated_sound(STEREO_ENGINE_START_KEY, source.clone(), "wav");
        register_generated_sound(STEREO_ENGINE_SHUTDOWN_KEY, source, "wav");
        // No band table: the pack's own would turn these into a ladder.
        register_generated_sound(
            super::super::STEREO_LADDER_MANIFEST_KEY,
            br#"{"loops": []}"#.to_vec(),
            "json",
        );
    }

    fn unregister_ring() {
        for key in all_cab_keys() {
            unregister_generated_sound(key);
        }
        unregister_generated_sound(super::super::STEREO_LADDER_MANIFEST_KEY);
    }

    const LADDER: [(&str, f64, &str); 7] = [
        ("engine_stereo/ladder/idle", 650.0, "both"),
        ("engine_stereo/ladder/p1100", 1100.0, "pull"),
        ("engine_stereo/ladder/p1166", 1166.0, "pull"),
        ("engine_stereo/ladder/p1236", 1236.0, "pull"),
        ("engine_stereo/ladder/c1100", 1100.0, "coast"),
        ("engine_stereo/ladder/c1166", 1166.0, "coast"),
        ("engine_stereo/ladder/c1236", 1236.0, "coast"),
    ];

    /// The five bands (so the ring counts as installed) plus a ladder table.
    fn register_ladder() {
        register_ring(12_000, false, false);
        let rows: Vec<String> = LADDER
            .iter()
            .map(|(key, rpm, role)| {
                format!(r#"{{"key": "{key}", "rpm": {rpm}, "role": "{role}"}}"#)
            })
            .collect();
        let table = format!(r#"{{"loops": [{}]}}"#, rows.join(","));
        register_generated_sound(
            super::super::STEREO_LADDER_MANIFEST_KEY,
            table.into_bytes(),
            "json",
        );
        for (key, ..) in LADDER {
            register_generated_sound(key, cab_source(12_000), "wav");
        }
    }

    fn unregister_ladder() {
        unregister_ring();
        for (key, ..) in LADDER {
            unregister_generated_sound(key);
        }
    }

    #[test]
    fn a_band_table_plays_the_ladder_near_each_loops_recorded_speed() {
        let _fixtures = ENGINE_FIXTURES.lock().unwrap();
        register_ladder();
        let (backend, recording) = RecordingBackend::new();
        let mut engine = HearkenBackend::with_backend(Box::new(backend));
        engine.engine_start(false);
        engine.engine_intro_gain.set(1.0);
        // Dense 6%-step pull and coast entries thin to endpoints (idle + 1100/1236).
        assert_eq!(engine.engine_bands.len(), 5);
        assert_eq!(engine.engine_ladder.len(), 5);
        for load in [0.0, 0.5, 1.0] {
            for rpm in (1100..=1236).step_by(4) {
                let rpm = f64::from(rpm);
                engine.set_engine_rpm(rpm, load);
                let heard: Vec<_> = engine
                    .engine_bands
                    .iter()
                    .filter(|band| band.last_volume > 0.0)
                    .collect();
                assert!(
                    !heard.is_empty() && heard.len() <= 4,
                    "{rpm}: {}",
                    heard.len()
                );
                for band in heard {
                    let key = &engine.engine_ladder[band.band].key;
                    let channel = recording.channel_of(key).unwrap();
                    assert!(recording.inserted(channel), "{key}");
                    assert!(
                        (band.last_rate - 1.0).abs() <= super::super::LADDER_PITCH_WINDOW + 1e-9,
                        "{rpm}: loop at {} plays at {}",
                        band.native,
                        band.last_rate
                    );
                    if load == 1.0 {
                        assert_ne!(band.role, BandRole::Coast);
                    }
                    if load == 0.0 {
                        assert_ne!(band.role, BandRole::Pull);
                    }
                }
                let running = engine
                    .engine_bands
                    .iter()
                    .filter(|band| band.sound != Sound::NONE)
                    .count();
                assert!(running <= 6, "{rpm}: {running} loops running");
            }
        }
        // Back at idle, the loops far above are let go.
        engine.set_engine_rpm(650.0, 0.0);
        let running: Vec<f64> = engine
            .engine_bands
            .iter()
            .filter(|band| band.sound != Sound::NONE)
            .map(|band| band.native)
            .collect();
        assert_eq!(running, vec![650.0]);
        assert!(recording
            .calls()
            .iter()
            .any(|call| matches!(call, Call::Stop { .. })));
        engine.engine_stop(false);
        assert!(engine.engine_bands.is_empty() && engine.engine_ladder.is_empty());
        unregister_ladder();
    }

    #[test]
    fn a_ladder_loop_coming_into_range_plays_the_clip_read_at_engine_start() {
        let _fixtures = ENGINE_FIXTURES.lock().unwrap();
        register_ladder();
        let (backend, _recording) = RecordingBackend::new();
        let mut engine = HearkenBackend::with_backend(Box::new(backend));
        engine.engine_start(false);
        engine.engine_intro_gain.set(1.0);
        assert!(engine.engine_ladder.iter().all(|cab| cab.clip.is_some()));
        // With the recordings gone, only clips read at engine start can play:
        // a loop starting mid-drive must not go back to the pack.
        for (key, ..) in LADDER {
            unregister_generated_sound(key);
        }
        engine.set_engine_rpm(1236.0, 1.0);
        assert_eq!(engine.engine_bands.len(), 5);
        let top = engine
            .engine_bands
            .iter()
            .find(|band| band.native == 1236.0 && band.role == BandRole::Pull)
            .expect("the 1236 pull loop");
        assert_ne!(top.sound, Sound::NONE);
        assert!(top.last_volume > 0.0);
        engine.engine_stop(false);
        unregister_ladder();
    }

    #[test]
    fn the_ladder_starts_with_the_cab_starter_on_its_idle_loop_alone() {
        let _fixtures = ENGINE_FIXTURES.lock().unwrap();
        register_ladder();
        let (backend, recording) = RecordingBackend::new();
        let mut engine = HearkenBackend::with_backend(Box::new(backend));
        engine.engine_start(true);
        assert!(engine.engine_ignition.starter().is_some());
        let prerolled: Vec<String> = recording
            .calls()
            .iter()
            .filter_map(|call| match call {
                Call::Play { key, .. } if key.contains('@') => Some(key.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(prerolled.len(), 1, "{prerolled:?}");
        assert!(prerolled[0].starts_with("engine_stereo/ladder/idle@"));
        engine.engine_stop(false);
        unregister_ladder();
    }

    #[test]
    fn stereo_engine_tracks_rpm_inside_a_narrow_band_blend() {
        let _fixtures = ENGINE_FIXTURES.lock().unwrap();
        register_ring(200, false, false);
        let (backend, _) = RecordingBackend::new();
        let mut engine = HearkenBackend::with_backend(Box::new(backend));
        engine.engine_start(false);
        unregister_ring();
        assert!(engine.engine_stereo_ring);
        assert_eq!(engine.engine_bands.len(), STEREO_ENGINE_BANDS.len());
        assert!(engine
            .engine_bands
            .iter()
            .all(|band| band.role == BandRole::Solo));

        let (_, native) = STEREO_ENGINE_BANDS[3];
        assert_eq!(engine.engine_bands[3].native, native);

        engine.engine_intro_gain.set(1.0);
        engine.set_engine_rpm(native + 50.0, 0.5);
        assert!((engine.engine_bands[3].last_rate - (native + 50.0) / native).abs() < 1e-9);
        let active: Vec<_> = engine
            .engine_bands
            .iter()
            .enumerate()
            .filter(|(_, band)| band.last_volume > 0.0)
            .map(|(index, _)| index)
            .collect();
        assert_eq!(active, vec![3]);
    }

    #[test]
    fn stereo_engine_uses_its_matching_shutdown() {
        let _fixtures = ENGINE_FIXTURES.lock().unwrap();
        register_ring(200, false, false);
        let (backend, recording) = RecordingBackend::new();
        let mut engine = HearkenBackend::with_backend(Box::new(backend));

        engine.engine_start(false);
        engine.engine_stop(true);

        unregister_ring();
        assert!(recording.calls().iter().any(
            |call| matches!(call, Call::Play { key, .. } if key == STEREO_ENGINE_SHUTDOWN_KEY)
        ));
    }

    #[test]
    fn every_cab_band_blends_by_load_and_survives_a_missing_coast() {
        let _fixtures = ENGINE_FIXTURES.lock().unwrap();
        register_ring(12_000, true, true);
        let (backend, recording) = RecordingBackend::new();
        let mut engine = HearkenBackend::with_backend(Box::new(backend));
        engine.engine_start(true);
        assert!(engine.engine_ignition.starter().is_some());
        // Idle has no pair; the four bands above it each carry one.
        assert_eq!(engine.engine_bands.len(), STEREO_ENGINE_BANDS.len() + 4);
        for (_, coast) in &STEREO_ENGINE_PAIRS[1..] {
            assert!(recording.calls().iter().any(|call| matches!(
                call, Call::Play { key, .. } if key.starts_with(&format!("{coast}@"))
            )));
        }
        engine.engine_stop(false);
        engine.engine_start(false);
        engine.engine_intro_gain.set(1.0);

        for band in 1..STEREO_ENGINE_BANDS.len() {
            let rpm = STEREO_ENGINE_BANDS[band].1;
            for load in [0.0, 0.5, 1.0] {
                engine.set_engine_rpm(rpm, load);
                let pull = &engine.engine_bands[band];
                let coast = engine
                    .engine_bands
                    .iter()
                    .find(|b| b.band == band && b.role == BandRole::Coast)
                    .unwrap();
                assert_eq!(pull.role, BandRole::Pull);
                assert!((pull.last_rate - rpm / pull.native).abs() < 1e-9);
                assert!((coast.last_rate - rpm / STEREO_COAST_NATIVES[band]).abs() < 1e-9);
                let level = pull.last_volume.hypot(coast.last_volume);
                assert!(level > 0.0);
                assert!((pull.last_volume / level - load.sqrt()).abs() < 1e-9);
                assert!((coast.last_volume / level - (1.0 - load).sqrt()).abs() < 1e-9);
            }
        }

        engine.engine_stop(false);
        let (_, high_coast) = STEREO_ENGINE_PAIRS[STEREO_ENGINE_BANDS.len() - 1];
        register_generated_sound(high_coast, b"not a recording".to_vec(), "wav");
        engine.engine_start(false);
        engine.engine_intro_gain.set(1.0);
        engine.set_engine_rpm(2_200.0, 0.0);
        assert_eq!(engine.engine_bands.len(), STEREO_ENGINE_BANDS.len() + 3);
        let high = &engine.engine_bands[STEREO_ENGINE_BANDS.len() - 1];
        assert_eq!(high.role, BandRole::Solo);
        assert!(high.last_volume > 0.0);

        unregister_ring();
    }

    #[test]
    fn a_pack_without_pairs_plays_its_plain_bands() {
        let _fixtures = ENGINE_FIXTURES.lock().unwrap();
        register_ring(12_000, false, true);
        let (backend, _recording) = RecordingBackend::new();
        let mut engine = HearkenBackend::with_backend(Box::new(backend));
        engine.engine_start(false);
        unregister_ring();
        // A coast with no pull still pairs with the plain loop.
        assert_eq!(engine.engine_bands.len(), STEREO_ENGINE_BANDS.len() + 4);
        for (band, &(_, native)) in STEREO_ENGINE_BANDS.iter().enumerate() {
            assert_eq!(engine.engine_bands[band].native, native);
        }
    }

    #[test]
    fn overlapping_cab_bands_track_matching_rpm_without_clamp_mismatch() {
        let _fixtures = ENGINE_FIXTURES.lock().unwrap();
        register_ring(12_000, true, true);
        let (backend, _recording) = RecordingBackend::new();
        let mut engine = HearkenBackend::with_backend(Box::new(backend));
        engine.engine_start(false);
        engine.engine_intro_gain.set(1.0);

        for load in [0.0, 0.4, 1.0] {
            for rpm_i in (650..=2200).step_by(10) {
                let rpm = rpm_i as f64;
                engine.set_engine_rpm(rpm, load);
                for band in &engine.engine_bands {
                    if band.last_volume > 0.0 {
                        let effective_rpm = band.last_rate * band.native;
                        assert!(
                            (effective_rpm - rpm).abs() < 1e-6,
                            "band native {} clamped to {:.1} RPM while engine is at {:.1} RPM",
                            band.native,
                            effective_rpm,
                            rpm
                        );
                    }
                }
            }
        }

        engine.engine_stop(false);
        unregister_ring();
    }
}
