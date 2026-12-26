//! Shared power and sleep-quality calculation for a voluntary night in the cab.

use ff_core::models::economy::LITRES_PER_US_GALLON;
use ff_core::pyfmt::fmt_f;
use ff_core::sim::cab::{CabState, ClimateMode, FanSpeed};
use ff_core::sim::hos::{self, POOR_SLEEP_RELIEF_PER_HOUR, SLEEP_RELIEF_PER_HOUR};
use ff_core::sim::vehicle::{spoken_cargo_temp_degrees, ParkedPower, TruckState};

use crate::app::GameContext;
use crate::states::driving::DrivingState;
use crate::states::driving_core::{
    advance_rest_clock, advance_sleeper_clock_after_power, shut_down_engine,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum OutdoorComfort {
    Neutral,
    NeedsHeat,
    NeedsCooling,
}

impl OutdoorComfort {
    fn at_bedtime(outdoor: Option<f64>) -> Self {
        // Outdoor thresholds are tuning, not a measurement inside the cab.
        match outdoor {
            Some(temp) if temp.is_finite() && temp < 0.0 => Self::NeedsHeat,
            Some(temp) if temp.is_finite() && temp > 30.0 => Self::NeedsCooling,
            _ => Self::Neutral,
        }
    }
}

pub(super) struct BunkSleep {
    power: ParkedPower,
    equipment: Vec<&'static str>,
    comfort: OutdoorComfort,
    unconditioned_fraction: f64,
    cargo_temp_c: Option<f64>,
    cargo_damage: f64,
    reefer_unprotected: bool,
}

impl BunkSleep {
    pub(super) fn preview(drive: &DrivingState, minutes: f64) -> Option<Self> {
        if drive.co_driver_driving() {
            return None;
        }
        let mut truck = drive.trip.truck.clone();
        let outdoor = drive.trip.weather.parked_temperature_c();
        Some(Self::advance(&mut truck, &drive.cab, outdoor, minutes))
    }

    pub(super) fn sleep(
        drive: &mut DrivingState,
        ctx: &mut GameContext,
        minutes: f64,
    ) -> (String, Option<Self>) {
        if drive.co_driver_driving() {
            let engine_off = shut_down_engine(drive, ctx);
            advance_rest_clock(drive, ctx, minutes, Some("sleeper_berth"), "");
            return (engine_off, None);
        }
        let outdoor = drive.trip.weather.parked_temperature_c();
        let result = Self::advance(&mut drive.trip.truck, &drive.cab, outdoor, minutes);
        if result.power.engine_starved {
            ctx.audio.engine_stop_with(false);
        }
        if result.power.hotel.reefer_starved {
            // The wake line supplies this warning before the drive resumes.
            drive.trip.truck.reefer_just_starved = false;
        }
        // Rejoin the cab's current equipment after the overnight time jump.
        drive.cab_equipment_audio.suspend(ctx.audio.as_mut());
        drive
            .cab_equipment_audio
            .sync(ctx.audio.as_mut(), &drive.trip.truck, drive.cab.fan, 0.0);
        advance_sleeper_clock_after_power(drive, ctx, minutes);
        (String::new(), Some(result))
    }

    fn advance(truck: &mut TruckState, cab: &CabState, outdoor: Option<f64>, minutes: f64) -> Self {
        let comfort = OutdoorComfort::at_bedtime(outdoor);
        let blower_running = truck.cab_blower_powered() && cab.fan != FanSpeed::Off;
        let appropriate_mode = matches!(
            (comfort, cab.mode),
            (OutdoorComfort::NeedsHeat, ClimateMode::Heat)
                | (OutdoorComfort::NeedsCooling, ClimateMode::AirConditioning)
        );
        let equipment = [
            truck.engine_on.then_some("Engine idling."),
            truck.apu_on.then_some("APU on."),
            truck.reefer_on.then_some("Reefer on."),
            blower_running.then_some(match cab.mode {
                ClimateMode::Heat => "Cab heat on.",
                ClimateMode::AirConditioning => "Air conditioning on.",
            }),
        ]
        .into_iter()
        .flatten()
        .collect();
        let refrigerated =
            truck.cargo_needs_reefer() && truck.trailer_attached && truck.cargo_kg > 0.0;
        let reefer_on = truck.reefer_on;
        let damage_before = truck.cargo_damage_pct;
        if let Some(outdoor) = outdoor.filter(|temperature| temperature.is_finite()) {
            truck.ambient_temp_c = outdoor;
        }
        let seconds = minutes * 60.0;
        let power = truck.advance_parked_power(seconds);
        let unconditioned_fraction = if comfort == OutdoorComfort::Neutral || seconds <= 0.0 {
            0.0
        } else if blower_running && appropriate_mode {
            (1.0 - power.powered_seconds / seconds).clamp(0.0, 1.0)
        } else {
            1.0
        };
        Self {
            power,
            equipment,
            comfort,
            unconditioned_fraction,
            cargo_temp_c: refrigerated.then_some(truck.cargo_temp_c),
            cargo_damage: (truck.cargo_damage_pct - damage_before).max(0.0),
            reefer_unprotected: refrigerated && (!reefer_on || power.hotel.reefer_starved),
        }
    }

    fn rest_quality(&self) -> f64 {
        let poor_fraction = 1.0 - POOR_SLEEP_RELIEF_PER_HOUR / SLEEP_RELIEF_PER_HOUR;
        1.0 - poor_fraction * self.unconditioned_fraction
    }

    /// A full night's uncapped relief is hourly. Reduce the rate during
    /// unconditioned time before applying the existing fatigue floor.
    pub(super) fn full_fatigue_after(&self, before: f64, minutes: f64) -> f64 {
        hos::rest_sleep(before, minutes * self.rest_quality())
    }

    /// Splits retain their separate relief and completion floors.
    pub(super) fn split_fatigue_after(&self, before: f64, nominal: f64) -> f64 {
        if self.unconditioned_fraction == 0.0 {
            return nominal;
        }
        before - (before - nominal).max(0.0) * self.rest_quality()
    }

    pub(super) fn preview_text(&self, ctx: &GameContext) -> String {
        let mut text = if self.equipment.is_empty() {
            " Truck equipment off.".to_string()
        } else {
            format!(" {}", self.equipment.join(" "))
        };
        let used = diesel_volume(ctx, self.power.fuel_used_gal);
        text.push_str(&format!(" Expect to use {used} of diesel."));
        if self.ran_dry() {
            text.push_str(" The tank will run dry.");
        }
        if self.reefer_unprotected {
            text.push_str(" Refrigerated freight will be unprotected.");
        }
        if self.unconditioned_fraction > 0.0 {
            text.push_str(match self.comfort {
                OutdoorComfort::NeedsHeat => {
                    " You'll sleep less soundly in the cold without steady heat."
                }
                OutdoorComfort::NeedsCooling => {
                    " You'll sleep less soundly in the heat without steady air conditioning."
                }
                OutdoorComfort::Neutral => "",
            });
        }
        self.append_cargo(ctx, &mut text);
        text
    }

    pub(super) fn wake_text(&self, ctx: &GameContext) -> String {
        let mut text = String::new();
        if self.power.fuel_used_gal > 0.0 {
            let used = diesel_volume(ctx, self.power.fuel_used_gal);
            text.push_str(&format!(" Used {used} of diesel."));
        }
        if self.ran_dry() {
            text.push_str(" The tank ran dry while you slept.");
            if self.power.hotel.reefer_starved {
                text.push_str(" Reefer stopped.");
            }
        }
        if self.unconditioned_fraction > 0.0 {
            text.push_str(match self.comfort {
                OutdoorComfort::NeedsHeat => " You slept less soundly without enough heat.",
                OutdoorComfort::NeedsCooling => {
                    " You slept less soundly without enough air conditioning."
                }
                OutdoorComfort::Neutral => "",
            });
        }
        self.append_cargo(ctx, &mut text);
        text
    }

    fn ran_dry(&self) -> bool {
        self.power.engine_starved || self.power.hotel.apu_starved || self.power.hotel.reefer_starved
    }

    fn append_cargo(&self, ctx: &GameContext, text: &mut String) {
        if let Some(temp) = self.cargo_temp_c {
            let temperature = spoken_cargo_temp_degrees(temp, ctx.settings.imperial());
            text.push_str(&format!(" Cargo temperature {temperature}."));
        }
        if self.cargo_damage > 0.0 {
            let amount = fmt_f(self.cargo_damage, 1);
            if amount == "0.0" {
                text.push_str(" Less than a tenth of a percent cargo damage.");
            } else {
                text.push_str(&format!(" {amount} percent cargo damage."));
            }
        }
    }
}

fn diesel_volume(ctx: &GameContext, gallons: f64) -> String {
    let volume = if ctx.settings.imperial() {
        gallons
    } else {
        gallons * LITRES_PER_US_GALLON
    };
    let amount = fmt_f(volume, 1);
    let unit = ctx.settings.volume_unit_text();
    if amount == "1.0" {
        format!("1 {unit}")
    } else if volume > 0.0 && amount == "0.0" {
        format!("less than 0.1 {unit}s")
    } else {
        format!("{amount} {unit}s")
    }
}
