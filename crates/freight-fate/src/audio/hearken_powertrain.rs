//! Tone inside the cab. These inserts use Hearken's filters and a short,
//! restrained cab-room response; the radio keeps its own speaker delay.
//! Gain, pitch and ducking still follow the existing engine controls.

use hearken::audio::{Audio, Bus, CabSpeakers, CabSpeakersParams, CabTone, Insert, Reflection};

use super::backend::Category;
use super::hearken_backend::{bus_of, BandRole};

pub(super) const SPOOL_BUS: Bus = Bus("turbo_spool");
pub(super) const RELEASE_BUS: Bus = Bus("turbo_release");
pub(super) const EXTERIOR_BUS: Bus = Bus("cab_exterior");
pub(super) const DIESEL_BUS: Bus = Bus("cab_diesel_bank");
const PULL_BUS: Bus = Bus("engine_pull");

pub(super) fn engine_bus(role: BandRole) -> Bus {
    if role == BandRole::Pull {
        PULL_BUS
    } else {
        bus_of(Category::Engine)
    }
}

pub(super) struct Powertrain {
    engine: CabSpeakers,
    diesel: CabSpeakers,
    pull: CabSpeakers,
    spool: CabSpeakers,
    release: CabSpeakers,
    exterior: CabSpeakers,
}

fn tone(high_shelf_hz: f32, high_shelf_db: f32, makeup_db: f32) -> CabTone {
    CabTone {
        low_shelf_hz: 160.0,
        low_shelf_db: 0.0,
        high_shelf_hz,
        high_shelf_db,
        makeup_db,
    }
}

fn insert(audio: &mut Audio, bus: Bus, params: CabSpeakersParams) -> CabSpeakers {
    let handle = CabSpeakers::new(params);
    audio.set_bus_insert(bus, Some(Insert::CabSpeakers(handle.clone())));
    handle
}

/// A short, dry truck-cab response: the direct recording stays dominant while
/// the glass, dash and bunk add a few measurable early arrivals. This is
/// intentionally shared only by the powertrain/exterior buses below; UI,
/// speech, sirens and traffic keep their direction-critical direct image.
fn cab_room() -> CabSpeakersParams {
    CabSpeakersParams {
        width: 1.0,
        far_db: 0.0,
        far_delay_ms: 0.0,
        reflections_left: vec![
            Reflection {
                ms: 1.8,
                gain: 0.13,
            },
            Reflection {
                ms: 4.7,
                gain: -0.09,
            },
            Reflection {
                ms: 8.1,
                gain: 0.06,
            },
        ],
        reflections_right: vec![
            Reflection {
                ms: 2.6,
                gain: 0.12,
            },
            Reflection {
                ms: 5.9,
                gain: -0.08,
            },
            Reflection {
                ms: 11.5,
                gain: 0.05,
            },
        ],
        tail_start_ms: 8.0,
        tail_rt60_s: 0.14,
        tail_lowpass_hz: 3_300.0,
        room_wet: 0.095,
        ..CabSpeakersParams::default()
    }
}

impl Powertrain {
    pub(super) fn new(audio: &mut Audio) -> Self {
        let direct = cab_room();
        // The Mack recordings are already in-cab cuts, so keep the closed
        // window warm without double-muffling the firing-order pitch cues.
        let engine = insert(
            audio,
            bus_of(Category::Engine),
            CabSpeakersParams {
                highpass_hz: 20.0,
                lowpass_hz: 7500.0,
                mid_db: 0.0,
                sealed: CabTone {
                    low_shelf_hz: 150.0,
                    low_shelf_db: 0.5,
                    high_shelf_hz: 1800.0,
                    high_shelf_db: -3.5,
                    makeup_db: 0.0,
                },
                open: CabTone {
                    low_shelf_hz: 150.0,
                    low_shelf_db: 0.0,
                    high_shelf_hz: 3600.0,
                    high_shelf_db: 0.0,
                    makeup_db: 1.0,
                },
                ..direct.clone()
            },
        );
        let diesel = insert(
            audio,
            DIESEL_BUS,
            CabSpeakersParams {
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
            },
        );
        // Keep modest low-end weight in pull recordings without masking the
        // rising pitch harmonics that manual drivers shift by.
        let pull = insert(
            audio,
            PULL_BUS,
            CabSpeakersParams {
                highpass_hz: 20.0,
                lowpass_hz: 7500.0,
                mid_hz: 120.0,
                mid_db: 1.5,
                mid_q: 0.85,
                sealed: CabTone {
                    low_shelf_hz: 150.0,
                    low_shelf_db: 1.0,
                    high_shelf_hz: 1800.0,
                    high_shelf_db: -3.0,
                    makeup_db: 0.0,
                },
                open: CabTone {
                    low_shelf_hz: 150.0,
                    low_shelf_db: 0.5,
                    high_shelf_hz: 3600.0,
                    high_shelf_db: 0.5,
                    makeup_db: 1.0,
                },
                ..direct.clone()
            },
        );

        // Keep the rising compressor note audible inside the engine bed behind
        // closed glass without the old +4 dB spike; opening the window brings
        // the whistle and hiss forward naturally.
        let spool = insert(
            audio,
            SPOOL_BUS,
            CabSpeakersParams {
                highpass_hz: 330.0,
                lowpass_hz: 8500.0,
                mid_hz: 1240.0,
                mid_db: 2.0,
                mid_q: 1.5,
                sealed: tone(1950.0, -11.0, 0.0),
                open: tone(3600.0, -1.5, -1.5),
                ..direct.clone()
            },
        );
        // Pressure escaping under the hood has a softer attack in the
        // driver's seat. It does not get the compressor's midrange lift.
        let release = insert(
            audio,
            RELEASE_BUS,
            CabSpeakersParams {
                highpass_hz: 250.0,
                lowpass_hz: 7200.0,
                mid_db: 0.0,
                sealed: tone(1500.0, -14.0, -13.0),
                open: tone(3200.0, -3.0, -1.5),
                ..direct.clone()
            },
        );
        // Muffle exterior weather, tire/road, and highway traffic beds behind
        // the closed cab glass, opening cleanly as the driver window lowers.
        let exterior = insert(
            audio,
            EXTERIOR_BUS,
            CabSpeakersParams {
                highpass_hz: 30.0,
                lowpass_hz: 6500.0,
                mid_db: 0.0,
                sealed: tone(900.0, -11.0, -4.0),
                open: tone(4500.0, 0.0, 0.0),
                ..direct
            },
        );
        Self {
            engine,
            diesel,
            pull,
            spool,
            release,
            exterior,
        }
    }

    pub(super) fn set_window(&self, glass: f32, ramp_ms: u32) {
        self.engine.set_window(glass, ramp_ms);
        self.diesel.set_window(glass, ramp_ms);
        self.pull.set_window(glass, ramp_ms);
        self.spool.set_window(glass, ramp_ms);
        self.release.set_window(glass, ramp_ms);
        self.exterior.set_window(glass, ramp_ms);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cab_room_keeps_reflections_short_and_restrained() {
        let params = cab_room();
        assert_eq!(params.reflections_left.len(), 3);
        assert_eq!(params.reflections_right.len(), 3);
        assert!(params
            .reflections_left
            .iter()
            .chain(&params.reflections_right)
            .all(|reflection| reflection.ms <= 12.0));
        assert!((0.08..=0.12).contains(&params.room_wet));
        assert!((0.13..=0.15).contains(&params.tail_rt60_s));
        assert_eq!(params.tail_lowpass_hz, 3_300.0);
    }

    #[test]
    fn cab_room_impulse_has_bounded_early_stereo_arrivals() {
        let mut impulse = vec![[0.0f32; 2]; 48_000 / 5];
        impulse[0] = [1.0, 1.0];
        CabSpeakers::new(cab_room())
            .processor()
            .process(&mut impulse, 48_000.0);
        let early_asymmetry: f32 = impulse[70..140]
            .iter()
            .map(|frame| (frame[0] - frame[1]).powi(2))
            .sum();
        let direct_energy: f32 = impulse[..70]
            .iter()
            .map(|frame| frame[0].powi(2) + frame[1].powi(2))
            .sum();
        let late_energy: f32 = impulse[2_000..]
            .iter()
            .map(|frame| frame[0].powi(2) + frame[1].powi(2))
            .sum();
        assert!(
            early_asymmetry > 1e-8,
            "the early room taps were not audible"
        );
        assert!(
            late_energy < direct_energy,
            "room tail exceeded the direct image"
        );
    }

    #[test]
    fn weather_transition_keeps_progress_across_same_key_and_repeated_stop() {
        let rain = "probe/weather_rain";
        let ice = "probe/weather_ice";
        register_generated_sound(rain, probe_tone(700.0), "wav");
        register_generated_sound(ice, probe_tone(900.0), "wav");
        let mut engine =
            HearkenBackend::with_backend(Box::new(KiraBackend::offline(48_000).unwrap()));
        engine.start_loop(CH_WEATHER, rain, 0.4, 0);
        engine.advance_weather_transitions(1.3);
        assert!(!engine.weather_transitions.contains_key(&CH_WEATHER));
        engine.start_loop(CH_WEATHER, ice, 0.5, 1000);
        engine.advance_weather_transitions(0.25);
        let elapsed = engine.weather_transitions[&CH_WEATHER].elapsed;
        engine.start_loop(CH_WEATHER, ice, 0.45, 1000);
        assert_eq!(engine.weather_transitions[&CH_WEATHER].elapsed, elapsed);
        engine.advance_weather_transitions(1.0);
        assert!(!engine.weather_transitions.contains_key(&CH_WEATHER));

        engine.start_loop(CH_WEATHER, rain, 0.4, 0);
        engine.advance_weather_transitions(1.3);
        engine.start_loop(CH_WEATHER, ice, 0.5, 1000);
        engine.stop_loop(CH_WEATHER, 900);
        let stop_elapsed = engine.weather_transitions[&CH_WEATHER].elapsed;
        engine.stop_loop(CH_WEATHER, 900);
        assert_eq!(
            engine.weather_transitions[&CH_WEATHER].elapsed,
            stop_elapsed
        );
        unregister_generated_sound(rain);
        unregister_generated_sound(ice);
    }
    use crate::audio::hearken_backend::{loop_bus, one_shot_bus};
    use crate::audio::{
        HearkenBackend, RadioVoicing, CH_BRIDGE_DECK, CH_HORN, CH_RAIN_GLASS, CH_ROAD,
        CH_ROAD_SONG, CH_TRAFFIC_BED, CH_TURBO, CH_WEATHER, CH_WEATHER_B,
    };
    use ff_core::assets_pack::{register_generated_sound, unregister_generated_sound};
    use ff_core::sim::turbo::TURBO_BLOWOFF_KEY;
    use hearken::audio::{KiraBackend, RecordingBackend};

    fn response(filter: &CabSpeakers, hz: f32) -> f32 {
        // Let both the filters and any control ramp settle, then measure
        // whole periods at 48 kHz. A centred tone must stay centred.
        let mut samples: Vec<_> = (0..14400)
            .map(|i| {
                let phase = std::f32::consts::TAU * hz * i as f32 / 48000.0;
                [phase.sin() * 0.1; 2]
            })
            .collect();
        filter.processor().process(&mut samples, 48000.0);
        let tail = &samples[9600..];
        // The direct source stays centered, while the tiny cab reflections
        // add bounded side energy. Do not require bit-identical channels: the
        // unequal left/right tap times are the room cue being tested.
        let max_imbalance = tail.iter().map(|s| (s[0] - s[1]).abs()).fold(0.0, f32::max);
        let left = tail.iter().map(|s| s[0] * s[0]).sum::<f32>();
        let right = tail.iter().map(|s| s[1] * s[1]).sum::<f32>();
        assert!(
            max_imbalance < 0.025,
            "room image too wide: {max_imbalance}"
        );
        assert!(
            (0.75..=1.33).contains(&(left / right)),
            "unbalanced room image"
        );
        let power = tail.iter().map(|s| s[0] * s[0]).sum::<f32>() / tail.len() as f32;
        10.0 * (power / 0.005).log10()
    }

    fn probe_tone(hz: f32) -> Vec<u8> {
        let pcm: Vec<_> = (0..4800)
            .map(|i| ((std::f32::consts::TAU * hz * i as f32 / 48000.0).sin() * 5000.0) as i16)
            .collect();
        ff_core::wav::pcm16_wav(&pcm, 1, 48000)
    }

    #[test]
    fn cab_glass_tames_air_without_burying_the_whistle() {
        let (backend, _) = RecordingBackend::new();
        let mut engine = HearkenBackend::with_backend(Box::new(backend));
        let mut last_hiss = f32::NEG_INFINITY;
        for window in [0.0, 0.5, 1.0] {
            engine.set_radio_voicing(Some(RadioVoicing {
                cab_speakers: false,
                window,
            }));
            let p = &engine.powertrain;
            assert_eq!(p.engine.window(), window as f32);
            assert_eq!(p.pull.window(), window as f32);
            assert_eq!(p.spool.window(), window as f32);
            assert_eq!(p.release.window(), window as f32);
            assert_eq!(p.exterior.window(), window as f32);
            assert_eq!(engine.radio_cab().amount(), 0.0);
            let hiss = response(&p.spool, 5500.0);
            let note = response(&p.spool, 1200.0);
            assert!(hiss > last_hiss, "{window}: {hiss}");
            assert!((-1.0..4.0).contains(&note), "{window}: {note}");
            if window == 0.0 {
                assert!(hiss < -9.0, "{hiss}");
                assert!(response(&p.release, 1000.0) < -3.0);
                assert!(response(&p.release, 5500.0) < -12.0);
            } else if window == 1.0 {
                assert!(hiss > -6.0, "{hiss}");
                assert!(response(&p.release, 1000.0) > -3.0);
            }
            last_hiss = hiss;
        }
    }

    #[test]
    fn engine_and_pull_bands_are_muffled_with_window_up_and_open_with_window_down() {
        let (backend, _) = RecordingBackend::new();
        let mut engine = HearkenBackend::with_backend(Box::new(backend));
        assert_eq!(engine_bus(BandRole::Pull), PULL_BUS);
        for other in [BandRole::Solo, BandRole::Coast] {
            assert_eq!(engine_bus(other), bus_of(Category::Engine));
        }

        let mut last_engine_high = f32::NEG_INFINITY;
        let mut last_pull_high = f32::NEG_INFINITY;
        for window in [0.0, 0.5, 1.0] {
            engine.set_radio_voicing(Some(RadioVoicing {
                cab_speakers: false,
                window,
            }));
            let p = &engine.powertrain;
            let engine_low = response(&p.engine, 100.0);
            let pull_low = response(&p.pull, 100.0);
            assert!(
                pull_low > engine_low + 1.0,
                "pull bands keep extra low-end body at window {window}: {pull_low} vs {engine_low}"
            );
            let engine_high = response(&p.engine, 4000.0);
            let pull_high = response(&p.pull, 4000.0);
            assert!(
                engine_high > last_engine_high,
                "{window}: {engine_high} <= {last_engine_high}"
            );
            assert!(
                pull_high > last_pull_high,
                "{window}: {pull_high} <= {last_pull_high}"
            );
            if window == 0.0 {
                assert!(engine_high < -2.5, "sealed engine 4 kHz: {engine_high}");
                assert!(pull_high < -2.0, "sealed pull 4 kHz: {pull_high}");
            } else if window == 1.0 {
                assert!(engine_high > -0.5, "open engine 4 kHz: {engine_high}");
                assert!(pull_high > 0.0, "open pull 4 kHz: {pull_high}");
            }
            last_engine_high = engine_high;
            last_pull_high = pull_high;
        }
    }

    #[test]
    fn closed_window_occludes_exterior_buses_and_keeps_rain_on_glass_clear() {
        let (backend, _) = RecordingBackend::new();
        let mut engine = HearkenBackend::with_backend(Box::new(backend));
        for ch in [
            CH_WEATHER,
            CH_WEATHER_B,
            CH_ROAD,
            CH_ROAD_SONG,
            CH_BRIDGE_DECK,
            CH_TRAFFIC_BED,
        ] {
            assert_eq!(loop_bus(ch), EXTERIOR_BUS);
        }
        assert_eq!(loop_bus(CH_HORN), bus_of(Category::Sfx));
        assert_eq!(loop_bus(CH_RAIN_GLASS), bus_of(Category::Weather));
        assert_eq!(
            one_shot_bus("weather/thunder", Category::Weather),
            EXTERIOR_BUS
        );
        assert_eq!(
            one_shot_bus("traffic/car_pass", Category::Sfx),
            EXTERIOR_BUS
        );
        assert_eq!(
            one_shot_bus("vehicle/horn", Category::Sfx),
            bus_of(Category::Sfx)
        );
        assert_eq!(
            one_shot_bus("vehicle/seam_steer_01", Category::Road),
            EXTERIOR_BUS
        );
        assert_eq!(
            one_shot_bus("vehicle/seam_drive_01", Category::Road),
            EXTERIOR_BUS
        );
        assert_eq!(
            one_shot_bus("vehicle/bridge_joint_01", Category::Road),
            EXTERIOR_BUS
        );
        assert_eq!(
            one_shot_bus("cab/wiper_wet_cycle", Category::Sfx),
            bus_of(Category::Sfx)
        );

        let mut last_high = f32::NEG_INFINITY;
        for window in [0.0, 0.5, 1.0] {
            engine.set_radio_voicing(Some(RadioVoicing {
                cab_speakers: false,
                window,
            }));
            let high = response(&engine.powertrain.exterior, 3500.0);
            assert!(high > last_high, "{window}: {high} <= {last_high}");
            if window == 0.0 {
                assert!(high < -13.0, "sealed exterior 3.5 kHz: {high}");
            } else if window == 1.0 {
                assert!(high > -3.0, "open exterior 3.5 kHz: {high}");
            }
            last_high = high;
        }
        // Leaving a drive with the window down must reset cab-glass filters so
        // title-screen sound lessons play consistently between drives.
        engine.set_radio_voicing(None);
        let p = &engine.powertrain;
        assert_eq!(p.engine.window(), 0.0);
        assert_eq!(p.pull.window(), 0.0);
        assert_eq!(p.spool.window(), 0.0);
        assert_eq!(p.release.window(), 0.0);
        assert_eq!(p.exterior.window(), 0.0);
    }

    #[test]
    fn moving_glass_changes_live_exterior_and_engine_without_restarting_them() {
        let key = "probe/cab_glass_live";
        register_generated_sound(key, probe_tone(4000.0), "wav");
        let mut engine =
            HearkenBackend::with_backend(Box::new(KiraBackend::offline(48000).unwrap()));
        engine.start_loop(CH_WEATHER, key, 0.5, 0);
        unregister_generated_sound(key);
        let sound = engine.loops[&CH_WEATHER].sound;
        let mut listen = |window| {
            engine.set_radio_voicing(Some(RadioVoicing {
                window,
                cab_speakers: false,
            }));
            let frames = engine.audio.render(12288).unwrap();
            assert_eq!(engine.loops[&CH_WEATHER].sound, sound);
            frames[8192..].iter().map(|s| s[0].powi(2)).sum::<f32>()
        };
        let closed = listen(0.0);
        let open = listen(1.0);
        let shut = listen(0.0);
        assert!(closed > 0.00001 && open > 10.0 * closed, "{closed} {open}");
        assert!((shut / closed - 1.0).abs() < 0.05);

        // Verify live engine bus filtering responds to window movement too.
        engine.stop_loop(CH_WEATHER, 0);
        let engine_key = "probe/engine_glass_live";
        register_generated_sound(engine_key, probe_tone(4000.0), "wav");
        let engine_sound = engine
            .start_engine_loop_on(engine_key, bus_of(Category::Engine))
            .expect("engine probe starts");
        unregister_generated_sound(engine_key);
        engine.audio.set_volume(engine_sound, 0.5);
        let mut listen_engine = |window| {
            engine.set_radio_voicing(Some(RadioVoicing {
                window,
                cab_speakers: false,
            }));
            let frames = engine.audio.render(12288).unwrap();
            assert!(engine.audio.is_playing(engine_sound));
            frames[8192..].iter().map(|s| s[0].powi(2)).sum::<f32>()
        };
        let eng_closed = listen_engine(0.0);
        let eng_open = listen_engine(1.0);
        let eng_shut = listen_engine(0.0);
        assert!(
            eng_closed > 0.00001 && eng_open > 2.0 * eng_closed,
            "{eng_closed} {eng_open}"
        );
        assert!((eng_shut / eng_closed - 1.0).abs() < 0.05);
    }

    #[test]
    fn moving_glass_changes_the_live_spool_without_restarting_it() {
        let key = "probe/turbo_glass";
        register_generated_sound(key, probe_tone(5000.0), "wav");
        let mut engine =
            HearkenBackend::with_backend(Box::new(KiraBackend::offline(48000).unwrap()));
        engine.start_loop(CH_TURBO, key, 0.5, 0);
        unregister_generated_sound(key);
        let sound = engine.loops[&CH_TURBO].sound;
        let mut listen = |window, cab_speakers| {
            engine.set_radio_voicing(Some(RadioVoicing {
                window,
                cab_speakers,
            }));
            let frames = engine.audio.render(12288).unwrap();
            assert_eq!(engine.loops[&CH_TURBO].sound, sound);
            frames[8192..].iter().map(|s| s[0].powi(2)).sum::<f32>()
        };
        let closed = listen(0.0, true);
        let open = listen(1.0, false);
        let shut = listen(0.0, false);
        assert!(closed > 0.0001 && open > 4.0 * closed, "{closed} {open}");
        assert!((shut / closed - 1.0).abs() < 0.05);
        assert_eq!(
            one_shot_bus(TURBO_BLOWOFF_KEY, Category::Engine),
            RELEASE_BUS
        );
        assert_eq!(
            one_shot_bus("engine/start", Category::Engine),
            bus_of(Category::Engine)
        );
    }

    #[test]
    fn horn_stays_unmuffled_with_window_up() {
        use ff_core::audio_loops::SustainLoopSpec;

        let key = "probe/horn_unmuffled";
        register_generated_sound(key, probe_tone(2500.0), "wav");
        let mut engine =
            HearkenBackend::with_backend(Box::new(KiraBackend::offline(48000).unwrap()));
        let spec = SustainLoopSpec::seconds(0.01, 0.08);
        engine.start_sustain_loop(CH_HORN, key, spec, 0.5);
        unregister_generated_sound(key);
        let sound = engine.loops[&CH_HORN].sound;
        let mut listen = |window| {
            engine.set_radio_voicing(Some(RadioVoicing {
                window,
                cab_speakers: false,
            }));
            let frames = engine.audio.render(12288).unwrap();
            assert_eq!(engine.loops[&CH_HORN].sound, sound);
            frames[8192..].iter().map(|s| s[0].powi(2)).sum::<f32>()
        };
        let closed = listen(0.0);
        let open = listen(1.0);
        assert!(closed > 0.00001, "{closed}");
        assert!((open / closed - 1.0).abs() < 0.05, "{closed} {open}");
    }

    #[test]
    fn road_seams_follow_cab_glass_with_road_bed() {
        let key = "vehicle/seam_steer_glass_probe";
        let render_at = |window| {
            register_generated_sound(key, probe_tone(2500.0), "wav");
            let mut engine =
                HearkenBackend::with_backend(Box::new(KiraBackend::offline(48000).unwrap()));
            engine.set_radio_voicing(Some(RadioVoicing {
                window,
                cab_speakers: false,
            }));
            engine.play(key, 0.5, 0.0);
            unregister_generated_sound(key);
            let frames = engine.audio.render(4800).unwrap();
            frames[512..].iter().map(|s| s[0].powi(2)).sum::<f32>()
        };
        let closed = render_at(0.0);
        let open = render_at(1.0);
        assert!(closed > 0.00001 && open > 8.0 * closed, "{closed} {open}");
    }

    mod audit {
        include!("hearken_powertrain_audit.rs");
        include!("hearken_wildlife_audit.rs");
    }
}
