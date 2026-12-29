use super::*;
use crate::audio::backend::AudioBackend;
use crate::audio::AudioView;

fn drive(engine: &mut HearkenBackend, window: f64) {
    engine.set_radio_voicing(Some(RadioVoicing {
        cab_speakers: false,
        window,
    }));
}

#[test]
fn cab_acoustics_follow_the_driver_and_leave_information_cues_alone() {
    let (backend, _) = hearken::audio::RecordingBackend::new();
    let mut engine = HearkenBackend::with_backend(Box::new(backend));
    assert!(engine.audio.acoustics().is_none());
    drive(&mut engine, 0.0);
    assert!(engine.audio.acoustics().unwrap().hrtf);
    for key in [
        "vehicle/low_air_buzzer",
        "vehicle/turn_signal",
        "cab/frost_cue",
        "cab/fog_cue",
        HEADPHONE_PREVIEW,
    ] {
        assert!(engine.cab_position(key, 0.0).is_none());
    }
    assert!(engine.cab_position("cab/wiper_swipe_high_b", 0.0).is_none());
    engine.set_listening_mode(ListeningMode::Speakers);
    assert!(!engine.audio.acoustics().unwrap().hrtf);
    let check_bypass = |engine: &HearkenBackend| {
        assert!(engine.cab_scene.is_none());
        let settings = engine
            .audio
            .acoustics()
            .expect("retain the filter set during a drive");
        assert!(settings.buses.is_empty());
        assert!(!settings.hrtf && !settings.room && !settings.reflections);
        assert!(engine.cab_position("vehicle/brake_set", 0.0).is_none());
    };
    engine.set_listening_mode(ListeningMode::Mono);
    check_bypass(&engine);
    engine.set_listening_mode(ListeningMode::Headphones);
    for view in [AudioView::Hood, AudioView::Chase] {
        engine.set_audio_view(view);
        check_bypass(&engine);
        engine.set_audio_view(AudioView::Driver);
        assert!(engine.audio.acoustics().unwrap().hrtf);
    }
    engine.set_audio_view(AudioView::Chase);
    engine.set_radio_voicing(None);
    assert!(engine.audio.acoustics().is_none());
}

#[test]
fn the_cb_stays_close_to_center_and_fm_uses_the_radio_bus() {
    let key = "events/cb_radio_chatter";
    let (backend, _) = hearken::audio::RecordingBackend::new();
    let mut engine = HearkenBackend::with_backend(Box::new(backend));
    assert!(engine.cab_position(key, 0.0).is_none());
    drive(&mut engine, 0.0);
    for mode in [ListeningMode::Headphones, ListeningMode::Speakers] {
        engine.set_listening_mode(mode);
        let pos = engine.cab_position(key, 0.0).expect("dash speaker");
        assert!(pos.x.abs() < 0.25 && pos.y > 0.6 && pos.z < 0.0);
        assert!(engine.cab_position("radio/static_burst", 0.0).is_none());
    }
    engine.set_listening_mode(ListeningMode::Mono);
    assert!(engine.cab_position(key, 0.0).is_none());
    engine.set_listening_mode(ListeningMode::Headphones);
    for view in [AudioView::Hood, AudioView::Chase] {
        engine.set_audio_view(view);
        assert!(engine.cab_position(key, 0.0).is_none());
    }
}

#[test]
fn cab_details_reach_both_ears_and_the_open_window_changes_the_return() {
    let key = "controls/probe_cab/radio";
    let mut pulse = vec![0_i16; 12000];
    pulse[1200] = 16000;
    register_generated_sound(key, pcm16_wav(&pulse, 1, RATE), "wav");
    let render = |mode, window, day| {
        let (offline, mut engine) = Offline::open(OutputWidth::default());
        engine.set_listening_mode(mode);
        drive(&mut engine, window);
        if day {
            engine.select_truck_engine("trainer_day_cab");
        }
        offline.render(4800);
        engine.play(key, 0.6, 0.0);
        let live = engine.audio.live();
        let detail = live.iter().find(|s| s.key == key).unwrap();
        assert_eq!(detail.pos.is_some(), mode != ListeningMode::Mono);
        let audio = offline.render(12000);
        let power = |i: usize| audio.iter().map(|f| f[i].powi(2)).sum::<f32>();
        assert!(power(0) > 0.00001 && power(1) > 0.00001);
        if mode == ListeningMode::Mono {
            assert!(audio.iter().all(|f| f[0] == f[1]));
        } else {
            assert!(power(1) > power(0), "{mode:?}: expected radio to the right");
        }
        audio
    };
    let closed = render(ListeningMode::Headphones, 0.0, false);
    let open = render(ListeningMode::Headphones, 1.0, false);
    let day = render(ListeningMode::Headphones, 0.0, true);
    let speakers = render(ListeningMode::Speakers, 0.0, false);
    render(ListeningMode::Mono, 0.0, false);
    for other in [day, open, speakers] {
        let delta = closed
            .iter()
            .flatten()
            .zip(other.iter().flatten())
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f32>();
        assert!(delta > 1e-7, "unchanged cab response: {delta}");
    }
    unregister_generated_sound(key);
}

#[test]
fn the_recorded_sweep_crosses_the_glass_and_returns() {
    let key = "cab/wiper_swipe_low_a";
    if crate::audio::hearken_clips::FfClips::sfx(key).is_none() {
        return;
    }
    for mode in [
        ListeningMode::Headphones,
        ListeningMode::Speakers,
        ListeningMode::Mono,
    ] {
        let (offline, mut engine) = Offline::open(OutputWidth::default());
        engine.set_listening_mode(mode);
        drive(&mut engine, 0.0);
        offline.render(4800);
        engine.play(key, 0.55, 0.0);
        let live = engine.audio.live();
        assert!(live.iter().any(|s| s.key == key && s.pos.is_none()));
        let sides: Vec<_> = live
            .iter()
            .filter(|s| s.key.ends_with(key))
            .filter_map(|s| s.pos)
            .collect();
        let frames = offline.render(72000);
        let balance = |start: usize| {
            let pass = &frames[start..start + 8400];
            let energy = |i: usize| pass.iter().map(|f| f[i].powi(2)).sum::<f32>();
            assert!(energy(0) > 0.001 && energy(1) > 0.001);
            energy(0) / energy(1)
        };
        if mode == ListeningMode::Mono {
            assert!(sides.is_empty());
            assert_eq!(balance(17000), 1.0);
            assert!(frames.iter().all(|frame| frame[0] == frame[1]));
        } else {
            assert_eq!(sides.len(), 2);
            assert!(sides[0].x * sides[1].x < 0.0);
            assert!(
                balance(0) < 1.0 && balance(17000) > 1.0 && balance(58800) < 1.0,
                "{mode:?}"
            );
        }
    }
}

#[test]
fn switching_modes_mid_sweep_keeps_one_direct_blade_and_folds_both_returns() {
    let key = "cab/wiper_swipe_low_a";
    if crate::audio::hearken_clips::FfClips::sfx(key).is_none() {
        return;
    }
    let (offline, mut engine) = Offline::open(OutputWidth::default());
    drive(&mut engine, 0.0);
    offline.render(4800);
    engine.play(key, 0.55, 0.0);
    let mut sweep = Vec::new();
    for (mode, view) in [
        (ListeningMode::Headphones, AudioView::Driver),
        (ListeningMode::Headphones, AudioView::Hood),
        (ListeningMode::Mono, AudioView::Chase),
        (ListeningMode::Mono, AudioView::Driver),
        (ListeningMode::Speakers, AudioView::Driver),
        (ListeningMode::Headphones, AudioView::Driver),
    ] {
        engine.set_listening_mode(mode);
        engine.set_audio_view(view);
        engine.update_scene();
        let frames = offline.render(9600);
        let steady = &frames[4800..];
        assert!(steady.iter().flatten().any(|s| s.abs() > 0.001));
        assert_eq!(
            steady.iter().all(|[l, r]| l == r),
            mode == ListeningMode::Mono
        );
        let live = engine.audio.live();
        assert_eq!(
            live.iter()
                .filter(|s| s.key == key && s.pos.is_none())
                .count(),
            1
        );
        sweep.extend(frames);
    }
    if let Some(dir) = std::env::var_os("FREIGHT_FATE_AUDIT_DIR") {
        let dir = std::path::Path::new(&dir);
        std::fs::create_dir_all(dir).unwrap();
        let pcm: Vec<_> = sweep
            .into_iter()
            .flatten()
            .map(|v| (v * 32767.0) as i16)
            .collect();
        std::fs::write(dir.join("sweep-switches.wav"), pcm16_wav(&pcm, 2, RATE)).unwrap();
    }
}

#[test]
fn render_cab_details_when_requested() {
    let Some(dir) = std::env::var_os("FREIGHT_FATE_AUDIT_DIR") else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    let cab = [
        ("controls/aero_cruiser/cruise", 0.5),
        ("controls/aero_cruiser/radio", 0.5),
        ("vehicle/brake_release", 1.5),
        ("cab/wiper_swipe_low_a", 2.5),
    ];
    let receiver = [
        ("events/cb_radio_chatter", 1.0),
        ("radio/static_burst", 2.5),
    ];
    for (name, cues) in [
        ("cab-details.wav", &cab[..]),
        ("receiver.wav", &receiver[..]),
    ] {
        let (offline, mut engine) = Offline::open(OutputWidth::default());
        drive(&mut engine, 0.0);
        let mut samples = Vec::new();
        for mode in [
            ListeningMode::Headphones,
            ListeningMode::Speakers,
            ListeningMode::Mono,
        ] {
            engine.set_listening_mode(mode);
            offline.render(4800);
            for &(key, seconds) in cues {
                engine.play(key, 0.55, 0.0);
                assert!(
                    engine.audio.live().iter().any(|s| s.key == key),
                    "missing {key}"
                );
                for _ in 0..(seconds * 60.) as usize {
                    engine.update(1.0 / 60.0);
                    for frame in offline.render(RATE as usize / 60) {
                        if mode == ListeningMode::Mono {
                            assert_eq!(frame[0], frame[1]);
                        }
                        samples.extend(frame.map(|x| (x.clamp(-1., 1.) * 32767.) as i16));
                    }
                }
            }
        }
        std::fs::write(Path::new(&dir).join(name), pcm16_wav(&samples, 2, RATE)).unwrap();
    }
}
