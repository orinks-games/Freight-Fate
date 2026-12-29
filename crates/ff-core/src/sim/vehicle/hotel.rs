//! Reefer TRU and APU hotel power (2.0 v1).
//!
//! Coarse cargo temperature and low diesel burns from the tractor tank.
//! Not a thermal model, not a separate TRU tank, and not a noise/HOS sim.

use super::TruckState;

/// Gallons per game-second while the reefer TRU runs (~0.5× normal idle).
pub const REEFER_BURN_GAL_PER_S: f64 = 0.00011;
/// Gallons per game-second while the APU runs (~0.25× normal idle).
pub const APU_BURN_GAL_PER_S: f64 = 0.000055;

/// Coarse cold-setpoint for reefer freight (°C). Honesty: not cargo-specific.
pub const REEFER_SETPOINT_C: f64 = 2.0;
/// Acceptable band around the setpoint (°C).
pub const REEFER_BAND_C: f64 = 4.0;
/// Thermostat cut-in temperatures. Both modes cut out at the setpoint.
pub const REEFER_THERMOSTAT_LOW_C: f64 = 1.1;
pub const REEFER_THERMOSTAT_HIGH_C: f64 = 2.9;
// Active targets set the rate near the cutout. The thermostat switches off
// the active mode before the cargo can reach either of these temperatures.
const REEFER_COOL_TARGET_C: f64 = REEFER_SETPOINT_C - 10.0;
const REEFER_HEAT_TARGET_C: f64 = REEFER_SETPOINT_C + 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReeferMode {
    #[default]
    Holding,
    Cooling,
    Heating,
}

impl ReeferMode {
    pub fn from_tag(tag: &str) -> Self {
        match tag {
            "cooling" => Self::Cooling,
            "heating" => Self::Heating,
            _ => Self::Holding,
        }
    }

    fn next(self, temp: f64) -> Self {
        match self {
            Self::Cooling if temp > REEFER_SETPOINT_C => Self::Cooling,
            Self::Heating if temp < REEFER_SETPOINT_C => Self::Heating,
            _ if temp >= REEFER_THERMOSTAT_HIGH_C => Self::Cooling,
            _ if temp <= REEFER_THERMOSTAT_LOW_C => Self::Heating,
            _ => Self::Holding,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Holding => "holding",
            Self::Cooling => "cooling",
            Self::Heating => "heating",
        }
    }
}

/// Approach rate toward the active heating or cooling target (per game-second).
pub const REEFER_HOLD_RATE: f64 = 3.3e-5;
/// Approach rate toward ambient while the TRU is off or holding.
/// Tuned so 2 C -> 6 C in ~30 C ambient takes about 3.5 game hours.
pub const REEFER_DRIFT_RATE: f64 = 1.2e-5;

/// Game minutes cargo may sit outside the band before spoilage starts.
pub const REEFER_SPOIL_GRACE_MIN: f64 = 45.0;
/// Cargo-damage percent per game-minute once past the grace window (× fragility).
const REEFER_SPOIL_PCT_PER_MIN: f64 = 0.08;

/// One-shot cues the driving/speech layer reads after a hotel advance.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HotelEvents {
    /// Reefer was running and the tractor tank ran dry.
    pub reefer_starved: bool,
    /// APU was running and the tractor tank ran dry.
    pub apu_starved: bool,
    /// Spoilage damage was applied this step.
    pub spoil_tick: bool,
}

/// Result of advancing a parked truck with a shared tractor and hotel fuel supply.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ParkedPower {
    pub fuel_used_gal: f64,
    /// Game seconds until fuel ran out, or the entire interval when it lasted.
    pub powered_seconds: f64,
    pub engine_starved: bool,
    pub hotel: HotelEvents,
}

impl TruckState {
    /// Cab blower power is available from the running tractor or a parked APU.
    pub fn cab_blower_powered(&self) -> bool {
        self.engine_on || self.apu_on
    }

    /// The current thermostat phase. `reefer_on` tracks the unit's power separately.
    pub fn reefer_mode(&self) -> ReeferMode {
        self.reefer_mode
    }

    /// Restore the saved thermostat after restoring the cargo temperature.
    pub fn restore_reefer_mode(&mut self, saved_phase: Option<&str>) {
        self.reefer_mode = if self.reefer_on {
            saved_phase
                .map_or_else(ReeferMode::default, ReeferMode::from_tag)
                .next(self.cargo_temp_c)
        } else {
            ReeferMode::Holding
        };
    }

    /// Whether this truck currently carries freight that needs the reefer.
    pub fn cargo_needs_reefer(&self) -> bool {
        self.cargo_needs_reefer
    }

    pub fn set_cargo_needs_reefer(&mut self, needs: bool) {
        let was = self.cargo_needs_reefer;
        self.cargo_needs_reefer = needs;
        if needs && !was {
            // Fresh reefer load: always tendered at the coarse setpoint, and
            // the TRU auto-starts. Alt+R is manual after that.
            self.cargo_temp_c = REEFER_SETPOINT_C;
            self.reefer_out_of_range_min = 0.0;
            let _ = self.start_reefer();
        }
        if !needs {
            self.stop_reefer();
            self.reefer_out_of_range_min = 0.0;
        }
    }

    /// Turn the reefer TRU on. Returns false when there is no reefer load.
    pub fn start_reefer(&mut self) -> bool {
        if !self.cargo_needs_reefer || !self.trailer_attached || self.cargo_kg <= 0.0 {
            return false;
        }
        if self.fuel_gal <= 0.0 {
            return false;
        }
        if !self.reefer_on {
            self.reefer_on = true;
            self.restore_reefer_mode(None);
        }
        true
    }

    pub fn stop_reefer(&mut self) {
        self.reefer_on = false;
        self.reefer_mode = ReeferMode::Holding;
    }

    pub fn start_apu(&mut self) -> bool {
        if self.fuel_gal <= 0.0 {
            return false;
        }
        self.apu_on = true;
        true
    }

    pub fn stop_apu(&mut self) {
        self.apu_on = false;
    }

    /// Burn hotel diesel and advance coarse cargo temp.
    ///
    /// Both clocks are game seconds: the frame loop passes
    /// `dt * fuel_burn_mult` (the trip's time compression) for each, and rest
    /// advances pass the minutes slept. They are separate arguments so a
    /// caller can advance one without the other.
    pub fn advance_hotel_power(&mut self, burn_seconds: f64, thermo_seconds: f64) -> HotelEvents {
        self.advance_fuel_and_cargo(burn_seconds, thermo_seconds, 0.0)
            .hotel
    }

    /// One shared depletion interval while sleeping with the truck parked.
    /// The air compressor charges only until the engine runs out of fuel.
    pub fn advance_parked_power(&mut self, game_seconds: f64) -> ParkedPower {
        if !game_seconds.is_finite() || game_seconds <= 0.0 {
            return ParkedPower::default();
        }
        let engine_on = self.engine_on;
        let idle_rate = if engine_on {
            self.idle_fuel_burn_rate()
        } else {
            0.0
        };
        let result = self.advance_fuel_and_cargo(game_seconds, game_seconds, idle_rate);
        let engine_off_seconds = if engine_on {
            game_seconds - result.powered_seconds
        } else {
            game_seconds
        };
        self.advance_parked_time(engine_off_seconds / 60.0);
        result
    }

    fn advance_fuel_and_cargo(
        &mut self,
        burn_seconds: f64,
        thermo_seconds: f64,
        idle_rate: f64,
    ) -> ParkedPower {
        let reefer_rate = if self.reefer_on {
            REEFER_BURN_GAL_PER_S
        } else {
            0.0
        };
        let apu_rate = if self.apu_on { APU_BURN_GAL_PER_S } else { 0.0 };
        let burn = if burn_seconds > 0.0 {
            (reefer_rate + apu_rate + idle_rate) * burn_seconds
        } else {
            0.0
        };
        let available = self.fuel_gal.max(0.0);
        let emptied = burn > 0.0 && burn >= available;
        let fraction = if emptied { available / burn } else { 1.0 };
        let mut result = ParkedPower {
            fuel_used_gal: if burn > 0.0 { available.min(burn) } else { 0.0 },
            powered_seconds: burn_seconds.max(0.0) * fraction,
            ..ParkedPower::default()
        };

        let has_reefer_cargo = thermo_seconds.is_finite()
            && thermo_seconds > 0.0
            && self.cargo_needs_reefer
            && self.trailer_attached
            && self.cargo_kg > 0.0;
        if idle_rate > 0.0 && result.powered_seconds > 0.0 {
            self.charge_air(result.powered_seconds);
        }
        if burn > 0.0 {
            self.fuel_gal = available - result.fuel_used_gal;
        }
        let mut remaining = thermo_seconds;
        if emptied {
            if self.reefer_on {
                if has_reefer_cargo {
                    let powered = thermo_seconds * fraction;
                    result.hotel.spoil_tick = self.advance_cargo_temp(powered);
                    remaining -= powered;
                }
                self.stop_reefer();
                result.hotel.reefer_starved = true;
                self.reefer_just_starved = true;
            }
            if self.apu_on {
                self.stop_apu();
                result.hotel.apu_starved = true;
            }
            if self.engine_on {
                self.stop_engine();
                result.engine_starved = true;
            }
        }
        if has_reefer_cargo {
            result.hotel.spoil_tick |= self.advance_cargo_temp(remaining);
        }
        result
    }

    fn advance_cargo_temp(&mut self, mut remaining: f64) -> bool {
        let mut spoiled = false;
        while remaining > 0.0 {
            let start = self.cargo_temp_c;
            let (target, rate, threshold) = if self.reefer_on {
                self.reefer_mode = self.reefer_mode.next(start);
                match self.reefer_mode {
                    ReeferMode::Cooling => (
                        REEFER_COOL_TARGET_C,
                        REEFER_HOLD_RATE,
                        Some(REEFER_SETPOINT_C),
                    ),
                    ReeferMode::Heating => (
                        REEFER_HEAT_TARGET_C,
                        REEFER_HOLD_RATE,
                        Some(REEFER_SETPOINT_C),
                    ),
                    ReeferMode::Holding => {
                        let ambient = self.ambient_temp_c;
                        let edge = if ambient > REEFER_THERMOSTAT_HIGH_C {
                            Some(REEFER_THERMOSTAT_HIGH_C)
                        } else if ambient < REEFER_THERMOSTAT_LOW_C {
                            Some(REEFER_THERMOSTAT_LOW_C)
                        } else {
                            None
                        };
                        (ambient, REEFER_DRIFT_RATE, edge)
                    }
                }
            } else {
                (self.ambient_temp_c, REEFER_DRIFT_RATE, None)
            };

            if let Some((threshold, seconds)) = threshold
                .and_then(|edge| {
                    time_to_temp(start, target, rate, edge).map(|seconds| (edge, seconds))
                })
                .filter(|(_, seconds)| *seconds <= remaining)
            {
                if start == REEFER_SETPOINT_C {
                    // At the setpoint, a complete cycle returns to this exact
                    // temperature and phase without leaving the safe band.
                    let active_target = if threshold > start {
                        REEFER_COOL_TARGET_C
                    } else {
                        REEFER_HEAT_TARGET_C
                    };
                    if let Some(active_seconds) =
                        time_to_temp(threshold, active_target, REEFER_HOLD_RATE, start)
                    {
                        let cycle = seconds + active_seconds;
                        if remaining >= cycle {
                            remaining %= cycle;
                            self.reefer_out_of_range_min = 0.0;
                            if remaining < seconds {
                                continue;
                            }
                        }
                    }
                }
                spoiled |= self.advance_spoilage(start, threshold, target, rate, seconds);
                self.cargo_temp_c = threshold;
                self.reefer_mode = self.reefer_mode.next(threshold);
                remaining -= seconds;
            } else {
                let end = start - (target - start) * (-rate * remaining).exp_m1();
                spoiled |= self.advance_spoilage(start, end, target, rate, remaining);
                self.cargo_temp_c = end;
                break;
            }
        }
        spoiled
    }

    fn advance_spoilage(
        &mut self,
        start: f64,
        end: f64,
        target: f64,
        rate: f64,
        seconds: f64,
    ) -> bool {
        let start_edge = spoilage_edge(start);
        let end_edge = spoilage_edge(end);
        if start_edge == end_edge {
            if start_edge.is_some() {
                return self.spoil_cargo(seconds);
            }
            self.reefer_out_of_range_min = 0.0;
            return false;
        }

        // Each segment is monotonic. It can first enter the safe range,
        // then leave it on the other side during a long unpowered rest.
        let mut spoiled = false;
        if let Some(entered) = start_edge {
            let outside = time_to_temp(start, target, rate, entered).unwrap_or(seconds);
            spoiled |= self.spoil_cargo(outside);
        }
        self.reefer_out_of_range_min = 0.0;
        if let Some(left) = end_edge {
            let inside = time_to_temp(start, target, rate, left).unwrap_or(0.0);
            spoiled |= self.spoil_cargo(seconds - inside);
        }
        spoiled
    }

    fn spoil_cargo(&mut self, seconds: f64) -> bool {
        let minutes = seconds.max(0.0) / 60.0;
        self.reefer_out_of_range_min += minutes;
        let over = (self.reefer_out_of_range_min - REEFER_SPOIL_GRACE_MIN).clamp(0.0, minutes);
        self.add_cargo_damage(REEFER_SPOIL_PCT_PER_MIN * over * self.cargo_fragility) > 0.0
    }

    /// True when cargo temp is outside the coarse reefer band.
    pub fn reefer_temp_out_of_range(&self) -> bool {
        self.cargo_needs_reefer && (self.cargo_temp_c - REEFER_SETPOINT_C).abs() > REEFER_BAND_C
    }

    /// Spoken cargo-temp readout for reefer loads.
    pub fn reefer_temp_status_text(&self, imperial: bool) -> String {
        if !self.cargo_needs_reefer {
            return String::new();
        }
        format!(
            "Cargo temperature {}",
            spoken_cargo_temp_degrees(self.cargo_temp_c, imperial)
        )
    }

    /// Cold-pickup / departure line while the TRU is already running.
    pub fn reefer_running_announcement(&self, imperial: bool) -> String {
        reefer_running_announcement(self.cargo_temp_c, imperial)
    }
}

/// Invert exponential drift for a threshold reached in finite time.
fn time_to_temp(start: f64, target: f64, rate: f64, threshold: f64) -> Option<f64> {
    if (start <= threshold && threshold < target) || (target < threshold && threshold <= start) {
        Some(-((start - threshold) / (target - start)).ln_1p() / rate)
    } else {
        None
    }
}

fn spoilage_edge(temp: f64) -> Option<f64> {
    let low = REEFER_SETPOINT_C - REEFER_BAND_C;
    let high = REEFER_SETPOINT_C + REEFER_BAND_C;
    if temp < low {
        Some(low)
    } else if temp > high {
        Some(high)
    } else {
        None
    }
}

/// Spoken magnitude for a cargo temperature in the player's unit setting.
///
/// Imperial: `"36 degrees"` (Fahrenheit, no unit word — same shape as weather).
/// Metric: `"2 degrees Celsius"`.
pub fn spoken_cargo_temp_degrees(temp_c: f64, imperial: bool) -> String {
    if imperial {
        let f = (temp_c * 9.0 / 5.0 + 32.0).round();
        format!("{f:.0} degrees")
    } else {
        format!("{:.0} degrees Celsius", temp_c.round())
    }
}

/// `"Reefer running at 36 degrees."` / `"Reefer running at 2 degrees Celsius."`
pub fn reefer_running_announcement(temp_c: f64, imperial: bool) -> String {
    format!(
        "Reefer running at {}.",
        spoken_cargo_temp_degrees(temp_c, imperial)
    )
}

/// Whether a cargo class needs the reefer TRU.
pub fn cargo_needs_reefer_key(key: &str) -> bool {
    key == "food" || key == "refrigerated"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::vehicle::{TruckSpecs, AMBIENT_C};

    fn truck() -> TruckState {
        let mut t = TruckState::new(TruckSpecs::default());
        t.fuel_gal = 100.0;
        t.ambient_temp_c = 25.0;
        t.cargo_temp_c = 25.0;
        t.cargo_kg = 10_000.0;
        t.trailer_attached = true;
        t.cargo_fragility = 2.4;
        t.set_cargo_needs_reefer(true);
        t
    }

    #[test]
    fn reefer_burns_only_when_on() {
        let mut t = truck();
        t.stop_reefer();
        let before = t.fuel_gal;
        t.advance_hotel_power(3600.0, 3600.0);
        assert!((t.fuel_gal - before).abs() < 1e-9);

        t.reefer_on = true;
        t.advance_hotel_power(3600.0, 3600.0);
        let burned = before - t.fuel_gal;
        assert!(burned > 0.3 && burned < 0.6, "burned {burned}");
    }

    #[test]
    fn temp_holds_when_on_and_drifts_when_off() {
        let mut t = truck();
        // Auto-start left it on at setpoint; warm the box then hold.
        t.cargo_temp_c = 25.0;
        t.reefer_on = true;
        t.advance_hotel_power(0.0, 3600.0 * 24.0);
        assert!(
            (t.cargo_temp_c - REEFER_SETPOINT_C).abs() < 1.5,
            "held at {}",
            t.cargo_temp_c
        );

        t.stop_reefer();
        t.cargo_temp_c = REEFER_SETPOINT_C;
        t.ambient_temp_c = 30.0;
        t.advance_hotel_power(0.0, 3600.0 * 3.5);
        assert!(
            t.cargo_temp_c > 5.0 && t.cargo_temp_c < 8.0,
            "should drift toward ambient over hours, got {}",
            t.cargo_temp_c
        );
    }

    #[test]
    fn drift_from_setpoint_to_band_edge_takes_about_three_to_four_hours() {
        // 2 C -> 6 C in 30 C ambient with the unit off.
        let mut t = truck();
        t.stop_reefer();
        t.cargo_temp_c = REEFER_SETPOINT_C;
        t.ambient_temp_c = 30.0;
        t.reefer_out_of_range_min = 0.0;

        let step = 60.0; // one game minute
        let mut elapsed = 0.0;
        let limit = 3600.0 * 5.0;
        while t.cargo_temp_c < 6.0 && elapsed < limit {
            t.advance_hotel_power(0.0, step);
            elapsed += step;
        }
        let hours = elapsed / 3600.0;
        assert!(
            (3.0..4.0).contains(&hours),
            "2 C to 6 C took {hours:.2} game hours (want 3-4); temp={}",
            t.cargo_temp_c
        );
    }

    #[test]
    fn spoilage_only_for_reefer_freight_past_threshold() {
        let mut reefer = truck();
        reefer.stop_reefer();
        reefer.ambient_temp_c = 30.0;
        reefer.cargo_temp_c = 30.0;
        reefer.advance_hotel_power(0.0, 60.0 * 90.0);
        assert!(
            reefer.cargo_damage_pct > 0.0,
            "reefer should spoil, got {}",
            reefer.cargo_damage_pct
        );

        let mut dry = truck();
        dry.set_cargo_needs_reefer(false);
        dry.cargo_damage_pct = 0.0;
        dry.reefer_on = false;
        dry.ambient_temp_c = 30.0;
        dry.cargo_temp_c = 30.0;
        dry.advance_hotel_power(0.0, 60.0 * 90.0);
        assert_eq!(dry.cargo_damage_pct, 0.0);
    }

    #[test]
    fn reefer_thermostat_transitions_at_cut_in_and_the_setpoint() {
        use ReeferMode::*;
        for (from, temperature, to) in [
            (Holding, 2.8, Holding),
            (Holding, 2.9, Cooling),
            (Cooling, 2.1, Cooling),
            (Cooling, 2.0, Holding),
            (Holding, 1.2, Holding),
            (Holding, 1.1, Heating),
            (Heating, 1.9, Heating),
            (Heating, 2.0, Holding),
        ] {
            assert_eq!(from.next(temperature), to);
        }
    }

    #[test]
    fn reefer_thermostat_cycles_in_both_directions() {
        for (ambient, mode, direction) in [
            (30.0, ReeferMode::Cooling, 1.0),
            (-20.0, ReeferMode::Heating, -1.0),
        ] {
            let mut t = truck();
            t.ambient_temp_c = ambient;
            t.advance_hotel_power(0.0, 2500.0);
            assert_eq!(t.reefer_mode(), ReeferMode::Holding);
            assert!((t.cargo_temp_c - REEFER_SETPOINT_C) * direction > 0.0);
            t.advance_hotel_power(0.0, 1500.0);
            assert_eq!(t.reefer_mode(), mode);
            let start = t.cargo_temp_c;
            t.advance_hotel_power(0.0, 100.0);
            assert!((start - t.cargo_temp_c) * direction > 0.0);
            t.advance_hotel_power(0.0, 2500.0);
            assert_eq!(t.reefer_mode(), ReeferMode::Holding);
            assert!((REEFER_THERMOSTAT_LOW_C..=REEFER_THERMOSTAT_HIGH_C).contains(&t.cargo_temp_c));
            assert_eq!(t.reefer_out_of_range_min, 0.0);
            assert_eq!(t.cargo_damage_pct, 0.0);
        }
    }

    #[test]
    fn reefer_thermostat_long_rest_matches_five_second_ticks() {
        for (ambient, fuel) in [(30.0, 100.0), (-20.0, 100.0), (30.0, 1.0)] {
            let mut rest = truck();
            let mut ticks = truck();
            for t in [&mut rest, &mut ticks] {
                t.ambient_temp_c = ambient;
                t.fuel_gal = fuel;
            }
            let events = rest.advance_hotel_power(86400.0, 86400.0);
            for _ in 0..17280 {
                ticks.advance_hotel_power(5.0, 5.0);
            }
            assert!((rest.cargo_temp_c - ticks.cargo_temp_c).abs() < 1e-8);
            assert!((rest.fuel_gal - ticks.fuel_gal).abs() < 1e-8);
            assert!((rest.reefer_out_of_range_min - ticks.reefer_out_of_range_min).abs() < 1e-8);
            assert!((rest.cargo_damage_pct - ticks.cargo_damage_pct).abs() < 1e-8);
            assert_eq!(rest.reefer_on, ticks.reefer_on);
            assert_eq!(rest.reefer_mode(), ticks.reefer_mode());
            assert_eq!(events.reefer_starved, fuel == 1.0);
            if rest.reefer_on {
                assert!((REEFER_THERMOSTAT_LOW_C..=REEFER_THERMOSTAT_HIGH_C)
                    .contains(&rest.cargo_temp_c));
                assert_eq!(rest.reefer_out_of_range_min, 0.0);
                assert_eq!(rest.cargo_damage_pct, 0.0);
            }
        }
    }

    #[test]
    fn parked_units_share_the_last_fuel_and_air_only_charges_while_the_engine_runs() {
        let mut t = truck();
        t.start_engine();
        t.start_apu();
        t.set_cold_air_start();
        t.ambient_temp_c = 30.0;
        let rate = t.idle_fuel_burn_rate() + APU_BURN_GAL_PER_S + REEFER_BURN_GAL_PER_S;
        let initial = rate * 600.0;
        t.fuel_gal = initial;
        let mut expected = t.clone();
        expected.charge_air(600.0);
        expected.advance_hotel_power(0.0, 600.0);
        expected.stop_engine();
        expected.stop_reefer();
        expected.advance_hotel_power(0.0, 3000.0);
        expected.advance_parked_time(50.0);

        let result = t.advance_parked_power(3600.0);
        assert_eq!(result.fuel_used_gal, initial);
        assert!((result.powered_seconds - 600.0).abs() < 1e-8);
        assert!(result.engine_starved && result.hotel.apu_starved && result.hotel.reefer_starved);
        assert!(!t.engine_on && !t.apu_on && !t.reefer_on);
        assert_eq!(t.fuel_gal, 0.0);
        assert!((t.air_pressure_psi() - expected.air_pressure_psi()).abs() < 1e-8);
        assert!((t.cargo_temp_c - expected.cargo_temp_c).abs() < 1e-8);
        assert!((t.reefer_out_of_range_min - expected.reefer_out_of_range_min).abs() < 1e-8);
        assert!((t.cargo_damage_pct - expected.cargo_damage_pct).abs() < 1e-8);
    }

    #[test]
    fn reefer_thermostat_skips_repeated_cycles_on_very_large_advances() {
        for (ambient, start) in [(30.0, 3.0), (-20.0, 1.0)] {
            let mut t = truck();
            t.ambient_temp_c = ambient;
            t.cargo_temp_c = start;
            t.advance_hotel_power(0.0, 1e30);
            assert!((REEFER_THERMOSTAT_LOW_C..=REEFER_THERMOSTAT_HIGH_C).contains(&t.cargo_temp_c));
            assert_eq!(t.reefer_out_of_range_min, 0.0);
            assert_eq!(t.cargo_damage_pct, 0.0);
        }
    }

    #[test]
    fn restarting_a_warm_reefer_applies_grace_only_to_time_outside_the_safe_band() {
        let mut t = truck();
        t.ambient_temp_c = 30.0;
        t.stop_reefer();
        // This warms past the cooling threshold with the unit off.
        t.advance_hotel_power(0.0, 13800.0);
        assert!(t.cargo_temp_c > 6.0 && t.cargo_temp_c < 6.5);
        assert_eq!(t.reefer_mode(), ReeferMode::Holding);
        assert!(t.reefer_out_of_range_min > 0.0);
        assert_eq!(t.cargo_damage_pct, 0.0);
        assert!(t.start_reefer());
        assert_eq!(t.reefer_mode(), ReeferMode::Cooling);
        t.advance_hotel_power(0.0, 3600.0);
        assert!(t.cargo_temp_c < 6.0);
        assert_eq!(t.reefer_out_of_range_min, 0.0);
        assert_eq!(t.cargo_damage_pct, 0.0);
    }

    #[test]
    fn parked_apu_powers_the_cab_blower_without_starting_the_tractor() {
        let mut t = truck();
        assert!(!t.cab_blower_powered());
        assert!(t.start_apu());
        assert!(!t.engine_on);
        assert!(t.cab_blower_powered());
        t.stop_apu();
        assert!(!t.cab_blower_powered());
    }

    #[test]
    fn box_temperature_follows_the_game_clock_on_the_road() {
        // Ten minutes of frames at the relaxed pace (10x) are 100 game
        // minutes: the box warms as far as 100 minutes at a stop would.
        let mut road = truck();
        road.stop_reefer();
        road.ambient_temp_c = 30.0;
        road.cargo_temp_c = REEFER_SETPOINT_C;
        road.fuel_burn_mult = 10.0;
        road.engine_on = false;
        for _ in 0..600 {
            road.update(1.0);
        }

        let mut parked = truck();
        parked.stop_reefer();
        parked.ambient_temp_c = 30.0;
        parked.cargo_temp_c = REEFER_SETPOINT_C;
        parked.advance_hotel_power(0.0, 100.0 * 60.0);

        assert!(
            (road.cargo_temp_c - parked.cargo_temp_c).abs() < 0.05,
            "road={} parked={}",
            road.cargo_temp_c,
            parked.cargo_temp_c
        );
        assert!(road.cargo_temp_c > REEFER_SETPOINT_C + 1.0);
    }

    #[test]
    fn apu_burns_low_and_only_when_on() {
        let mut t = truck();
        t.set_cargo_needs_reefer(false);
        t.apu_on = false;
        let before = t.fuel_gal;
        t.advance_hotel_power(3600.0, 3600.0);
        assert!((t.fuel_gal - before).abs() < 1e-9);

        t.apu_on = true;
        t.advance_hotel_power(3600.0, 3600.0);
        let burned = before - t.fuel_gal;
        assert!(burned > 0.15 && burned < 0.3, "APU burned {burned}");

        let mut r = truck();
        r.reefer_on = true;
        r.apu_on = false;
        let reefer_before = r.fuel_gal;
        r.advance_hotel_power(3600.0, 3600.0);
        let reefer_burned = reefer_before - r.fuel_gal;
        assert!(reefer_burned > burned);
    }

    #[test]
    fn old_truck_defaults_load_without_hotel_fields() {
        let t = TruckState::new(TruckSpecs::default());
        assert!(!t.reefer_on);
        assert!(!t.apu_on);
        assert!(!t.cargo_needs_reefer);
        assert_eq!(t.reefer_out_of_range_min, 0.0);
        assert_eq!(t.cargo_temp_c, AMBIENT_C);
        assert_eq!(t.ambient_temp_c, AMBIENT_C);
    }

    #[test]
    fn reefer_starves_when_tank_empty() {
        let mut t = truck();
        t.fuel_gal = 0.05;
        t.reefer_on = true;
        let ev = t.advance_hotel_power(3600.0, 3600.0);
        assert!(ev.reefer_starved);
        assert!(!t.reefer_on);
        assert_eq!(t.fuel_gal, 0.0);
    }

    #[test]
    fn fresh_reefer_load_starts_at_setpoint_with_unit_on() {
        let mut t = TruckState::new(TruckSpecs::default());
        t.fuel_gal = 50.0;
        t.ambient_temp_c = 30.0;
        t.cargo_temp_c = 30.0;
        t.cargo_kg = 10_000.0;
        t.trailer_attached = true;
        t.set_cargo_needs_reefer(true);
        assert!(
            (t.cargo_temp_c - REEFER_SETPOINT_C).abs() < 1e-9,
            "temp {}",
            t.cargo_temp_c
        );
        assert!(t.reefer_on, "TRU should auto-start on cold pickup");
    }

    #[test]
    fn empty_tank_does_not_auto_start_reefer_on_fresh_load() {
        let mut t = TruckState::new(TruckSpecs::default());
        t.fuel_gal = 0.0;
        t.ambient_temp_c = 30.0;
        t.cargo_temp_c = 30.0;
        t.cargo_kg = 10_000.0;
        t.trailer_attached = true;
        t.set_cargo_needs_reefer(true);
        assert!(
            (t.cargo_temp_c - REEFER_SETPOINT_C).abs() < 1e-9,
            "temp still snaps to setpoint"
        );
        assert!(
            !t.reefer_on,
            "empty tank must not leave the TRU running after auto-start"
        );
    }

    #[test]
    fn reefer_running_announcement_respects_units() {
        assert_eq!(
            reefer_running_announcement(REEFER_SETPOINT_C, true),
            "Reefer running at 36 degrees."
        );
        assert_eq!(
            reefer_running_announcement(REEFER_SETPOINT_C, false),
            "Reefer running at 2 degrees Celsius."
        );
        // Live cargo temp (slightly warm of setpoint) rounds in each unit.
        assert_eq!(
            reefer_running_announcement(3.0, true),
            "Reefer running at 37 degrees."
        );
        assert_eq!(
            reefer_running_announcement(3.0, false),
            "Reefer running at 3 degrees Celsius."
        );
    }

    #[test]
    fn reefer_temp_status_text_respects_units() {
        let mut t = truck();
        t.cargo_temp_c = REEFER_SETPOINT_C;
        assert_eq!(
            t.reefer_temp_status_text(true),
            "Cargo temperature 36 degrees"
        );
        assert_eq!(
            t.reefer_temp_status_text(false),
            "Cargo temperature 2 degrees Celsius"
        );
    }
}
