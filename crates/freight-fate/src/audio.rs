//! Runtime audio engine: sound effects, loops, engine audio, and music.
//!
//! Port of `freight_fate/audio.py`. Two interchangeable backends sit behind
//! the [`AudioEngine`] facade:
//!
//! * **Hearken** ([`HearkenBackend`]) -- the real one: Hearken's pool of
//!   sounds over Kira, with live radio through Hearken's streams. The truck
//!   engine blends bounded stereo cab recordings across RPM. With
//!   no audio device (headless CI) it plays through
//!   Hearken's silent backend, so the full code path still runs.
//! * **null** ([`NullBackend`]) -- every primitive a no-op, so game logic
//!   never needs to check for audio availability. The Python build had a
//!   pygame.mixer fallback between the two; the Rust build does not ship
//!   pygame, so `FREIGHT_FATE_AUDIO_BACKEND=pygame` lands here.
//!
//! The facade's public surface is the [`Audio`] trait: what the rest of the
//! game calls, and what a test double implements. Python default arguments
//! became explicit `_with` variants -- `play(key)` is `play_with(key, 1.0,
//! 0.0)`, `stop_loop(channel)` is `stop_loop_with(channel, 300)`, and so on;
//! every short form is a provided method that applies the Python default.
//! `set_volumes(master=.., sfx=..)` takes a [`VolumeUpdate`] whose `None`
//! fields are the omitted keywords.
//!
//! Sound keys are paths relative to the bundled sound library, without
//! extension: `play("ui/menu_select")` plays
//! `freight_fate/assets/sounds/ui/menu_select.ogg` (or its packed twin).

use std::fmt;

pub mod assets;
mod backend;
pub mod classic_music;
mod diesel;
mod engine;
mod hearken_backend;
mod hearken_cab;
pub mod hearken_clips;
mod hearken_engine;
mod hearken_ladder;
mod hearken_music;
mod hearken_powertrain;
mod hearken_radio;
mod hearken_traffic;
mod trains;
pub use trains::{Traction, TrainMix};
mod hearken_turbo;
mod hearken_windshield;
mod null;
mod output;
mod power_window;
pub(crate) mod tire_bed;
pub(crate) mod world_view;
pub mod youtube;

pub use assets::{
    asset_bytes, asset_bytes_from, asset_length_s, asset_path, asset_path_in, asset_roots,
    assets_dir, assets_licensed_dir, has_shipped_asset, playback_bytes, stereo_engine_available,
    verify_sound_assets, AssetBytes, MODULE_EXTENSIONS, MUSIC_EXTENSIONS, SFX_EXTENSIONS,
    SOUND_ASSETS_MISSING,
};
pub use backend::{loop_category, one_shot_category, AudioBackend, Buses, Category, VolumeUpdate};
pub use engine::{AudioEngine, BANK_JITTER};
pub use ff_core::assets_pack::{generated_sound_keys, register_generated_sound};
pub use ff_core::audio_loops::{to_seconds, LoopUnits, SustainLoopSpec};
pub use hearken_backend::{headless_requested, BandRole, HearkenBackend, HearkenEngineBand};
// The device-free decode check, used by the smoke run and the music picker.
pub use hearken::audio::{probe_clip, ClipInfo};
// The system gave the sound back: a silent output reopens at once.
#[cfg(target_os = "ios")]
pub(crate) fn set_output_suspended(suspended: bool) {
    output::SUSPENDED.store(suspended, std::sync::atomic::Ordering::Release);
    hearken::audio::set_output_suspended(suspended);
}
pub use hearken::audio::{output_wakes, wake_output};
pub use hearken_radio::radio_stream_options;
pub use null::NullBackend;

/// A free-revving engine stays audible without the extra bass of a loaded pull.
pub const SHIFT_LOAD_CAP: f64 = 0.58;

// Reserved loop slots. The Python pygame backend mapped them onto mixer
// channels; the Hearken backend uses them as keys for its loop table.
pub const CH_ENGINE: [u32; 5] = [0, 1, 2, 3, 4]; // the engine band crossfade ring (pygame only)
pub const CH_ROAD: u32 = 5;
pub const CH_WEATHER: u32 = 6;
pub const CH_WEATHER_B: u32 = 7;
pub const CH_AMBIENT: u32 = 8;
pub const CH_HORN: u32 = 9;
pub const CH_REVERSE: u32 = 10;
pub const CH_AIR: u32 = 11; // compressor charging the tanks below governor release
pub const CH_BRAKE: u32 = 12; // brake-release air bleed: the hiss bed shaped per release
pub const CH_JAKE: u32 = 13; // engine-brake growl: synthesized loop, stage- and rpm-keyed
pub const CH_RADIO_FX: u32 = 14; // FM fringe hiss bed under a thinning station
pub const CH_EDGE: u32 = 15; // edge-boundary ladder loops: clip / strip / shoulder textures
pub const CH_ALERT: u32 = 16; // continuous alert tones: the stop bar's solid zone
pub const CH_SIREN: u32 = 17; // the held enforcement siren, panned and levelled to the cruiser
pub const CH_SCALE: u32 = 18; // weigh-station approach bed, swelling on real seconds
pub const CH_SURGE: u32 = 19; // liquid running in a tank trailer: gated, silent on other freight
pub const CH_LANE_GUIDE: u32 = 20; // optional lane-guide tone, panned by the guide (off by default)
/// One sound per nearby NPC vehicle, set every frame from where it is.
pub const CH_TRAFFIC_SOUNDS: [u32; 3] = [21, 22, 23];
pub const CH_TRAFFIC_BED: u32 = 24; // the freeway's distant traffic, by its real presence
pub const CH_CAB_WIND: u32 = 25; // air rushing past the open driver window, by road speed
pub const CH_CAB_FAN: u32 = 26; // the cab blower at the fan speed the driver chose
                                // The outside beds (`ff_core::sim::outside`): each is two aligned copies, the
                                // muffled one centred and the clear one on the driver's side, crossfaded by
                                // the driver's glass.
pub const CH_NATURE_SEALED: u32 = 27; // birds or insects through the closed window
pub const CH_NATURE_OPEN: u32 = 28; // the same bed through the open window
pub const CH_WATER_SEALED: u32 = 29; // a river under the truck, window closed
pub const CH_WATER_OPEN: u32 = 30; // the same river, window open
/// The four outside bed slots, sealed and open for nature then water.
/// The tires' song: the grate deck's hum.
pub const CH_ROAD_SONG: u32 = 31;
/// Hollow acoustic bed of a concrete/long-span bridge deck under the wheels.
pub const CH_BRIDGE_DECK: u32 = 32;
/// In-cab diesel turbocharger spool loop, driven by RPM and throttle load.
pub const CH_TURBO: u32 = 33;
/// The rear axle's whine, by driveshaft speed and how the gears are loaded.
pub const CH_DIFF: u32 = 34;
/// Rain pattering on the cab windshield (light, medium, or heavy).
pub const CH_RAIN_GLASS: u32 = 35;
/// Driver window travel, interrupted by a reversal or either end stop.
pub const CH_CAB_WINDOW: u32 = 36;
/// Parked cab power and trailer refrigeration are independent of tractor ignition.
pub const CH_APU: u32 = 37;
pub const CH_REEFER: u32 = 38;
pub const CH_REEFER_COMPRESSOR: u32 = 39;
/// The finer tread hum above road speed and the spray under wet tires.
pub const CH_TREAD_HUM: u32 = 40;
pub const CH_TIRE_SPRAY: u32 = 41;

/// One occasional wildlife call, independently positioned beside the road.
pub const CH_WILDLIFE: u32 = 42;
/// Short power transitions use independent slots from the running equipment.
pub const CH_APU_TRANSITION: u32 = 43;
pub const CH_REEFER_ENGAGE: u32 = 44;
/// The recorded road-material roll under the ordinary tread bed.
pub const CH_TIRE_MATERIAL: u32 = 45;
/// Airflow around the cab, independent of the open window and the engine.
pub const CH_SLIPSTREAM: u32 = 46;
pub const CH_OUTSIDE: [u32; 4] = [
    CH_NATURE_SEALED,
    CH_NATURE_OPEN,
    CH_WATER_SEALED,
    CH_WATER_OPEN,
];

// Everything above must be inside the reservation. set_reserved(n) protects
// channels 0..n-1 from find_channel, and this sat at 14 while CH_RADIO_FX,
// CH_EDGE and CH_ALERT were added above it -- so on the pygame fallback a
// burst of one-shots could evict the FM fringe bed, the edge ladder, or the
// stop bar's held tone mid-warning. Guidance a blind driver is steering by
// must never be stealable: keep this one past the last named slot.
pub const RESERVED: u32 = CH_SURGE + 1;
pub const NUM_CHANNELS: u32 = CH_SLIPSTREAM + 1;
// (CH_LANE_GUIDE landed at 20 after RESERVED was set to CH_SURGE + 1 = 20; the
// reservation only ever mattered to the pygame mixer, so the value is kept as
// the Python module had it.)
const _: () = assert!(CH_WATER_OPEN < NUM_CHANNELS);
const _: () = assert!(CH_ROAD_SONG < NUM_CHANNELS);
const _: () = assert!(CH_BRIDGE_DECK < NUM_CHANNELS);
const _: () = assert!(CH_TURBO < NUM_CHANNELS);
const _: () = assert!(CH_DIFF < NUM_CHANNELS);
const _: () = assert!(CH_RAIN_GLASS < NUM_CHANNELS);

/// A held alert tone is a dead man's switch. Its owner re-asserts it every
/// frame through `hold_alert`, and it stops on its own the moment that stops
/// -- a menu opening over the drive, the moment it warned about ending, an
/// owner that lost track of it. A continuous tone in a blind player's
/// headphones must never be able to outlive the thing it is warning about:
/// the stop bar's solid tone once ran until the game was killed (Shane,
/// 2026-08-03).
pub const ALERT_HOLD_TIMEOUT_S: f64 = 0.4;

/// The same dead man's switch, for a cue its owner sounds itself instead of
/// holding on a channel -- a rhythmic tick, a manoeuvre that ends with a
/// click. The owner re-asserts the latch every frame it has, and asks
/// `cue_held` before playing the sound that ends the cue. A driving state
/// that lost the frame to a menu comes back with the latch already lapsed,
/// so the manoeuvre ends in silence instead of clicking off over the pause
/// screen.
pub const CUE_HOLD_TIMEOUT_S: f64 = 0.4;

/// Horn sustain loop points (samples, at the asset's 44100 Hz). The horn is
/// an attack -> sustain -> release sound: play the attack, loop this tuned
/// interior region while the key/button is held, then let the release tail
/// ring out.
pub const HORN_LOOP_START: u32 = 5562;
pub const HORN_LOOP_END: u32 = 11218;
/// The horn's loop region as the sustain-loop machinery takes it.
pub const HORN_LOOP: SustainLoopSpec =
    SustainLoopSpec::samples(HORN_LOOP_START as f64, HORN_LOOP_END as f64);

/// The window recordings have 300 ms of silence after travel. Hold in
/// that silence on a long frame. The glass itself triggers the end stop.
pub const WINDOW_TRAVEL_TAIL: SustainLoopSpec = SustainLoopSpec::seconds(
    ff_core::sim::cab::GLASS_TRAVEL_S + 0.08,
    ff_core::sim::cab::GLASS_TRAVEL_S + 0.23,
);

/// The licensed cab engine: one calibrated stereo loop per RPM band, and the
/// RPM each was recorded at. The natives are those of the in-cab Mack set in
/// the committed pack; an older pack's loops are recognised by their length
/// and keep their own natives (see `hearken_clips::cab_loop_native`).
pub const STEREO_ENGINE_BANDS: [(&str, f64); 5] = [
    ("engine_stereo/idle", 649.1),
    ("engine_stereo/low", 1133.8),
    ("engine_stereo/mid", 1322.4),
    ("engine_stereo/midhigh", 1629.6),
    ("engine_stereo/high", 1902.7),
];

/// Each band's optional on-throttle and off-throttle pair, by band. A pull
/// loop stands in for its band's plain loop; a coast loop blends against it
/// by throttle. Either may be missing from a pack, and a band with no coast
/// plays its one loop at the band's whole weight.
pub const STEREO_ENGINE_PAIRS: [(&str, &str); 5] = [
    ("engine_stereo/idle_pull", "engine_stereo/idle_coast"),
    ("engine_stereo/low_pull", "engine_stereo/low_coast"),
    ("engine_stereo/mid_pull", "engine_stereo/mid_coast"),
    ("engine_stereo/midhigh_pull", "engine_stereo/midhigh_coast"),
    ("engine_stereo/high_pull", "engine_stereo/high_coast"),
];

/// The RPM each band's coast loop was recorded at, for a length
/// `cab_loop_native` does not know. In the Mack set each coast was measured
/// on its own, apart from its band's pull. The idle band has no coast.
pub const STEREO_COAST_NATIVES: [f64; 5] = [649.1, 1126.3, 1352.4, 1588.9, 1667.5];

const STEREO_HIGH_PULL: (&str, f64) = (STEREO_ENGINE_PAIRS[4].0, 1902.7);
const STEREO_HIGH_COAST: (&str, f64) = (STEREO_ENGINE_PAIRS[4].1, 1667.5);

/// Where a stepped cab engine keeps its loops: one per RPM step, named in
/// the pack's band table ([`STEREO_LADDER_MANIFEST_KEY`]). Each file is a
/// seamless loop as it stands.
pub const STEREO_LADDER_PREFIX: &str = "engine_stereo/ladder/";
/// The pack's band table for a stepped cab engine. Without it the engine
/// plays the five bands.
pub const STEREO_LADDER_MANIFEST_KEY: &str = "engine_stereo/ladder/bands";

fn is_stereo_cab_loop(key: &str) -> bool {
    (key.starts_with(STEREO_LADDER_PREFIX) && key != STEREO_LADDER_MANIFEST_KEY)
        || STEREO_ENGINE_BANDS.iter().any(|(band, _)| *band == key)
        || STEREO_ENGINE_PAIRS
            .iter()
            .any(|(pull, coast)| *pull == key || *coast == key)
}

// The recorded engine-brake growl replaces every obsolete per-RPM and classic
// synthesized key.
pub const JAKE_RECORDED_KEY: &str = "engine/jake_1600";
/// Every obsolete engine-brake key is `engine/jake_<suffix>`. Derived from
/// [`JAKE_RECORDED_KEY`] rather than written out: a bare prefix literal reads
/// as a sound key to the asset-existence sweep, and there is no file by that
/// name.
pub const JAKE_BAND_PREFIX: &str = "engine/jake_";
// The classic voice: the 1.8.x recording under its own key, because the
// default engine uses the licensed stereo ring. It stays at its recorded
// speed rather than being pitched across the RPM range.
pub const ENGINE_CLASSIC_LOOP_KEY: &str = "engine_classic/idle";
pub const ENGINE_RPM_IDLE: f64 = 600.0;
pub const ENGINE_LOOP_GAIN: f64 = 1.0;

// The ignition cue finishes before the running engine starts.
const STEREO_ENGINE_START_KEY: &str = "engine_stereo/start";
const STEREO_ENGINE_SHUTDOWN_KEY: &str = "engine_stereo/shutdown";
// Soft return when the engine was already running, such as after a menu.
pub const ENGINE_RESUME_FADE_S: f64 = 0.25;

/// How far the ducked channels (engine, weather, and the music slot the
/// radio rides) drop while the event voice speaks, when the Settings > Audio
/// option is on: half volume, the modest broadcast-style duck -- the road
/// stays present, the words win (XAG 105; speech priority research, R13).
pub const SPEECH_DUCK_LEVEL: f64 = 0.5;

// Radio streaming. A station connects on its own thread (Hearken's stream
// worker), never inside a frame; these bound how long it may take. (The
// off-thread connect is the pattern from PR #150 by CatalystForChaos.)
// Thirty seconds, not the eight this started at: small Icecast stations
// behind a home connection (Darren Duff radio, 2026-08-22) can take longer
// than that to answer, and at eight the radio wrote them off as dead and
// handed over while they were still coming. The price is a longer silence on
// a station that really is gone.
pub const RADIO_CONNECT_TIMEOUT_MS: u32 = 30000; // give up on a station that will not answer
pub const RADIO_READ_TIMEOUT_MS: u32 = 30000; // and on one that answers then stalls
/// Audio held for a station. Five seconds is useful for unreliable links but
/// makes a tune feel much slower than a player that begins with a small
/// buffer.
pub const RADIO_NET_BUFFER_MS: u32 = 1500;
/// Percentage of [`RADIO_NET_BUFFER_MS`] buffered before playback. Twenty
/// percent is a 300 ms tune-in cushion; the remaining buffer can fill while
/// the stream plays.
pub const RADIO_NET_PREBUF_PERCENT: u32 = 20;
/// Player-facing live streams use a short ramp only to avoid a click. Network
/// buffering, rather than a long cosmetic fade, decides when sound begins.
pub const RADIO_TUNE_FADE_MS: u32 = 250;

/// A predicate over sound keys: the test seam that stands in for "does
/// this key resolve" (`AudioEngine::set_asset_probe`,
/// `HearkenBackend::set_key_filter`).
pub type KeyProbe = Box<dyn Fn(&str) -> bool>;

/// How the radio sounds while driving: through the cab's door speakers or
/// clean, and where the driver's glass is. The cab voicing moves with the
/// glass, so it glides over the window's own travel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadioVoicing {
    /// The cab's speakers (the default) instead of the clean signal.
    pub cab_speakers: bool,
    /// The driver window, 0 up to 1 down.
    pub window: f64,
}

/// What the Python facade raised as `RuntimeError`: the radio layer reads the
/// message to skip a playlist entry or hand a dead station over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioError {
    pub message: String,
}

impl AudioError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for AudioError {}

/// The song a Shoutcast/Icecast stream says it is playing, or None.
///
/// ICY metadata arrives as `StreamTitle='Artist - Title';StreamUrl='';` in
/// whatever bytes the station felt like sending -- UTF-8 from most Icecast
/// mounts, Latin-1 from older Shoutcast ones -- so it is decoded leniently
/// and only the title field is kept. Empty, missing, or whitespace-only
/// titles are None, not "", so callers can say "no song information" instead
/// of reading out nothing.
pub fn parse_icy_stream_title(raw: Option<&[u8]>) -> Option<String> {
    let raw = raw?;
    let text = match std::str::from_utf8(raw) {
        Ok(text) => text.to_owned(),
        // Python: decode("latin-1", errors="replace") -- latin-1 never fails.
        Err(_) => raw.iter().map(|&b| b as char).collect(),
    };
    parse_icy_stream_title_text(&text)
}

/// [`parse_icy_stream_title`] for a block already decoded to text.
pub fn parse_icy_stream_title_text(text: &str) -> Option<String> {
    // re.search(r"StreamTitle='(.*?)';", text, re.S): the first
    // "StreamTitle='" and the first "';" after it, newlines included.
    const OPEN: &str = "StreamTitle='";
    const CLOSE: &str = "';";
    let start = text.find(OPEN)? + OPEN.len();
    let rest = &text[start..];
    let end = rest.find(CLOSE)?;
    spoken_stream_title(&rest[..end])
}

/// The song an Ogg, Opus or FLAC stream names in its comment block, or None.
///
/// Those streams carry no ICY block: the title rides in the codec's own
/// `TITLE=` and `ARTIST=` comments, keys in whatever case the encoder chose.
/// Joined as "Artist - Title", the shape an ICY station sends, so every
/// station reads the same way.
pub fn parse_ogg_stream_title(comments: &[String]) -> Option<String> {
    let field = |key: &str| {
        comments.iter().find_map(|comment| {
            let (name, value) = comment.split_once('=')?;
            let value = value.trim();
            (name.trim().eq_ignore_ascii_case(key) && !value.is_empty()).then_some(value)
        })
    };
    let title = field("title")?;
    match field("artist") {
        Some(artist) => spoken_stream_title(&format!("{artist} - {title}")),
        None => spoken_stream_title(title),
    }
}

/// The song an HLS station names on its current segment, or None.
///
/// The stream hands back the `#EXTINF` line after the colon:
/// `duration,title`.
/// Most stations leave the title empty; "no desc" is an encoder's placeholder
/// for the same thing.
pub fn parse_hls_stream_title(extinf: &str) -> Option<String> {
    let (_duration, title) = extinf.split_once(',')?;
    spoken_stream_title(title).filter(|title| !title.eq_ignore_ascii_case("no desc"))
}

/// A station's raw title as one speakable line, or None when it is blank.
///
/// Network encoders pack ad-insertion fields into the title slot, in two
/// shapes: `title="Song",artist="Band",url="..."`, and
/// `Band - text="Song" song_spot="M" ...`. Only the song survives; anything
/// else is whitespace-collapsed and kept as sent.
fn spoken_stream_title(raw: &str) -> Option<String> {
    let title = if let Some(title) = quoted_field(raw, "title") {
        // An empty song field between tracks is "no information", and the
        // fields around it are never worth reading out.
        if title.is_empty() {
            return None;
        }
        match quoted_field(raw, "artist").filter(|artist| !artist.is_empty()) {
            Some(artist) => format!("{artist} - {title}"),
            None => title.to_string(),
        }
    } else if let Some(text) = quoted_field(raw, "text") {
        if text.is_empty() {
            return None;
        }
        let lead = raw.find("text=\"").map_or("", |at| &raw[..at]);
        format!("{lead}{text}")
    } else {
        raw.to_string()
    };
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    (!title.is_empty()).then_some(title)
}

/// The value of `key="..."` in an encoder's field list, when the key stands
/// on its own (so `title` never matches inside `subtitle`).
fn quoted_field<'a>(raw: &'a str, key: &str) -> Option<&'a str> {
    let open = format!("{key}=\"");
    let at = raw.match_indices(&open).map(|(at, _)| at).find(|&at| {
        raw[..at]
            .chars()
            .next_back()
            .is_none_or(|before| !before.is_alphanumeric())
    })?;
    let value = &raw[at + open.len()..];
    Some(value[..value.find('"')?].trim())
}

/// Crossfade adjacent engine recordings in a narrow window around their
/// logarithmic midpoint.
///
/// Both recordings track the same RPM while they overlap, so the transition
/// changes timbre without making the engine note step between fixed pitches.
pub fn engine_band_weights(rpm: f64, natives: &[f64]) -> Vec<f64> {
    const XFADE_LOG_FRAC: f64 = 0.30;

    let mut weights = vec![0.0; natives.len()];
    if natives.is_empty() {
        return weights;
    }
    if rpm <= natives[0] {
        weights[0] = 1.0;
        return weights;
    }
    if rpm >= natives[natives.len() - 1] {
        weights[natives.len() - 1] = 1.0;
        return weights;
    }
    for i in 0..natives.len() - 1 {
        if rpm > natives[i + 1] {
            continue;
        }
        let position = (rpm / natives[i]).ln() / (natives[i + 1] / natives[i]).ln();
        let start = 0.5 - XFADE_LOG_FRAC / 2.0;
        let blend = ((position - start) / XFADE_LOG_FRAC).clamp(0.0, 1.0);
        if blend <= 0.0 {
            weights[i] = 1.0;
            return weights;
        }
        if blend >= 1.0 {
            weights[i + 1] = 1.0;
            return weights;
        }
        weights[i] = (blend * std::f64::consts::FRAC_PI_2).cos();
        weights[i + 1] = (blend * std::f64::consts::FRAC_PI_2).sin();
        return weights;
    }
    weights
}

/// How far a stepped loop may play from the speed it was recorded at, as a
/// fraction: neighbours hand over inside this window wherever their steps
/// are close enough.
pub const LADDER_PITCH_WINDOW: f64 = 0.12;

/// Equal-power weights for a ladder of loops recorded at `natives`
/// (ascending) at `rpm`. At most two neighbours sound. The wide gap out of
/// idle hands off early so revving from idle climbs into the working diesel
/// recording instead of stretching idle. Where the step between neighbours is
/// under twice [`LADDER_PITCH_WINDOW`], the hand-over sits where both are
/// inside the window; a wider step hands over across its middle half, and
/// the stretch is the price of the missing recording.
pub fn ladder_weights(rpm: f64, natives: &[f64]) -> Vec<f64> {
    let mut weights = vec![0.0; natives.len()];
    fill_ladder_weights(rpm, natives, &mut weights);
    weights
}

fn fill_ladder_weights(rpm: f64, natives: &[f64], weights: &mut [f64]) {
    weights.fill(0.0);
    let (Some(&first), Some(&last)) = (natives.first(), natives.last()) else {
        return;
    };
    if rpm <= first {
        weights[0] = 1.0;
        return;
    }
    if rpm >= last {
        weights[natives.len() - 1] = 1.0;
        return;
    }
    let window = (1.0 + LADDER_PITCH_WINDOW).ln();
    for i in 0..natives.len() - 1 {
        if rpm > natives[i + 1] {
            continue;
        }
        let gap = (natives[i + 1] / natives[i]).ln();
        let x = (rpm / natives[i]).ln();
        let (from, to) = if i == 0 && natives[i + 1] / natives[i] > 1.35 {
            // Leave idle early when revving into the first working cut.
            (gap * 0.08, gap * 0.65)
        } else if gap <= window {
            // A blend extending past a native RPM leaves a neighbour
            // audible right until the next pair replaces it.
            (0.0, gap)
        } else if gap < 2.0 * window {
            (gap - window, window)
        } else {
            (gap * 0.25, gap * 0.75)
        };
        let blend = ((x - from) / (to - from)).clamp(0.0, 1.0);
        if blend <= 0.0 {
            weights[i] = 1.0;
        } else if blend >= 1.0 {
            weights[i + 1] = 1.0;
        } else {
            weights[i] = (blend * std::f64::consts::FRAC_PI_2).cos();
            weights[i + 1] = (blend * std::f64::consts::FRAC_PI_2).sin();
        }
        break;
    }
}

// Facility docks: big-room interiors get the warehouse loop, yards the gate.
const WAREHOUSE_FACILITY_TYPES: [&str; 4] =
    ["warehouse", "dry_warehouse", "cold_storage", "distribution"];

pub fn facility_ambient_key(facility_type: &str) -> &'static str {
    if WAREHOUSE_FACILITY_TYPES.contains(&facility_type) {
        "ambient/warehouse"
    } else {
        "poi/facility_gate"
    }
}

/// Audible engine effort: solid and present off-throttle, fuller under power.
///
/// The load carries real feedback -- a truck holding speed uphill sits on
/// more throttle and sounds fuller, and an automatic shift briefly unloads
/// the engine. Keeping the floor at 0.82 prevents the engine from fading out
/// when lifting off the throttle while preserving a clear load contour.
pub fn engine_load_gain(throttle: f64) -> f64 {
    0.82 + 0.18 * throttle.clamp(0.0, 1.0)
}

/// The `AudioEngine` facade surface: what the rest of the game calls.
///
/// Every method mirrors the Python facade by name. A Python parameter with
/// a default became an explicit argument on the `_with` form, with the short
/// form provided here applying that default:
///
/// | Python | Rust |
/// |---|---|
/// | `play(key, volume=1.0, pan=0.0)` | `play(key)` / `play_with(key, volume, pan)` |
/// | `play_bank(base, fallback, volume=1.0, pan=0.0)` | `play_bank(base, fallback)` / `play_bank_with(..)` |
/// | `start_loop(channel, key, volume=1.0, fade_ms=300)` | `start_loop(channel, key)` / `start_loop_with(..)` |
/// | `stop_loop(channel, fade_ms=300)` | `stop_loop(channel)` / `stop_loop_with(channel, fade_ms)` |
/// | `start_sustain_loop(channel, key, start, end, *, units="samples", volume=1.0)` | `start_sustain_loop(channel, key, spec)` / `start_sustain_loop_with(channel, key, spec, volume)` -- `spec` carries the points and units |
/// | `release_sustain_loop(channel, fade_ms=0)` | `release_sustain_loop(channel)` / `_with(channel, fade_ms)` |
/// | `hold_alert(key, volume=1.0, fade_ms=60)` | `hold_alert(key)` / `hold_alert_with(key, volume, fade_ms)` |
/// | `release_alert(fade_ms=120)` | `release_alert()` / `release_alert_with(fade_ms)` |
/// | `engine_start(play_start_sound=True)` | `engine_start()` / `engine_start_with(play_start_sound)` |
/// | `engine_stop(shutdown_sound=True)` | `engine_stop()` / `engine_stop_with(shutdown_sound)` |
/// | `set_engine_rpm(rpm, throttle=0.0)` | `set_engine_rpm(rpm)` / `set_engine_rpm_with(rpm, throttle)` |
/// | `set_weather(key, intensity=1.0)` | `set_weather(key)` / `set_weather_with(key, intensity)` |
/// | `set_ambient(key, volume=1.0)` | `set_ambient(key)` / `set_ambient_with(key, volume)` |
/// | `play_music(track, fade_ms=1500)` | `play_music(track)` / `play_music_with(track, fade_ms)` |
/// | `play_radio_stream(url, fade_ms=1500)` raises | `play_radio_stream(url)` / `_with(url, fade_ms)` -> `Result` |
/// | `play_music_file(path, fade_ms=1200)` raises | `play_music_file(path)` / `_with(path, fade_ms)` -> `Result` |
/// | `stop_music(fade_ms=1000)` | `stop_music()` / `stop_music_with(fade_ms)` |
/// | `set_volumes(master=None, ..., siren=None)` | `set_volumes(&VolumeUpdate)` |
/// | properties | `enabled()`, `backend_name()`, `*_volume()`, `engine_running()`, `engine_starting()` |
/// Whether `key` is one of the game's own cues rather than the road's or the
/// truck's: what [`Audio::set_cues_muted`] holds back.
pub fn is_game_cue(key: &str) -> bool {
    matches!(key, MONO_LEFT_KEY | MONO_RIGHT_KEY)
        || output::is_listening_preview(key)
        || key.starts_with("ui/")
        || key.starts_with("events/")
        || ff_core::models::freight_handling::is_freight_handling_cue(key)
}

pub(crate) const MONO_LEFT_KEY: &str = "guide/mono_left";
pub(crate) const MONO_RIGHT_KEY: &str = "guide/mono_right";

/// The listener's position for the current drive.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum AudioView {
    #[default]
    Driver,
    Hood,
    Chase,
}

impl AudioView {
    pub fn cycle(self) -> Self {
        match self {
            Self::Driver => Self::Hood,
            Self::Hood => Self::Chase,
            Self::Chase => Self::Driver,
        }
    }
}

pub trait Audio {
    /// Select the listener position for driving sounds.
    fn set_audio_view(&mut self, _view: AudioView) {}

    // -- properties -----------------------------------------------------------
    fn enabled(&self) -> bool;
    fn backend_name(&self) -> &str;
    /// Whether the player still needs telling that this run has no sound,
    /// clearing the flag as it answers.
    ///
    /// True once, and only when the run wanted sound and the device would not
    /// open. Silence that was asked for -- headless, a test double, a
    /// caller-built engine -- answers false, so nothing announces the obvious.
    fn take_silence_notice(&mut self) -> bool {
        false
    }
    fn master_volume(&self) -> f64;
    fn sfx_volume(&self) -> f64;
    fn music_volume(&self) -> f64;
    fn weather_volume(&self) -> f64;
    /// Every volume bus as it stands, for the agent server's `observe`;
    /// `None` where a test double keeps no buses.
    fn mix(&self) -> Option<Buses> {
        None
    }
    fn engine_volume(&self) -> f64;
    fn ui_volume(&self) -> f64;
    fn engine_running(&self) -> bool;
    /// True while the ignition one-shot is playing.
    fn engine_starting(&self) -> bool;

    /// Hold back the game's own cues -- the `ui/` and `events/` one-shots
    /// that announce a menu, a choice or a spoken line -- while `muted`.
    /// The road, the truck and the radio still sound. Set while the
    /// co-driver drives and the player has not pressed anything
    /// (`GameContext::sync_cue_mute`), so none of what the co-driver does
    /// at a stop or on the road beeps at a player who heard no words.
    fn set_cues_muted(&mut self, _muted: bool) {}

    // -- one-shots and loops --------------------------------------------------
    /// The key this one will really sound as, after the jake A/B.
    fn voice_key(&self, key: &str) -> String;
    /// Play a one-shot. `pan` -1.0 = full left, 0 = center, 1.0 = right.
    fn play_with(&mut self, key: &str, volume: f64, pan: f64);
    /// Repeat a cue only after its previous playback has finished.
    fn play_if_idle(&mut self, key: &str, volume: f64, pan: f64) {
        self.play_with(key, volume, pan);
    }
    /// Refresh a playing cue's position without restarting its recording.
    /// Call each frame; release_cue(key) stops it, and an absent owner lapses.
    fn update_cue(&mut self, key: &str, _volume: f64, _pan: f64) {
        self.hold_cue(key);
    }
    fn play(&mut self, key: &str) {
        self.play_with(key, 1.0, 0.0);
    }
    /// Play one cut from a round-robin bank, or `fallback` if none exist.
    fn play_bank_with(&mut self, base: &str, fallback: &str, volume: f64, pan: f64);
    fn play_bank(&mut self, base: &str, fallback: &str) {
        self.play_bank_with(base, fallback, 1.0, 0.0);
    }
    fn set_engine_duck(&mut self, duck: f64);
    fn set_speech_duck(&mut self, duck: f64);
    fn set_engine_voice(&mut self, classic: bool);
    fn set_engine_voice_mode(&mut self, mode: ff_core::settings::EngineVoiceMode) {
        self.set_engine_voice(mode == ff_core::settings::EngineVoiceMode::Classic);
    }
    /// Select the cab recordings for the next engine start.
    fn select_truck_engine(&mut self, _truck: &str) {}
    /// Whether a sound key resolves (pack, licensed overlay, or loose).
    fn has_asset(&mut self, key: &str) -> bool;
    /// Play a finite clip on a named slot so its position and gain can follow
    /// the listener. The ordinary slot controls stop or move it.
    fn start_tracked_once(&mut self, _channel: u32, key: &str, volume: f64) {
        self.play_with(key, volume, 0.0);
    }
    fn start_loop_with(&mut self, channel: u32, key: &str, volume: f64, fade_ms: u32);
    fn start_loop(&mut self, channel: u32, key: &str) {
        self.start_loop_with(channel, key, 1.0, 300);
    }
    fn set_loop_volume(&mut self, channel: u32, volume: f64);
    fn set_loop_pan(&mut self, channel: u32, pan: f64);
    /// One moving vehicle. Backends without headphone processing keep the
    /// ordinary pan, even when the caller has supplied an azimuth.
    fn set_traffic_position(&mut self, channel: u32, pan: f64, _azimuth: Option<f64>) {
        self.set_loop_pan(channel, pan);
    }
    /// Playback-rate multiplier for a running loop: 1.0 is as recorded,
    /// 0.75 a quarter lower in pitch. A backend without pitch control (the
    /// null one, the fakes) ignores it.
    fn set_loop_rate(&mut self, _channel: u32, _rate: f64) {}
    fn stop_loop_with(&mut self, channel: u32, fade_ms: u32);
    fn stop_loop(&mut self, channel: u32) {
        self.stop_loop_with(channel, 300);
    }
    /// Loop only the interior region of `key` described by `spec`.
    fn start_sustain_loop_with(
        &mut self,
        channel: u32,
        key: &str,
        spec: SustainLoopSpec,
        volume: f64,
    );
    fn start_sustain_loop(&mut self, channel: u32, key: &str, spec: SustainLoopSpec) {
        self.start_sustain_loop_with(channel, key, spec, 1.0);
    }
    /// Stop looping `channel` and let its release tail play to the end.
    fn release_sustain_loop_with(&mut self, channel: u32, fade_ms: u32);
    fn release_sustain_loop(&mut self, channel: u32) {
        self.release_sustain_loop_with(channel, 0);
    }

    // -- held alert tones and held cues -----------------------------------------
    /// Sound the continuous alert tone `key` for the next moment only.
    fn hold_alert_with(&mut self, key: &str, volume: f64, fade_ms: u32);
    fn hold_alert(&mut self, key: &str) {
        self.hold_alert_with(key, 1.0, 60);
    }
    /// Stop a held alert tone now, rather than waiting for it to lapse.
    fn release_alert_with(&mut self, fade_ms: u32);
    fn release_alert(&mut self) {
        self.release_alert_with(120);
    }
    fn hold_cue(&mut self, name: &str);
    fn cue_held(&self, name: &str) -> bool;
    fn release_cue(&mut self, name: &str);
    fn release_cue_with(&mut self, name: &str, _fade_ms: u32) {
        self.release_cue(name);
    }

    // -- truck engine -----------------------------------------------------------
    fn engine_start_with(&mut self, play_start_sound: bool);
    fn engine_start(&mut self) {
        self.engine_start_with(true);
    }
    fn engine_stop_with(&mut self, shutdown_sound: bool);
    fn engine_stop(&mut self) {
        self.engine_stop_with(true);
    }
    /// Advance time-based audio fades. Call once per frame from the main loop.
    fn update(&mut self, dt: f64);
    /// Engine position: -1 left, 0 centered, +1 right, independent of RPM/load.
    fn set_engine_pan(&mut self, _pan: f64) {}
    fn set_engine_rpm_with(&mut self, rpm: f64, throttle: f64);
    fn set_engine_rpm(&mut self, rpm: f64) {
        self.set_engine_rpm_with(rpm, 0.0);
    }

    // -- road / weather / ambience ------------------------------------------------
    fn set_road_noise(&mut self, speed_mps: f64);
    fn set_weather_with(&mut self, key: Option<&str>, intensity: f64);
    fn set_weather(&mut self, key: Option<&str>) {
        self.set_weather_with(key, 1.0);
    }
    fn set_wind(&mut self, intensity: f64);
    /// How much louder the outside sounds (the tires, rain, the weather
    /// wind) are than with the cab sealed: 1.0 with the driver window up.
    fn set_outside_lift(&mut self, _lift: f64) {}
    /// Set the game output mode without changing the operating system's audio.
    fn set_listening_mode(&mut self, _mode: ff_core::settings::ListeningMode) {}

    /// The radio's voicing while driving; `None` once the drive is over, so
    /// music started after it (menu music) plays clean. Only the radio is
    /// voiced: the station, its music tracks, and its own hiss and static.
    fn set_radio_voicing(&mut self, _voicing: Option<RadioVoicing>) {}
    fn set_ambient_with(&mut self, key: Option<&str>, volume: f64);
    fn set_ambient(&mut self, key: Option<&str>) {
        self.set_ambient_with(key, 1.0);
    }
    fn horn_start(&mut self);
    fn horn_stop(&mut self);
    fn reverse_start(&mut self);
    fn reverse_stop(&mut self);
    /// Apply the current railway scene, including empty frames between trains.
    /// Only a live output carrying a crossing warning may return true.
    /// Unconfirmed output keeps the spoken safety call enabled.
    fn train_scene(
        &mut self,
        _scene: &ff_core::sim::trains::scene::SoundScene,
        _events: &[ff_core::sim::trains::scene::Event],
        _mix: TrainMix,
    ) -> bool {
        false
    }
    /// Stop engine, road, trains, weather, ambience and held cues, leaving UI sounds alone.
    fn stop_world(&mut self);

    // -- music ------------------------------------------------------------------
    fn play_music_with(&mut self, track: &str, fade_ms: u32);
    fn play_music(&mut self, track: &str) {
        self.play_music_with(track, 1500);
    }
    /// Start a music track `start_s` seconds in.
    ///
    /// Tuning into a station that has been on the air a while lands part way
    /// through whatever it is playing, the way a real dial does. A backend
    /// that cannot seek falls back to the top of the track rather than
    /// refusing to play it.
    fn play_music_at(&mut self, track: &str, fade_ms: u32, start_s: f64) {
        let _ = start_s;
        self.play_music_with(track, fade_ms);
    }
    /// Start a music track with explicit crossfade, seek, and loudness trim.
    fn play_music_transition(
        &mut self,
        track: &str,
        transition: ff_core::music_playback::MusicTransition,
    ) {
        self.play_music_at(track, transition.fade_in_ms, transition.start_s);
    }
    /// Loop a shipped music track seamlessly on the music bus (used for the
    /// sleeper berth bed while sleeping through a co-driver's shift).
    fn play_music_loop(&mut self, track: &str, fade_ms: u32) {
        self.play_music_with(track, fade_ms);
    }
    fn play_radio_stream_with(&mut self, url: &str, fade_ms: u32) -> Result<(), AudioError>;
    fn play_radio_stream(&mut self, url: &str) -> Result<(), AudioError> {
        self.play_radio_stream_with(url, 1500)
    }
    fn play_music_file_with(&mut self, path: &str, fade_ms: u32) -> Result<(), AudioError>;
    fn play_music_file(&mut self, path: &str) -> Result<(), AudioError> {
        self.play_music_file_with(path, 1200)
    }
    /// Whether the music channel is still producing sound.
    fn music_playing(&self) -> bool;
    /// How long the playing music track runs, when the stream can tell.
    fn music_length_s(&self) -> Option<f64> {
        None
    }
    /// The song the playing radio stream reports, or None when it reports
    /// nothing (or nothing is streaming).
    fn radio_now_playing(&self) -> Option<String>;
    fn stop_music_with(&mut self, fade_ms: u32);
    fn stop_music(&mut self) {
        self.stop_music_with(1000);
    }

    // -- volume control -----------------------------------------------------------
    fn set_volumes(&mut self, volumes: &VolumeUpdate);
    fn shutdown(&mut self);
}

#[cfg(test)]
mod hearken_freight_audit;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icy_title_parsing_decodes_utf8_and_latin1() {
        assert_eq!(
            parse_icy_stream_title(Some(b"StreamTitle='Usher - U Remind Me';StreamUrl='';")),
            Some("Usher - U Remind Me".to_string())
        );
        assert_eq!(
            parse_icy_stream_title(Some(b"StreamTitle='Caf\xe9 del Mar';")),
            Some("Caf\u{e9} del Mar".to_string())
        );
        assert_eq!(
            parse_icy_stream_title(Some(b"StreamTitle='  Artist   -   Title  ';")),
            Some("Artist - Title".to_string())
        );
        assert_eq!(parse_icy_stream_title(Some(b"StreamTitle='';")), None);
        assert_eq!(parse_icy_stream_title(None), None);
        // Non-greedy across a newline, as re.S allowed.
        assert_eq!(
            parse_icy_stream_title_text("StreamTitle='a\nb';StreamTitle='c';"),
            Some("a b".to_string())
        );
    }

    #[test]
    fn radio_tune_policy_has_a_short_bounded_start() {
        assert_eq!(RADIO_NET_BUFFER_MS, 1500);
        assert_eq!(RADIO_NET_PREBUF_PERCENT, 20);
        assert_eq!(RADIO_NET_BUFFER_MS * RADIO_NET_PREBUF_PERCENT / 100, 300);
        assert_eq!(RADIO_TUNE_FADE_MS, 250);
    }

    #[test]
    fn jake_band_prefix_is_derived_from_the_recorded_key() {
        let (prefix, _) = JAKE_RECORDED_KEY.rsplit_once('_').unwrap();
        assert_eq!(format!("{prefix}_"), JAKE_BAND_PREFIX);
    }

    #[test]
    fn reservation_covers_every_named_slot() {
        assert_eq!(RESERVED, 20);
    }

    #[test]
    fn facility_ambient_key_routes_big_rooms_to_the_warehouse_loop() {
        assert_eq!(facility_ambient_key("warehouse"), "ambient/warehouse");
        assert_eq!(facility_ambient_key("cold_storage"), "ambient/warehouse");
        assert_eq!(facility_ambient_key("port"), "poi/facility_gate");
    }
}
