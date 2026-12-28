//! The driver window, climate, and wiper keys: Z, Alt Z, Shift Z, and Alt W by default.
//!
//! Each press is confirmed in a word or two. Parked with the engine off the
//! change is otherwise inaudible, and a toggle the player cannot hear land
//! is a toggle they press twice.

use ff_core::cab_sounds::{AC_CLUTCH_KEY, SWITCH_DETENT_KEY, SWITCH_ROCKER_KEY};
use ff_core::speech_pacing::SpeechCategory;

use crate::app::{GameContext, Say};
use crate::states::driving::DrivingState;

impl DrivingState {
    pub fn cycle_audio_view(&mut self, ctx: &mut GameContext) {
        self.audio_view = self.audio_view.cycle();
        ctx.audio.set_audio_view(self.audio_view);
        let line = match self.audio_view {
            crate::audio::AudioView::Driver => "Audio view: Driver's seat",
            crate::audio::AudioView::Hood => "Audio view: Hood",
            crate::audio::AudioView::Chase => "Audio view: Outside chase",
        };
        // Clear pending road speech, but always identify the camera itself.
        ctx.stop_speech();
        ctx.exterior_drive = false;
        ctx.say_with(line, Say::new().category(SpeechCategory::Confirmation));
        ctx.exterior_drive = self.audio_view != crate::audio::AudioView::Driver;
        ctx.sync_cue_mute();
    }

    pub fn toggle_driver_window(&mut self, ctx: &mut GameContext) {
        let before = self.cab.window();
        let line = self.cab.toggle_window();
        self.sync_window_audio(ctx, before);
        ctx.say_with(line, Say::new().category(SpeechCategory::Confirmation));
    }

    pub fn step_cab_fan(&mut self, ctx: &mut GameContext) {
        let was_on = self.cab.compressor_on();
        let line = self.cab.step_fan();
        if ctx.settings.auto_climate {
            self.auto_climate_synced = Some(ff_core::sim::cab::recommended_climate(
                self.trip.weather.temperature_c(),
                self.trip.weather.current,
                self.cab.windshield_frost(),
                self.cab.windshield_fog(),
            ));
            self.auto_climate_engaged = false;
        }
        self.click_compressor_if_engaged(ctx, was_on);
        ctx.audio.play_with(SWITCH_DETENT_KEY, 0.50, 0.0);
        ctx.say_with(line, Say::new().category(SpeechCategory::Confirmation));
    }

    pub fn toggle_cab_climate(&mut self, ctx: &mut GameContext) {
        let was_on = self.cab.compressor_on();
        let line = self.cab.toggle_mode();
        if ctx.settings.auto_climate {
            self.auto_climate_synced = Some(ff_core::sim::cab::recommended_climate(
                self.trip.weather.temperature_c(),
                self.trip.weather.current,
                self.cab.windshield_frost(),
                self.cab.windshield_fog(),
            ));
            self.auto_climate_engaged = false;
        }
        self.click_compressor_if_engaged(ctx, was_on);
        ctx.audio.play_with(SWITCH_ROCKER_KEY, 0.52, 0.0);
        ctx.say_with(line, Say::new().category(SpeechCategory::Confirmation));
    }

    pub fn step_wipers(&mut self, ctx: &mut GameContext) {
        let line = self.cab.step_wipers();
        if ctx.settings.auto_wipers {
            let weather = self.trip.weather.current;
            let speed = self.trip.truck.velocity_mps;
            let needs_clear = ff_core::sim::cab::wetting_rate_per_s(weather, speed) == 0.0
                && self.cab.windshield_wet_clarity() < 1.0;
            self.auto_wipers_synced = Some((weather, needs_clear));
        }
        ctx.audio.play_with(SWITCH_DETENT_KEY, 0.50, 0.0);
        ctx.say_with(line, Say::new().category(SpeechCategory::Confirmation));
    }

    /// The compressor clutch clicks in when air conditioning starts blowing
    /// with the cab climate powered.
    fn click_compressor_if_engaged(&mut self, ctx: &mut GameContext, was_on: bool) {
        if !was_on && self.cab.compressor_on() && self.trip.truck.cab_blower_powered() {
            ctx.audio.play_with(AC_CLUTCH_KEY, 0.5, 0.0);
        }
    }
}
