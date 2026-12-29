//! Opt-in offline auditions through the gameplay mixer.

use std::fmt::Write as _;
use std::path::Path;

use ff_core::models::freight_handling::FreightHandling;
use ff_core::sound_catalog::demo::SoundDemo;
use ff_core::sound_catalog::{catalog_entries, Cue, SoundEntry, CATALOG};
use hearken::audio::{GainCurve, KiraBackend, PanLaw, Sound, Start};

use super::hearken_backend::{level, one_shot_bus};
use super::{asset_bytes, asset_length_s, one_shot_category, Audio, AudioEngine, Buses};
use super::{HearkenBackend, VolumeUpdate, SFX_EXTENSIONS};
use crate::states::learn_sounds::DemoAudioBridge;

const SAMPLE_RATE: u32 = 48_000;
const BLOCK: usize = 2432;
const BLOCK_SECONDS: f64 = BLOCK as f64 / SAMPLE_RATE as f64;
const MIN_RMS: f64 = 0.0002;

include!("hearken_engine_steady_audit.rs");
const FUEL_PUMP_KEY: &str = "vehicle/fuel_pump";
const BRAKE_RELEASE_KEY: &str = "vehicle/brake_hiss_bed";
const BRAKE_RELEASE_MS: u32 = 560;

#[cfg(test)]
mod refueling_audit {
    use super::{Cue, SoundEntry, FUEL_PUMP_KEY};

    pub(super) const ENTRY: SoundEntry =
        SoundEntry::new("Diesel refueling", &[Cue::new(FUEL_PUMP_KEY)], "");
}

// These fixtures preserve audition coverage for routine sounds outside the reference.
const AUDIT_ONLY: &[SoundEntry] = &[
    refueling_audit::ENTRY,
    SoundEntry::new(
        "Wet wipers, low",
        &[
            Cue::new("cab/wiper_swipe_low_a")
                .volume(0.28)
                .fallback("cab/wiper_swipe"),
            Cue::new("cab/wiper_swipe_low_b")
                .volume(0.28)
                .delay_s(1.4)
                .fallback("cab/wiper_swipe"),
        ],
        "",
    ),
    SoundEntry::new(
        "Wet wipers, high",
        &[
            Cue::new("cab/wiper_swipe_high_a")
                .volume(0.40)
                .fallback("cab/wiper_swipe"),
            Cue::new("cab/wiper_swipe_high_b")
                .volume(0.40)
                .delay_s(0.75)
                .fallback("cab/wiper_swipe"),
        ],
        "",
    ),
    SoundEntry::new(
        "Dry wipers, high",
        &[
            Cue::new("cab/wiper_squeak_high_a")
                .volume(0.55)
                .fallback("cab/wiper_squeak"),
            Cue::new("cab/wiper_squeak_high_b")
                .volume(0.55)
                .delay_s(0.75)
                .fallback("cab/wiper_squeak"),
        ],
        "",
    ),
    SoundEntry::new(
        "Storm rain on the windshield",
        &[Cue::new("cab/rain_glass_heavy")
            .volume(0.50)
            .rate(0.95)
            .hold_s(3.0)],
        "",
    ),
    SoundEntry::new(
        "Cab blower speeds",
        &[
            Cue::new("cab/fan").volume(0.25).rate(0.85).hold_s(1.5),
            Cue::new("cab/fan").volume(0.40).delay_s(1.6).hold_s(1.5),
            Cue::new("cab/fan")
                .volume(0.60)
                .rate(1.15)
                .delay_s(3.2)
                .hold_s(1.6),
        ],
        "",
    ),
    SoundEntry::new(
        "Auxiliary power unit",
        &[
            Cue::new("vehicle/apu_start").volume(0.35),
            Cue::new("vehicle/apu_diesel")
                .volume(0.235)
                .delay_s(1.05)
                .hold_s(3.0),
            Cue::new("vehicle/apu_stop").volume(0.35).delay_s(4.05),
        ],
        "",
    ),
    SoundEntry::new(
        "Reefer holding temperature",
        &[Cue::new("vehicle/reefer_unit").volume(0.18).hold_s(3.0)],
        "",
    ),
    SoundEntry::new(
        "Reefer compressor working",
        &[
            Cue::new("vehicle/reefer_engage").volume(0.22),
            Cue::new("vehicle/reefer_compressor")
                .volume(0.26)
                .hold_s(3.0),
        ],
        "",
    ),
    SoundEntry::new(
        "Turbo boost and release",
        &[
            Cue::new("vehicle/turbo_spool").volume(0.28).hold_s(2.0),
            Cue::new("vehicle/turbo_blowoff").volume(0.40).delay_s(2.06),
        ],
        "",
    ),
    SoundEntry::new(
        "Tire tread hum",
        &[Cue::new("vehicle/tread_hum")
            .volume(0.70)
            .rate(1.06)
            .hold_s(3.0)],
        "",
    ),
    SoundEntry::new(
        "Tire spray",
        &[Cue::new("vehicle/tire_spray")
            .volume(0.44)
            .rate(1.07)
            .hold_s(3.0)],
        "",
    ),
    SoundEntry::new(
        "Light rain outside",
        &[Cue::new("weather/rain_light").hold_s(3.0)],
        "",
    ),
    SoundEntry::new(
        "Heavy rain outside",
        &[Cue::new("weather/rain_heavy").hold_s(3.0)],
        "",
    ),
    SoundEntry::new(
        "Freezing rain outside",
        &[Cue::new("weather/rain_ice").hold_s(3.0)],
        "",
    ),
    SoundEntry::new(
        "Snow wind",
        &[Cue::new("weather/snow_wind").hold_s(3.0)],
        "",
    ),
    SoundEntry::new(
        "Strong wind",
        &[Cue::new("weather/wind").volume(0.9).hold_s(3.0)],
        "",
    ),
    SoundEntry::new("Thunder", &[Cue::new("weather/thunder")], ""),
    SoundEntry::new(
        "Brake pedal air",
        &[Cue::new("vehicle/brake_air").volume(0.55)],
        "",
    ),
    SoundEntry::new(
        "Service brake air release",
        &[Cue::new(BRAKE_RELEASE_KEY).volume(0.175)],
        "",
    ),
    SoundEntry::new("Gear change", &[Cue::new("vehicle/gear_shift")], ""),
    SoundEntry::new(
        "Cross-traffic violation reaction",
        &[Cue::new("traffic/car_cross").pan(-0.4)],
        "",
    ),
    SoundEntry::new("Manual range split", &[Cue::new("cab/splitter_click")], ""),
    SoundEntry::new(
        "Reverse beeper",
        &[Cue::new("vehicle/reverse").volume(0.4).hold_s(2.4)],
        "",
    ),
];

fn frame_count(seconds: f64) -> usize {
    (seconds * f64::from(SAMPLE_RATE)).round() as usize
}

fn offline_mixer() -> AudioEngine {
    // Match the live Freight Fate backend's gain curve and centered balance.
    let kira = KiraBackend::offline(SAMPLE_RATE)
        .expect("open offline Kira")
        .with_gain_curve(GainCurve::Linear)
        .with_pan_law(PanLaw::Balance);
    AudioEngine::with_backend(Box::new(HearkenBackend::with_backend(Box::new(kira))))
}

fn start_brake_release(audio: &mut AudioEngine, key: &str, gain: f64) {
    audio.start_loop_with(super::CH_BRAKE, key, gain, 0);
    audio.stop_loop_with(super::CH_BRAKE, BRAKE_RELEASE_MS);
}

#[test]
fn brake_release_fades_from_audible_gain_when_started_and_stopped_together() {
    let key = "test_brake_release_gain";
    ff_core::assets_pack::register_generated_sound(
        key,
        ff_core::wav::pcm16_wav(&[8192; 4800], 1, SAMPLE_RATE),
        "wav",
    );
    let mut audio = offline_mixer();
    start_brake_release(&mut audio, key, 0.175);
    ff_core::assets_pack::unregister_generated_sound(key);
    let output = render(&mut audio, frame_count(0.7));
    assert!(peak(&output[..frame_count(0.1)]) > 0.01);
    assert!(peak(&output[frame_count(0.6)..]) < 1e-6);
}

fn start_cue(key: &str, sfx: f64) -> AudioEngine {
    let mut audio = offline_mixer();
    audio.set_volumes(&VolumeUpdate::default().master(1.0).sfx(sfx));
    assert!(audio.has_asset(key), "missing freight recording {key}");
    audio.play_if_idle(key, 1.0, 0.0);
    audio
}

fn render_reference(entry: &SoundEntry) -> Option<Vec<[f32; 2]>> {
    let mut audio = offline_mixer();
    if let [cue] = entry.plays {
        if cue.key == FUEL_PUMP_KEY {
            // The fuel stop plays this entire shot at the normal centered gain.
            let duration = asset_length_s(cue.key);
            if duration <= 0.0 {
                return None;
            }
            audio.play_with(cue.key, cue.volume, cue.pan);
            return Some(render(&mut audio, frame_count(duration + 0.15)));
        }
        if cue.key == BRAKE_RELEASE_KEY {
            if !audio.has_asset(cue.key) {
                return None;
            }
            start_brake_release(&mut audio, cue.key, cue.volume);
            return Some(render(&mut audio, frame_count(0.71)));
        }
    }
    let mut demo = SoundDemo::new(asset_length_s);
    let mut bridge = DemoAudioBridge::new(&mut audio);
    if !demo.can_play(&bridge, entry) {
        return None;
    }
    demo.start(&mut bridge, entry);
    let mut output = render(&mut audio, BLOCK);
    let max_blocks = frame_count(7.0).div_ceil(BLOCK);
    for _ in 1..max_blocks {
        if !demo.running() {
            break;
        }
        audio.update(BLOCK_SECONDS);
        demo.update(&mut DemoAudioBridge::new(&mut audio), BLOCK_SECONDS);
        output.extend(render(&mut audio, BLOCK));
    }
    demo.stop(&mut DemoAudioBridge::new(&mut audio));
    output.extend(render(&mut audio, frame_count(0.15)));
    Some(output)
}

/// Render the original file from the normal asset reader, before logical
/// replacement lookup. A legacy clip need not be present in a new pack.
fn render_original(cue: &Cue, limit_s: f64) -> Option<Vec<[f32; 2]>> {
    use ff_core::cab_sounds as cab;

    let bytes = asset_bytes(cue.key, SFX_EXTENSIONS)
        .map(|(bytes, _)| bytes)
        .or_else(|| {
            let wav = match cue.key {
                cab::SPLITTER_CLICK_KEY => cab::splitter_click_wav(),
                cab::FROST_CUE_KEY => cab::frost_cue_wav(),
                cab::FOG_CUE_KEY => cab::fog_cue_wav(),
                cab::GLASS_CLEAR_KEY => cab::glass_clear_wav(),
                _ => return None,
            };
            Some(wav.into())
        })?;
    let fades = cue.key == BRAKE_RELEASE_KEY;
    let seconds = if cue.hold_s > 0.0 {
        cue.hold_s.min(limit_s)
    } else if fades {
        (f64::from(BRAKE_RELEASE_MS) / 1000.0).min(limit_s)
    } else {
        super::probe_clip(bytes.clone())
            .ok()?
            .length_s
            .unwrap_or(1.0)
            .clamp(0.05, limit_s)
    };
    let mut audio = offline_mixer();
    let category = one_shot_category(cue.key);
    let start = if cue.hold_s > 0.0 || fades {
        Start::LOOP
    } else {
        Start::ONCE
    }
    .volume(level(&Buses::new(), category, cue.volume))
    .pan(cue.pan as f32)
    .pitch(cue.rate as f32);
    let pool = &mut audio.hearken_mut().unwrap().audio;
    let sound = pool.play_clip(cue.key, bytes, one_shot_bus(cue.key, category), start);
    if sound == Sound::NONE {
        return None;
    }
    if fades {
        pool.stop(sound, BRAKE_RELEASE_MS);
    }
    let mut output = render(&mut audio, frame_count(seconds));
    audio.hearken_mut().unwrap().audio.stop(sound, 120);
    output.extend(render(&mut audio, frame_count(0.15)));
    Some(output)
}

fn audition_filename(label: &str) -> String {
    label
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("_")
        .to_ascii_lowercase()
}

#[test]
fn render_soundscape_listening_auditions_when_requested() {
    let Some(out_dir) = std::env::var_os("FREIGHT_FATE_AUDIT_DIR") else {
        return;
    };
    let out_dir = std::path::PathBuf::from(out_dir).join("learn_game_sounds");
    let reference = out_dir.join("reference");
    let compare = out_dir.join("action_comparison");
    let menus = out_dir.join("menu_repeats");
    let audit_only = out_dir.join("audit_only");
    for dir in [&reference, &compare, &menus, &audit_only] {
        std::fs::create_dir_all(dir).expect("create soundscape audition directory");
    }
    ff_core::cab_sounds::register_missing_cab_sounds(|key| {
        super::has_shipped_asset(key, SFX_EXTENSIONS)
    });
    let mut map = String::from(
        "Reference samples are excerpts from Learn game sounds at default game volumes.\n\
         Audit-only samples use representative game levels.\n\
         Action comparisons match gain and pan between game and original files. Collision uses the full-strength impact gain. Original files bypass replacement lookup.\n",
    );
    let reference_entries = CATALOG
        .iter()
        .filter(|group| matches!(group.name, "Windshield" | "Mono directions"))
        .flat_map(|group| group.entries)
        .chain(catalog_entries().filter(|entry| {
            matches!(entry.name, "Crossing traffic" | "Hot brake squeal")
                || entry
                    .plays
                    .iter()
                    .any(|cue| cue.key.starts_with("livestock/"))
        }));
    let auditions = reference_entries
        .map(|entry| (&reference, entry))
        .chain(AUDIT_ONLY.iter().map(|entry| (&audit_only, entry)));
    for (path, entry) in auditions {
        if let Some(wav) = render_reference(entry) {
            let name = audition_filename(entry.name);
            write_wav(&path.join(format!("{name}.wav")), &wav);
        } else {
            writeln!(map, "Sample unavailable: {}", entry.name).unwrap();
        }
    }
    let cab_actions = [
        "vehicle/edge_clip",
        "vehicle/edge_strip",
        "vehicle/edge_shoulder",
        "vehicle/lane_line_cross",
        "vehicle/rumble_strip",
        "vehicle/transverse_strips",
        "vehicle/turn_signal",
        "vehicle/turn_signal_off",
        "vehicle/air_pressurize",
        "vehicle/air_dryer_purge_cab",
        "vehicle/low_air_buzzer",
        "vehicle/brake_set",
        "vehicle/brake_release",
        "vehicle/brake_air",
        "vehicle/ebrake",
        "vehicle/tire_screech",
        "vehicle/gear_grind",
        "vehicle/gear_shift",
    ];
    const FULL_COLLISION: Cue = Cue::new("vehicle/collision");
    for key in cab_actions
        .into_iter()
        .chain(super::assets::ALERT_ACTION_KEYS.iter().copied())
        .chain(super::assets::MANEUVER_ACTION_KEYS.iter().copied())
        .chain(["traffic/car_cross"])
    {
        let (_, stem) = key.split_once('/').expect("sound key includes its folder");
        let Some(cue) = AUDIT_ONLY
            .iter()
            .chain(catalog_entries())
            .flat_map(|entry| entry.plays)
            .find(|cue| cue.key == key)
        else {
            writeln!(map, "Comparison cue not defined: {key}").unwrap();
            continue;
        };
        let cue = if key == FULL_COLLISION.key {
            &FULL_COLLISION
        } else {
            cue
        };
        let entry = SoundEntry::new("Action comparison", std::slice::from_ref(cue), "");
        if let Some(wav) = render_reference(&entry) {
            write_wav(&compare.join(format!("{stem}_game.wav")), &wav);
        } else {
            writeln!(map, "Game recording unavailable: {key}").unwrap();
        }
        if let Some(wav) = render_original(cue, 3.0) {
            write_wav(&compare.join(format!("{stem}_original.wav")), &wav);
        } else {
            writeln!(map, "Original unavailable: {key}").unwrap();
        }
        if key != "traffic/car_cross" && asset_bytes(&format!("action/{stem}"), &["ogg"]).is_none()
        {
            writeln!(map, "Replacement unavailable, game uses fallback: {key}").unwrap();
        }
    }

    writeln!(
        map,
        "\nMenu repetitions at default volume, separately for Move, Select, and Back.\n\
         Tap times in seconds: 0.00, 0.10, 0.20, 0.30, 0.41, then 0.66, 0.76, 0.86."
    )
    .unwrap();
    for stem in ["menu_move", "menu_select", "menu_back"] {
        let key = format!("ui/{stem}");
        let mut audio = offline_mixer();
        if !audio.has_asset(&key) {
            writeln!(map, "Menu recording unavailable: {key}").unwrap();
            continue;
        }
        let mut wav = Vec::new();
        for block in 0..34 {
            if [0, 2, 4, 6, 8, 13, 15, 17].contains(&block) {
                audio.play(&key);
            }
            audio.update(BLOCK_SECONDS);
            wav.extend(render(&mut audio, BLOCK));
        }
        assert!(peak(&wav) > 0.0001, "menu audition was silent: {key}");
        write_wav(&menus.join(format!("{stem}.wav")), &wav);
    }

    writeln!(
        map,
        "\nOriginal alerts and menu cues (original_urgent_cues.wav):"
    )
    .unwrap();
    crate::states::driving_core::assist_cues::register_assist_cues();
    let mut urgent = Vec::new();
    for key in [
        "ui/menu_move",
        "ui/menu_select",
        "ui/menu_back",
        "ui/notify",
        "ui/error",
        "ui/warning",
        "events/hazard_warning",
        "events/hazard_clear",
        "events/traffic_slowing",
        "events/turn_ahead",
        "events/turn_left",
        "events/turn_right",
        "events/inspection_warning",
        "events/weigh_station_warning",
        "events/scale_green",
        "events/scale_red",
        "events/spike_strip",
        "events/police_siren",
        "events/construction_zone",
        "vehicle/lane_centered",
        "vehicle/collision",
        "vehicle/overspeed_chime",
        "vehicle/low_air_buzzer",
        "assist/blind_spot_chirp",
        "assist/keeper_lock",
        "assist/curve_servo",
        "driver/yawn",
    ] {
        let cue = catalog_entries()
            .flat_map(|entry| entry.plays)
            .find(|cue| cue.key == key)
            .copied()
            .unwrap_or_else(|| Cue::new(key));
        if let Some(wav) = render_original(&cue, 1.4) {
            let start = urgent.len() as f64 / f64::from(SAMPLE_RATE);
            urgent.extend(wav);
            let end = urgent.len() as f64 / f64::from(SAMPLE_RATE);
            let source = if ff_core::assets_pack::generated_sound(key).is_some() {
                " (built-in sound)"
            } else {
                ""
            };
            writeln!(map, "{start:.2} to {end:.2} s  {key}{source}").unwrap();
        } else {
            writeln!(map, "Original unavailable: {key}").unwrap();
        }
    }
    if !urgent.is_empty() {
        write_wav(&out_dir.join("original_urgent_cues.wav"), &urgent);
    }
    std::fs::write(out_dir.join("listening_map.txt"), map).expect("write soundscape listening map");
}

#[test]
fn render_brake_pressure_audition_when_requested() {
    use super::engine::BRAKE_APPLY_BANK;
    use crate::audio::CH_AIR;
    use crate::states::driving_updates::AIR_FILL_VOLUME;

    let Some(out_dir) = std::env::var_os("FREIGHT_FATE_AUDIT_DIR") else {
        return;
    };
    let out_dir = std::path::PathBuf::from(out_dir).join("learn_game_sounds");
    let mut audio = offline_mixer();
    audio.select_truck_engine("rig");
    audio.engine_start_with(false);
    audio.set_engine_rpm_with(850.0, 0.0);

    let purge = if audio.has_asset("vehicle/air_dryer_purge_cab") {
        "vehicle/air_dryer_purge_cab"
    } else {
        "vehicle/air_dryer_purge"
    };
    for key in [
        "diesel/fleet/idle",
        "vehicle/air_pressurize",
        purge,
        "vehicle/brake_release",
        "vehicle/brake_air",
        BRAKE_RELEASE_KEY,
        "vehicle/brake_set",
    ] {
        assert!(
            audio.has_asset(key),
            "missing brake pressure audition cue: {key}"
        );
    }

    let mut frames = Vec::new();
    render_until(&mut audio, &mut frames, 0.75);
    audio.start_loop_with(CH_AIR, "vehicle/air_pressurize", AIR_FILL_VOLUME, 400);
    render_until(&mut audio, &mut frames, 10.75);
    audio.stop_loop_with(CH_AIR, 700);
    audio.play_with(purge, 0.65, 0.0);
    audio.set_engine_rpm_with(650.0, 0.0);

    render_until(&mut audio, &mut frames, 12.0);
    audio.play_with("vehicle/brake_release", 0.65, 0.0);
    render_until(&mut audio, &mut frames, 13.4);
    // Half service brake while rolling, then release after stopping.
    let replacement_present = audio.has_asset(&format!("{BRAKE_APPLY_BANK}_01"));
    audio.play_bank_with("vehicle/brake_clunk", "vehicle/brake_air", 0.525, 0.0);
    let pedal_key = audio
        .hearken()
        .unwrap()
        .pool()
        .live()
        .into_iter()
        .map(|sound| sound.key)
        .find(|key| {
            key.starts_with(BRAKE_APPLY_BANK)
                || key.starts_with("vehicle/brake_clunk_")
                || key == "vehicle/brake_air"
        })
        .expect("service brake recording started");
    assert_eq!(
        pedal_key.starts_with(BRAKE_APPLY_BANK),
        replacement_present,
        "service brake selected {pedal_key}",
    );
    render_until(&mut audio, &mut frames, 14.4);
    start_brake_release(&mut audio, BRAKE_RELEASE_KEY, 0.175);
    render_until(&mut audio, &mut frames, 16.0);
    audio.play_with("vehicle/brake_set", 0.65, 0.0);
    let set_length = asset_length_s("vehicle/brake_set");
    assert!(set_length > 0.0, "parking brake set duration was unknown");
    let idle_start = 16.0 + set_length + 0.25;
    let idle_end = idle_start + 20.0;
    render_until(&mut audio, &mut frames, idle_end);

    assert_eq!(
        audio.hearken().unwrap().running_bank,
        Some(super::diesel::Bank::Fleet),
        "fleet engine fell back to another bank",
    );
    assert!(
        rms(&frames[..frame_count(0.75)]) > MIN_RMS,
        "fleet engine was silent"
    );
    let idle = &frames[frame_count(idle_start)..];
    assert!(rms(idle) > MIN_RMS, "steady idle was silent");
    let legacy_repeat = idle_repeat_error(idle);

    std::fs::create_dir_all(&out_dir).expect("create brake pressure audition directory");
    write_wav(&out_dir.join("brake_pressure_sequence.wav"), &frames);
    std::fs::write(
        out_dir.join("brake_pressure_sequence.txt"),
        format!(
            "0.00 s  Fleet running at fast idle\n\
             0.75 s  Compressor builds pressure\n\
             10.75 s  Cutout and air dryer purge, idle settles\n\
             12.00 s  Parking brake releases\n\
             13.40 s  Half service brake application ({pedal_key})\n\
             14.40 s  Service brake releases at rest\n\
             16.00 s  Parking brake sets\n\
             {idle_start:.2} to {idle_end:.2} s  Steady 650 RPM idle\n\
             Normalized RMS difference at the legacy loop lag: {legacy_repeat:.4}\n",
        ),
    )
    .expect("write brake pressure listening map");
}

// Measure the 650 RPM mix against one old two-second source period at
// native 1200 RPM. Interpolate its fractional output-frame offset.
fn idle_repeat_error(samples: &[[f32; 2]]) -> f64 {
    let lag = 2.0 * f64::from(SAMPLE_RATE) * 1200.0 / 650.0;
    let frames = lag as usize;
    let fraction = lag.fract() as f32;
    let (difference, signal) = samples
        .iter()
        .zip(samples[frames..].windows(2))
        .flat_map(|(now, later)| {
            std::array::from_fn::<_, 2, _>(|channel| {
                let same_phase =
                    later[0][channel] + fraction * (later[1][channel] - later[0][channel]);
                (
                    f64::from(now[channel] - same_phase),
                    f64::from(now[channel]),
                )
            })
        })
        .fold((0.0, 0.0), |(error, energy), (delta, sample)| {
            (error + delta * delta, energy + sample * sample)
        });
    (difference / signal).sqrt()
}

#[test]
fn render_parked_engine_family_auditions_when_requested() {
    use super::diesel::AUDITION_BANKS;

    let Some(out_dir) = std::env::var_os("FREIGHT_FATE_AUDIT_DIR") else {
        return;
    };
    let out_dir = std::path::PathBuf::from(out_dir).join("parked_engine_families");
    std::fs::create_dir_all(&out_dir).expect("create parked engine audition directory");
    for (name, truck, bank) in AUDITION_BANKS {
        let mut audio = offline_mixer();
        audio.select_truck_engine(truck);
        audio.engine_start_with(false);
        audio.set_engine_rpm_with(650.0, 0.0);
        let mut frames = Vec::new();
        render_until(&mut audio, &mut frames, 16.0);
        assert_eq!(audio.hearken().unwrap().running_bank, Some(bank), "{truck}");
        assert!(rms(&frames) > MIN_RMS, "{truck} engine was silent");
        write_wav(&out_dir.join(format!("{name}_{truck}.wav")), &frames);
    }
}

fn render_until(audio: &mut AudioEngine, frames: &mut Vec<[f32; 2]>, seconds: f64) {
    let target = frame_count(seconds);
    while frames.len() < target {
        let count = (target - frames.len()).min(BLOCK);
        audio.update(count as f64 / f64::from(SAMPLE_RATE));
        frames.extend(render(audio, count));
    }
}

fn render(audio: &mut AudioEngine, frames: usize) -> Vec<[f32; 2]> {
    audio
        .hearken_mut()
        .expect("offline Hearken backend")
        .audio
        .render(frames)
        .expect("render offline freight audio")
}

fn render_held(audio: &mut AudioEngine, key: &str, blocks: usize) -> Vec<[f32; 2]> {
    let mut samples = Vec::with_capacity(blocks * BLOCK);
    for _ in 0..blocks {
        audio.update(BLOCK_SECONDS);
        assert!(audio.cue_held(key), "freight keepalive expired for {key}");
        audio.hold_cue(key);
        let block = render(audio, BLOCK);
        assert_eq!(block.len(), BLOCK, "unexpected Kira block size");
        samples.extend(block);
    }
    samples
}

fn mean_square(frames: &[[f32; 2]], sample: impl Fn([f32; 2]) -> f64) -> f64 {
    frames
        .iter()
        .map(|&frame| sample(frame).powi(2))
        .sum::<f64>()
        / frames.len() as f64
}

fn rms(frames: &[[f32; 2]]) -> f64 {
    (0.5 * (mean_square(frames, |frame| f64::from(frame[0]))
        + mean_square(frames, |frame| f64::from(frame[1]))))
    .sqrt()
}

fn peak(frames: &[[f32; 2]]) -> f32 {
    frames
        .iter()
        .flatten()
        .map(|sample| sample.abs())
        .fold(0.0, f32::max)
}

fn write_wav(path: &Path, frames: &[[f32; 2]]) {
    let pcm: Vec<i16> = frames
        .iter()
        .flatten()
        .map(|sample| (sample.clamp(-1.0, 1.0) * 32767.0) as i16)
        .collect();
    std::fs::write(path, ff_core::wav::pcm16_wav(&pcm, 2, SAMPLE_RATE))
        .expect("write freight audition WAV");
}

fn fade_windows(frames: &[[f32; 2]]) -> (f64, f64) {
    let early = &frames[..frame_count(0.020)];
    let late = &frames[frame_count(0.045)..frame_count(0.065)];
    (rms(early), rms(late))
}

fn audit_early_release(key: &str, full: &[[f32; 2]]) {
    // Choose a moment with audible material throughout the fade so a gap
    // already in the recording cannot pass the release assertions.
    let reference = |block: usize| fade_windows(&full[block * BLOCK..]);
    let strength = |block: usize| {
        let (early, late) = reference(block);
        early.min(late)
    };
    let release_block = (frame_count(2.5) / BLOCK..frame_count(4.5) / BLOCK)
        .max_by(|&left, &right| strength(left).total_cmp(&strength(right)))
        .expect("release candidate within the cue");
    let (early_ref, late_ref) = reference(release_block);
    assert!(
        early_ref.min(late_ref) > MIN_RMS,
        "no audible fade reference in {key}"
    );

    let mut audio = start_cue(key, 1.0);
    render_held(&mut audio, key, release_block);
    audio.release_cue_with(key, 70); // Freight handling's skip fade.
    assert!(!audio.cue_held(key));
    // Render continuously through the fade. Kira's channel disposal uses
    // wall time, while this mixer advances its gain in rendered samples.
    let tail = render(&mut audio, frame_count(0.2));
    let (early, late) = fade_windows(&tail);
    let (early_gain, late_gain) = (early / early_ref, late / late_ref);
    assert!(
        (0.55..1.05).contains(&early_gain) && late_gain < 0.55 * early_gain,
        "{key} release gain should fall from early to late, got {early_gain:.3} to {late_gain:.3}"
    );
    assert!(
        peak(&tail[frame_count(0.12)..]) < 1e-6,
        "{key} leaked after release"
    );
}

#[test]
fn render_freight_handling_auditions_when_requested() {
    let Some(out_dir) = std::env::var_os("FREIGHT_FATE_AUDIT_DIR") else {
        return;
    };
    let out_dir = std::path::PathBuf::from(out_dir).join("freight_handling");
    std::fs::create_dir_all(&out_dir).expect("create freight audit dir");

    for handling in FreightHandling::ALL {
        let key = handling.cue();
        let frame_limit = frame_count(handling.seconds());
        let blocks = frame_limit.div_ceil(BLOCK);
        let full = render_held(&mut start_cue(key, 1.0), key, blocks);
        let left = mean_square(&full, |frame| f64::from(frame[0])).sqrt();
        let right = mean_square(&full, |frame| f64::from(frame[1])).sqrt();
        let side = mean_square(&full, |[l, r]| f64::from(l - r) * 0.5).sqrt();
        assert!(
            left.min(right) > MIN_RMS && side > 0.02 * left.max(right),
            "{key} stereo RMS L {left:.5}, R {right:.5}, side {side:.5}"
        );
        let late = &full[frame_count(handling.seconds() - 2.0)..frame_limit];
        assert!(
            rms(late) > MIN_RMS,
            "{key} fell silent before its wait ended"
        );

        let half = render_held(&mut start_cue(key, 0.5), key, blocks);
        let gain = rms(&half) / rms(&full);
        assert!(
            (gain - 0.5).abs() < 0.02,
            "{key} half SFX gain was {gain:.3}"
        );
        let muted = render_held(&mut start_cue(key, 0.0), key, blocks);
        assert!(peak(&muted) < 1e-6, "{key} played at zero SFX volume");
        audit_early_release(key, &full);

        let stem = key
            .strip_prefix("poi/")
            .expect("freight key starts with poi/");
        write_wav(&out_dir.join(format!("{stem}.wav")), &full[..frame_limit]);
        println!(
            "{key}: {:.1} s, stereo RMS L {left:.5}, R {right:.5}, side {side:.5}",
            handling.seconds()
        );
    }
}
