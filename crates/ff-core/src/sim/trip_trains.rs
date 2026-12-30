//! The trip's trains: hands the simulation what it needs each frame and
//! keeps what it answers for the game and the sound side.
//!
//! Hooks the sound side writes against (`docs/train-sound-handoff.md`):
//! [`Trip::train_scene`] and [`Trip::take_train_events`]. The game reads
//! [`Trip::take_rail_events`] for the spoken call, the green light sound,
//! the citation and the collision.

use super::trains::route::RouteRail;
use super::trains::scene::{Event, SoundScene};
use super::trains::schedule;
use super::trains::signal::CrossingSignal;
use super::trains::sim::{RailEvent, RailInput, RailSim, RailStatus, TrainsMode};
use super::trains::train::Consist;
use super::trip::Trip;

/// Real seconds after a booth, a scale or an inspection before a train may
/// stop the truck (design rule).
pub use super::trains::schedule::ENFORCEMENT_CLEAR_S;

/// What the trip keeps for its trains. Never saved: a resumed drive builds
/// a fresh one and every crossing starts idle.
#[derive(Debug, Clone)]
pub struct TripTrains {
    pub sim: RailSim,
    pub mode: TrainsMode,
    /// Events since the game last took them.
    pub events: Vec<RailEvent>,
    /// Real seconds since a booth, a scale stop or a police stop was last
    /// active.
    pub since_enforcement_s: f64,
}

impl Default for TripTrains {
    fn default() -> Self {
        TripTrains {
            sim: RailSim::default(),
            mode: TrainsMode::default(),
            events: Vec::new(),
            // No booth or stop behind a trip that has only begun. At zero,
            // every trip's first two minutes read as just past one.
            since_enforcement_s: f64::INFINITY,
        }
    }
}

impl Trip {
    /// Every train sound in hearing, as facts (`docs/train-sound-handoff.md`).
    pub fn train_scene(&self) -> &SoundScene {
        &self.trains.sim.scene
    }

    /// The one-shots that started since the last call, oldest first.
    pub fn take_train_events(&mut self) -> Vec<Event> {
        self.trains.sim.scene.take_events()
    }

    /// What the game answers: the spoken call, the green light sound, the
    /// citation, the collision.
    pub fn take_rail_events(&mut self) -> Vec<RailEvent> {
        std::mem::take(&mut self.trains.events)
    }

    /// Put railways on the route: the map layer once it lands, a hand-made
    /// route for tests and the agent server until then.
    pub fn set_route_rail(&mut self, rail: RouteRail) {
        let seed = self.train_seed();
        self.trains.sim = RailSim::new(rail, seed);
        self.trains.sim.canada = self.in_canada_at_mile(self.position_mi);
        self.trains
            .sim
            .place(self.position_mi, self.truck.speed_mph());
    }

    /// The truck was staged or a drive resumed here: every crossing idle.
    pub fn place_trains(&mut self) {
        self.trains.events.clear();
        self.trains
            .sim
            .place(self.position_mi, self.truck.speed_mph());
    }

    pub fn set_trains_mode(&mut self, mode: TrainsMode) {
        self.trains.mode = mode;
    }

    /// The truck must hold short of a crossing: the assists stop for it as
    /// for a red light, and the clock runs real.
    pub fn rail_holding(&self) -> bool {
        self.trains.mode == TrainsMode::On && self.trains.sim.holding()
    }

    /// The route mile to stop at while a crossing holds the truck.
    pub fn rail_stop_at_mi(&self) -> Option<f64> {
        if self.trains.mode != TrainsMode::On {
            return None;
        }
        self.trains.sim.stop_at_mi()
    }

    /// The agent server's `train` tool on the drive under way. `due`: the
    /// next railway reached comes up with a train, under every fairness
    /// rule. `place`: a train due at the next crossing now, the rules
    /// skipped, waiting `wait_s` (default 30). `signal`: force the next
    /// crossing's signal to `idle`, `warning`, `occupied` or `clearing`.
    pub fn stage_train(
        &mut self,
        action: &str,
        signal: Option<&str>,
        wait_s: Option<f64>,
    ) -> Result<String, String> {
        if self.trains.sim.rail.is_empty() {
            return Err("this drive has no railway: stage one with start_at's rail".to_string());
        }
        let next = self
            .trains
            .sim
            .rail
            .crossings
            .iter()
            .position(|c| c.at_mi > self.position_mi);
        match action {
            "due" => {
                self.trains.sim.force_draw = true;
                Ok("The next railway the truck reaches draws a train.".to_string())
            }
            "place" => {
                let i = next.ok_or("no crossing ahead on this drive")?;
                let record = self.trains.sim.rail.crossings[i].clone();
                let ahead_ft = (record.at_mi - self.position_mi) * 5_280.0;
                let wait = wait_s.unwrap_or(30.0).clamp(1.0, 600.0);
                let plan = schedule::plan(
                    &record.line,
                    Consist::Intermodal,
                    ahead_ft,
                    self.truck.speed_mph(),
                    wait,
                    0.5,
                );
                self.trains.sim.place_crossing_train(i, plan, true, 1.0);
                self.trains.sim.force_signal(i, CrossingSignal::Warning);
                Ok(format!(
                    "A train is due at the crossing at mile {:.2}, {:.0} feet ahead.",
                    record.at_mi, ahead_ft
                ))
            }
            "signal" => {
                let i = next.ok_or("no crossing ahead on this drive")?;
                let name = signal.unwrap_or("");
                let state = CrossingSignal::from_name(name)
                    .ok_or("signal must be idle, warning, occupied or clearing")?;
                self.trains.sim.force_signal(i, state);
                Ok(format!("The crossing's signal is {name}."))
            }
            other => Err(format!(
                "train action {other:?} must be due, place or signal"
            )),
        }
    }

    pub fn rail_status(&self) -> RailStatus {
        self.trains.sim.status(self.position_mi)
    }

    /// The trains' own seed: the trip's, so a seeded trip draws the same
    /// trains, without touching any other stream.
    fn train_seed(&self) -> i64 {
        self.seed.unwrap_or(0x7121_1A1D)
    }

    /// A booth, a scale or a police stop is active, or ahead within two real
    /// minutes of the next crossing, or was active in the last two minutes.
    fn enforcement_near(&self) -> bool {
        if self.trains.since_enforcement_s < ENFORCEMENT_CLEAR_S {
            return true;
        }
        let mph = self.truck.speed_mph().max(30.0) * self.effective_time_scale().max(1.0);
        let reach_mi = mph * ENFORCEMENT_CLEAR_S / 3600.0;
        let Some(next) = self
            .trains
            .sim
            .rail
            .crossings
            .iter()
            .find(|c| c.at_mi >= self.position_mi)
        else {
            return false;
        };
        let near = |at: f64| (at - next.at_mi).abs() <= reach_mi;
        self.border_booths
            .iter()
            .any(|b| b.approach.approaching() && near(b.at_mi))
            || self
                .stops
                .iter()
                .any(|s| s.stop_type == "weigh_station" && near(s.at_mi))
    }

    fn enforcement_active(&self) -> bool {
        self.booth_stop_active
            || self.pull_over_active
            || self
                .border_booths
                .iter()
                .any(|b| b.approach.awaiting_clearance())
    }

    /// One frame of the trains. `dt` is real seconds.
    pub(crate) fn check_trains(&mut self, dt: f64) {
        if self.trains.sim.rail.is_empty() {
            return;
        }
        if self.enforcement_active() {
            self.trains.since_enforcement_s = 0.0;
        } else {
            self.trains.since_enforcement_s += dt;
        }
        let vehicle_ahead_mi = self
            .traffic_manager
            .vehicles
            .iter()
            .filter(|v| v.position_mi > self.position_mi && !v.oncoming)
            .map(|v| v.position_mi)
            .min_by(f64::total_cmp);
        let input = RailInput {
            real_dt: dt,
            road_dt: dt * self.effective_time_scale(),
            position_mi: self.position_mi,
            speed_mph: self.truck.speed_mph(),
            hour: self.local_hour(),
            mode: self.trains.mode,
            enforcement_near: self.enforcement_near(),
            vehicle_ahead_mi,
            truck_length_ft: self.truck.rig_length_ft,
        };
        let events = self.trains.sim.tick(&input).to_vec();
        self.trains.events.extend(events);
        // Bounded: a game that never takes them keeps the newest.
        let excess = self.trains.events.len().saturating_sub(64);
        self.trains.events.drain(..excess);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_trip_has_no_enforcement_behind_it() {
        assert!(TripTrains::default().since_enforcement_s >= ENFORCEMENT_CLEAR_S);
    }
}
