//! The driver window and the cab climate: pure ambience.
//!
//! A player asked to open the window and run the heater or the air
//! conditioning (2026-10-17). Nothing here touches the drive: no fuel cost,
//! no fatigue effect, no warning about rain coming in. A comfort mechanic
//! would add a new way to be wrong and new spoken warnings, and neither the
//! fuel cost of a class 8 air conditioner nor the alertness benefit of cold
//! air has a source this game could cite. What changes is the sound.
//!
//! Every drive starts with the window up and the fan off; none of it is
//! saved. The state lives here, headless, so a test can assert what a key
//! press did without a game.

pub use super::windshield::{
    blur_lane_guide_gain, blur_lane_pan, effective_driver_visibility_mi, fog_build_rate_per_s,
    fog_clear_rate_per_s, frost_build_rate_per_s, frost_cap, frost_clear_rate_per_s,
    is_fog_weather, lane_bed_blur_factor, rain_glass_bed, recommended_climate, wetting_rate_per_s,
    Glass, GlassCue, GlassEvent, GlassIssue, GlassIssueEvent, Windshield, WindshieldInput,
    WindshieldStep, WiperArm, Wipers, DEEP_COLD_BELOW_C, FOG_BELOW_C, FROST_BELOW_C,
};

/// Seconds the glass takes to travel all the way, which is also how long
/// the window motor runs. The outside sounds follow the glass, so the cab
/// opens up over the same two seconds the motor is heard.
pub const GLASS_TRAVEL_S: f64 = 2.0;

/// How much louder the outside sounds (the tires, rain, the weather wind)
/// get with the window all the way down: 0.7 over sealed, about 4.6 dB.
pub const OUTSIDE_LIFT_OPEN: f64 = 0.7;
/// The wind rush through the open window at highway speed and above.
pub const WIND_RUSH_FULL: f64 = 0.7;
/// The road speed (m/s, about 67 mph) where the wind rush is at full level.
/// It rises with the square of speed below that, the way air pressure does.
pub const WIND_RUSH_FULL_MPS: f64 = 30.0;

/// The blower's four positions, in the order one key steps through them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FanSpeed {
    #[default]
    Off,
    Low,
    Medium,
    High,
}

impl FanSpeed {
    /// The next position, wrapping from high back to off.
    pub fn next(self) -> Self {
        match self {
            FanSpeed::Off => FanSpeed::Low,
            FanSpeed::Low => FanSpeed::Medium,
            FanSpeed::Medium => FanSpeed::High,
            FanSpeed::High => FanSpeed::Off,
        }
    }

    /// Loop gain and playback rate of the blower at this position.
    pub fn mix(self) -> Option<(f64, f64)> {
        match self {
            FanSpeed::Off => None,
            FanSpeed::Low => Some((0.25, 0.85)),
            FanSpeed::Medium => Some((0.4, 1.0)),
            FanSpeed::High => Some((0.6, 1.15)),
        }
    }

    /// Canonical tag reported by the agent server and accepted by `scenario`.
    pub fn name(self) -> &'static str {
        match self {
            FanSpeed::Off => "off",
            FanSpeed::Low => "low",
            FanSpeed::Medium => "medium",
            FanSpeed::High => "high",
        }
    }

    /// Parse from a canonical tag.
    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag {
            "off" => Some(FanSpeed::Off),
            "low" => Some(FanSpeed::Low),
            "medium" => Some(FanSpeed::Medium),
            "high" => Some(FanSpeed::High),
            _ => None,
        }
    }
}

/// Whether the fan blows warm or cold air.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClimateMode {
    Heat,
    AirConditioning,
}

impl ClimateMode {
    pub fn other(self) -> Self {
        match self {
            ClimateMode::Heat => ClimateMode::AirConditioning,
            ClimateMode::AirConditioning => ClimateMode::Heat,
        }
    }

    /// Canonical tag reported by the agent server and accepted by `scenario`.
    pub fn name(self) -> &'static str {
        match self {
            ClimateMode::Heat => "heat",
            ClimateMode::AirConditioning => "ac",
        }
    }

    /// Parse from a canonical tag.
    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag {
            "heat" => Some(ClimateMode::Heat),
            "ac" | "air_conditioning" => Some(ClimateMode::AirConditioning),
            _ => None,
        }
    }
}

/// Below this outside temperature a drive starts on heat, at or above it on
/// air conditioning, so the first fan press blows the air a driver would
/// reach for. 18 °C is the usual indoor comfort floor.
pub const HEAT_BELOW_C: f64 = 18.0;

/// The driver's window: where the glass is and which way it is going.
///
/// One enum where a bool (the switch) and a float (the glass) used to travel
/// together. The switch can be flipped while the glass is moving, and the
/// glass turns round from where it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Window {
    Up,
    /// Going down; `glass` is how far, 0 up to 1 down.
    Lowering {
        glass: f64,
    },
    Down,
    /// Going up; `glass` is how far down it still is.
    Raising {
        glass: f64,
    },
}

/// What moves the window: the switch, or real time passing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WindowEvent {
    Switch,
    Tick { dt_real_s: f64 },
}

impl Window {
    /// The window after `event`. The only place the window moves.
    pub fn next(self, event: WindowEvent) -> Window {
        match (self, event) {
            (Window::Up, WindowEvent::Switch) => Window::Lowering { glass: 0.0 },
            (Window::Lowering { glass }, WindowEvent::Switch) => Window::Raising { glass },
            (Window::Down, WindowEvent::Switch) => Window::Raising { glass: 1.0 },
            (Window::Raising { glass }, WindowEvent::Switch) => Window::Lowering { glass },
            (Window::Lowering { glass }, WindowEvent::Tick { dt_real_s }) if dt_real_s > 0.0 => {
                let glass = glass + dt_real_s / GLASS_TRAVEL_S;
                if glass >= 1.0 {
                    Window::Down
                } else {
                    Window::Lowering { glass }
                }
            }
            (Window::Raising { glass }, WindowEvent::Tick { dt_real_s }) if dt_real_s > 0.0 => {
                let glass = glass - dt_real_s / GLASS_TRAVEL_S;
                if glass <= 0.0 {
                    Window::Up
                } else {
                    Window::Raising { glass }
                }
            }
            (window, WindowEvent::Tick { .. }) => window,
        }
    }

    /// Where the glass is, 0 up to 1 down.
    pub fn glass(self) -> f64 {
        match self {
            Window::Up => 0.0,
            Window::Down => 1.0,
            Window::Lowering { glass } | Window::Raising { glass } => glass,
        }
    }

    /// Where the switch sent it: down, or on its way down.
    pub fn switched_open(self) -> bool {
        matches!(self, Window::Lowering { .. } | Window::Down)
    }

    /// The state's name, as the agent server reports it.
    pub fn name(self) -> &'static str {
        match self {
            Window::Up => "up",
            Window::Lowering { .. } => "lowering",
            Window::Down => "down",
            Window::Raising { .. } => "raising",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CabState {
    window: Window,
    pub fan: FanSpeed,
    pub mode: ClimateMode,
    pub windshield: Windshield,
}

impl Default for CabState {
    fn default() -> Self {
        Self::for_outside(None, false)
    }
}

impl CabState {
    /// A fresh cab: window up, fan off, the mode picked by the weather.
    ///
    /// A truck parked below freezing with the engine off cold-starts with the
    /// windshield blocked by frost; an idling truck starts clear.
    pub fn for_outside(temperature_c: Option<f64>, engine_on: bool) -> Self {
        let mode = match temperature_c {
            Some(t) if t >= HEAT_BELOW_C => ClimateMode::AirConditioning,
            _ => ClimateMode::Heat,
        };
        let windshield = match temperature_c {
            Some(t) if !engine_on && t < FROST_BELOW_C => Windshield::cold_start_frosted(t),
            _ => Windshield::default(),
        };
        Self {
            window: Window::Up,
            fan: FanSpeed::Off,
            mode,
            windshield,
        }
    }

    pub fn window_open(&self) -> bool {
        self.window.switched_open()
    }

    /// The window's state machine.
    pub fn window(&self) -> Window {
        self.window
    }

    /// Put the window all the way up or down at once, for a staged drive.
    pub fn set_window(&mut self, down: bool) {
        self.window = if down { Window::Down } else { Window::Up };
    }

    /// Where the glass is, 0 up to 1 down.
    pub fn glass(&self) -> f64 {
        self.window.glass()
    }

    /// Flip the window and return what to say.
    pub fn toggle_window(&mut self) -> &'static str {
        self.window = self.window.next(WindowEvent::Switch);
        if self.window_open() {
            "Driver window down."
        } else {
            "Driver window up."
        }
    }

    /// Step the fan and return what to say. Each line is a whole literal
    /// so a catalog can translate it as a unit.
    pub fn step_fan(&mut self) -> &'static str {
        self.fan = self.fan.next();
        match self.fan {
            FanSpeed::Off => "Fan off.",
            FanSpeed::Low => "Fan low.",
            FanSpeed::Medium => "Fan medium.",
            FanSpeed::High => "Fan high.",
        }
    }

    /// Flip heat and air conditioning and return what to say.
    pub fn toggle_mode(&mut self) -> &'static str {
        self.mode = self.mode.other();
        match self.mode {
            ClimateMode::Heat => "Heat.",
            ClimateMode::AirConditioning => "Air conditioning.",
        }
    }

    /// Step the windshield wipers and return the two-word confirmation.
    pub fn step_wipers(&mut self) -> &'static str {
        self.windshield.step_wipers()
    }

    pub fn wipers(&self) -> Wipers {
        self.windshield.wipers()
    }

    /// Where the wiper arm is on the glass.
    pub fn wiper_arm(&self) -> WiperArm {
        self.windshield.arm()
    }

    /// What the wiper blades meet, `0.0` wet to `1.0` dry.
    pub fn wiper_dryness(&self) -> f64 {
        self.windshield.dryness()
    }

    /// Intermittent sweeps started so far, wrapping.
    pub fn wiper_relays(&self) -> u32 {
        self.windshield.relays()
    }

    pub fn set_wipers(&mut self, wipers: Wipers) {
        self.windshield.set_wipers(wipers);
    }

    pub fn windshield_glass(&self) -> Glass {
        self.windshield.glass()
    }

    pub fn windshield_clarity(&self) -> f64 {
        self.windshield.clarity()
    }

    pub fn windshield_wet_clarity(&self) -> f64 {
        self.windshield.wet_clarity()
    }

    pub fn windshield_frost(&self) -> f64 {
        self.windshield.frost_level()
    }

    pub fn windshield_fog(&self) -> f64 {
        self.windshield.fog_level()
    }

    pub fn windshield_issue(&self) -> GlassIssue {
        self.windshield.issue()
    }

    pub fn set_windshield_glass(&mut self, glass: Glass) {
        self.windshield.set_glass(glass);
    }

    pub fn set_windshield_clarity(&mut self, clarity: f64) {
        self.windshield.set_clarity(clarity);
    }

    pub fn set_windshield_issue(&mut self, issue: GlassIssue) {
        self.windshield.set_issue(issue);
    }

    pub fn set_windshield_frost(&mut self, frost: f64) {
        self.windshield.set_frost(frost);
    }

    pub fn set_windshield_fog(&mut self, fog: f64) {
        self.windshield.set_fog(fog);
    }

    pub fn step_windshield(
        &mut self,
        weather: crate::sim::weather::WeatherKind,
        speed_mps: f64,
        outside_temp_c: Option<f64>,
        engine_on: bool,
        dt_real_s: f64,
    ) -> WindshieldStep {
        let input = WindshieldInput {
            weather,
            speed_mps,
            outside_temp_c,
            engine_on,
            fan: self.fan,
            mode: self.mode,
            window_open: self.window_open(),
        };
        self.windshield.step(input, dt_real_s)
    }

    pub fn windshield_status_line(&self) -> Option<&'static str> {
        self.windshield.status_line()
    }

    pub fn windshield_weather_suffix(
        &self,
        weather: crate::sim::weather::WeatherKind,
    ) -> Option<&'static str> {
        self.windshield.weather_suffix(weather)
    }

    /// Whether the compressor clutch should click in: air conditioning with
    /// the fan running.
    pub fn compressor_on(&self) -> bool {
        self.mode == ClimateMode::AirConditioning && self.fan != FanSpeed::Off
    }

    /// Move the glass toward where the switch sent it, over real seconds.
    pub fn step(&mut self, dt_real_s: f64) {
        self.window = self.window.next(WindowEvent::Tick { dt_real_s });
    }

    /// Gain multiplier for the outside sounds.
    pub fn outside_lift(&self) -> f64 {
        1.0 + OUTSIDE_LIFT_OPEN * self.glass()
    }

    /// Level of the wind rush through the window; 0 means stop the loop.
    pub fn wind_rush_gain(&self, speed_mps: f64) -> f64 {
        let s = (speed_mps.max(0.0) / WIND_RUSH_FULL_MPS).min(1.0);
        self.glass() * s * s * WIND_RUSH_FULL
    }

    /// Playback rate of the wind rush: a little higher as the air speeds up.
    pub fn wind_rush_rate(speed_mps: f64) -> f64 {
        0.8 + 0.4 * (speed_mps.max(0.0) / WIND_RUSH_FULL_MPS).min(1.0)
    }

    /// The status screen's cab line, only when something differs from a
    /// fresh cab. The mode is named only while the fan blows it. Whole
    /// literals, for the same reason as the key lines.
    pub fn status_line(&self) -> Option<&'static str> {
        use ClimateMode::{AirConditioning as Ac, Heat};
        use FanSpeed::{High, Low, Medium, Off};
        Some(match (self.window_open(), self.fan, self.mode) {
            (false, Off, _) => return None,
            (true, Off, _) => "Cab: driver window down",
            (false, Low, Heat) => "Cab: fan low, heat",
            (false, Medium, Heat) => "Cab: fan medium, heat",
            (false, High, Heat) => "Cab: fan high, heat",
            (false, Low, Ac) => "Cab: fan low, air conditioning",
            (false, Medium, Ac) => "Cab: fan medium, air conditioning",
            (false, High, Ac) => "Cab: fan high, air conditioning",
            (true, Low, Heat) => "Cab: driver window down, fan low, heat",
            (true, Medium, Heat) => "Cab: driver window down, fan medium, heat",
            (true, High, Heat) => "Cab: driver window down, fan high, heat",
            (true, Low, Ac) => "Cab: driver window down, fan low, air conditioning",
            (true, Medium, Ac) => "Cab: driver window down, fan medium, air conditioning",
            (true, High, Ac) => "Cab: driver window down, fan high, air conditioning",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_cab_is_closed_and_quiet_and_says_nothing() {
        let cab = CabState::default();
        assert!(!cab.window_open());
        assert_eq!(cab.fan, FanSpeed::Off);
        assert_eq!(cab.status_line(), None);
        assert_eq!(cab.outside_lift(), 1.0);
        assert_eq!(cab.wind_rush_gain(30.0), 0.0);
    }

    #[test]
    fn the_mode_starts_on_what_the_weather_asks_for() {
        assert_eq!(
            CabState::for_outside(Some(-5.0), false).mode,
            ClimateMode::Heat
        );
        assert_eq!(
            CabState::for_outside(Some(30.0), false).mode,
            ClimateMode::AirConditioning
        );
        assert_eq!(CabState::for_outside(None, false).mode, ClimateMode::Heat);
    }

    #[test]
    fn cold_start_parks_blocked_below_freezing_while_idling_starts_clear() {
        let parked_mild = CabState::for_outside(Some(-5.0), false);
        assert_eq!(parked_mild.windshield_glass(), Glass::Blocked);
        assert_eq!(parked_mild.windshield_issue(), GlassIssue::Frosting);
        assert_eq!(
            parked_mild.windshield_status_line(),
            Some("Windshield: frosted")
        );

        let parked_deep = CabState::for_outside(Some(-25.0), false);
        assert_eq!(parked_deep.windshield_glass(), Glass::Blocked);
        assert_eq!(parked_deep.windshield_issue(), GlassIssue::Frosting);
        assert!(parked_deep.windshield_frost() > parked_mild.windshield_frost());

        let idling = CabState::for_outside(Some(-25.0), true);
        assert_eq!(idling.windshield_glass(), Glass::Clear);
        assert_eq!(idling.windshield_issue(), GlassIssue::Clear);
        assert_eq!(idling.windshield_frost(), 0.0);
        assert_eq!(idling.windshield_status_line(), None);

        let parked_above_freezing = CabState::for_outside(Some(0.0), false);
        assert_eq!(parked_above_freezing.windshield_glass(), Glass::Clear);
        assert_eq!(parked_above_freezing.windshield_issue(), GlassIssue::Clear);
    }

    #[test]
    fn fan_and_climate_tags_round_trip() {
        for fan in [
            FanSpeed::Off,
            FanSpeed::Low,
            FanSpeed::Medium,
            FanSpeed::High,
        ] {
            assert_eq!(FanSpeed::from_tag(fan.name()), Some(fan));
        }
        assert_eq!(FanSpeed::from_tag("turbo"), None);
        assert_eq!(ClimateMode::from_tag("heat"), Some(ClimateMode::Heat));
        assert_eq!(
            ClimateMode::from_tag("ac"),
            Some(ClimateMode::AirConditioning)
        );
        assert_eq!(
            ClimateMode::from_tag("air_conditioning"),
            Some(ClimateMode::AirConditioning)
        );
        assert_eq!(ClimateMode::from_tag("defrost"), None);
    }

    #[test]
    fn the_glass_takes_its_travel_time_and_the_outside_follows_it() {
        let mut cab = CabState::default();
        assert_eq!(cab.toggle_window(), "Driver window down.");
        cab.step(GLASS_TRAVEL_S / 2.0);
        assert!((cab.glass() - 0.5).abs() < 1e-9);
        assert!((cab.outside_lift() - (1.0 + OUTSIDE_LIFT_OPEN / 2.0)).abs() < 1e-9);
        cab.step(GLASS_TRAVEL_S);
        assert_eq!(cab.glass(), 1.0);
        assert_eq!(cab.toggle_window(), "Driver window up.");
        cab.step(GLASS_TRAVEL_S * 3.0);
        assert_eq!(cab.glass(), 0.0);
    }

    #[test]
    fn the_window_moves_by_its_transition_table() {
        use Window::*;
        use WindowEvent::*;
        let half = GLASS_TRAVEL_S / 2.0;
        let rows: [(Window, WindowEvent, Window); 12] = [
            (Up, Switch, Lowering { glass: 0.0 }),
            (Up, Tick { dt_real_s: 1.0 }, Up),
            (Lowering { glass: 0.25 }, Switch, Raising { glass: 0.25 }),
            (
                Lowering { glass: 0.0 },
                Tick { dt_real_s: half },
                Lowering { glass: 0.5 },
            ),
            (Lowering { glass: 0.5 }, Tick { dt_real_s: half }, Down),
            (Lowering { glass: 0.9 }, Tick { dt_real_s: 5.0 }, Down),
            (
                Lowering { glass: 0.3 },
                Tick { dt_real_s: 0.0 },
                Lowering { glass: 0.3 },
            ),
            (Down, Switch, Raising { glass: 1.0 }),
            (Down, Tick { dt_real_s: 1.0 }, Down),
            (Raising { glass: 0.75 }, Switch, Lowering { glass: 0.75 }),
            (
                Raising { glass: 1.0 },
                Tick { dt_real_s: half },
                Raising { glass: 0.5 },
            ),
            (Raising { glass: 0.5 }, Tick { dt_real_s: half }, Up),
        ];
        for (from, event, to) in rows {
            assert_eq!(from.next(event), to, "{from:?} on {event:?}");
        }
        assert_eq!(
            [Up, Lowering { glass: 0.1 }, Down, Raising { glass: 0.1 }].map(Window::name),
            ["up", "lowering", "down", "raising"]
        );
    }

    #[test]
    fn a_switch_mid_travel_turns_the_glass_round_where_it_is() {
        let mut cab = CabState::default();
        assert_eq!(cab.toggle_window(), "Driver window down.");
        cab.step(GLASS_TRAVEL_S * 0.3);
        assert_eq!(cab.toggle_window(), "Driver window up.");
        assert!((cab.glass() - 0.3).abs() < 1e-9);
        assert!(!cab.window_open());
        cab.step(GLASS_TRAVEL_S);
        assert_eq!(cab.window(), Window::Up);
    }

    #[test]
    fn the_wind_rush_grows_with_speed_and_tops_out() {
        let mut cab = CabState::default();
        cab.toggle_window();
        cab.step(GLASS_TRAVEL_S);
        assert_eq!(cab.wind_rush_gain(0.0), 0.0);
        let slow = cab.wind_rush_gain(10.0);
        let fast = cab.wind_rush_gain(25.0);
        assert!(slow > 0.0 && slow < fast);
        assert_eq!(cab.wind_rush_gain(40.0), WIND_RUSH_FULL);
    }

    #[test]
    fn the_fan_steps_round_and_the_mode_flips() {
        let mut cab = CabState::for_outside(Some(0.0), false);
        assert_eq!(cab.step_fan(), "Fan low.");
        assert_eq!(cab.step_fan(), "Fan medium.");
        assert_eq!(cab.step_fan(), "Fan high.");
        assert_eq!(cab.step_fan(), "Fan off.");
        assert!(!cab.compressor_on());
        assert_eq!(cab.toggle_mode(), "Air conditioning.");
        assert!(!cab.compressor_on(), "no compressor with the fan off");
        cab.step_fan();
        assert!(cab.compressor_on());
        assert_eq!(cab.toggle_mode(), "Heat.");
    }

    #[test]
    fn the_status_line_names_only_what_was_changed() {
        let mut cab = CabState::for_outside(Some(0.0), false);
        cab.toggle_mode();
        assert_eq!(cab.status_line(), None, "a mode with no air is not news");
        cab.step_fan();
        assert_eq!(cab.status_line(), Some("Cab: fan low, air conditioning"));
        cab.toggle_window();
        assert_eq!(
            cab.status_line(),
            Some("Cab: driver window down, fan low, air conditioning")
        );
    }
}
