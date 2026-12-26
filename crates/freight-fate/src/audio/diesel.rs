//! Model-specific engine recordings share a crank phase at 1,200 rpm.
//! Keep every layer running at the same rate through shifts, including
//! when inaudible. Each recording wraps after its own whole firing cycles.
use ff_core::engine_audio::IgnitionEvent;
use hearken::audio::{LoopRegion, Sound, Start};

use super::hearken_backend::{BandRole, EngineBand, HearkenBackend};
use super::hearken_clips::{cab_start_frames, diesel_loop_samples, CAB_SAMPLE_RATE};
use super::hearken_powertrain::DIESEL_BUS;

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

const BANK_LAYERS: [&[&str; 4]; 8] = [
    &FLEET,
    &CLASSIC,
    &CITY,
    &MOUNTAIN,
    &AERO,
    &HEAVY,
    &VOCATIONAL,
    &TOURING,
];

// Four crank revolutions at the recording's native RPM and sample rate.
const CYCLE_FRAMES: usize = 9_600;
const LEGACY_LAYER_FRAMES: usize = 96_000;
const LAYER_CYCLES: [usize; 4] = [23, 19, 17, 13];
const CHARACTER_CYCLES: usize = 11;

fn remastered_layer_frames(key: &str) -> Option<usize> {
    if let Some(truck) = key.strip_prefix("diesel/character/") {
        return Bank::for_truck(truck).map(|_| CHARACTER_CYCLES * CYCLE_FRAMES);
    }
    let layer = BANK_LAYERS
        .iter()
        .find_map(|bank| bank.iter().position(|&candidate| candidate == key))?;
    Some(LAYER_CYCLES[layer] * CYCLE_FRAMES)
}

pub(super) fn is_layer(key: &str) -> bool {
    remastered_layer_frames(key).is_some()
}

pub(super) fn valid_layer_frames(key: &str, frames: usize) -> bool {
    remastered_layer_frames(key)
        .is_some_and(|expected| frames == expected || frames == LEGACY_LAYER_FRAMES)
}

impl Bank {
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
    let (working, light) =
        pair((0.10 + 0.90 * ramp(730.0, 1700.0)) * (0.48 + 0.42 * load.clamp(0.0, 1.0)));
    [idle * light, low * light, pull * working, high * working]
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
        let names = keys.map(|key| match prefix {
            Some(frames) => format!("{key}@{frames}"),
            None => key.to_owned(),
        });
        let character = self
            .selected_truck
            .as_deref()
            .map(Bank::character_key)
            .and_then(|key| {
                let bytes = self.sfx_bytes(&key)?;
                diesel_loop_samples(&key, &bytes)?;
                let name = match prefix {
                    Some(frames) => format!("{key}@{frames}"),
                    None => key,
                };
                Some(name)
            });
        let mut starts = Vec::with_capacity(6);
        if let Some(start) = starter {
            starts.push((bank.starter(), DIESEL_BUS, start));
        }
        let bus = DIESEL_BUS;
        starts.extend(names.iter().map(|name| (name.as_str(), bus, config)));
        if let Some(name) = character.as_ref() {
            starts.push((name.as_str(), bus, config));
        }
        let sounds = self.audio.start_together(&starts);
        if sounds.len() != starts.len() || sounds.contains(&Sound::NONE) {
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
        self.engine_stereo_ring = true;
        for (band, &sound) in sounds[usize::from(starter.is_some())..].iter().enumerate() {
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
        true
    }

    pub(super) fn mix_bank(&mut self, rpm: f64, load: f64, level: f64, gain_ms: u32) {
        let shares = weights(rpm, load);
        let has_character = self.engine_bands.len() == 5;
        let w = 0.50 * (1.0 - 0.22 * smoothstep(1120.0, 2050.0, rpm) + 0.19 * load.clamp(0.0, 1.0));
        let scale = if has_character {
            1.0 / (1.0 + w * w).sqrt()
        } else {
            1.0
        };
        let rate = (rpm / NATIVE).clamp(0.40, 2.25);
        for band in &mut self.engine_bands {
            // The starter's silent prefix has to run at its exact original rate.
            if self.engine_ignition.starter().is_none() {
                self.audio.set_pitch_over(band.sound, rate as f32, 65);
                band.last_rate = rate;
            }
            let share = if band.band == 4 {
                w * scale
            } else {
                shares[band.band] * scale
            };
            band.last_volume = level * share;
            self.audio
                .set_volume_over(band.sound, band.last_volume as f32, gain_ms);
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
mod tests {
    use super::*;
    use crate::audio::backend::AudioBackend;
    use hearken::audio::KiraBackend;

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
    fn layer_frame_validation_accepts_only_its_period_and_the_legacy_length() {
        for bank in BANK_LAYERS {
            for (&key, cycles) in bank.iter().zip([23, 19, 17, 13]) {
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
        for bank in BANK_LAYERS {
            for (&key, cycles) in bank.iter().zip([23, 19, 17, 13]) {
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
    fn character_layer_routes_for_selected_truck_and_falls_back_to_four() {
        let mut character =
            HearkenBackend::with_backend(Box::new(KiraBackend::offline(48_000).unwrap()));
        character.select_truck_engine("yard_mule");
        assert!(character.start_bank(None));
        assert_eq!(character.running_bank, Some(Bank::Vocational));
        character.mix_bank(1320.0, 0.7, 0.8, 0);
        assert_eq!(character.engine_bands.len(), 5);
        assert!(character
            .engine_bands
            .iter()
            .all(|band| (band.last_rate - 1.1).abs() < 1e-9));
        assert!(
            (character
                .engine_bands
                .iter()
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
        assert_eq!(fallback.engine_bands.len(), 4);
        assert!(
            (fallback
                .engine_bands
                .iter()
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
                assert_eq!(engine.engine_bands.len(), 5, "{truck}, crank {crank}");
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
