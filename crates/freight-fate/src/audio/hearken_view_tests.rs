#[test]
fn audio_view_changes_the_live_spectra_and_keeps_the_same_sources() {
    use crate::audio::backend::AudioBackend;

    let (backend, recording) = RecordingBackend::new();
    let mut engine = HearkenBackend::with_backend(Box::new(backend));
    let key = "probe/audio_view_diesel";
    let road_key = "probe/audio_view_road";
    let traffic_key = "probe/audio_view_traffic";
    let rush_key = "probe/audio_view_window_rush";
    for key in [key, road_key, traffic_key, rush_key] {
        register_generated_sound(key, probe_tone(3_200.0), "wav");
    }
    let sound = engine
        .start_sfx(key, DIESEL_BUS, hearken::audio::Start::LOOP.volume(0.5))
        .expect("diesel spectrum probe");
    engine.start_loop(CH_ROAD, road_key, 0.5, 0);
    engine.start_loop(crate::audio::CH_CAB_WIND, rush_key, 0.5, 0);
    let traffic = crate::audio::CH_TRAFFIC_SOUNDS[0];
    engine.start_loop(traffic, traffic_key, 0.5, 0);
    engine.position_traffic(traffic, -0.6, Some(-55.0));

    let source = recording.channel_of(key).unwrap();
    let road = recording.channel_of(road_key).unwrap();
    let passing = recording.channel_of(traffic_key).unwrap();
    let rush = recording.channel_of(rush_key).unwrap();
    let rush_in_cab = recording.last_mix(rush).unwrap().gain;
    assert!(rush_in_cab > 0.0);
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
    assert_eq!(recording.last_mix(rush).unwrap().gain, 0.0);
    assert_eq!(engine.powertrain.traffic_pass.amount(), 0.0);
    engine.set_audio_view(AudioView::Chase);
    let view = engine.powertrain.active();
    let far_high = response(&view.diesel, 3_200.0);
    let far_low = response(&view.diesel, 100.0);
    assert!(far_low > far_high + 3.0);
    assert_eq!(recording.last_mix(road).unwrap().gain, road_driver);
    assert_eq!(recording.last_mix(rush).unwrap().gain, 0.0);
    assert!(recording.last_mix(source).unwrap().gain < 0.32);
    cruise_glass(&mut engine, 0.8);
    assert_eq!(
        response(&engine.powertrain.active().diesel, 3_200.0),
        far_high
    );

    engine.set_audio_view(AudioView::Driver);
    assert_eq!(engine.powertrain.traffic_pass.amount(), 1.0);
    assert!((engine.powertrain.traffic_pass.window() - 0.8).abs() < 1e-6);
    assert!((engine.powertrain.active().diesel.window() - 0.8).abs() < 1e-6);
    assert_eq!(engine.powertrain.active().diesel.amount(), 1.0);
    assert!(engine.audio.is_playing(sound));
    assert_eq!(recording.last_mix(rush).unwrap().gain, rush_in_cab);
    assert_eq!(recording.last_mix(passing).unwrap(), traffic_mix);
    for (key, channel) in [
        (key, source),
        (road_key, road),
        (traffic_key, passing),
        (rush_key, rush),
    ] {
        assert_eq!(recording.channel_of(key), Some(channel));
        unregister_generated_sound(key);
    }
}

#[test]
fn automatic_shift_samples_keep_sfx_gain_and_use_the_selected_cab_room() {
    use crate::audio::backend::{one_shot_category, AudioBackend};

    for clip in 1..=8 {
        let key = format!("vehicle/shift_cab_{clip:02}");
        let category = one_shot_category(&key);
        assert_eq!(category, Category::Sfx);
        assert_eq!(one_shot_bus(&key, category), AUTO_SHIFT_BUS);
    }
    for key in [
        "vehicle/gear_shift",
        "vehicle/shift_auto_01",
        "vehicle/shift_cab_09",
    ] {
        assert_eq!(
            one_shot_bus(key, one_shot_category(key)),
            bus_of(Category::Sfx)
        );
    }

    let (backend, _) = RecordingBackend::new();
    let mut engine = HearkenBackend::with_backend(Box::new(backend));
    let insert = |engine: &HearkenBackend| match engine.pool().bus_insert(AUTO_SHIFT_BUS) {
        Some(Insert::CabSpeakers(handle)) => handle.clone(),
        _ => panic!("missing automatic shift room"),
    };
    engine.select_truck_engine("trainer_day_cab");
    let day = insert(&engine);
    engine.select_truck_engine("rig");
    let sleeper = insert(&engine);
    assert!(day.params().reflections_left[0].ms < sleeper.params().reflections_left[0].ms);
    for room in [&day, &sleeper] {
        for hz in [150.0, 500.0, 1_200.0, 3_600.0] {
            let db = response(room, hz);
            assert!(
                db.abs() < 2.0,
                "automatic shift coloration at {hz} Hz: {db:.2} dB"
            );
        }
    }
    for (view, expected) in [
        (AudioView::Hood, 0.15),
        (AudioView::Chase, 0.10),
        (AudioView::Driver, 1.0),
    ] {
        engine.set_audio_view(view);
        assert!((day.amount() - expected).abs() < 1e-6);
        assert!((sleeper.amount() - expected).abs() < 1e-6);
        assert!(std::ptr::eq(sleeper.params(), insert(&engine).params()));
    }
}

#[test]
fn camera_moves_live_horn_radio_and_traffic_but_leaves_guidance_in_the_cab() {
    use crate::audio::backend::AudioBackend;
    use crate::audio::hearken_backend::RADIO_BUS;
    let (backend, _) = RecordingBackend::new();
    let mut engine = HearkenBackend::with_backend(Box::new(backend));
    engine.set_radio_voicing(Some(RadioVoicing {
        window: 0.0,
        cab_speakers: false,
    }));
    let traffic = crate::audio::hearken_traffic::BUSES[0];
    for key in [
        "vehicle/brake_set",
        "vehicle/overspeed_chime",
        "events/turn_right",
        "controls/rig/cruise",
    ] {
        assert_eq!(one_shot_bus(key, Category::Sfx), DRIVER_BUS);
    }
    assert_eq!(one_shot_bus("vehicle/horn", Category::Sfx), HORN_BUS);
    assert_eq!(one_shot_bus("ui/menu_move", Category::Ui), Bus::UI);
    for (view, radio, horn, car, driver) in [
        (AudioView::Hood, 0.42, 1.0, 1.0, 0.0),
        (AudioView::Chase, 0.19, 0.55, 0.64, 0.0),
        (AudioView::Driver, 1.0, 0.82, 0.78, 1.0),
    ] {
        engine.set_audio_view(view);
        for (bus, gain) in [
            (Bus::MUSIC, radio),
            (RADIO_BUS, radio),
            (traffic, car),
            (HORN_BUS, horn),
            (DRIVER_BUS, driver),
            (Bus::UI, 1.0),
        ] {
            assert_eq!(engine.pool().bus_volume(bus), gain, "{view:?} {bus:?}");
        }
    }
    engine.set_audio_view(AudioView::Chase);
    engine.set_radio_voicing(None);
    assert_eq!(engine.pool().bus_volume(Bus::MUSIC), 1.0);
}
