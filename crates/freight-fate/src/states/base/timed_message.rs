use super::{InputEvent, Key, State};
use crate::app::{GameContext, Say};
use crate::bindings::{MenuCommand, TouchForm};
use crate::states::dock_weather::DockRain;
use ff_core::models::freight_handling::{FreightHandling, LEGACY_FREIGHT_CUE};

const SKIP_ARM_S: f64 = 0.30;
const CUE_FADE_MS: u32 = 70;

enum TimedCue {
    Ready(FreightHandling),
    Playing(&'static str),
    Silent,
}

impl TimedCue {
    fn start(&mut self, ctx: &mut GameContext) {
        let Self::Ready(handling) = *self else {
            return;
        };
        *self = [handling.cue(), LEGACY_FREIGHT_CUE]
            .into_iter()
            .find(|key| ctx.audio.has_asset(key))
            .map_or(Self::Silent, |key| {
                ctx.audio.play_if_idle(key, 1.0, 0.0);
                Self::Playing(key)
            });
    }

    fn keep(&self, ctx: &mut GameContext) {
        if let Self::Playing(key) = self {
            if ctx.audio.cue_held(key) {
                ctx.audio.hold_cue(key);
            }
        }
    }

    fn stop(&mut self, ctx: &mut GameContext) {
        if let Self::Playing(key) = *self {
            ctx.audio.release_cue_with(key, CUE_FADE_MS);
        }
        *self = Self::Silent;
    }
}

// -- TimedMessageState ---------------------------------------------------------------

/// What a [`TimedMessageState`] does when its countdown ends.
pub type OnComplete = Box<dyn FnOnce(&mut GameContext)>;

/// A brief, spoken transition that ignores stray held navigation keys.
pub struct TimedMessageState {
    pub title: String,
    pub message: String,
    pub status: String,
    pub seconds: f64,
    pub remaining: f64,
    pub complete_text: String,
    pub sound_key: Option<String>,
    on_complete: Option<OnComplete>,
    complete: bool,
    timed_cue: Option<TimedCue>,
    dock_rain: Option<DockRain>,
}

impl TimedMessageState {
    pub fn new(
        title: &str,
        message: &str,
        status: &str,
        seconds: f64,
        on_complete: impl FnOnce(&mut GameContext) + 'static,
    ) -> Self {
        let seconds = seconds.max(0.0);
        Self {
            title: title.to_string(),
            message: message.to_string(),
            status: status.to_string(),
            seconds,
            remaining: seconds,
            complete_text: String::new(),
            sound_key: Some("ui/notify".to_string()),
            on_complete: Some(Box::new(on_complete)),
            complete: false,
            timed_cue: None,
            dock_rain: None,
        }
    }

    pub(crate) fn freight_handling(
        title: &str,
        message: &str,
        status: &str,
        handling: FreightHandling,
        on_complete: impl FnOnce(&mut GameContext) + 'static,
    ) -> Self {
        let mut state = Self::new(title, message, status, handling.seconds(), on_complete);
        state.sound_key = None;
        state.timed_cue = Some(TimedCue::Ready(handling));
        state
    }

    /// Keep the receiver's rain running while this screen replaces its menu.
    pub(crate) fn with_dock_rain(mut self, dock_rain: Option<DockRain>) -> Self {
        self.dock_rain = dock_rain;
        self
    }

    pub fn complete_text(mut self, text: &str) -> Self {
        self.complete_text = text.to_string();
        self
    }

    /// `sound_key=...`; `None` plays nothing on entry.
    pub fn sound_key(mut self, key: Option<&str>) -> Self {
        self.sound_key = key.map(str::to_string);
        self
    }

    fn announce(&self, ctx: &mut GameContext, message: &str) {
        ctx.say(message);
        if self.timed_cue.is_some() {
            ctx.say_with(skip_instruction(ctx), Say::queued());
        }
    }

    fn skip(&mut self, ctx: &mut GameContext) {
        // Ignore the opening selection and any bounce in the same few frames.
        if self.remaining <= self.seconds - SKIP_ARM_S && ctx.app_active() && !ctx.sound_held() {
            self.finish(ctx);
        }
    }

    fn stop_cue(&mut self, ctx: &mut GameContext) {
        if let Some(cue) = &mut self.timed_cue {
            cue.stop(ctx);
        }
    }

    fn finish(&mut self, ctx: &mut GameContext) {
        if self.complete {
            return;
        }
        self.complete = true;
        self.remaining = 0.0;
        if self.timed_cue.is_some() {
            self.stop_cue(ctx);
            ctx.suppress_held_menu_choice = true;
        }
        if !self.complete_text.is_empty() {
            ctx.say_with(self.complete_text.clone(), Say::queued());
        }
        DockRain::stop(&mut self.dock_rain, ctx);
        if let Some(on_complete) = self.on_complete.take() {
            on_complete(ctx);
        }
    }
}

fn skip_instruction(ctx: &GameContext) -> String {
    if ctx.touch_hints() {
        if let Some(action) = ctx
            .bindings
            .menu_words(MenuCommand::Choose, TouchForm::Opening)
        {
            return format!("{action} to finish now.");
        }
    }
    if ctx.controller.device() == ff_core::input_hints::CONTROLLER {
        "Press A to finish now.".to_string()
    } else {
        "Press Enter to finish now.".to_string()
    }
}

impl State for TimedMessageState {
    fn enter(&mut self, ctx: &mut GameContext) {
        if let Some(key) = &self.sound_key {
            ctx.audio.play(key);
        }
        if let Some(cue) = &mut self.timed_cue {
            cue.start(ctx);
        }
        self.announce(ctx, &self.message);
    }

    /// Read the message again and restore the weather bed if this screen owns it.
    fn on_app_return(&mut self, ctx: &mut GameContext) {
        if let Some(rain) = &self.dock_rain {
            rain.play(ctx);
        }
        self.announce(ctx, &self.message);
    }

    fn on_app_leaving(&mut self, ctx: &mut GameContext) {
        self.stop_cue(ctx);
    }

    fn exit(&mut self, ctx: &mut GameContext) {
        self.stop_cue(ctx);
        DockRain::stop(&mut self.dock_rain, ctx);
    }

    fn handle_event(&mut self, ctx: &mut GameContext, event: &InputEvent) {
        if matches!(event, InputEvent::WindowFocusLost) {
            self.stop_cue(ctx);
            return;
        }
        let Some((key, mods, _)) = event.key_down() else {
            return;
        };
        if self.timed_cue.is_some() {
            if event.key_repeat() {
                return;
            }
            if matches!(key, Key::Return | Key::Space | Key::KpEnter) {
                if !mods.ctrl && !mods.alt && !mods.shift {
                    self.skip(ctx);
                }
                return;
            }
        }
        if matches!(
            key,
            Key::F1 | Key::Escape | Key::Return | Key::Space | Key::KpEnter
        ) {
            self.announce(ctx, &self.status);
        }
    }

    /// Read it again reads the status. Choose can finish a freight action.
    fn handle_menu_command(
        &mut self,
        ctx: &mut GameContext,
        command: crate::bindings::MenuCommand,
    ) -> bool {
        match command {
            MenuCommand::Choose if self.timed_cue.is_some() => self.skip(ctx),
            MenuCommand::ReadAgain => self.announce(ctx, &self.status),
            _ => return false,
        }
        true
    }

    fn update(&mut self, ctx: &mut GameContext, dt: f64) {
        ctx.update_music_rotation(dt);
        if self.complete {
            return;
        }
        if let Some(cue) = &mut self.timed_cue {
            if !ctx.app_active() || ctx.sound_held() {
                cue.stop(ctx);
                return;
            }
            cue.keep(ctx);
        }
        self.remaining = (self.remaining - dt).max(0.0);
        if self.remaining > 0.0 {
            return;
        }
        self.finish(ctx);
    }

    fn lines(&self, ctx: &GameContext) -> Vec<String> {
        let mut lines = vec![
            self.title.clone(),
            String::new(),
            self.status.clone(),
            format!("Ready in {:.1} seconds.", self.remaining),
        ];
        if self.timed_cue.is_some() {
            lines.push(skip_instruction(ctx));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use ff_core::app_lifecycle::AppEvent;

    use super::*;
    use crate::app::testing::TestApp;
    use crate::controller::ControllerButton;
    use crate::touch::Gesture;

    fn handling_state(action: FreightHandling) -> (TimedMessageState, Rc<Cell<u32>>) {
        let completed = Rc::new(Cell::new(0));
        let count = Rc::clone(&completed);
        let state = TimedMessageState::freight_handling(
            "Freight handling",
            "Working.",
            "Still working.",
            action,
            move |_| count.set(count.get() + 1),
        );
        (state, completed)
    }

    fn handling(app: &mut TestApp, action: FreightHandling) -> Rc<Cell<u32>> {
        let (state, completed) = handling_state(action);
        app.push_state(state);
        completed
    }

    #[test]
    fn controller_and_touch_choices_finish_freight_work_once() {
        let mut app = TestApp::new();
        let audio = app.record_audio();
        let completed = handling(&mut app, FreightHandling::SwapEmpty);
        app.tick(1.0);
        let state = app.ctx.state().unwrap();
        state
            .borrow_mut()
            .handle_controller(&mut app.ctx, &InputEvent::button(ControllerButton::A));
        app.tick(8.0);
        assert_eq!(completed.get(), 1);
        assert_eq!(
            audio.borrow().released_cues,
            [("poi/swap_empty".to_string(), CUE_FADE_MS)]
        );

        app.dispatch_gesture(Gesture::KeyboardDisconnected);
        let completed = handling(&mut app, FreightHandling::CattleLoad);
        app.dispatch_gesture(Gesture::Tap);
        assert_eq!(completed.get(), 0);
        app.tick(1.0);
        app.dispatch_gesture(Gesture::Tap);
        app.tick(7.0);
        assert_eq!(completed.get(), 1);
    }

    #[test]
    fn backgrounding_stops_the_legacy_cue_and_freezes_the_wait() {
        let mut app = TestApp::new();
        let audio = app.record_audio();
        audio
            .borrow_mut()
            .missing_assets
            .push("poi/bulk_unload".into());
        let completed = handling(&mut app, FreightHandling::BulkUnload);
        assert_eq!(audio.borrow().played[0].0, LEGACY_FREIGHT_CUE);

        app.tick(2.0);
        app.handle_event(&InputEvent::App(AppEvent::WillResignActive));
        app.tick(10.0);
        assert_eq!(completed.get(), 0);
        assert_eq!(
            audio.borrow().released_cues,
            [(LEGACY_FREIGHT_CUE.to_string(), CUE_FADE_MS)]
        );
        app.handle_event(&InputEvent::App(AppEvent::DidBecomeActive));
        app.tick(4.75);
        assert_eq!(completed.get(), 0);
        app.tick(0.25);
        assert_eq!(completed.get(), 1);
        assert_eq!(
            audio
                .borrow()
                .played
                .iter()
                .filter(|(key, ..)| key == LEGACY_FREIGHT_CUE)
                .count(),
            1
        );
    }

    #[test]
    fn exiting_a_freight_action_releases_its_audio_without_completing_it() {
        let mut app = TestApp::new();
        let audio = app.record_audio();
        let completed = handling(&mut app, FreightHandling::BulkLoad);
        app.ctx.pop_state();
        app.tick(10.0);
        assert_eq!(completed.get(), 0);
        assert_eq!(
            audio.borrow().released_cues,
            [("poi/bulk_load".to_string(), CUE_FADE_MS)]
        );
    }

    #[test]
    fn muted_freight_action_still_announces_and_completes() {
        let mut app = TestApp::new();
        let audio = app.record_audio();
        // Pushing a state refreshes cue mute from the current driver's seat.
        // Mute just the audio after that refresh, before the entry announcement.
        let (state, completed) = handling_state(FreightHandling::FreightLoad);
        app.ctx.push_state_with(state, false);
        app.ctx.audio.set_cues_muted(true);
        let active = app.ctx.state().unwrap();
        active.borrow_mut().enter(&mut app.ctx);
        assert!(audio.borrow().played.is_empty());
        assert!(app.main_lines().iter().any(|line| line == "Working."));
        app.tick(7.0);
        assert_eq!(completed.get(), 1);
    }
}
