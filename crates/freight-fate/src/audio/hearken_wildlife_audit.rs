#[test]
fn render_wildlife_audition_when_requested() {
    use std::fmt::Write as _;

    use crate::audio::{AudioEngine, CH_WILDLIFE};
    use crate::states::driving_updates::outside::sync_wildlife;
    use ff_core::sim::outside::wildlife::{Wildlife, WildlifeContext};
    use ff_core::sim::outside::{DayPhase, OutsideConditions};
    use ff_core::sim::weather::WeatherKind;

    let Ok(out_dir) = std::env::var("FREIGHT_FATE_AUDIT_DIR") else {
        return;
    };
    let out_dir = std::path::PathBuf::from(out_dir);
    std::fs::create_dir_all(&out_dir).expect("create audit dir");

    const RATE: u32 = 48_000;
    const BLOCK: usize = 2432;
    let dt = BLOCK as f64 / f64::from(RATE);
    let mut out = Vec::<[f32; 2]>::new();
    let mut map = String::from("wildlife_passes.wav\n");
    let baseline = WildlifeContext {
        conditions: OutsideConditions {
            phase: DayPhase::Dawn,
            temperature_c: Some(17.0),
            weather: WeatherKind::Clear,
        },
        rural: true,
        wooded: false,
        near_water: false,
        quiet_stop: false,
        enabled: true,
        speed_mps: 0.0,
        traffic: 0.0,
        glass: 1.0,
    };
    let night = WildlifeContext {
        conditions: OutsideConditions {
            phase: DayPhase::Night,
            ..baseline.conditions
        },
        quiet_stop: true,
        ..baseline
    };
    let cases = [
        (
            "Rolling at 34 mph, dawn dove passes from ahead to behind",
            WildlifeContext {
                speed_mps: 15.0,
                ..baseline
            },
            true,
        ),
        (
            "Parked at night, owl through the closed window",
            WildlifeContext {
                glass: 0.0,
                ..night
            },
            true,
        ),
        ("Same parked owl with the driver window open", night, true),
        (
            "Warm riverside at dusk, frog or reed call",
            WildlifeContext {
                conditions: OutsideConditions {
                    phase: DayPhase::Dusk,
                    temperature_c: Some(21.0),
                    weather: WeatherKind::Clear,
                },
                near_water: true,
                ..baseline
            },
            true,
        ),
        (
            "No wildlife at freeway speed amid dense traffic",
            WildlifeContext {
                speed_mps: 30.0,
                traffic: 0.8,
                ..baseline
            },
            false,
        ),
        (
            "No wildlife in heavy rain",
            WildlifeContext {
                conditions: OutsideConditions {
                    weather: WeatherKind::HeavyRain,
                    ..baseline.conditions
                },
                ..baseline
            },
            false,
        ),
    ];
    for (label, context, should_play) in cases {
        let backend = HearkenBackend::with_backend(Box::new(KiraBackend::offline(RATE).unwrap()));
        let mut audio = AudioEngine::with_backend(Box::new(backend));
        let mut wildlife = Wildlife::new(31);
        let start = out.len();
        let mut started = false;
        for tick in 0..300 {
            sync_wildlife(&mut audio, &mut wildlife, context, dt);
            let backend = audio.hearken_mut().expect("offline wildlife backend");
            started |= backend.loop_sound(CH_WILDLIFE).is_some();
            let frames = backend.audio.render(BLOCK).expect("render wildlife block");
            if started || (!should_play && tick >= 230) {
                out.extend_from_slice(&frames);
            }
            if started && out.len() - start >= RATE as usize * 5 {
                break;
            }
        }
        assert_eq!(started, should_play, "{label}");
        if !should_play {
            assert!(
                out[start..]
                    .iter()
                    .flatten()
                    .all(|sample| sample.abs() < 1e-6),
                "{label}"
            );
        }
        let seconds = |frames: usize| frames as f64 / f64::from(RATE);
        writeln!(
            map,
            "{:.2} to {:.2} s  {label}",
            seconds(start),
            seconds(out.len())
        )
        .unwrap();
    }

    let pcm = out
        .iter()
        .flatten()
        .map(|sample| (sample.clamp(-1.0, 1.0) * 32767.0) as i16)
        .collect::<Vec<_>>();
    let wav = ff_core::wav::pcm16_wav(&pcm, 2, RATE);
    std::fs::write(out_dir.join("wildlife_passes.wav"), wav).expect("write wildlife audition");
    std::fs::write(out_dir.join("wildlife_passes_times.txt"), map)
        .expect("write wildlife time map");
}
