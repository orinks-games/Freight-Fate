#[test]
fn render_parked_location_beds_when_requested() {
    use crate::audio::{Audio as _, AudioEngine, CH_AMBIENT};
    use hearken::audio::{GainCurve, PanLaw};

    let Some(dir) = std::env::var_os("FREIGHT_FATE_AUDIT_DIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir).join("parked_location_beds");
    std::fs::create_dir_all(&dir).expect("create location bed audit directory");
    const RATE: u32 = 48_000;
    const BLOCK: usize = 2_432;
    let dt = BLOCK as f64 / f64::from(RATE);

    for (file, key) in [
        ("truck_stop.wav", "ambient/truck_stop"),
        ("rest_stop_night.wav", "poi/rest_stop_night"),
        ("warehouse.wav", "ambient/warehouse"),
        ("weigh_station_lane.wav", "poi/weigh_station_lane"),
        ("facility_gate.wav", "poi/facility_gate"),
    ] {
        let engine = HearkenBackend::with_backend(Box::new(
            KiraBackend::offline(RATE)
                .expect("open offline Kira")
                .with_gain_curve(GainCurve::Linear)
                .with_pan_law(PanLaw::Balance),
        ));
        let mut audio = AudioEngine::with_backend(Box::new(engine));
        audio.select_truck_engine("rig");
        let glass = |audio: &mut AudioEngine, window| {
            audio.set_radio_voicing(Some(RadioVoicing {
                window,
                cab_speakers: false,
            }));
        };
        glass(&mut audio, 0.0);
        audio.set_ambient(Some(key));
        let voice = |audio: &AudioEngine| {
            audio
                .hearken()
                .unwrap()
                .loops
                .get(&CH_AMBIENT)
                .map(|entry| entry.sound)
        };
        let initial = voice(&audio).unwrap_or_else(|| panic!("missing location bed {key}"));
        let mut pcm = Vec::with_capacity(220 * BLOCK * 2);
        let mut power = [0.0_f64; 3];
        for tick in 0..220 {
            let t = tick as f64 * dt;
            let down = ((t - 2.0) / 2.0).clamp(0.0, 1.0);
            let up = ((t - 7.0) / 2.0).clamp(0.0, 1.0);
            glass(&mut audio, down - up);
            if tick == 105 {
                // The stop menu asks for the same current bed.
                audio.set_ambient(Some(key));
            }
            assert_eq!(voice(&audio), Some(initial), "{key}: playback restarted");
            audio.update(dt);
            let frames = audio
                .hearken_mut()
                .unwrap()
                .audio
                .render(BLOCK)
                .expect("render location bed");
            for sample in frames.into_iter().flatten() {
                assert!(sample.is_finite(), "{key}");
                if (1.0..2.0).contains(&t) {
                    power[0] += f64::from(sample).powi(2);
                } else if (4.5..5.5).contains(&t) {
                    power[1] += f64::from(sample).powi(2);
                } else if (9.5..10.5).contains(&t) {
                    power[2] += f64::from(sample).powi(2);
                }
                pcm.push((sample.clamp(-1.0, 1.0) * 32767.0) as i16);
            }
        }
        assert!(
            power.iter().all(|&sum| sum > 0.001),
            "{key}: silent listening section"
        );
        std::fs::write(dir.join(file), ff_core::wav::pcm16_wav(&pcm, 2, RATE))
            .expect("write location bed");
    }
    std::fs::write(
        dir.join("listening_map.txt"),
        concat!(
            "Matched playback with the tractor off and standard stop-menu gain\n",
            "0–2 s  Closed, fade in\n",
            "2–4 s  Window lowering\n",
            "4–7 s  Window open, same loop persists through a repeated menu request at 5.32 s\n",
            "7–9 s  Window raising\n",
            "9–11.1 s  Closed\n",
        ),
    )
    .expect("write location bed timing map");
}
