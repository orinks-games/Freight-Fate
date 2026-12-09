//! Roads, border ports, river crossings and stops that close for a season.
//!
//! Every dated rule in the game reads the date the player hears
//! (`sim::season::calendar_date` and `day_of_year` over the calendar
//! clock). This module holds the one window type those rules share
//! ([`SeasonWindow`], also used by the Alaska spring weight limits) and the
//! season of a road, port, crossing or stop as one explicit state machine,
//! [`SeasonState`], moved only by [`SeasonState::next`].
//!
//! | from          | event                            | to            |
//! |---------------|----------------------------------|---------------|
//! | `Open`        | `Day` reaches the closing date   | `Closed`      |
//! | `Closed`      | `Day` reaches the opening date   | `Open`        |
//! | `Ferry`       | `Day` reaches freeze-up          | `FreezeUp`    |
//! | `FreezeUp`    | `Day` reaches the ice opening    | `IceCrossing` |
//! | `IceCrossing` | `Day` reaches break-up           | `BreakUp`     |
//! | `BreakUp`     | `Day` reaches the ferry opening  | `Ferry`       |
//! | any           | `Placed` on a day                | the phase that holds that day |
//!
//! A road, a port or a stop is a two-phase record (`Open`, `Closed`); a
//! river crossing is the four-phase cycle. Nothing crosses a river at
//! freeze-up or break-up. A record lists its phases as dated edges, and the
//! loader refuses a record whose edges do not follow the table, so the
//! table is the only way a phase moves.
//!
//! Dates are fixed month/day edges at midnight on the place's calendar:
//! each agency's published average where one exists, otherwise the mean of
//! the dated releases, labelled `derived` with the years. Real dates move
//! each year; the game keeps one window, as the spring weight table does.
//! The design note is `docs/seasonal-roads-design.md`.

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::sim::season::day_of_year;

/// A month and day, on the career's fixed 365-day year.
pub type MonthDay = (u32, u32);

/// The day of the year (1..=365) a month and day falls on, on the fixed
/// year the career calendar uses. None for a day that year lacks.
pub fn month_day_ordinal((month, day): MonthDay) -> Option<f64> {
    NaiveDate::from_ymd_opt(2001, month, day).map(|date| f64::from(date.ordinal()))
}

/// A half-open window of the year, `[from, to)`, with both edges at
/// `edge_hour` local. It may wrap the year end (`from` after `to`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeasonWindow {
    pub from: MonthDay,
    pub to: MonthDay,
}

impl SeasonWindow {
    /// Whether the window holds this point on the calendar clock, with its
    /// edges at `edge_hour` on their days.
    pub fn contains(&self, calendar_hours: f64, edge_hour: f64) -> bool {
        let (Some(from), Some(to)) = (month_day_ordinal(self.from), month_day_ordinal(self.to))
        else {
            return false;
        };
        let now = day_of_year(calendar_hours) + 1e-9;
        let from = from + edge_hour / 24.0;
        let to = to + edge_hour / 24.0;
        if from <= to {
            now >= from && now < to
        } else {
            now >= from || now < to
        }
    }
}

/// Where a season stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeasonState {
    /// A road, port or stop in its open months.
    Open,
    /// A road, port or stop in its closed months.
    Closed,
    /// A river crossed by ferry.
    Ferry,
    /// The ferry is out and the ice is not yet built: nothing crosses.
    FreezeUp,
    /// A river crossed on the ice.
    IceCrossing,
    /// The ice is closed and the ferry not yet in: nothing crosses.
    BreakUp,
}

/// What moves a season.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SeasonEvent {
    /// The calendar clock moved on to this point (calendar hours): a phase
    /// whose edge it reached moves along the table.
    Day(f64),
    /// A save loaded, a scenario set a date, a trip began: the record is
    /// placed straight on the phase that holds the day.
    Placed(f64),
}

impl SeasonState {
    /// The phase this one turns into at its closing edge: the table.
    pub fn successor(self) -> Self {
        match self {
            SeasonState::Open => SeasonState::Closed,
            SeasonState::Closed => SeasonState::Open,
            SeasonState::Ferry => SeasonState::FreezeUp,
            SeasonState::FreezeUp => SeasonState::IceCrossing,
            SeasonState::IceCrossing => SeasonState::BreakUp,
            SeasonState::BreakUp => SeasonState::Ferry,
        }
    }

    /// Whether a truck gets through in this phase.
    pub fn passable(self) -> bool {
        matches!(
            self,
            SeasonState::Open | SeasonState::Ferry | SeasonState::IceCrossing
        )
    }

    /// The one place a season moves. `Day` walks the table edge by edge
    /// (several edges when the clock jumped over them); `Placed` reads the
    /// phase off the record.
    pub fn next(self, record: &SeasonRecord, event: SeasonEvent) -> Self {
        match event {
            SeasonEvent::Placed(hours) => record.phase_on(hours),
            SeasonEvent::Day(hours) => {
                let due = record.phase_on(hours);
                let mut state = self;
                // At most one lap of the table: a clock that jumped a whole
                // season lands on the phase that holds the day.
                for _ in 0..record.edges.len() {
                    if state == due {
                        break;
                    }
                    state = state.successor();
                }
                if state == due {
                    state
                } else {
                    due
                }
            }
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            SeasonState::Open => "open",
            SeasonState::Closed => "closed",
            SeasonState::Ferry => "ferry",
            SeasonState::FreezeUp => "freeze_up",
            SeasonState::IceCrossing => "ice_crossing",
            SeasonState::BreakUp => "break_up",
        }
    }
}

/// Days a seasonal road, port or crossing on a load's route must stay
/// passable past the load's arrival, so a driver who delivers past one is
/// not shut in by a closing two days later. ASSUMED: no agency publishes
/// such a figure; the director's ruling of 2026-12-09.
pub const SEASONAL_MARGIN_DAYS: f64 = 7.0;

/// The calendar span dispatch checks a route's seasons over: the drive at
/// 50 mph for 11 hours in every 24 (the hours-of-service driving day),
/// a day to load, and [`SEASONAL_MARGIN_DAYS`]. DERIVED from the leg miles
/// and the 11-hour rule; a planning bound, not the load's deadline.
pub fn seasonal_span_hours(miles: f64) -> f64 {
    seasonal_drive_hours(miles) + SEASONAL_MARGIN_DAYS * 24.0
}

/// [`seasonal_span_hours`] without the margin: the span an empty move is
/// checked over, since nothing waits for it at the far end.
pub fn seasonal_drive_hours(miles: f64) -> f64 {
    let drive_days = miles.max(0.0) / 50.0 / 11.0;
    (drive_days + 1.0) * 24.0
}

/// What kind of value a record holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SeasonValueKind {
    Read,
    Derived,
    Assumed,
}

/// One edge of a season: on this month and day (`"MM-DD"`), at midnight,
/// the record turns into `to`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeasonEdge {
    pub on: String,
    pub to: SeasonState,
}

impl SeasonEdge {
    pub fn month_day(&self) -> Option<MonthDay> {
        let (m, d) = self.on.split_once('-')?;
        let md = (m.parse().ok()?, d.parse().ok()?);
        month_day_ordinal(md).map(|_| md)
    }
}

/// A season: its dated edges, in calendar order, and where they came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeasonRecord {
    pub edges: Vec<SeasonEdge>,
    pub source: String,
    pub kind: SeasonValueKind,
    /// The years a derived date averages ("2023-2026"); empty when read.
    #[serde(default)]
    pub years: String,
}

impl SeasonRecord {
    /// The phase that holds this point on the calendar clock: the last edge
    /// at or before it, wrapping to the year's last edge before the first.
    pub fn phase_on(&self, calendar_hours: f64) -> SeasonState {
        let now = day_of_year(calendar_hours) + 1e-9;
        let mut last = None;
        for edge in &self.edges {
            let Some(day) = edge.month_day().and_then(month_day_ordinal) else {
                continue;
            };
            if day <= now {
                last = Some(edge.to);
            }
        }
        last.or_else(|| self.edges.last().map(|edge| edge.to))
            .unwrap_or(SeasonState::Open)
    }

    /// Whether a truck gets through on this day.
    pub fn passable_on(&self, calendar_hours: f64) -> bool {
        self.phase_on(calendar_hours).passable()
    }

    /// Every rule the loader enforces, naming `context` in the error.
    pub fn check(&self, context: &str) -> Result<(), String> {
        if self.source.trim().is_empty() {
            return Err(format!("{context}: a season needs a source"));
        }
        if self.kind == SeasonValueKind::Derived && self.years.trim().is_empty() {
            return Err(format!("{context}: a derived season names its years"));
        }
        if self.edges.is_empty() {
            return Err(format!("{context}: a season needs an edge"));
        }
        if self.edges.len() == 1 && !self.edges[0].to.passable() {
            return Err(format!("{context}: a season closed all year is no road"));
        }
        let mut previous_day = 0.0;
        for edge in &self.edges {
            let Some(day) = edge.month_day().and_then(month_day_ordinal) else {
                return Err(format!("{context}: bad date {:?}", edge.on));
            };
            if day <= previous_day {
                return Err(format!("{context}: edges out of calendar order"));
            }
            previous_day = day;
        }
        // Each edge leads to the next by the table, and the last back to
        // the first, so a lap of the year follows the table exactly. One
        // edge is a phase that holds all year (a ferry with no ice season).
        if self.edges.len() == 1 {
            return Ok(());
        }
        for (i, edge) in self.edges.iter().enumerate() {
            let next = &self.edges[(i + 1) % self.edges.len()];
            if edge.to.successor() != next.to {
                return Err(format!(
                    "{context}: {} is followed by {}, not by {}",
                    edge.to.as_str(),
                    next.to.as_str(),
                    edge.to.successor().as_str()
                ));
            }
        }
        Ok(())
    }
}

/// Daily opening hours on a place's own clock (`"HH:MM"`), as the place
/// publishes them. `zone` is the game clock they are judged on
/// (`sim::timezones::zone_by_key`). The game keeps fixed standard offsets,
/// so hours published in summer time are judged an hour off the real one;
/// the record's source says so.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyHours {
    pub opens: String,
    pub closes: String,
    pub zone: String,
    pub source: String,
    pub kind: SeasonValueKind,
}

impl DailyHours {
    pub fn check(&self, context: &str) -> Result<(), String> {
        if self.span().is_none() {
            return Err(format!(
                "{context}: bad hours {}-{}",
                self.opens, self.closes
            ));
        }
        if crate::sim::timezones::zone_by_key(&self.zone).is_none() {
            return Err(format!("{context}: unknown clock {:?}", self.zone));
        }
        if self.source.trim().is_empty() {
            return Err(format!("{context}: hours need a source"));
        }
        Ok(())
    }

    pub fn time_zone(&self) -> crate::sim::timezones::TimeZone {
        crate::sim::timezones::zone_by_key(&self.zone).unwrap_or(crate::sim::timezones::EASTERN)
    }

    /// The opening time as spoken ("8 AM", "9:15 AM").
    pub fn opens_spoken(&self) -> String {
        let Some((opens, _)) = self.span() else {
            return self.opens.clone();
        };
        let (h, m) = (opens / 60 % 24, opens % 60);
        let (h12, ampm) = match h {
            0 => (12, "AM"),
            1..=11 => (h, "AM"),
            12 => (12, "PM"),
            _ => (h - 12, "PM"),
        };
        if m == 0 {
            format!("{h12} {ampm}")
        } else {
            format!("{h12}:{m:02} {ampm}")
        }
    }

    fn minutes(text: &str) -> Option<u32> {
        let (h, m) = text.split_once(':')?;
        let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
        (h <= 24 && m < 60).then_some(h * 60 + m)
    }

    /// Opening and closing minute of the day. A closing time past midnight
    /// ("00:45") is read as the next day's.
    pub fn span(&self) -> Option<(u32, u32)> {
        let opens = Self::minutes(&self.opens)?;
        let mut closes = Self::minutes(&self.closes)?;
        if closes <= opens {
            closes += 24 * 60;
        }
        Some((opens, closes))
    }

    /// Minutes from `minute_of_day` until it opens; 0 when open now.
    pub fn wait_minutes(&self, minute_of_day: u32) -> u32 {
        let Some((opens, closes)) = self.span() else {
            return 0;
        };
        let now = minute_of_day % (24 * 60);
        let open = |t: u32| t >= opens && t < closes;
        if open(now) || open(now + 24 * 60) {
            return 0;
        }
        if now < opens {
            opens - now
        } else {
            24 * 60 - now + opens
        }
    }
}

/// A border port on a leg that keeps a season and daily hours.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortSeason {
    /// The port's spoken name in the direction of travel, keyed by the
    /// country the truck is entering ("CA", "US").
    pub names: std::collections::BTreeMap<String, String>,
    pub season: SeasonRecord,
    /// Each booth's daily hours, keyed like `names`: only the booth the
    /// truck stops at is judged, on its own country's game clock.
    #[serde(default)]
    pub hours: std::collections::BTreeMap<String, DailyHours>,
}

/// A river the road crosses by ferry or on the ice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RiverCrossingSeason {
    /// The river ("Peel River"), named on the ice as any river is.
    pub river: String,
    /// The ferry's name as "Boarding the {name} ferry." says it
    /// ("Peel River", "Tadoussac").
    pub name: String,
    /// Where the landing is, in the leg's own miles from `a`.
    pub at_mi: f64,
    /// The far bank, in the leg's own miles from `a`, where the leg's line
    /// crosses the water (the router rode the ferry's way). The truck is
    /// set down there and the water between is never driven. None when the
    /// line has no water span: the truck goes on from `at_mi`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub far_mi: Option<f64>,
    /// The time on the ferry, loading to landing.
    pub crossing_minutes: u32,
    pub crossing_source: String,
    /// The ferry's daily hours; None for a ferry that runs round the clock.
    pub ferry_hours: Option<DailyHours>,
    /// Ferry, freeze-up, ice crossing and break-up; or one `ferry` edge
    /// for a crossing that is a ferry all year.
    pub season: SeasonRecord,
}

impl RiverCrossingSeason {
    /// The phase on a day, for a trip that keeps its road: a crossing
    /// closed today but open on the day the load was dispatched is crossed
    /// as it was then, and one closed both days is crossed by ferry.
    pub fn phase_for_trip(&self, today_h: f64, dispatched_h: Option<f64>) -> SeasonState {
        let today = self.season.phase_on(today_h);
        if today.passable() {
            return today;
        }
        match dispatched_h.map(|h| self.season.phase_on(h)) {
            Some(then) if then.passable() => then,
            _ => SeasonState::Ferry,
        }
    }
}

/// A leg's seasonal rules: the road itself, a port on it, the rivers it
/// crosses. Eager on the leg, like its crossings, so the route search can
/// wall a closed leg without parsing the corridor.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct LegSeason {
    #[serde(default)]
    pub road: Option<SeasonRecord>,
    #[serde(default)]
    pub port: Option<PortSeason>,
    #[serde(default)]
    pub rivers: Vec<RiverCrossingSeason>,
}

impl LegSeason {
    pub fn is_empty(&self) -> bool {
        self.road.is_none() && self.port.is_none() && self.rivers.is_empty()
    }

    /// Whether a truck gets through on this day: the road open, the port
    /// open, and every river crossable.
    pub fn passable_on(&self, calendar_hours: f64) -> bool {
        self.road
            .as_ref()
            .is_none_or(|road| road.passable_on(calendar_hours))
            && self
                .port
                .as_ref()
                .is_none_or(|port| port.season.passable_on(calendar_hours))
            && self
                .rivers
                .iter()
                .all(|river| river.season.passable_on(calendar_hours))
    }

    /// Whether it stays passable on every day from `from_hours` through
    /// `to_hours` (both on the calendar clock).
    pub fn passable_through(&self, from_hours: f64, to_hours: f64) -> bool {
        if self.is_empty() {
            return true;
        }
        let mut hours = from_hours;
        while hours < to_hours {
            if !self.passable_on(hours) {
                return false;
            }
            hours += 24.0;
        }
        self.passable_on(to_hours)
    }

    pub fn check(&self, context: &str, leg_miles: f64) -> Result<(), String> {
        if let Some(road) = &self.road {
            road.check(&format!("{context} road season"))?;
            if road
                .edges
                .iter()
                .any(|e| !matches!(e.to, SeasonState::Open | SeasonState::Closed))
            {
                return Err(format!("{context}: a road season is open or closed"));
            }
        }
        if let Some(port) = &self.port {
            port.season.check(&format!("{context} port season"))?;
            if port.names.is_empty() {
                return Err(format!("{context}: a seasonal port needs its names"));
            }
            for (country, hours) in &port.hours {
                hours.check(&format!("{context} port hours {country}"))?;
            }
            if port
                .season
                .edges
                .iter()
                .any(|e| !matches!(e.to, SeasonState::Open | SeasonState::Closed))
            {
                return Err(format!("{context}: a port season is open or closed"));
            }
        }
        for river in &self.rivers {
            let here = format!("{context} {}", river.river);
            river.season.check(&here)?;
            let one_ferry =
                river.season.edges.len() == 1 && river.season.edges[0].to == SeasonState::Ferry;
            let cycle = river.season.edges.len() == 4
                && river
                    .season
                    .edges
                    .iter()
                    .all(|e| !matches!(e.to, SeasonState::Open | SeasonState::Closed));
            if !(one_ferry || cycle) {
                return Err(format!(
                    "{here}: a river crossing is a ferry all year or the four phases"
                ));
            }
            if let Some(hours) = &river.ferry_hours {
                hours.check(&format!("{here} ferry hours"))?;
            }
            if river.name.trim().is_empty() {
                return Err(format!("{here}: the ferry needs a name"));
            }
            if !(0.0..=leg_miles).contains(&river.at_mi) {
                return Err(format!("{here}: the landing is off the leg"));
            }
            if let Some(far) = river.far_mi {
                if !(far > river.at_mi && far <= leg_miles) {
                    return Err(format!(
                        "{here}: the far bank must lie past the landing, on the leg"
                    ));
                }
            }
            if river.crossing_source.trim().is_empty() {
                return Err(format!("{here}: the crossing time needs a source"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "road_season/tests.rs"]
mod tests;
