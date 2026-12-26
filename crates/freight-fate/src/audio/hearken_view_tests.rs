#[test]
fn audio_view_changes_the_live_spectra_and_keeps_the_same_sources() {
    use crate::audio::backend::AudioBackend;

    let (backend, recording) = RecordingBackend::new();
    let mut engine = HearkenBackend::with_backend(Box::new(backend));
    let key = "probe/audio_view_diesel";
    let road_key = "probe/audio_view_road";
    let traffic_key = "probe/audio_view_traffic";
    for key in [key, road_key, traffic_key] {
        register_generated_sound(key, probe_tone(3_200.0), "wav");
    }
    let sound = engine
        .start_sfx(key, DIESEL_BUS, hearken::audio::Start::LOOP.volume(0.5))
        .expect("diesel spectrum probe");
    engine.start_loop(CH_ROAD, road_key, 0.5, 0);
    let traffic = crate::audio::CH_TRAFFIC_SOUNDS[0];
    engine.start_loop(traffic, traffic_key, 0.5, 0);
    engine.position_traffic(traffic, -0.6, Some(-55.0));

    let source = recording.channel_of(key).unwrap();
    let road = recording.channel_of(road_key).unwrap();
    let passing = recording.channel_of(traffic_key).unwrap();
    let traffic_mix = recording.last_mix(passing).unwrap();
    let cruise_glass = |engine: &mut HearkenBackend, window| {
        engine.set_radio_voicing(Some(RadioVoicing {
            window,
            cab_speakers: false,
        }));
    };
    cruise_glass(&mut engine, 0.25);
    let driver = response(&engine.powertrain.active().diesel, 3_200.0);
    let road_driver = recording.last_mix(road).unwrap().gain;

    engine.set_audio_view(AudioView::Hood);
    assert!(response(&engine.powertrain.active().diesel, 3_200.0) > driver + 3.0);
    assert!(recording.last_mix(road).unwrap().gain < road_driver);
    engine.set_audio_view(AudioView::Chase);
    let view = engine.powertrain.active();
    let far_high = response(&view.diesel, 3_200.0);
    let far_low = response(&view.diesel, 100.0);
    assert!(far_low > far_high + 3.0);
    assert_eq!(recording.last_mix(road).unwrap().gain, road_driver);
    assert!(recording.last_mix(source).unwrap().gain < 0.32);
    cruise_glass(&mut engine, 0.8);
    assert_eq!(
        response(&engine.powertrain.active().diesel, 3_200.0),
        far_high
    );

    engine.set_audio_view(AudioView::Driver);
    assert!((engine.powertrain.active().diesel.window() - 0.8).abs() < 1e-6);
    assert_eq!(engine.powertrain.active().diesel.amount(), 1.0);
    assert!(engine.audio.is_playing(sound));
    assert_eq!(recording.last_mix(passing).unwrap(), traffic_mix);
    for (key, channel) in [(key, source), (road_key, road), (traffic_key, passing)] {
        assert_eq!(recording.channel_of(key), Some(channel));
        unregister_generated_sound(key);
    }
}
