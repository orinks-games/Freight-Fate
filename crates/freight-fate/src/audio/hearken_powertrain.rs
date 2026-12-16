//! Tone inside the cab. These inserts use Hearken's filters without the
//! radio's speaker delay or room effect. Gain, pitch and ducking still
//! follow the existing engine controls.

use hearken::audio::{Audio, Bus, CabSpeakers, CabSpeakersParams, CabTone, Insert};

use super::backend::Category;
use super::hearken_backend::{bus_of, BandRole};
use super::SHIFT_LOAD_CAP;

pub(super) const SPOOL_BUS: Bus = Bus("turbo_spool");
pub(super) const RELEASE_BUS: Bus = Bus("turbo_release");
const PULL_BUS: Bus = Bus("engine_pull");

pub(super) fn engine_bus(role: BandRole) -> Bus {
    if role == BandRole::Pull {
        PULL_BUS
    } else {
        bus_of(Category::Engine)
    }
}

pub(super) struct Powertrain {
    pull: CabSpeakers,
    spool: CabSpeakers,
    release: CabSpeakers,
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
        // Bring out the low firing pulses in the pull recordings. Leave
        // the coast, starter, idle and separate rear axle whine alone.
        let body = CabTone {
            low_shelf_db: 1.5,
            ..tone(4000.0, 0.0, 0.0)
        };
        let pull = insert(
            audio,
            PULL_BUS,
            CabSpeakersParams {
                highpass_hz: 20.0,
                lowpass_hz: 20_000.0,
                mid_hz: 96.0,
                mid_db: 3.5,
                mid_q: 0.88,
                sealed: body,
                open: body,
                ..direct.clone()
            },
        );
        pull.set_amount(0.0, 0);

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
                ..direct
            },
        );
        Self {
            pull,
            spool,
            release,
        }
    }

    pub(super) fn set_window(&self, glass: f32, ramp_ms: u32) {
        self.spool.set_window(glass, ramp_ms);
        self.release.set_window(glass, ramp_ms);
    }

    pub(super) fn set_load(&self, throttle: f64) {
        // At light throttle the engine is already on the pull ladder.
        // Save the full bass lift for hauling hard.
        const FULL_PULL: f64 = 0.95;
        let amount = ((throttle - SHIFT_LOAD_CAP) / (FULL_PULL - SHIFT_LOAD_CAP)).clamp(0.0, 1.0);
        self.pull.set_amount(amount as f32, 80);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::hearken_backend::one_shot_bus;
    use crate::audio::{HearkenBackend, RadioVoicing, CH_TURBO};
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
            assert_eq!(p.spool.window(), window as f32);
            assert_eq!(p.release.window(), window as f32);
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
    fn pulling_hard_adds_low_end_only_to_pull_bands() {
        let (backend, _) = RecordingBackend::new();
        let engine = HearkenBackend::with_backend(Box::new(backend));
        let p = &engine.powertrain;
        assert_eq!(engine_bus(BandRole::Pull), PULL_BUS);
        for other in [BandRole::Solo, BandRole::Coast] {
            assert_eq!(engine_bus(other), bus_of(Category::Engine));
        }
        p.set_load(0.15);
        assert!(response(&p.pull, 100.0).abs() < 0.05);
        p.set_load(SHIFT_LOAD_CAP);
        assert_eq!(p.pull.amount(), 0.0);
        p.set_load(0.75);
        let partial = response(&p.pull, 100.0);
        p.set_load(1.0);
        let pull = response(&p.pull, 100.0);
        assert!(partial > 0.5 && partial < pull, "{partial}, {pull}");
        assert!((2.0..6.0).contains(&pull), "{pull}");
        assert!(response(&p.pull, 1400.0).abs() < 0.25);
        p.set_load(0.0);
        assert_eq!(p.pull.amount(), 0.0);
    }

    #[test]
    fn moving_glass_changes_the_live_spool_without_restarting_it() {
        let key = "probe/turbo_glass";
        let pcm: Vec<_> = (0..4800)
            .map(|i| ((std::f32::consts::TAU * 5000.0 * i as f32 / 48000.0).sin() * 5000.0) as i16)
            .collect();
        register_generated_sound(key, ff_core::wav::pcm16_wav(&pcm, 1, 48000), "wav");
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
}
