//! The cab's sound and windshield climate each frame: the glass moving,
//! the wind through the open window, the blower, the lift the open window
//! gives the outside, and edge-triggered frost/fog/clear cues.

use ff_core::cab_sounds::{
    FAN_KEY, WINDOW_MOTOR_KEY, WIND_RUSH_KEY, WIPER_SQUEAK_KEY, WIPER_SWIPE_KEY,
};
use ff_core::sim::cab::{
    recommended_climate, CabState, FanSpeed, Window, WindshieldStep, WiperPass, Wipers,
};
use ff_core::sim::vehicle::{ReeferMode, TruckState};
use ff_core::sim::weather::WeatherKind;
use ff_core::speech_pacing::SpeechCategory;
use ff_core::speech_text::SpokenMessage;

use crate::app::{GameContext, SayEvent};
use crate::audio::{
    Audio, RadioVoicing, CH_APU, CH_CAB_FAN, CH_CAB_WIND, CH_CAB_WINDOW, CH_RAIN_GLASS, CH_REEFER,
    CH_REEFER_COMPRESSOR, WINDOW_TRAVEL_TAIL,
};
use crate::speech::EventPriority;
use crate::states::driving::DrivingState;

/// The driver sits on the left: the window rush leans that way.
const WIND_RUSH_PAN: f64 = -0.5;

impl DrivingState {
    /// One channel follows the glass. A reversal cuts the old direction
    /// short, and only arriving at an end can play its stop.
    pub(in crate::states) fn sync_window_audio(&self, ctx: &mut GameContext, before: Window) {
        let now = self.cab.window();
        let moving = matches!(now, Window::Lowering { .. } | Window::Raising { .. });
        if !moving && before == now {
            return;
        }
        let (switch, travel, stop) = if now.switched_open() {
            (
                "cab/window_lower_switch",
                "cab/window_lower",
                "cab/window_bottom",
            )
        } else {
            (
                "cab/window_raise_switch",
                "cab/window_raise",
                "cab/window_seal",
            )
        };
        let audio = &mut ctx.audio;
        let pressed = before.switched_open() != now.switched_open();
        if !moving || pressed {
            audio.stop_loop_with(CH_CAB_WINDOW, 25);
        }
        let recorded = audio.has_asset(travel) && audio.has_asset(stop) && audio.has_asset(switch);
        if !moving {
            if recorded {
                audio.play_with(stop, 0.82, WIND_RUSH_PAN);
            }
            return;
        }
        if recorded {
            // A resume can restart travel, but only a real press clicks.
            if pressed {
                audio.play_with(switch, 0.86, WIND_RUSH_PAN);
            }
            audio.start_sustain_loop_with(CH_CAB_WINDOW, travel, WINDOW_TRAVEL_TAIL, 0.86);
        } else {
            // A legacy pack or a clean clone has one motor with a built-in stop.
            audio.start_loop_with(CH_CAB_WINDOW, WINDOW_MOTOR_KEY, 0.6, 15);
        }
        audio.set_loop_pan(CH_CAB_WINDOW, WIND_RUSH_PAN);
    }

    /// Stage cab & windshield playtest overrides onto `cab`.
    pub fn apply_playtest_cab(cab: &mut CabState, ctx: &GameContext) {
        if let Some(down) = ctx.playtest_window_down {
            cab.set_window(down);
        }
        if let Some(wipers) = ctx.playtest_wipers {
            cab.set_wipers(wipers);
        }
        if let Some(mode) = ctx.playtest_climate_mode {
            cab.mode = mode;
        }
        if let Some(fan) = ctx.playtest_fan {
            cab.fan = fan;
        }
        if let Some(glass) = ctx.playtest_glass {
            cab.set_windshield_glass(glass);
        }
        if let Some(clarity) = ctx.playtest_clarity {
            cab.set_windshield_clarity(clarity);
        }
        if let Some(issue) = ctx.playtest_glass_issue {
            cab.set_windshield_issue(issue);
        }
        if let Some(frost) = ctx.playtest_frost {
            cab.set_windshield_frost(frost);
        }
        if let Some(fog) = ctx.playtest_fog {
            cab.set_windshield_fog(fog);
        }
    }

    /// Rebuild cab & windshield state from current weather and engine-on state
    /// (used after snapshot restore or road staging).
    pub fn reset_cab_for_outside(&mut self, ctx: &GameContext) {
        let outside_temp_c = self.trip.weather.temperature_c();
        let weather = self.trip.weather.current;
        let mut cab = CabState::for_outside(outside_temp_c, self.trip.truck.engine_on);
        Self::apply_playtest_cab(&mut cab, ctx);
        self.trip.windshield_clarity = cab.windshield_clarity();
        self.auto_wipers_synced = ctx.playtest_wipers.map(|_| {
            let needs_clear = ff_core::sim::cab::wetting_rate_per_s(weather, 0.0) == 0.0
                && cab.windshield_wet_clarity() < 1.0;
            (weather, needs_clear)
        });
        self.auto_climate_synced =
            (ctx.playtest_fan.is_some() || ctx.playtest_climate_mode.is_some()).then(|| {
                recommended_climate(
                    outside_temp_c,
                    weather,
                    cab.windshield_frost(),
                    cab.windshield_fog(),
                )
            });
        self.auto_climate_engaged = false;
        self.cab = cab;
    }

    /// Called first in `update_audio`, so the road and weather loops set
    /// later in the same frame already carry the window's lift.
    pub fn update_cab_audio(&mut self, ctx: &mut GameContext, dt: f64) {
        let before = self.cab.window();
        self.cab.step(dt);
        self.sync_window_audio(ctx, before);
        ctx.audio.set_outside_lift(self.cab.outside_lift());
        self.apply_radio_voicing(ctx);

        let speed = self.trip.truck.velocity_mps;
        let weather = self.trip.weather.current;
        let outside_temp_c = self.trip.weather.temperature_c();

        if ctx.settings.auto_wipers {
            let needs_clear = ff_core::sim::cab::wetting_rate_per_s(weather, speed) == 0.0
                && self.cab.windshield_wet_clarity() < 1.0;
            let sync_key = (weather, needs_clear);
            if self.auto_wipers_synced != Some(sync_key) {
                let desired = if needs_clear {
                    Wipers::Low
                } else {
                    Wipers::recommended_for(weather)
                };
                self.cab.set_wipers(desired);
                self.auto_wipers_synced = Some(sync_key);
            }
        } else {
            self.auto_wipers_synced = None;
        }

        let blower_powered = self.trip.truck.cab_blower_powered();
        if ctx.settings.auto_climate {
            if blower_powered {
                let desired = recommended_climate(
                    outside_temp_c,
                    weather,
                    self.cab.windshield_frost(),
                    self.cab.windshield_fog(),
                );
                if self.auto_climate_synced != Some(desired) {
                    match desired {
                        Some((mode, fan)) => {
                            self.cab.mode = mode;
                            self.cab.fan = fan;
                            self.auto_climate_engaged = true;
                        }
                        None => {
                            if self.auto_climate_engaged {
                                self.cab.fan = FanSpeed::Off;
                                self.auto_climate_engaged = false;
                            }
                        }
                    }
                    self.auto_climate_synced = Some(desired);
                }
            }
        } else {
            self.auto_climate_synced = None;
            self.auto_climate_engaged = false;
        }

        let windshield_step = self.cab.step_windshield(
            weather,
            speed,
            outside_temp_c,
            self.trip.truck.engine_on,
            blower_powered,
            dt,
        );
        self.trip.windshield_clarity = self.cab.windshield_clarity();
        if let Some(cue) = windshield_step.cue {
            ctx.audio.play_with(cue.sound_key(), 0.6, 0.0);
            ctx.say_event_with(
                SpokenMessage::with_terse(cue.spoken_line(), ""),
                SayEvent::new()
                    .interrupt(false)
                    .priority(EventPriority::Important)
                    .category(SpeechCategory::Status)
                    .key("windshield_glass"),
            );
        }
        sync_windshield_sound(ctx.audio.as_mut(), &self.cab, weather, windshield_step);

        let rush = self.cab.wind_rush_gain(speed);
        if rush < 0.01 {
            ctx.audio.stop_loop_with(CH_CAB_WIND, 300);
        } else {
            ctx.audio
                .start_loop_with(CH_CAB_WIND, WIND_RUSH_KEY, rush, 300);
            ctx.audio.set_loop_pan(CH_CAB_WIND, WIND_RUSH_PAN);
            ctx.audio
                .set_loop_rate(CH_CAB_WIND, CabState::wind_rush_rate(speed));
        }

        sync_hotel_and_blower(ctx.audio.as_mut(), &self.trip.truck, self.cab.fan);
    }

    /// The radio through the cab's speakers (or clean, as Settings says),
    /// following the driver's glass. Also run while a menu covers the
    /// drive, so a Radio sound change there is heard at once.
    pub fn apply_radio_voicing(&self, ctx: &mut GameContext) {
        if ctx.co_driver_fast_forward {
            ctx.audio.set_radio_voicing(None);
            return;
        }
        let voicing = RadioVoicing {
            cab_speakers: ctx.settings.radio_cab_speakers,
            window: self.cab.glass(),
        };
        ctx.audio.set_radio_voicing(Some(voicing));
    }
}

/// One logical sound per blade pass, plus the continuous rain on the glass.
pub(crate) fn sync_windshield_sound(
    audio: &mut dyn Audio,
    cab: &CabState,
    weather: WeatherKind,
    windshield_step: WindshieldStep,
) {
    if let Some(pass) = windshield_step.pass {
        let cycle = cab.windshield.wiper_cycle_key(pass);
        let has_cycle = crate::audio::has_shipped_asset(cycle, crate::audio::SFX_EXTENSIONS);
        let (key, gain) = if has_cycle {
            // Leave room for passing traffic. Louder rain on the glass can
            // mask the blades, and the dry squeak is a warning in any weather.
            let gain = match (pass, weather) {
                (WiperPass::DrySqueak, _) | (_, WeatherKind::Thunderstorm) => 0.55,
                (_, WeatherKind::HeavyRain) => 0.40,
                _ => 0.28,
            };
            (cycle, gain)
        } else {
            // Keep the original level for older packs and generated cues.
            let key = match pass {
                WiperPass::WetSwipe => WIPER_SWIPE_KEY,
                WiperPass::DrySqueak => WIPER_SQUEAK_KEY,
            };
            (key, 0.55)
        };
        audio.play_with(key, gain, 0.0);
    }
    match windshield_step.rain_glass {
        Some((key, gain, rate)) => {
            audio.start_loop_with(CH_RAIN_GLASS, key, gain, 400);
            audio.set_loop_rate(CH_RAIN_GLASS, rate);
        }
        None => audio.stop_loop_with(CH_RAIN_GLASS, 400),
    }
}

/// Hotel equipment keeps sounding at the wheel with tractor ignition off.
pub(crate) fn sync_hotel_and_blower(audio: &mut dyn Audio, truck: &TruckState, fan: FanSpeed) {
    const CAB_LOOP_FADE_MS: u32 = 400;
    let blower_powered = truck.cab_blower_powered();
    match fan.mix() {
        Some((gain, rate)) if blower_powered => {
            audio.start_loop_with(CH_CAB_FAN, FAN_KEY, gain, CAB_LOOP_FADE_MS);
            audio.set_loop_rate(CH_CAB_FAN, rate);
        }
        _ => audio.stop_loop_with(CH_CAB_FAN, CAB_LOOP_FADE_MS),
    }

    let working = matches!(
        truck.reefer_mode(),
        ReeferMode::Cooling | ReeferMode::Heating
    );
    for (channel, key, gain, running) in [
        (CH_APU, "vehicle/apu_diesel", 0.235, truck.apu_on),
        (CH_REEFER, "vehicle/reefer_unit", 0.18, truck.reefer_on),
        (
            CH_REEFER_COMPRESSOR,
            "vehicle/reefer_compressor",
            0.26,
            truck.reefer_on && working,
        ),
    ] {
        if running && audio.has_asset(key) {
            audio.start_loop_with(channel, key, gain, CAB_LOOP_FADE_MS);
        } else {
            audio.stop_loop_with(channel, CAB_LOOP_FADE_MS);
        }
    }
}
