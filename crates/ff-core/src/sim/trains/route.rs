//! The railways on a trip's route, in route miles, resolved for the trip's
//! direction.
//!
//! Three kinds of record, and only the first can stop the truck:
//!
//! * [`RouteCrossing`]: the trip's own road crosses the track at grade.
//! * [`RouteSeparation`]: the track passes over or under the road.
//! * [`RouteBeside`]: the track runs beside the road.
//!
//! A record exists only where the map layer attached one. The layer attaches
//! a crossing only when its source says at grade, names the leg's own road,
//! and the two lines cross (`docs/train-activity-design.md`, "Matching a
//! railway to a road"). Nothing in this module guesses.

/// Which trains a line carries. Lines whose traffic is uncertain or out of
/// use are not attached to a leg, so they have no value here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Traffic {
    #[default]
    Freight,
    /// Freight, and passenger service the source confirms.
    Shared,
    PassengerOnly,
}

/// What warns a driver at a crossing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Warning {
    /// Gates, with lights and a bell.
    Gates,
    /// Flashing lights and a bell, no gates.
    Lights,
    /// Crossbucks or a stop sign only: nothing sounds until the train does.
    #[default]
    Passive,
}

/// Whether a train sounds its horn for a public crossing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Horn {
    Sounded,
    /// A quiet zone or whistle ban: no routine horn.
    QuietZone,
    /// The source is silent. Treated as no horn.
    #[default]
    Unknown,
}

/// How a value got into the map: the provenance rule in `CLAUDE.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    /// The source states it.
    Read,
    /// Worked out from a source value.
    Derived,
    /// A labelled default, because the source is silent.
    #[default]
    Assumed,
}

/// The facts about one railway line where it meets or runs beside the road.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LineFacts {
    /// The export's segment id.
    pub segment: String,
    pub traffic: Traffic,
    /// Running tracks.
    pub tracks: u8,
    /// Through trains in daylight and at night, per day.
    pub trains_day: f64,
    pub trains_night: f64,
    pub trains_kind: Kind,
    /// Timetable speed.
    pub speed_mph: f64,
    pub speed_kind: Kind,
    /// Reporting mark or company name; empty when the source has none.
    pub operator: String,
    /// Passenger trains a day, read from FRA's crossing inventory. `None`
    /// when no source gives a figure, and then the line draws no passenger
    /// train whatever its traffic word says (owner rule: passenger trains
    /// only where service is confirmed). Carried beside the line string,
    /// from `LegRail::passenger`, never written into it.
    pub passenger_per_day: Option<f64>,
}

/// A grade crossing on the trip's own road.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RouteCrossing {
    pub at_mi: f64,
    /// The export's crossing id (`fra:813785H`).
    pub id: String,
    pub warning: Warning,
    pub horn: Horn,
    pub line: LineFacts,
    /// The angle of the track to the road in degrees, 90 for square. A
    /// train's bearing from the cab follows from it.
    pub angle_deg: f64,
}

/// The track passes over or under the road. Never blocks.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RouteSeparation {
    pub at_mi: f64,
    pub id: String,
    /// `true` when the track is on a bridge over the road.
    pub rail_over: bool,
    pub line: LineFacts,
    pub angle_deg: f64,
}

/// A public crossing on the track beside the road. A side road, never the
/// trip's own: the train sounds for it and the truck is not stopped.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SideCrossing {
    /// The route mile level with the crossing.
    pub at_mi: f64,
    pub warning: Warning,
    pub horn: Horn,
}

/// The track runs beside the road.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RouteBeside {
    pub from_mi: f64,
    pub to_mi: f64,
    /// `true` when the track is on the driver's left for this trip.
    pub left: bool,
    /// The track's distance from the road, the median over the stretch.
    pub offset_ft: f64,
    pub line: LineFacts,
    pub side_crossings: Vec<SideCrossing>,
}

/// Every railway record on a trip's route, each list in route-mile order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RouteRail {
    pub crossings: Vec<RouteCrossing>,
    pub separations: Vec<RouteSeparation>,
    pub beside: Vec<RouteBeside>,
}

impl RouteRail {
    /// A route with no railway on it, which is every route until the map
    /// layer lands.
    pub fn is_empty(&self) -> bool {
        self.crossings.is_empty() && self.separations.is_empty() && self.beside.is_empty()
    }
}
