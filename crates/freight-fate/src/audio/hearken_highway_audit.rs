#[test]
fn render_highway_background_audition_when_requested() {
    use std::fmt::Write as _;

    use crate::audio::hearken_clips::FfClips;
    use crate::audio::tire_bed::TireBed;
    use crate::audio::{Audio as _, AudioEngine};
    use crate::states::driving_traffic_sounds::{freeway_bed_target, sync_freeway_bed};
    use ff_core::sim::cab::CabState;
    use ff_core::sim::weather::{effects, WeatherKind};

    let Ok(out_dir) = std::env::var("FREIGHT_FATE_AUDIT_DIR") else {
        return;
    };
    let out_dir = std::path::PathBuf::from(out_dir);
    std::fs::create_dir_all(&out_dir).expect("create audit dir");
    for key in [
        "vehicle/asphalt",
        "vehicle/tread_hum",
        "vehicle/tire_spray",
        "traffic/distant_freeway",
    ] {
        assert!(
            FfClips::sfx(key).is_some(),
            "missing audition recording {key}"
        );
    }
    const SAMPLE_RATE: u32 = 48_000;
    const BLOCK: usize = 2432;
    let dt = BLOCK as f64 / f64::from(SAMPLE_RATE);
    let stages = [
        (
            50,
            0.0,
            1450.0,
            WeatherKind::Clear,
            0.0,
            true,
            0.0,
            "Parked engine rev, no rolling tires",
        ),
        (
            90,
            29.0576,
            1250.0,
            WeatherKind::Clear,
            0.2,
            true,
            0.0,
            "Pull away to 65 mph, sparse distant traffic",
        ),
        (
            70,
            29.0576,
            1400.0,
            WeatherKind::Clear,
            0.2,
            true,
            -0.35,
            "Hold road speed, change RPM and move left in lane",
        ),
        (
            100,
            29.0576,
            1400.0,
            WeatherKind::HeavyRain,
            0.2,
            true,
            0.35,
            "Rain and tire spray build, shift right in lane",
        ),
        (
            100,
            29.0576,
            1400.0,
            WeatherKind::HeavyRain,
            0.85,
            false,
            0.0,
            "Window opens and distant traffic thickens",
        ),
        (
            165,
            29.0576,
            1400.0,
            WeatherKind::Clear,
            0.85,
            false,
            0.0,
            "Rain ends and the road gradually dries",
        ),
        (
            90,
            0.0,
            650.0,
            WeatherKind::Clear,
            0.85,
            true,
            0.0,
            "Come to a stop, only engine and distant traffic continue",
        ),
    ];
    for (filename, window_fixed_closed) in [
        ("highway_background.wav", false),
        ("highway_closed.wav", true),
    ] {
        let backend = HearkenBackend::with_backend(Box::new(
            KiraBackend::offline(SAMPLE_RATE).expect("open offline Kira"),
        ));
        let mut audio = AudioEngine::with_backend(Box::new(backend));
        audio.select_truck_engine("rig");
        audio.engine_start_with(false);

        let mut tire_bed = TireBed::default();
        let mut traffic_gain = 0.0;
        let mut cab = CabState::for_outside(Some(18.0), true);
        let mut frames = Vec::new();
        let mut timeline = String::new();
        let mut seconds = 0.0;
        let mut previous_speed = 0.0;
        for (blocks, speed, rpm, weather, presence, window_up, pan, label) in stages {
            let (presence, window_up, pan) = if window_fixed_closed {
                (0.2f64.min(presence), true, 0.0)
            } else {
                (presence, window_up, pan)
            };
            if cab.window_open() == window_up {
                cab.toggle_window();
            }
            let start = seconds;
            for block in 0..blocks {
                let amount = (f64::from(block + 1) / 50.0).min(1.0);
                let actual = previous_speed + (speed - previous_speed) * amount;
                audio.set_engine_rpm_with(rpm, 0.30);
                cab.step(dt);
                let lift = cab.outside_lift();
                audio.set_outside_lift(lift);
                audio.set_radio_voicing(Some(RadioVoicing {
                    window: cab.glass(),
                    cab_speakers: false,
                }));
                let weather = effects(weather);
                audio.set_weather(weather.sound);
                tire_bed.sync(&mut audio, actual, weather, 1.0, lift, dt);
                audio.set_loop_pan(CH_ROAD, pan);
                sync_freeway_bed(
                    &mut audio,
                    &mut traffic_gain,
                    freeway_bed_target(presence, None),
                    dt,
                );
                audio.update(dt);
                let block = audio
                    .hearken_mut()
                    .expect("offline backend")
                    .audio
                    .render(BLOCK)
                    .unwrap();
                frames.extend_from_slice(&block);
                seconds = frames.len() as f64 / f64::from(SAMPLE_RATE);
            }
            previous_speed = speed;
            writeln!(timeline, "{start:.2} to {seconds:.2} s  {label}").unwrap();
        }
        let pcm = frames
            .iter()
            .flatten()
            .map(|sample| (sample.clamp(-1.0, 1.0) * 32767.0) as i16)
            .collect::<Vec<_>>();
        let wav = ff_core::wav::pcm16_wav(&pcm, 2, SAMPLE_RATE);
        std::fs::write(out_dir.join(filename), wav).expect("write highway audition");
        if !window_fixed_closed {
            std::fs::write(out_dir.join("highway_background_times.txt"), timeline)
                .expect("write highway audit map");
        }
    }
}
