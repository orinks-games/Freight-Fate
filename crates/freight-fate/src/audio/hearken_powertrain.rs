//! Tone inside the cab. These inserts use Hearken's filters without the
//! radio's speaker delay or room effect. Gain, pitch and ducking still
//! follow the existing engine controls.

use hearken::audio::{Audio, Bus, CabSpeakers, CabSpeakersParams, CabTone, Insert};

use super::backend::Category;
use super::hearken_backend::{bus_of, BandRole};

pub(super) const SPOOL_BUS: Bus = Bus("turbo_spool");
pub(super) const RELEASE_BUS: Bus = Bus("turbo_release");
pub(super) const EXTERIOR_BUS: Bus = Bus("cab_exterior");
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

impl Powertrain {
    pub(super) fn new(audio: &mut Audio) -> Self {
        let direct = CabSpeakersParams {
            width: 1.0,
            far_db: 0.0,
            far_delay_ms: 0.0,
            room_wet: 0.0,
            reflections_left: Vec::new(),
            reflections_right: Vec::new(),
            ..CabSpeakersParams::default()
        };
        // Seat the engine behind the firewall and closed glass: trim upper
        // mechanical clatter with the window up and open it up as the glass
        // lowers.
        let engine = insert(
            audio,
            bus_of(Category::Engine),
            CabSpeakersParams {
                highpass_hz: 20.0,
                lowpass_hz: 7500.0,
                mid_db: 0.0,
                sealed: CabTone {
                    low_shelf_hz: 150.0,
                    low_shelf_db: 1.5,
                    high_shelf_hz: 1200.0,
                    high_shelf_db: -8.5,
                    makeup_db: -1.5,
                },
                open: CabTone {
                    low_shelf_hz: 150.0,
                    low_shelf_db: 0.0,
                    high_shelf_hz: 3200.0,
                    high_shelf_db: -1.0,
                    makeup_db: 0.0,
                },
                ..direct.clone()
            },
        );
        // Bring out the low firing pulses in the pull recordings while keeping
        // the same cab-glass rolloff active at every throttle level.
        let pull = insert(
            audio,
            PULL_BUS,
            CabSpeakersParams {
                highpass_hz: 20.0,
                lowpass_hz: 7500.0,
                mid_hz: 96.0,
                mid_db: 3.0,
                mid_q: 0.88,
                sealed: CabTone {
                    low_shelf_hz: 150.0,
                    low_shelf_db: 2.0,
                    high_shelf_hz: 1200.0,
                    high_shelf_db: -8.5,
                    makeup_db: -1.5,
                },
                open: CabTone {
                    low_shelf_hz: 150.0,
                    low_shelf_db: 1.0,
                    high_shelf_hz: 3200.0,
                    high_shelf_db: -1.0,
                    makeup_db: 0.0,
                },
                ..direct.clone()
            },
        );

        // Let the rising compressor note through the glass. Opening it
        // admits the hiss around the note without restarting the loop.
        let spool = insert(
            audio,
            SPOOL_BUS,
            CabSpeakersParams {
                highpass_hz: 330.0,
                lowpass_hz: 8500.0,
                mid_hz: 1240.0,
                mid_db: 4.0,
                mid_q: 2.1,
                sealed: tone(1950.0, -12.0, 0.0),
                open: tone(3600.0, -1.5, -2.0),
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
                sealed: tone(1850.0, -11.0, -3.0),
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
            pull,
            spool,
            release,
            exterior,
        }
    }

    pub(super) fn set_window(&self, glass: f32, ramp_ms: u32) {
        self.engine.set_window(glass, ramp_ms);
        self.pull.set_window(glass, ramp_ms);
        self.spool.set_window(glass, ramp_ms);
        self.release.set_window(glass, ramp_ms);
        self.exterior.set_window(glass, ramp_ms);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert!(tail.iter().all(|s| s[0] == s[1]));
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
            assert!((-1.0..5.0).contains(&note), "{window}: {note}");
            if window == 0.0 {
                assert!(hiss < -10.0, "{hiss}");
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
                pull_low > engine_low + 2.0,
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
                assert!(engine_high < -8.0, "sealed engine 4 kHz: {engine_high}");
                assert!(pull_high < -8.0, "sealed pull 4 kHz: {pull_high}");
            } else if window == 1.0 {
                assert!(engine_high > -3.0, "open engine 4 kHz: {engine_high}");
                assert!(pull_high > -3.0, "open pull 4 kHz: {pull_high}");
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
            eng_closed > 0.00001 && eng_open > 3.0 * eng_closed,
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
}
