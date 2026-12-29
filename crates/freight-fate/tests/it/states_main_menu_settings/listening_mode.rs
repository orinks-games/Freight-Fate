use super::*;
use ff_core::settings::ListeningMode;
use freight_fate::states::base::InputEvent;
use freight_fate::states::driving_pause_states::PauseMenuState;

#[test]
fn listening_mode_applies_while_paused_and_saves_without_playing_a_preview() {
    let mut app = TestApp::new();
    crate::states_driving_menus_support::a_drive(&mut app);
    app.handle_event(&InputEvent::key(Key::Escape));
    assert!(is::<PauseMenuState>(&app));
    let audio = app.record_audio();
    app.ctx.settings.event_speech_pan = -0.4;
    app.ctx.apply_volumes();
    select::<PauseMenuState>(&mut app, "Settings");
    select::<SettingsState>(&mut app, "Audio");
    move_to::<Cat>(&mut app, "Listening mode");
    assert_eq!(current_label::<Cat>(&app), "Listening mode: Headphones");

    key(&mut app, Key::Right);
    assert_eq!(current_label::<Cat>(&app), "Listening mode: Speakers");
    key(&mut app, Key::Return);
    assert_eq!(current_label::<Cat>(&app), "Listening mode: Mono");
    assert_eq!(Settings::load().listening_mode(), ListeningMode::Mono);
    assert_eq!(Settings::load().event_speech_pan, -0.4);
    assert_eq!(app.speech().event_pan_calls().last(), Some(&0.0));
    assert!(app
        .main_lines()
        .iter()
        .any(|line| line.contains("Listening mode: Mono")));
    assert_eq!(
        audio.borrow().listening_modes,
        [
            ListeningMode::Headphones,
            ListeningMode::Speakers,
            ListeningMode::Mono
        ]
    );
    assert!(!audio
        .borrow()
        .played
        .iter()
        .any(|(key, ..)| key.starts_with("traffic/listen_")));

    let settings = app.state().expect("audio settings open");
    settings.borrow_mut().handle_controller(
        &mut app.ctx,
        &InputEvent::button(freight_fate::controller::ControllerButton::DPadLeft),
    );
    assert_eq!(current_label::<Cat>(&app), "Listening mode: Speakers");
    assert_eq!(app.speech().event_pan_calls().last(), Some(&-0.4));
    assert_eq!(
        audio.borrow().listening_modes.last(),
        Some(&ListeningMode::Speakers)
    );

    key(&mut app, Key::Escape);
    key(&mut app, Key::Escape);
    assert!(is::<PauseMenuState>(&app));
}

#[test]
fn listening_preview_is_explicit_and_uses_one_centered_clip_per_mode() {
    use freight_fate::touch::Gesture;

    for (mode, preview) in [
        (ListeningMode::Headphones, "traffic/listen_headphones"),
        (ListeningMode::Speakers, "traffic/listen_speakers"),
        (ListeningMode::Mono, "traffic/listen_speakers"),
    ] {
        let mut app = TestApp::new();
        app.ctx.settings.set_listening_mode(mode);
        let audio = app.record_audio();
        open_settings_category(&mut app, "Audio");
        move_to::<Cat>(&mut app, "Test listening mode");
        key(&mut app, Key::Right);
        key(&mut app, Key::Left);
        assert!(!audio
            .borrow()
            .played
            .iter()
            .any(|(key, ..)| key.starts_with("traffic/listen_")));
        if mode == ListeningMode::Mono {
            app.dispatch_gesture(Gesture::KeyboardDisconnected);
            app.dispatch_gesture(Gesture::Tap);
        } else {
            key(&mut app, Key::Return);
        }
        key(&mut app, Key::Return);
        key(&mut app, Key::Escape);
        assert_eq!(audio.borrow().released_cues, [(preview.to_string(), 25)]);
        select::<SettingsState>(&mut app, "Audio");
        move_to::<Cat>(&mut app, "Test listening mode");
        app.dispatch_to_state(&InputEvent::KeyDown {
            key: Key::Return,
            mods: freight_fate::states::base::Mods::NONE,
            text: None,
            repeat: true,
        });
        key(&mut app, Key::Return);
        let heard: Vec<_> = audio
            .borrow()
            .played
            .iter()
            .filter(|(key, ..)| key.starts_with("traffic/listen_"))
            .cloned()
            .collect();
        assert_eq!(
            heard,
            [
                (preview.to_string(), 1.0, 0.0),
                (preview.to_string(), 1.0, 0.0)
            ],
            "{mode:?}"
        );
    }
}

#[test]
fn paused_listening_preview_can_compare_speakers_and_mono_without_waiting() {
    let mut app = TestApp::new();
    crate::states_driving_menus_support::a_drive(&mut app);
    app.handle_event(&InputEvent::key(Key::Escape));
    app.ctx.settings.set_listening_mode(ListeningMode::Speakers);
    let audio = app.record_audio();
    select::<PauseMenuState>(&mut app, "Settings");
    select::<SettingsState>(&mut app, "Audio");
    select::<Cat>(&mut app, "Test listening mode");

    move_to::<Cat>(&mut app, "Listening mode");
    assert_eq!(
        audio.borrow().released_cues,
        [("traffic/listen_speakers".to_string(), 25)]
    );
    key(&mut app, Key::Right);
    assert_eq!(app.ctx.settings.listening_mode(), ListeningMode::Mono);
    assert_eq!(
        audio
            .borrow()
            .played
            .iter()
            .filter(|(key, ..)| key.starts_with("traffic/listen_"))
            .count(),
        1,
        "changing mode must not automatically preview it"
    );
    select::<Cat>(&mut app, "Test listening mode");
    assert_eq!(
        audio
            .borrow()
            .played
            .iter()
            .filter(|(key, ..)| key == "traffic/listen_speakers")
            .count(),
        2,
        "Mono can immediately use the same recording again"
    );
    key(&mut app, Key::Escape);
    assert_eq!(audio.borrow().released_cues.len(), 2);
}

#[test]
fn listening_preview_explains_an_older_pack_without_its_clip() {
    let mut app = TestApp::new();
    let audio = app.record_audio();
    audio
        .borrow_mut()
        .missing_assets
        .push("traffic/listen_headphones".to_string());
    open_settings_category(&mut app, "Audio");
    select::<Cat>(&mut app, "Test listening mode");
    assert!(app
        .main_lines()
        .iter()
        .any(|line| line == "The listening test sound is unavailable."));
    assert!(!audio
        .borrow()
        .played
        .iter()
        .any(|(key, ..)| key.starts_with("traffic/listen_")));
}
