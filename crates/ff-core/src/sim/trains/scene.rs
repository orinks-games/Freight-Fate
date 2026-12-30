//! What the sound side is told each frame: every train sound within
//! hearing, and where it is from the cab.
//!
//! The simulation fills a [`SoundScene`]; the game's audio places each
//! [`Source`] (level by distance, direction by bearing, pitch by closing
//! speed). The scene carries facts, never levels or pans, so the same scene
//! can be asserted in a test and rendered on any output.
//!
//! Positions are feet from the driver's head in the truck's own frame:
//! `ahead_ft` along the direction of travel, `right_ft` to the driver's
//! right, `up_ft` above the road.

/// The sounds a train or a crossing makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceKind {
    /// The locomotive's engine, at the head of the train.
    Engine,
    /// The horn, at the head of the train.
    Horn,
    /// The locomotive's bell.
    LocoBell,
    /// The cars rolling: the point of the train nearest the cab.
    Cars,
    /// One axle group crossing a joint or the crossing itself.
    Clack,
    /// The crossing's own bell.
    CrossingBell,
    GateDown,
    GateUp,
    /// The truck's own tires crossing the rails.
    TireRail,
}

/// What stands between a source and the cab. The window is the audio
/// side's own business and is not repeated here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Cover {
    #[default]
    Open,
    /// A town stretch: a fixed extra loss, assumed, because buildings are
    /// not in the map.
    Town,
    /// The train is under the road.
    Below,
    /// The train is in a tunnel: not heard.
    Tunnel,
}

/// One sound and where it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Source {
    pub kind: SourceKind,
    /// Stable for as long as the thing exists (one train, one crossing), so
    /// the audio side keeps one voice on it from frame to frame.
    pub owner: u32,
    pub ahead_ft: f64,
    pub right_ft: f64,
    pub up_ft: f64,
    /// Positive while the source and the cab close on each other.
    pub closing_mph: f64,
    /// The source's own effort from 0 to 1: the engine's load, the cars'
    /// speed as a share of 70 mph. Loops and one-shots that have none use 1.
    pub effort: f64,
    pub cover: Cover,
    /// The cars are a line of sound and fall off half as fast as a point.
    pub line_source: bool,
    /// One-shots (`Clack`, `GateDown`, `GateUp`, `TireRail`) are listed for
    /// the one frame they start in.
    pub one_shot: bool,
}

/// Every train sound within hearing this frame. Empty on most roads.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SoundScene {
    pub sources: Vec<Source>,
}
