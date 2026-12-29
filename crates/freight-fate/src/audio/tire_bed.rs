//! Rolling tire ambience. Water lingers after rain without changing grip.

use ff_core::data::pavement::SurfaceGroup;
use ff_core::sim::road_texture::song::{Grooves, Underfoot};
use ff_core::sim::road_texture::RoadSurface;
use ff_core::sim::weather::WeatherEffects;

use super::{Audio, CH_SLIPSTREAM, CH_TIRE_MATERIAL, CH_TIRE_SPRAY, CH_TREAD_HUM};

const TREAD_START_MPS: f64 = 8.9408; // 20 mph
const TREAD_CRUISE_MPS: f64 = 29.0576; // 65 mph
const TREAD_KEY: &str = "vehicle/tread_hum";
const SPRAY_KEY: &str = "vehicle/tire_spray";
const CONCRETE_KEY: &str = "vehicle/concrete_roll";
const GROOVES_KEY: &str = "vehicle/grooved_roll";
const GRAVEL_KEY: &str = "vehicle/gravel_roll";
const FADE_MS: u32 = 400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TireMaterial {
    Concrete,
    Grooved,
    Gravel,
}

impl TireMaterial {
    pub(crate) fn from_surface(surface: RoadSurface, under: Underfoot) -> Option<Self> {
        let RoadSurface::Read(reading) = surface else {
            return None;
        };
        match reading.surface.group() {
            SurfaceGroup::JointedConcrete | SurfaceGroup::ContinuousConcrete => {
                // An assumed bridge deck alone is never enough for a high tire sound.
                Some(
                    if under == Underfoot::Grooved(Grooves::DerivedFromBuildYear) {
                        Self::Grooved
                    } else {
                        Self::Concrete
                    },
                )
            }
            SurfaceGroup::Other if reading.surface == ff_core::data::pavement::Surface::Unpaved => {
                Some(Self::Gravel)
            }
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct TireBed {
    liquid: f64,
    pub(crate) material: Option<TireMaterial>,
    tread_reduction: f64,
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
        let reduction = self.sync_material(audio, speed, window_lift);
        // A material change fades under the existing tread. With an older
        // pack we leave the full tread in place.
        self.tread_reduction +=
            (reduction - self.tread_reduction) * -(-dt.max(0.0) / 0.18).exp_m1();
        // Air around the mirrors builds with road speed. Keep a steady
        // reference through shifts, bridges and changes of pavement. The
        // open driver's window has a separate, directional rush.
        let airflow = 0.67 * (speed / TREAD_CRUISE_MPS).min(1.15).powi(2);
        for (channel, key, gain, rate) in [
            (CH_SLIPSTREAM, "vehicle/slipstream", airflow, 1.0),
            (
                CH_TREAD_HUM,
                TREAD_KEY,
                tread * 0.7 * tread_gain * (1.0 - self.tread_reduction),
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

    fn sync_material(&self, audio: &mut dyn Audio, speed: f64, window_lift: f64) -> f64 {
        let Some(material) = self.material else {
            audio.stop_loop_with(CH_TIRE_MATERIAL, FADE_MS);
            return 0.0;
        };
        let (key, blend, rate, level) = match material {
            TireMaterial::Concrete | TireMaterial::Grooved => {
                let key = if material == TireMaterial::Grooved {
                    GROOVES_KEY
                } else {
                    CONCRETE_KEY
                };
                (key, (speed - 9.0) / 15.0, speed / 27.0, 0.66)
            }
            TireMaterial::Gravel => (GRAVEL_KEY, (speed - 2.0) / 13.0, speed / 18.0, 0.54),
        };
        let blend = blend.clamp(0.0, 1.0);
        if blend <= 0.02 || !audio.has_asset(key) {
            audio.stop_loop_with(CH_TIRE_MATERIAL, FADE_MS);
            return 0.0;
        }
        audio.start_loop_with(CH_TIRE_MATERIAL, key, blend * level * window_lift, FADE_MS);
        audio.set_loop_rate(CH_TIRE_MATERIAL, rate.clamp(0.55, 1.25));
        0.32 * blend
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
        let air = log.borrow().loops[&CH_SLIPSTREAM].clone();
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
        assert!((log.borrow().loops[&CH_SLIPSTREAM].volume - air.volume * 1.3).abs() < 1e-8);
        bed.sync(&mut audio, 40.0, effects(WeatherKind::Clear), 1.0, 1.0, 0.1);
        assert_eq!(log.borrow().loops[&CH_TREAD_HUM].rate, 1.25);
        assert!(!log.borrow().loops.contains_key(&CH_TIRE_SPRAY));
        bed.sync(&mut audio, 0.0, effects(WeatherKind::Clear), 1.0, 1.0, 0.1);
        assert!(!log.borrow().loops.contains_key(&CH_TREAD_HUM));
        assert!(!log.borrow().loops.contains_key(&CH_SLIPSTREAM));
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

    #[test]
    fn the_top_surface_controls_the_tires_and_only_mapped_grooves_sing() {
        use ff_core::data::pavement::Surface;
        use ff_core::sim::road_texture::Reading;

        let mut audio = RecordingAudio::new();
        let log = audio.log();
        let mut bed = TireBed::default();
        let concrete = RoadSurface::Read(Reading {
            surface: Surface::ContinuousConcrete,
            faulting: None,
        });
        let unpaved = RoadSurface::Read(Reading {
            surface: Surface::Unpaved,
            faulting: None,
        });
        let asphalt_overlay = RoadSurface::Read(Reading {
            surface: Surface::AsphaltOverJointedConcrete,
            faulting: None,
        });

        assert_eq!(
            TireMaterial::from_surface(concrete, Underfoot::Plain),
            Some(TireMaterial::Concrete)
        );
        assert_eq!(
            TireMaterial::from_surface(unpaved, Underfoot::Plain),
            Some(TireMaterial::Gravel)
        );
        assert_eq!(
            TireMaterial::from_surface(asphalt_overlay, Underfoot::Plain),
            None
        );

        let grooves = Underfoot::Grooved(Grooves::DerivedFromBuildYear);
        assert_eq!(TireMaterial::from_surface(asphalt_overlay, grooves), None);
        assert_eq!(
            TireMaterial::from_surface(concrete, grooves),
            Some(TireMaterial::Grooved)
        );
        assert_eq!(
            TireMaterial::from_surface(concrete, Underfoot::Grooved(Grooves::AssumedDeck)),
            Some(TireMaterial::Concrete)
        );
        assert_eq!(
            TireMaterial::from_surface(RoadSurface::Held { jointed: true }, grooves),
            None
        );

        let clear = effects(WeatherKind::Clear);
        for (material, key, speed) in [
            (TireMaterial::Concrete, CONCRETE_KEY, 29.0),
            (TireMaterial::Grooved, GROOVES_KEY, 29.0),
            (TireMaterial::Gravel, GRAVEL_KEY, 14.0),
        ] {
            bed.material = Some(material);
            bed.sync(&mut audio, speed, clear, 1.0, 1.0, 0.1);
            assert_eq!(log.borrow().loops[&CH_TIRE_MATERIAL].key, key);
        }
        bed.material = None;
        bed.sync(&mut audio, 29.0, clear, 1.0, 1.0, 0.1);
        assert!(!log.borrow().loops.contains_key(&CH_TIRE_MATERIAL));
    }

    #[test]
    fn missing_material_does_not_duck_the_tread() {
        let mut audio = RecordingAudio::new();
        let log = audio.log();
        log.borrow_mut().missing_assets.push(CONCRETE_KEY.into());
        let mut bed = TireBed {
            material: Some(TireMaterial::Concrete),
            ..Default::default()
        };
        bed.sync(
            &mut audio,
            TREAD_CRUISE_MPS,
            effects(WeatherKind::Clear),
            1.0,
            1.0,
            1.0,
        );
        assert!(!log.borrow().loops.contains_key(&CH_TIRE_MATERIAL));
        assert!((log.borrow().loops[&CH_TREAD_HUM].volume - 0.7).abs() < 1e-8);
    }
}
