// -- Windshield clarity and wipers (Alt+W, V, cues, auto_wipers, visuals) ----

fn warm_clear_drive(app: &mut TestApp) -> DrivingState {
    let mut d = a_drive(app);
    // Pin a warm July afternoon (day 200, 3 PM) with clear glass so March 21
    // dawn cold-start frost/fog does not mask exterior rain/wiper checks.
    d.trip.weather.game_hours =
        Some((200.0 - ff_core::sim::season::CAREER_START_DAY_OF_YEAR) * 24.0 + 15.0);
    d.cab.set_windshield_clarity(1.0);
    d.trip.windshield_clarity = 1.0;
    d
}

#[test]
fn test_alt_w_cycles_wipers_with_two_word_confirmations_and_respects_ignition() {
    let mut app = TestApp::new();
    let audio = app.record_audio();
    let mut d = warm_clear_drive(&mut app);
    d.trip.truck.engine_on = false;
    d.trip.weather.current = WeatherKind::HeavyRain;
    app.clear_speech();

    for want in [
        "Wipers intermittent.",
        "Wipers low.",
        "Wipers high.",
        "Wipers off.",
    ] {
        d.handle_key_event(&mut app.ctx, &alt(Key::W));
        assert_eq!(last(&app), want);
    }

    // Wipers stay silent and do not clear rain when ignition/engine is off.
    d.handle_key_event(&mut app.ctx, &alt(Key::W)); // Intermittent
    assert_eq!(last(&app), "Wipers intermittent.");
    let before = d.cab.windshield_clarity();
    for _ in 0..10 {
        d.update_cab_audio(&mut app.ctx, 0.5);
    }
    assert!(
        d.cab.windshield_clarity() < before,
        "rain still wets the windshield with the engine off"
    );
    assert!(
        !audio
            .borrow()
            .played
            .iter()
            .any(|(k, ..)| k.starts_with("cab/wiper_swipe") || k.starts_with("cab/wiper_squeak")),
        "wipers must not move when the engine is off: {:?}",
        audio.borrow().played
    );
}

#[test]
fn test_rain_snow_rain_on_glass_wet_swipe_and_dry_squeak() {
    use ff_core::sim::cab::{Glass, Wipers};
    use freight_fate::audio::CH_RAIN_GLASS;

    let mut app = TestApp::new();
    app.ctx.settings.auto_wipers = false;
    let audio = app.record_audio();
    let mut d = warm_clear_drive(&mut app);
    d.trip.truck.engine_on = true;
    d.trip.truck.velocity_mps = mph_to_mps(65.0);
    d.trip.weather.current = WeatherKind::HeavyRain;

    // Rain clouds clear -> hazy -> blocked and plays the rain-on-glass loop.
    for _ in 0..8 {
        d.update_cab_audio(&mut app.ctx, 0.5);
    }
    assert_eq!(d.cab.windshield_glass(), Glass::Hazy);
    for _ in 0..10 {
        d.update_cab_audio(&mut app.ctx, 0.5);
    }
    assert_eq!(d.cab.windshield_glass(), Glass::Blocked);
    let rain_loop = audio
        .borrow()
        .loops
        .get(&CH_RAIN_GLASS)
        .expect("rain on glass loop playing")
        .clone();
    assert_eq!(rain_loop.key, "cab/rain_glass_medium");

    // Snow still clouds glass but keeps rain-on-glass silent.
    d.trip.weather.current = WeatherKind::Snow;
    d.update_cab_audio(&mut app.ctx, 0.5);
    assert!(
        !audio.borrow().loops.contains_key(&CH_RAIN_GLASS),
        "snow must not play rain on glass"
    );

    // High wipers restore HeavyRain back to Clear and emit wet swipes (never dry squeak).
    d.trip.weather.current = WeatherKind::HeavyRain;
    d.handle_key_event(&mut app.ctx, &alt(Key::W)); // Int
    d.handle_key_event(&mut app.ctx, &alt(Key::W)); // Low
    d.handle_key_event(&mut app.ctx, &alt(Key::W)); // High
    assert_eq!(d.cab.wipers(), Wipers::High);
    for _ in 0..24 {
        d.update_cab_audio(&mut app.ctx, 0.5);
    }
    assert_eq!(d.cab.windshield_glass(), Glass::Clear);
    assert!(
        audio
            .borrow()
            .played
            .iter()
            .any(|(k, ..)| k.starts_with("cab/wiper_swipe")),
        "wet swipe expected: {:?}",
        audio.borrow().played
    );
    assert!(
        !audio
            .borrow()
            .played
            .iter()
            .any(|(k, ..)| k.starts_with("cab/wiper_squeak")),
        "wet glass should not squeak: {:?}",
        audio.borrow().played
    );

    // Clear weather on dry glass triggers dry squeaks and stops rain-on-glass.
    audio.borrow_mut().played.clear();
    d.trip.weather.current = WeatherKind::Clear;
    d.cab.set_windshield_clarity(1.0);
    for _ in 0..6 {
        d.update_cab_audio(&mut app.ctx, 0.5);
    }
    assert!(!audio.borrow().loops.contains_key(&CH_RAIN_GLASS));
    assert!(
        audio
            .borrow()
            .played
            .iter()
            .any(|(k, ..)| k.starts_with("cab/wiper_squeak")),
        "dry squeak expected: {:?}",
        audio.borrow().played
    );
}

#[test]
fn test_weather_key_and_status_keep_outside_weather_truthful_and_speak_non_clear_glass() {
    use ff_core::sim::cab::Glass;

    let mut app = TestApp::new();
    let mut d = warm_clear_drive(&mut app);
    d.trip.weather.current = WeatherKind::HeavyRain;

    app.clear_speech();
    d.handle_key_event(&mut app.ctx, &key(Key::V));
    let clear_weather = last(&app);
    assert!(
        clear_weather.to_lowercase().contains("heavy rain"),
        "{clear_weather}"
    );
    assert!(!clear_weather.contains("Windshield"), "{clear_weather}");
    assert!(
        !d.status_lines(&mut app.ctx)
            .iter()
            .any(|l| l.contains("Windshield")),
        "status omits clear windshield"
    );
    assert_eq!(d.cab.windshield_status_line(), None);

    d.cab.set_windshield_glass(Glass::Hazy);
    app.clear_speech();
    d.handle_key_event(&mut app.ctx, &key(Key::V));
    let hazy_weather = last(&app);
    assert_eq!(hazy_weather, format!("{clear_weather} Windshield hazy."));
    assert!(
        d.status_lines(&mut app.ctx)
            .iter()
            .any(|l| l == "Windshield: hazy")
    );
    assert_eq!(d.cab.windshield_status_line(), Some("Windshield: hazy"));

    d.cab.set_windshield_glass(Glass::Blocked);
    app.clear_speech();
    d.handle_key_event(&mut app.ctx, &key(Key::V));
    let blocked_rain = last(&app);
    assert_eq!(
        blocked_rain,
        format!("{clear_weather} Windshield blocked by rain.")
    );
    assert!(
        d.status_lines(&mut app.ctx)
            .iter()
            .any(|l| l == "Windshield: blocked")
    );

    d.trip.weather.current = WeatherKind::Snow;
    assert_eq!(
        d.cab.windshield_weather_suffix(d.trip.weather.current),
        Some("Windshield blocked by snow.")
    );
}

#[test]
fn test_obscured_glass_blurs_lane_cues_and_reaction_without_breaking_assists_radar_or_troopers() {
    use ff_core::sim::lane_keep_status::LaneKeepAvailability;
    use ff_core::sim::weather::WeatherKind;
    use freight_fate::audio::{CH_LANE_GUIDE, CH_ROAD};

    let mut app = TestApp::new();
    app.ctx.settings.lane_keeping = "partial".to_string();
    app.ctx.settings.lane_guide_tone = true;
    app.ctx.settings.acc_following_gap = "medium".to_string();
    let audio = app.record_audio();

    let mut d = a_drive(&mut app);
    d.trip.truck.engine_on = true;
    d.trip.truck.velocity_mps = mph_to_mps(65.0);
    d.trip.weather.current = WeatherKind::Clear;
    d.lane.offset = 0.85;
    d.trip.posts = vec![observing_post(6.0, 2.0)];

    // Baseline clear glass.
    d.cab.set_windshield_clarity(1.0);
    d.trip.windshield_clarity = d.cab.windshield_clarity();
    d.update_lane_guidance_audio(&mut app.ctx, 0.05);
    let clear_road_pan = d.road_pan_applied.expect("road pan set");
    let clear_tone_pan = d.lane_guide_pan_applied;
    let clear_tone_vol = d.lane_guide_volume_applied;
    let clear_engine_pan = d.engine_guide_pan_applied;
    let clear_reaction = d.trip.visibility_reaction_factor();
    let clear_radar_vis = d.trip.weather.effects().visibility_mi;
    let clear_acc_gap = d.acc_gap_seconds(&app.ctx);
    let clear_post = d.road_sample(&observing_post(6.0, 2.0));

    // Blocked glass blurs CH_ROAD & CH_LANE_GUIDE and lowers reaction slack,
    // leaving engine pan, LaneKeepAvailability, raw visibility_mi, radar ACC,
    // and trooper observation untouched.
    d.cab.set_windshield_clarity(0.0);
    d.trip.windshield_clarity = d.cab.windshield_clarity();
    d.update_lane_guidance_audio(&mut app.ctx, 0.05);
    let blocked_road_pan = d.road_pan_applied.expect("road pan updated");
    let blocked_tone_pan = d.lane_guide_pan_applied;
    let blocked_tone_vol = d.lane_guide_volume_applied;

    assert!(
        blocked_road_pan.abs() < clear_road_pan.abs(),
        "CH_ROAD pan blurred: clear {clear_road_pan} vs blocked {blocked_road_pan}"
    );
    assert!(
        blocked_tone_pan.abs() < clear_tone_pan.abs(),
        "CH_LANE_GUIDE pan blurred: clear {clear_tone_pan} vs blocked {blocked_tone_pan}"
    );
    assert!(
        blocked_tone_vol < clear_tone_vol,
        "CH_LANE_GUIDE volume blurred: clear {clear_tone_vol} vs blocked {blocked_tone_vol}"
    );
    if let Some(tone) = audio.borrow().loops.get(&CH_LANE_GUIDE) {
        assert!((tone.volume - blocked_tone_vol).abs() < 1e-6);
        assert!((tone.pan - blocked_tone_pan).abs() < 1e-6);
    }
    let _ = CH_ROAD;

    assert_eq!(d.engine_guide_pan_applied, clear_engine_pan);
    assert_eq!(d.lane_keep_availability, LaneKeepAvailability::Active);
    assert!(
        d.trip.visibility_reaction_factor() < clear_reaction,
        "reaction factor shortened toward fog: {} -> {}",
        clear_reaction,
        d.trip.visibility_reaction_factor()
    );
    assert_eq!(d.trip.weather.effects().visibility_mi, clear_radar_vis);
    assert!((d.acc_gap_seconds(&app.ctx) - clear_acc_gap).abs() < 1e-9);
    assert_eq!(
        d.road_sample(&observing_post(6.0, 2.0)).speed_mph,
        clear_post.speed_mph
    );
    assert_eq!(
        d.road_sample(&observing_post(6.0, 2.0)).visibility_mi,
        clear_post.visibility_mi
    );
}

#[test]
fn test_auto_wipers_matches_rain_clears_residual_and_restores_across_co_driver_handover() {
    use ff_core::models::co_driver::{self, PairingReason};
    use ff_core::sim::cab::Wipers;
    use freight_fate::states::driving_team::{TeamDrive, TeamMode};

    let mut app = TestApp::new();
    let audio = app.record_audio();
    app.ctx.settings.apply_driving_assistance_preset("all");
    assert!(app.ctx.settings.auto_wipers);

    let mut d = warm_clear_drive(&mut app);
    d.trip.truck.engine_on = true;
    d.trip.truck.velocity_mps = mph_to_mps(65.0);
    d.trip.weather.current = WeatherKind::HeavyRain;
    d.cab.set_windshield_clarity(0.5);

    d.update_cab_audio(&mut app.ctx, 0.25);
    assert_eq!(d.cab.wipers(), Wipers::High);

    // Moving into clear weather while still wet keeps Low until 1.0, then turns Off without squeaking.
    d.trip.weather.current = WeatherKind::Clear;
    d.cab.set_windshield_clarity(0.7);
    d.update_cab_audio(&mut app.ctx, 0.5);
    assert_eq!(d.cab.wipers(), Wipers::Low);

    for _ in 0..10 {
        d.update_cab_audio(&mut app.ctx, 0.5);
    }
    assert_eq!(d.cab.windshield_clarity(), 1.0);
    assert_eq!(d.cab.wipers(), Wipers::Off);
    assert!(
        !audio
            .borrow()
            .played
            .iter()
            .any(|(k, ..)| k.starts_with("cab/wiper_squeak")),
        "auto wipers should turn off before squeaking"
    );

    // Starting with auto_wipers off, co-driver handover turns it on and handback restores false.
    app.ctx.settings.apply_driving_assistance_preset("balanced");
    assert!(!app.ctx.settings.auto_wipers);
    let lou = co_driver::co_driver("lou").expect("Lou in cast");
    let mut team = TeamDrive::new(lou, PairingReason::Meridian);
    team.off_wheel_hos.sleep();
    d.team = Some(team);
    d.hand_wheel_to_co_driver(&mut app.ctx, TeamMode::RideAlong);
    assert!(app.ctx.settings.auto_wipers);
    d.trip.weather.current = WeatherKind::Rain;
    d.update_cab_audio(&mut app.ctx, 0.25);
    assert_eq!(d.cab.wipers(), Wipers::Low);

    d.take_wheel_back(&mut app.ctx);
    assert!(!app.ctx.settings.auto_wipers);
}

#[test]
fn test_drive_view_captures_driver_visibility_and_windshield_hud_pills() {
    use ff_core::sim::cab::{Glass, Wipers};
    use freight_fate::visuals::scene_drive::DriveView;

    let mut app = TestApp::new();
    let mut d = warm_clear_drive(&mut app);
    d.trip.weather.current = WeatherKind::Clear;
    d.cab.set_windshield_clarity(1.0);
    let clear_view = DriveView::capture(&d, &app.ctx);
    assert_eq!(clear_view.hud.wipers, Wipers::Off);
    assert_eq!(clear_view.hud.glass, Glass::Clear);

    d.handle_key_event(&mut app.ctx, &alt(Key::W)); // Int
    d.handle_key_event(&mut app.ctx, &alt(Key::W)); // Low
    d.cab.set_windshield_clarity(0.1);
    let blocked_view = DriveView::capture(&d, &app.ctx);
    assert_eq!(blocked_view.hud.wipers, Wipers::Low);
    assert_eq!(blocked_view.hud.glass, Glass::Blocked);
    assert!(
        blocked_view.weather.visibility_ft < clear_view.weather.visibility_ft * 0.1,
        "obscured glass pulls chase-camera fog closer: {} -> {}",
        clear_view.weather.visibility_ft,
        blocked_view.weather.visibility_ft
    );
}

#[test]
fn wiper_cycles_follow_the_glass_and_wait_for_the_return_stroke() {
    use ff_core::sim::cab::Wipers;
    use freight_fate::audio::{has_shipped_asset, SFX_EXTENSIONS};
    if !has_shipped_asset("cab/wiper_swipe_low_a", SFX_EXTENSIONS) {
        return;
    }
    let mut app = TestApp::new();
    let audio = app.record_audio();
    let mut d = warm_clear_drive(&mut app);
    app.ctx.settings.auto_wipers = false;
    d.trip.truck.start_engine();
    d.trip.weather.current = WeatherKind::Rain;
    d.cab.set_wipers(Wipers::Intermittent);
    d.update_cab_audio(&mut app.ctx, 0.01);
    d.cab.set_wipers(Wipers::High);
    d.update_cab_audio(&mut app.ctx, 0.70);
    d.update_cab_audio(&mut app.ctx, 0.70);
    d.trip.weather.current = WeatherKind::HeavyRain;
    d.update_cab_audio(&mut app.ctx, 0.75);
    d.trip.weather.current = WeatherKind::Thunderstorm;
    d.update_cab_audio(&mut app.ctx, 0.75);
    d.trip.weather.current = WeatherKind::Clear;
    d.cab.set_windshield_clarity(1.0);
    d.update_cab_audio(&mut app.ctx, 0.75);
    d.cab.set_wipers(Wipers::Off);
    d.update_cab_audio(&mut app.ctx, 2.0);
    let heard = audio.borrow();
    let cycles: Vec<_> = heard
        .played
        .iter()
        .filter(|(key, ..)| key.starts_with("cab/wiper_"))
        .map(|(key, level, _)| (key.as_str(), *level))
        .collect();
    assert_eq!(
        cycles,
        [
            ("cab/wiper_swipe_low_a", 0.28),
            ("cab/wiper_swipe_high_b", 0.28),
            ("cab/wiper_swipe_high_a", 0.40),
            ("cab/wiper_swipe_high_b", 0.55),
            ("cab/wiper_squeak_high_a", 0.55),
        ]
    );
}
