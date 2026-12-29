//! Model-specific engine recordings share a crank phase at 1,200 rpm.
//! Keep every layer running at the same rate through shifts, including
//! when inaudible. Each recording wraps after its own whole firing cycles.
use ff_core::engine_audio::IgnitionEvent;
use hearken::audio::{Bus, CabSpeakers, CabSpeakersParams, CabTone, LoopRegion, Sound, Start};

use super::hearken_backend::{BandRole, EngineBand, HearkenBackend};
use super::hearken_clips::{cab_start_frames, diesel_loop_samples, CAB_SAMPLE_RATE};
use super::hearken_powertrain::{
    DIESEL_BAY_BUS, DIESEL_BUS, DIESEL_LOOP_BUS, DIESEL_STACK_BUS, DIESEL_WORK_BUS,
    INSULATED_WORK_BUS, MOUNTAIN_LOW_BUS, VIEW_RAMP_MS,
};
use super::AudioView;

#[path = "diesel_foundation.rs"]
pub(super) mod foundation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Bank {
    Fleet,
    Classic,
    City,
    Mountain,
    Aero,
    HeavyHauler,
    Vocational,
    Touring,
}

const NATIVE: f64 = 1200.0;
// Above the unloaded voice cap, even at full throttle with the clutch in.
const STRAIN_START_LOAD: f64 = 0.60;
const HEAVY: [&str; 4] = [
    "diesel/heavy/idle",
    "diesel/heavy/low",
    "diesel/heavy/pull",
    "diesel/heavy/high",
];

const FLEET: [&str; 4] = [
    "diesel/fleet/idle",
    "diesel/fleet/low",
    "diesel/fleet/pull",
    "diesel/fleet/high",
];
const CLASSIC: [&str; 4] = [
    "diesel/classic/idle",
    "diesel/classic/low",
    "diesel/classic/pull",
    "diesel/classic/high",
];
const CITY: [&str; 4] = [
    "diesel/city/idle",
    "diesel/city/low",
    "diesel/city/pull",
    "diesel/city/high",
];
const MOUNTAIN: [&str; 4] = [
    "diesel/mountain/idle",
    "diesel/mountain/low",
    "diesel/mountain/pull",
    "diesel/mountain/high",
];
const AERO: [&str; 4] = [
    "diesel/aero/idle",
    "diesel/aero/low",
    "diesel/aero/pull",
    "diesel/aero/high",
];

const VOCATIONAL: [&str; 4] = [
    "diesel/vocational/idle",
    "diesel/vocational/low",
    "diesel/vocational/pull",
    "diesel/vocational/high",
];
const TOURING: [&str; 4] = [
    "diesel/touring/idle",
    "diesel/touring/low",
    "diesel/touring/pull",
    "diesel/touring/high",
];

const BANKS: [Bank; 8] = [
    Bank::Fleet,
    Bank::Classic,
    Bank::City,
    Bank::Mountain,
    Bank::Aero,
    Bank::HeavyHauler,
    Bank::Vocational,
    Bank::Touring,
];

// Four crank revolutions at the recording's native RPM and sample rate.
const CYCLE_FRAMES: usize = 9_600;
const LEGACY_LAYER_FRAMES: usize = 96_000;
const LAYER_CYCLES: [usize; 4] = [23, 19, 17, 13];
const CHARACTER_CYCLES: usize = 11;
pub(super) const CHARACTER_BAND: usize = LAYER_CYCLES.len();
const BAY_BAND: usize = CHARACTER_BAND + 1;
const STACK_BAND: usize = CHARACTER_BAND + 2;

#[derive(Clone, Copy)]
enum ExteriorMic {
    Bay,
    Stack,
}

impl ExteriorMic {
    const ALL: [Self; 2] = [Self::Bay, Self::Stack];

    const fn name(self) -> &'static str {
        match self {
            Self::Bay => "bay",
            Self::Stack => "stack",
        }
    }

    const fn cycles(self) -> usize {
        match self {
            Self::Bay => 14,
            Self::Stack => 15,
        }
    }

    const fn band(self) -> usize {
        match self {
            Self::Bay => BAY_BAND,
            Self::Stack => STACK_BAND,
        }
    }

    const fn bus(self) -> Bus {
        match self {
            Self::Bay => DIESEL_BAY_BUS,
            Self::Stack => DIESEL_STACK_BUS,
        }
    }

    fn load_gain(self, load: f64) -> f64 {
        match self {
            Self::Bay => 0.85 + 0.15 * load,
            Self::Stack => 0.36 + 0.64 * load,
        }
    }
}

fn exterior_mic(key: &str) -> Option<ExteriorMic> {
    let (family, name) = key.rsplit_once('/')?;
    let mic = ExteriorMic::ALL
        .into_iter()
        .find(|mic| name == mic.name())?;
    BANKS
        .iter()
        .any(|bank| family == bank.family())
        .then_some(mic)
}

fn view_gain(view: AudioView, band: usize, bank_trim: f64) -> f64 {
    match (view, band) {
        (AudioView::Driver, BAY_BAND | STACK_BAND) => 0.0,
        (AudioView::Hood, BAY_BAND) => 0.68,
        (AudioView::Hood, STACK_BAND) | (AudioView::Chase, BAY_BAND) => 0.13,
        (AudioView::Chase, STACK_BAND) => 0.90,
        (AudioView::Chase, _) => 0.58,
        (AudioView::Driver, _) => bank_trim,
        (AudioView::Hood, _) => 1.0,
    }
}

fn remastered_layer_frames(key: &str) -> Option<usize> {
    if let Some(truck) = key.strip_prefix("diesel/character/") {
        return Bank::for_truck(truck).map(|_| CHARACTER_CYCLES * CYCLE_FRAMES);
    }
    let layer = BANKS
        .iter()
        .find_map(|bank| bank.keys().iter().position(|&candidate| candidate == key))?;
    Some(LAYER_CYCLES[layer] * CYCLE_FRAMES)
}

pub(super) fn is_layer(key: &str) -> bool {
    exterior_mic(key).is_some() || remastered_layer_frames(key).is_some()
}

pub(super) fn valid_layer_frames(key: &str, frames: usize) -> bool {
    if let Some(mic) = exterior_mic(key) {
        return frames == mic.cycles() * CYCLE_FRAMES;
    }
    remastered_layer_frames(key)
        .is_some_and(|expected| frames == expected || frames == LEGACY_LAYER_FRAMES)
}

impl Bank {
    pub(super) fn family(self) -> &'static str {
        self.starter()
            .strip_suffix("/start")
            .expect("bank starter key")
    }

    fn starter(self) -> &'static str {
        match self {
            Self::Fleet => "diesel/fleet/start",
            Self::Classic => "diesel/classic/start",
            Self::City => "diesel/city/start",
            Self::Mountain => "diesel/mountain/start",
            Self::Aero => "diesel/aero/start",
            Self::HeavyHauler => "diesel/heavy/start",
            Self::Vocational => "diesel/vocational/start",
            Self::Touring => "diesel/touring/start",
        }
    }

    pub(super) fn stop(self) -> &'static str {
        match self {
            Self::Fleet => "diesel/fleet/stop",
            Self::Classic => "diesel/classic/stop",
            Self::City => "diesel/city/stop",
            Self::Mountain => "diesel/mountain/stop",
            Self::Aero => "diesel/aero/stop",
            Self::HeavyHauler => "diesel/heavy/stop",
            Self::Vocational => "diesel/vocational/stop",
            Self::Touring => "diesel/touring/stop",
        }
    }

    // The updated families span several former banks, so keep each
    // truck's old-pack fallback with its new assignment.
    fn updated_for_truck(key: &str) -> Option<(Self, Self)> {
        match key {
            "yard_mule" | "short_haul_stubnose" => Some((Self::Vocational, Self::City)),
            "farm_road_workhorse" | "steel_hauler" => Some((Self::Vocational, Self::Mountain)),
            "interstate_condo" | "highline_sleeper" | "deep_sleeper_custom" => {
                Some((Self::Touring, Self::Fleet))
            }
            "wide_glide_tourer" => Some((Self::Touring, Self::Classic)),
            _ => None,
        }
    }

    pub(super) fn for_truck(key: &str) -> Option<Self> {
        if let Some((preferred, _)) = Self::updated_for_truck(key) {
            return Some(preferred);
        }
        match key {
            // The mapping is deliberately explicit: truck names are save-file
            // data, while these banks are an audio contract that must remain
            // stable when the catalogue gains another model.
            "rig"
            | "hand_me_down_sleeper"
            | "plain_jane_conventional"
            | "ridgeline_sleeper"
            | "long_run_midroof" => Some(Self::Fleet),
            "old_longnose"
            | "big_bunk_conventional"
            | "chrome_shop_special"
            | "owner_spec_showpiece"
            | "centurion_longhood" => Some(Self::Classic),
            "trainer_day_cab" | "city_shuttle" | "dock_hopper" | "midroof_runner"
            | "sunset_day_cab" => Some(Self::City),
            "mountain_spec_hauler"
            | "granite_grade_king"
            | "summit_flagship"
            | "continental_expedition"
            | "presidential_sleeper" => Some(Self::Mountain),
            "dry_lightning" | "aero_cruiser" | "cabover_revival" | "silver_aero"
            | "midnight_flyer" | "night_flag_aero" => Some(Self::Aero),
            "heavy_hauler" => Some(Self::HeavyHauler),
            _ => None,
        }
    }

    fn keys(self) -> [&'static str; 4] {
        match self {
            Self::Fleet => FLEET,
            Self::Classic => CLASSIC,
            Self::City => CITY,
            Self::Mountain => MOUNTAIN,
            Self::Aero => AERO,
            Self::HeavyHauler => HEAVY,
            Self::Vocational => VOCATIONAL,
            Self::Touring => TOURING,
        }
    }

    fn character_key(truck: &str) -> String {
        format!("diesel/character/{truck}")
    }
}

fn weights(rpm: f64, load: f64) -> [f64; 4] {
    let ramp = |low: f64, high: f64| {
        let x = ((rpm - low) / (high - low)).clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let pair = |x: f64| (x * std::f64::consts::FRAC_PI_2).sin_cos();
    let (low, idle) = pair(0.32 + 0.54 * ramp(620.0, 1270.0));
    let (high, pull) = pair(0.70 * ramp(1300.0, 2200.0));
    // The firing note stays present on overrun. A pulling engine can reach
    // the working recordings by peak torque, well before it revs out.
    let coast = 0.048 + 0.28 * ramp(730.0, 1900.0);
    let load = load.clamp(0.0, 1.0);
    // On a loaded climb the crank can slow with the pedal still down.
    // Keep more of this truck's pull recording in the equal-power blend
    // until it approaches idle. The curves meet again at 1,250 RPM.
    let normal = ramp(640.0, 1250.0);
    let loaded = ramp(640.0, 900.0);
    let effort = load * (0.04 + 0.62 * normal)
        + 0.76 * (load - STRAIN_START_LOAD).max(0.0) * (loaded - normal);
    let (working, light) = pair(coast + effort);
    [idle * light, low * light, pull * working, high * working]
}

fn layer_buses(bank: Bank) -> [Bus; 4] {
    let low = match bank {
        Bank::Mountain => MOUNTAIN_LOW_BUS,
        _ => DIESEL_LOOP_BUS,
    };
    let work = match bank {
        Bank::Vocational | Bank::Touring => INSULATED_WORK_BUS,
        _ => DIESEL_WORK_BUS,
    };
    [DIESEL_LOOP_BUS, low, work, work]
}

pub(super) fn cab_insert(direct: &CabSpeakersParams) -> CabSpeakers {
    CabSpeakers::new(CabSpeakersParams {
        highpass_hz: 25.0,
        lowpass_hz: 7200.0,
        mid_db: 0.0,
        sealed: CabTone {
            low_shelf_hz: 140.0,
            low_shelf_db: 1.5,
            high_shelf_hz: 560.0,
            high_shelf_db: -11.5,
            makeup_db: 0.2,
        },
        open: CabTone {
            low_shelf_hz: 150.0,
            low_shelf_db: 0.0,
            high_shelf_hz: 2600.0,
            high_shelf_db: -1.5,
            makeup_db: 0.0,
        },
        ..direct.clone()
    })
}

// The work and touring cuts carry more fan and intake noise in both
// loaded bands. Keep the gear harmonics and the original open-window mix.
pub(super) fn insulated_pull_insert(pull: &CabSpeakers) -> CabSpeakers {
    CabSpeakers::new(CabSpeakersParams {
        sealed: CabTone {
            high_shelf_hz: 920.0,
            high_shelf_db: -10.0,
            ..pull.params().sealed
        },
        ..pull.params().clone()
    })
}

// The Mountain low recording brings a bright mechanical rattle forward
// as torque eases. Keep the firing note and the normal open-window tone.
pub(super) fn mountain_low_insert(diesel: &CabSpeakers) -> CabSpeakers {
    CabSpeakers::new(CabSpeakersParams {
        sealed: CabTone {
            high_shelf_db: -21.0,
            ..diesel.params().sealed
        },
        ..diesel.params().clone()
    })
}

impl HearkenBackend {
    pub(super) fn start_bank(&mut self, starter: Option<Start>) -> bool {
        let Some(bank) = self.selected_bank else {
            return false;
        };
        if self.try_start_bank(bank, starter) {
            return true;
        }
        let previous = self
            .selected_truck
            .as_deref()
            .and_then(Bank::updated_for_truck);
        previous.is_some_and(|(_, fallback)| self.try_start_bank(fallback, starter))
    }

    fn try_start_bank(&mut self, bank: Bank, starter: Option<Start>) -> bool {
        let keys = bank.keys();
        if !keys.iter().all(|key| self.sfx_allowed(key)) {
            return false;
        }
        // At half rate the 1200 rpm cuts start at 600 rpm. Halve their
        // silent prefixes too, so the starter and idle still meet exactly.
        let prefix = if starter.is_some() {
            let Some(frames) = self
                .sfx_bytes(bank.starter())
                .and_then(|b| cab_start_frames(&b))
            else {
                return false;
            };
            Some(frames.div_ceil(2))
        } else {
            None
        };
        let config = Start::LOOP
            .volume(0.0)
            .pan(self.output_pan(self.engine_pan));
        let config = match prefix {
            Some(n) => config
                .pitch(0.5)
                .region(LoopRegion::from(n as f64 / f64::from(CAB_SAMPLE_RATE))),
            None => config.pitch((self.engine_last_rpm / NATIVE).clamp(0.4, 2.25) as f32),
        };
        let playback_key = |key: &str| match prefix {
            Some(frames) => format!("{key}@{frames}"),
            None => key.to_owned(),
        };
        let names = keys.map(playback_key);
        let character = self
            .selected_truck
            .as_deref()
            .map(Bank::character_key)
            .and_then(|key| {
                let bytes = self.sfx_bytes(&key)?;
                diesel_loop_samples(&key, &bytes)?;
                Some(playback_key(&key))
            });
        let exterior = ExteriorMic::ALL.map(|mic| {
            let key = format!("{}/{}", bank.family(), mic.name());
            if !self.sfx_allowed(&key) {
                return None;
            }
            let name = playback_key(&key);
            self.audio.has_clip(&name).then_some(name)
        });
        let mut starts = Vec::with_capacity(8);
        if let Some(start) = starter {
            starts.push((bank.starter(), DIESEL_BUS, start));
        }
        // Keep the idle and low recordings behind the cab insulation.
        // The two working recordings carry the loaded engine's body.
        let buses = layer_buses(bank);
        starts.extend(
            names
                .iter()
                .zip(buses)
                .map(|(name, bus)| (name.as_str(), bus, config)),
        );
        let required = starts.len();
        if let Some(name) = character.as_ref() {
            starts.push((name.as_str(), DIESEL_LOOP_BUS, config));
        }
        let mut band_ids = (0..names.len()).collect::<Vec<_>>();
        if character.is_some() {
            band_ids.push(CHARACTER_BAND);
        }
        for (mic, name) in ExteriorMic::ALL.into_iter().zip(&exterior) {
            if let Some(name) = name {
                starts.push((name.as_str(), mic.bus(), config));
                band_ids.push(mic.band());
            }
        }
        let primary = starts.len();
        let recordings = foundation::Plan::prepare(self, prefix);
        if let Some(plan) = &recordings {
            plan.queue(&mut starts);
        }
        let sounds = self.audio.start_together(&starts);
        if sounds.len() < required || sounds[..required].contains(&Sound::NONE) {
            for sound in sounds {
                if sound != Sound::NONE {
                    self.audio.stop(sound, 0);
                }
            }
            return false;
        }
        if starter.is_some() {
            self.engine_ignition = self
                .engine_ignition
                .next(IgnitionEvent::PlayCabStarter(sounds[0]));
            self.engine_intro_gain.set(1.0);
        }
        self.running_bank = Some(bank);
        self.prepare_bank_turbo(bank);
        self.engine_stereo_ring = true;
        for (band, &sound) in band_ids
            .into_iter()
            .zip(&sounds[usize::from(starter.is_some())..])
        {
            if sound == Sound::NONE {
                continue;
            }
            self.engine_bands.push(EngineBand {
                native: NATIVE,
                sound,
                last_rate: if starter.is_some() {
                    0.5
                } else {
                    self.engine_last_rpm / NATIVE
                },
                last_volume: 0.0,
                band,
                role: BandRole::Solo,
            });
        }
        self.diesel_foundation =
            recordings.and_then(|plan| plan.finish(&mut self.audio, &sounds[primary..]));
        true
    }

    pub(super) fn mix_bank(&mut self, rpm: f64, load: f64, level: f64, gain_ms: u32) {
        let load = load.clamp(0.0, 1.0);
        let shares = weights(rpm, load);
        let has_character = self
            .engine_bands
            .iter()
            .any(|band| band.band == CHARACTER_BAND);
        // The close mechanical mic is more exposed in the day cabs and
        // work trucks. Let the common cab recordings recede with it so
        // the truck stays recognizable as it crosses the RPM bands.
        let (character, recorded) = match self.running_bank {
            Some(Bank::City) => (0.80, 0.66),
            Some(Bank::Vocational) => (0.68, 0.56),
            Some(Bank::Classic) => (0.72, 0.63),
            Some(Bank::HeavyHauler) => (0.63, 0.73),
            Some(Bank::Mountain) => (0.60, 0.76),
            Some(Bank::Aero) => (0.44, 0.69),
            Some(Bank::Touring) => (0.49, 0.52),
            Some(Bank::Fleet) | None => (0.50, 1.0),
        };
        let w = character * (1.0 - 0.22 * smoothstep(1120.0, 2050.0, rpm) + 0.19 * load);
        let scale = if has_character {
            1.0 / (1.0 + w * w).sqrt()
        } else {
            1.0
        };
        let rate = (rpm / NATIVE).clamp(0.40, 2.25);
        let cranking = self.engine_ignition.starter().is_some();
        let view = self.powertrain.view();
        let ramp = self.powertrain.diesel_gain_ramp(gain_ms);
        if let Some(lost) = self
            .diesel_foundation
            .take_if(|foundation| !foundation.playing(&self.audio))
        {
            lost.stop(&mut self.audio, ramp);
        }
        let bank_trim = if let Some(foundation) = self.diesel_foundation.as_mut() {
            let (rpm, effort) = if cranking {
                (super::ENGINE_RPM_IDLE, 0.0)
            } else {
                (NATIVE * rate, load)
            };
            foundation.mix(&mut self.audio, rpm, effort, level, recorded);
            foundation.apply_view(&mut self.audio, view, ramp);
            foundation.bank_trim()
        } else {
            1.0
        };
        for band in &mut self.engine_bands {
            // The starter's silent prefix has to run at its exact original rate.
            if !cranking {
                self.audio.set_pitch_over(band.sound, rate as f32, 65);
                band.last_rate = rate;
            }
            let share = match band.band {
                // Fade in after the starter. Its silent preroll already
                // puts the layer in phase, even if the game misses its seam.
                BAY_BAND | STACK_BAND if cranking => 0.0,
                BAY_BAND => ExteriorMic::Bay.load_gain(load),
                STACK_BAND => ExteriorMic::Stack.load_gain(load),
                CHARACTER_BAND => w * scale,
                index => shares[index] * scale,
            };
            band.last_volume = level * share;
            self.audio.set_volume_over(
                band.sound,
                (band.last_volume * view_gain(view, band.band, bank_trim)) as f32,
                ramp,
            );
        }
    }

    pub(super) fn apply_diesel_view(&mut self) {
        if self.running_bank.is_none() {
            return;
        }
        // Only touch gain. A pool-wide bus mix also retimes any in-flight
        // pitch glides, which would split the crank phase between views.
        let view = self.powertrain.view();
        let bank_trim = if let Some(foundation) = self.diesel_foundation.as_ref() {
            foundation.apply_view(&mut self.audio, view, VIEW_RAMP_MS);
            foundation.bank_trim()
        } else {
            1.0
        };
        for band in &self.engine_bands {
            self.audio.set_volume_over(
                band.sound,
                (band.last_volume * view_gain(view, band.band, bank_trim)) as f32,
                VIEW_RAMP_MS,
            );
        }
    }
}

fn smoothstep(low: f64, high: f64, value: f64) -> f64 {
    let x = ((value - low) / (high - low)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

#[cfg(test)]
pub(super) use tests::AUDITION_BANKS;

#[cfg(test)]
#[path = "diesel_exterior_tests.rs"]
mod exterior_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::backend::AudioBackend;
    use hearken::audio::{Insert, KiraBackend};

    pub(in crate::audio) const AUDITION_BANKS: [(&str, &str, Bank); 8] = [
        ("fleet", "rig", Bank::Fleet),
        ("classic", "old_longnose", Bank::Classic),
        ("city", "trainer_day_cab", Bank::City),
        ("mountain", "mountain_spec_hauler", Bank::Mountain),
        ("aero", "aero_cruiser", Bank::Aero),
        ("heavy", "heavy_hauler", Bank::HeavyHauler),
        ("vocational", "yard_mule", Bank::Vocational),
        ("touring", "interstate_condo", Bank::Touring),
    ];

    #[test]
    fn every_catalogue_truck_has_a_credible_bank() {
        let unmapped: Vec<_> = ff_core::models::trucks::TRUCK_CATALOG
            .keys()
            .copied()
            .filter(|key| Bank::for_truck(key).is_none())
            .collect();
        assert!(unmapped.is_empty(), "unmapped truck engines: {unmapped:?}");
        assert_eq!(ff_core::models::trucks::TRUCK_CATALOG.len(), 35);
        assert_eq!(Bank::for_truck("rig"), Some(Bank::Fleet));
        assert_eq!(Bank::for_truck("trainer_day_cab"), Some(Bank::City));
        assert_eq!(Bank::for_truck("old_longnose"), Some(Bank::Classic));
        assert_eq!(
            Bank::for_truck("mountain_spec_hauler"),
            Some(Bank::Mountain)
        );
        assert_eq!(Bank::for_truck("aero_cruiser"), Some(Bank::Aero));
        assert_eq!(Bank::for_truck("heavy_hauler"), Some(Bank::HeavyHauler));
        for truck in [
            "yard_mule",
            "short_haul_stubnose",
            "farm_road_workhorse",
            "steel_hauler",
        ] {
            assert_eq!(Bank::for_truck(truck), Some(Bank::Vocational), "{truck}");
        }
        for truck in [
            "interstate_condo",
            "highline_sleeper",
            "deep_sleeper_custom",
            "wide_glide_tourer",
        ] {
            assert_eq!(Bank::for_truck(truck), Some(Bank::Touring), "{truck}");
        }
    }

    #[test]
    fn unknown_truck_keeps_the_existing_fallback_path() {
        assert_eq!(Bank::for_truck("future_truck"), None);
        assert!(!is_layer("diesel/future/idle"));
    }

    #[test]
    fn recording_specific_filters_follow_the_cab_window_and_view() {
        let mut engine =
            HearkenBackend::with_backend(Box::new(KiraBackend::offline(48_000).unwrap()));
        let insert = |bus| match engine.audio.bus_insert(bus) {
            Some(Insert::CabSpeakers(handle)) => handle.clone(),
            _ => panic!("missing cab insert on {bus:?}"),
        };
        let low = insert(MOUNTAIN_LOW_BUS);
        let regular = insert(DIESEL_LOOP_BUS);
        assert!(low.params().sealed.high_shelf_db < regular.params().sealed.high_shelf_db);
        assert_eq!(
            low.params().sealed.high_shelf_hz,
            regular.params().sealed.high_shelf_hz
        );
        assert_eq!(low.params().open, regular.params().open);
        let [idle, light, pull, high] = layer_buses(Bank::Mountain);
        assert_eq!(light, MOUNTAIN_LOW_BUS);
        assert_eq!(
            layer_buses(Bank::Fleet),
            [idle, DIESEL_LOOP_BUS, pull, high]
        );

        let insulated = insert(INSULATED_WORK_BUS);
        let work = insert(DIESEL_WORK_BUS);
        assert!(insulated.params().sealed.high_shelf_db < work.params().sealed.high_shelf_db);
        assert_eq!(insulated.params().open, work.params().open);
        for bank in BANKS {
            let [_, _, pull, high] = layer_buses(bank);
            assert_eq!(pull, high);
            assert_eq!(
                pull == INSULATED_WORK_BUS,
                matches!(bank, Bank::Vocational | Bank::Touring)
            );
        }

        engine.powertrain.set_window(1.0, 0);
        assert_eq!(insulated.window(), 1.0);
        assert_eq!(low.window(), 1.0);
        engine.set_audio_view(AudioView::Hood);
        assert_eq!(low.amount(), 0.0);
        assert_eq!(insulated.amount(), 0.0);
        engine.set_audio_view(AudioView::Chase);
        assert_eq!(low.amount(), regular.amount());
        assert_eq!(insulated.amount(), work.amount());
        engine.set_audio_view(AudioView::Driver);
        assert_eq!(low.amount(), 1.0);
        assert_eq!(insulated.amount(), 1.0);
        assert_eq!(insulated.window(), 1.0);
        assert_eq!(low.window(), 1.0);
    }

    #[test]
    fn layer_frame_validation_accepts_only_its_period_and_the_legacy_length() {
        for bank in BANKS {
            for (key, cycles) in bank.keys().into_iter().zip([23, 19, 17, 13]) {
                let frames = cycles * 9_600;
                assert!(valid_layer_frames(key, frames));
                assert!(valid_layer_frames(key, 96_000));
                assert!(!valid_layer_frames(key, frames - 1));
                assert!(!valid_layer_frames(key, frames + 9_600));
            }
        }

        let character = "diesel/character/rig";
        assert!(valid_layer_frames(character, 11 * 9_600));
        assert!(valid_layer_frames(character, 96_000));
        assert!(!valid_layer_frames(character, 13 * 9_600));
        for key in [
            "diesel/character/",
            "diesel/character/unknown",
            "diesel/character/rig/idle",
            "diesel/fleet/start",
            "diesel/missing/idle",
        ] {
            assert!(!is_layer(key), "{key}");
            assert!(!valid_layer_frames(key, 96_000), "{key}");
        }
    }

    #[test]
    fn shipped_layers_have_their_own_period_and_keep_the_shared_firing_phase() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/sounds");
        for bank in BANKS {
            for (key, cycles) in bank.keys().into_iter().zip([23, 19, 17, 13]) {
                let wav = std::fs::read(root.join(format!("{key}.wav"))).unwrap();
                let samples = diesel_loop_samples(key, &wav).unwrap();
                let (frames, rest) = samples.as_chunks::<4>();
                assert!(rest.is_empty(), "{key}");
                assert_eq!(frames.len(), cycles * 9_600, "{key}");
                if key.ends_with("/idle") {
                    let old_period = LEGACY_LAYER_FRAMES;
                    assert!(
                        frames[..old_period] != frames[old_period..2 * old_period],
                        "{key} still exactly repeats the old two-second source period",
                    );
                }
                let mut phase = (0.0, 0.0);
                for (i, &[left_low, left_high, ..]) in frames.iter().enumerate() {
                    let x = f64::from(i16::from_le_bytes([left_low, left_high]));
                    let (s, c) = (std::f64::consts::TAU * i as f64 / 800.0).sin_cos();
                    phase.0 += c * x;
                    phase.1 -= s * x;
                }
                assert!((phase.1.atan2(phase.0) - 0.73).abs() < 0.2, "{key}");
            }
        }
        for truck in ff_core::models::trucks::TRUCK_CATALOG.keys() {
            let key = Bank::character_key(truck);
            let wav = std::fs::read(root.join(format!("{key}.wav"))).unwrap();
            let samples = diesel_loop_samples(&key, &wav).unwrap();
            assert_eq!(samples.len() / 4, 11 * 9_600, "{key}");
        }
    }

    #[test]
    fn every_rpm_and_load_crossfade_is_continuous() {
        for load in [0.0, 0.25, 0.75, 1.0] {
            let mut last = weights(500.0, load);
            for rpm in 501..=2600 {
                let next = weights(f64::from(rpm), load);
                assert!((next.iter().map(|x| x * x).sum::<f64>() - 1.0).abs() < 1e-9);
                assert!(next.iter().zip(last).all(|(a, b)| (a - b).abs() < 0.004));
                last = next;
            }
        }
    }

    #[test]
    fn torque_brings_out_the_working_note_without_a_step_or_an_idle_surge() {
        let working_power = |rpm, load| {
            let [_, _, pull, high] = weights(rpm, load);
            pull * pull + high * high
        };
        assert!(working_power(620.0, 1.0) < 0.03);
        assert!(working_power(900.0, 0.90) > 0.40);
        assert!(working_power(900.0, crate::audio::SHIFT_LOAD_CAP) < 0.15);
        for rpm in [950.0, 1200.0, 1450.0, 1900.0] {
            let mut prev = working_power(rpm, 0.0);
            for step in 1..=100 {
                let next = working_power(rpm, f64::from(step) / 100.0);
                assert!((0.0..0.012).contains(&(next - prev)));
                prev = next;
            }
        }
        for rpm in [1200.0, 1450.0] {
            assert!(working_power(rpm, 0.8) - working_power(rpm, 0.22) > 0.45);
        }
    }

    #[test]
    fn character_layer_routes_for_selected_truck_and_falls_back_to_four() {
        let mut character =
            HearkenBackend::with_backend(Box::new(KiraBackend::offline(48_000).unwrap()));
        character.select_truck_engine("yard_mule");
        assert!(character.start_bank(None));
        assert_eq!(character.running_bank, Some(Bank::Vocational));
        character.mix_bank(1320.0, 0.7, 0.8, 0);
        let interior = |band: &&EngineBand| band.band <= CHARACTER_BAND;
        assert_eq!(character.engine_bands.iter().filter(interior).count(), 5);
        assert!(character
            .engine_bands
            .iter()
            .all(|band| (band.last_rate - 1.1).abs() < 1e-9));
        assert!(
            (character
                .engine_bands
                .iter()
                .filter(interior)
                .map(|band| band.last_volume * band.last_volume)
                .sum::<f64>()
                - 0.64)
                .abs()
                < 1e-6
        );
        character.shutdown();

        let mut fallback =
            HearkenBackend::with_backend(Box::new(KiraBackend::offline(48_000).unwrap()));
        fallback.selected_bank = Some(Bank::City);
        assert!(fallback.start_bank(None));
        fallback.mix_bank(1320.0, 0.7, 0.8, 0);
        assert_eq!(fallback.engine_bands.iter().filter(interior).count(), 4);
        assert!(
            (fallback
                .engine_bands
                .iter()
                .filter(interior)
                .map(|band| band.last_volume * band.last_volume)
                .sum::<f64>()
                - 0.64)
                .abs()
                < 1e-6
        );
        fallback.shutdown();
    }

    #[test]
    fn every_truck_has_character_and_four_control_assets() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/sounds");
        for truck in ff_core::models::trucks::TRUCK_CATALOG.keys() {
            assert!(
                root.join(format!("diesel/character/{truck}.wav")).is_file(),
                "{truck}"
            );
            for control in ["rocker", "detent", "cruise", "radio"] {
                assert!(
                    root.join(format!("controls/{truck}/{control}.wav"))
                        .is_file(),
                    "{truck}/{control}"
                );
            }
        }
    }

    #[test]
    fn updated_banks_use_the_right_old_pack_bank_for_crank_and_resume() {
        for (truck, unavailable, old) in [
            ("yard_mule", "diesel/vocational/", Bank::City),
            ("farm_road_workhorse", "diesel/vocational/", Bank::Mountain),
            ("interstate_condo", "diesel/touring/", Bank::Fleet),
            ("wide_glide_tourer", "diesel/touring/", Bank::Classic),
        ] {
            for crank in [true, false] {
                let mut engine =
                    HearkenBackend::with_backend(Box::new(KiraBackend::offline(48_000).unwrap()));
                engine.select_truck_engine(truck);
                engine.set_key_filter(Some(Box::new(move |key| !key.starts_with(unavailable))));
                engine.record_requested_keys(true);
                engine.engine_start(crank);
                assert_eq!(engine.running_bank, Some(old), "{truck}, crank {crank}");
                assert_eq!(
                    engine
                        .engine_bands
                        .iter()
                        .filter(|band| band.band <= CHARACTER_BAND)
                        .count(),
                    5,
                    "{truck}, crank {crank}",
                );
                assert_eq!(engine.engine_ignition.starter().is_some(), crank, "{truck}");
                if crank {
                    assert!(engine
                        .requested_keys()
                        .iter()
                        .any(|key| key == old.starter()));
                }
                engine.engine_stop(true);
                assert!(engine.requested_keys().iter().any(|key| key == old.stop()));
                assert!(engine.running_bank.is_none() && engine.engine_bands.is_empty());
            }
        }
    }

    #[test]
    fn updated_banks_preserve_independent_mack_and_classic_voice_modes() {
        use ff_core::settings::EngineVoiceMode;

        for mode in [EngineVoiceMode::Mack, EngineVoiceMode::Classic] {
            let mut engine =
                HearkenBackend::with_backend(Box::new(KiraBackend::offline(48_000).unwrap()));
            engine.select_truck_engine("interstate_condo");
            engine.set_engine_voice_mode(mode);
            engine.record_requested_keys(true);
            engine.engine_start(false);
            assert!(engine.running_bank.is_none(), "{mode:?}");
            assert!(
                engine
                    .requested_keys()
                    .iter()
                    .all(|key| !key.starts_with("diesel/touring/")),
                "{mode:?}"
            );
        }
    }

    #[test]
    fn selected_truck_uses_matching_bank_stop_and_leaves_no_loops() {
        let mut engine =
            HearkenBackend::with_backend(Box::new(KiraBackend::offline(48_000).unwrap()));
        engine.select_truck_engine("heavy_hauler");
        engine.record_requested_keys(true);
        engine.engine_start(false);
        assert!(engine.running_bank.is_some());
        engine.engine_stop(true);
        assert!(engine.engine_bands.is_empty());
        assert!(engine.loop_channels().is_empty());
        assert!(engine
            .requested_keys()
            .iter()
            .any(|key| key == "diesel/heavy/stop"));
    }
}
