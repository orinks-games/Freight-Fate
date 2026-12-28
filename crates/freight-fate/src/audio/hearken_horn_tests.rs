#[test]
fn held_horn_follows_cab_glass_without_restarting() {
    use ff_core::audio_loops::SustainLoopSpec;

    let key = "probe/horn_unmuffled";
    register_generated_sound(key, probe_tone(2500.0), "wav");
    let mut engine = HearkenBackend::with_backend(Box::new(KiraBackend::offline(48000).unwrap()));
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
    assert!(open > closed * 1.1, "{closed} {open}");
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
