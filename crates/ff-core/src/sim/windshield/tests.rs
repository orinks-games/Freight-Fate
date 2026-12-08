use super::*;

fn input(
    weather: WeatherKind,
    speed_mps: f64,
    outside_temp_c: Option<f64>,
    engine_on: bool,
    fan: FanSpeed,
    mode: ClimateMode,
    window_open: bool,
) -> WindshieldInput {
    WindshieldInput {
        weather,
        speed_mps,
        outside_temp_c,
        engine_on,
        fan,
        mode,
        window_open,
    }
}

#[test]
fn wipers_cycle_and_speak_exact_two_word_confirmations() {
    let mut w = Wipers::Off;
    let expected = [
        (Wipers::Intermittent, "Wipers intermittent.", "intermittent"),
        (Wipers::Low, "Wipers low.", "low"),
        (Wipers::High, "Wipers high.", "high"),
        (Wipers::Off, "Wipers off.", "off"),
    ];
    for (want, line, tag) in expected {
        w = w.next();
        assert_eq!(w, want);
        assert_eq!(w.spoken_confirmation(), line);
        assert_eq!(w.name(), tag);
        assert_eq!(Wipers::from_tag(tag), Some(want));
    }
    assert_eq!(Wipers::from_tag("fast"), None);
}

#[test]
fn glass_transition_table() {
    use Glass::*;
    use GlassEvent::*;
    let rows: [(Glass, GlassEvent, Glass); 16] = [
        (Clear, Clarity(1.0), Clear),
        (Clear, Clarity(GLASS_HAZY_BELOW), Clear),
        (Clear, Clarity(GLASS_HAZY_BELOW - 0.01), Hazy),
        (Clear, Clarity(GLASS_BLOCKED_BELOW - 0.01), Blocked),
        (Hazy, Clarity(GLASS_HAZY_BELOW + 0.02), Hazy), // hysteresis holds Hazy
        (Hazy, Clarity(GLASS_HAZY_BELOW + GLASS_HYSTERESIS), Clear),
        (Hazy, Clarity(GLASS_BLOCKED_BELOW), Hazy),
        (Hazy, Clarity(GLASS_BLOCKED_BELOW - 0.01), Blocked),
        (Blocked, Clarity(GLASS_BLOCKED_BELOW + 0.02), Blocked), // hysteresis holds Blocked
        (
            Blocked,
            Clarity(GLASS_BLOCKED_BELOW + GLASS_HYSTERESIS),
            Hazy,
        ),
        (Blocked, Clarity(GLASS_HAZY_BELOW + GLASS_HYSTERESIS), Clear),
        (Blocked, Clarity(-0.5), Blocked),
        (Clear, Clarity(1.5), Clear),
        (Clear, Stage(Blocked), Blocked),
        (Blocked, Stage(Hazy), Hazy),
        (Hazy, Stage(Clear), Clear),
    ];
    for (from, event, to) in rows {
        assert_eq!(from.next(event), to, "{from:?} on {event:?}");
    }
    assert_eq!(
        [Clear, Hazy, Blocked].map(Glass::name),
        ["clear", "hazy", "blocked"]
    );
    assert_eq!(Glass::from_tag("hazy"), Some(Hazy));
    assert_eq!(Glass::from_tag("frosted"), None);
}

#[test]
fn glass_issue_and_transition_cue_table() {
    use GlassIssue::*;
    use GlassIssueEvent::*;

    let rows: [(GlassIssue, GlassIssueEvent, GlassIssue, Option<GlassCue>); 19] = [
        (
            Clear,
            Update {
                glass: Glass::Clear,
                wet_clarity: 1.0,
                fog_level: 0.0,
                frost_level: 0.0,
            },
            Clear,
            None,
        ),
        (
            Clear,
            Update {
                glass: Glass::Hazy,
                wet_clarity: 0.60,
                fog_level: 0.0,
                frost_level: 0.0,
            },
            Wet,
            None,
        ),
        (
            Wet,
            Update {
                glass: Glass::Clear,
                wet_clarity: 0.80,
                fog_level: 0.0,
                frost_level: 0.0,
            },
            Clear,
            None,
        ),
        (
            Clear,
            Update {
                glass: Glass::Hazy,
                wet_clarity: 1.0,
                fog_level: 0.35,
                frost_level: 0.0,
            },
            Fogging,
            Some(GlassCue::Fogging),
        ),
        (
            Fogging,
            Update {
                glass: Glass::Blocked,
                wet_clarity: 1.0,
                fog_level: 0.70,
                frost_level: 0.0,
            },
            Fogging,
            None,
        ),
        // Clearing hysteresis band (fog 0.28 leaves glass Hazy): stays Fogging, no double cue.
        (
            Fogging,
            Update {
                glass: Glass::Hazy,
                wet_clarity: 1.0,
                fog_level: 0.28,
                frost_level: 0.0,
            },
            Fogging,
            None,
        ),
        // Leftover fog under clear glass holds the issue: no clear cue yet.
        (
            Fogging,
            Update {
                glass: Glass::Clear,
                wet_clarity: 1.0,
                fog_level: 0.20,
                frost_level: 0.0,
            },
            Fogging,
            None,
        ),
        // Once the layer is gone, the clear cue plays.
        (
            Fogging,
            Update {
                glass: Glass::Clear,
                wet_clarity: 1.0,
                fog_level: 0.0,
                frost_level: 0.0,
            },
            Clear,
            Some(GlassCue::Clear),
        ),
        (
            Clear,
            Update {
                glass: Glass::Hazy,
                wet_clarity: 1.0,
                fog_level: 0.0,
                frost_level: 0.35,
            },
            Frosting,
            Some(GlassCue::Frosting),
        ),
        (
            Frosting,
            Update {
                glass: Glass::Blocked,
                wet_clarity: 1.0,
                fog_level: 0.0,
                frost_level: 0.90,
            },
            Frosting,
            None,
        ),
        // Clearing hysteresis band (frost 0.28 leaves glass Hazy): stays Frosting.
        (
            Frosting,
            Update {
                glass: Glass::Hazy,
                wet_clarity: 1.0,
                fog_level: 0.0,
                frost_level: 0.28,
            },
            Frosting,
            None,
        ),
        // Leftover frost under clear glass holds the issue: no clear cue yet.
        (
            Frosting,
            Update {
                glass: Glass::Clear,
                wet_clarity: 1.0,
                fog_level: 0.0,
                frost_level: 0.20,
            },
            Frosting,
            None,
        ),
        // Once the layer is gone, the clear cue plays.
        (
            Frosting,
            Update {
                glass: Glass::Clear,
                wet_clarity: 1.0,
                fog_level: 0.0,
                frost_level: 0.0,
            },
            Clear,
            Some(GlassCue::Clear),
        ),
        // Frosting takes priority over Fogging and Wet when active.
        (
            Fogging,
            Update {
                glass: Glass::Blocked,
                wet_clarity: 0.20,
                fog_level: 0.50,
                frost_level: 0.40,
            },
            Frosting,
            Some(GlassCue::Frosting),
        ),
        // Fogging takes priority over Wet when active.
        (
            Wet,
            Update {
                glass: Glass::Blocked,
                wet_clarity: 0.40,
                fog_level: 0.40,
                frost_level: 0.0,
            },
            Fogging,
            Some(GlassCue::Fogging),
        ),
        // Frost melts while exterior rain still obscures glass: moves Frosting -> Wet silently.
        (
            Frosting,
            Update {
                glass: Glass::Hazy,
                wet_clarity: 0.50,
                fog_level: 0.0,
                frost_level: 0.0,
            },
            Wet,
            None,
        ),
        (Clear, Stage(Frosting), Frosting, Some(GlassCue::Frosting)),
        (Frosting, Stage(Fogging), Fogging, Some(GlassCue::Fogging)),
        (Fogging, Stage(Clear), Clear, Some(GlassCue::Clear)),
    ];

    for (from, event, want_to, want_cue) in rows {
        let to = from.next(event);
        assert_eq!(to, want_to, "{from:?} on {event:?}");
        assert_eq!(
            GlassIssue::transition_cue(from, to),
            want_cue,
            "{from:?} -> {to:?}"
        );
    }

    assert_eq!(
        [Clear, Wet, Fogging, Frosting].map(GlassIssue::name),
        ["clear", "wet", "fogging", "frosting"]
    );
    assert_eq!(GlassIssue::from_tag("frosting"), Some(Frosting));
    assert_eq!(GlassIssue::from_tag("fogging"), Some(Fogging));
    assert_eq!(GlassIssue::from_tag("ice"), None);
    assert_eq!(GlassCue::Frosting.spoken_line(), "Windshield frosting.");
    assert_eq!(GlassCue::Frosting.sound_key(), FROST_CUE_KEY);
    assert_eq!(GlassCue::Fogging.spoken_line(), "Windshield fogging.");
    assert_eq!(GlassCue::Fogging.sound_key(), FOG_CUE_KEY);
    assert_eq!(GlassCue::Clear.spoken_line(), "Windshield clear.");
    assert_eq!(GlassCue::Clear.sound_key(), GLASS_CLEAR_KEY);
}

#[test]
fn wetting_and_matching_wiper_rates_balance_across_weather_kinds() {
    for dry in [
        WeatherKind::Clear,
        WeatherKind::Cloudy,
        WeatherKind::Fog,
        WeatherKind::Wind,
    ] {
        assert_eq!(wetting_rate_per_s(dry, 30.0), 0.0);
        assert_eq!(Wipers::recommended_for(dry), Wipers::Off);
    }

    // Faster road speed increases wetting.
    for wet in [
        WeatherKind::Snow,
        WeatherKind::Ice,
        WeatherKind::Rain,
        WeatherKind::HeavyRain,
        WeatherKind::Thunderstorm,
    ] {
        let parked = wetting_rate_per_s(wet, 0.0);
        let highway = wetting_rate_per_s(wet, CLARITY_SPEED_REF_MPS);
        assert!(
            parked > 0.0 && highway > parked,
            "{wet:?}: {parked} vs {highway}"
        );
        let rec = Wipers::recommended_for(wet);
        assert!(
            rec.clearing_rate_per_s() > highway,
            "recommended {rec:?} ({}) must outpace {wet:?} ({highway})",
            rec.clearing_rate_per_s()
        );
    }

    // Undersized wipers lose clarity at highway speed in rain/heavy rain.
    assert!(
        Wipers::Intermittent.clearing_rate_per_s()
            < wetting_rate_per_s(WeatherKind::Rain, CLARITY_SPEED_REF_MPS)
    );
    assert!(
        Wipers::Low.clearing_rate_per_s()
            < wetting_rate_per_s(WeatherKind::HeavyRain, CLARITY_SPEED_REF_MPS)
    );
}

#[test]
fn windshield_steps_clarity_and_emits_wet_and_dry_passes() {
    let mut ws = Windshield::new();
    assert_eq!(ws.status_line(), None);
    assert_eq!(ws.weather_suffix(WeatherKind::HeavyRain), None);

    // Dry glass reads dry to the blades when the engine runs (using warm weather >= 10 C
    // so cold-rain fog doesn't mix with exterior rain assertions).
    assert_eq!(ws.step_wipers(), "Wipers intermittent.");
    let dry_off = ws.step(
        input(
            WeatherKind::Clear,
            25.0,
            Some(20.0),
            false,
            FanSpeed::Off,
            ClimateMode::AirConditioning,
            false,
        ),
        1.0,
    );
    assert_eq!(
        dry_off.arm,
        WiperArm::Parked,
        "wipers do not move with engine off"
    );
    let dry_on = ws.step(
        input(
            WeatherKind::Clear,
            25.0,
            Some(20.0),
            true,
            FanSpeed::Off,
            ClimateMode::AirConditioning,
            false,
        ),
        0.1,
    );
    assert!(dry_on.arm.is_sweeping());
    assert_eq!(dry_on.edges.relays, 1, "intermittent starts with the relay");
    assert_eq!(dry_on.dryness, 1.0, "dry glass");

    // Heavy rain with wipers off drops Clear -> Hazy -> Blocked.
    ws.set_wipers(Wipers::Off);
    for _ in 0..4 {
        ws.step(
            input(
                WeatherKind::HeavyRain,
                30.0,
                Some(15.0),
                true,
                FanSpeed::Off,
                ClimateMode::Heat,
                false,
            ),
            1.0,
        );
    }
    assert_eq!(ws.glass(), Glass::Hazy);
    assert_eq!(ws.status_line(), Some("Windshield: hazy"));
    assert_eq!(
        ws.weather_suffix(WeatherKind::HeavyRain),
        Some("Windshield hazy.")
    );
    for _ in 0..4 {
        ws.step(
            input(
                WeatherKind::HeavyRain,
                30.0,
                Some(15.0),
                true,
                FanSpeed::Off,
                ClimateMode::Heat,
                false,
            ),
            1.0,
        );
    }
    assert_eq!(ws.glass(), Glass::Blocked);
    assert_eq!(ws.status_line(), Some("Windshield: blocked"));
    assert_eq!(
        ws.weather_suffix(WeatherKind::HeavyRain),
        Some("Windshield blocked by rain.")
    );
    assert_eq!(
        ws.weather_suffix(WeatherKind::Snow),
        Some("Windshield blocked by snow.")
    );

    // High wipers emit WetSwipe and restore Clear in heavy rain.
    ws.set_wipers(Wipers::High);
    let first_wet = ws.step(
        input(
            WeatherKind::HeavyRain,
            30.0,
            Some(15.0),
            true,
            FanSpeed::Off,
            ClimateMode::Heat,
            false,
        ),
        0.1,
    );
    assert!(first_wet.arm.is_sweeping());
    assert_eq!(first_wet.dryness, 0.0, "wet glass");
    assert_eq!(
        first_wet.rain_glass.map(|r| r.0),
        Some(RAIN_GLASS_MEDIUM_KEY)
    );
    for _ in 0..10 {
        ws.step(
            input(
                WeatherKind::HeavyRain,
                30.0,
                Some(15.0),
                true,
                FanSpeed::Off,
                ClimateMode::Heat,
                false,
            ),
            1.0,
        );
    }
    assert_eq!(ws.glass(), Glass::Clear);
    assert!((ws.clarity() - 1.0).abs() < 1e-6);
}

#[test]
fn frost_builds_below_freezing_faster_and_thicker_below_zero_f_and_resists_ac() {
    assert_eq!(frost_build_rate_per_s(0.0), 0.0);
    assert_eq!(frost_cap(0.0), 0.0);
    let mild_rate = frost_build_rate_per_s(-5.0);
    let deep_rate = frost_build_rate_per_s(-25.0);
    assert!(mild_rate > 0.0 && deep_rate > mild_rate);
    assert!(frost_cap(-25.0) > frost_cap(-5.0));

    // Mild freezing (-5 C) builds up to FROST_CAP_MILD with fan off or on AC.
    let mut mild = Windshield::new();
    let mut cues = Vec::new();
    for _ in 0..25 {
        let step = mild.step(
            input(
                WeatherKind::Clear,
                0.0,
                Some(-5.0),
                true,
                FanSpeed::High,
                ClimateMode::AirConditioning,
                false,
            ),
            15.0,
        );
        if let Some(cue) = step.cue {
            cues.push(cue);
        }
    }
    assert_eq!(cues, vec![GlassCue::Frosting]);
    assert_eq!(mild.glass(), Glass::Blocked);
    assert_eq!(mild.issue(), GlassIssue::Frosting);
    assert!((mild.frost_level() - FROST_CAP_MILD).abs() < 1e-9);
    assert_eq!(mild.status_line(), Some("Windshield: frosted"));
    assert_eq!(
        mild.weather_suffix(WeatherKind::Clear),
        Some("Windshield frosted.")
    );

    // Below 0 F (-25 C) builds faster and reaches thicker FROST_CAP_DEEP_COLD.
    let mut deep = Windshield::new();
    let mut mild_check = Windshield::new();
    for _ in 0..4 {
        deep.step(
            input(
                WeatherKind::Clear,
                0.0,
                Some(-25.0),
                false,
                FanSpeed::Off,
                ClimateMode::Heat,
                false,
            ),
            1.0,
        );
        mild_check.step(
            input(
                WeatherKind::Clear,
                0.0,
                Some(-5.0),
                false,
                FanSpeed::Off,
                ClimateMode::Heat,
                false,
            ),
            1.0,
        );
    }
    assert!(deep.frost_level() > mild_check.frost_level());
    for _ in 0..20 {
        deep.step(
            input(
                WeatherKind::Clear,
                0.0,
                Some(-25.0),
                false,
                FanSpeed::Off,
                ClimateMode::Heat,
                false,
            ),
            15.0,
        );
    }
    assert!((deep.frost_level() - FROST_CAP_DEEP_COLD).abs() < 1e-9);
}

#[test]
fn heat_clears_frost_by_fan_speed_requires_engine_and_relapses_when_window_opens() {
    assert!(frost_clear_rate_per_s(FanSpeed::Low) < frost_clear_rate_per_s(FanSpeed::Medium));
    assert!(frost_clear_rate_per_s(FanSpeed::Medium) < frost_clear_rate_per_s(FanSpeed::High));

    // Engine off with Heat High does NOT clear frost.
    let mut ws = Windshield::cold_start_frosted(-25.0);
    assert_eq!(ws.glass(), Glass::Blocked);
    assert_eq!(ws.issue(), GlassIssue::Frosting);
    let step_off = ws.step(
        input(
            WeatherKind::Clear,
            0.0,
            Some(-25.0),
            false,
            FanSpeed::High,
            ClimateMode::Heat,
            false,
        ),
        2.0,
    );
    assert_eq!(step_off.cue, None);
    assert!((ws.frost_level() - FROST_CAP_DEEP_COLD).abs() < 1e-9);

    // Heat clearing rate scales with fan speed.
    let mut low = Windshield::cold_start_frosted(-20.0);
    let mut high = Windshield::cold_start_frosted(-20.0);
    low.step(
        input(
            WeatherKind::Clear,
            20.0,
            Some(-20.0),
            true,
            FanSpeed::Low,
            ClimateMode::Heat,
            false,
        ),
        2.0,
    );
    high.step(
        input(
            WeatherKind::Clear,
            20.0,
            Some(-20.0),
            true,
            FanSpeed::High,
            ClimateMode::Heat,
            false,
        ),
        2.0,
    );
    assert!(high.frost_level() < low.frost_level());
    // Heavy cold-start frost clears gradually rather than almost instantly on High.
    high.step(
        input(
            WeatherKind::Clear,
            20.0,
            Some(-20.0),
            true,
            FanSpeed::High,
            ClimateMode::Heat,
            false,
        ),
        3.0,
    );
    assert_ne!(
        high.glass(),
        Glass::Clear,
        "deep cold-start frost should not clear within 5s on High"
    );

    // Finish clearing -> emits GlassCue::Clear once.
    let mut cues = Vec::new();
    for _ in 0..12 {
        if let Some(cue) = high
            .step(
                input(
                    WeatherKind::Clear,
                    20.0,
                    Some(-20.0),
                    true,
                    FanSpeed::High,
                    ClimateMode::Heat,
                    false,
                ),
                1.0,
            )
            .cue
        {
            cues.push(cue);
        }
    }
    assert_eq!(cues, vec![GlassCue::Clear]);
    assert_eq!(high.glass(), Glass::Clear);
    assert_eq!(high.issue(), GlassIssue::Clear);
    assert_eq!(high.frost_level(), 0.0);
    assert_eq!(high.status_line(), None);
    assert_eq!(high.weather_suffix(WeatherKind::Clear), None);

    // Opening the driver window below freezing lets frost return even with Heat High.
    cues.clear();
    for _ in 0..10 {
        if let Some(cue) = high
            .step(
                input(
                    WeatherKind::Clear,
                    20.0,
                    Some(-20.0),
                    true,
                    FanSpeed::High,
                    ClimateMode::Heat,
                    true,
                ),
                12.0,
            )
            .cue
        {
            cues.push(cue);
        }
    }
    assert_eq!(cues, vec![GlassCue::Frosting]);
    assert_ne!(high.glass(), Glass::Clear);

    // Closing the window lets Heat clear it back to GlassCue::Clear.
    cues.clear();
    for _ in 0..14 {
        if let Some(cue) = high
            .step(
                input(
                    WeatherKind::Clear,
                    20.0,
                    Some(-20.0),
                    true,
                    FanSpeed::High,
                    ClimateMode::Heat,
                    false,
                ),
                1.0,
            )
            .cue
        {
            cues.push(cue);
        }
    }
    assert_eq!(cues, vec![GlassCue::Clear]);
    assert_eq!(high.glass(), Glass::Clear);
}

#[test]
fn interior_fog_builds_in_cold_wet_weather_and_clears_with_heat_or_ac() {
    assert!(fog_build_rate_per_s(WeatherKind::Rain, Some(5.0)) > 0.0);
    assert!(fog_build_rate_per_s(WeatherKind::HeavyRain, Some(5.0)) > 0.0);
    assert!(fog_build_rate_per_s(WeatherKind::Thunderstorm, Some(5.0)) > 0.0);
    assert!(fog_build_rate_per_s(WeatherKind::Snow, Some(5.0)) > 0.0);
    assert!(fog_build_rate_per_s(WeatherKind::Ice, Some(5.0)) > 0.0);
    assert!(fog_build_rate_per_s(WeatherKind::Fog, Some(5.0)) > 0.0);
    assert_eq!(fog_build_rate_per_s(WeatherKind::Clear, Some(5.0)), 0.0);
    assert_eq!(fog_build_rate_per_s(WeatherKind::Rain, Some(10.0)), 0.0);

    // Cold outside fog (< 10 C, fan off) triggers GlassCue::Fogging and keeps fog issue.
    let mut ws = Windshield::new();
    let mut cues = Vec::new();
    for _ in 0..12 {
        if let Some(cue) = ws
            .step(
                input(
                    WeatherKind::Fog,
                    15.0,
                    Some(5.0),
                    true,
                    FanSpeed::Off,
                    ClimateMode::Heat,
                    false,
                ),
                20.0,
            )
            .cue
        {
            cues.push(cue);
        }
    }
    assert_eq!(cues, vec![GlassCue::Fogging]);
    assert_eq!(ws.issue(), GlassIssue::Fogging);
    assert_ne!(ws.glass(), Glass::Clear);
    assert_eq!(ws.status_line(), Some("Windshield: fogged"));
    assert_eq!(
        ws.weather_suffix(WeatherKind::Fog),
        Some("Windshield fogged.")
    );

    // Air conditioning clears interior fog (unlike frost).
    cues.clear();
    for _ in 0..10 {
        if let Some(cue) = ws
            .step(
                input(
                    WeatherKind::Fog,
                    15.0,
                    Some(5.0),
                    true,
                    FanSpeed::Medium,
                    ClimateMode::AirConditioning,
                    false,
                ),
                1.0,
            )
            .cue
        {
            cues.push(cue);
        }
    }
    assert_eq!(cues, vec![GlassCue::Clear]);
    assert_eq!(ws.glass(), Glass::Clear);
    assert_eq!(ws.fog_level(), 0.0);

    // Heat also clears cold-wet interior fog scaled by fan speed.
    let mut slow = Windshield::new();
    slow.set_issue(GlassIssue::Fogging);
    let mut fast = slow.clone();
    slow.step(
        input(
            WeatherKind::Rain,
            15.0,
            Some(5.0),
            true,
            FanSpeed::Low,
            ClimateMode::Heat,
            false,
        ),
        2.0,
    );
    fast.step(
        input(
            WeatherKind::Rain,
            15.0,
            Some(5.0),
            true,
            FanSpeed::High,
            ClimateMode::Heat,
            false,
        ),
        2.0,
    );
    assert!(fast.fog_level() < slow.fog_level());
}

#[test]
fn wipers_never_clear_frost_or_interior_fog() {
    let mut frosted = Windshield::cold_start_frosted(-15.0);
    frosted.set_wipers(Wipers::High);
    let initial_frost = frosted.frost_level();
    let step = frosted.step(
        input(
            WeatherKind::Clear,
            20.0,
            Some(-15.0),
            true,
            FanSpeed::Off,
            ClimateMode::Heat,
            false,
        ),
        1.0,
    );
    assert_eq!(step.dryness, 1.0);
    assert!(frosted.frost_level() >= initial_frost);
    assert_eq!(frosted.glass(), Glass::Blocked);

    let mut fogged = Windshield::new();
    fogged.set_issue(GlassIssue::Fogging);
    fogged.set_wipers(Wipers::High);
    let initial_fog = fogged.fog_level();
    let step = fogged.step(
        input(
            WeatherKind::Fog,
            20.0,
            Some(4.0),
            true,
            FanSpeed::Off,
            ClimateMode::Heat,
            false,
        ),
        1.0,
    );
    assert_eq!(step.dryness, 1.0);
    assert!(fogged.fog_level() >= initial_fog);
    assert_eq!(fogged.glass(), Glass::Blocked);
}

#[test]
fn recommended_climate_picks_heat_and_fan_by_condition() {
    assert_eq!(
        recommended_climate(Some(-25.0), WeatherKind::Clear, 0.9, 0.0),
        Some((ClimateMode::Heat, FanSpeed::High))
    );
    assert_eq!(
        recommended_climate(Some(-25.0), WeatherKind::Clear, 0.0, 0.0),
        Some((ClimateMode::Heat, FanSpeed::Medium))
    );
    assert_eq!(
        recommended_climate(Some(-5.0), WeatherKind::Clear, 0.0, 0.0),
        Some((ClimateMode::Heat, FanSpeed::Low))
    );
    assert_eq!(
        recommended_climate(Some(6.0), WeatherKind::Rain, 0.0, 0.5),
        Some((ClimateMode::Heat, FanSpeed::Medium))
    );
    assert_eq!(
        recommended_climate(Some(6.0), WeatherKind::Clear, 0.0, 0.0),
        None
    );
    assert_eq!(
        recommended_climate(Some(15.0), WeatherKind::Rain, 0.0, 0.0),
        None
    );
}

#[test]
fn intermittent_cadence_scales_with_speed_and_snow_keeps_rain_bed_silent() {
    let parked = intermittent_spacing_s(0.0);
    let fast = intermittent_spacing_s(30.0);
    assert!(parked > fast);
    assert_eq!(rain_glass_bed(WeatherKind::Snow, 25.0), None);
    assert_eq!(rain_glass_bed(WeatherKind::Clear, 25.0), None);
    assert!(rain_glass_bed(WeatherKind::Rain, 25.0).is_some());
}

#[test]
fn visibility_and_lane_blur_helpers_follow_clarity() {
    assert_eq!(effective_driver_visibility_mi(10.0, 1.0), 10.0);
    assert_eq!(effective_driver_visibility_mi(10.0, GLASS_HAZY_BELOW), 10.0);
    let hazy_vis = effective_driver_visibility_mi(10.0, 0.35);
    assert!(hazy_vis < 10.0 && hazy_vis > GLASS_BLOCKED_VIS_MI);
    assert!((effective_driver_visibility_mi(10.0, 0.0) - GLASS_BLOCKED_VIS_MI).abs() < 1e-9);
    assert_eq!(effective_driver_visibility_mi(0.2, 0.0), 0.2);

    assert_eq!(lane_bed_blur_factor(1.0), 0.0);
    assert_eq!(lane_bed_blur_factor(0.0), 1.0);
    assert!(blur_lane_pan(0.8, 1.0) < 0.8);
    assert!(
        (blur_lane_pan(0.8, 1.0) - 0.8 * LANE_PAN_BLUR_FLOOR).abs() < 1e-12,
        "got {}",
        blur_lane_pan(0.8, 1.0)
    );
    assert_eq!(blur_lane_pan(-0.0, 1.0).to_bits(), 0.0f64.to_bits());
    assert!(blur_lane_guide_gain(0.35, 1.0) < 0.35);

    // Wiping off the last of the moisture is still wet glass; the blade
    // dries over the next few sweeps.
    let mut finish = Windshield::new();
    finish.set_clarity(0.97);
    finish.set_wipers(Wipers::Low);
    let clearing = finish.step(
        input(
            WeatherKind::Clear,
            25.0,
            Some(20.0),
            true,
            FanSpeed::Off,
            ClimateMode::AirConditioning,
            false,
        ),
        0.5,
    );
    assert_eq!(clearing.dryness, 0.0);
    assert_eq!(finish.clarity(), 1.0);
    let dry_after = finish.step(
        input(
            WeatherKind::Clear,
            25.0,
            Some(20.0),
            true,
            FanSpeed::Off,
            ClimateMode::AirConditioning,
            false,
        ),
        WIPER_LOW_SWEEP_S,
    );
    // Mid-sweep the blade dries gradually rather than jumping...
    assert!(
        dry_after.dryness > 0.0 && dry_after.dryness < 1.0,
        "{}",
        dry_after.dryness
    );
    // ...and a few sweeps later it runs on dry glass.
    let mut dryness = dry_after.dryness;
    for _ in 0..3 {
        dryness = finish
            .step(
                input(
                    WeatherKind::Clear,
                    25.0,
                    Some(20.0),
                    true,
                    FanSpeed::Off,
                    ClimateMode::AirConditioning,
                    false,
                ),
                WIPER_LOW_SWEEP_S,
            )
            .dryness;
    }
    assert_eq!(dryness, 1.0);
}

#[test]
fn clear_cue_waits_for_bare_glass_so_frost_and_fog_do_not_snap_back() {
    // Heat High on a deep-cold start: the glass reads clear well before the frost
    // is gone, but "Windshield clear." waits for bare glass.
    let mut ws = Windshield::cold_start_frosted(-20.0);
    let heat = |window_open| {
        input(
            WeatherKind::Clear,
            0.0,
            Some(-20.0),
            true,
            FanSpeed::High,
            ClimateMode::Heat,
            window_open,
        )
    };
    let mut saw_clear_glass_with_frost = false;
    let mut cleared = false;
    for _ in 0..40 {
        let step = ws.step(heat(false), 0.5);
        if ws.glass() == Glass::Clear && ws.frost_level() > 0.0 {
            saw_clear_glass_with_frost = true;
            assert_eq!(step.cue, None, "clear cue over leftover frost");
            assert_eq!(ws.issue(), GlassIssue::Frosting);
            assert_eq!(ws.status_line(), None);
        }
        if step.cue == Some(GlassCue::Clear) {
            assert_eq!(ws.frost_level(), 0.0);
            cleared = true;
            break;
        }
    }
    assert!(saw_clear_glass_with_frost && cleared);

    // Opening the window right after the cue: a minute later the glass is still clear.
    let mut cues = Vec::new();
    for _ in 0..60 {
        cues.extend(ws.step(heat(true), 1.0).cue);
    }
    assert!(cues.is_empty(), "frost came back within a minute: {cues:?}");
    assert_eq!(ws.glass(), Glass::Clear);

    // Interior fog: the fan clears it to bare glass before the clear cue.
    let mut fogged = Windshield::new();
    fogged.set_fog(FOG_CAP);
    fogged.set_issue(GlassIssue::Fogging);
    let mut clear_at = None;
    for _ in 0..40 {
        let step = fogged.step(
            input(
                WeatherKind::Clear,
                15.0,
                Some(5.0),
                true,
                FanSpeed::Low,
                ClimateMode::Heat,
                false,
            ),
            0.5,
        );
        if step.cue == Some(GlassCue::Clear) {
            clear_at = Some(fogged.fog_level());
            break;
        }
    }
    assert_eq!(clear_at, Some(0.0));
}
