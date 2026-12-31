//! The [`AudioEngine`] facade: backend selection, the jake voice routing,
//! round-robin banks, the asset-existence cache and the held-alert /
//! held-cue dead man's switches -- everything the Python `AudioEngine`
//! class did on top of its backend.

use std::collections::HashMap;

use ff_core::assets_pack::generated_sound;
use ff_core::pyrandom::PyRandom;

use super::{
    Audio, AudioBackend, AudioError, Buses, HearkenBackend, KeyProbe, NullBackend, RadioVoicing,
    SustainLoopSpec, VolumeUpdate, ALERT_HOLD_TIMEOUT_S, CH_AIR, CH_ALERT, CH_AMBIENT, CH_APU,
    CH_BRIDGE_DECK, CH_CAB_FAN, CH_CAB_WIND, CH_CAB_WINDOW, CH_DIFF, CH_EDGE, CH_HORN, CH_JAKE,
    CH_LANE_GUIDE, CH_OUTSIDE, CH_RADIO_FX, CH_RAIN_GLASS, CH_REEFER, CH_REEFER_COMPRESSOR,
    CH_ROAD, CH_ROAD_SONG, CH_SCALE, CH_SURGE, CH_TIRE_MATERIAL, CH_TIRE_SPRAY, CH_TRAFFIC_BED,
    CH_TRAFFIC_SOUNDS, CH_TREAD_HUM, CH_TURBO, CH_WEATHER, CH_WEATHER_B, CUE_HOLD_TIMEOUT_S,
    HORN_LOOP, JAKE_BAND_PREFIX, JAKE_RECORDED_KEY,
};

/// The level a bank multiplies each trigger by, so no two clunks land
/// identically (about ±1.4 dB). A caller keeping a hit at or under 1.0
/// asks for no more than `1.0 / BANK_JITTER.1`.
pub const BANK_JITTER: (f64, f64) = (0.85, 1.17);

const SHIFT_AUTO_BANK: &str = "vehicle/shift_auto";
const SHIFT_CAB_BANK: &str = "vehicle/shift_cab";
const BRAKE_CLUNK_BANK: &str = "vehicle/brake_clunk";
pub(super) const BRAKE_APPLY_BANK: &str = "action/brake_apply";

/// Facade over the active backend; the rest of the game talks only to this.
pub struct AudioEngine {
    backend: Box<dyn AudioBackend>,
    banks: HashMap<String, Vec<String>>, // base -> discovered numbered keys
    bank_order: HashMap<String, Vec<String>>, // base -> remaining shuffled cuts
    last_bank_key: HashMap<String, String>, // base -> cut played last
    asset_known: HashMap<String, bool>,  // key -> resolves anywhere
    logged_volumes: Option<VolumeUpdate>,
    alert_hold_key: String,          // continuous alert tone being re-asserted
    alert_hold_s: f64,               // time left before the hold lapses
    cue_holds: HashMap<String, f64>, // caller-owned held cues, name -> time left
    rng: PyRandom,
    // Test seam: the asset universe `has_asset` and `play_bank` probe, in
    // place of the real pack-and-loose lookup (the Python tests monkeypatched
    // `_asset_bytes` for the same purpose).
    asset_probe: Option<KeyProbe>,
    // This run asked for sound and did not get it, and nobody has told the
    // player yet. Cleared by `take_silence_notice`.
    silence_notice: bool,
    // The driver window's lift on the outside sounds; 1.0 with it up.
    outside_lift: f64,
    // See `Audio::set_cues_muted`.
    cues_muted: bool,
    // A burst of navigation events can all reach the same audio frame.
    menu_move_played: bool,
    selected_truck: Option<String>,
    // Semantic switch key -> resolved truck recording, or an empty string
    // for a known-but-missing recording. Caching misses is important: a
    // missing optional asset must not trigger a filesystem probe on every
    // button press.
    resolved_control_keys: HashMap<String, String>,
}

impl Default for AudioEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioEngine {
    /// Pick the backend from `FREIGHT_FATE_AUDIO_BACKEND` and build the facade.
    pub fn new() -> Self {
        let pref = std::env::var("FREIGHT_FATE_AUDIO_BACKEND").unwrap_or_default();
        Self::from_preference(&pref)
    }

    /// Build the facade on an explicit backend preference (`""`, `"hearken"`
    /// or a saved `"bass"` is Hearken; anything else is the null backend).
    pub fn from_preference(pref: &str) -> Self {
        let (backend, silent) = pick_backend(pref);
        let mut engine = Self::with_backend(backend);
        engine.silence_notice = silent;
        log::info!("Audio backend: {}", engine.backend.name());
        engine
    }

    /// The facade over a backend the caller built -- a test double, or a
    /// backend constructed with options the environment does not express.
    pub fn with_backend(backend: Box<dyn AudioBackend>) -> Self {
        Self {
            backend,
            banks: HashMap::new(),
            bank_order: HashMap::new(),
            last_bank_key: HashMap::new(),
            asset_known: HashMap::new(),
            logged_volumes: None,
            alert_hold_key: String::new(),
            alert_hold_s: 0.0,
            cue_holds: HashMap::new(),
            rng: PyRandom::new_unseeded(),
            asset_probe: None,
            silence_notice: false,
            outside_lift: 1.0,
            cues_muted: false,
            menu_move_played: false,
            selected_truck: None,
            resolved_control_keys: HashMap::new(),
        }
    }

    /// Like [`new`](Self::new), but the slow half -- opening the output
    /// device -- runs on a worker thread while the game starts on Hearken's
    /// silent stand-in. The pool swaps the device in when it opens, usually
    /// within the first second; on the machine where the device open hangs,
    /// the boot keeps reading input instead of sitting deaf (the reported
    /// 16-second stall).
    ///
    /// Costs during the window: transient one-shots are dropped (menu
    /// earcons, at worst), and the "no sound on this computer" notice
    /// arrives a beat after the menu instead of inside its greeting. Loops,
    /// a station, volumes and the engine voice carry across; a music track
    /// starts again from the top.
    pub fn new_deferred() -> Self {
        let pref = std::env::var("FREIGHT_FATE_AUDIO_BACKEND").unwrap_or_default();
        if !uses_hearken(&pref) {
            // The null backend touches no device; nothing to defer.
            return Self::from_preference(&pref);
        }
        let engine = Self::with_backend(Box::new(HearkenBackend::deferred()));
        log::info!("Audio backend: {}", engine.backend.name());
        engine
    }

    /// Arm (or disarm) the "this run has no sound" notice by hand.
    ///
    /// Only [`from_preference`](Self::from_preference) arms it for real, from
    /// what the environment actually gave the player. A caller-built engine --
    /// a test double, a headless run -- is silent on purpose and says nothing,
    /// so a test that wants the notice asks for it here.
    pub fn set_silence_notice(&mut self, pending: bool) {
        self.silence_notice = pending;
    }

    /// The active backend.
    pub fn backend(&self) -> &dyn AudioBackend {
        self.backend.as_ref()
    }

    pub fn hearken(&self) -> Option<&HearkenBackend> {
        self.backend.as_any().downcast_ref::<HearkenBackend>()
    }

    pub fn hearken_mut(&mut self) -> Option<&mut HearkenBackend> {
        self.backend.as_any_mut().downcast_mut::<HearkenBackend>()
    }

    /// The volume buses of the active backend.
    pub fn buses(&self) -> &Buses {
        self.backend.buses()
    }

    /// Replace the asset-existence probe `has_asset` and `play_bank` use
    /// (`None` restores the real lookup). Test seam; answers already cached
    /// stand, as they did under the Python monkeypatch.
    pub fn set_asset_probe(&mut self, probe: Option<KeyProbe>) {
        self.asset_probe = probe;
    }

    #[cfg(test)]
    pub(super) fn seed_audition_rng(&mut self, seed: i64) {
        self.rng.seed_i64(seed);
    }
    fn asset_exists(&self, key: &str) -> bool {
        match &self.asset_probe {
            Some(probe) => probe(key),
            None => super::hearken_clips::FfClips::sfx(key).is_some(),
        }
    }

    /// Route every jake-brake band key to the single recorded jake cut.
    fn route_voice_key(key: &str) -> &str {
        if key.starts_with(JAKE_BAND_PREFIX) {
            return JAKE_RECORDED_KEY;
        }
        key
    }

    fn truck_switch_key(&self, key: &str) -> Option<String> {
        self.resolved_control_keys
            .get(key)
            .filter(|resolved| !resolved.is_empty())
            .cloned()
    }

    /// Discover a numbered round-robin bank (`base_01`..) once, cached.
    fn bank_keys(&mut self, base: &str) -> Vec<String> {
        if let Some(keys) = self.banks.get(base) {
            return keys.clone();
        }
        let mut keys = Vec::new();
        for i in 1..100 {
            let key = format!("{base}_{i:02}");
            if !self.asset_exists(&key) {
                break;
            }
            keys.push(key);
        }
        self.banks.insert(base.to_string(), keys.clone());
        keys
    }
}

/// Whether a backend preference means Hearken: unset, `hearken`, or
/// `bass`, which a run from before Hearken may still name.
fn uses_hearken(pref: &str) -> bool {
    let pref = pref.trim().to_ascii_lowercase();
    if pref == "bass" {
        log::info!("FREIGHT_FATE_AUDIO_BACKEND=bass: BASS is gone; using Hearken");
    }
    matches!(pref.as_str(), "" | "hearken" | "bass")
}

/// The backend `FREIGHT_FATE_AUDIO_BACKEND` asks for: unset (or `hearken`,
/// or a leftover `bass`) is Hearken; anything else (the Python build's
/// "pygame") is the null backend outright. Also whether this run wanted
/// sound and is not going to get any.
///
/// Running on rather than failing to start is deliberate (README: when no
/// sound device opens, the game continues silent rather than failing to
/// start). Doing it without a word to the player is not: a driver who cannot
/// see a log has no way to tell a broken install from a broken game. So the
/// fallback still happens, and the second half of the pair is what the main
/// menu says out loud.
///
/// A run that ASKED to be silent -- `SDL_AUDIODRIVER=dummy`, headless CI,
/// the playtest harness -- got what it asked for and is told nothing.
fn pick_backend(pref: &str) -> (Box<dyn AudioBackend>, bool) {
    if uses_hearken(pref) {
        let backend = HearkenBackend::new();
        let deaf = !super::headless_requested() && backend.no_device();
        return (Box::new(backend), deaf);
    }
    if pref.trim().eq_ignore_ascii_case("pygame") {
        log::warn!("FREIGHT_FATE_AUDIO_BACKEND=pygame: the pygame mixer is not part of this build; running silent");
    }
    (Box::new(NullBackend::new()), false)
}

impl Audio for AudioEngine {
    fn enabled(&self) -> bool {
        self.backend.enabled()
    }

    fn backend_name(&self) -> &str {
        self.backend.name()
    }

    fn take_silence_notice(&mut self) -> bool {
        std::mem::take(&mut self.silence_notice)
    }

    fn master_volume(&self) -> f64 {
        self.backend.buses().master
    }

    fn sfx_volume(&self) -> f64 {
        self.backend.buses().sfx
    }

    fn music_volume(&self) -> f64 {
        self.backend.buses().music
    }

    fn weather_volume(&self) -> f64 {
        self.backend.buses().weather
    }

    fn mix(&self) -> Option<Buses> {
        Some(*self.backend.buses())
    }

    fn engine_volume(&self) -> f64 {
        self.backend.buses().engine
    }

    fn ui_volume(&self) -> f64 {
        self.backend.buses().ui
    }

    fn engine_running(&self) -> bool {
        self.backend.engine_running()
    }

    fn engine_starting(&self) -> bool {
        self.backend.engine_starting()
    }

    /// Public because a caller that caches "which cut is playing" has to
    /// cache the ROUTED key. Caching the band key instead meant that on the
    /// classic voice -- where every band maps to the one synth cut -- each
    /// rpm band change looked like a new sound and restarted the same file
    /// over itself, 120 ms of crossfade at a time, all the way down a grade.
    fn voice_key(&self, key: &str) -> String {
        Self::route_voice_key(key).to_owned()
    }

    fn play_if_idle(&mut self, key: &str, volume: f64, pan: f64) {
        if self.cues_muted && crate::audio::is_game_cue(key) {
            return;
        }
        let key = Self::route_voice_key(key);
        self.hold_cue(key);
        self.backend.play_if_idle(key, volume, pan);
    }

    fn update_cue(&mut self, key: &str, volume: f64, pan: f64) {
        let key = Self::route_voice_key(key);
        self.hold_cue(key);
        self.backend.update_cue(key, volume, pan);
    }

    fn set_cues_muted(&mut self, muted: bool) {
        self.cues_muted = muted;
    }

    fn play_with(&mut self, key: &str, volume: f64, pan: f64) {
        if self.cues_muted && crate::audio::is_game_cue(key) {
            return;
        }
        // Never sum identical, phase-aligned cursor clicks. Each distinct
        // frame still sounds, even if the preceding click is ringing out.
        if key == "ui/menu_move" && std::mem::replace(&mut self.menu_move_played, true) {
            return;
        }
        let switch_key = self.truck_switch_key(key);
        let key = Self::route_voice_key(switch_key.as_deref().unwrap_or(key));
        self.backend.play(key, volume, pan);
    }

    /// Real mechanical events never sound twice the same, so banked cuts
    /// (`base_01`..`base_NN`, the licensed overlay) play in a shuffled cycle
    /// -- every cut once before any repeats, never the same cut twice in a
    /// row. A clean clone without the bank keeps the single classic cue.
    fn play_bank_with(&mut self, base: &str, fallback: &str, volume: f64, pan: f64) {
        if self.cues_muted && crate::audio::is_game_cue(base) {
            return;
        }
        let preferred = match base {
            SHIFT_AUTO_BANK => SHIFT_CAB_BANK,
            BRAKE_CLUNK_BANK => BRAKE_APPLY_BANK,
            _ => base,
        };
        let keys = self.bank_keys(preferred);
        let (base, keys) = if keys.is_empty() && preferred != base {
            (base, self.bank_keys(base))
        } else {
            (preferred, keys)
        };
        if keys.is_empty() {
            self.play_with(fallback, volume, pan);
            return;
        }
        let mut order = self.bank_order.remove(base).unwrap_or_default();
        if order.is_empty() {
            order = self.rng.sample(&keys, keys.len());
            // A fresh shuffle may lead with the cut that just played; swap it
            // to the back so no cut ever sounds twice in a row.
            if order.len() > 1 && self.last_bank_key.get(base) == Some(&order[0]) {
                let last = order.len() - 1;
                order.swap(0, last);
            }
        }
        let key = order.remove(0);
        self.bank_order.insert(base.to_string(), order);
        self.last_bank_key.insert(base.to_string(), key.clone());
        // Per-trigger level jitter, ~±1.4 dB: no two clunks land identically.
        let jitter = self.rng.uniform(BANK_JITTER.0, BANK_JITTER.1);
        self.play_with(&key, volume * jitter, pan);
    }

    /// Shift-gap disengage: scale the engine bed below the load floor.
    ///
    /// 1.0 is normal running; the drive loop drops it through a shift's
    /// torque interrupt so the engine genuinely falls away, then eases it
    /// back as the clutch hooks up.
    fn set_engine_duck(&mut self, duck: f64) {
        self.backend.set_engine_duck(duck);
    }

    /// Step engine, weather, and music (the radio's slot) down under the
    /// event voice and back: 1.0 is the normal mix, [`SPEECH_DUCK_LEVEL`]
    /// while the road is talking. The player's volume settings are never
    /// touched -- the factor rides on top of them and every reapplication
    /// (a settings change, a new loop) keeps honoring it until the caller
    /// restores 1.0.
    fn set_speech_duck(&mut self, duck: f64) {
        self.backend.set_speech_duck(duck);
    }

    /// Pick the engine voice: the recorded multisample ring or the classic
    /// single pitched loop (the Hearken backend; the null backend has no model).
    ///
    /// Applies live -- a running engine re-voices in place at its current
    /// rpm without replaying the ignition crank, so the Settings toggle is
    /// an instant A/B.
    fn set_engine_voice(&mut self, classic: bool) {
        match self.backend.engine_voice_classic() {
            None => return,
            Some(current) if current == classic => {
                self.backend.set_engine_voice_classic(classic);
                return;
            }
            Some(_) => {}
        }
        self.backend.set_engine_voice_classic(classic);
        if self.backend.engine_running() {
            let (rpm, throttle) = self.backend.engine_last_rpm_throttle();
            self.backend.engine_stop(false);
            self.backend.engine_start(false);
            self.backend.set_engine_rpm(rpm, throttle);
        }
    }

    fn set_engine_voice_mode(&mut self, mode: ff_core::settings::EngineVoiceMode) {
        if self.backend.engine_voice_mode() == mode {
            return;
        }
        self.backend.set_engine_voice_mode(mode);
        if self.backend.engine_running() {
            let (rpm, throttle) = self.backend.engine_last_rpm_throttle();
            self.backend.engine_stop(false);
            self.backend.engine_start(false);
            self.backend.set_engine_rpm(rpm, throttle);
        }
    }

    fn select_truck_engine(&mut self, truck: &str) {
        self.selected_truck = ff_core::models::trucks::truck_model(truck).map(|_| truck.to_owned());
        self.resolved_control_keys.clear();
        if self.selected_truck.is_some() {
            // The horn follows the truck, even when the driver chooses the
            // recorded Mack or Classic engine instead of its usual diesel.
            use super::diesel::Bank;
            let horn = match Bank::for_truck(truck) {
                Some(Bank::Aero | Bank::Touring) => Some("vehicle/horn_dual"),
                Some(Bank::Classic | Bank::HeavyHauler | Bank::Mountain) => {
                    Some("vehicle/horn_long")
                }
                Some(Bank::City | Bank::Vocational) => Some("vehicle/horn_bright"),
                Some(Bank::Fleet) | None => None,
            };
            if let Some(key) = horn.filter(|key| self.asset_exists(key)) {
                self.resolved_control_keys
                    .insert("vehicle/horn".to_owned(), key.to_owned());
            }
            for (semantic, kind) in [
                ("cab/switch_rocker", "rocker"),
                ("cab/switch_detent", "detent"),
                ("cab/switch_cruise", "cruise"),
                ("cab/switch_radio", "radio"),
            ] {
                let candidate = format!("controls/{truck}/{kind}");
                let resolved = if self.asset_exists(&candidate) {
                    candidate
                } else {
                    String::new()
                };
                self.resolved_control_keys
                    .insert(semantic.to_string(), resolved);
            }
        }
        self.backend.select_truck_engine(truck);
    }

    /// Cached; call sites use it to prefer a licensed cue and fall back to
    /// the committed one -- or to stay silent where silence was the old
    /// behavior -- on a clean clone.
    fn has_asset(&mut self, key: &str) -> bool {
        let key = Self::route_voice_key(key);
        if key.starts_with("cab/window_")
            && self
                .hearken()
                .and_then(|backend| backend.power_window.as_ref())
                .and_then(|window| window.clip(key))
                .is_some()
        {
            return true;
        }
        if generated_sound(key).is_some() {
            // Synthesized cues are published after this engine was built, so a
            // miss cached before registration must never be the final answer.
            return true;
        }
        if let Some(known) = self.asset_known.get(key) {
            return *known;
        }
        let known = self.asset_exists(key);
        self.asset_known.insert(key.to_owned(), known);
        known
    }

    fn start_tracked_once(&mut self, channel: u32, key: &str, volume: f64) {
        self.backend.start_tracked_once(channel, key, volume);
    }

    fn start_loop_with(&mut self, channel: u32, key: &str, volume: f64, fade_ms: u32) {
        let key = Self::route_voice_key(key);
        self.backend.start_loop(channel, key, volume, fade_ms);
    }

    fn set_loop_volume(&mut self, channel: u32, volume: f64) {
        self.backend.set_loop_volume(channel, volume);
    }

    fn set_loop_pan(&mut self, channel: u32, pan: f64) {
        self.backend.set_loop_pan(channel, pan);
    }

    fn set_traffic_position(&mut self, channel: u32, pan: f64, azimuth: Option<f64>) {
        self.backend.set_traffic_position(channel, pan, azimuth);
    }

    fn set_loop_rate(&mut self, channel: u32, rate: f64) {
        self.backend.set_loop_rate(channel, rate);
    }

    fn stop_loop_with(&mut self, channel: u32, fade_ms: u32) {
        self.backend.stop_loop(channel, fade_ms);
    }

    /// The attack before the loop start plays once, then the region repeats
    /// until `release_sustain_loop`, which lets the release tail after the
    /// loop end play out. Ideal for held sounds (a horn, a siren) that should
    /// sustain naturally and ring out on release.
    fn start_sustain_loop_with(
        &mut self,
        channel: u32,
        key: &str,
        spec: SustainLoopSpec,
        volume: f64,
    ) {
        self.backend.start_sustain_loop(channel, key, spec, volume);
    }

    fn release_sustain_loop_with(&mut self, channel: u32, fade_ms: u32) {
        self.backend.release_sustain_loop(channel, fade_ms);
    }

    /// Call this every frame for as long as the alert applies. The tone
    /// starts on the first call and stops itself a fraction of a second
    /// after the calls stop, so it can never be left ringing by a caller
    /// that returned early, ended, or lost the frame to a menu. Calling it
    /// again after a silencing transition brings the same tone back.
    fn hold_alert_with(&mut self, key: &str, volume: f64, fade_ms: u32) {
        self.start_loop_with(CH_ALERT, key, volume, fade_ms);
        self.alert_hold_key = key.to_string();
        self.alert_hold_s = ALERT_HOLD_TIMEOUT_S;
    }

    fn release_alert_with(&mut self, fade_ms: u32) {
        if self.alert_hold_key.is_empty() {
            return;
        }
        self.alert_hold_key.clear();
        self.alert_hold_s = 0.0;
        self.stop_loop_with(CH_ALERT, fade_ms);
    }

    /// Mark the cue `name` as still going, for the next moment only.
    ///
    /// The caller plays the sound; this is only the latch that says the
    /// caller is still there. Call it every frame the cue applies. See
    /// [`CUE_HOLD_TIMEOUT_S`]: the countdown runs on the app's audio clock,
    /// which ticks on every screen, so an owner that stopped getting the
    /// frame lapses instead of picking up where it left off.
    fn hold_cue(&mut self, name: &str) {
        self.cue_holds.insert(name.to_string(), CUE_HOLD_TIMEOUT_S);
    }

    /// Whether `name` was re-asserted recently enough to still be live.
    fn cue_held(&self, name: &str) -> bool {
        self.cue_holds.get(name).copied().unwrap_or(0.0) > 0.0
    }

    /// Drop the latch on `name` now, having ended the cue deliberately.
    fn release_cue(&mut self, name: &str) {
        self.release_cue_with(name, 0);
    }

    fn release_cue_with(&mut self, name: &str, fade_ms: u32) {
        self.cue_holds.remove(name);
        self.backend.stop_cue(name, fade_ms);
    }

    /// `play_start_sound` true (a deliberate ignition) plays the ignition
    /// one-shot and crossfades it into the idle loop at the clip's tail. Pass
    /// false to bring the running-engine loop up silently -- e.g. when
    /// resuming a saved trip whose engine was already on, or returning from
    /// an in-trip menu -- so the crank never replays.
    fn engine_start_with(&mut self, play_start_sound: bool) {
        self.backend.engine_start(play_start_sound);
    }

    fn engine_stop_with(&mut self, shutdown_sound: bool) {
        self.reverse_stop();
        self.backend.engine_stop(shutdown_sound);
    }

    fn update(&mut self, dt: f64) {
        self.menu_move_played = false;
        self.backend.update(dt);
        // A device opened off the loop that would not open after all: the
        // menu says so, once.
        if self.backend.take_device_notice() {
            log::warn!("No sound device opened; running silent");
            self.silence_notice = true;
        }
        // The held-alert watchdog. This runs from the app loop no matter which
        // screen is up, so a tone whose owner stopped updating goes quiet on
        // its own instead of running until the player quits the game.
        if self.alert_hold_s > 0.0 {
            self.alert_hold_s -= dt;
            if self.alert_hold_s <= 0.0 {
                self.release_alert();
            }
        }
        // Same watchdog for the latches whose sound the owner plays itself.
        if !self.cue_holds.is_empty() {
            for left in self.cue_holds.values_mut() {
                *left -= dt;
            }
            self.cue_holds.retain(|name, left| {
                if *left <= 0.0 {
                    self.backend.stop_cue(name, 0);
                    false
                } else {
                    true
                }
            });
        }
    }

    fn set_engine_pan(&mut self, pan: f64) {
        self.backend.set_engine_pan(pan);
    }

    fn set_engine_rpm_with(&mut self, rpm: f64, throttle: f64) {
        self.backend.set_engine_rpm(rpm, throttle);
    }

    /// Tire-on-asphalt loop whose volume and pitch track speed.
    fn set_road_noise(&mut self, speed_mps: f64) {
        self.backend.set_road_noise(speed_mps);
    }

    /// Play a weather ambience loop, e.g. `weather/rain_light`.
    fn set_weather_with(&mut self, key: Option<&str>, intensity: f64) {
        match key {
            None => self.stop_loop_with(CH_WEATHER, 1200),
            Some(key) => {
                let level = intensity.min(1.0) * self.outside_lift;
                self.start_loop_with(CH_WEATHER, key, level, 1200);
            }
        }
    }

    fn set_wind(&mut self, intensity: f64) {
        if intensity < 0.05 {
            self.stop_loop_with(CH_WEATHER_B, 1500);
        } else {
            let level = intensity.min(1.0) * self.outside_lift;
            self.start_loop_with(CH_WEATHER_B, "weather/wind", level, 1500);
        }
    }

    fn set_outside_lift(&mut self, lift: f64) {
        self.outside_lift = lift.max(0.0);
        self.backend.set_outside_lift(self.outside_lift);
    }

    fn set_audio_view(&mut self, view: super::AudioView) {
        self.backend.set_audio_view(view);
    }

    fn set_listening_mode(&mut self, mode: ff_core::settings::ListeningMode) {
        self.backend.set_listening_mode(mode);
    }

    fn set_radio_voicing(&mut self, voicing: Option<RadioVoicing>) {
        self.backend.set_radio_voicing(voicing);
    }

    fn set_ambient_with(&mut self, key: Option<&str>, volume: f64) {
        match key {
            None => self.stop_loop_with(CH_AMBIENT, 800),
            Some(key) => self.start_loop_with(CH_AMBIENT, key, volume, 800),
        }
    }

    fn horn_start(&mut self) {
        let horn = self.truck_switch_key("vehicle/horn");
        self.start_sustain_loop_with(
            CH_HORN,
            horn.as_deref().unwrap_or("vehicle/horn"),
            HORN_LOOP,
            1.0,
        );
    }

    fn horn_stop(&mut self) {
        // Let the horn's natural release ring out instead of cutting it short.
        self.release_sustain_loop_with(CH_HORN, 0);
    }

    fn reverse_start(&mut self) {
        self.backend.reverse_start();
    }

    fn reverse_stop(&mut self) {
        self.backend.reverse_stop();
    }

    fn train_scene(
        &mut self,
        scene: &ff_core::sim::trains::scene::SoundScene,
        events: &[ff_core::sim::trains::scene::Event],
        mix: super::TrainMix,
    ) {
        if let Some(backend) = self.hearken_mut() {
            backend.train_scene(scene, events, mix);
        }
    }

    fn stop_world(&mut self) {
        if let Some(backend) = self.hearken_mut() {
            backend.stop_trains();
        }
        self.engine_stop_with(false);
        for (key, _) in self.cue_holds.drain() {
            self.backend.stop_cue(&key, 0);
        }
        // A pause or an arrival cuts the alert now, without the watchdog's
        // fraction of a second of tone over the top of the menu.
        self.release_alert_with(200);
        // The glass freezes with the drive, even halfway through travel.
        self.stop_loop_with(CH_CAB_WINDOW, 25);
        self.stop_loop_with(super::CH_WILDLIFE, 90);
        self.stop_loop_with(super::CH_APU_TRANSITION, 35);
        self.stop_loop_with(super::CH_REEFER_ENGAGE, 35);
        for ch in [
            CH_ROAD,
            CH_TREAD_HUM,
            super::CH_SLIPSTREAM,
            CH_TIRE_SPRAY,
            CH_TIRE_MATERIAL,
            CH_WEATHER,
            CH_WEATHER_B,
            CH_AMBIENT,
            CH_HORN,
            CH_AIR,
            CH_JAKE,
            CH_RADIO_FX,
            // The edge texture is road noise like the rest: left out, a driver
            // who paused with a tire on the rumble strip took the strip into
            // the menu with them. It comes back on its own when the drive does.
            CH_EDGE,
            // The liquid wash is gated like the jake and the air, so it gets
            // the same treatment: a tank still sloshing when the menu opened
            // must not be heard through it, and update_liquid_cues restarts
            // it on its own once driving resumes if the wave is still live.
            CH_SURGE,
            // The weigh-station bed and the lane-guide tone are both plain
            // per-frame loops with no dead-man's switch of their own: leave
            // the state and nothing is left to stop them (the siren's own
            // switch never gets a tick to fire either, so it is released
            // explicitly by its owner in `exit_drive` instead).
            CH_SCALE,
            CH_LANE_GUIDE,
            // Traffic sounds and the freeway bed: the driving state sets
            // them every frame and restarts them when the drive resumes.
            CH_TRAFFIC_SOUNDS[0],
            CH_TRAFFIC_SOUNDS[1],
            CH_TRAFFIC_SOUNDS[2],
            CH_TRAFFIC_BED,
            // The cab's window rush, blower, and rain-on-glass: set every frame at the wheel.
            CH_CAB_WIND,
            CH_CAB_FAN,
            CH_RAIN_GLASS,
            CH_APU,
            CH_REEFER,
            CH_REEFER_COMPRESSOR,
            // The outside beds, also set every frame at the wheel.
            CH_OUTSIDE[0],
            CH_OUTSIDE[1],
            CH_OUTSIDE[2],
            CH_OUTSIDE[3],
            // The tires' song, bridge deck bed, turbo spool and axle whine,
            // set every frame at the wheel.
            CH_ROAD_SONG,
            CH_BRIDGE_DECK,
            CH_TURBO,
            CH_DIFF,
        ] {
            self.stop_loop_with(ch, 400);
        }
        self.set_outside_lift(1.0);
    }

    /// Stream a music track, e.g. `play_music("menu_theme")`.
    fn play_music_with(&mut self, track: &str, fade_ms: u32) {
        self.backend.play_music(track, fade_ms);
    }

    /// Stream a music track from `start_s` seconds in, for tuning into a
    /// station that was already playing it.
    fn play_music_at(&mut self, track: &str, fade_ms: u32, start_s: f64) {
        self.backend.play_music_at(track, fade_ms, start_s);
    }

    /// Stream a music track with explicit crossfade, seek, and loudness trim.
    fn play_music_transition(
        &mut self,
        track: &str,
        transition: ff_core::music_playback::MusicTransition,
    ) {
        self.backend.play_music_transition(track, transition);
    }

    /// Loop a shipped music track seamlessly on the music bus.
    fn play_music_loop(&mut self, track: &str, fade_ms: u32) {
        self.backend.play_music_loop(track, fade_ms);
    }

    /// Stream a live radio URL when the active backend supports it.
    fn play_radio_stream_with(&mut self, url: &str, fade_ms: u32) -> Result<(), AudioError> {
        self.backend.play_radio_stream(url, fade_ms)
    }

    /// Play one local media file (a personal playlist entry) as music.
    fn play_music_file_with(&mut self, path: &str, fade_ms: u32) -> Result<(), AudioError> {
        self.backend.play_music_file(path, fade_ms)
    }

    fn music_playing(&self) -> bool {
        self.backend.music_playing()
    }

    fn music_length_s(&self) -> Option<f64> {
        self.backend.music_length_s()
    }

    fn radio_now_playing(&self) -> Option<String> {
        self.backend.radio_now_playing()
    }

    fn stop_music_with(&mut self, fade_ms: u32) {
        self.backend.stop_music(fade_ms);
    }

    fn set_volumes(&mut self, volumes: &VolumeUpdate) {
        self.backend.set_volumes(volumes);
        // The other half of a silence report: a healthy backend playing at
        // zero looks exactly like a broken one until the levels are written
        // down. Logged on change only, so it cannot flood the file.
        if self.logged_volumes.as_ref() != Some(volumes) {
            self.logged_volumes = Some(*volumes);
            log::info!("Volumes: {volumes}");
        }
    }

    fn shutdown(&mut self) {
        self.backend.shutdown();
    }
}

#[cfg(test)]
mod tests;
