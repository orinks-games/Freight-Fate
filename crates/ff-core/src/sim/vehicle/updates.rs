//! `TruckState` per-frame integration: motion, rpm, fuel, temperatures,
//! wear, and the freight riding on the same accelerations.

use std::f64::consts::PI;

use crate::sim::transmission::NEUTRAL;

use super::{
    AbsEvent, DriveTractionEvent, TruckState, AMBIENT_C, BRAKE_COOL_BASE_PER_S,
    BRAKE_COOL_SPEED_PER_S, BRAKE_WEAR_PCT_PER_MJ, CHAIN_BARE_GRACE_MI, CHAIN_OVERSPEED_MPH,
    CHAIN_SNAP_DAMAGE_PCT, CHAIN_WEAR_BARE_MULT, CHAIN_WEAR_OVERSPEED_MULT,
    CHAIN_WEAR_PCT_PER_MILE, CRUISE_MPG, ENGINE_MOTORING_DRAG_FRACTION,
    ENGINE_ROTATING_INERTIA_KG_M2, ENGINE_WEAR_FUEL_PENALTY, ENGINE_WEAR_LUG_PCT_PER_S,
    ENGINE_WEAR_OVER_REV_PCT_PER_S, ENGINE_WEAR_PCT_PER_H_FULL_LOAD, ENGINE_WEAR_PCT_PER_H_IDLE,
    FREE_REV_FALL_RATE, FREE_REV_RISE_RATE, G, LUG_RPM_FRACTION, LUG_THROTTLE, MAX_REVERSE_MPS,
    OVER_REV_RPM_MULT, ROAD_OVERSPEED_RPM_MULT, RUNAWAY_DAMAGE_PCT_PER_S, RUNAWAY_SPEED_MPH,
    SHIFT_SYNC_BRAKE_FRACTION, SHIFT_SYNC_FUEL_FRACTION, TIRE_WEAR_BRAKING_PCT,
    TIRE_WEAR_PCT_PER_MILE, TIRE_WINTER, WINTER_TREAD_WEAR_MULT,
};

impl TruckState {
    // -- per-frame update ---------------------------------------------------------

    pub fn update(&mut self, dt: f64) {
        self.transmission.update(dt);
        self.update_air_system(dt);

        let tuning = self.physics_tuning();
        let grip = self.effective_grip();
        let (brake_demand, brake_grip_limit) = self.service_brake_demand_and_grip_limit();
        self.abs_state = self.abs_state.next_tuned(
            AbsEvent {
                braking_demand_n: brake_demand,
                grip_limit_n: brake_grip_limit,
                effective_grip: grip,
                speed_mph: self.speed_mph(),
                dt,
            },
            tuning,
        );
        let drive_demand = self.drive_force_demand();
        let drive_limit = self.drive_traction_limit();
        self.drive_traction_state = self.drive_traction_state.next_tuned(
            DriveTractionEvent {
                drive_demand_n: drive_demand,
                traction_limit_n: drive_limit,
                effective_grip: grip,
                throttle: self.throttle,
            },
            tuning,
        );

        // Four terms, not three. A liquid load pushes forward exactly when the
        // brakes are trying to stop -- it belongs here as its own force and not
        // inside resistance_force(), whose sign convention always opposes travel
        // and which also feeds the cruise controller's feed-forward.
        let surge = self.surge_force_n();
        let net = self.drive_force() - self.resistance_force() - self.brake_force() + surge;
        let accel = net / self.gross_mass_kg();
        let jake_decel = self.jake_brake_force() / self.gross_mass_kg();
        let old_v = self.velocity_mps;
        let mut new_v = self.velocity_mps + accel * dt;
        let drive_force = self.drive_force();
        if self.air_brakes_holding() && old_v.abs() < 0.05 && new_v.abs() < 0.05 {
            new_v = 0.0;
        }
        if (old_v > 0.0 && 0.0 > new_v && drive_force <= 0.0)
            || (old_v < 0.0 && 0.0 < new_v && drive_force >= 0.0)
        {
            new_v = 0.0;
        }
        if self.transmission.in_reverse() {
            new_v = new_v.max(-MAX_REVERSE_MPS);
        } else if new_v < 0.0 {
            new_v = 0.0;
        }
        self.velocity_mps = new_v;
        self.climb_state = self.climb_state.next(self.climb_event());
        self.odometer_mi += self.velocity_mps.abs() * dt / 1609.344;

        // The freight rides on the same acceleration the tractor just felt --
        // and a liquid load rides it by running to one end of the tank.
        self.update_liquid(dt, accel);
        // Less the jake's share. A full service stop with the jake on is the
        // ordinary way a driver stops, and in a low gear the retarder adds a
        // fifth of a g on top of the drums: counted, it put a stop at a
        // street corner over the securement line ("the service brakes used
        // to damage your load for no reason", player report, 2026-10-14).
        // What the load still feels is the emergency application, a grade
        // adding its own g, and hitting something.
        let decel_g = if old_v > 0.0 {
            ((-accel - jake_decel) / G).max(0.0)
        } else {
            0.0
        };
        self.update_cargo(dt, decel_g);
        // Cattle feel every g of a stop, the engine brake's share included.
        self.last_decel_g = if old_v > 0.0 {
            (-accel / G).max(0.0)
        } else {
            0.0
        };
        self.update_rpm(dt);
        self.update_fuel(dt);
        // Hotel burns and the box temperature both run on game seconds: the
        // trip's time compression (`fuel_burn_mult`) is the game clock the
        // hours of service and the rest stops use, so a box left off on the
        // road warms at the same rate per game hour as one left off at a stop.
        let game_s = dt * self.fuel_burn_mult;
        self.advance_hotel_power(game_s, game_s);
        self.update_temps(dt);
        self.update_wear(dt);
    }

    pub(crate) fn update_rpm(&mut self, dt: f64) {
        let s = self.specs.clone();
        // Latched high idle drops the instant its conditions break -- the
        // parking brake releasing is the real fast-idle cancel.
        if self.high_idle_rpm.is_some() && !self.high_idle_allowed() {
            self.high_idle_rpm = None;
        }
        if !self.engine_on {
            self.rpm = (self.rpm - 1500.0 * dt).max(0.0);
            return;
        }
        let tr = &self.transmission;
        let ratio = if !tr.in_neutral() {
            tr.ratio_for(tr.gear)
        } else {
            0.0
        };
        let coupled = ratio != 0.0 && tr.clutch <= 0.5 && !tr.shifting();
        // A manual downshift with the clutch held matches revs the way the
        // automatic does, so the engine follows the braking truck down
        // instead of dropping straight to idle (tester request, 2026-09-28).
        // The driver's own blip still free-revs, and a missed shift into a
        // gear the road would over-rev is never blipped past the governor.
        let manual_rev_match = !tr.automatic
            && tr.rev_match
            && !coupled
            && self.throttle <= 0.05
            && self.coupled_rpm(None) <= s.max_rpm;
        if ((tr.automatic && tr.shifting()) || manual_rev_match) && ratio != 0.0 {
            // Rev-match through the torque interrupt: head for the NEW
            // gear's synchronous speed in both directions, at the rate the
            // engine's spare torque over its inertia allows, and hold there
            // once reached so engagement is a clunk, not a jump. The old
            // target was the LOWER of current and road rpm, so a downshift
            // sat at the old note for its whole second and then leapt.
            // Under the service brake the shafts need to agree when the clutch
            // closes. Chasing current wheel speed can fuel a blip even when
            // the truck will be below idle in the new gear by then. Recompute
            // from this frame's actual deceleration so easing off still works.
            let braking_shift = tr.automatic && self.brake > 0.01 && self.throttle <= 0.05;
            let engagement_mps = if braking_shift {
                (self.velocity_mps.abs() - self.last_decel_g * G * tr.shift_timer).max(0.0)
            } else {
                self.velocity_mps.abs()
            };
            let wheel_rps = engagement_mps / (2.0 * PI * s.wheel_radius_m);
            let road_rpm = wheel_rps * 60.0 * ratio.abs();
            let sync = s
                .idle_rpm
                .max(road_rpm.min(s.max_rpm * ROAD_OVERSPEED_RPM_MULT));
            let drag_nm = ENGINE_MOTORING_DRAG_FRACTION * s.max_torque_nm;
            let rpm_per_s = |net_torque_nm: f64| {
                net_torque_nm.max(0.0) / ENGINE_ROTATING_INERTIA_KG_M2 * 60.0 / (2.0 * PI)
            };
            let delta = sync - self.rpm;
            let rate = if delta > 0.0 {
                let fuel_nm =
                    SHIFT_SYNC_FUEL_FRACTION * self.torque_at(self.rpm).max(drag_nm * 2.0);
                rpm_per_s(fuel_nm - drag_nm)
            } else {
                let brake_nm = SHIFT_SYNC_BRAKE_FRACTION * s.engine_brake_torque_nm;
                rpm_per_s(drag_nm + brake_nm)
            };
            // Ease off as the shafts approach sync instead of spending most
            // of the shift at the new rpm. Keep each engine's torque limit
            // and the driver's own manual blip. The falling target under
            // braking needs less fuel than a powered downshift.
            let mut step = rate * dt;
            if tr.automatic {
                let taper = if delta <= 0.0 {
                    2.0
                } else if braking_shift {
                    1.6
                } else {
                    // Assumed calibration: start at the mean rate on a weak
                    // engine and up to three times that on a strong one.
                    (rate / 930.0).clamp(1.0, 3.0)
                };
                step = step.min(delta.abs() * taper * dt / tr.shift_timer);
            }
            self.rpm += delta.signum() * step.min(delta.abs());
            return;
        }
        if coupled {
            let wheel_rps = self.velocity_mps.abs() / (2.0 * PI * s.wheel_radius_m);
            let road_rpm = wheel_rps * 60.0 * ratio.abs();
            if road_rpm < s.idle_rpm {
                // Standing still with the parking brake holding the rig: the
                // driver is revving in place -- warming the engine, building
                // air, or (for a blind player) listening to confirm the engine
                // answers the throttle. Let it free-rev like an idle-in-neutral
                // instead of lugging against the held brake or stalling; the
                // brake, not the driveline, is what keeps the truck stopped.
                if self.stationary_on_parking_brake() {
                    self.step_free_rev(dt);
                    return;
                }
                // Launch regime: in a low gear the clutch slips and the engine
                // holds idle-or-better. In a high gear the engine lugs.
                let automatic = tr.automatic;
                if self.lugging_in_tall_gear() {
                    let braking = self.brake > 0.01 || self.emergency_brake;
                    if !automatic && self.lug_to_neutral {
                        // On touch one finger is the truck, so every brake
                        // lift would stall here: take neutral at the same
                        // moment every time, brake or no brake.
                        self.transmission.request_gear(NEUTRAL);
                        self.took_lug_neutral = true;
                    } else if !automatic {
                        // Braking to a stop in a tall gear holds idle rather
                        // than stalling, so a manual driver can gear down and
                        // brake for traffic at once (owner ruling,
                        // 2026-09-28). Off the brake it still stalls.
                        if !braking {
                            self.stall();
                            return;
                        }
                    } else if !braking {
                        // A real automatic kicks down rather than lugging to
                        // a stall while still rolling. The RPM-threshold
                        // downshift can be outrun by a hard deceleration
                        // during the shift delay, so force the drop here.
                        self.transmission.kickdown();
                    }
                }
                self.follow_launch_clutch(dt, road_rpm);
            } else if road_rpm < self.launch_rpm()
                && self.rpm <= self.launch_rpm()
                && ratio.abs() >= self.transmission.ratio_for(3).abs()
            {
                // The wheels have crossed idle but have not caught the slipping
                // clutch yet. Do not drop the crank back to idle for one frame.
                self.follow_launch_clutch(dt, road_rpm);
            } else {
                // Road-driven: a downgrade can push past the governor, and
                // that overspeed (not governed running) is what wears the
                // engine. An automatic upshifts to protect itself first.
                self.rpm = (s.max_rpm * ROAD_OVERSPEED_RPM_MULT).min(road_rpm);
            }
        } else {
            self.step_free_rev(dt);
        }
    }

    fn launch_rpm(&self) -> f64 {
        self.specs.idle_rpm
            + (self.specs.max_rpm - self.specs.idle_rpm) * self.throttle.clamp(0.0, 1.0) * 0.3
    }

    fn follow_launch_clutch(&mut self, dt: f64, road_rpm: f64) {
        let target = self.launch_rpm();
        let rate = if target > self.rpm {
            FREE_REV_RISE_RATE
        } else {
            FREE_REV_FALL_RATE
        };
        self.rpm += (target - self.rpm) * (1.0 - (-rate * dt.max(0.0)).exp());
        self.rpm = self.rpm.max(road_rpm).max(self.specs.idle_rpm);
    }

    /// At rest with the parking brake set the engine can rev independently
    /// of the wheels, even in gear. Audio and physics use the same cutoff.
    pub fn stationary_on_parking_brake(&self) -> bool {
        self.parking_brake && self.velocity_mps.abs() < 0.1
    }

    fn step_free_rev(&mut self, dt: f64) {
        let floor = self.idle_floor_rpm();
        let target = floor
            .max(self.specs.idle_rpm + (self.specs.max_rpm - self.specs.idle_rpm) * self.throttle);
        let rate = if target >= self.rpm {
            FREE_REV_RISE_RATE
        } else {
            FREE_REV_FALL_RATE
        };
        self.rpm += (target - self.rpm) * (rate * dt).min(1.0);
    }

    /// The engine is coupled in fourth or taller with the road turning it
    /// under half of idle: where a manual stalls once the brake is off, and
    /// an automatic kicks down, or a touch driver's manual takes neutral
    /// ([`Self::lug_to_neutral`]). The parking brake holding a standing
    /// truck is not this; the engine free-revs there.
    pub fn lugging_in_tall_gear(&self) -> bool {
        let s = &self.specs;
        let tr = &self.transmission;
        if !self.engine_on || tr.in_neutral() || tr.gear < 4 {
            return false;
        }
        let ratio = tr.ratio_for(tr.gear);
        if ratio == 0.0 || tr.clutch > 0.5 || tr.shifting() {
            return false;
        }
        if self.stationary_on_parking_brake() {
            return false;
        }
        let wheel_rps = self.velocity_mps.abs() / (2.0 * PI * s.wheel_radius_m);
        wheel_rps * 60.0 * ratio.abs() < s.idle_rpm * 0.5
    }

    /// Whether a step took neutral for [`Self::lug_to_neutral`] since the
    /// last ask; asking clears it.
    pub fn take_lug_neutral(&mut self) -> bool {
        std::mem::take(&mut self.took_lug_neutral)
    }

    pub fn stall(&mut self) {
        self.engine_on = false;
        self.stalled = true;
        self.rpm = 0.0;
        self.air_compressor_active = false;
    }

    /// A tired engine burns more fuel for the power it still makes, and
    /// a damaged one working against its own derate burns more again.
    fn fuel_wear_penalty_mult(&self) -> f64 {
        let mult = 1.0 + ENGINE_WEAR_FUEL_PENALTY * self.engine_wear_pct / 100.0;
        mult * (1.0 + self.damage_fuel_penalty())
    }

    /// Gallons per game-second if idling right now: no wheel-power term,
    /// base rate scaled by rpm -- a parked truck revving high still burns
    /// real fuel -- with the same wear and damage penalties every gallon
    /// pays. ~0.8 gal/h at a normal idle rpm.
    pub fn idle_fuel_burn_rate(&self) -> f64 {
        let base = 0.00022 * (self.rpm / self.specs.idle_rpm).max(1.0);
        base * self.specs.fuel_burn_factor * self.fuel_wear_penalty_mult()
    }

    /// Gallons per game-second while rolling, putting `power_kw` through
    /// the wheels: the burn `update_fuel` charges every frame.
    fn moving_fuel_burn_rate(&self, power_kw: f64) -> f64 {
        (0.00022 + power_kw * 1.5e-5) * self.specs.fuel_burn_factor * self.fuel_wear_penalty_mult()
    }

    /// Miles per gallon these specs give at a steady 60 mph on level road,
    /// pulling a dry van with the reference cargo aboard, in calm air with no
    /// wear: the
    /// figure the truck dealer reads. At a steady speed the wheels put out
    /// exactly what drag and rolling resistance take, so the burn is
    /// `update_fuel`'s at that power.
    pub fn rated_mpg(specs: &super::TruckSpecs) -> f64 {
        const RATED_MPH: f64 = 60.0;
        let mut truck = TruckState::new(specs.clone());
        truck.cargo_kg = super::REFERENCE_CARGO_KG;
        truck.grade = 0.0;
        truck.drag_mult = 1.0;
        truck.velocity_mps = RATED_MPH / crate::sim::trip_models::MPH_PER_MPS;
        let power_kw = truck.resistance_force().max(0.0) * truck.velocity_mps / 1000.0;
        let gal_per_s = truck.moving_fuel_burn_rate(power_kw);
        if gal_per_s <= 0.0 {
            return 0.0;
        }
        (RATED_MPH / 3600.0) / gal_per_s
    }

    pub(crate) fn update_fuel(&mut self, dt: f64) {
        if !self.engine_on {
            return;
        }
        // ~0.8 gal/h at idle; load burn calibrated for ~6.5-7 mpg at 60 mph cruise
        let burn = if self.velocity_mps.abs() < 0.3 {
            // Standing still the wheel-power term is zero, so an unloaded rev
            // would burn nothing extra: scale the base burn with rpm instead.
            // High idle and parked revving cost real fuel; the moving-truck
            // calibration below is untouched.
            self.idle_fuel_burn_rate()
        } else {
            let power_kw = self.drive_force().abs() * self.velocity_mps.abs() / 1000.0;
            self.moving_fuel_burn_rate(power_kw)
        };
        self.fuel_gal = (self.fuel_gal - burn * dt * self.fuel_burn_mult).max(0.0);
        if self.fuel_gal <= 0.0 {
            self.stop_engine();
            self.stop_reefer();
            self.apu_on = false;
        }
    }

    /// Burn fuel at the idle-rate floor for a stretch of GAME time that
    /// never passed through the per-frame loop -- a scripted maneuver (a
    /// missed facility gate's loop-back), not a rest. ``fuel_burn_mult``
    /// already tracks the same real-to-game scale ``update_fuel`` applies
    /// every frame (``truck.fuel_burn_mult == trip.effective_time_scale``,
    /// set each ``Trip.update``), which is why that per-frame burn is
    /// already denominated in game-seconds and this can burn directly
    /// against ``game_seconds`` with no extra conversion. Returns gallons
    /// burned; a no-op with the engine off.
    pub fn burn_idle_fuel_over_game_time(&mut self, game_seconds: f64) -> f64 {
        if !self.engine_on || game_seconds <= 0.0 {
            return 0.0;
        }
        let burned = self.fuel_gal.min(self.idle_fuel_burn_rate() * game_seconds);
        self.fuel_gal -= burned;
        if self.fuel_gal <= 0.0 {
            self.stop_engine();
            self.stop_reefer();
            self.apu_on = false;
        }
        burned
    }

    /// Burn fuel for `miles` of scripted highway driving at the cruise
    /// rate `update_fuel` is calibrated to (about `CRUISE_MPG` at 60 mph),
    /// with the same burn factor, wear and damage penalties. Returns gallons
    /// burned; a no-op with the engine off.
    /// Gallons a mile of highway cruise burns, wear and damage included.
    pub fn cruise_gal_per_mile(&self) -> f64 {
        self.specs.fuel_burn_factor * self.fuel_wear_penalty_mult() / CRUISE_MPG
    }

    pub fn burn_cruise_fuel_over_miles(&mut self, miles: f64) -> f64 {
        if !self.engine_on || miles <= 0.0 {
            return 0.0;
        }
        let burned = self.fuel_gal.min(miles * self.cruise_gal_per_mile());
        self.fuel_gal -= burned;
        if self.fuel_gal <= 0.0 {
            self.stop_engine();
        }
        burned
    }

    pub(crate) fn update_temps(&mut self, dt: f64) {
        let s = &self.specs;
        let load = if self.engine_on {
            self.throttle * (self.rpm / s.max_rpm)
        } else {
            0.0
        };
        let target = 60.0
            + (if self.engine_on {
                28.0 + 45.0 * load
            } else {
                0.0
            });
        self.engine_temp_c += (target - self.engine_temp_c) * 0.03 * dt;

        let speed = self.velocity_mps.abs();
        // Real energy accounting: the power the shoes actually dissipate
        // (force times speed) soaks into the drums' thermal mass. Heavier
        // loads brake with more force and so heat faster; faded shoes grip
        // less and heat less, which is what keeps the model stable.
        let heating = self.service_brake_force() * speed * self.physics_tuning().brake_heat_mult
            / s.brake_thermal_mass_j_per_c;
        let cool_frac = BRAKE_COOL_BASE_PER_S + BRAKE_COOL_SPEED_PER_S * speed.sqrt();
        let cooling = (self.brake_temp_c - AMBIENT_C) * cool_frac;
        self.brake_temp_c = (self.brake_temp_c + (heating - cooling) * dt).max(AMBIENT_C);
    }

    pub(crate) fn update_wear(&mut self, dt: f64) {
        let s = self.specs.clone();
        // Distance- and energy-coupled wear scales with the trip's time
        // compression (fuel_burn_mult, same trick fuel uses) so a game mile
        // costs the same tread at any time scale.
        let sim_dt = dt * self.fuel_burn_mult;
        let speed = self.velocity_mps.abs();
        let load = self.gross_mass_kg() / s.mass_kg;
        let application = if self.emergency_brake || self.air_brakes_holding() {
            1.0
        } else {
            self.brake
        };

        let mut tire = speed * sim_dt / 1609.344 * TIRE_WEAR_PCT_PER_MILE * load;
        if speed > 0.01 {
            tire += application * speed * sim_dt * TIRE_WEAR_BRAKING_PCT;
        }
        if self.tire_type == TIRE_WINTER {
            tire *= WINTER_TREAD_WEAR_MULT;
        }
        self.tire_wear_pct = (self.tire_wear_pct + tire * self.tire_wear_buff_mult).min(100.0);

        // Chains wear by the mile, brutally faster on bare pavement past its
        // grace or over chain speed. A set ground to nothing lets a cross
        // chain go: the links flail into the fender and the whole set is
        // scrap. The bare stretch is counted in road miles (`sim_dt`, the
        // same compressed clock the route advances on) and starts again on
        // snow or ice or with the chains off.
        let bare = self.surface != "snow" && self.surface != "ice";
        if self.chains_on && bare {
            self.chain_bare_mi += speed * sim_dt / 1609.344;
        } else {
            self.chain_bare_mi = 0.0;
        }
        let t = self.physics_tuning();
        if self.chains_on && speed > 0.01 {
            self.chain_wear_pct = (self.chain_wear_pct
                + chain_wear_pct_per_mile_tuned(
                    self.chain_bare_mi,
                    self.speed_mph(),
                    t.chain_bare_wear_mult,
                ) * speed
                    * sim_dt
                    / 1609.344)
                .min(100.0);
            if self.chain_wear_pct >= 100.0 {
                self.chains_on = false;
                self.chain_bare_mi = 0.0;
                self.chains_just_snapped = true;
                // Grinding a set to destruction on bare pavement is a choice.
                self.add_damage_from(CHAIN_SNAP_DAMAGE_PCT, true, "chains worn through");
            }
        }

        // The service brakes wear with the energy they actually dissipate;
        // the jake dumps its share out the exhaust and costs the shoes nothing.
        let service_force = self.service_brake_force();
        if service_force > 0.0 && speed > 0.01 {
            let mut brake = service_force * speed * sim_dt / 1.0e6 * BRAKE_WEAR_PCT_PER_MJ;
            if self.brake_temp_c >= self.brake_fade_onset_c() {
                brake *= t.brake_wear_hot_mult;
            }
            self.brake_wear_pct = (self.brake_wear_pct + brake).min(100.0);
        }

        // A runaway is mechanical destruction, not a speeding offence, and it
        // does not care whether the engine is running -- coasting out of gear
        // down a grade is the classic way to arrive here. Charged per real
        // second, like the other abuse terms, and scaled by how far past the
        // threshold the truck has gone.
        if self.speed_mph() > RUNAWAY_SPEED_MPH {
            let over = (self.speed_mph() - RUNAWAY_SPEED_MPH) / 10.0;
            self.add_damage_from(
                RUNAWAY_DAMAGE_PCT_PER_S * over * t.runaway_damage_mult * dt,
                true,
                "a runaway",
            );
        }

        if self.engine_on {
            let duty = self.throttle * (self.rpm / s.max_rpm);
            let rate = ENGINE_WEAR_PCT_PER_H_IDLE
                + (ENGINE_WEAR_PCT_PER_H_FULL_LOAD - ENGINE_WEAR_PCT_PER_H_IDLE) * duty.min(1.0);
            // Care buffs slow honest duty-cycle wear only; the abuse terms
            // below stay full price -- fresh oil does not excuse over-revving.
            let mut engine = rate / 3600.0 * sim_dt * self.engine_wear_buff_mult;
            // Abuse penalties charge per real second of the behavior, like
            // the damage accrual the over-rev term replaces.
            if self.rpm > s.max_rpm * OVER_REV_RPM_MULT {
                engine += ENGINE_WEAR_OVER_REV_PCT_PER_S * t.over_rev_wear_mult * dt;
            }
            let lugging = !self.transmission.in_neutral()
                && self.throttle > LUG_THROTTLE
                && speed > 0.5
                && self.rpm < s.peak_torque_rpm * LUG_RPM_FRACTION;
            if lugging {
                engine += ENGINE_WEAR_LUG_PCT_PER_S * t.lug_wear_mult * dt;
            }
            self.engine_wear_pct = (self.engine_wear_pct + engine).min(100.0);
        }
    }

    /// Freight moves when the truck does something abrupt.
    ///
    /// Two forces, both already in the sim. In Realistic the securement
    /// standard sets both thresholds. Braking throws the load forward against
    /// restraint rated to hold it through 0.8 g, which is more than the brakes
    /// can produce -- so an ordinary hard stop, however loud, costs the
    /// freight nothing, and what does cost is the emergency application, a
    /// grade adding its own g to the stop, or hitting something. Cornering
    /// throws it sideways against restraint rated for only 0.5 g, in a truck
    /// that starts lifting a wheel before that, which is why a bend is the
    /// manoeuvre that actually moves freight. Chill raises both thresholds and
    /// lowers both rates ([`PhysicsTuning`](super::PhysicsTuning)).
    pub(crate) fn update_cargo(&mut self, dt: f64, decel_g: f64) {
        if !self.trailer_attached || self.cargo_kg <= 0.0 {
            return;
        }
        let t = self.physics_tuning();
        let mut rate = 0.0;
        let over_brake = decel_g - t.cargo_hard_brake_g;
        if over_brake > 0.0 && self.speed_mph() > 5.0 {
            rate += over_brake * t.cargo_brake_pct_per_g_s;
        }
        // From the roll model's warning share of this load's threshold, as
        // it stands this moment: a tank's wave running past its steady place
        // brings the line down with the threshold (the surge tier).
        let over_corner =
            self.roll_lateral_g() - t.cargo_corner_warn_share * self.live_roll_threshold_g();
        if over_corner > 0.0 {
            rate += over_corner * t.cargo_corner_pct_per_g_s;
        }
        if rate > 0.0 {
            self.add_cargo_damage(rate * t.effective_cargo_fragility(self.cargo_fragility) * dt);
        }
    }
}

/// Chain wear in percent of a set per mile: the base rate, times the bare
/// rate once a bare stretch has run past its grace (`CHAIN_BARE_GRACE_MI`),
/// times the overspeed rate over `CHAIN_OVERSPEED_MPH`. `bare_mi` is 0 on
/// snow or ice.
pub fn chain_wear_pct_per_mile(bare_mi: f64, mph: f64) -> f64 {
    chain_wear_pct_per_mile_tuned(bare_mi, mph, 1.0)
}

/// [`chain_wear_pct_per_mile`] scaled by `bare_wear_mult` (used by Chill mode).
pub fn chain_wear_pct_per_mile_tuned(bare_mi: f64, mph: f64, bare_wear_mult: f64) -> f64 {
    let mut rate = CHAIN_WEAR_PCT_PER_MILE;
    if bare_mi > CHAIN_BARE_GRACE_MI {
        rate *= (CHAIN_WEAR_BARE_MULT * bare_wear_mult).max(1.0);
    }
    if mph > CHAIN_OVERSPEED_MPH {
        rate *= CHAIN_WEAR_OVERSPEED_MULT;
    }
    rate
}
