//! What the sound side is told: every train sound within hearing, where it
//! is from the cab, and which train or crossing makes it.
//!
//! This file is a contract between two teams. The simulation fills a
//! [`SoundScene`]. The audio side reads it and owns everything after that:
//! which file plays, its level, its direction, its pitch. The written
//! contract is `docs/train-sound-handoff.md`. A change here is a change to
//! that document and raises [`INTERFACE_VERSION`].
//!
//! The scene carries facts, never levels or pans, so the same scene can be
//! asserted in a test and rendered on any output.
//!
//! Positions are feet from the driver's head in the truck's own frame:
//! `ahead_ft` along the direction of travel, `right_ft` to the driver's
//! right, `up_ft` above the driver's head.

use serde::{Deserialize, Serialize};

use super::route::Warning;

/// Raised whenever a field or a meaning in this file changes.
pub const INTERFACE_VERSION: u32 = 1;

/// The most continuous sources one scene holds. The simulation drops the
/// farthest first.
pub const MAX_SOURCES: usize = 12;

/// The most one-shots the simulation adds in one step.
pub const MAX_EVENTS_PER_STEP: usize = 4;

/// A sound that lasts. It sounds for as long as it is in the scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum SourceKind {
    /// The locomotive's engine, at the head of the train.
    Engine,
    /// The horn, at the head of the train. Present for one blast at a time
    /// and absent in the gaps, so its release plays when it leaves.
    Horn,
    /// The locomotive's bell.
    LocoBell,
    /// The cars rolling: the point of the train nearest the cab.
    Cars,
    /// The crossing's own bell.
    CrossingBell,
}

impl SourceKind {
    /// How far away the simulation still lists this sound, in feet. Assumed
    /// values, set here once. The audio side may fade a source out sooner.
    pub fn hearing_ft(self) -> f64 {
        match self {
            SourceKind::Horn => 7920.0,
            SourceKind::Engine => 3960.0,
            SourceKind::Cars => 2640.0,
            SourceKind::LocoBell => 1320.0,
            SourceKind::CrossingBell => 1000.0,
        }
    }
}

/// A sound that happens once. It is listed once, when it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum EventKind {
    /// One axle group of the train crossing a joint or the road.
    Clack,
    /// The gate arm starts down.
    GateDown,
    /// The gate arm starts up.
    GateUp,
    /// One axle group of the player's own truck crossing the rails.
    TireRail,
}

/// What stands between a source and the cab. The cab window and the
/// listening view are the audio side's own business and are not repeated
/// here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum Cover {
    #[default]
    Open,
    /// A town stretch: a fixed extra loss, assumed, because buildings are
    /// not in the map.
    Town,
    /// The train is under the road.
    Below,
    /// The train is in a tunnel. The simulation does not list it; the value
    /// exists so a test can say why.
    Tunnel,
}

/// Where a sound is, and how fast it and the cab close.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Place {
    pub ahead_ft: f64,
    pub right_ft: f64,
    pub up_ft: f64,
    /// Positive while the source and the cab close on each other. The
    /// Doppler input.
    pub closing_mph: f64,
    pub cover: Cover,
    /// The track is on a bridge over the road here.
    pub on_bridge: bool,
}

impl Place {
    /// Straight-line distance from the driver's head, in feet.
    pub fn distance_ft(&self) -> f64 {
        (self.ahead_ft * self.ahead_ft + self.right_ft * self.right_ft + self.up_ft * self.up_ft)
            .sqrt()
    }
}

/// One lasting sound and where it is.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub kind: SourceKind,
    /// The train or crossing that makes it: an `owner` in
    /// [`SoundScene::trains`] or [`SoundScene::crossings`]. One owner has at
    /// most one source of each kind, so `(owner, kind)` names a voice from
    /// step to step.
    pub owner: u32,
    pub place: Place,
    /// The source's own effort from 0 to 1. `Engine`: 0 is idle and 1 is
    /// full power. `Cars`: speed as a share of 70 mph. Every other kind: 1.
    pub effort: f64,
    /// The cars are a line of sound and fall off half as fast as a point.
    pub line_source: bool,
}

/// One one-shot and where it starts.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub kind: EventKind,
    /// The train (`Clack`) or the crossing (the other kinds).
    pub owner: u32,
    pub place: Place,
    /// `Clack`: the train's speed as a share of 70 mph. `TireRail`: the
    /// truck's speed as a share of 70 mph. The gates: 1.
    pub effort: f64,
}

/// Freight or passenger. Chooses the rolling sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Service {
    #[default]
    Freight,
    Passenger,
}

/// The horn the lead locomotive carries. The simulation picks it from the
/// line's country and kind, and the pick is an assumption: no source says
/// which horn a given train has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum HornModel {
    /// Five-chime: road freight and passenger power in the United States.
    #[default]
    NathanK5la,
    /// Three-chime: power in Canada.
    NathanK3la,
    /// Older three-chime: branch and short-line power.
    LeslieS3l,
    /// Older five-chime: branch and short-line power.
    LeslieS5t,
    /// Older single-note horn: branch and short-line power.
    WabcoE2,
}

/// Where a train is in its pass. `Scheduled` and `Gone` trains are not in
/// the scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrainPhase {
    /// The head has not reached the crossing, or the point beside the cab.
    Approaching,
    /// The train is on the crossing, or beside the cab.
    Passing,
    /// The tail has cleared.
    Departing,
}

/// What the audio side needs to know about one train to choose its sounds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TrainFacts {
    /// Unique in a trip, shared with crossings, never used twice.
    pub owner: u32,
    pub service: Service,
    pub horn: HornModel,
    pub locomotives: u8,
    pub cars: u16,
    pub length_ft: f64,
    /// The train's own speed along the track.
    pub speed_mph: f64,
    pub phase: TrainPhase,
    /// The crossing it is running at, when that crossing is in the scene.
    pub crossing: Option<u32>,
}

/// The rolling loop a train's speed calls for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CarsBand {
    /// Under 27.5 mph.
    Slow,
    /// From 27.5 to under 47.5 mph.
    Mid,
    /// 47.5 mph and over.
    Fast,
}

impl CarsBand {
    /// The band edges sit halfway between the ranges the three loops are
    /// recorded for (15 to 25, 30 to 45 and 50 to 70 mph).
    pub fn for_speed(speed_mph: f64) -> Self {
        if speed_mph < 27.5 {
            CarsBand::Slow
        } else if speed_mph < 47.5 {
            CarsBand::Mid
        } else {
            CarsBand::Fast
        }
    }
}

impl TrainFacts {
    pub fn cars_band(&self) -> CarsBand {
        CarsBand::for_speed(self.speed_mph)
    }
}

/// The bell a crossing has. Assumed from its warning devices, because no
/// source says: gates get the electronic bell, lights alone the mechanical.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BellKind {
    #[default]
    Electronic,
    Mechanical,
}

/// The crossing signal's state. An idle crossing is not in the scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SignalState {
    /// Lights and bell on, gates coming down, the train not yet there.
    Warning,
    /// The train is on the crossing.
    Occupied,
    /// The train has gone and the gates are going up.
    Clearing,
}

/// What the audio side needs to know about one crossing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CrossingFacts {
    /// Unique in a trip, shared with trains, never used twice.
    pub owner: u32,
    pub warning: Warning,
    pub bell: BellKind,
    pub signal: SignalState,
    /// True where the trip's own road crosses the track. False for a side
    /// road's crossing beside the route.
    pub on_route: bool,
}

/// Every train sound within hearing. Empty on most roads.
///
/// `sources`, `trains` and `crossings` describe now: the simulation
/// replaces them each step. `events` collects one-shots until the audio
/// side takes them with [`SoundScene::take_events`], so none is lost when
/// the simulation steps more than once between two audio updates.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SoundScene {
    pub sources: Vec<Source>,
    pub events: Vec<Event>,
    pub trains: Vec<TrainFacts>,
    pub crossings: Vec<CrossingFacts>,
}

impl SoundScene {
    /// Nothing sounds and nothing is waiting to.
    pub fn is_empty(&self) -> bool {
        self.sources.is_empty() && self.events.is_empty()
    }

    /// The one-shots that started since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    pub fn train(&self, owner: u32) -> Option<&TrainFacts> {
        self.trains.iter().find(|train| train.owner == owner)
    }

    pub fn crossing(&self, owner: u32) -> Option<&CrossingFacts> {
        self.crossings
            .iter()
            .find(|crossing| crossing.owner == owner)
    }
}
