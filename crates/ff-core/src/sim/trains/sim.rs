//! [`RailSim`]: the trains on one trip, the crossings' signals and the
//! truck's approach to the next crossing, advanced once a frame.
//!
//! The interface the game and the sound side use is three things, all
//! filled by [`RailSim::tick`]:
//!
//! * [`RailEvent`]s for the frame: what changed that the game answers (the
//!   one spoken call, the green light sound, the citation, the collision).
//! * [`RailSim::scene`]: every train sound in hearing, as facts.
//! * [`RailSim::status`]: the three machines' states for the agent server.
//!
//! Nothing here is saved. A placed or resumed truck calls
//! [`RailSim::place`] and every crossing starts idle.

use serde::Serialize;

use super::approach::{ApproachEvent, TruckAtCrossing};
use super::horn::Horn;
use super::route::{Horn as HornRule, RouteRail, Warning};
use super::scene::{
    self, BellKind, Cover, CrossingFacts, Event, EventKind, Place, SignalState, SoundScene,
};
use super::scene::{Source, SourceKind};
use super::schedule::{self, Plan};
use super::signal::{Activation, ActivationEvent, CrossingSignal, SignalEvent};
use super::train::{self, Consist, Track, Train, TrainPhase, FPS_PER_MPH, FT_PER_MI, HEARING_FT};

/// What the trip tells the simulation each frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RailInput {
    /// Real seconds since the last frame.
    pub real_dt: f64,
    /// Seconds on the road's clock: `real_dt` times the effective time
    /// scale. The truck covers road on it. Trains run on real seconds, so
    /// the pacing setting never speeds one up; this clock only places a
    /// train where it will meet the truck.
    pub road_dt: f64,
    pub position_mi: f64,
    pub speed_mph: f64,
    /// Local hour, for the day or night count and the seed.
    pub hour: f64,
    /// A customs booth, scale or inspection is within two real minutes.
    pub enforcement_near: bool,
    /// The nearest vehicle ahead in the truck's direction, route miles.
    pub vehicle_ahead_mi: Option<f64>,
    /// Bumper to the trailer's rear, feet.
    pub truck_length_ft: f64,
}

impl RailInput {
    /// The truck's speed over the road on the real clock: its speed times
    /// the compression.
    pub fn road_mph(&self) -> f64 {
        self.speed_mph * self.road_scale()
    }

    /// Road seconds per real second: the compression traffic moves under.
    pub fn road_scale(&self) -> f64 {
        if self.real_dt > 0.0 {
            (self.road_dt / self.real_dt).max(1.0)
        } else {
            1.0
        }
    }
}

/// What changed this frame that the game answers.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub enum RailEvent {
    /// A crossing's signal moved. `crossing` indexes `RouteRail::crossings`.
    Signal {
        crossing: usize,
        from: &'static str,
        to: &'static str,
    },
    /// The truck must stop for a train: "Train at the crossing."
    MustStop { crossing: usize },
    /// The truck stopped short of the active crossing.
    Halted { crossing: usize },
    /// The crossing cleared while the truck was held: the green light sound.
    Released { crossing: usize },
    /// The truck entered an active crossing: the red light citation.
    RanSignal { crossing: usize },
    /// The truck was on the crossing with the train: the collision.
    Collision { crossing: usize },
    /// The signal came on with the truck already on the crossing: "Train
    /// coming. Clear the crossing."
    ClearTheCrossing { crossing: usize },
    /// A train's phase moved.
    TrainPhase { train: u32, phase: &'static str },
}

/// One crossing's live state.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CrossingState {
    pub signal: CrossingSignal,
    /// Seconds in the current signal state.
    pub in_state_s: f64,
    /// The train that works this crossing's signal.
    pub train: Option<u32>,
    /// The draw for this approach is spent.
    pub drawn: bool,
    /// The truck's axles that have crossed the rails.
    pub axles_over: u8,
    /// The crossing's `owner` in the scene, from the same counter as the
    /// trains'.
    pub owner: u32,
    /// The truck met this crossing's train: reported once.
    pub collided: bool,
    /// Real seconds since the signal last came on; zero while idle.
    pub active_s: f64,
    /// Whether the truck was told to stop for this activation or caught on
    /// the rails by it.
    pub activation: Activation,
}

/// No train reaches a truck on the crossing sooner than this many real
/// seconds after its signal came on (design rule, 2026-12-30: a hit with no
/// warning must be impossible).
pub const MIN_WARNING_BEFORE_HIT_S: f64 = 20.0;

/// Where the truck's axles sit behind the front bumper, feet (assumed: a
/// day cab and a 53-foot trailer).
pub const AXLES_FT: [f64; 5] = [4.0, 20.0, 24.5, 64.0, 68.5];

/// The trains on one trip.
#[derive(Debug, Clone, Default)]
pub struct RailSim {
    pub rail: RouteRail,
    pub seed: i64,
    pub crossings: Vec<CrossingState>,
    pub approach: TruckAtCrossing,
    /// The crossing the approach is about.
    pub approach_crossing: Option<usize>,
    pub trains: Vec<Train>,
    /// Trains that run on real seconds: the ones a held truck waits on.
    pub real_clock: Vec<u32>,
    pub plans: Vec<(u32, Plan)>,
    pub beside_drawn: Vec<bool>,
    pub separation_drawn: Vec<bool>,
    pub next_id: u32,
    /// Real seconds since the trip began.
    pub clock_s: f64,
    pub last_stop_s: Option<f64>,
    pub scene: SoundScene,
    pub events: Vec<RailEvent>,
    /// The route is in Canada: the horn pick follows it.
    pub canada: bool,
    /// The next draw, of whatever railway the truck reaches first, comes up
    /// with a train, for the agent server's staging. Every fairness rule
    /// still applies at a crossing.
    pub force_draw: bool,
    /// Road seconds per real second on the last frame.
    pub road_scale: f64,
    /// How the last crossing draw came out, for the agent server's status.
    pub last_draw: &'static str,
}

impl RailSim {
    pub fn new(rail: RouteRail, seed: i64) -> Self {
        let mut sim = RailSim {
            seed,
            ..Default::default()
        };
        sim.set_rail(rail);
        sim
    }

    pub fn set_rail(&mut self, rail: RouteRail) {
        self.crossings = (0..rail.crossings.len())
            .map(|_| CrossingState {
                owner: self.new_id(),
                ..Default::default()
            })
            .collect();
        self.beside_drawn = vec![false; rail.beside.len()];
        self.separation_drawn = vec![false; rail.separations.len()];
        self.rail = rail;
        self.trains.clear();
        self.real_clock.clear();
        self.plans.clear();
        self.approach = TruckAtCrossing::Clear;
        self.approach_crossing = None;
    }

    /// The truck was staged or a drive resumed at `position_mi`: every
    /// crossing idle, no train, and no draw for a crossing the truck could
    /// no longer stop for.
    pub fn place(&mut self, position_mi: f64, speed_mph: f64) {
        for (i, state) in self.crossings.iter_mut().enumerate() {
            let at = self.rail.crossings[i].at_mi;
            let ahead_ft = (at - position_mi) * FT_PER_MI;
            *state = CrossingState {
                drawn: ahead_ft < schedule::commit_ft(speed_mph),
                owner: state.owner,
                ..Default::default()
            };
        }
        // A stretch or a bridge still ahead draws on the next frame: neither
        // can stop the truck, so a start inside its reach is fair.
        for (i, b) in self.rail.beside.iter().enumerate() {
            self.beside_drawn[i] = position_mi > b.to_mi - 0.5;
        }
        for (i, s) in self.rail.separations.iter().enumerate() {
            self.separation_drawn[i] = position_mi > s.at_mi;
        }
        self.trains.clear();
        self.real_clock.clear();
        self.plans.clear();
        self.approach = self.approach.next(ApproachEvent::Placed);
        self.approach_crossing = None;
        self.scene = SoundScene::default();
        self.last_stop_s = None;
    }

    /// The truck must hold short of a crossing: the assists brake for it and
    /// the time scale runs on the real clock.
    pub fn holding(&self) -> bool {
        self.approach.holding()
    }

    /// The route mile to stop at while holding.
    pub fn stop_at_mi(&self) -> Option<f64> {
        let i = self.approach_crossing?;
        let active = self.crossings.get(i)?.signal.active();
        (active && !matches!(self.approach, TruckAtCrossing::Ran))
            .then(|| self.rail.crossings[i].at_mi - schedule::STOP_SHORT_FT / FT_PER_MI)
    }

    fn new_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    /// Put a train on crossing `i`, due in `arrive_s` seconds (zero or less:
    /// already on it), clearing `clear_s` seconds from now. Used by the
    /// schedule and by the agent server's `scenario`.
    pub fn place_crossing_train(&mut self, i: usize, plan: Plan, real_clock: bool, toward: f64) {
        let Some(record) = self.rail.crossings.get(i) else {
            return;
        };
        let fps = plan.speed_mph * FPS_PER_MPH;
        let track = Track {
            at_mi: record.at_mi,
            right_ft: 0.0,
            angle_deg: if record.angle_deg > 0.0 {
                record.angle_deg
            } else {
                90.0
            },
            up_ft: 0.0,
            cover: Cover::Open,
            on_bridge: false,
        };
        let dir = if toward >= 0.0 { 1.0 } else { -1.0 };
        let horn_points = match record.horn {
            HornRule::Sounded => vec![(0.0, Horn::default())],
            _ => Vec::new(),
        };
        let id = self.new_id();
        self.trains.push(Train {
            id,
            consist: plan.consist,
            phase: TrainPhase::Scheduled,
            track,
            head_s: -dir
                * plan.arrive_s
                * fps
                * if real_clock {
                    1.0
                } else {
                    self.road_scale.max(1.0)
                },
            dir,
            speed_mph: plan.speed_mph,
            length_ft: plan.length_ft,
            horn_points,
            clack_at_s: Some(0.0),
            axles_past: 0,
            horn_model: train::horn_model(plan.consist, self.canada, id),
        });
        if real_clock {
            self.real_clock.push(id);
        }
        self.plans.push((id, plan));
        self.crossings[i].train = Some(id);
    }

    fn set_signal(&mut self, i: usize, event: SignalEvent) {
        let state = &mut self.crossings[i];
        let next = state.signal.next(event);
        if next != state.signal {
            self.events.push(RailEvent::Signal {
                crossing: i,
                from: state.signal.name(),
                to: next.name(),
            });
            state.signal = next;
            state.in_state_s = 0.0;
            if next == CrossingSignal::Idle {
                state.train = None;
            }
        }
    }

    /// Force crossing `i`'s signal, for the agent server's `scenario`.
    pub fn force_signal(&mut self, i: usize, signal: CrossingSignal) {
        if let Some(state) = self.crossings.get_mut(i) {
            state.signal = signal;
            state.in_state_s = 0.0;
        }
    }

    /// Advance one frame. Returns this frame's events; the scene is in
    /// [`RailSim::scene`].
    pub fn tick(&mut self, input: &RailInput) -> &[RailEvent] {
        self.events.clear();
        self.scene.sources.clear();
        self.scene.trains.clear();
        self.scene.crossings.clear();
        self.clock_s += input.real_dt;
        self.road_scale = input.road_scale();
        if self.rail.is_empty() {
            if !self.trains.is_empty() || self.approach != TruckAtCrossing::Clear {
                self.place(input.position_mi, input.speed_mph);
            }
            return &self.events;
        }
        self.draw_crossings(input);
        self.draw_beside(input);
        self.draw_separations(input);
        self.move_trains(input);
        self.run_signals(input);
        self.run_approach(input);
        self.collect_sounds(input);
        &self.events
    }

    fn draw_crossings(&mut self, input: &RailInput) {
        for i in 0..self.rail.crossings.len() {
            if self.crossings[i].drawn {
                continue;
            }
            let record = &self.rail.crossings[i];
            let ahead_ft = (record.at_mi - input.position_mi) * FT_PER_MI;
            if ahead_ft > schedule::commit_ft(input.speed_mph) {
                continue;
            }
            self.crossings[i].drawn = true;
            if ahead_ft < 0.0 {
                continue;
            }
            let mut rng = schedule::stream(self.seed, &record.id, input.hour);
            let chance = schedule::active_chance(&record.line, input.hour);
            let roll = rng.random();
            let wait =
                schedule::STOP_MIN_S + rng.random() * (schedule::STOP_MAX_S - schedule::STOP_MIN_S);
            let kinds = train::consists_for(record.line.traffic);
            let consist = kinds[rng.choice_index(kinds.len())];
            let share = rng.random();
            let toward = if rng.random() < 0.5 { 1.0 } else { -1.0 };
            let forced = std::mem::take(&mut self.force_draw);
            if roll >= chance && !forced {
                self.last_draw = "no train";
                continue;
            }
            let room = ahead_ft >= schedule::stop_need_ft(input.speed_mph);
            let spaced = self
                .last_stop_s
                .is_none_or(|t| self.clock_s - t >= schedule::STOP_SPACING_S);
            let lane_clear = input
                .vehicle_ahead_mi
                .is_none_or(|v| v > record.at_mi || v < input.position_mi);
            let line = record.line.clone();
            if room && spaced && lane_clear && !input.enforcement_near {
                let plan = schedule::plan(&line, consist, ahead_ft, input.speed_mph, wait, share);
                self.place_crossing_train(i, plan, true, toward);
                self.last_stop_s = Some(self.clock_s);
                self.last_draw = "train stops the truck";
                if plan.arrive_s <= 0.0 {
                    self.set_signal(i, SignalEvent::TrainArrives);
                } else {
                    self.set_signal(i, SignalEvent::TrainDue);
                }
            } else {
                self.last_draw = if !room {
                    "train behind: no room to stop"
                } else if !spaced {
                    "train behind: a stop within ten minutes"
                } else if !lane_clear {
                    "train behind: a vehicle between"
                } else {
                    "train behind: enforcement near"
                };
                // The train waits until the truck has cleared: it reaches the
                // crossing BEHIND_S after the truck would, on the road clock.
                let speed = schedule::line_speed(&line, consist);
                let truck_s = ahead_ft / (input.road_mph().max(5.0) * FPS_PER_MPH);
                let row = train::row(consist);
                let cars = row.min_cars + (f64::from(row.max_cars - row.min_cars) * share) as u32;
                let plan = Plan {
                    consist,
                    speed_mph: speed,
                    length_ft: f64::from(cars) * row.car_ft + f64::from(row.locos) * train::LOCO_FT,
                    arrive_s: truck_s + schedule::BEHIND_S,
                    clear_s: 0.0,
                    wait_s: 0.0,
                };
                self.place_crossing_train(i, plan, false, toward);
            }
        }
    }

    fn draw_beside(&mut self, input: &RailInput) {
        for i in 0..self.rail.beside.len() {
            let b = &self.rail.beside[i];
            if self.beside_drawn[i] || input.position_mi < b.from_mi - 0.5 {
                continue;
            }
            self.beside_drawn[i] = true;
            if input.position_mi > b.to_mi - 0.5 {
                continue;
            }
            let mut rng = schedule::stream(self.seed, &b.line.segment, input.hour);
            let truck_mph = input.road_mph().max(30.0);
            let hours = (b.to_mi - input.position_mi.max(b.from_mi)) / truck_mph;
            // Trains both ways meet the truck: opposing ones close, same-way
            // ones are overtaken or overtake.
            let chance = (schedule::trains_per_hour(&b.line, input.hour) * hours).min(0.85);
            let roll = rng.random();
            let kinds = train::consists_for(b.line.traffic);
            let consist = kinds[rng.choice_index(kinds.len())];
            let share = rng.random();
            let toward = if rng.random() < 0.5 { 1.0 } else { -1.0 };
            let meet = rng.random();
            let forced = std::mem::take(&mut self.force_draw);
            if roll >= chance && !forced {
                continue;
            }
            let start = input.position_mi.max(b.from_mi) + 0.5;
            let meet_mi = start + (b.to_mi - start).max(0.0) * meet;
            let speed = schedule::line_speed(&b.line, consist);
            let row = train::row(consist);
            let cars = row.min_cars + (f64::from(row.max_cars - row.min_cars) * share) as u32;
            let length = f64::from(cars) * row.car_ft + f64::from(row.locos) * train::LOCO_FT;
            // Where the head must be now to be level with the truck at
            // `meet_mi`, both holding their speed.
            let t = (meet_mi - input.position_mi) * FT_PER_MI / (truck_mph * FPS_PER_MPH);
            let meet_s = (meet_mi - b.from_mi) * FT_PER_MI;
            let mut head = meet_s - toward * speed * FPS_PER_MPH * input.road_scale() * t;
            if toward > 0.0 && speed * input.road_scale() <= truck_mph {
                // The truck overtakes: start the train ahead.
                head = (input.position_mi - b.from_mi) * FT_PER_MI + HEARING_FT * 0.9 + length;
            }
            let track = Track {
                at_mi: b.from_mi,
                right_ft: if b.left { -b.offset_ft } else { b.offset_ft },
                angle_deg: 0.0,
                up_ft: 0.0,
                cover: Cover::Open,
                on_bridge: false,
            };
            let horn_points = b
                .side_crossings
                .iter()
                .filter(|c| c.horn == HornRule::Sounded)
                .map(|c| ((c.at_mi - b.from_mi) * FT_PER_MI, Horn::default()))
                .collect();
            let id = self.new_id();
            self.trains.push(Train {
                id,
                consist,
                phase: TrainPhase::Scheduled,
                track,
                head_s: head,
                dir: toward,
                speed_mph: speed,
                length_ft: length,
                horn_points,
                clack_at_s: None,
                axles_past: 0,
                horn_model: train::horn_model(consist, self.canada, id),
            });
        }
    }

    fn draw_separations(&mut self, input: &RailInput) {
        for i in 0..self.rail.separations.len() {
            let s = &self.rail.separations[i];
            if self.separation_drawn[i] || input.position_mi < s.at_mi - 1.0 {
                continue;
            }
            self.separation_drawn[i] = true;
            if input.position_mi > s.at_mi {
                continue;
            }
            let mut rng = schedule::stream(self.seed, &s.id, input.hour);
            // The chance a train is within the three minutes around the
            // truck's pass (derived).
            let chance = (schedule::trains_per_hour(&s.line, input.hour) * 3.0 / 60.0).min(0.5);
            let roll = rng.random();
            let kinds = train::consists_for(s.line.traffic);
            let consist = kinds[rng.choice_index(kinds.len())];
            let share = rng.random();
            let toward = if rng.random() < 0.5 { 1.0 } else { -1.0 };
            let offset = rng.random() * 40.0 - 20.0;
            let forced = std::mem::take(&mut self.force_draw);
            if roll >= chance && !forced {
                continue;
            }
            let speed = schedule::line_speed(&s.line, consist);
            let row = train::row(consist);
            let cars = row.min_cars + (f64::from(row.max_cars - row.min_cars) * share) as u32;
            let length = f64::from(cars) * row.car_ft + f64::from(row.locos) * train::LOCO_FT;
            // The offset is road seconds, the clock this train runs on.
            let t = (s.at_mi - input.position_mi) * FT_PER_MI
                / (input.road_mph().max(30.0) * FPS_PER_MPH)
                + offset / input.road_scale();
            let track = Track {
                at_mi: s.at_mi,
                right_ft: 0.0,
                angle_deg: if s.angle_deg > 0.0 { s.angle_deg } else { 90.0 },
                // Assumed clearances: 23 feet for a road under the track,
                // the same for the track under the road.
                up_ft: if s.rail_over { 23.0 } else { -23.0 },
                cover: if s.rail_over {
                    Cover::Open
                } else {
                    Cover::Below
                },
                on_bridge: s.rail_over,
            };
            let id = self.new_id();
            self.trains.push(Train {
                id,
                consist,
                phase: TrainPhase::Scheduled,
                track,
                head_s: -toward * speed * FPS_PER_MPH * input.road_scale() * t,
                dir: toward,
                speed_mph: speed,
                length_ft: length,
                horn_points: Vec::new(),
                clack_at_s: Some(0.0),
                axles_past: 0,
                horn_model: train::horn_model(consist, self.canada, id),
            });
        }
    }

    fn move_trains(&mut self, input: &RailInput) {
        for train in &mut self.trains {
            // A train that holds the truck runs on the real clock; every
            // other train runs on the road clock, the way traffic does, so
            // its speed against the truck is a real drive's.
            let dt = if self.real_clock.contains(&train.id) {
                input.real_dt
            } else {
                input.road_dt
            };
            train.advance(dt);
            let before = train.phase;
            train.update_phase(input.position_mi);
            if train.phase != before {
                self.events.push(RailEvent::TrainPhase {
                    train: train.id,
                    phase: train.phase.name(),
                });
            }
        }
        let gone: Vec<u32> = self
            .trains
            .iter()
            .filter(|t| t.phase == TrainPhase::Gone)
            .map(|t| t.id)
            .collect();
        if !gone.is_empty() {
            self.trains.retain(|t| t.phase != TrainPhase::Gone);
            self.real_clock.retain(|id| !gone.contains(id));
            self.plans.retain(|(id, _)| !gone.contains(id));
        }
    }

    fn run_signals(&mut self, input: &RailInput) {
        for i in 0..self.crossings.len() {
            self.crossings[i].in_state_s += input.real_dt;
            if self.crossings[i].signal.active() {
                self.crossings[i].active_s += input.real_dt;
            } else {
                self.crossings[i].active_s = 0.0;
                self.crossings[i].activation = self.crossings[i]
                    .activation
                    .next(ActivationEvent::SignalOff);
            }
            let train = self.crossings[i]
                .train
                .and_then(|id| self.trains.iter().find(|t| t.id == id));
            let signal = self.crossings[i].signal;
            match (signal, train) {
                (CrossingSignal::Idle, Some(t)) => {
                    let to_go = (0.0 - t.head_s) * t.dir;
                    let secs = to_go / (t.speed_mph.max(1.0) * FPS_PER_MPH);
                    if t.covers(0.0) {
                        self.set_signal(i, SignalEvent::TrainArrives);
                    } else if to_go > 0.0 && secs <= schedule::WARN_S {
                        self.set_signal(i, SignalEvent::TrainDue);
                    }
                }
                (CrossingSignal::Warning, Some(t)) if t.covers(0.0) => {
                    self.set_signal(i, SignalEvent::TrainArrives);
                }
                (CrossingSignal::Occupied, Some(t)) if !t.covers(0.0) => {
                    self.set_signal(i, SignalEvent::LastCarClear);
                }
                (CrossingSignal::Occupied | CrossingSignal::Warning, None) => {
                    // A forced signal with no train, or a train gone.
                    self.set_signal(i, SignalEvent::TrainArrives);
                    self.set_signal(i, SignalEvent::LastCarClear);
                }
                (CrossingSignal::Clearing, _)
                    if self.crossings[i].in_state_s >= schedule::CLEAR_S =>
                {
                    self.set_signal(i, SignalEvent::GatesUp);
                }
                _ => {}
            }
        }
    }

    fn run_approach(&mut self, input: &RailInput) {
        let pos = input.position_mi;
        let len_mi = input.truck_length_ft / FT_PER_MI;
        // The crossing the approach is about: the first one the truck's rear
        // has not cleared.
        let next = self
            .rail
            .crossings
            .iter()
            .position(|c| c.at_mi + len_mi > pos);
        if self.approach_crossing.is_some() && self.approach_crossing != next {
            self.step_approach(ApproachEvent::Passed, None);
            self.approach_crossing = None;
        }
        let Some(i) = next else {
            return;
        };
        let at = self.rail.crossings[i].at_mi;
        let ahead_ft = (at - pos) * FT_PER_MI;
        let reach = schedule::commit_ft(input.speed_mph).max(FT_PER_MI / 2.0);
        if self.approach == TruckAtCrossing::Clear && ahead_ft <= reach {
            self.approach_crossing = Some(i);
            self.step_approach(ApproachEvent::Near, Some(i));
        }
        if self.approach_crossing != Some(i) {
            return;
        }
        let signal = self.crossings[i].signal;
        // A signal that comes on with the cab already over the crossing asks
        // the truck to clear it, not to stop: no call, and no citation for
        // running it.
        let blocks = ahead_ft > 0.0 || self.approach.holding();
        if signal.active() && blocks {
            self.step_approach(ApproachEvent::SignalActive, Some(i));
        } else {
            self.step_approach(ApproachEvent::SignalClear, Some(i));
        }
        if input.speed_mph < 0.5 && ahead_ft > 0.0 {
            self.step_approach(ApproachEvent::Halted, Some(i));
        }
        let on_crossing = ahead_ft <= 0.0 && pos < at + len_mi;
        if on_crossing && signal.active() && blocks {
            self.step_approach(ApproachEvent::Entered, Some(i));
        }
        let told = self.crossings[i].activation == Activation::Told;
        if on_crossing && signal.active() && !self.approach.holding() && !told {
            // The signal came on over the truck. Its train runs on the real
            // clock from here, so the warning is real seconds, and the cab
            // is told to clear the crossing once.
            let was = self.crossings[i].activation;
            self.crossings[i].activation = was.next(ActivationEvent::OnTheRails);
            if was == Activation::Idle {
                self.events
                    .push(RailEvent::ClearTheCrossing { crossing: i });
            }
            if let Some(id) = self.crossings[i].train {
                if !self.real_clock.contains(&id) {
                    self.real_clock.push(id);
                }
                // A train due sooner than the warning allows arrives at the
                // end of it instead.
                let need_s = MIN_WARNING_BEFORE_HIT_S - self.crossings[i].active_s;
                if let Some(t) = self.trains.iter_mut().find(|t| t.id == id) {
                    let fps = t.speed_mph.max(1.0) * FPS_PER_MPH;
                    let to_go_s = -t.head_s * t.dir / fps;
                    if !t.covers(0.0) && to_go_s >= 0.0 && to_go_s < need_s {
                        t.head_s = -t.dir * need_s * fps;
                    }
                }
            }
        }
        let train_on = self.crossings[i]
            .train
            .and_then(|id| self.trains.iter().find(|t| t.id == id))
            .is_some_and(|t| t.covers(0.0));
        // No train reaches a truck that has not had its warning: the call to
        // stop, or twenty seconds of the signal over a truck caught on the
        // rails.
        let warned = match self.crossings[i].activation {
            Activation::Told => true,
            Activation::Caught => self.crossings[i].active_s >= MIN_WARNING_BEFORE_HIT_S,
            Activation::Idle => false,
        };
        if warned && on_crossing && train_on && !self.crossings[i].collided {
            self.crossings[i].collided = true;
            self.events.push(RailEvent::Collision { crossing: i });
        }
        if pos >= at + len_mi {
            self.step_approach(ApproachEvent::Passed, Some(i));
            self.approach_crossing = None;
        }
    }

    fn step_approach(&mut self, event: ApproachEvent, crossing: Option<usize>) {
        let next = self.approach.next(event);
        if next == self.approach {
            return;
        }
        if let Some(c) = crossing {
            match next {
                TruckAtCrossing::MustStop => {
                    self.events.push(RailEvent::MustStop { crossing: c });
                    let state = &mut self.crossings[c];
                    state.activation = state.activation.next(ActivationEvent::StopCalled);
                }
                TruckAtCrossing::Stopped => self.events.push(RailEvent::Halted { crossing: c }),
                TruckAtCrossing::Released => self.events.push(RailEvent::Released { crossing: c }),
                TruckAtCrossing::Ran => self.events.push(RailEvent::RanSignal { crossing: c }),
                _ => {}
            }
        }
        self.approach = next;
    }

    fn collect_sounds(&mut self, input: &RailInput) {
        let mut sources = std::mem::take(&mut self.scene.sources);
        let mut events = Vec::new();
        let truck_mph = input.speed_mph;
        for train in &mut self.trains {
            train.sounds(
                input.real_dt,
                input.position_mi,
                truck_mph,
                &mut sources,
                &mut events,
            );
        }
        let entered: Vec<(usize, &'static str)> = self
            .events
            .iter()
            .filter_map(|e| match *e {
                RailEvent::Signal { crossing, to, .. } => Some((crossing, to)),
                _ => None,
            })
            .collect();
        let pos = input.position_mi;
        for (i, record) in self.rail.crossings.iter().enumerate() {
            let ahead = (record.at_mi - pos) * FT_PER_MI;
            let state = &mut self.crossings[i];
            let place = Place {
                ahead_ft: ahead,
                // Assumed: the signal mast stands at the roadside, on the
                // right.
                right_ft: 12.0,
                up_ft: 0.0,
                closing_mph: truck_mph,
                cover: Cover::Open,
                on_bridge: false,
            };
            // The truck's own axles over the rails.
            let behind_ft = -ahead;
            let over = AXLES_FT.iter().filter(|&&a| behind_ft >= a).count() as u8;
            let fresh = over.saturating_sub(state.axles_over);
            state.axles_over = over;
            let rail_place = Place {
                ahead_ft: 0.0,
                right_ft: 0.0,
                ..place
            };
            for _ in 0..fresh {
                events.push(Event {
                    kind: EventKind::TireRail,
                    owner: state.owner,
                    place: rail_place,
                    effort: (truck_mph / 70.0).clamp(0.0, 1.0),
                });
            }
            let signal = match state.signal {
                CrossingSignal::Idle => continue,
                CrossingSignal::Warning => SignalState::Warning,
                CrossingSignal::Occupied => SignalState::Occupied,
                CrossingSignal::Clearing => SignalState::Clearing,
            };
            if place.distance_ft() > SourceKind::Horn.hearing_ft() {
                continue;
            }
            self.scene.crossings.push(CrossingFacts {
                owner: state.owner,
                warning: record.warning,
                bell: match record.warning {
                    Warning::Lights => BellKind::Mechanical,
                    _ => BellKind::Electronic,
                },
                signal,
                on_route: true,
            });
            if record.warning != Warning::Passive
                && place.distance_ft() <= SourceKind::CrossingBell.hearing_ft()
            {
                sources.push(Source {
                    kind: SourceKind::CrossingBell,
                    owner: state.owner,
                    place,
                    effort: 1.0,
                    line_source: false,
                });
            }
            if record.warning == Warning::Gates {
                for &(c, to) in &entered {
                    let kind = match (c == i, to) {
                        (true, "warning") => EventKind::GateDown,
                        (true, "clearing") => EventKind::GateUp,
                        _ => continue,
                    };
                    events.push(Event {
                        kind,
                        owner: state.owner,
                        place,
                        effort: 1.0,
                    });
                }
            }
        }
        // The nearest twelve lasting sounds; the nearest four one-shots.
        sources.sort_by(|a, b| a.place.distance_ft().total_cmp(&b.place.distance_ft()));
        sources.truncate(scene::MAX_SOURCES);
        events.sort_by(|a, b| a.place.distance_ft().total_cmp(&b.place.distance_ft()));
        events.truncate(scene::MAX_EVENTS_PER_STEP);
        self.scene.sources = sources;
        self.scene.events.extend(events);
        // Bound the queue if the audio side never takes it (no sound
        // device): the oldest go.
        let excess = self.scene.events.len().saturating_sub(64);
        self.scene.events.drain(..excess);
        let crossing_of = |t: &Train| {
            self.crossings
                .iter()
                .find(|c| c.train == Some(t.id))
                .map(|c| c.owner)
        };
        let facts: Vec<_> = self
            .trains
            .iter()
            .filter(|t| t.distance_ft(pos) <= HEARING_FT)
            .filter_map(|t| t.facts(crossing_of(t)))
            .collect();
        self.scene.trains = facts;
    }

    /// The states for the agent server.
    pub fn status(&self, position_mi: f64) -> RailStatus {
        let signal = self
            .approach_crossing
            .and_then(|i| self.crossings.get(i))
            .map(|c| c.signal.name())
            .unwrap_or("idle");
        let activation = self
            .approach_crossing
            .and_then(|i| self.crossings.get(i))
            .map_or("idle", |c| c.activation.name());
        RailStatus {
            activation,
            approach: self.approach.name(),
            crossing_signal: signal,
            crossing_id: self
                .approach_crossing
                .map(|i| self.rail.crossings[i].id.clone()),
            trains: self
                .trains
                .iter()
                .map(|t| TrainStatus {
                    id: t.id,
                    consist: train::row(t.consist).name,
                    phase: t.phase.name(),
                    speed_mph: t.speed_mph,
                    length_ft: t.length_ft,
                    distance_ft: t.distance_ft(position_mi),
                })
                .collect(),
            next_record: self.next_record(position_mi),
            sources: self.scene.sources.len(),
            last_draw: if self.last_draw.is_empty() {
                "none"
            } else {
                self.last_draw
            },
        }
    }

    /// The nearest railway record ahead: kind, route mile and id.
    pub fn next_record(&self, position_mi: f64) -> Option<NextRecord> {
        let mut best: Option<NextRecord> = None;
        let mut offer = |kind: &'static str, at: f64, id: &str| {
            if at >= position_mi && best.as_ref().is_none_or(|b| at < b.at_mi) {
                best = Some(NextRecord {
                    kind,
                    at_mi: at,
                    id: id.to_string(),
                });
            }
        };
        for c in &self.rail.crossings {
            offer("crossing", c.at_mi, &c.id);
        }
        for s in &self.rail.separations {
            offer(
                if s.rail_over {
                    "rail_over"
                } else {
                    "rail_under"
                },
                s.at_mi,
                &s.id,
            );
        }
        for b in &self.rail.beside {
            let at = if position_mi > b.from_mi && position_mi < b.to_mi {
                position_mi
            } else {
                b.from_mi
            };
            offer("beside", at, &b.line.segment);
        }
        best
    }

    /// The consist a scenario names.
    pub fn consist_named(name: &str) -> Consist {
        train::CONSISTS
            .iter()
            .find(|r| r.name == name)
            .map(|r| r.consist)
            .unwrap_or(Consist::Mixed)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NextRecord {
    pub kind: &'static str,
    pub at_mi: f64,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TrainStatus {
    pub id: u32,
    pub consist: &'static str,
    pub phase: &'static str,
    pub speed_mph: f64,
    pub length_ft: f64,
    pub distance_ft: f64,
}

/// What the agent server's `status` reports.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RailStatus {
    /// Whether the truck was told to stop for the crossing's activation or
    /// caught on the rails by it.
    pub activation: &'static str,
    pub approach: &'static str,
    pub crossing_signal: &'static str,
    pub crossing_id: Option<String>,
    pub trains: Vec<TrainStatus>,
    pub next_record: Option<NextRecord>,
    pub sources: usize,
    /// How the last crossing draw came out, and why.
    pub last_draw: &'static str,
}
