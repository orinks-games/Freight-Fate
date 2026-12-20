//! Explicit physics-tuning profiles (`Chill` vs `Realistic`).
//!
//! `REALISTIC_TUNING` matches the original 2.0 physical baselines field for
//! field. `CHILL_TUNING` (the default for Alpha 2.0 players) widens cargo,
//! rollover, surge, sway, traction, and wear margins so ordinary or assisted
//! driving feels relaxed while genuinely reckless driving still carries teeth.

use crate::data::corners::{EMPTY_ROLLOVER_G, TRUCK_ROLLOVER_G};
use crate::models::doubles::LIGHT_SET_SWAY_MAX;
use crate::settings::DrivingPhysicsMode;

use super::roll::ROLL_WARN_SHARE;
use super::traction::{
    ABS_GRIP_CEILING, TRAILER_SWAY_CLEAR_DEG, TRAILER_SWAY_WARN_DEG, WHEELSPIN_GRIP_CEILING,
    WHEELSPIN_KINETIC_FACTOR, WHEELSPIN_MIN_THROTTLE,
};
use super::{
    BRAKE_WEAR_HOT_MULT, CARGO_BRAKE_PCT_PER_G_S, CARGO_CORNER_PCT_PER_G_S, CARGO_HARD_BRAKE_G,
};

/// Parameter table governing driving-physics harshness for one mode.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhysicsTuning {
    pub cargo_hard_brake_g: f64,
    pub cargo_corner_warn_share: f64,
    pub cargo_brake_pct_per_g_s: f64,
    pub cargo_corner_pct_per_g_s: f64,
    pub cargo_fragility_cap: f64,
    pub roll_threshold_full_g: f64,
    pub roll_threshold_empty_g: f64,
    pub tank_roll_penalty_mult: f64,
    pub surge_force_mult: f64,
    pub doubles_wind_mult_cap: f64,
    pub rear_whip_mult: f64,
    pub abs_grip_ceiling: f64,
    pub wheelspin_grip_ceiling: f64,
    pub wheelspin_min_throttle: f64,
    pub wheelspin_kinetic_factor: f64,
    pub trailer_sway_warn_deg: f64,
    pub trailer_sway_clear_deg: f64,
    pub brake_heat_mult: f64,
    pub brake_wear_hot_mult: f64,
    pub over_rev_wear_mult: f64,
    pub lug_wear_mult: f64,
    pub runaway_damage_mult: f64,
    pub chain_bare_wear_mult: f64,
}

pub const REALISTIC_TUNING: PhysicsTuning = PhysicsTuning {
    cargo_hard_brake_g: CARGO_HARD_BRAKE_G,
    cargo_corner_warn_share: ROLL_WARN_SHARE,
    cargo_brake_pct_per_g_s: CARGO_BRAKE_PCT_PER_G_S,
    cargo_corner_pct_per_g_s: CARGO_CORNER_PCT_PER_G_S,
    cargo_fragility_cap: f64::INFINITY,
    roll_threshold_full_g: TRUCK_ROLLOVER_G,
    roll_threshold_empty_g: EMPTY_ROLLOVER_G,
    tank_roll_penalty_mult: 1.0,
    surge_force_mult: 1.0,
    doubles_wind_mult_cap: LIGHT_SET_SWAY_MAX,
    rear_whip_mult: 1.0,
    abs_grip_ceiling: ABS_GRIP_CEILING,
    wheelspin_grip_ceiling: WHEELSPIN_GRIP_CEILING,
    wheelspin_min_throttle: WHEELSPIN_MIN_THROTTLE,
    wheelspin_kinetic_factor: WHEELSPIN_KINETIC_FACTOR,
    trailer_sway_warn_deg: TRAILER_SWAY_WARN_DEG,
    trailer_sway_clear_deg: TRAILER_SWAY_CLEAR_DEG,
    brake_heat_mult: 1.0,
    brake_wear_hot_mult: BRAKE_WEAR_HOT_MULT,
    over_rev_wear_mult: 1.0,
    lug_wear_mult: 1.0,
    runaway_damage_mult: 1.0,
    chain_bare_wear_mult: 1.0,
};

pub const CHILL_TUNING: PhysicsTuning = PhysicsTuning {
    cargo_hard_brake_g: 0.85,
    cargo_corner_warn_share: 0.92,
    cargo_brake_pct_per_g_s: 2.5,
    cargo_corner_pct_per_g_s: 4.0,
    cargo_fragility_cap: 1.4,
    roll_threshold_full_g: 0.50,
    roll_threshold_empty_g: 0.80,
    tank_roll_penalty_mult: 0.25,
    surge_force_mult: 0.30,
    doubles_wind_mult_cap: 1.25,
    rear_whip_mult: 0.55,
    abs_grip_ceiling: 0.55,
    wheelspin_grip_ceiling: 0.55,
    wheelspin_min_throttle: 0.55,
    wheelspin_kinetic_factor: 0.96,
    trailer_sway_warn_deg: 5.5,
    trailer_sway_clear_deg: 4.0,
    brake_heat_mult: 0.45,
    brake_wear_hot_mult: 1.25,
    over_rev_wear_mult: 0.25,
    lug_wear_mult: 0.25,
    runaway_damage_mult: 0.35,
    chain_bare_wear_mult: 0.35,
};

/// Select the tuning table for `mode`.
pub const fn tuning_for(mode: DrivingPhysicsMode) -> &'static PhysicsTuning {
    match mode {
        DrivingPhysicsMode::Chill => &CHILL_TUNING,
        DrivingPhysicsMode::Realistic => &REALISTIC_TUNING,
    }
}

impl PhysicsTuning {
    /// Static rollover threshold for `load_fraction` in `0.0..=1.0`, in g.
    pub fn roll_threshold_for(&self, load_fraction: f64) -> f64 {
        let load = load_fraction.clamp(0.0, 1.0);
        self.roll_threshold_empty_g
            + (self.roll_threshold_full_g - self.roll_threshold_empty_g) * load
    }

    /// Cargo fragility multiplier after applying this mode's cap.
    pub fn effective_cargo_fragility(&self, raw_fragility: f64) -> f64 {
        raw_fragility.max(0.0).min(self.cargo_fragility_cap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chill_tuning_is_strictly_more_forgiving_than_realistic() {
        let chill = tuning_for(DrivingPhysicsMode::Chill);
        let real = tuning_for(DrivingPhysicsMode::Realistic);
        assert!(chill.cargo_hard_brake_g > real.cargo_hard_brake_g);
        assert!(chill.cargo_corner_warn_share > real.cargo_corner_warn_share);
        assert!(chill.cargo_brake_pct_per_g_s < real.cargo_brake_pct_per_g_s);
        assert!(chill.cargo_corner_pct_per_g_s < real.cargo_corner_pct_per_g_s);
        assert!(chill.cargo_fragility_cap < real.cargo_fragility_cap);
        assert!(chill.roll_threshold_for(1.0) > real.roll_threshold_for(1.0));
        assert!(chill.roll_threshold_for(0.0) > real.roll_threshold_for(0.0));
        assert!(chill.tank_roll_penalty_mult < real.tank_roll_penalty_mult);
        assert!(chill.surge_force_mult < real.surge_force_mult);
        assert!(chill.doubles_wind_mult_cap < real.doubles_wind_mult_cap);
        assert!(chill.rear_whip_mult < real.rear_whip_mult);
        assert!(chill.abs_grip_ceiling < real.abs_grip_ceiling);
        assert!(chill.wheelspin_grip_ceiling < real.wheelspin_grip_ceiling);
        assert!(chill.wheelspin_min_throttle > real.wheelspin_min_throttle);
        assert!(chill.wheelspin_kinetic_factor > real.wheelspin_kinetic_factor);
        assert!(chill.trailer_sway_warn_deg > real.trailer_sway_warn_deg);
        assert!(chill.brake_heat_mult < real.brake_heat_mult);
        assert!(chill.over_rev_wear_mult < real.over_rev_wear_mult);
        assert!(chill.runaway_damage_mult < real.runaway_damage_mult);
        assert!(chill.chain_bare_wear_mult < real.chain_bare_wear_mult);
    }

    #[test]
    fn chill_mode_protects_cargo_on_firm_stops_and_advisory_bends() {
        use crate::sim::surge::LiquidLoad;
        use crate::sim::vehicle::{TruckState, MPS_TO_MPH};

        // Firm 0.55 g stop with fragile freight: damages in Realistic, zero in Chill.
        let mut real = TruckState {
            physics_mode: DrivingPhysicsMode::Realistic,
            cargo_fragility: 3.0,
            velocity_mps: 35.0 / MPS_TO_MPH,
            ..Default::default()
        };
        real.update_cargo(1.0, 0.55);
        assert!(real.cargo_damage_pct > 0.0);

        let mut chill = TruckState {
            physics_mode: DrivingPhysicsMode::Chill,
            cargo_fragility: 3.0,
            velocity_mps: 35.0 / MPS_TO_MPH,
            ..Default::default()
        };
        chill.update_cargo(1.0, 0.55);
        assert_eq!(chill.cargo_damage_pct, 0.0);

        // Extreme 1.1 g emergency/impact decel still moves freight in Chill, at a capped rate.
        chill.update_cargo(1.0, 1.1);
        assert!(chill.cargo_damage_pct > 0.0);
        assert!(chill.cargo_damage_pct < 2.0);

        // Part-filled tanker through a tight bend: Chill raises roll margin & cuts surge.
        let real_tank = TruckState {
            physics_mode: DrivingPhysicsMode::Realistic,
            liquid: Some(LiquidLoad::new(0.5, false)),
            corner_radius_ft: 250.0,
            corner_advisory_mph: 30.0,
            velocity_mps: 38.0 / MPS_TO_MPH,
            ..Default::default()
        };

        let mut chill_tank = real_tank.clone();
        chill_tank.physics_mode = DrivingPhysicsMode::Chill;

        assert!(chill_tank.roll_share() < real_tank.roll_share());
        assert!(chill_tank.roll_share() < 1.0);
        assert!(chill_tank.roll_safe_mph(250.0, 0.06) > real_tank.roll_safe_mph(250.0, 0.06));
    }

    #[test]
    fn chill_mode_softens_traction_sway_surge_and_abuse_wear() {
        use crate::sim::surge::LiquidLoad;
        use crate::sim::vehicle::{
            AbsEvent, AbsState, DriveTractionEvent, DriveTractionState, TrailerSwayEvent,
            TrailerSwayState, TruckState,
        };

        let chill = tuning_for(DrivingPhysicsMode::Chill);
        let real = tuning_for(DrivingPhysicsMode::Realistic);

        // Moderate snow (grip 0.65): Realistic spins at 0.30 throttle; Chill stays hooked up.
        let snow = DriveTractionEvent {
            drive_demand_n: 35_000.0,
            traction_limit_n: 20_000.0,
            effective_grip: 0.65,
            throttle: 0.30,
        };
        assert_eq!(
            DriveTractionState::Grip.next_tuned(snow, real),
            DriveTractionState::Spinning
        );
        assert_eq!(
            DriveTractionState::Grip.next_tuned(snow, chill),
            DriveTractionState::Grip
        );

        // ABS does not pulse on moderate wet/snow grip (0.65) in Chill.
        let abs_ev = AbsEvent {
            braking_demand_n: 50_000.0,
            grip_limit_n: 40_000.0,
            effective_grip: 0.65,
            speed_mph: 45.0,
            dt: 0.02,
        };
        assert!(AbsState::Inactive.next_tuned(abs_ev, real).is_active());
        assert!(!AbsState::Inactive.next_tuned(abs_ev, chill).is_active());

        // Single-trailer sway stays Steady at 4.0 deg in Chill.
        let sway_ev = TrailerSwayEvent {
            trailer_attached: true,
            doubles_hooked: false,
            sway_deg: 4.0,
            offtrack_clip: false,
        };
        assert_eq!(
            TrailerSwayState::Steady.next_tuned(sway_ev, real),
            TrailerSwayState::Swaying
        );
        assert_eq!(
            TrailerSwayState::Steady.next_tuned(sway_ev, chill),
            TrailerSwayState::Steady
        );

        // Tanker surge force & brake heat are reduced in Chill.
        let mut t_real = TruckState {
            physics_mode: DrivingPhysicsMode::Realistic,
            liquid: Some(LiquidLoad::new(0.5, false)),
            velocity_mps: 20.0,
            brake: 0.8,
            ..Default::default()
        };
        t_real.update(0.5);

        let mut t_chill = TruckState {
            physics_mode: DrivingPhysicsMode::Chill,
            liquid: Some(LiquidLoad::new(0.5, false)),
            velocity_mps: 20.0,
            brake: 0.8,
            ..Default::default()
        };
        t_chill.update(0.5);

        assert!(t_chill.surge_force_n().abs() <= t_real.surge_force_n().abs());
        assert!(t_chill.brake_temp_c < t_real.brake_temp_c);
    }
}
