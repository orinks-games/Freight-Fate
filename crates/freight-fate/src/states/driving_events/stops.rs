//! The rest key (`T`): what it does wherever the truck is, the selected-stop
//! intent, and opening a route point's own menu. Planning a stop by its
//! purpose is `stop_plan`.

use ff_core::sim::stop_lot::StopLot;
use ff_core::sim::trip_models::RoadStop;
use ff_core::speech_pacing::SpeechCategory;

use crate::app::{GameContext, Say, SayEvent};
use crate::bindings::{Action, TouchCommand, TouchForm};
use crate::states::base::TimedMessageState;
use crate::states::driving::{DrivingState, ParkedStop, StopVisit};
use crate::states::driving_core::*;
use crate::states::driving_rest_states::RestFocus;
use crate::states::driving_updates::live;

use super::stop_plan::StopPlanPurpose;
use super::with_drive;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum HosRestPurpose {
    Break,
    SleepForBreak,
    Sleep,
}

pub(super) enum HosRestChoice {
    NotNeeded,
    NoReachable {
        is_cycle: bool,
    },
    Recommended {
        stop: Box<RoadStop>,
        purpose: HosRestPurpose,
        fallback: bool,
        is_cycle: bool,
    },
}

impl DrivingState {
    /// `_try_rest_stop()`: the rest key, wherever the truck happens to be.
    pub fn try_rest_stop(&mut self, ctx: &mut GameContext) {
        let rest_hint = ctx.control_hint("rest");
        let exit_hint = ctx.control_hint("take_exit");
        if self.pull_over.is_some() {
            self.set_status("Rest-stop planning unavailable during a police stop.");
            let stop_kind = if self.trip.police_words().is_canadian() {
                "police stop"
            } else {
                "trooper stop"
            };
            let touch = (self.driving_hints(ctx) && ctx.touch_hints())
                .then(|| {
                    ctx.touch_action_line(
                        Action::TakeExit,
                        TouchForm::Opening,
                        &format!(
                            "Resolve the police stop first. Double tap to signal the {stop_kind}."
                        ),
                        |touch_signal| {
                            format!(
                                "Resolve the police stop first. {touch_signal} to signal the \
                                 {stop_kind}."
                            )
                        },
                    )
                })
                .flatten();
            let message = if let Some(touch) = touch {
                touch
            } else if self.driving_hints(ctx) && !ctx.touch_hints() {
                format!(
                    "Resolve the police stop first. Press {exit_hint} to signal the {stop_kind}."
                )
            } else {
                "Resolve the police stop first.".to_string()
            };
            self.say_plain(ctx, message);
            return;
        }
        // An open scale ahead is not optional, so the rest key must not plan
        // a rest stop past it -- the scale comes first, then the plan.
        if self.trip.truck.speed_mph() > DOCKING_MAX_MPH && self.scale_outranks_rest_planning(ctx) {
            return;
        }
        // ...and the scale's own RAMP claims the key too, at any speed. The
        // guard above only fires while the scale is still AHEAD, and a truck
        // on the ramp is already past its mile: the rest key fell straight
        // through to sleep planning and answered "the scale is behind you,
        // plan the next sleep-capable stop" to a driver doing exactly what
        // the scale had just told them to do -- press this key at the scale
        // (owner playtest, 2026-08-21). Jerry's 2026-08-12 report was the
        // same confusion one step earlier, before the ramp; that fix guarded
        // the approach and left the ramp itself open.
        // Stopped ON the scale falls through on purpose: the check-in below
        // is what the key means there.
        let on_scale_ramp = self
            .ramp_stop
            .as_ref()
            .is_some_and(|ramp| ramp.stop_type == "weigh_station");
        if on_scale_ramp && self.trip.truck.speed_mph() > DOCKING_MAX_MPH {
            let name = self
                .ramp_stop
                .as_ref()
                .expect("checked above")
                .spoken_name();
            let touch = (self.driving_hints(ctx) && ctx.touch_hints())
                .then(|| {
                    ctx.touch_line(
                        TouchCommand::AnswerRoad,
                        TouchForm::Mid,
                        &format!(
                            "On the ramp for {name}. Stop at the scale, then double tap to check \
                             in."
                        ),
                        |check_in| {
                            format!(
                                "On the ramp for {name}. Stop at the scale, then {check_in} to \
                                 check in."
                            )
                        },
                    )
                })
                .flatten();
            let message = if let Some(touch) = touch {
                touch
            } else if self.driving_hints(ctx) && !ctx.touch_hints() {
                format!(
                    "On the ramp for {name}. Stop at the scale, then press {rest_hint} to check \
                     in."
                )
            } else {
                format!("On the ramp for {name}. Stop at the scale, then check in.")
            };
            self.say_plain(ctx, message);
            return;
        }
        if self.trip.truck.speed_mph() <= DOCKING_MAX_MPH {
            if let Some((stop, focus)) = self.parked_poi() {
                let stop = stop.clone();
                self.open_poi_stop(ctx, &stop, false, Some(focus));
                return;
            }
            let stop = self.trip.nearest_stop_within(1.5).cloned();
            let Some(stop) = stop else {
                if self.in_departure_yard() {
                    if !secure_truck_for_stopped_menu(self, ctx) {
                        self.say_plain(ctx, "Come to a complete stop first.");
                        return;
                    }
                    self.push_yard_sleep_confirmation(ctx);
                    return;
                }
                if let Some(hint) = self.gate_short_hint(ctx) {
                    self.say_plain(ctx, hint);
                    return;
                }
                if !secure_truck_for_stopped_menu(self, ctx) {
                    self.say_plain(ctx, "Come to a complete stop first.");
                    return;
                }
                let Some(reason) = self.emergency_shoulder_sleep_reason(ctx) else {
                    self.say_plain(
                        ctx,
                        "Emergency shoulder sleep is not available here. Use a route stop.",
                    );
                    return;
                };
                let anchor_mi = self.trip.position_mi;
                self.push_shoulder_sleep_confirmation(ctx, &reason, anchor_mi);
                return;
            };
            self.open_poi_stop(ctx, &stop, false, None);
            return;
        }

        if let Some(active) = self.ramp_stop.clone() {
            let active_is_selected = self.is_selected_stop(Some(&active));
            // What the assist does is the manual's to explain (owner,
            // 2026-10-14); the line only owes the driver's own job.
            let assist = if ctx.settings.destination_approach_assist {
                ""
            } else {
                " Stop at the entrance."
            };
            let message = if active_is_selected {
                format!("On the selected ramp for {}.{assist}", active.spoken_name())
            } else {
                format!("On the ramp for {}.{assist}", active.spoken_name())
            };
            self.set_status(message.clone());
            // The cab confirming a control the player just worked. At the
            // quiet rung this becomes its earcon: you know you pressed K.
            ctx.say_with(message, Say::new().category(SpeechCategory::Confirmation));
            return;
        }

        // A selected plan only owns a repeated T while rolling freely. X can
        // clear the selected-stop intent while deliberately leaving the route
        // plan intact; the next T must then reselect that plan. Police stops,
        // scales, stopped route menus, and an active ramp all returned above.
        // Once this plan is canceled, no selected-stop or assist state may
        // survive to steer a later optional exit.
        if let Some(planned_key) = self
            .trip
            .planned_stop_key
            .clone()
            .filter(|_| self.selected_stop_key.is_some())
        {
            let active_exit = self.exit_stop.clone();
            let exit_matches_plan = active_exit
                .as_ref()
                .is_some_and(|stop| stop.key() == planned_key);
            let signal_was_on = exit_matches_plan && self.exit_signal_on;
            self.trip.planned_stop_key = None;
            self.clear_selected_stop_intent();
            if exit_matches_plan {
                self.exit_stop = None;
                self.exit_signal_on = false;
                self.exit_signal_canceled = false;
                self.cruise_exit_mph = None;
                self.reset_exit_lane_state();
            }
            let message = if signal_was_on {
                "Planned stop canceled. Exit signal canceled.".to_string()
            } else if self.exit_signal_on {
                active_exit.as_ref().map_or_else(
                    || "Planned stop canceled.".to_string(),
                    |stop| {
                        format!(
                            "Planned stop canceled. Exit signal remains active for {}.",
                            stop.spoken_name()
                        )
                    },
                )
            } else {
                "Planned stop canceled.".to_string()
            };
            self.set_status(message.clone());
            self.say_plain(ctx, message);
            return;
        }

        if let Some(selected) = self.selected_rest_stop() {
            let ahead = selected.at_mi - self.trip.position_mi;
            if ahead <= 0.0 {
                let name = selected.spoken_name_opening();
                self.say_plain(ctx, format!("{name} is behind you."));
                return;
            }
            let prefix = match self.selected_stop_purpose {
                Some(StopPlanPurpose::Fuel) => "Still planned for fuel",
                Some(StopPlanPurpose::Food) => "Still planned for food",
                Some(StopPlanPurpose::FuelAndSleep) => "Still planned for fuel and sleep",
                _ if self.selected_stop_break => "Still planned for a 30-minute break",
                _ => "Still planned",
            };
            self.speak_selected_rest_stop(ctx, &selected, prefix, "");
            return;
        }

        // A stop the truck has just rolled past is no answer to T: it held
        // the key for a mile and a half after every exit, saying only that
        // the stop was behind (agent drive, 2026-10-25), when the driver was
        // asking for the next one.
        if let Some(active) = self.exit_stop.clone() {
            if self.exit_signal_on {
                self.set_status(format!("Exit signal active for {}.", active.spoken_name()));
                self.say_plain(
                    ctx,
                    format!("The exit for {} is already selected.", active.spoken_name()),
                );
                return;
            }
        }

        // The departure streets are a trip of their own, swapped out at the
        // on-ramp merge: a plan made here landed on the wrong trip and was
        // cancelled a frame later with a false "past your planned stop".
        // Planning waits for the highway, as the HOS hints already do.
        if self.departure_chain {
            return;
        }

        // The driver says what the stop is for, and the plan follows from
        // that. T used to choose for them, always a sleep or break stop, so
        // a driver who needed diesel got a sleep stop planned (owner,
        // 2026-10-22).
        self.push_stop_purpose_menu(ctx);
    }

    /// The HOS recommendation only owns T when an intermediate stop is needed.
    /// The stop itself comes from the planner, which checks action, parking,
    /// vehicle access, route position, and legal reach.
    pub(super) fn hos_rest_choice(&self, ctx: &GameContext) -> HosRestChoice {
        self.rest_choice_from_advice(ctx, self.hos_stop_advice(ctx))
    }

    /// Sleep/cycle-specific recommendation for `StopPlanPurpose::Sleep`, checking
    /// enforced drive, duty, shift, and cycle limits even when a 30-minute break
    /// comes slightly earlier.
    pub(super) fn hos_sleep_rest_choice(&self, ctx: &GameContext) -> HosRestChoice {
        self.rest_choice_from_advice(ctx, self.hos_sleep_stop_advice(ctx))
    }

    fn rest_choice_from_advice(
        &self,
        ctx: &GameContext,
        advice: Option<ff_core::models::jobs::hos_stops::HosStopAdvice>,
    ) -> HosRestChoice {
        if !ctx.settings.hos_planning_hints {
            return HosRestChoice::NotNeeded;
        }
        let Some(advice) = advice else {
            return HosRestChoice::NotNeeded;
        };
        if advice.destination_reachable {
            return HosRestChoice::NotNeeded;
        }
        let is_cycle = advice.limit_kind == "cycle";
        let Some(fallback) = advice.stop.as_ref() else {
            return HosRestChoice::NoReachable { is_cycle };
        };
        let Some(selected) = advice
            .suggested
            .as_ref()
            .map(|option| &option.stop)
            .filter(|stop| stop.at_mi > self.trip.position_mi)
            .or_else(|| (fallback.at_mi > self.trip.position_mi).then_some(fallback))
        else {
            return HosRestChoice::NotNeeded;
        };
        let purpose = if advice.action == "break" {
            if selected.actions.iter().any(|action| action == "break") {
                HosRestPurpose::Break
            } else {
                HosRestPurpose::SleepForBreak
            }
        } else {
            HosRestPurpose::Sleep
        };
        HosRestChoice::Recommended {
            stop: Box::new(selected.clone()),
            purpose,
            fallback: selected.key() == fallback.key(),
            is_cycle,
        }
    }

    /// The route stop explicitly selected by T, for break or sleep.
    pub fn selected_rest_stop(&self) -> Option<RoadStop> {
        let key = self.selected_stop_key.as_ref()?;
        self.trip
            .stops
            .iter()
            .find(|stop| &stop.key() == key)
            .cloned()
    }

    /// `_is_selected_stop(stop)`.
    pub fn is_selected_stop(&self, stop: Option<&RoadStop>) -> bool {
        match (&self.selected_stop_key, stop) {
            (Some(key), Some(stop)) => *key == stop.key(),
            _ => false,
        }
    }

    /// This visit's record at `stop`, fresh when it is a different stop.
    pub fn stop_visit(&mut self, stop: &RoadStop) -> &mut StopVisit {
        let key = stop.key();
        if self.stop_visit.key != key {
            self.stop_visit = StopVisit {
                key,
                ..StopVisit::default()
            };
        }
        &mut self.stop_visit
    }

    /// Speak the selected stop: `prefix` says what the plan is ("Fuel stop
    /// planned", "Still planned"), `note` anything the plan owes after the
    /// distance, such as a fuel range short of the stop.
    pub(super) fn speak_selected_rest_stop(
        &mut self,
        ctx: &mut GameContext,
        stop: &RoadStop,
        prefix: &str,
        note: &str,
    ) {
        let ahead = 0.0f64.max(stop.at_mi - self.trip.position_mi);
        let distance = ctx.settings.distance_text(ahead, true);
        let exit_text = if stop.exit_label.is_empty() {
            String::new()
        } else {
            format!(" at {}", stop.exit_label)
        };
        // What the stopping assistance does, and when the exit will be
        // called, is the manual's to explain (owner, 2026-10-14). The line
        // owes only the stop and, when the driver stops, that job.
        let assist = if ctx.settings.destination_approach_assist {
            ""
        } else {
            " Stop at the entrance."
        };
        // Inside the exit window the signal is the next thing to do; beyond
        // it the exit is called when it comes.
        let next_step = if ahead <= self.exit_window_mi() {
            format!(" {}", self.exit_signal_instruction())
        } else {
            String::new()
        };
        let message = format!(
            "{prefix}, {}{exit_text}, {distance}.{note}{next_step}{assist}",
            stop.spoken_name()
        );
        self.set_status(message.clone());
        self.say_plain(ctx, message);
    }

    /// `_clear_selected_stop_intent()`.
    pub fn clear_selected_stop_intent(&mut self) {
        if self.selected_stop_assist_brake > 0.0 {
            if self.trip.truck.brake <= self.selected_stop_assist_brake + 1e-6 {
                self.trip.truck.brake = 0.0;
            }
            self.selected_stop_assist_brake = 0.0;
        }
        self.selected_stop_key = None;
        self.selected_stop_break = false;
        self.selected_stop_purpose = None;
        self.selected_stop_assist_armed = false;
        self.selected_stop_assist_said = false;
    }

    /// The precise stop reached by its ramp or street chain. The return to
    /// the highway trip can pin the odometer nearer another stop's exit.
    pub(crate) fn at_parked_poi(&self) -> bool {
        const LOT_DEPARTURE_MI: f64 = 0.05;
        self.parked_stop.as_ref().is_some_and(|parked| {
            (self.trip.position_mi - parked.anchor_mi).abs() <= LOT_DEPARTURE_MI
        })
    }

    pub(crate) fn parked_poi(&self) -> Option<(&RoadStop, RestFocus)> {
        let parked = self.parked_stop.as_ref()?;
        if !self.at_parked_poi() {
            return None;
        }
        let stop = self
            .trip
            .stops
            .iter()
            .find(|stop| stop.key() == parked.key)?;
        Some((stop, parked.focus))
    }

    pub(crate) fn parked_ambient_key(&self) -> Option<&'static str> {
        self.at_parked_poi()
            .then(|| rest_stop_ambient_key(self.trip.local_hour()))
    }

    pub(crate) fn forget_parked_ambient(&self, ctx: &mut GameContext) {
        use ff_core::ambient_bed::AmbientBed;

        if matches!(
            ctx.ambient_bed(),
            AmbientBed::Playing { key, claim: None }
                if self.parked_ambient_key() == Some(key.as_str())
        ) {
            ctx.set_ambient(None);
        }
    }

    pub(crate) fn clear_departed_poi(&mut self) {
        if self.parked_stop.is_some() && !self.at_parked_poi() {
            self.parked_stop = None;
        }
    }

    pub(crate) fn parked_stop_prompt(&self, ctx: &GameContext) -> Option<String> {
        let (stop, _) = self.parked_poi()?;
        Some(Self::stop_services_prompt(ctx, stop))
    }

    fn stop_services_prompt(ctx: &GameContext, stop: &RoadStop) -> String {
        let name = stop.spoken_name();
        if ctx.touch_hints() {
            ctx.touch_line(
                TouchCommand::AnswerRoad,
                TouchForm::Opening,
                &format!("Stopped at {name}. Double tap to open stop services."),
                |gesture| format!("Stopped at {name}. {gesture} to open stop services."),
            )
            .or_else(|| {
                ctx.touch_instruction(Action::Rest)
                    .map(|gesture| format!("Stopped at {name}. {gesture} to open stop services."))
            })
            .unwrap_or_else(|| format!("Stopped at {name}."))
        } else {
            let rest = ctx.control_hint("rest");
            format!("Stopped at {name}. Press {rest} to open stop services.")
        }
    }

    /// The lot at `stop` if the truck pulled in now. The one rule the
    /// player's stop menu and the co-driver both read.
    pub fn lot_at(&self, stop: &RoadStop) -> StopLot {
        StopLot::on_arrival(
            &stop.actions,
            self.trip_seed,
            stop.at_mi,
            self.trip.local_hour(),
            stop.parking_spaces,
        )
    }

    pub fn open_poi_stop(
        &mut self,
        ctx: &mut GameContext,
        stop: &RoadStop,
        settle: bool,
        preferred_rest: Option<RestFocus>,
    ) {
        // Secure the truck before handing off to the stop menu: zero the
        // throttle, apply the service brake, and set the parking brake. A truck
        // that rolled in just under the docking threshold (or idled in gear)
        // would otherwise keep creeping while the driver rests -- napping while
        // the rig drifts down the freeway. Mirrors the pickup/delivery arrivals.
        if !secure_truck_for_stopped_menu(self, ctx) {
            self.say_plain(ctx, "Come to a complete stop first.");
            return;
        }
        // Entering a stop menu manually (e.g. pressing the rest/stop key while
        // stopped short on that stop's ramp) must leave that entry ramp behind;
        // otherwise returning to the road keeps the ramp and its approach
        // assists active. Leave unrelated ramps (such as a delivery ramp, where
        // `ramp_stop` is `None`) untouched.
        if self
            .stop_chain
            .as_ref()
            .is_some_and(|chain| chain.key() == stop.key())
        {
            self.finish_stop_chain(ctx);
        }
        if self.ramp_mi.is_some()
            && self
                .ramp_stop
                .as_ref()
                .is_some_and(|ramp| ramp.key() == stop.key())
        {
            self.ramp_mi = None;
            self.ramp_stop = None;
            self.ramp_control = String::new();
            self.ramp_end_said = false;
            self.ramp_arrival_grace_s = 0.0;
            self.exit_signal_on = false;
            self.cruise_exit_mph = None;
            self.reset_exit_lane_state();
            self.trip.on_ramp = false;
        }
        self.selected_stop_assist_brake = 0.0;
        self.selected_stop_assist_said = false;
        let selected_rest_intent = self.is_selected_stop(Some(stop));
        let preferred_rest = preferred_rest.unwrap_or_else(|| {
            let has = |name: &str| stop.actions.iter().any(|action| action == name);
            if !selected_rest_intent {
                return RestFocus::Default;
            }
            match self.selected_stop_purpose {
                Some(StopPlanPurpose::Fuel | StopPlanPurpose::FuelAndSleep) if has("fuel") => {
                    RestFocus::Fuel
                }
                Some(StopPlanPurpose::Food) if has("food") => RestFocus::Food,
                Some(StopPlanPurpose::Fuel | StopPlanPurpose::Food) => RestFocus::Default,
                _ if self.selected_stop_break && has("break") => RestFocus::Break,
                _ => RestFocus::Sleep,
            }
        });
        if selected_rest_intent {
            self.clear_selected_stop_intent();
        }
        if self.trip.is_planned(stop) {
            // Plan fulfilled; the stop menu announces itself.
            self.trip.planned_stop_key = None;
        }
        // The co-driver fuels or takes their break and drives on, with no
        // menu to walk.
        if self.co_driver_driving() && self.co_driver_works_stop(ctx, stop) {
            return;
        }

        let wait_in_cab = settle
            && !self.co_driver_driving()
            && matches!(
                stop.stop_type.as_str(),
                "truck_stop" | "travel_center" | "public_rest_area" | "truck_parking"
            );
        // Retire approach prompts as soon as the truck parks or the menu opens.
        live::set_stop_menu_open(!wait_in_cab);
        live::set_stop_offer_open(wait_in_cab);
        if settle {
            // A POI stop that pulls in through this wait is a menu-driven
            // stop like a roadside inspection: the frame loop that eases
            // revs down between frames stops the instant the wait state
            // takes over, so without this the engine audio froze at
            // whatever rev the approach left it at for the whole stop.
            self.settle_engine_to_idle(ctx);
            let pull_in = self.hand_work_min(ctx, STOP_PULL_IN_MIN);
            advance_on_duty_clock(self, ctx, pull_in, None, "");
            if wait_in_cab {
                self.parked_stop = Some(ParkedStop {
                    key: stop.key(),
                    anchor_mi: self.trip.position_mi,
                    focus: preferred_rest,
                });
            }
            let snapshot = self.snapshot(ctx);
            profile_mut_of(ctx).active_trip = Some(snapshot);
            ctx.save_profile();

            if wait_in_cab {
                ctx.set_ambient(self.parked_ambient_key());
                let message = Self::stop_services_prompt(ctx, stop);
                self.set_status(message.clone());
                ctx.say_event_with(
                    message,
                    SayEvent::queued()
                        .priority(crate::speech::EventPriority::Important)
                        .category(SpeechCategory::Navigation)
                        .valid(live::stop_offer_open),
                );
                return;
            }

            let name = stop.spoken_name();
            let stop = stop.clone();
            ctx.push_state(
                TimedMessageState::new(
                    "Pulling into stop",
                    &format!("Stopped at {name}. Menu opening."),
                    &format!("Stopped at {name}. Menu opening."),
                    STOP_PULL_IN_WAIT_S,
                    move |ctx: &mut GameContext| {
                        ctx.pop_state();
                        with_drive(ctx, |drive, ctx| {
                            drive.open_poi_stop(ctx, &stop, false, Some(preferred_rest));
                        });
                    },
                )
                .sound_key(Some("ui/notify")),
            );
            return;
        }

        if let Some(parked) = &mut self.parked_stop {
            if parked.key == stop.key() {
                parked.focus = RestFocus::Default;
            }
        }
        if self.lot_at(stop).is_full() {
            self.push_parking_full_state(ctx, stop, preferred_rest);
            return;
        }
        self.push_rest_stop_state(ctx, stop, preferred_rest);
        if matches!(
            stop.stop_type.as_str(),
            "truck_stop"
                | "travel_center"
                | "fuel_station"
                | "service_plaza"
                | "public_rest_area"
                | "truck_parking"
        ) {
            ctx.award_achievement("first_rest_stop");
        }
    }
}
