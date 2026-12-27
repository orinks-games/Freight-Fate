//! The Hearken implementation of [`AudioBackend`]: Freight Fate's sounds,
//! music and radio through Hearken's pool of sounds over Kira. It replaced
//! BASS, and everything the facade asks is answered the way BASS answered
//! it:
//!
//! * **Levels are computed here, bit for bit as BASS computed them.** Every
//!   Hearken bus stays at 1.0 and each sound is sent its absolute level,
//!   `clamp(volume * category * master)`, so a bank's level jitter above
//!   unity and the engine's load contour land exactly where they did.
//! * **Shapes are BASS's.** Kira is opened with linear-amplitude fades and
//!   ramps and a balance pan law, a level or pan the game sets is set at
//!   once, and a slide the game asks for (a 120 ms pitch slide, a loop's
//!   fade in) is the one it asked for.
//! * **Clips come from the game's own lookup** ([`FfClips`]), as bytes, and
//!   a missing key plays nothing rather than a stand-in tone.
//! * **The device opens off the game loop** ([`HearkenBackend::deferred`]):
//!   the game starts on Hearken's silent stand-in and the pool swaps the
//!   device in when it opens, carrying every loop across; a music track
//!   started meanwhile is played again from the top.
//!
//! Split over four files: this one (construction, one-shots, loops, the
//! sustain loop, volumes, shutdown, inspection), `hearken_engine` (the
//! engine ring, ignition, `update`), `hearken_music` (music
//! tracks and playlist files) and `hearken_radio` (live stations).

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use ff_core::audio_fades::FadeScheduler;
use ff_core::audio_loops::SustainLoopSpec;
use ff_core::settings::ListeningMode;
use ff_core::sim::turbo::{TURBO_BLOWOFF_KEY, TURBO_SPOOL_KEY};
use hearken::audio::{
    Audio as Pool, Bus, CabSpeakers, CabSpeakersParams, Insert, LoopRegion, Sound, Start,
};

use super::backend::{loop_category, one_shot_category, Buses, Category, VolumeUpdate};
use super::hearken_clips::{clip_sample_rate, FfClips};
use super::hearken_powertrain::{
    Powertrain, AIR_DETAIL_BUS, AUTO_SHIFT_BUS, CAB_RUSH_BUS, EXTERIOR_BUS, RELEASE_BUS, SPOOL_BUS,
    TRAFFIC_PASS_BUS,
};
use super::hearken_radio::{RadioConnect, RadioPlaying};
use super::output::{self, OutputWidth};
use super::{
    KeyProbe, RadioVoicing, CH_ALERT, CH_BRIDGE_DECK, CH_RADIO_FX, CH_RAIN_GLASS, CH_REVERSE,
    CH_ROAD, CH_ROAD_SONG, CH_TIRE_MATERIAL, CH_TIRE_SPRAY, CH_TRAFFIC_BED, CH_TREAD_HUM, CH_TURBO,
    CH_WEATHER, CH_WEATHER_B, ENGINE_RPM_IDLE,
};

/// The radio's own sounds (its hiss bed, pickets and static) ride this bus
/// so the cab-speaker voicing reaches them along with the station. Like
/// every bus it stays at 1.0: it changes no level.
pub(super) const RADIO_BUS: Bus = Bus("radio_sounds");

/// How much louder the far (right) door speaker plays than Hearken's
/// default, as a gain: 30 percent. A player heard the left speaker as too
/// dominant (via Josh, 2026-10-20). The far speaker still arrives later than
/// the near one and keeps its own room, so the radio still leans to the
/// driver's side, just less.
pub(super) const RADIO_FAR_SPEAKER_LIFT: f32 = 1.3;

/// How much later the far speaker arrives, in ms. Hearken's default is
/// 0.75 ms, about the widest gap between a listener's two ears, so on
/// headphones it pulled the radio almost fully left whatever the far
/// speaker's level (an early side outweighs several dB of level). At 0.3 ms
/// the radio sits near center with a slight lean to the driver.
pub(super) const RADIO_FAR_SPEAKER_DELAY_MS: f32 = 0.3;

/// The cab-speaker voicing the radio plays through: Hearken's truck stereo
/// with the far speaker lifted by [`RADIO_FAR_SPEAKER_LIFT`] and arriving
/// [`RADIO_FAR_SPEAKER_DELAY_MS`] after the near one.
pub(super) fn radio_cab_params() -> CabSpeakersParams {
    let base = CabSpeakersParams::default();
    CabSpeakersParams {
        far_db: base.far_db + 20.0 * RADIO_FAR_SPEAKER_LIFT.log10(),
        far_delay_ms: RADIO_FAR_SPEAKER_DELAY_MS,
        ..base
    }
}

fn cab_amount(voicing: RadioVoicing) -> f32 {
    if voicing.cab_speakers {
        1.0
    } else {
        0.0
    }
}

/// How long flipping Radio sound between cab speakers and clean
/// crossfades.
pub(super) const RADIO_VOICING_SWITCH_MS: u32 = 300;

/// How long the voicing takes to follow the glass from one frame's
/// position to the next: a little over a frame, so the 2 s travel glides.
pub(super) const RADIO_WINDOW_FOLLOW_MS: u32 = 50;

/// The bus a non-traffic loop rides: radio, turbo spool, and exterior
/// weather, road, and traffic beds carry their own cab-glass inserts.
pub(super) fn loop_bus(channel: u32) -> Bus {
    if channel == CH_RADIO_FX {
        RADIO_BUS
    } else if channel == super::CH_TURBO {
        SPOOL_BUS
    } else if channel == super::CH_CAB_WIND {
        CAB_RUSH_BUS
    } else if matches!(channel, super::CH_AIR | super::CH_BRAKE) {
        AIR_DETAIL_BUS
    } else if matches!(
        channel,
        CH_ROAD
            | CH_TREAD_HUM
            | super::CH_SLIPSTREAM
            | CH_TIRE_SPRAY
            | CH_TIRE_MATERIAL
            | CH_ROAD_SONG
            | CH_BRIDGE_DECK
            | CH_TRAFFIC_BED
            | CH_WEATHER
            | CH_WEATHER_B
    ) {
        EXTERIOR_BUS
    } else {
        bus_of(loop_category(channel))
    }
}

/// Exterior location beds follow the glass only while played inside the cab.
fn cab_location_bed(channel: u32, key: &str) -> bool {
    match channel {
        super::CH_AMBIENT => matches!(
            key,
            "ambient/truck_stop"
                | "ambient/warehouse"
                | "poi/rest_stop_night"
                | "poi/weigh_station_lane"
                | "poi/facility_gate"
        ),
        super::CH_SCALE => key == "poi/weigh_station_lane",
        _ => false,
    }
}

/// Held reference samples keep the alert watchdog and use the live cue's mix and bus.
fn loop_mix_channel(channel: u32, key: &str) -> u32 {
    if channel != CH_ALERT {
        return channel;
    }
    match key {
        "vehicle/road" => CH_ROAD,
        "vehicle/tread_hum" => CH_TREAD_HUM,
        "vehicle/slipstream" => super::CH_SLIPSTREAM,
        "vehicle/tire_spray" => CH_TIRE_SPRAY,
        "vehicle/concrete_roll" | "vehicle/grooved_roll" | "vehicle/gravel_roll" => {
            CH_TIRE_MATERIAL
        }
        ff_core::sim::turbo::TURBO_SPOOL_KEY => super::CH_TURBO,
        key if key.starts_with("cab/rain_glass_") => CH_RAIN_GLASS,
        key if key.starts_with("weather/") => CH_WEATHER,
        _ => channel,
    }
}

/// Radio, turbo releases, and exterior weather, road-surface, and traffic cues
/// carry their own filters on dedicated buses.
pub(super) fn one_shot_bus(key: &str, category: Category) -> Bus {
    if output::is_listening_preview(key) {
        Bus::EFFECTS
    } else if key.starts_with("radio/") {
        RADIO_BUS
    } else if key == ff_core::sim::turbo::TURBO_BLOWOFF_KEY {
        RELEASE_BUS
    } else if matches!(
        key,
        "vehicle/air_dryer_purge_cab" | "vehicle/air_dryer_purge" | "vehicle/brake_air"
    ) {
        AIR_DETAIL_BUS
    } else if matches!(
        key.strip_prefix("vehicle/shift_cab_").map(str::as_bytes),
        Some([b'0', b'1'..=b'8'])
    ) {
        AUTO_SHIFT_BUS
    } else if key.starts_with("traffic/") {
        TRAFFIC_PASS_BUS
    } else if key.starts_with("weather/") || category == Category::Road {
        EXTERIOR_BUS
    } else {
        bus_of(category)
    }
}

/// The bus a category rides. Player levels are computed before the pool;
/// only selected world buses also carry viewpoint balance.
pub(super) fn bus_of(category: Category) -> Bus {
    match category {
        Category::Engine => Bus("engine"),
        Category::Weather => Bus("weather"),
        Category::Outside => Bus("outside"),
        Category::RoadNoise => Bus("road_noise"),
        Category::Road => Bus("road"),
        Category::Ui => Bus::UI,
        Category::Siren => Bus("siren"),
        Category::Sfx => Bus::EFFECTS,
    }
}

/// `volume * category * master`, clamped, as BASS set it.
pub(super) fn level(buses: &Buses, category: Category, volume: f64) -> f32 {
    (volume * buses.category_volume(category) * buses.master).clamp(0.0, 1.0) as f32
}

/// A loop on a reserved slot: its key, the gain the facade gave it, the
/// sound, and the last playback rate a slide was sent toward.
pub(super) struct LoopEntry {
    pub key: String,
    category: Category,
    pub gain: f64,
    pub sound: Sound,
    pub rate: Option<f64>,
    pub pan: f64,
    pub azimuth: Option<f64>,
}

/// What one engine loop plays within its RPM band.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BandRole {
    /// The band's only loop, at the band's whole weight.
    Solo,
    /// The on-throttle half of a pair, weighted by the square root of throttle.
    Pull,
    /// The off-throttle half, weighted by the square root of what is left.
    Coast,
}

/// One loop of the multisample ring, as BASS kept it, with the playback
/// rate in place of BASS's frequency.
pub(super) struct EngineBand {
    pub native: f64,
    pub sound: Sound,
    pub last_rate: f64,
    pub last_volume: f64,
    /// The RPM band this loop belongs to, from idle (0) up.
    pub band: usize,
    pub role: BandRole,
}

/// A read-only view of one engine loop, for tests and diagnostics.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HearkenEngineBand {
    pub native: f64,
    pub sound: Sound,
    /// The playback rate last applied to the recording.
    pub last_rate: f64,
    /// The last volume applied to the band.
    pub last_volume: f64,
    pub band: usize,
    pub role: BandRole,
}

/// A previous music sound still fading out during a crossfade, along with
/// its gain trim and fade schedule so mute / ducking / volume changes apply
/// to it immediately without cancelling its fade-out.
pub(super) struct OutgoingMusic {
    pub sound: Sound,
    pub gain: f32,
    pub started: Instant,
    pub fade_ms: u32,
}

/// The music request to play again when the sound device opens: a track or
/// a file started on the silent stand-in was a one-shot the swap let go.
pub(super) enum MusicReplay {
    Track {
        track: String,
        transition: ff_core::music_playback::MusicTransition,
    },
    Loop {
        track: String,
        fade_ms: u32,
    },
    File {
        path: String,
        fade_ms: u32,
    },
}

pub struct HearkenBackend {
    pub(super) audio: Pool,
    pub(super) cab_scene: Option<super::hearken_cab::CabScene>,
    pub(super) buses: Buses,
    pub(super) enabled: bool,
    /// The sound device would not open, so the pool plays through
    /// Hearken's silent backend: audibly no backend at all.
    pub(super) no_device: bool,
    pub(super) loops: HashMap<u32, LoopEntry>,
    /// At most one outgoing layer per weather/glass channel.
    pub(super) weather_transitions: HashMap<u32, weather::WeatherTransition>,
    pub(super) sustains: HashSet<u32>,
    /// slot -> (key, sound) still ringing out its release tail after a
    /// release. A fresh press fades it out before the next attack.
    pub(super) releasing: HashMap<u32, (String, Sound)>,
    pub(super) exclusive_cues: HashMap<String, (Sound, f64)>,
    pub(super) listening_mode: ListeningMode,
    pub(super) output_width: OutputWidth,
    pub(super) music_track: Option<String>,
    pub(super) music_sound: Option<Sound>,
    /// The previous music sound still fading out during a crossfade, so
    /// `stop_music`, `set_volumes`, and overlapping segues keep it in sync.
    pub(super) music_outgoing: Option<OutgoingMusic>,
    /// Per-track linear loudness trim applied on top of `buses.music_level()`.
    pub(super) music_gain: f32,
    /// The playing track's length, read when it started.
    pub(super) music_length: Option<f64>,
    /// The track or file on the music channel, to play again if the sound
    /// device opens under it.
    pub(super) music_request: Option<MusicReplay>,
    /// The station on the music channel, when it is a station.
    pub(super) radio: Option<RadioPlaying>,
    /// A station still connecting.
    pub(super) radio_connect: Option<RadioConnect>,
    pub(super) radio_failed_url: Option<String>,
    /// Stream addresses YouTube links resolved to, while they last.
    pub(super) youtube: super::youtube::Resolved,
    /// The device is still opening behind the silent stand-in.
    pub(super) opening: bool,
    /// A deferred open failed and the facade has not been told.
    pub(super) device_notice: bool,
    pub(super) engine_pan: f64,
    pub(super) engine_running: bool,
    /// The recorded classic loop, when that voice is selected.
    pub(super) engine_sound: Option<Sound>,
    pub(super) cab_diesel: Option<Sound>,
    pub(super) selected_truck: Option<String>,
    pub(super) power_window: Option<super::power_window::PowerWindow>,
    pub(super) selected_bank: Option<super::diesel::Bank>,
    pub(super) running_bank: Option<super::diesel::Bank>,
    pub(super) bank_turbo: super::hearken_turbo::BankTurbo,
    pub(super) engine_bands: Vec<EngineBand>,
    /// The stepped engine's loops, one per band; empty for five bands.
    pub(super) engine_ladder: Vec<super::hearken_ladder::LadderLoop>,
    pub(super) engine_stereo_ring: bool,
    pub(super) engine_voice_mode: ff_core::settings::EngineVoiceMode,
    pub(super) engine_ignition: ff_core::engine_audio::IgnitionPlayback<Sound>,
    pub(super) engine_intro_gain: Rc<Cell<f64>>,
    pub(super) intro_applied: f64,
    pub(super) engine_last_rpm: f64,
    pub(super) engine_last_throttle: f64,
    /// The driver window's lift on the tire loop, 1.0 with it up.
    pub(super) road_lift: f64,
    road_pan: f64,
    pub(super) engine_duck: f64,
    pub(super) fades: FadeScheduler,
    pub(super) key_filter: Option<KeyProbe>,
    pub(super) requested_keys: Option<Vec<String>>,
    /// The cab-speaker voicing the radio plays through while driving,
    /// shared by every radio sound that carries it.
    pub(super) radio_cab: CabSpeakers,
    pub(super) powertrain: Powertrain,
    /// The voicing last asked for; `None` off the road.
    pub(super) radio_voicing: Option<RadioVoicing>,
}

impl HearkenBackend {
    fn from_pool(mut audio: Pool, output_width: OutputWidth) -> Self {
        // Freight Fate is silent where a sound is missing, and registers
        // generated sounds as it runs.
        audio.set_default_fallback(false);
        // The radio's own sounds always carry the voicing; the music
        // channel only while driving (`set_radio_voicing`), so menu music
        // never does.
        let radio_cab = CabSpeakers::new(radio_cab_params());
        let powertrain = Powertrain::new(&mut audio);
        audio.set_bus_insert(RADIO_BUS, Some(Insert::CabSpeakers(radio_cab.clone())));
        log::info!("Hearken audio over {}", audio.backend_name());
        Self {
            audio,
            cab_scene: None,
            buses: Buses::new(),
            enabled: true,
            no_device: false,
            loops: HashMap::new(),
            weather_transitions: HashMap::new(),
            sustains: HashSet::new(),
            releasing: HashMap::new(),
            exclusive_cues: HashMap::new(),
            listening_mode: ListeningMode::default(),
            output_width,
            music_track: None,
            music_sound: None,
            music_outgoing: None,
            music_gain: 1.0,
            music_length: None,
            music_request: None,
            radio: None,
            radio_connect: None,
            radio_failed_url: None,
            youtube: Default::default(),
            opening: false,
            device_notice: false,
            engine_pan: 0.0,
            engine_running: false,
            engine_sound: None,
            cab_diesel: None,
            selected_truck: None,
            power_window: None,
            selected_bank: None,
            running_bank: None,
            bank_turbo: Default::default(),
            engine_bands: Vec::new(),
            engine_ladder: Vec::new(),
            engine_stereo_ring: false,
            engine_voice_mode: ff_core::settings::EngineVoiceMode::TruckSpecific,
            engine_ignition: ff_core::engine_audio::IgnitionPlayback::Inactive,
            engine_intro_gain: Rc::new(Cell::new(1.0)),
            intro_applied: 1.0,
            engine_last_rpm: ENGINE_RPM_IDLE,
            engine_last_throttle: 0.0,
            road_lift: 1.0,
            road_pan: 0.0,
            engine_duck: 1.0,
            fades: FadeScheduler::new(),
            key_filter: None,
            requested_keys: None,
            radio_cab,
            powertrain,
            radio_voicing: None,
        }
    }

    /// The radio's voicing while driving; `None` takes it off the music
    /// channel so what starts there next (menu music) plays clean. A sound
    /// already playing keeps the voicing it started with, so a station
    /// fading out at the end of a drive fades out as it sounded.
    pub(super) fn set_radio_voicing(&mut self, voicing: Option<RadioVoicing>) {
        let was = self.radio_voicing;
        if voicing == was {
            return;
        }
        self.radio_voicing = voicing;
        self.sync_cab_scene();
        let Some(now) = voicing else {
            self.audio.set_bus_insert(Bus::MUSIC, None);
            self.powertrain.set_window(0.0, 0);
            return;
        };
        if was.is_none() {
            self.audio.set_bus_insert(
                Bus::MUSIC,
                Some(Insert::CabSpeakers(self.radio_cab.clone())),
            );
        }
        match was {
            // A drive's first frame lands at once; a flip of the setting
            // crossfades.
            None => self.radio_cab.set_amount(cab_amount(now), 0),
            Some(before) if before.cab_speakers != now.cab_speakers => self
                .radio_cab
                .set_amount(cab_amount(now), RADIO_VOICING_SWITCH_MS),
            Some(_) => {}
        }
        if was.is_none_or(|before| before.window != now.window) {
            let ramp = if was.is_none() {
                0
            } else {
                RADIO_WINDOW_FOLLOW_MS
            };
            // The drive sends the glass position even with the radio off.
            // Only the radio follows the player's speaker preference.
            let glass = now.window.clamp(0.0, 1.0) as f32;
            self.radio_cab.set_window(glass, ramp);
            self.powertrain.set_window(glass, ramp);
        }
    }

    /// The radio's cab voicing, for tests and diagnostics.
    pub fn radio_cab(&self) -> &CabSpeakers {
        &self.radio_cab
    }

    /// Whether the sound device would not open (the pool is silent).
    pub fn no_device(&self) -> bool {
        self.no_device
    }

    /// Whether the device is still opening behind the silent stand-in.
    pub fn opening(&self) -> bool {
        self.opening
    }

    /// Follow a deferred open, first thing in `update` after the pool's own:
    /// once the device is in, a music track is played again; once it has
    /// failed, the notice is armed. Hearken's own notice text is never
    /// spoken: the facade's flag drives the game's line.
    pub(super) fn follow_open(&mut self) {
        if !self.opening || self.audio.opening() {
            return;
        }
        self.opening = false;
        if self.audio.take_notice().is_some() {
            self.no_device = true;
            self.device_notice = true;
            return;
        }
        self.replay_music_after_open();
    }

    /// True once, when a deferred open has failed and nobody has said so.
    pub fn take_device_notice(&mut self) -> bool {
        std::mem::take(&mut self.device_notice)
    }

    // -- assets -------------------------------------------------------------

    /// The bytes for one playback of `key`, through the recorder and the
    /// key filter, as BASS's `sfx_stream` asked for them.
    pub(super) fn sfx_bytes(&mut self, key: &str) -> Option<Arc<[u8]>> {
        if !self.sfx_allowed(key) {
            return None;
        }
        self.ordinary_sfx_bytes(key)
    }

    fn ordinary_sfx_bytes(&self, key: &str) -> Option<Arc<[u8]>> {
        if let Some(clip) = self
            .power_window
            .as_ref()
            .and_then(|window| window.clip(key))
        {
            return Some(Arc::clone(clip));
        }
        let Some((data, _ext)) = FfClips::sfx(key) else {
            log::warn!("Missing sound: {key}");
            return None;
        };
        Some(data)
    }

    /// Notes `key` as requested and says whether the key filter lets it
    /// play; every sound start passes through here.
    pub(super) fn sfx_allowed(&mut self, key: &str) -> bool {
        if let Some(recorder) = self.requested_keys.as_mut() {
            recorder.push(key.to_string());
        }
        self.key_filter.as_ref().is_none_or(|filter| filter(key))
    }

    /// Start `key` as `start` says, on `bus`; `None` when there is nothing
    /// to play or it will not play.
    pub(super) fn start_sfx(&mut self, key: &str, bus: Bus, start: Start) -> Option<Sound> {
        self.start_sfx_routed(key, bus, start, false)
    }

    fn start_sfx_routed(
        &mut self,
        key: &str,
        bus: Bus,
        start: Start,
        bank_turbo: bool,
    ) -> Option<Sound> {
        if !self.sfx_allowed(key) {
            return None;
        }
        if bank_turbo {
            if let Some(sound) = self.bank_turbo.play(&mut self.audio, key, bus, start) {
                return Some(sound);
            }
        }
        let data = self.ordinary_sfx_bytes(key)?;
        let sound = self.play_with_positions(key, data, bus, start);
        if sound == Sound::NONE {
            log::warn!("Could not play {key}");
            return None;
        }
        Some(sound)
    }

    // -- one-shots ----------------------------------------------------------

    pub(super) fn play(&mut self, key: &str, volume: f64, pan: f64) {
        self.start_one_shot(key, volume, pan);
    }

    pub(super) fn play_if_idle(&mut self, key: &str, volume: f64, pan: f64) {
        let audio = &self.audio;
        self.exclusive_cues
            .retain(|_, (sound, _)| audio.is_playing(*sound));
        if self.exclusive_cues.contains_key(key) {
            self.update_cue(key, volume, pan);
            return;
        }
        if let Some(sound) = self.start_one_shot(key, volume, pan) {
            self.exclusive_cues.insert(key.to_string(), (sound, pan));
        }
    }

    pub(super) fn update_cue(&mut self, key: &str, volume: f64, pan: f64) {
        let Some((sound, requested_pan)) = self.exclusive_cues.get_mut(key) else {
            return;
        };
        *requested_pan = pan;
        let sound = *sound;
        let level = level(&self.buses, one_shot_category(key), volume);
        self.audio.set_volume_over(sound, level, 0);
        let pan = self.cue_pan(key, pan);
        self.audio.set_pan_over(sound, pan, 0);
    }

    pub(super) fn stop_cue(&mut self, key: &str, fade_ms: u32) {
        if let Some((sound, _)) = self.exclusive_cues.remove(key) {
            self.audio.stop(sound, fade_ms);
        }
    }

    fn start_one_shot(&mut self, key: &str, volume: f64, pan: f64) -> Option<Sound> {
        let category = one_shot_category(key);
        let start = Start::ONCE.volume(level(&self.buses, category, volume));
        if let Some(pos) = self.cab_position(key, pan) {
            return self.play_cab_detail(key, pos, start);
        }
        let start = start.pan(self.cue_pan(key, pan));
        self.start_sfx_routed(
            key,
            one_shot_bus(key, category),
            start,
            key == TURBO_BLOWOFF_KEY,
        )
    }

    pub(super) fn start_tracked_once(&mut self, channel: u32, key: &str, volume: f64) {
        self.stop_loop(channel, 90);
        let bus = self
            .new_traffic_bus(channel)
            .unwrap_or_else(|| loop_bus(channel));
        if let Some(sound) = self.start_sfx(key, bus, Start::ONCE.volume(0.0)) {
            self.loops.insert(
                channel,
                LoopEntry {
                    key: key.to_string(),
                    category: loop_category(loop_mix_channel(channel, key)),
                    gain: volume,
                    sound,
                    rate: None,
                    pan: 0.0,
                    azimuth: None,
                },
            );
            let fade = if matches!(channel, super::CH_APU_TRANSITION | super::CH_REEFER_ENGAGE) {
                8
            } else {
                45
            };
            self.apply_loop_volume(channel, fade);
        }
    }

    // -- loops on reserved slots ------------------------------------------------

    pub(super) fn start_loop(&mut self, channel: u32, key: &str, volume: f64, fade_ms: u32) {
        if let Some(current) = self.loops.get(&channel) {
            if current.key == key {
                if Self::is_weather_channel(channel) {
                    if let Some(entry) = self.loops.get_mut(&channel) {
                        entry.gain = volume;
                    }
                    if fade_ms == 0 {
                        self.stop_weather_outgoing(channel);
                        self.apply_loop_volume(channel, 0);
                    } else if self.weather_transitions.contains_key(&channel) {
                        self.apply_weather_transition(channel);
                    } else {
                        self.apply_loop_volume(channel, 0);
                    }
                } else if current.gain != volume {
                    self.set_loop_volume(channel, volume);
                }
                return;
            }
        }
        let mix_channel = loop_mix_channel(channel, key);
        let through_cab = self.radio_voicing.is_some() && cab_location_bed(channel, key);
        let category = if through_cab {
            Category::Outside
        } else {
            loop_category(mix_channel)
        };
        let bus = if through_cab {
            EXTERIOR_BUS
        } else {
            self.new_traffic_bus(channel)
                .unwrap_or_else(|| loop_bus(mix_channel))
        };
        let pan = if channel == CH_ROAD {
            self.road_pan
        } else {
            0.0
        };
        // A brake release starts and fades on the same game frame. Set
        // its starting gain on the source before the fade reaches Kira.
        let initial = if channel == super::CH_BRAKE && fade_ms == 0 {
            level(&self.buses, category, volume)
        } else {
            0.0
        };
        let start = Start::LOOP.volume(initial).pan(self.output_pan(pan));
        let bank_turbo = channel == CH_TURBO && key == TURBO_SPOOL_KEY;
        let Some(sound) = self.start_sfx_routed(key, bus, start, bank_turbo) else {
            return;
        };
        if Self::is_weather_channel(channel) {
            let old = self.loops.get(&channel).map(|entry| WeatherOutgoing {
                sound: entry.sound,
                gain: self.weather_effective_gain(channel),
            });
            self.stop_weather_outgoing(channel);
            self.loops.remove(&channel);
            if fade_ms > 0 {
                self.weather_transitions.insert(
                    channel,
                    WeatherTransition {
                        outgoing: old,
                        elapsed: 0.0,
                        duration: Self::weather_fade_seconds(fade_ms),
                    },
                );
            } else if let Some(old) = old {
                self.audio.stop(old.sound, 0);
            }
        } else if self.loops.contains_key(&channel) {
            self.stop_loop(channel, fade_ms.min(300));
        }
        self.loops.insert(
            channel,
            LoopEntry {
                key: key.to_string(),
                category,
                gain: volume,
                sound,
                rate: None,
                pan,
                azimuth: None,
            },
        );
        if Self::is_weather_channel(channel) && fade_ms > 0 {
            self.apply_weather_transition(channel);
        } else {
            self.apply_loop_volume(channel, fade_ms);
        }
    }

    pub(super) fn set_loop_volume(&mut self, channel: u32, volume: f64) {
        if let Some(entry) = self.loops.get_mut(&channel) {
            entry.gain = volume;
            self.apply_loop_volume(channel, 0);
        }
    }

    pub(super) fn set_loop_pan(&mut self, channel: u32, pan: f64) {
        let pan = pan.clamp(-1.0, 1.0);
        if channel == CH_ROAD {
            // Keep the lane offset when a stop silences the road loop.
            self.road_pan = pan;
        }
        if let Some(entry) = self.loops.get_mut(&channel) {
            entry.pan = pan;
            entry.azimuth = None;
            self.apply_loop_position(channel, 0);
        }
    }

    /// Re-pitch a running loop to `rate` times its recorded speed, over the
    /// same short slide BASS used (stepped jumps on a sustained tone are
    /// zipper noise).
    pub(super) fn set_loop_rate(&mut self, channel: u32, rate: f64) {
        let Some(entry) = self.loops.get_mut(&channel) else {
            return;
        };
        let rate = rate.max(0.05);
        entry.rate = Some(rate);
        self.audio.set_pitch_over(entry.sound, rate as f32, 120);
    }

    pub(super) fn stop_loop(&mut self, channel: u32, fade_ms: u32) {
        if Self::is_weather_channel(channel) && fade_ms > 0 {
            if !self.loops.contains_key(&channel) && self.weather_transitions.contains_key(&channel)
            {
                self.apply_weather_transition(channel);
                return;
            }
            let gain = self.weather_effective_gain(channel);
            let old = self.loops.remove(&channel).map(|entry| WeatherOutgoing {
                sound: entry.sound,
                gain,
            });
            self.stop_weather_outgoing(channel);
            if let Some(old) = old {
                self.weather_transitions.insert(
                    channel,
                    WeatherTransition {
                        outgoing: Some(old),
                        elapsed: 0.0,
                        duration: Self::weather_fade_seconds(fade_ms),
                    },
                );
                self.apply_weather_transition(channel);
            }
            return;
        }
        self.stop_weather_outgoing(channel);
        if let Some((_key, tail)) = self.releasing.remove(&channel) {
            // Cut the ringing-out tail too, if it has not finished.
            self.audio.stop(tail, fade_ms);
        }
        self.sustains.remove(&channel);
        if let Some(entry) = self.loops.remove(&channel) {
            self.audio.stop(entry.sound, fade_ms);
        }
    }

    /// Play `key` and loop only the interior region `spec` describes; the
    /// attack plays once, the region repeats until
    /// [`Self::release_sustain_loop`]. A repeat call while the same key is
    /// already held on `channel` is ignored. A new press can interrupt a tail.
    pub(super) fn start_sustain_loop(
        &mut self,
        channel: u32,
        key: &str,
        spec: SustainLoopSpec,
        volume: f64,
    ) {
        let current_key = self.loops.get(&channel).map(|entry| entry.key.clone());
        if current_key.as_deref() == Some(key) && self.sustains.contains(&channel) {
            self.set_loop_volume(channel, volume);
            return;
        }
        if current_key.is_some() {
            self.stop_loop(channel, 0);
        }
        let Some(data) = self.sfx_bytes(key) else {
            return;
        };
        let region = match spec.resolve(clip_sample_rate(&data)) {
            Ok(points) => LoopRegion::new(points.start_s, points.end_s),
            Err(err) => {
                log::warn!("Could not set loop points for {key} ({err})");
                return;
            }
        };
        let bus = bus_of(loop_category(channel));
        let start = Start::LOOP.volume(0.0).region(region);
        let sound = self.audio.play_clip(key, data, bus, start);
        if sound == Sound::NONE {
            log::warn!("Could not play {key}");
            return;
        }
        if let Some((_, tail)) = self.releasing.remove(&channel) {
            // Keep a double tap responsive without layering two full horns.
            self.audio.stop(tail, 12);
        }
        self.loops.insert(
            channel,
            LoopEntry {
                key: key.to_string(),
                category: loop_category(loop_mix_channel(channel, key)),
                gain: volume,
                sound,
                rate: None,
                pan: 0.0,
                azimuth: None,
            },
        );
        self.sustains.insert(channel);
        self.apply_loop_volume(channel, 0);
    }

    /// Stop looping `channel` and let its release tail play to the end;
    /// `fade_ms` fades the tail out instead (0 keeps the natural release).
    pub(super) fn release_sustain_loop(&mut self, channel: u32, fade_ms: u32) {
        if !self.sustains.remove(&channel) {
            // No sustain loop here: a plain stop, so callers can use release
            // and stop interchangeably on a channel.
            self.stop_loop(channel, fade_ms);
            return;
        }
        let Some(entry) = self.loops.remove(&channel) else {
            return;
        };
        if fade_ms > 0 {
            self.audio.stop(entry.sound, fade_ms);
        } else {
            self.audio.release(entry.sound, 0);
        }
        self.releasing.insert(channel, (entry.key, entry.sound));
    }

    pub(super) fn reverse_start(&mut self) {
        self.start_loop(CH_REVERSE, "vehicle/reverse", 0.4, 80);
    }

    pub(super) fn reverse_stop(&mut self) {
        self.stop_loop(CH_REVERSE, 80);
    }

    pub(super) fn apply_loop_volume(&mut self, channel: u32, fade_ms: u32) {
        if Self::is_weather_channel(channel) && self.weather_transitions.contains_key(&channel) {
            self.apply_weather_transition(channel);
            return;
        }
        let Some(entry) = self.loops.get(&channel) else {
            return;
        };
        if !self.audio.is_playing(entry.sound) {
            self.loops.remove(&channel);
            self.sustains.remove(&channel);
            return;
        }
        let level = level(&self.buses, entry.category, entry.gain);
        self.audio.set_volume_over(entry.sound, level, fade_ms);
    }

    pub(super) fn set_road_noise(&mut self, speed_mps: f64) {
        let gain = (speed_mps.abs() / 30.0).min(1.0);
        if gain < 0.02 {
            self.stop_loop(CH_ROAD, 500);
            return;
        }
        self.start_loop(CH_ROAD, "vehicle/road", gain * self.road_lift, 400);
        self.set_loop_rate(CH_ROAD, 0.80 + 0.26 * gain);
    }

    // -- volume control ---------------------------------------------------------

    pub(super) fn set_volumes(&mut self, volumes: &VolumeUpdate) {
        self.buses.apply(volumes);
        let mut channels: Vec<u32> = self.loops.keys().copied().collect();
        channels.sort_unstable();
        for channel in channels {
            self.apply_loop_volume(channel, 0);
        }
        // The engine through the rpm path: it knows the model and keeps the
        // load contour.
        self.set_engine_rpm(self.engine_last_rpm, self.engine_last_throttle);
        if let Some(sound) = self.music_sound {
            let level = (self.buses.music_level() as f32 * self.music_gain).clamp(0.0, 1.0);
            self.audio.set_volume_over(sound, level, 0);
        }
        if let Some(outgoing) = self.music_outgoing.as_ref() {
            let sound = outgoing.sound;
            let gain = outgoing.gain;
            let elapsed_ms = outgoing
                .started
                .elapsed()
                .as_millis()
                .min(u128::from(u32::MAX)) as u32;
            let rem_ms = outgoing.fade_ms.saturating_sub(elapsed_ms);
            let music_level = self.buses.music_level() as f32;
            if !self.audio.is_playing(sound) {
                self.music_outgoing = None;
            } else if music_level <= 0.0 || rem_ms == 0 {
                self.audio.stop(sound, 0);
                self.music_outgoing = None;
            } else {
                let frac = rem_ms as f32 / outgoing.fade_ms.max(1) as f32;
                let level = (music_level * gain * frac).clamp(0.0, 1.0);
                self.audio.set_volume_over(sound, level, 0);
                self.audio.set_volume_over(sound, 0.0, rem_ms);
            }
        }
    }

    pub(super) fn shutdown(&mut self) {
        self.fades.clear();
        let channels: Vec<u32> = self.loops.keys().copied().collect();
        for channel in channels {
            self.stop_loop(channel, 0);
        }
        self.engine_stop(false);
        self.stop_music(0);
        self.radio_connect = None;
        self.exclusive_cues.clear();
        self.releasing.clear();
        self.weather_transitions.clear();
        self.audio.shutdown();
        self.enabled = false;
    }

    // -- inspection ------------------------------------------------------------

    /// The pool, for tests and diagnostics.
    pub fn pool(&self) -> &Pool {
        &self.audio
    }

    /// The reserved slots with a loop on them, sorted.
    pub fn loop_channels(&self) -> Vec<u32> {
        let mut channels: Vec<u32> = self.loops.keys().copied().collect();
        channels.sort_unstable();
        channels
    }

    /// The sound of the loop on `channel`.
    pub fn loop_sound(&self, channel: u32) -> Option<Sound> {
        self.loops.get(&channel).map(|entry| entry.sound)
    }

    /// The last playback rate sent to the loop on `channel`, if one was.
    pub fn loop_rate(&self, channel: u32) -> Option<f64> {
        self.loops.get(&channel)?.rate
    }

    /// The slots carrying a held sustain loop, sorted.
    pub fn sustain_channels(&self) -> Vec<u32> {
        let mut channels: Vec<u32> = self.sustains.iter().copied().collect();
        channels.sort_unstable();
        channels
    }

    /// The `(key, sound)` ringing out a release tail on `channel`.
    pub fn releasing_entry(&self, channel: u32) -> Option<(String, Sound)> {
        self.releasing
            .get(&channel)
            .map(|(key, sound)| (key.clone(), *sound))
    }

    /// The sound of a non-overlapping cue.
    pub fn exclusive_cue_sound(&self, key: &str) -> Option<Sound> {
        self.exclusive_cues.get(key).map(|&(sound, _)| sound)
    }

    /// Fades still running on the game thread.
    pub fn fade_count(&self) -> usize {
        self.fades.len()
    }

    pub fn engine_bands(&self) -> Vec<HearkenEngineBand> {
        self.engine_bands
            .iter()
            .map(|band| HearkenEngineBand {
                native: band.native,
                sound: band.sound,
                last_rate: band.last_rate,
                last_volume: band.last_volume,
                band: band.band,
                role: band.role,
            })
            .collect()
    }

    /// The recorded classic loop, when that voice is selected.
    pub fn engine_sound(&self) -> Option<Sound> {
        self.engine_sound
    }

    pub fn engine_intro_gain(&self) -> f64 {
        self.engine_intro_gain.get()
    }

    /// The road loop's last playback-rate target: BASS's slide target over
    /// the clip's own frequency.
    pub fn road_noise_rate(&self) -> Option<f64> {
        self.loop_rate(CH_ROAD)
    }

    pub fn music_track(&self) -> Option<&str> {
        self.music_track.as_deref()
    }

    pub fn music_sound(&self) -> Option<Sound> {
        self.music_sound
    }

    /// Make every key `keep` refuses resolve to nothing (test seam).
    pub fn set_key_filter(&mut self, keep: Option<KeyProbe>) {
        self.key_filter = keep;
    }

    /// Record every sound key the backend opens.
    pub fn record_requested_keys(&mut self, on: bool) {
        self.requested_keys = if on { Some(Vec::new()) } else { None };
    }

    /// Recorded keys (empty when not recording).
    pub fn requested_keys(&self) -> Vec<String> {
        self.requested_keys.clone().unwrap_or_default()
    }
}

impl Default for HearkenBackend {
    fn default() -> Self {
        Self::new()
    }
}

#[path = "hearken_backend_impl.rs"]
mod backend_impl;

#[path = "hearken_device.rs"]
mod device;
pub use device::headless_requested;

#[path = "hearken_weather.rs"]
mod weather;
use weather::{WeatherOutgoing, WeatherTransition};
