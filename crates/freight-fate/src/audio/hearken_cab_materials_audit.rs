#[test]
fn render_cab_materials_when_requested() {
    use crate::audio::backend::AudioBackend;
    use ff_core::sim::turbo::TURBO_SPOOL_KEY;
    use hearken::audio::{GainCurve, PanLaw};

    let Some(out_dir) = std::env::var_os("FREIGHT_FATE_AUDIT_DIR") else {
        return;
    };
    let out_dir = std::path::PathBuf::from(out_dir).join("cab_materials");
    std::fs::create_dir_all(&out_dir).expect("create cab material audit directory");

    const RATE: u32 = 48_000;
    const BLOCK: usize = 2_432;
    let dt = BLOCK as f64 / f64::from(RATE);
    let mut day_pcm = Vec::new();
    for (room, name) in [
        (CabRoom::Day, "day_cab.wav"),
        (CabRoom::Sleeper, "sleeper.wav"),
    ] {
        let mut engine = HearkenBackend::with_backend(Box::new(
            KiraBackend::offline(RATE)
                .expect("open offline Kira")
                .with_gain_curve(GainCurve::Linear)
                .with_pan_law(PanLaw::Balance),
        ));
        engine.select_truck_engine("rig");
        // Keep the recordings and controls identical across takes.
        engine.powertrain.select(&mut engine.audio, room);
        engine.set_radio_voicing(Some(RadioVoicing {
            window: 0.0,
            cab_speakers: false,
        }));
        engine.engine_start(false);
        assert!(
            engine.running_bank.is_some(),
            "missing matched fleet engine recordings"
        );

        let mut pcm = Vec::with_capacity(220 * BLOCK * 2);
        let mut peak = 0.0_f32;
        for tick in 0..220 {
            let t = tick as f64 * dt;
            let pull = ((t - 2.0) / 2.0).clamp(0.0, 1.0);
            let window = ((t - 8.0) / 1.6).clamp(0.0, 1.0);
            engine.set_radio_voicing(Some(RadioVoicing {
                window,
                cab_speakers: false,
            }));
            engine.set_engine_rpm(650.0 + 700.0 * pull, 0.52 * pull);
            if pull > 0.0 {
                engine.start_loop(CH_TURBO, TURBO_SPOOL_KEY, 0.38 * pull, 250);
                engine.set_loop_rate(CH_TURBO, 0.85 + 0.25 * pull);
            }
            if tick == 100 {
                engine.start_loop(CH_WEATHER, "weather/rain_heavy", 0.56, 1200);
            }
            engine.set_road_noise(22.0 * ((t - 5.0) / 1.5).clamp(0.0, 1.0));
            engine.update(dt);
            for sample in engine
                .audio
                .render(BLOCK)
                .expect("render room audition")
                .into_iter()
                .flatten()
            {
                assert!(sample.is_finite());
                peak = peak.max(sample.abs());
                pcm.push((sample.clamp(-1.0, 1.0) * 32767.0) as i16);
            }
        }
        assert!(
            (0.001..1.0).contains(&peak),
            "{room:?}: unusable peak {peak}"
        );
        std::fs::write(out_dir.join(name), ff_core::wav::pcm16_wav(&pcm, 2, RATE))
            .expect("write room audition");
        if room == CabRoom::Day {
            day_pcm = pcm;
        } else {
            assert_eq!(pcm.len(), day_pcm.len());
            assert_ne!(pcm, day_pcm, "day and sleeper routed to the same room");
        }
    }

    std::fs::write(
        out_dir.join("listening_map.txt"),
        concat!(
            "Day cab and sleeper, matched fleet engine and levels\n",
            "0.0–2.0 s  Idle, glass shut\n",
            "2.0–4.0 s  Ramp to 1,350 RPM with turbo\n",
            "4.0–5.0 s  Steady pull, glass shut\n",
            "5.0–8.0 s  Road and rain build behind closed glass\n",
            "8.0–9.6 s  Window opens continuously\n",
            "9.6–11.1 s  Same sources, window open\n",
        ),
    )
    .expect("write room listening map");
}
