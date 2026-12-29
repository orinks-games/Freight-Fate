// -- Frost, interior fog, cab heat/AC clearing, and auto_climate (Step 3) ----

fn dated_drive(
    app: &mut TestApp,
    origin: &str,
    destination: &str,
    day_of_year: f64,
    local_hour: f64,
) -> DrivingState {
    let world = get_world();
    let mut profile = Profile::named_in("Frost Fog Test", origin);
    profile.tutorial_done = true;
    profile.live_calendar = false;
    let hours =
        (day_of_year - ff_core::sim::season::CAREER_START_DAY_OF_YEAR).rem_euclid(365.0) * 24.0
            + local_hour;
    profile.sync_calendar_to(hours);
    app.ctx.profile = Some(profile);
    let route = world
        .supported_route(origin, destination, None)
        .expect("world routes")
        .expect("supported corridor");
    let mut job = Job::new(
        &CARGO_CATALOG["general"],
        12.0,
        origin,
        "yard",
        destination,
        route.miles(),
        1000.0,
        12.0,
    );
    job.destination_location = format!("{destination} freight market");
    let mut drive = DrivingState::new(&mut app.ctx, job, route, None, DRIVE_PHASE_DELIVERY, None);
    drive.trip.set_npc_vehicles(Vec::new());
    drive.trip.weather.current = WeatherKind::Clear;
    drive
}

fn jan_fairbanks_drive(app: &mut TestApp) -> DrivingState {
    dated_drive(app, "fairbanks_ak_us", "tok_ak_us", 15.0, 8.0)
}

#[test]
fn parked_apu_blows_heat_and_clears_fog_without_powering_the_wipers() {
    use ff_core::sim::cab::{ClimateMode, FanSpeed, Wipers};

    let mut app = TestApp::new();
    app.ctx.settings.auto_climate = false;
    app.ctx.settings.auto_wipers = false;
    let audio = app.record_audio();
    let mut d = jan_fairbanks_drive(&mut app);
    d.trip.truck.stop_engine();
    d.cab.mode = ClimateMode::Heat;
    d.cab.fan = FanSpeed::High;
    d.cab.set_wipers(Wipers::High);
    d.cab.set_windshield_fog(0.5);
    let frost = d.cab.windshield_frost();
    assert!(frost > 0.0);

    d.toggle_apu(&mut app.ctx);
    assert!(d.trip.truck.apu_on);
    assert!(!d.trip.truck.engine_on);
    d.update_cab_audio(&mut app.ctx, 1.0);
    assert!(d.cab.windshield_frost() < frost);
    assert!(d.cab.windshield_fog() < 0.5);
    assert!(audio.borrow().played.iter().all(|(key, ..)| !key.starts_with("cab/wiper")));
}

#[test]
fn test_cold_start_frosted_in_fairbanks_january_and_heat_clears_by_fan_speed() {
    use ff_core::cab_sounds::GLASS_CLEAR_KEY;
    use ff_core::sim::cab::{ClimateMode, FanSpeed, Glass, GlassIssue};

    let mut app = TestApp::new();
    app.ctx.settings.auto_climate = false;
    app.ctx.settings.auto_wipers = false;
    let audio = app.record_audio();

    // Parked engine-off truck below freezing starts Blocked by frost (no onset speech/cue).
    let mut d = jan_fairbanks_drive(&mut app);
    assert!(!d.trip.truck.engine_on);
    let temp_c = d.trip.weather.temperature_c().expect("winter temp present");
    assert!(
        temp_c < -15.0,
        "Fairbanks Jan morning expected freezing cold, got {temp_c}"
    );
    assert_eq!(d.cab.windshield_glass(), Glass::Blocked);
    assert_eq!(d.cab.windshield_issue(), GlassIssue::Frosting);
    assert_eq!(d.cab.windshield_status_line(), Some("Windshield: frosted"));
    assert!(app.event_lines().is_empty());

    // V keeps outside weather truthful ("Clear...") and appends "Windshield frosted."
    app.clear_speech();
    d.handle_key_event(&mut app.ctx, &key(Key::V));
    let v_line = last(&app);
    assert!(
        v_line.to_lowercase().contains("clear"),
        "outside clear weather stays truthful: {v_line}"
    );
    assert!(
        v_line.ends_with("Windshield frosted."),
        "V should append frost status: {v_line}"
    );

    // Idling truck starts clear instead of frosted.
    d.trip.truck.start_engine();
    d.reset_cab_for_outside(&app.ctx);
    assert_eq!(d.cab.windshield_glass(), Glass::Clear);
    assert_eq!(d.cab.windshield_issue(), GlassIssue::Clear);

    // Rebuild parked frost and start engine cleanly to test clearing paths.
    d.trip.truck.engine_on = false;
    d.reset_cab_for_outside(&app.ctx);
    assert_eq!(d.cab.windshield_glass(), Glass::Blocked);
    d.trip.truck.start_engine();
    let starting_frost = d.cab.windshield_frost();

    // Wipers alone cannot clear frost and squeak on dry frosted glass.
    d.cab.set_wipers(ff_core::sim::cab::Wipers::High);
    for _ in 0..4 {
        d.update_cab_audio(&mut app.ctx, 0.5);
    }
    assert!(d.cab.windshield_frost() >= starting_frost);
    assert!(
        audio
            .borrow()
            .played
            .iter()
            .any(|(k, ..)| k.starts_with("cab/wiper_squeak")),
        "dry wipers should squeak on frosted glass"
    );
    d.cab.set_wipers(ff_core::sim::cab::Wipers::Off);

    // Air conditioning fails to clear frost.
    d.cab.mode = ClimateMode::AirConditioning;
    d.cab.fan = FanSpeed::High;
    let before_ac = d.cab.windshield_frost();
    for _ in 0..4 {
        d.update_cab_audio(&mut app.ctx, 0.5);
    }
    assert!(
        d.cab.windshield_frost() >= before_ac,
        "AC must not clear frost: before {before_ac} vs after {}",
        d.cab.windshield_frost()
    );

    // Fan on Heat clears frost, faster on High than Low, emitting "Windshield clear." once.
    d.cab.mode = ClimateMode::Heat;
    d.cab.fan = FanSpeed::Low;
    let mut frost_low = d.cab.clone();
    frost_low.fan = FanSpeed::Low;
    let mut frost_high = d.cab.clone();
    frost_high.fan = FanSpeed::High;
    frost_low.step_windshield(WeatherKind::Clear, 0.0, Some(temp_c), true, true, 1.0);
    frost_high.step_windshield(WeatherKind::Clear, 0.0, Some(temp_c), true, true, 1.0);
    assert!(
        frost_high.windshield_frost() < frost_low.windshield_frost(),
        "Heat High should clear frost faster than Heat Low"
    );

    d.cab.fan = FanSpeed::High;
    app.clear_speech();
    audio.borrow_mut().played.clear();
    for _ in 0..32 {
        d.update_cab_audio(&mut app.ctx, 0.5);
    }
    assert_eq!(d.cab.windshield_glass(), Glass::Clear);
    assert_eq!(d.cab.windshield_issue(), GlassIssue::Clear);
    assert_eq!(d.cab.windshield_frost(), 0.0);
    assert!(
        app.event_lines()
            .iter()
            .filter(|l| l.as_str() == "Windshield clear.")
            .count()
            == 1,
        "expected one clear cue: {:?}",
        app.event_lines()
    );
    assert!(
        audio
            .borrow()
            .played
            .iter()
            .any(|(k, ..)| k == GLASS_CLEAR_KEY),
        "expected cab/glass_clear cue: {:?}",
        audio.borrow().played
    );
}

#[test]
fn test_driver_window_down_below_freezing_relapses_frost_even_with_heat_running() {
    use ff_core::cab_sounds::{FROST_CUE_KEY, GLASS_CLEAR_KEY};
    use ff_core::sim::cab::{ClimateMode, FanSpeed, Glass, GlassIssue};

    let mut app = TestApp::new();
    app.ctx.settings.auto_climate = false;
    let audio = app.record_audio();

    let mut d = jan_fairbanks_drive(&mut app);
    d.trip.truck.start_engine();
    d.reset_cab_for_outside(&app.ctx);
    d.cab.mode = ClimateMode::Heat;
    d.cab.fan = FanSpeed::High;
    assert_eq!(d.cab.windshield_glass(), Glass::Clear);

    // Lower driver window in sub-zero air -> frost returns even with Heat High.
    app.clear_speech();
    audio.borrow_mut().played.clear();
    d.handle_key_event(&mut app.ctx, &key(Key::Z));
    assert_eq!(last(&app), "Driver window down.");
    for _ in 0..20 {
        d.update_cab_audio(&mut app.ctx, 8.0);
    }
    assert_eq!(d.cab.windshield_issue(), GlassIssue::Frosting);
    assert_ne!(d.cab.windshield_glass(), Glass::Clear);
    assert_eq!(
        app.event_lines()
            .iter()
            .filter(|l| l.as_str() == "Windshield frosting.")
            .count(),
        1,
        "expected one frosting cue on window-down relapse: {:?}",
        app.event_lines()
    );
    assert!(
        audio
            .borrow()
            .played
            .iter()
            .any(|(k, ..)| k == FROST_CUE_KEY)
    );

    // Close the window -> Heat High clears it back to "Windshield clear."
    app.clear_speech();
    audio.borrow_mut().played.clear();
    d.handle_key_event(&mut app.ctx, &key(Key::Z));
    assert_eq!(last(&app), "Driver window up.");
    for _ in 0..30 {
        d.update_cab_audio(&mut app.ctx, 0.5);
    }
    assert_eq!(d.cab.windshield_glass(), Glass::Clear);
    assert_eq!(d.cab.windshield_issue(), GlassIssue::Clear);
    assert!(
        app.event_lines().iter().any(|l| l == "Windshield clear."),
        "expected clear cue after closing window: {:?}",
        app.event_lines()
    );
    assert!(
        audio
            .borrow()
            .played
            .iter()
            .any(|(k, ..)| k == GLASS_CLEAR_KEY)
    );
}

#[test]
fn test_cold_wet_weather_fogs_interior_cleared_by_heat_or_ac_and_keeps_outside_fog_truthful() {
    use ff_core::cab_sounds::{FOG_CUE_KEY, GLASS_CLEAR_KEY};
    use ff_core::sim::cab::{ClimateMode, FanSpeed, Glass, GlassIssue, Wipers};

    let mut app = TestApp::new();
    let clock = app.fake_pacer_clock();
    app.ctx.settings.auto_climate = false;
    app.ctx.settings.auto_wipers = false;
    let audio = app.record_audio();

    // Cold coastal Seattle winter (0 < T < 10 C).
    let mut d = dated_drive(&mut app, "seattle_wa_us", "portland_or_us", 15.0, 12.0);
    let temp_c = d.trip.weather.temperature_c().expect("temp present");
    assert!(
        (0.0..10.0).contains(&temp_c),
        "Seattle Jan expected 0..10 C for cold-wet interior fog, got {temp_c}"
    );
    d.trip.truck.start_engine();
    d.reset_cab_for_outside(&app.ctx);
    d.trip.weather.current = WeatherKind::Rain;
    // Wipers hold exterior glass clear so only interior fog obscures the windshield.
    d.cab.set_wipers(Wipers::Low);

    app.clear_speech();
    for _ in 0..24 {
        d.update_cab_audio(&mut app.ctx, 10.0);
        clock.advance(10.0);
    }
    assert_eq!(d.cab.windshield_issue(), GlassIssue::Fogging);
    assert_ne!(d.cab.windshield_glass(), Glass::Clear);
    assert_eq!(d.cab.windshield_status_line(), Some("Windshield: fogged"));
    assert_eq!(
        app.event_lines()
            .iter()
            .filter(|l| l.as_str() == "Windshield fogging.")
            .count(),
        1,
        "expected one fogging cue: {:?}",
        app.event_lines()
    );
    assert!(audio.borrow().played.iter().any(|(k, ..)| k == FOG_CUE_KEY));

    // Outside Fog stays truthful on V, and windshield fogged appends only when not clear.
    d.trip.weather.current = WeatherKind::Fog;
    app.clear_speech();
    d.handle_key_event(&mut app.ctx, &key(Key::V));
    let v_fog = last(&app);
    assert!(
        v_fog.to_lowercase().contains("fog"),
        "outside fog stays truthful: {v_fog}"
    );
    assert!(v_fog.ends_with("Windshield fogged."), "{v_fog}");

    // Clearing with Air Conditioning works for interior fog.
    d.trip.weather.current = WeatherKind::Rain;
    d.cab.mode = ClimateMode::AirConditioning;
    d.cab.fan = FanSpeed::High;
    app.clear_speech();
    audio.borrow_mut().played.clear();
    for _ in 0..20 {
        d.update_cab_audio(&mut app.ctx, 0.5);
        clock.advance(0.5);
    }
    assert_eq!(d.cab.windshield_glass(), Glass::Clear);
    assert_eq!(d.cab.windshield_fog(), 0.0);
    assert!(app.event_lines().iter().any(|l| l == "Windshield clear."));
    assert!(
        audio
            .borrow()
            .played
            .iter()
            .any(|(k, ..)| k == GLASS_CLEAR_KEY)
    );

    // Clear glass under outside Fog still reports outside fog truthfully with no Windshield line.
    d.trip.weather.current = WeatherKind::Fog;
    app.clear_speech();
    d.handle_key_event(&mut app.ctx, &key(Key::V));
    let v_clear_outside_fog = last(&app);
    assert!(
        v_clear_outside_fog.to_lowercase().contains("fog"),
        "outside fog stays truthful when clear: {v_clear_outside_fog}"
    );
    assert!(
        !v_clear_outside_fog.contains("Windshield"),
        "clear glass should omit windshield suffix: {v_clear_outside_fog}"
    );

    // Relapse with fan off (after simulated driving time passes pacer repeat window), then clear with Heat too.
    clock.advance(60.0);
    d.trip.weather.current = WeatherKind::Rain;
    d.cab.fan = FanSpeed::Off;
    for _ in 0..24 {
        d.update_cab_audio(&mut app.ctx, 10.0);
        clock.advance(10.0);
    }
    assert_eq!(d.cab.windshield_issue(), GlassIssue::Fogging);
    d.cab.mode = ClimateMode::Heat;
    d.cab.fan = FanSpeed::High;
    app.clear_speech();
    for _ in 0..20 {
        d.update_cab_audio(&mut app.ctx, 0.5);
        clock.advance(0.5);
    }
    assert_eq!(d.cab.windshield_glass(), Glass::Clear);
    assert!(app.event_lines().iter().any(|l| l == "Windshield clear."));
}

#[test]
fn test_frost_and_fog_verbosity_contract_speaks_standard_and_sound_only_on_quiet_or_urgent() {
    use ff_core::cab_sounds::{FOG_CUE_KEY, FROST_CUE_KEY, GLASS_CLEAR_KEY};
    use ff_core::sim::cab::{ClimateMode, FanSpeed, Wipers};

    for mode in ["standard", "quiet", "urgent_only"] {
        let mut app = TestApp::new();
        app.ctx.settings.driving_speech = mode.to_string();
        app.ctx.settings.auto_climate = false;
        app.ctx.settings.auto_wipers = false;
        let audio = app.record_audio();

        // Frost onset and clear in Fairbanks Jan.
        let mut d = jan_fairbanks_drive(&mut app);
        d.trip.truck.start_engine();
        d.reset_cab_for_outside(&app.ctx);
        app.clear_speech();
        audio.borrow_mut().played.clear();

        for _ in 0..16 {
            d.update_cab_audio(&mut app.ctx, 10.0);
        }
        assert!(
            audio.borrow().played.iter().any(|(k, ..)| k == FROST_CUE_KEY),
            "mode {mode}: expected frost cue sound"
        );
        if mode == "standard" {
            assert!(
                app.event_lines().iter().any(|l| l == "Windshield frosting."),
                "standard should speak frosting line"
            );
        } else {
            assert!(
                app.event_lines().is_empty() && app.main_lines().is_empty(),
                "mode {mode} must play cue sound only with zero speech: event={:?} main={:?}",
                app.event_lines(),
                app.main_lines()
            );
        }

        // Clear frost via Heat High.
        d.cab.mode = ClimateMode::Heat;
        d.cab.fan = FanSpeed::High;
        app.clear_speech();
        audio.borrow_mut().played.clear();
        for _ in 0..24 {
            d.update_cab_audio(&mut app.ctx, 0.5);
        }
        assert!(
            audio.borrow().played.iter().any(|(k, ..)| k == GLASS_CLEAR_KEY),
            "mode {mode}: expected glass_clear cue sound"
        );
        if mode == "standard" {
            assert!(app.event_lines().iter().any(|l| l == "Windshield clear."));
        } else {
            assert!(
                app.event_lines().is_empty() && app.main_lines().is_empty(),
                "mode {mode} clear must be sound-only"
            );
        }

        // Cold rain fog onset in Seattle Jan.
        let mut fog_drive = dated_drive(&mut app, "seattle_wa_us", "portland_or_us", 15.0, 12.0);
        fog_drive.trip.truck.start_engine();
        fog_drive.reset_cab_for_outside(&app.ctx);
        fog_drive.trip.weather.current = WeatherKind::Rain;
        fog_drive.cab.set_wipers(Wipers::Low);
        app.clear_speech();
        audio.borrow_mut().played.clear();
        for _ in 0..24 {
            fog_drive.update_cab_audio(&mut app.ctx, 10.0);
        }
        assert!(
            audio.borrow().played.iter().any(|(k, ..)| k == FOG_CUE_KEY),
            "mode {mode}: expected fog cue sound"
        );
        if mode == "standard" {
            assert!(app.event_lines().iter().any(|l| l == "Windshield fogging."));
        } else {
            assert!(
                app.event_lines().is_empty() && app.main_lines().is_empty(),
                "mode {mode} fog must be sound-only"
            );
        }
    }
}

#[test]
fn test_auto_climate_clears_and_prevents_frost_silently_and_no_fatigue_or_lane_keep_dropout() {
    use ff_core::models::co_driver::{self, PairingReason};
    use ff_core::sim::cab::{ClimateMode, FanSpeed, Glass, GlassIssue};
    use ff_core::sim::lane_keep_status::LaneKeepAvailability;
    use freight_fate::states::driving_team::{TeamDrive, TeamMode};

    let mut app = TestApp::new();
    app.ctx.settings.apply_driving_assistance_preset("all");
    assert!(app.ctx.settings.auto_climate);

    // Starts frosted while parked off; starting engine engages Heat automatically
    // without speaking "Heat." / "Fan high." confirmations, clears to Clear, and holds.
    let mut d = jan_fairbanks_drive(&mut app);
    assert_eq!(d.cab.windshield_glass(), Glass::Blocked);
    d.trip.truck.start_engine();
    app.clear_speech();

    for _ in 0..60 {
        d.update_cab_audio(&mut app.ctx, 0.5);
    }
    assert_eq!(d.cab.mode, ClimateMode::Heat);
    assert_ne!(d.cab.fan, FanSpeed::Off);
    assert_eq!(d.cab.windshield_glass(), Glass::Clear);
    assert_eq!(d.cab.windshield_issue(), GlassIssue::Clear);
    assert!(
        !app.main_lines()
            .iter()
            .any(|l| l.starts_with("Fan ") || l == "Heat."),
        "auto_climate should act quietly without confirmation chatter: {:?}",
        app.main_lines()
    );
    assert_eq!(d.lane_keep_availability, LaneKeepAvailability::Active);

    // Co-driver handover from balanced preset turns auto_climate on and restores false.
    app.ctx.settings.apply_driving_assistance_preset("balanced");
    assert!(!app.ctx.settings.auto_climate);
    let lou = co_driver::co_driver("lou").expect("Lou in cast");
    let mut team = TeamDrive::new(lou, PairingReason::Meridian);
    team.off_wheel_hos.sleep();
    d.team = Some(team);
    d.hand_wheel_to_co_driver(&mut app.ctx, TeamMode::RideAlong);
    assert!(app.ctx.settings.auto_climate);
    d.take_wheel_back(&mut app.ctx);
    assert!(!app.ctx.settings.auto_climate);

    // No fatigue penalty in sub-zero cold vs warm drive under identical movement and local hour.
    let mut cold_d = dated_drive(&mut app, "fairbanks_ak_us", "tok_ak_us", 15.0, 12.0);
    cold_d.trip.truck.start_engine();
    cold_d.trip.truck.velocity_mps = mph_to_mps(60.0);
    cold_d.update_hours_and_fatigue(&mut app.ctx, 5.0);
    let cold_fatigue = profile_of(&app.ctx).fatigue;

    let mut warm_d = dated_drive(&mut app, "fairbanks_ak_us", "tok_ak_us", 200.0, 12.0);
    warm_d.trip.truck.start_engine();
    warm_d.trip.truck.velocity_mps = mph_to_mps(60.0);
    warm_d.update_hours_and_fatigue(&mut app.ctx, 5.0);
    let warm_fatigue = profile_of(&app.ctx).fatigue;
    assert!(
        (cold_fatigue - warm_fatigue).abs() < 1e-9,
        "cab cold must not add fatigue: cold {cold_fatigue} vs warm {warm_fatigue}"
    );
}

#[test]
fn test_drive_view_captures_frost_and_fog_levels_and_visibility() {
    use ff_core::sim::cab::{Glass, GlassIssue};
    use freight_fate::visuals::scene_drive::DriveView;

    let mut app = TestApp::new();
    let mut d = jan_fairbanks_drive(&mut app);
    let frosted_view = DriveView::capture(&d, &app.ctx);
    assert_eq!(frosted_view.hud.glass, Glass::Blocked);
    assert_eq!(frosted_view.hud.glass_issue, GlassIssue::Frosting);
    assert!(frosted_view.hud.frost_level >= 0.75);
    assert_eq!(frosted_view.hud.fog_level, 0.0);

    d.cab.set_windshield_clarity(1.0);
    let clear_view = DriveView::capture(&d, &app.ctx);
    assert_eq!(clear_view.hud.glass, Glass::Clear);
    assert_eq!(clear_view.hud.glass_issue, GlassIssue::Clear);
    assert_eq!(clear_view.hud.frost_level, 0.0);
    assert!(frosted_view.weather.visibility_ft < clear_view.weather.visibility_ft * 0.1);

    d.cab.set_windshield_issue(GlassIssue::Fogging);
    let fogged_view = DriveView::capture(&d, &app.ctx);
    assert_eq!(fogged_view.hud.glass_issue, GlassIssue::Fogging);
    assert!(fogged_view.hud.fog_level >= 0.75);
    assert!(fogged_view.weather.visibility_ft < clear_view.weather.visibility_ft * 0.1);
}
