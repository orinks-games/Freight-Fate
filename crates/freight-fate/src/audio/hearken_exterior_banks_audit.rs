#[test]
fn render_exterior_banks_when_requested() {
    use crate::audio::diesel::{Bank, AUDITION_BANKS};
    use crate::audio::{Audio as _, AudioEngine};
    use ff_core::models::trucks::{build_truck_specs, NO_UPGRADES};
    use ff_core::sim::turbo::{TurboInput, TurboState, TURBO_FADE_MS, TURBO_SPOOL_KEY};
    use hearken::audio::{GainCurve, PanLaw};

    let Some(out_dir) = std::env::var_os("FREIGHT_FATE_AUDIT_DIR") else {
        return;
    };
    let out_dir = std::path::PathBuf::from(out_dir).join("exterior_banks");
    std::fs::create_dir_all(&out_dir).expect("create exterior banks audit directory");

    const RATE: u32 = 48_000;
    const BLOCK: usize = 2_432;
    let dt = BLOCK as f64 / f64::from(RATE);
    let start = |model, bank, view, crank| {
        let mut audio =
            AudioEngine::with_backend(Box::new(HearkenBackend::with_backend(Box::new(
                KiraBackend::offline(RATE)
                    .unwrap()
                    .with_gain_curve(GainCurve::Linear)
                    .with_pan_law(PanLaw::Balance),
            ))));
        audio.select_truck_engine(model);
        audio.set_radio_voicing(Some(RadioVoicing {
            window: 0.0,
            cab_speakers: false,
        }));
        audio.set_audio_view(view);
        audio.engine_start_with(crank);

        let engine = audio.hearken().unwrap();
        assert_eq!(engine.running_bank, Some(bank), "{model}");
        let live = engine.audio.live();
        for bus in [DIESEL_BAY_BUS, DIESEL_STACK_BUS] {
            assert!(
                live.iter().any(|sound| sound.bus == bus),
                "{model}: {bus:?}"
            );
        }
        audio
    };
    let write_wav = |name: &str, frames: &[[f32; 2]]| {
        assert!(
            frames.iter().flatten().all(|sample| sample.is_finite()),
            "{name}"
        );
        let pcm = frames
            .iter()
            .flatten()
            .map(|sample| (sample.clamp(-1.0, 1.0) * 32767.0) as i16)
            .collect::<Vec<_>>();
        std::fs::write(
            out_dir.join(format!("{name}.wav")),
            ff_core::wav::pcm16_wav(&pcm, 2, RATE),
        )
        .expect("write exterior banks audit WAV");
    };

    for (name, model, bank) in AUDITION_BANKS {
        for (label, view) in [("hood", AudioView::Hood), ("chase", AudioView::Chase)] {
            let mut audio = start(model, bank, view, true);
            let (frames, _) = capture_automatic_launch(&mut audio, model, BLOCK, dt, true);
            write_wav(&format!("{name}_{label}"), &frames);
        }
    }

    const MODEL: &str = "interstate_condo";
    const RPM: f64 = 1_350.0;
    const LOAD: f64 = 0.62;
    let mut audio = start(MODEL, Bank::Touring, AudioView::Driver, false);
    let specs = build_truck_specs(MODEL, &NO_UPGRADES);
    let mut turbo = TurboState::default();
    let mut render_steady = |audio: &mut AudioEngine, seconds: usize| {
        let frames = RATE as usize * seconds;
        let mut samples = Vec::with_capacity(frames);
        for offset in (0..frames).step_by(BLOCK) {
            let count = BLOCK.min(frames - offset);
            let dt = count as f64 / f64::from(RATE);
            audio.update(dt);
            audio.set_engine_rpm_with(RPM, LOAD);
            let boost = turbo.step(TurboInput {
                engine_on: true,
                rpm: RPM,
                idle_rpm: specs.idle_rpm,
                max_rpm: specs.max_rpm,
                throttle: LOAD,
                hold_throttle: 0.20,
                shifting: false,
                clutch_out: false,
                turbo_level: specs.turbo_level,
                window_open: 0.0,
                dt,
            });
            if boost.spool_level > 0.0 {
                audio.start_loop_with(CH_TURBO, TURBO_SPOOL_KEY, boost.spool_level, TURBO_FADE_MS);
                audio.set_loop_rate(CH_TURBO, boost.spool_rate);
            }
            samples.extend(audio.hearken_mut().unwrap().audio.render(count).unwrap());
        }
        assert_eq!(samples.len(), frames);
        samples
    };
    let bank_handles = |audio: &AudioEngine| {
        let engine = audio.hearken().unwrap();
        engine
            .engine_bands
            .iter()
            .map(|band| {
                assert!(engine.audio.is_playing(band.sound));
                band.sound
            })
            .collect::<Vec<_>>()
    };
    // Start the recording after the resume fade and turbo have settled.
    render_steady(&mut audio, 2);
    let handles = bank_handles(&audio);
    let mut samples = Vec::with_capacity(RATE as usize * 20);
    for view in [
        AudioView::Driver,
        AudioView::Hood,
        AudioView::Chase,
        AudioView::Driver,
    ] {
        audio.set_audio_view(view);
        samples.extend(render_steady(&mut audio, 5));
        assert_eq!(bank_handles(&audio), handles, "{view:?}");
    }
    write_wav("live_views", &samples);
}
