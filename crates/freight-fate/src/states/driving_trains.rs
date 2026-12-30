//! Trains at the wheel: what the driver hears and what the assists do when
//! a railroad crossing is active (`docs/train-activity-design.md`, "What the
//! player is told").
//!
//! The simulation lives in `ff_core::sim::trains`; the trip owns it. This
//! file answers its events: the one spoken call, the green light sound when
//! the crossing clears, the citation for driving through, and the collision.
//! The sounds of the train itself are `driving_train_sounds.rs`.

use ff_core::models::enforcement::RED_LIGHT_FINE;
use ff_core::sim::trains::route::{Horn, Warning};
use ff_core::sim::trains::sim::RailEvent;
use ff_core::speech_pacing::SpeechCategory;

use crate::app::{GameContext, SayEvent};
use crate::speech::EventPriority;
use crate::states::driving::DrivingState;
use crate::states::driving_core::{
    LINE_CLOSE_UP_THROTTLE, RAMP_ASSIST_DECEL_RELEASE_MPS2, RAMP_ASSIST_DECEL_START_MPS2,
    RAMP_ASSIST_HOLD_MI,
};
use crate::states::driving_speed_control::keeper_pickup_mph;
use crate::states::driving_stops::assist_servo_brake;
use crate::states::driving_updates::live;

const METERS_PER_MILE: f64 = 1_609.344;
/// The collision with a train: the heavy cross-traffic hit's scale, and a
/// little over (assumed; a train never yields).
const TRAIN_HIT_SEVERITY: f64 = 1.0;

impl DrivingState {
    /// "railroad", or "railway" on a Canadian road.
    fn rail_word(&self) -> &'static str {
        if self.trip.police_words().is_canadian() {
            "railway"
        } else {
            "railroad"
        }
    }

    /// Whether the crossing's own sounds carry its warning, so Quiet and
    /// Urgent only speech can leave the call to them. Only when the train
    /// sounds have said, this drive, that they can be heard, both volumes
    /// are up, and the crossing has a bell or a sounded horn. Silence is
    /// never the default.
    pub(crate) fn crossing_sounds_carry(&self, ctx: &GameContext, crossing: usize) -> bool {
        if !self.train_sounds_audible
            || ctx.settings.trains_volume <= 0.0
            || ctx.settings.master_volume <= 0.0
        {
            return false;
        }
        let Some(record) = self.trip.trains.sim.rail.crossings.get(crossing) else {
            return false;
        };
        record.warning != Warning::Passive || record.horn == Horn::Sounded
    }

    /// Once a frame, after the trip has moved: the setting into the trip,
    /// then the simulation's events answered.
    pub fn update_trains(&mut self, ctx: &mut GameContext) {
        live::set_rail_holding(self.trip.rail_holding());
        for event in self.trip.take_rail_events() {
            match event {
                RailEvent::MustStop { crossing } => {
                    // Spoken the way "Red light." is in Standard speech, and
                    // dropped from the queue once the crossing has let the
                    // truck go. Quiet and urgent-only hear the bell or the
                    // horn alone, unless those cannot carry it.
                    let category = if !ctx.settings.renders_terse() {
                        SpeechCategory::Confirmation
                    } else if !self.crossing_sounds_carry(ctx, crossing) {
                        SpeechCategory::Safety
                    } else {
                        continue;
                    };
                    let opts = SayEvent::queued()
                        .priority(EventPriority::Important)
                        .category(category)
                        .valid(live::rail_holding);
                    ctx.say_event_with("Train at the crossing.".to_string(), opts);
                }
                RailEvent::ClearTheCrossing { crossing } => {
                    if !ctx.settings.renders_terse() || !self.crossing_sounds_carry(ctx, crossing) {
                        self.say_safety_interrupt(ctx, "Train coming. Clear the crossing.");
                    }
                }
                RailEvent::Released { .. } => {
                    // No line: the bell stops and the green light sound plays.
                    ctx.audio.play_with("events/ramp_light_green", 0.8, 0.0);
                }
                RailEvent::RanSignal { crossing } => {
                    let at_mi = self
                        .trip
                        .trains
                        .sim
                        .rail
                        .crossings
                        .get(crossing)
                        .map_or(self.trip.position_mi, |c| c.at_mi);
                    let offense = format!("a {} crossing signal", self.rail_word());
                    self.cite_signal_run_at(ctx, &offense, RED_LIGHT_FINE, at_mi);
                }
                RailEvent::Collision { .. } => {
                    ctx.audio.play("vehicle/collision");
                    ctx.controller.rumble.impact(TRAIN_HIT_SEVERITY);
                    self.trip.truck.apply_collision(TRAIN_HIT_SEVERITY, true);
                    let damage = self.trip.truck.damage_pct;
                    // Queued, never interrupting, as the load's condition is:
                    // the sound and the rumble mark the moment, and the line
                    // a hit most often lands on is the citation for running
                    // the signal. Cutting that line made the speech layer
                    // finish it afterwards by saying it again, and the
                    // backlog that left handed the load's line back too, so
                    // the driver heard both twice (reviewer, 2026-12-30).
                    // Critical, so nothing drops it as stale.
                    ctx.say_event_with(
                        format!("The train hit the truck. Total damage {damage:.0} percent."),
                        SayEvent::queued()
                            .priority(EventPriority::Critical)
                            .category(SpeechCategory::Safety),
                    );
                }
                RailEvent::Halted { .. }
                | RailEvent::Signal { .. }
                | RailEvent::TrainPhase { .. } => {}
            }
        }
    }

    /// The Tab status screen's line while a crossing holds the truck.
    pub fn rail_status_line(&self) -> Option<String> {
        let holding = self.trip.rail_holding() && self.trip.truck.speed_mph() < 1.0;
        holding.then(|| format!("Waiting at a {} crossing.", self.rail_word()))
    }

    /// Whether the truck stops itself for an active crossing: cruise, the
    /// speed keeper or All assists, as at a red light.
    fn rail_stop_is_assisted(&self, ctx: &GameContext) -> bool {
        self.speed_control_armed || self.booth_stop_is_assisted(ctx)
    }

    /// Brake to the stop line while a crossing holds the truck, and pull
    /// away once it clears, the way the customs booth stop does on All
    /// assists. No line of its own: "Train at the crossing." says it.
    pub fn update_rail_stop_assist(&mut self, ctx: &mut GameContext) {
        let stop_at = self.trip.rail_stop_at_mi();
        let assisted = self.rail_stop_is_assisted(ctx) && self.pull_over.is_none();
        let Some(stop_at) = stop_at.filter(|_| assisted) else {
            self.rail_stop_brake = 0.0;
            if self.rail_pull_away {
                self.rail_pull_away_step(ctx);
            }
            return;
        };
        let gap_mi = (stop_at - self.trip.position_mi).max(0.0);
        let speed = self.trip.truck.speed_mph();
        if !self.rail_assist_held {
            // Cruise and the keeper hand back to the brake.
            self.pause_speed_control(ctx, true);
            self.rail_assist_held = true;
        }
        self.rail_pull_away = true;
        let truck = &mut self.trip.truck;
        if speed <= 3.0 && gap_mi <= RAMP_ASSIST_HOLD_MI {
            // At the line: hold it there.
            self.rail_stop_brake = self.rail_stop_brake.max(0.3);
            truck.throttle = 0.0;
            truck.brake = truck.brake.max(self.rail_stop_brake);
            return;
        }
        let v = truck.velocity_mps.max(0.0);
        let needed = v * v / (2.0 * (gap_mi * METERS_PER_MILE).max(1.0));
        let braking = self.rail_stop_brake > 0.0;
        if needed >= RAMP_ASSIST_DECEL_START_MPS2
            || (braking && needed >= RAMP_ASSIST_DECEL_RELEASE_MPS2)
        {
            self.rail_stop_brake = assist_servo_brake(self.rail_stop_brake, needed, truck);
            truck.throttle = 0.0;
            truck.brake = truck.brake.max(self.rail_stop_brake);
            return;
        }
        self.rail_stop_brake = 0.0;
        if speed <= 3.0 {
            // Stopped short: close up at a crawl when speed control is
            // armed, as a red light's assist does; without it the pedal is
            // the driver's.
            truck.brake = 0.0;
            if self.speed_control_armed {
                truck.throttle = truck.throttle.max(LINE_CLOSE_UP_THROTTLE);
            }
        } else {
            // Coasting in: no throttle toward a crossing that is active.
            truck.throttle = 0.0;
        }
    }

    /// After the crossing clears: roll until speed control can pick the
    /// truck up again, then hand back. With no speed control armed the
    /// truck waits for the driver's pedal, as after a red light's green:
    /// a crawl that handed back at walking pace left it creeping to a stop
    /// with nobody driving (reviewer's drive, 2026-12-30).
    fn rail_pull_away_step(&mut self, ctx: &mut GameContext) {
        let truck = &self.trip.truck;
        if !self.speed_control_armed
            || !self.rail_stop_is_assisted(ctx)
            || truck.speed_mph() >= keeper_pickup_mph(truck)
        {
            self.rail_pull_away = false;
            self.rail_assist_held = false;
            return;
        }
        let truck = &mut self.trip.truck;
        truck.brake = 0.0;
        truck.throttle = truck.throttle.max(LINE_CLOSE_UP_THROTTLE);
    }

    /// A resumed drive or a staged start: every crossing idle.
    pub fn reset_trains(&mut self) {
        self.trip.place_trains();
        self.rail_stop_brake = 0.0;
        self.rail_assist_held = false;
        self.rail_pull_away = false;
        self.train_sounds_audible = false;
    }

    /// The agent server's STATE entry: the setting, the truck at the
    /// crossing, the crossing's signal, each train in the sim and the next
    /// railway record ahead.
    pub fn trains_status_line(&self) -> String {
        let status = self.trip.rail_status();
        let trains: Vec<String> = status
            .trains
            .iter()
            .map(|t| {
                format!(
                    "{} {} {} at {:.0} mph, {:.0} ft long, {:.0} ft away",
                    t.id, t.consist, t.phase, t.speed_mph, t.length_ft, t.distance_ft
                )
            })
            .collect();
        let next = status.next_record.as_ref().map_or("none".to_string(), |n| {
            format!("{} {} at mile {:.2}", n.kind, n.id, n.at_mi)
        });
        format!(
            "{} (crossing {} {}, {}, trains [{}], next {next}, sources {}, last draw {}, sounds {})",
            status.approach,
            status.crossing_id.as_deref().unwrap_or("none"),
            status.crossing_signal,
            status.activation,
            trains.join("; "),
            status.sources,
            status.last_draw,
            if self.train_sounds_audible {
                "audible"
            } else {
                "not audible, calls spoken"
            }
        )
    }
}

#[cfg(test)]
mod tests;
