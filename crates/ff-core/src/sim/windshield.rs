//! Windshield clarity, wipers, rain-on-glass sound bed, and lane-bed blur.
//!
//! Step 2 of the Winter cab design (`docs/winter-cab-design.md`): rain and wet
//! snow cloud the windshield over real time (faster at highway speed), and the
//! wipers clear it at their sweep rate. Reduced clarity blurs ONLY the lane
//! position / lane-guide bed and lowers effective driver visibility toward fog
//! values for hazard reaction slack and visual fog; radar assists, state
//! troopers, lane-keeping availability, engine audio, and speech stay untouched.

use crate::cab_sounds::{RAIN_GLASS_HEAVY_KEY, RAIN_GLASS_LIGHT_KEY, RAIN_GLASS_MEDIUM_KEY};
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

/// Wetting rate (`clarity` lost per real second) for `weather` at `speed_mps` (`ASSUMED`).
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

/// Frame output from stepping [`Windshield`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindshieldStep {
    pub pass: Option<WiperPass>,
    /// Rain-on-glass loop `(key, volume, rate)` if precipitating liquid/ice.
    pub rain_glass: Option<(&'static str, f64, f64)>,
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

/// Complete windshield and wiper simulation state.
#[derive(Clone, Debug, PartialEq)]
pub struct Windshield {
    wipers: Wipers,
    glass: Glass,
    clarity: f64,
    pass_timer_s: f64,
}

impl Default for Windshield {
    fn default() -> Self {
        Self {
            wipers: Wipers::Off,
            glass: Glass::Clear,
            clarity: 1.0,
            pass_timer_s: 0.0,
        }
    }
}

impl Windshield {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn wipers(&self) -> Wipers {
        self.wipers
    }

    pub fn glass(&self) -> Glass {
        self.glass
    }

    pub fn clarity(&self) -> f64 {
        self.clarity
    }

    pub fn lane_blur(&self) -> f64 {
        lane_bed_blur_factor(self.clarity)
    }

    pub fn status_line(&self) -> Option<&'static str> {
        self.glass.status_line()
    }

    pub fn weather_suffix(&self, weather: WeatherKind) -> Option<&'static str> {
        self.glass.weather_suffix(weather)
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
        self.clarity = glass.default_clarity();
        self.glass = self.glass.next(GlassEvent::Stage(glass));
    }

    /// Stage an exact clarity fraction `0.0..=1.0` (for `scenario` staging).
    pub fn set_clarity(&mut self, clarity: f64) {
        self.clarity = clarity.clamp(0.0, 1.0);
        // Reset through Clear first when staging so direct clarity placement
        // maps deterministically without hysteresis memory from an old band.
        self.glass = Glass::Clear.next(GlassEvent::Clarity(self.clarity));
    }

    /// Advance clarity and wiper pass timing over `dt_real_s`.
    ///
    /// Wipers only run and clear glass when `engine_on` is true (matching the
    /// cab blower rule); precipitation still accumulates with the engine off.
    pub fn step(
        &mut self,
        weather: WeatherKind,
        speed_mps: f64,
        engine_on: bool,
        dt_real_s: f64,
    ) -> WindshieldStep {
        let rain_glass = rain_glass_bed(weather, speed_mps);
        if dt_real_s <= 0.0 {
            return WindshieldStep {
                pass: None,
                rain_glass,
            };
        }
        let wet = wetting_rate_per_s(weather, speed_mps);
        let clear = if engine_on {
            self.wipers.clearing_rate_per_s()
        } else {
            0.0
        };
        let prev_clarity = self.clarity;
        self.clarity = (self.clarity + (clear - wet) * dt_real_s).clamp(0.0, 1.0);
        self.glass = self.glass.next(GlassEvent::Clarity(self.clarity));

        let pass = if !engine_on || self.wipers == Wipers::Off {
            self.pass_timer_s = 0.0;
            None
        } else {
            self.pass_timer_s -= dt_real_s;
            if self.pass_timer_s <= 0.0 {
                self.pass_timer_s = self
                    .wipers
                    .pass_interval_s(speed_mps)
                    .unwrap_or(WIPER_LOW_INTERVAL_S);
                let dry_glass = wet == 0.0 && prev_clarity >= 0.99;
                let too_fast_for_snow = self.wipers == Wipers::High
                    && weather == WeatherKind::Snow
                    && prev_clarity >= 0.99;
                Some(if dry_glass || too_fast_for_snow {
                    WiperPass::DrySqueak
                } else {
                    WiperPass::WetSwipe
                })
            } else {
                None
            }
        };

        WindshieldStep { pass, rain_glass }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

        // Dry wipers squeak once per pass when engine is on.
        assert_eq!(ws.step_wipers(), "Wipers intermittent.");
        let dry_off = ws.step(WeatherKind::Clear, 25.0, false, 1.0);
        assert_eq!(dry_off.pass, None, "wipers do not move with engine off");
        let dry_on = ws.step(WeatherKind::Clear, 25.0, true, 0.1);
        assert_eq!(dry_on.pass, Some(WiperPass::DrySqueak));

        // Heavy rain with wipers off drops Clear -> Hazy -> Blocked.
        ws.set_wipers(Wipers::Off);
        for _ in 0..4 {
            ws.step(WeatherKind::HeavyRain, 30.0, true, 1.0);
        }
        assert_eq!(ws.glass(), Glass::Hazy);
        assert_eq!(ws.status_line(), Some("Windshield: hazy"));
        assert_eq!(
            ws.weather_suffix(WeatherKind::HeavyRain),
            Some("Windshield hazy.")
        );
        for _ in 0..4 {
            ws.step(WeatherKind::HeavyRain, 30.0, true, 1.0);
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
        let first_wet = ws.step(WeatherKind::HeavyRain, 30.0, true, 0.1);
        assert_eq!(first_wet.pass, Some(WiperPass::WetSwipe));
        assert_eq!(
            first_wet.rain_glass.map(|r| r.0),
            Some(RAIN_GLASS_MEDIUM_KEY)
        );
        for _ in 0..10 {
            ws.step(WeatherKind::HeavyRain, 30.0, true, 1.0);
        }
        assert_eq!(ws.glass(), Glass::Clear);
        assert!((ws.clarity() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn intermittent_cadence_scales_with_speed_and_snow_keeps_rain_bed_silent() {
        let parked = Wipers::Intermittent.pass_interval_s(0.0).unwrap();
        let fast = Wipers::Intermittent.pass_interval_s(30.0).unwrap();
        assert!(parked > fast);
        assert_eq!(Wipers::Off.pass_interval_s(30.0), None);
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

        // Finishing the final bit of residual moisture plays WetSwipe, not DrySqueak;
        // the next pass once already dry squeaks.
        let mut finish = Windshield::new();
        finish.set_clarity(0.97);
        finish.set_wipers(Wipers::Low);
        let clearing = finish.step(WeatherKind::Clear, 25.0, true, 0.5);
        assert_eq!(clearing.pass, Some(WiperPass::WetSwipe));
        assert_eq!(finish.clarity(), 1.0);
        let dry_after = finish.step(WeatherKind::Clear, 25.0, true, WIPER_LOW_INTERVAL_S);
        assert_eq!(dry_after.pass, Some(WiperPass::DrySqueak));
    }
}
