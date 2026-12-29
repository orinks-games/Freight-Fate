use ff_core::sim::weather::{WeatherKind, WeatherSystem};
use serde::{Deserialize, Serialize};

use crate::app::GameContext;
use crate::audio::{facility_ambient_key, CH_RAIN_GLASS};

/// The precipitation heard at the dock, carried through pickup saves.
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DockPrecipitation {
    Silent,
    Rain,
    HeavyRain,
    Storm,
    FreezingRain,
}

impl DockPrecipitation {
    pub(crate) fn from_trip(weather: &mut WeatherSystem) -> Self {
        // The live provider's Ice category also covers reports of ice or
        // glaze without falling precipitation. A simulated freezing rain
        // event or observed rain reclassified by the calendar is wet.
        let freezing_rain = weather.current == WeatherKind::Ice
            && (weather.forced == Some(WeatherKind::Ice)
                || matches!(
                    weather.live_raw,
                    Some(WeatherKind::Rain | WeatherKind::HeavyRain | WeatherKind::Thunderstorm)
                )
                || matches!(weather.source_status(), "simulated" | "fallback"));
        if freezing_rain {
            return Self::FreezingRain;
        }
        Self::from_observation(weather.current)
    }

    pub(crate) fn cached_at(ctx: &mut GameContext, city: &str) -> Option<Self> {
        let key = ctx.world.resolve_city_key(city);
        let provider = ctx.real_weather_provider()?;
        // The terminal uses both these cache keys. Neither lookup requests
        // weather, and there may be no observation for this city yet.
        provider
            .get(&format!("city:{key}"))
            .or_else(|| provider.get(&key))
            .map(Self::from_observation)
    }

    fn from_observation(kind: WeatherKind) -> Self {
        match kind {
            WeatherKind::Rain => Self::Rain,
            WeatherKind::HeavyRain => Self::HeavyRain,
            WeatherKind::Thunderstorm => Self::Storm,
            _ => Self::Silent,
        }
    }

    fn at_facility(self, facility_type: &str) -> Option<DockRain> {
        let location_key = if facility_ambient_key(facility_type) == "ambient/warehouse" {
            "weather/dock_canopy"
        } else {
            "weather/yard_rain"
        };
        let (key, gain) = match self {
            Self::Rain => (location_key, 0.45),
            Self::HeavyRain => (location_key, 0.70),
            Self::Storm => (location_key, 0.95),
            Self::FreezingRain => ("weather/rain_ice", 0.50),
            Self::Silent => return None,
        };
        Some(DockRain { key, gain })
    }
}

pub(crate) struct DockRain {
    key: &'static str,
    gain: f64,
}

impl DockRain {
    pub(crate) fn enter(
        ctx: &mut GameContext,
        precipitation: Option<DockPrecipitation>,
        facility_type: &str,
    ) -> Option<Self> {
        // Rain on the windshield belongs to the drive. A dock has one
        // precipitation layer even when entered over a retained drive.
        ctx.audio.stop_loop_with(CH_RAIN_GLASS, 400);
        let rain = precipitation.and_then(|weather| weather.at_facility(facility_type));
        if let Some(rain) = &rain {
            rain.play(ctx);
        } else {
            ctx.audio.set_weather_with(None, 0.0);
        }
        rain
    }

    pub(crate) fn play(&self, ctx: &mut GameContext) {
        ctx.audio.set_weather_with(Some(self.key), self.gain);
    }

    pub(crate) fn stop(current: &mut Option<Self>, ctx: &mut GameContext) {
        if current.take().is_some() {
            ctx.audio.set_weather_with(None, 0.0);
        }
    }
}
