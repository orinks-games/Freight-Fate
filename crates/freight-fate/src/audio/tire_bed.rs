//! Rolling tire ambience. Water lingers after rain without changing grip.

use ff_core::sim::weather::WeatherEffects;

use super::{Audio, CH_TIRE_SPRAY, CH_TREAD_HUM};

const TREAD_START_MPS: f64 = 8.9408; // 20 mph
const TREAD_CRUISE_MPS: f64 = 29.0576; // 65 mph
const TREAD_KEY: &str = "vehicle/tread_hum";
const SPRAY_KEY: &str = "vehicle/tire_spray";
const FADE_MS: u32 = 400;

#[derive(Clone, Debug, Default)]
pub(crate) struct TireBed {
    liquid: f64,
}

impl TireBed {
    pub(crate) fn sync(
        &mut self,
        audio: &mut dyn Audio,
        signed_speed_mps: f64,
        weather: WeatherEffects,
        tread_gain: f64,
        window_lift: f64,
        dt: f64,
    ) {
        let speed = signed_speed_mps.abs();
        audio.set_road_noise(speed);

        if matches!(weather.surface, "snow" | "ice") && weather.water_mm <= 0.0 {
            self.liquid = 0.0;
        } else if dt > 0.0 {
            let target = (weather.water_mm / 3.0).clamp(0.0, 1.0);
            // Water takes a moment to collect and longer to clear.
            let time = if target > self.liquid { 1.2 } else { 9.0 };
            self.liquid += (target - self.liquid) * -(-dt / time).exp_m1();
        }

        let tread =
            ((speed - TREAD_START_MPS) / (TREAD_CRUISE_MPS - TREAD_START_MPS)).clamp(0.0, 1.06);
        let spray = ((speed - 3.0) / (TREAD_CRUISE_MPS - 3.0)).clamp(0.0, 1.0);
        for (channel, key, gain, rate) in [
            (
                CH_TREAD_HUM,
                TREAD_KEY,
                tread * 0.7 * tread_gain,
                (speed / 27.5).clamp(0.30, 1.25),
            ),
            (
                CH_TIRE_SPRAY,
                SPRAY_KEY,
                spray.powf(1.2) * self.liquid * 0.44,
                0.82 + 0.25 * spray,
            ),
        ] {
            if gain > 0.01 && audio.has_asset(key) {
                audio.start_loop_with(channel, key, gain * window_lift, FADE_MS);
                audio.set_loop_rate(channel, rate);
            } else {
                audio.stop_loop_with(channel, FADE_MS);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testing::RecordingAudio;
    use ff_core::sim::weather::{effects, WeatherKind};

    #[test]
    fn highway_tread_follows_speed_window_and_surface_clearance() {
        let mut audio = RecordingAudio::new();
        let log = audio.log();
        let mut bed = TireBed::default();
        bed.sync(&mut audio, 8.0, effects(WeatherKind::Clear), 1.0, 1.0, 0.1);
        assert!(!log.borrow().loops.contains_key(&CH_TREAD_HUM));
        bed.sync(
            &mut audio,
            TREAD_CRUISE_MPS,
            effects(WeatherKind::Clear),
            1.0,
            1.0,
            0.1,
        );
        let cruise = log.borrow().loops[&CH_TREAD_HUM].clone();
        assert!((cruise.volume - 0.7).abs() < 1e-8);
        assert!((cruise.rate - TREAD_CRUISE_MPS / 27.5).abs() < 1e-8);
        bed.sync(
            &mut audio,
            TREAD_CRUISE_MPS,
            effects(WeatherKind::Clear),
            0.4,
            1.3,
            0.1,
        );
        assert!((log.borrow().loops[&CH_TREAD_HUM].volume - 0.7 * 0.4 * 1.3).abs() < 1e-8);
        bed.sync(&mut audio, 40.0, effects(WeatherKind::Clear), 1.0, 1.0, 0.1);
        assert_eq!(log.borrow().loops[&CH_TREAD_HUM].rate, 1.25);
        assert!(!log.borrow().loops.contains_key(&CH_TIRE_SPRAY));
        bed.sync(&mut audio, 0.0, effects(WeatherKind::Clear), 1.0, 1.0, 0.1);
        assert!(!log.borrow().loops.contains_key(&CH_TREAD_HUM));
    }

    #[test]
    fn spray_builds_in_rain_persists_on_wet_road_and_cuts_in_frozen_conditions() {
        let mut audio = RecordingAudio::new();
        let log = audio.log();
        let mut bed = TireBed::default();
        let rain = effects(WeatherKind::HeavyRain);
        bed.sync(&mut audio, 0.0, rain, 1.0, 1.0, 10.0);
        assert!(!log.borrow().loops.contains_key(&CH_TIRE_SPRAY));
        bed.sync(&mut audio, 12.0, rain, 1.0, 1.0, 0.1);
        let slow = log.borrow().loops[&CH_TIRE_SPRAY].clone();
        bed.sync(&mut audio, 29.0, rain, 1.0, 1.0, 0.1);
        let fast = log.borrow().loops[&CH_TIRE_SPRAY].clone();
        assert!(fast.volume > slow.volume && fast.rate > slow.rate);
        bed.sync(&mut audio, 29.0, effects(WeatherKind::Clear), 1.0, 1.0, 3.0);
        let clearing = log.borrow().loops[&CH_TIRE_SPRAY].volume;
        assert!(clearing > 0.0 && clearing < fast.volume);
        bed.sync(
            &mut audio,
            29.0,
            effects(WeatherKind::Clear),
            1.0,
            1.0,
            60.0,
        );
        assert!(!log.borrow().loops.contains_key(&CH_TIRE_SPRAY));
        for frozen in [WeatherKind::Snow, WeatherKind::Ice] {
            bed.sync(&mut audio, 29.0, rain, 1.0, 1.0, 10.0);
            assert!(log.borrow().loops.contains_key(&CH_TIRE_SPRAY));
            bed.sync(&mut audio, 29.0, effects(frozen), 1.0, 1.0, 0.1);
            assert!(!log.borrow().loops.contains_key(&CH_TIRE_SPRAY));
        }
    }
}
