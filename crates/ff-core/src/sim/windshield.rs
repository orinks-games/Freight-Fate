//! Windshield clarity, wipers, rain-on-glass sound bed, frost, interior fog,
//! and lane-bed blur.
//!
//! Step 2 & Step 3 of the Winter cab design (`docs/winter-cab-design.md`):
//! - Exterior rain and wet snow lower wet clarity (faster at highway speed),
//!   and wipers restore wet clarity only (never interior fog or frost).
//! - Frost builds below freezing (`0.0 °C` / `32 °F`) when the fan is off or
//!   set to air conditioning (thicker and faster below `0 °F` / `-17.8 °C`), and
//!   returns even with heat running if the driver window is open below
//!   freezing. Running heat with the window up clears and prevents frost.
//! - Interior fog builds in cold wet weather (`< 10.0 °C`) when the fan is off
//!   and is cleared/prevented by either heat or air conditioning.
//! - Reduced combined clarity blurs ONLY the lane-position / lane-guide bed and
//!   lowers effective driver visibility toward fog values for hazard reaction
//!   slack and visual fog; radar assists, state troopers, lane-keeping
//!   availability, engine audio, and speech stay untouched.

use crate::cab_sounds::{
    FOG_CUE_KEY, FROST_CUE_KEY, GLASS_CLEAR_KEY, RAIN_GLASS_HEAVY_KEY, RAIN_GLASS_LIGHT_KEY,
    RAIN_GLASS_MEDIUM_KEY,
};
use crate::sim::cab::{ClimateMode, FanSpeed};
use crate::sim::weather::WeatherKind;

/// ASSUMED: speed (m/s, ~67 mph) at which spray wetting and intermittent wiper
/// cadence reach their highway rates.
pub const CLARITY_SPEED_REF_MPS: f64 = 30.0;

/// ASSUMED: fraction of highway wetting rate that lands on a parked windshield
/// (`0 m/s`); rises linearly to `1.0` at [`CLARITY_SPEED_REF_MPS`].
pub const CLARITY_PARKED_SCALE: f64 = 0.5;

/// ASSUMED: highway wetting rate (`clarity` units per real second) in light
/// snow. Tuned so `Wipers::Intermittent` holds the glass clear.
pub const WETTING_SNOW_PER_S: f64 = 0.025;
/// ASSUMED: highway wetting rate (`clarity` units per real second) in freezing
/// rain (`Ice`). Tuned so `Wipers::Intermittent` holds the glass clear.
pub const WETTING_ICE_PER_S: f64 = 0.035;
/// ASSUMED: highway wetting rate (`clarity` units per real second) in ordinary
/// rain. Exceeds `Intermittent` slowly; `Wipers::Low` holds the glass clear.
pub const WETTING_RAIN_PER_S: f64 = 0.055;
/// ASSUMED: highway wetting rate (`clarity` units per real second) in heavy
/// rain. Exceeds `Low`; `Wipers::High` holds the glass clear.
pub const WETTING_HEAVY_RAIN_PER_S: f64 = 0.105;
/// ASSUMED: highway wetting rate (`clarity` units per real second) in a
/// thunderstorm. Exceeds `Low`; `Wipers::High` holds the glass clear.
pub const WETTING_THUNDERSTORM_PER_S: f64 = 0.130;

/// ASSUMED: clarity clearing rates (`clarity` units per real second) per wiper
/// setting, tuned so each matching setting holds clear in its precipitation band.
pub const WIPER_CLEAR_INTERMITTENT_PER_S: f64 = 0.045;
/// ASSUMED: low wiper clearing rate (`clarity` units per real second).
pub const WIPER_CLEAR_LOW_PER_S: f64 = 0.090;
/// ASSUMED: high wiper clearing rate (`clarity` units per real second).
pub const WIPER_CLEAR_HIGH_PER_S: f64 = 0.220;

/// ASSUMED: real seconds between intermittent wiper passes when parked (`0 m/s`).
pub const WIPER_INT_PARKED_S: f64 = 4.5;
/// ASSUMED: real seconds between intermittent wiper passes at highway speed.
pub const WIPER_INT_HIGHWAY_S: f64 = 2.6;
/// ASSUMED: real seconds between low wiper passes.
pub const WIPER_LOW_INTERVAL_S: f64 = 1.4;
/// ASSUMED: real seconds between high wiper passes.
pub const WIPER_HIGH_INTERVAL_S: f64 = 0.75;

/// ASSUMED: clarity below which clear glass becomes [`Glass::Hazy`].
pub const GLASS_HAZY_BELOW: f64 = 0.70;
/// ASSUMED: clarity below which glass becomes [`Glass::Blocked`].
pub const GLASS_BLOCKED_BELOW: f64 = 0.35;
/// ASSUMED: recovery hysteresis so clarity bouncing across a boundary does not
/// chatter between bands.
pub const GLASS_HYSTERESIS: f64 = 0.05;

/// ASSUMED: driver visibility floor (miles) when clarity hits `0.0`, matching
/// [`WeatherKind::Fog`] visibility.
pub const GLASS_BLOCKED_VIS_MI: f64 = 0.3;

/// ASSUMED: residual lane-position pan multiplier at zero clarity (`0.15` leaves
/// only a faint smear rather than snapping cleanly to center or full side).
pub const LANE_PAN_BLUR_FLOOR: f64 = 0.15;
/// ASSUMED: residual lane-guide tone gain multiplier at zero clarity.
pub const LANE_GUIDE_BLUR_FLOOR: f64 = 0.35;

/// Standard freezing point of water at atmospheric pressure (`0.0 °C` / `32 °F`,
/// SI/NIST physical definition). Below this, unheated glass accumulates frost.
pub const FROST_BELOW_C: f64 = 0.0;
/// Deep-cold threshold (`0 °F` ≈ `-17.8 °C`, `docs/winter-cab-design.md` owner
/// decision). Below this, frost builds thicker and faster.
pub const DEEP_COLD_BELOW_C: f64 = -17.8;
/// ASSUMED: cold-wet interior fog ceiling (`10.0 °C` / `50 °F`,
/// `docs/winter-cab-design.md` Step 3). Below this in wet weather with the fan
/// off, cab moisture condenses as interior fog.
pub const FOG_BELOW_C: f64 = 10.0;

/// ASSUMED: frost accumulation rate per real second just below freezing (`0 °C`),
/// slightly faster than [`FOG_BUILD_PER_S`] so sub-freezing precipitation registers
/// as frost without chattering fog-then-frost. Unheated glass takes minutes, not
/// seconds, to frost over (owner decision 2026-12-04, PR 947 review): about two and
/// a half minutes to [`Glass::Hazy`] and five to [`Glass::Blocked`] at this rate.
pub const FROST_BUILD_FREEZING_PER_S: f64 = 0.0020;
/// ASSUMED: frost accumulation rate per real second approaching `0 °F` (`-17.8 °C`):
/// about two minutes to [`Glass::Hazy`].
pub const FROST_BUILD_ZERO_F_PER_S: f64 = 0.0025;
/// ASSUMED: accelerated frost accumulation rate per real second below `0 °F`.
pub const FROST_BUILD_DEEP_COLD_PER_S: f64 = 0.0030;
/// ASSUMED: extreme-cold frost accumulation ceiling at `-37.8 °C` and colder: about
/// seventy-five seconds to [`Glass::Hazy`].
pub const FROST_BUILD_EXTREME_PER_S: f64 = 0.0040;

/// ASSUMED: maximum frost buildup between `-17.8 °C` and `0.0 °C` (`0.75`, leaving
/// `0.25` combined clarity -> [`Glass::Blocked`]).
pub const FROST_CAP_MILD: f64 = 0.75;
/// ASSUMED: thicker maximum frost buildup below `0 °F` (`0.95`, leaving `0.05`
/// combined clarity -> [`Glass::Blocked`]).
pub const FROST_CAP_DEEP_COLD: f64 = 0.95;

/// ASSUMED: frost clearing rates per real second with `Heat` and window up.
/// Tuned so a heavy `-18.7 °C` cold-start (`0.95`) on `High` takes ~11s to clear
/// the glass (`~15s` to zero) rather than clearing nearly instantaneously.
pub const FROST_CLEAR_LOW_PER_S: f64 = 0.022;
/// ASSUMED: medium-fan heat frost clearing rate per real second.
pub const FROST_CLEAR_MEDIUM_PER_S: f64 = 0.040;
/// ASSUMED: high-fan heat frost clearing rate per real second.
pub const FROST_CLEAR_HIGH_PER_S: f64 = 0.065;
/// ASSUMED: passive frost melt rate per real second once outside warms `>= 0 °C`.
pub const FROST_THAW_PER_S: f64 = 0.03;

/// ASSUMED: interior fog accumulation rate per real second below [`FOG_BELOW_C`]
/// in wet weather when the fan is off. Every drive starts with the fan off, so this
/// is slow enough to leave minutes to reach for it (owner decision 2026-12-04, PR 947
/// review): about two and three-quarter minutes to [`Glass::Hazy`].
pub const FOG_BUILD_PER_S: f64 = 0.0018;
/// ASSUMED: maximum interior fog buildup (`0.85`, leaving `0.15` clarity -> [`Glass::Blocked`]).
pub const FOG_CAP: f64 = 0.85;

/// ASSUMED: interior fog clearing rates per real second with either `Heat` or
/// `AirConditioning` blowing.
pub const FOG_CLEAR_LOW_PER_S: f64 = 0.07;
/// ASSUMED: medium-fan interior fog clearing rate per real second.
pub const FOG_CLEAR_MEDIUM_PER_S: f64 = 0.13;
/// ASSUMED: high-fan interior fog clearing rate per real second.
pub const FOG_CLEAR_HIGH_PER_S: f64 = 0.21;
/// ASSUMED: passive interior fog dissipation per real second when warm or dry.
pub const FOG_DISSIPATE_PER_S: f64 = 0.03;

/// Windshield wiper speed setting: cycled with one key (`Alt+W`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Wipers {
    #[default]
    Off,
    Intermittent,
    Low,
    High,
}

impl Wipers {
    /// Step to the next wiper position (`Off -> Intermittent -> Low -> High -> Off`).
    pub fn next(self) -> Self {
        match self {
            Wipers::Off => Wipers::Intermittent,
            Wipers::Intermittent => Wipers::Low,
            Wipers::Low => Wipers::High,
            Wipers::High => Wipers::Off,
        }
    }

    /// Exact two-word spoken confirmation when stepping to this position.
    pub fn spoken_confirmation(self) -> &'static str {
        match self {
            Wipers::Off => "Wipers off.",
            Wipers::Intermittent => "Wipers intermittent.",
            Wipers::Low => "Wipers low.",
            Wipers::High => "Wipers high.",
        }
    }

    /// Canonical tag reported by the agent server and accepted by `scenario`.
    pub fn name(self) -> &'static str {
        match self {
            Wipers::Off => "off",
            Wipers::Intermittent => "intermittent",
            Wipers::Low => "low",
            Wipers::High => "high",
        }
    }

    /// Parse from a canonical tag.
    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag {
            "off" => Some(Wipers::Off),
            "intermittent" => Some(Wipers::Intermittent),
            "low" => Some(Wipers::Low),
            "high" => Some(Wipers::High),
            _ => None,
        }
    }

    /// Automatic-wipers match for the current weather condition.
    pub fn recommended_for(weather: WeatherKind) -> Self {
        match weather {
            WeatherKind::Clear | WeatherKind::Cloudy | WeatherKind::Fog | WeatherKind::Wind => {
                Wipers::Off
            }
            WeatherKind::Snow | WeatherKind::Ice => Wipers::Intermittent,
            WeatherKind::Rain => Wipers::Low,
            WeatherKind::HeavyRain | WeatherKind::Thunderstorm => Wipers::High,
        }
    }

    /// Clarity restored per real second while the engine is running (`ASSUMED`).
    pub fn clearing_rate_per_s(self) -> f64 {
        match self {
            Wipers::Off => 0.0,
            Wipers::Intermittent => WIPER_CLEAR_INTERMITTENT_PER_S,
            Wipers::Low => WIPER_CLEAR_LOW_PER_S,
            Wipers::High => WIPER_CLEAR_HIGH_PER_S,
        }
    }

    /// Real seconds between individual wiper passes at `speed_mps` (`ASSUMED`).
    pub fn pass_interval_s(self, speed_mps: f64) -> Option<f64> {
        let speed_frac = (speed_mps.max(0.0) / CLARITY_SPEED_REF_MPS).min(1.0);
        match self {
            Wipers::Off => None,
            Wipers::Intermittent => {
                Some(WIPER_INT_PARKED_S - (WIPER_INT_PARKED_S - WIPER_INT_HIGHWAY_S) * speed_frac)
            }
            Wipers::Low => Some(WIPER_LOW_INTERVAL_S),
            Wipers::High => Some(WIPER_HIGH_INTERVAL_S),
        }
    }
}

/// Wetting rate (`wet_clarity` lost per real second) for `weather` at `speed_mps` (`ASSUMED`).
pub fn wetting_rate_per_s(weather: WeatherKind, speed_mps: f64) -> f64 {
    let base = match weather {
        WeatherKind::Snow => WETTING_SNOW_PER_S,
        WeatherKind::Ice => WETTING_ICE_PER_S,
        WeatherKind::Rain => WETTING_RAIN_PER_S,
        WeatherKind::HeavyRain => WETTING_HEAVY_RAIN_PER_S,
        WeatherKind::Thunderstorm => WETTING_THUNDERSTORM_PER_S,
        WeatherKind::Clear | WeatherKind::Cloudy | WeatherKind::Fog | WeatherKind::Wind => 0.0,
    };
    if base == 0.0 {
        return 0.0;
    }
    let speed_frac = (speed_mps.max(0.0) / CLARITY_SPEED_REF_MPS).min(1.0);
    let scale = CLARITY_PARKED_SCALE + (1.0 - CLARITY_PARKED_SCALE) * speed_frac;
    base * scale
}

/// Whether `weather` carries enough ambient moisture to cause interior fog below [`FOG_BELOW_C`].
pub fn is_fog_weather(weather: WeatherKind) -> bool {
    matches!(
        weather,
        WeatherKind::Rain
            | WeatherKind::HeavyRain
            | WeatherKind::Thunderstorm
            | WeatherKind::Snow
            | WeatherKind::Ice
            | WeatherKind::Fog
    )
}

/// Frost accumulation rate per real second for `temp_c` (`ASSUMED`).
///
/// Ramps from [`FROST_BUILD_FREEZING_PER_S`] near `0 °C` to [`FROST_BUILD_ZERO_F_PER_S`]
/// at `-17.8 °C`, then steps into the accelerated deep-cold band below `0 °F`.
pub fn frost_build_rate_per_s(temp_c: f64) -> f64 {
    if temp_c >= FROST_BELOW_C {
        return 0.0;
    }
    if temp_c >= DEEP_COLD_BELOW_C {
        let frac = ((FROST_BELOW_C - temp_c) / (FROST_BELOW_C - DEEP_COLD_BELOW_C)).clamp(0.0, 1.0);
        FROST_BUILD_FREEZING_PER_S + (FROST_BUILD_ZERO_F_PER_S - FROST_BUILD_FREEZING_PER_S) * frac
    } else {
        let frac = ((DEEP_COLD_BELOW_C - temp_c) / 20.0).clamp(0.0, 1.0);
        FROST_BUILD_DEEP_COLD_PER_S
            + (FROST_BUILD_EXTREME_PER_S - FROST_BUILD_DEEP_COLD_PER_S) * frac
    }
}

/// Maximum frost level (`0.0..=1.0`) reached at `temp_c` (`ASSUMED`).
pub fn frost_cap(temp_c: f64) -> f64 {
    if temp_c >= FROST_BELOW_C {
        0.0
    } else if temp_c < DEEP_COLD_BELOW_C {
        FROST_CAP_DEEP_COLD
    } else {
        FROST_CAP_MILD
    }
}

/// Frost clearing rate per real second under `Heat` (`ASSUMED`).
pub fn frost_clear_rate_per_s(fan: FanSpeed) -> f64 {
    match fan {
        FanSpeed::Off => 0.0,
        FanSpeed::Low => FROST_CLEAR_LOW_PER_S,
        FanSpeed::Medium => FROST_CLEAR_MEDIUM_PER_S,
        FanSpeed::High => FROST_CLEAR_HIGH_PER_S,
    }
}

/// Interior fog accumulation rate per real second when fan is off (`ASSUMED`).
pub fn fog_build_rate_per_s(weather: WeatherKind, temp_c: Option<f64>) -> f64 {
    if is_fog_weather(weather) && temp_c.is_some_and(|t| t < FOG_BELOW_C) {
        FOG_BUILD_PER_S
    } else {
        0.0
    }
}

/// Interior fog clearing rate per real second under `Heat` or `AirConditioning` (`ASSUMED`).
pub fn fog_clear_rate_per_s(fan: FanSpeed) -> f64 {
    match fan {
        FanSpeed::Off => 0.0,
        FanSpeed::Low => FOG_CLEAR_LOW_PER_S,
        FanSpeed::Medium => FOG_CLEAR_MEDIUM_PER_S,
        FanSpeed::High => FOG_CLEAR_HIGH_PER_S,
    }
}

/// Recommended climate mode and fan speed for `auto_climate` (`None` when dry & warm).
pub fn recommended_climate(
    temp_c: Option<f64>,
    weather: WeatherKind,
    frost_level: f64,
    fog_level: f64,
) -> Option<(ClimateMode, FanSpeed)> {
    if frost_level > 0.0 || temp_c.is_some_and(|t| t < FROST_BELOW_C) {
        let fan = if frost_level >= 0.65 {
            FanSpeed::High
        } else if frost_level > 0.0 || temp_c.is_some_and(|t| t < DEEP_COLD_BELOW_C) {
            FanSpeed::Medium
        } else {
            FanSpeed::Low
        };
        return Some((ClimateMode::Heat, fan));
    }
    if fog_level > 0.0 || (temp_c.is_some_and(|t| t < FOG_BELOW_C) && is_fog_weather(weather)) {
        let fan = if fog_level >= 0.65 {
            FanSpeed::High
        } else if fog_level > 0.0 {
            FanSpeed::Medium
        } else {
            FanSpeed::Low
        };
        return Some((ClimateMode::Heat, fan));
    }
    None
}

/// Windshield clarity band over `0.0..=1.0`, moved solely through [`Glass::next`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Glass {
    #[default]
    Clear,
    Hazy,
    Blocked,
}

/// Inputs that transition [`Glass::next`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GlassEvent {
    Clarity(f64),
    Stage(Glass),
}

impl Glass {
    /// Transition function: the only place `Glass` moves.
    pub fn next(self, event: GlassEvent) -> Glass {
        let clarity = match event {
            GlassEvent::Stage(target) => return target,
            GlassEvent::Clarity(c) => c.clamp(0.0, 1.0),
        };
        let clear_recover = GLASS_HAZY_BELOW + GLASS_HYSTERESIS;
        let hazy_recover = GLASS_BLOCKED_BELOW + GLASS_HYSTERESIS;
        match self {
            Glass::Clear => {
                if clarity < GLASS_BLOCKED_BELOW {
                    Glass::Blocked
                } else if clarity < GLASS_HAZY_BELOW {
                    Glass::Hazy
                } else {
                    Glass::Clear
                }
            }
            Glass::Hazy => {
                if clarity < GLASS_BLOCKED_BELOW {
                    Glass::Blocked
                } else if clarity >= clear_recover {
                    Glass::Clear
                } else {
                    Glass::Hazy
                }
            }
            Glass::Blocked => {
                if clarity >= clear_recover {
                    Glass::Clear
                } else if clarity >= hazy_recover {
                    Glass::Hazy
                } else {
                    Glass::Blocked
                }
            }
        }
    }

    /// Canonical tag reported by the agent server and accepted by `scenario`.
    pub fn name(self) -> &'static str {
        match self {
            Glass::Clear => "clear",
            Glass::Hazy => "hazy",
            Glass::Blocked => "blocked",
        }
    }

    /// Parse from a canonical tag.
    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag {
            "clear" => Some(Glass::Clear),
            "hazy" => Some(Glass::Hazy),
            "blocked" => Some(Glass::Blocked),
            _ => None,
        }
    }

    /// Representative clarity value (`0.0..=1.0`) when staging a band directly (`ASSUMED`).
    pub fn default_clarity(self) -> f64 {
        match self {
            Glass::Clear => 1.0,
            Glass::Hazy => 0.55,
            Glass::Blocked => 0.15,
        }
    }

    /// Status screen line for the windshield, spoken only when not [`Glass::Clear`].
    pub fn status_line(self) -> Option<&'static str> {
        match self {
            Glass::Clear => None,
            Glass::Hazy => Some("Windshield: hazy"),
            Glass::Blocked => Some("Windshield: blocked"),
        }
    }

    /// Trailing sentence appended to `V` weather readout ONLY when not [`Glass::Clear`].
    pub fn weather_suffix(self, weather: WeatherKind) -> Option<&'static str> {
        match self {
            Glass::Clear => None,
            Glass::Hazy => Some("Windshield hazy."),
            Glass::Blocked => Some(match weather {
                WeatherKind::Rain
                | WeatherKind::HeavyRain
                | WeatherKind::Thunderstorm
                | WeatherKind::Ice => "Windshield blocked by rain.",
                WeatherKind::Snow => "Windshield blocked by snow.",
                WeatherKind::Clear | WeatherKind::Cloudy | WeatherKind::Fog | WeatherKind::Wind => {
                    "Windshield blocked."
                }
            }),
        }
    }
}

/// Dominant cause currently obscuring the windshield, moved solely via [`GlassIssue::next`].
/// [`GlassIssue::Frosting`] and [`GlassIssue::Fogging`] hold until that layer is
/// fully gone, even after the glass reads [`Glass::Clear`], so the clear cue
/// plays only on bare glass.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GlassIssue {
    #[default]
    Clear,
    Wet,
    Fogging,
    Frosting,
}

/// Inputs that transition [`GlassIssue::next`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GlassIssueEvent {
    Update {
        glass: Glass,
        wet_clarity: f64,
        fog_level: f64,
        frost_level: f64,
    },
    Stage(GlassIssue),
}

/// Edge-triggered spoken & sound cue emitted once per frost/fog onset or clear transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassCue {
    Frosting,
    Fogging,
    Clear,
}

impl GlassCue {
    pub fn spoken_line(self) -> &'static str {
        match self {
            GlassCue::Frosting => "Windshield frosting.",
            GlassCue::Fogging => "Windshield fogging.",
            GlassCue::Clear => "Windshield clear.",
        }
    }

    pub fn sound_key(self) -> &'static str {
        match self {
            GlassCue::Frosting => FROST_CUE_KEY,
            GlassCue::Fogging => FOG_CUE_KEY,
            GlassCue::Clear => GLASS_CLEAR_KEY,
        }
    }
}

impl GlassIssue {
    /// Transition function: the only place `GlassIssue` moves.
    pub fn next(self, event: GlassIssueEvent) -> GlassIssue {
        let (glass, wet_clarity, fog_level, frost_level) = match event {
            GlassIssueEvent::Stage(target) => return target,
            GlassIssueEvent::Update {
                glass,
                wet_clarity,
                fog_level,
                frost_level,
            } => (glass, wet_clarity, fog_level, frost_level),
        };
        let wet = (1.0 - wet_clarity.clamp(0.0, 1.0)).clamp(0.0, 1.0);
        let fog = fog_level.clamp(0.0, 1.0);
        let frost = frost_level.clamp(0.0, 1.0);
        if glass == Glass::Clear {
            // Frost or fog thin enough to see through still counts until it is
            // gone, so "Windshield clear." means the glass is bare. Announcing it
            // over leftover frost let frost return seconds after the driver
            // opened the window or stopped the engine (PR 947 review, 2026-12-04).
            return match self {
                GlassIssue::Frosting if frost > 0.0 => GlassIssue::Frosting,
                GlassIssue::Fogging if fog > 0.0 => GlassIssue::Fogging,
                _ => GlassIssue::Clear,
            };
        }
        let active = 1.0 - GLASS_HAZY_BELOW;
        if frost >= active {
            GlassIssue::Frosting
        } else if fog >= active {
            GlassIssue::Fogging
        } else if wet >= active {
            GlassIssue::Wet
        } else if frost > 0.0 && frost >= fog && frost >= wet {
            GlassIssue::Frosting
        } else if fog > 0.0 && fog >= wet {
            GlassIssue::Fogging
        } else if wet > 0.0 {
            GlassIssue::Wet
        } else if self != GlassIssue::Clear {
            self
        } else {
            GlassIssue::Wet
        }
    }

    /// Edge-triggered transition cue emitted once per onset or clear transition.
    ///
    /// Exterior wet-only transitions stay silent (no chatter on normal wiper cycles).
    pub fn transition_cue(from: GlassIssue, to: GlassIssue) -> Option<GlassCue> {
        match (from, to) {
            (old, GlassIssue::Frosting) if old != GlassIssue::Frosting => Some(GlassCue::Frosting),
            (old, GlassIssue::Fogging) if old != GlassIssue::Fogging => Some(GlassCue::Fogging),
            (GlassIssue::Frosting | GlassIssue::Fogging, GlassIssue::Clear) => {
                Some(GlassCue::Clear)
            }
            _ => None,
        }
    }

    /// Canonical tag reported by the agent server and accepted by `scenario`.
    pub fn name(self) -> &'static str {
        match self {
            GlassIssue::Clear => "clear",
            GlassIssue::Wet => "wet",
            GlassIssue::Fogging => "fogging",
            GlassIssue::Frosting => "frosting",
        }
    }

    /// Parse from a canonical tag.
    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag {
            "clear" => Some(GlassIssue::Clear),
            "wet" => Some(GlassIssue::Wet),
            "fogging" => Some(GlassIssue::Fogging),
            "frosting" => Some(GlassIssue::Frosting),
            _ => None,
        }
    }
}

/// Effective driver visibility (miles) factoring windshield clarity (`ASSUMED`).
///
/// Outside visibility stays intact while clarity is at or above [`GLASS_HAZY_BELOW`],
/// then scales multiplicatively down toward [`GLASS_BLOCKED_VIS_MI`] (`0.3` mi fog)
/// as clarity approaches `0.0`. Never raises visibility above `weather_vis_mi`.
pub fn effective_driver_visibility_mi(weather_vis_mi: f64, glass_clarity: f64) -> f64 {
    let weather_vis_mi = weather_vis_mi.max(0.0);
    let clarity = glass_clarity.clamp(0.0, 1.0);
    if clarity >= GLASS_HAZY_BELOW || weather_vis_mi <= GLASS_BLOCKED_VIS_MI {
        return weather_vis_mi;
    }
    let u = ((GLASS_HAZY_BELOW - clarity) / GLASS_HAZY_BELOW).clamp(0.0, 1.0);
    weather_vis_mi * (GLASS_BLOCKED_VIS_MI / weather_vis_mi).powf(u)
}

/// Blur intensity `0.0..=1.0` applied to the lane-position / lane-guide bed (`ASSUMED`).
pub fn lane_bed_blur_factor(glass_clarity: f64) -> f64 {
    let clarity = glass_clarity.clamp(0.0, 1.0);
    if clarity >= GLASS_HAZY_BELOW {
        return 0.0;
    }
    ((GLASS_HAZY_BELOW - clarity) / GLASS_HAZY_BELOW).clamp(0.0, 1.0)
}

/// Smear the stereo lane-position pan toward center as `blur` (`0..=1`) grows (`ASSUMED`).
pub fn blur_lane_pan(pan: f64, blur: f64) -> f64 {
    let scale = 1.0 - blur.clamp(0.0, 1.0) * (1.0 - LANE_PAN_BLUR_FLOOR);
    let out = pan.clamp(-1.0, 1.0) * scale;
    if out == 0.0 {
        0.0
    } else {
        out
    }
}

/// Attenuate the optional lane-guide tone gain as `blur` (`0..=1`) grows (`ASSUMED`).
pub fn blur_lane_guide_gain(base_gain: f64, blur: f64) -> f64 {
    let scale = 1.0 - blur.clamp(0.0, 1.0) * (1.0 - LANE_GUIDE_BLUR_FLOOR);
    base_gain.max(0.0) * scale
}

/// Discrete audio event emitted on each wiper pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WiperPass {
    WetSwipe,
    DrySqueak,
}

/// Inputs for stepping [`Windshield`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindshieldInput {
    pub weather: WeatherKind,
    pub speed_mps: f64,
    pub outside_temp_c: Option<f64>,
    pub engine_on: bool,
    pub fan: FanSpeed,
    pub mode: ClimateMode,
    pub window_open: bool,
}

/// Frame output from stepping [`Windshield`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindshieldStep {
    pub pass: Option<WiperPass>,
    /// Rain-on-glass loop `(key, volume, rate)` if precipitating liquid/ice.
    pub rain_glass: Option<(&'static str, f64, f64)>,
    /// Edge-triggered frost/fog onset or clear cue.
    pub cue: Option<GlassCue>,
}

/// Desired rain-on-glass cab loop `(key, volume, rate)` (`ASSUMED`).
///
/// Snow stays silent by design (`docs/weather-wiper-audio-notes.md`).
pub fn rain_glass_bed(weather: WeatherKind, speed_mps: f64) -> Option<(&'static str, f64, f64)> {
    let s = (speed_mps.max(0.0) / CLARITY_SPEED_REF_MPS).min(1.0);
    match weather {
        WeatherKind::Ice | WeatherKind::Rain => {
            Some((RAIN_GLASS_LIGHT_KEY, 0.28 + 0.14 * s, 0.92 + 0.16 * s))
        }
        WeatherKind::HeavyRain => Some((RAIN_GLASS_MEDIUM_KEY, 0.40 + 0.18 * s, 0.94 + 0.14 * s)),
        WeatherKind::Thunderstorm => Some((RAIN_GLASS_HEAVY_KEY, 0.50 + 0.20 * s, 0.95 + 0.15 * s)),
        WeatherKind::Clear
        | WeatherKind::Cloudy
        | WeatherKind::Fog
        | WeatherKind::Wind
        | WeatherKind::Snow => None,
    }
}

/// Complete windshield, wiper, frost, and interior fog simulation state.
#[derive(Clone, Debug, PartialEq)]
pub struct Windshield {
    wipers: Wipers,
    glass: Glass,
    issue: GlassIssue,
    wet_clarity: f64,
    fog_level: f64,
    frost_level: f64,
    pass_timer_s: f64,
}

impl Default for Windshield {
    fn default() -> Self {
        Self {
            wipers: Wipers::Off,
            glass: Glass::Clear,
            issue: GlassIssue::Clear,
            wet_clarity: 1.0,
            fog_level: 0.0,
            frost_level: 0.0,
            pass_timer_s: 0.0,
        }
    }
}

impl Windshield {
    pub fn new() -> Self {
        Self::default()
    }

    /// Cold-start windshield for a parked engine-off truck below freezing:
    /// starts [`Glass::Blocked`] by frost without firing an onset transition cue.
    pub fn cold_start_frosted(temp_c: f64) -> Self {
        let frost_level = frost_cap(temp_c).max(FROST_CAP_MILD);
        let clarity = (1.0 - frost_level).clamp(0.0, 1.0);
        let glass = Glass::Clear.next(GlassEvent::Clarity(clarity));
        Self {
            wipers: Wipers::Off,
            glass,
            issue: GlassIssue::Frosting,
            wet_clarity: 1.0,
            fog_level: 0.0,
            frost_level,
            pass_timer_s: 0.0,
        }
    }

    pub fn wipers(&self) -> Wipers {
        self.wipers
    }

    pub fn glass(&self) -> Glass {
        self.glass
    }

    pub fn issue(&self) -> GlassIssue {
        self.issue
    }

    pub fn wet_clarity(&self) -> f64 {
        self.wet_clarity
    }

    pub fn fog_level(&self) -> f64 {
        self.fog_level
    }

    pub fn frost_level(&self) -> f64 {
        self.frost_level
    }

    /// Combined windshield clarity `0.0..=1.0`, taking the worst of exterior
    /// precipitation, interior fog, and frost.
    pub fn clarity(&self) -> f64 {
        self.wet_clarity
            .min(1.0 - self.fog_level)
            .min(1.0 - self.frost_level)
            .clamp(0.0, 1.0)
    }

    pub fn lane_blur(&self) -> f64 {
        lane_bed_blur_factor(self.clarity())
    }

    pub fn status_line(&self) -> Option<&'static str> {
        if self.glass == Glass::Clear {
            return None;
        }
        match self.issue {
            GlassIssue::Frosting => Some("Windshield: frosted"),
            GlassIssue::Fogging => Some("Windshield: fogged"),
            GlassIssue::Wet | GlassIssue::Clear => self.glass.status_line(),
        }
    }

    pub fn weather_suffix(&self, weather: WeatherKind) -> Option<&'static str> {
        if self.glass == Glass::Clear {
            return None;
        }
        match self.issue {
            GlassIssue::Frosting => Some("Windshield frosted."),
            GlassIssue::Fogging => Some("Windshield fogged."),
            GlassIssue::Wet | GlassIssue::Clear => self.glass.weather_suffix(weather),
        }
    }

    /// Cycle wiper speed (`Off -> Intermittent -> Low -> High -> Off`) and
    /// return its two-word spoken confirmation.
    pub fn step_wipers(&mut self) -> &'static str {
        let was_off = self.wipers == Wipers::Off;
        self.wipers = self.wipers.next();
        if was_off || self.wipers == Wipers::Off {
            self.pass_timer_s = 0.0;
        }
        self.wipers.spoken_confirmation()
    }

    /// Set wipers directly (for `auto_wipers` or `scenario` staging).
    pub fn set_wipers(&mut self, wipers: Wipers) {
        if self.wipers != wipers && (self.wipers == Wipers::Off || wipers == Wipers::Off) {
            self.pass_timer_s = 0.0;
        }
        self.wipers = wipers;
    }

    /// Stage a glass band directly (for `scenario` staging).
    pub fn set_glass(&mut self, glass: Glass) {
        self.wet_clarity = glass.default_clarity();
        self.fog_level = 0.0;
        self.frost_level = 0.0;
        self.glass = self.glass.next(GlassEvent::Stage(glass));
        self.issue = GlassIssue::Clear.next(GlassIssueEvent::Update {
            glass: self.glass,
            wet_clarity: self.wet_clarity,
            fog_level: self.fog_level,
            frost_level: self.frost_level,
        });
    }

    /// Stage an exact clarity fraction `0.0..=1.0` (for `scenario` staging).
    pub fn set_clarity(&mut self, clarity: f64) {
        self.wet_clarity = clarity.clamp(0.0, 1.0);
        self.fog_level = 0.0;
        self.frost_level = 0.0;
        // Reset through Clear first when staging so direct clarity placement
        // maps deterministically without hysteresis memory from an old band.
        self.glass = Glass::Clear.next(GlassEvent::Clarity(self.clarity()));
        self.issue = GlassIssue::Clear.next(GlassIssueEvent::Update {
            glass: self.glass,
            wet_clarity: self.wet_clarity,
            fog_level: self.fog_level,
            frost_level: self.frost_level,
        });
    }

    /// Stage a specific [`GlassIssue`] directly (for `scenario` staging).
    pub fn set_issue(&mut self, issue: GlassIssue) {
        match issue {
            GlassIssue::Clear => {
                self.wet_clarity = 1.0;
                self.fog_level = 0.0;
                self.frost_level = 0.0;
            }
            GlassIssue::Wet => {
                self.wet_clarity = 0.55;
                self.fog_level = 0.0;
                self.frost_level = 0.0;
            }
            GlassIssue::Fogging => {
                self.wet_clarity = 1.0;
                self.fog_level = FOG_CAP;
                self.frost_level = 0.0;
            }
            GlassIssue::Frosting => {
                self.wet_clarity = 1.0;
                self.fog_level = 0.0;
                self.frost_level = FROST_CAP_DEEP_COLD;
            }
        }
        self.glass = Glass::Clear.next(GlassEvent::Clarity(self.clarity()));
        self.issue = self.issue.next(GlassIssueEvent::Stage(issue));
    }

    /// Stage an exact frost fraction `0.0..=1.0` (for `scenario` staging).
    pub fn set_frost(&mut self, frost: f64) {
        self.frost_level = frost.clamp(0.0, 1.0);
        self.glass = Glass::Clear.next(GlassEvent::Clarity(self.clarity()));
        self.issue = GlassIssue::Clear.next(GlassIssueEvent::Update {
            glass: self.glass,
            wet_clarity: self.wet_clarity,
            fog_level: self.fog_level,
            frost_level: self.frost_level,
        });
    }

    /// Stage an exact interior fog fraction `0.0..=1.0` (for `scenario` staging).
    pub fn set_fog(&mut self, fog: f64) {
        self.fog_level = fog.clamp(0.0, 1.0);
        self.glass = Glass::Clear.next(GlassEvent::Clarity(self.clarity()));
        self.issue = GlassIssue::Clear.next(GlassIssueEvent::Update {
            glass: self.glass,
            wet_clarity: self.wet_clarity,
            fog_level: self.fog_level,
            frost_level: self.frost_level,
        });
    }

    /// Advance exterior wetness, frost, interior fog, and wiper pass timing over `dt_real_s`.
    ///
    /// - Wipers clear exterior precipitation only, when `engine_on` is true.
    /// - Heat (with engine running, fan non-off, and driver window up) clears and prevents frost.
    ///   Air conditioning does NOT clear frost; below freezing with window open, frost returns.
    /// - Either Heat or Air conditioning (with engine running and fan non-off) clears and prevents
    ///   interior fog.
    pub fn step(&mut self, input: WindshieldInput, dt_real_s: f64) -> WindshieldStep {
        let rain_glass = rain_glass_bed(input.weather, input.speed_mps);
        if dt_real_s <= 0.0 {
            return WindshieldStep {
                pass: None,
                rain_glass,
                cue: None,
            };
        }

        // 1. Exterior precipitation & wipers.
        let wet = wetting_rate_per_s(input.weather, input.speed_mps);
        let wiper_clear = if input.engine_on {
            self.wipers.clearing_rate_per_s()
        } else {
            0.0
        };
        let prev_wet_clarity = self.wet_clarity;
        self.wet_clarity = (self.wet_clarity + (wiper_clear - wet) * dt_real_s).clamp(0.0, 1.0);

        // 2. Frost channel.
        let effective_heat = input.engine_on
            && input.mode == ClimateMode::Heat
            && input.fan != FanSpeed::Off
            && !input.window_open;
        if effective_heat {
            self.frost_level =
                (self.frost_level - frost_clear_rate_per_s(input.fan) * dt_real_s).max(0.0);
        } else if let Some(temp_c) = input.outside_temp_c {
            if temp_c < FROST_BELOW_C {
                let cap = frost_cap(temp_c);
                let rate = frost_build_rate_per_s(temp_c);
                if self.frost_level < cap {
                    self.frost_level = (self.frost_level + rate * dt_real_s).min(cap);
                }
            } else {
                self.frost_level = (self.frost_level - FROST_THAW_PER_S * dt_real_s).max(0.0);
            }
        }

        // 3. Interior fog channel.
        let effective_blower = input.engine_on && input.fan != FanSpeed::Off;
        if effective_blower {
            self.fog_level =
                (self.fog_level - fog_clear_rate_per_s(input.fan) * dt_real_s).max(0.0);
        } else {
            let fog_rate = fog_build_rate_per_s(input.weather, input.outside_temp_c);
            if fog_rate > 0.0 {
                if self.fog_level < FOG_CAP {
                    self.fog_level = (self.fog_level + fog_rate * dt_real_s).min(FOG_CAP);
                }
            } else if input.outside_temp_c.is_some() {
                self.fog_level = (self.fog_level - FOG_DISSIPATE_PER_S * dt_real_s).max(0.0);
            }
        }

        // 4. Glass band & issue transitions.
        self.glass = self.glass.next(GlassEvent::Clarity(self.clarity()));
        let next_issue = self.issue.next(GlassIssueEvent::Update {
            glass: self.glass,
            wet_clarity: self.wet_clarity,
            fog_level: self.fog_level,
            frost_level: self.frost_level,
        });
        let cue = GlassIssue::transition_cue(self.issue, next_issue);
        self.issue = next_issue;

        // 5. Wiper swipe / dry squeak audio event (based strictly on exterior wetness).
        let pass = if !input.engine_on || self.wipers == Wipers::Off {
            self.pass_timer_s = 0.0;
            None
        } else {
            self.pass_timer_s -= dt_real_s;
            if self.pass_timer_s <= 0.0 {
                self.pass_timer_s = self
                    .wipers
                    .pass_interval_s(input.speed_mps)
                    .unwrap_or(WIPER_LOW_INTERVAL_S);
                let dry_glass = wet == 0.0 && prev_wet_clarity >= 0.99;
                let too_fast_for_snow = self.wipers == Wipers::High
                    && input.weather == WeatherKind::Snow
                    && prev_wet_clarity >= 0.99;
                Some(if dry_glass || too_fast_for_snow {
                    WiperPass::DrySqueak
                } else {
                    WiperPass::WetSwipe
                })
            } else {
                None
            }
        };

        WindshieldStep {
            pass,
            rain_glass,
            cue,
        }
    }
}

#[cfg(test)]
mod tests;
