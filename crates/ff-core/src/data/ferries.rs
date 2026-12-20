//! Ferry timetables and fares (`ferries.json`).
//!
//! Sourced the way the Whittier tunnel's hours are (`TunnelData`): every
//! record carries its source URL, the day it was read, and whether the value
//! is read (the operator states it), derived (worked out from a named input)
//! or assumed (a fallback because the operator is silent). The file is
//! checked when it loads, so a broken timetable stops the world loading
//! instead of stranding a driver at the dock.
//!
//! The file holds several operators, each with its own ports, currency,
//! limits, freight rule and routes; on load they become one list of ports
//! and one of routes, each knowing its operator ([`FerryData::operator_of`]).
//!
//! Sailings are kept as the operator publishes them, on the 2026 calendar: a
//! season is a date range and a weekly (or every-other-week) pattern of
//! departures on named weekdays, or a calendar of named day patterns. They are met on the calendar the player
//! hears (a [`CalendarDay`]): a week of that calendar is read as the
//! operator's week its Monday falls in, by month and day, and a day of it as
//! the same weekday of that week, the weekday the game names it. In a live 2026 calendar that is the operator's
//! timetable exactly; on the career calendar, whose weekdays run on from
//! 2001, "sails Friday" is the day the game calls Friday. The passage itself
//! (the state machine and what boarding does to a career) is `sim::ferry`.

use std::path::Path;

use chrono::{Datelike, NaiveDate, NaiveTime, Weekday};
use once_cell::sync::OnceCell;
use serde::Deserialize;

use super::data_resources::{read_data_text, read_text_at};
use super::world_models::DataError;

#[path = "ferries_validate.rs"]
mod validate;

/// The data file, relative to the data root.
pub const FERRIES_FILE: &str = "ferries.json";

/// One day as the player hears it: its month and day (placed on 2026, the
/// year the timetable was read for) and the weekday the game names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarDay {
    /// The month and day, on 2026.
    pub date: NaiveDate,
    pub weekday: Weekday,
}

impl CalendarDay {
    /// A date on the operator's own 2026 calendar.
    pub fn on_2026(date: NaiveDate) -> Self {
        CalendarDay {
            date,
            weekday: date.weekday(),
        }
    }

    /// The operator's date this day is read as: the same weekday in the
    /// operator's week that holds this week's Monday. Where the game names
    /// the days as the operator does it is the date itself; elsewhere a
    /// week of the game is one week of the timetable, so a week never
    /// straddles two seasons and the alternate weeks stay in step.
    pub fn operator_date(&self) -> NaiveDate {
        let into_week = i64::from(self.weekday.num_days_from_monday());
        let monday = self.date - chrono::Duration::days(into_week);
        let operator_monday =
            monday - chrono::Duration::days(i64::from(monday.weekday().num_days_from_monday()));
        let date = operator_monday + chrono::Duration::days(into_week);
        // A week that runs over the year's end stays in the timetable's year,
        // moved by whole weeks so its weekdays hold.
        match date.year() {
            2025 => date + chrono::Duration::weeks(52),
            2027 => date - chrono::Duration::weeks(52),
            _ => date,
        }
    }
}

/// The longest run of 2026 days a route may go without a sailing before the
/// data has to say why.
pub const MAX_DAYS_BETWEEN_SAILINGS: i64 = 14;

/// What kind of value a record holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ValueKind {
    Read,
    Derived,
    Assumed,
}

/// Where a value came from. Flattened into every record that carries one.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Provenance {
    pub source_url: String,
    pub access_date: String,
    pub kind: ValueKind,
    /// For derived values the input and the formula; for assumed ones the
    /// reasoning. Optional for a plain reading.
    #[serde(default)]
    pub note: String,
}

impl Provenance {
    fn check(&self, context: &str) -> Result<(), DataError> {
        if !self.source_url.starts_with("https://") {
            return Err(bad(format!("{context} has no source URL")));
        }
        NaiveDate::parse_from_str(&self.access_date, "%Y-%m-%d")
            .map_err(|_| bad(format!("{context} has no valid access date")))?;
        if self.kind != ValueKind::Read && self.note.trim().is_empty() {
            return Err(bad(format!(
                "{context} is derived or assumed and does not say how"
            )));
        }
        Ok(())
    }
}

/// The file as written: the game truck's lengths, then one block per
/// operator, each with its own ports, limits and routes.
#[derive(Debug, Clone, PartialEq, Deserialize)]
struct FerryFile {
    tractor_length_ft: TractorLengths,
    loaded_length_ft: SourcedValue,
    operators: Vec<OperatorBlock>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
struct OperatorBlock {
    #[serde(flatten)]
    info: FerryOperator,
    ports: Vec<FerryPort>,
    routes: Vec<FerryRoute>,
}

/// Every operator's ports and routes in one list each, as the game asks
/// them: a port code is unique across operators, and each port and route
/// keeps the index of the operator it came from ([`FerryData::operator_of`]).
#[derive(Debug, Clone, PartialEq)]
pub struct FerryData {
    pub operators: Vec<FerryOperator>,
    pub ports: Vec<FerryPort>,
    /// The tractor's length by cab, for the fare.
    pub tractor_length_ft: TractorLengths,
    /// A tractor with a 48-foot semitrailer, end to end: the length the
    /// game books and charges any truck under a load at.
    pub loaded_length_ft: SourcedValue,
    pub routes: Vec<FerryRoute>,
}

/// One ferry operator: who it is, the currency it prices in, and what a
/// truck under a load may weigh and measure to board its ships.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct FerryOperator {
    /// The operator as spoken ("Alaska Marine Highway").
    pub operator: String,
    #[serde(flatten)]
    pub source: Provenance,
    /// The currency its fares are published in.
    pub currency: Currency,
    pub load_limits: LoadLimits,
    /// Whether a load may ride its ships when its two ends, or its ports,
    /// are not all in one country. Off unless the operator's block turns it
    /// on: whoever builds an operator's cross-border lanes checks the
    /// customs side first. Off, a lane's ends and ports are in one country.
    #[serde(default)]
    pub border_loads: bool,
    /// Which freight its ships carry, unless a route says otherwise.
    #[serde(default)]
    pub freight: FreightRule,
}

/// Which freight a ship carries under a load.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FreightRule {
    /// The road freight list (flatbed, food and refrigerated freight) where
    /// the freight would otherwise go by sea: the Alaska Marine Highway,
    /// between Alaska and the lower 48 and to the towns no road reaches.
    #[default]
    RoadList,
    /// Every freight the road takes, placarded loads excepted.
    AllButPlacarded,
}

/// What a route's ships take under a load: the longest trailer and the
/// freight rule. Read off the data ([`FerryData::route_freight`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RouteFreight {
    pub max_trailer_ft: f64,
    pub rule: FreightRule,
}

/// The currency a fare is published in. The settlement is in US dollars;
/// a Canadian fare is converted at the game's one rate
/// (`enforcement::CAD_PER_USD`), as a Canadian toll booth's price is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
pub enum Currency {
    #[default]
    #[serde(rename = "USD")]
    Usd,
    #[serde(rename = "CAD")]
    Cad,
}

impl Currency {
    /// An amount in this currency, in US dollars.
    pub fn to_usd(self, amount: f64) -> f64 {
        match self {
            Currency::Usd => amount,
            Currency::Cad => amount / crate::models::enforcement::CAD_PER_USD,
        }
    }
}

/// A ferry port on the map.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct FerryPort {
    /// The operator's port code (BEL, HNS, ...), which routes name.
    pub code: String,
    /// The map city key.
    pub city: String,
    /// The terminal's real name, spoken as where the truck is parked.
    pub terminal: String,
    #[serde(flatten)]
    pub source: Provenance,
    /// Where the terminal is, with its own source. Kept for later work;
    /// the drive parks at the port town and does not read it.
    #[serde(default)]
    pub position: Option<TerminalPosition>,
    /// The operator's index in [`FerryData::operators`], set on load.
    #[serde(skip)]
    pub operator: usize,
}

/// A terminal's position, degrees.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TerminalPosition {
    pub lat: f64,
    pub lon: f64,
    #[serde(flatten)]
    pub source: Provenance,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TractorLengths {
    pub day_cab: f64,
    pub sleeper: f64,
    #[serde(flatten)]
    pub source: Provenance,
}

/// The operator's limits for a truck under a load.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct LoadLimits {
    /// The longest trailer any of the operator's ships takes.
    pub max_trailer_ft: SourcedValue,
    /// The heaviest gross the loading ramps take.
    pub max_gross_lb: SourcedValue,
}

/// One number and where it came from.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SourcedValue {
    pub value: f64,
    #[serde(flatten)]
    pub source: Provenance,
}

/// The longest vehicle a sailing's ship takes.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct VehicleLimit {
    pub max_length_ft: f64,
    #[serde(flatten)]
    pub source: Provenance,
}

/// One direction of one crossing.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct FerryRoute {
    pub from: String,
    pub to: String,
    /// Minutes before sailing a vehicle must be checked in.
    pub check_in_minutes: u32,
    pub check_in: Provenance,
    pub fare: Fare,
    /// Weekly patterns: a season, weekdays and one departure each.
    #[serde(default)]
    pub sailings: Vec<SailingPattern>,
    /// Named day patterns, each a day's departures, for an operator that
    /// publishes its timetable as a calendar of pattern days.
    #[serde(default)]
    pub day_patterns: Vec<DayPattern>,
    /// Which day pattern sails on which dates. The first entry that holds a
    /// date decides it.
    #[serde(default)]
    pub calendar: Vec<CalendarEntry>,
    /// The freight rule where this route's differs from its operator's.
    #[serde(default)]
    pub freight: Option<FreightRule>,
    /// Dates with no sailing inside a season (a ship in overhaul).
    #[serde(default)]
    pub no_sailing: Vec<NoSailing>,
    /// Why the route may go more than two weeks without a sailing (a
    /// seasonal route). Empty means it never may.
    #[serde(default)]
    pub gap_note: String,
    /// The operator's index in [`FerryData::operators`], set on load.
    #[serde(skip)]
    pub operator: usize,
    /// The operator's currency, set on load.
    #[serde(skip)]
    pub currency: Currency,
}

/// The fare for a vehicle and its driver, in the operator's currency.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Fare {
    /// The driver's own passenger fare, added to the vehicle's. Zero when
    /// `driver_included` says the vehicle fare covers the driver.
    #[serde(default)]
    pub driver: f64,
    /// The operator's vehicle fare includes the driver.
    #[serde(default)]
    pub driver_included: bool,
    /// Vehicle fares by overall length, shortest band first. Empty for a
    /// fare published as a length rate.
    #[serde(default)]
    pub bands: Vec<FareBand>,
    /// A base price plus a price per unit of length, as the operator
    /// publishes it, in place of bands.
    #[serde(default)]
    pub length_rate: Option<LengthRate>,
    /// A percentage the operator adds to the whole fare (a fuel surcharge),
    /// with its own source.
    #[serde(default)]
    pub surcharge_percent: Option<SourcedValue>,
    /// The price of each foot past the last band; none means a longer
    /// vehicle has no fare here.
    #[serde(default)]
    pub per_foot_over: Option<f64>,
    #[serde(flatten)]
    pub source: Provenance,
}

/// A fare published as a base price plus a price per metre or per foot.
/// The game works the total out for the truck's length; the record keeps
/// the operator's own numbers and unit.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct LengthRate {
    pub base: f64,
    pub per_unit: f64,
    pub unit: LengthUnit,
    /// The longest vehicle the rate covers, in `unit`; none for no limit.
    #[serde(default)]
    pub up_to: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum LengthUnit {
    #[serde(rename = "m")]
    Metre,
    #[serde(rename = "ft")]
    Foot,
}

impl LengthUnit {
    /// A length in feet, in this unit.
    pub fn from_feet(self, feet: f64) -> f64 {
        match self {
            LengthUnit::Metre => feet * 0.3048,
            LengthUnit::Foot => feet,
        }
    }
}

impl LengthRate {
    /// The rate's price for a vehicle `length_ft` long; `None` past its
    /// longest vehicle.
    pub fn price(&self, length_ft: f64) -> Option<f64> {
        let length = self.unit.from_feet(length_ft);
        if self.up_to.is_some_and(|max| length > max + 1e-9) {
            return None;
        }
        Some(self.base + self.per_unit * length)
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct FareBand {
    pub up_to_ft: f64,
    pub amount: f64,
}

/// A season's departures: on each listed weekday from `valid_from` to
/// `valid_to`, every `every_weeks` weeks counted from `anchor`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SailingPattern {
    pub valid_from: String,
    pub valid_to: String,
    /// English weekday names ("Friday").
    pub weekdays: Vec<String>,
    /// Local time at the departure port, 24-hour "HH:MM".
    pub departs: String,
    pub crossing_minutes: u32,
    #[serde(default = "one")]
    pub every_weeks: u32,
    /// A date the pattern sails on, for `every_weeks` above 1.
    #[serde(default)]
    pub anchor: String,
    /// The ship, as the operator names it. Free text: what a ship takes is
    /// `vehicle_limit`, never read off its name.
    #[serde(default)]
    pub vessel: String,
    /// The longest vehicle the ship takes, overall.
    pub vehicle_limit: VehicleLimit,
    #[serde(flatten)]
    pub source: Provenance,
    /// The dates and time above, read once (see [`ParseOnce`]).
    #[serde(skip)]
    parsed: ParseOnce<ParsedPattern>,
}

fn one() -> u32 {
    1
}

/// A named day of departures: every listed time sails on a day the
/// calendar gives this pattern.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct DayPattern {
    pub name: String,
    /// Local times at the departure port, 24-hour "HH:MM".
    pub departs: Vec<String>,
    pub crossing_minutes: u32,
    #[serde(default)]
    pub vessel: String,
    pub vehicle_limit: VehicleLimit,
    #[serde(flatten)]
    pub source: Provenance,
    #[serde(skip)]
    parsed: ParseOnce<Vec<u32>>,
}

impl DayPattern {
    /// The departures as minutes after local midnight, earliest first; a
    /// time that does not read is left out (the loader rejects it).
    pub fn departs_minutes(&self) -> &[u32] {
        self.parsed.get_or_init(|| {
            let mut out: Vec<u32> = self
                .departs
                .iter()
                .filter_map(|t| NaiveTime::parse_from_str(t, "%H:%M").ok())
                .map(|t| t.hour_minutes())
                .collect();
            out.sort_unstable();
            out
        })
    }
}

/// A run of dates that sail one day pattern, on every day or on the listed
/// weekdays. Each entry is read from the operator's calendar or assumed
/// where it is silent (a holiday), and says which.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct CalendarEntry {
    pub from: String,
    pub to: String,
    /// English weekday names; empty for every day.
    #[serde(default)]
    pub weekdays: Vec<String>,
    /// The day pattern's name.
    pub pattern: String,
    #[serde(flatten)]
    pub source: Provenance,
    #[serde(skip)]
    parsed: ParseOnce<(Option<NaiveDate>, Option<NaiveDate>, Vec<Weekday>)>,
}

impl CalendarEntry {
    fn holds(&self, day: NaiveDate) -> bool {
        let (from, to, weekdays) = self.parsed.get_or_init(|| {
            (
                ymd(&self.from),
                ymd(&self.to),
                self.weekdays.iter().filter_map(|w| weekday(w)).collect(),
            )
        });
        matches!((from, to), (Some(from), Some(to)) if *from <= day && day <= *to)
            && (weekdays.is_empty() || weekdays.contains(&day.weekday()))
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct NoSailing {
    pub from: String,
    pub to: String,
    #[serde(flatten)]
    pub source: Provenance,
    #[serde(skip)]
    parsed: ParseOnce<(Option<NaiveDate>, Option<NaiveDate>)>,
}

impl NoSailing {
    /// The break's first and last dates, `None` for one that does not read.
    fn dates(&self) -> (Option<NaiveDate>, Option<NaiveDate>) {
        *self.parsed.get_or_init(|| (ymd(&self.from), ymd(&self.to)))
    }
}

/// A value worked out from a record's text the first time it is asked for
/// and kept: a timetable is asked about every day of two years when it
/// loads, and about every sailing again on each dispatch board, and reading
/// the same date strings each time made the first board in a session take
/// over a second. It holds nothing of its own, so two records with the same
/// text are equal whether or not either has been read yet.
#[derive(Debug, Clone)]
struct ParseOnce<T>(OnceCell<T>);

impl<T> Default for ParseOnce<T> {
    fn default() -> Self {
        ParseOnce(OnceCell::new())
    }
}

impl<T> ParseOnce<T> {
    fn get_or_init(&self, f: impl FnOnce() -> T) -> &T {
        self.0.get_or_init(f)
    }
}

impl<T> PartialEq for ParseOnce<T> {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// A sailing pattern's dates and departure time, as read from its text.
#[derive(Debug, Clone)]
struct ParsedPattern {
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    anchor: Option<NaiveDate>,
    departs_minute: Option<u32>,
    weekdays: Vec<Weekday>,
}

/// A `YYYY-MM-DD` date, `None` when it does not read as one.
fn ymd(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()
}

fn bad(message: String) -> DataError {
    DataError::value(format!("{FERRIES_FILE}: {message}"))
}

fn date(text: &str, context: &str) -> Result<NaiveDate, DataError> {
    NaiveDate::parse_from_str(text, "%Y-%m-%d")
        .map_err(|_| bad(format!("{context} has an invalid date {text:?}")))
}

fn weekday(name: &str) -> Option<Weekday> {
    name.parse::<Weekday>().ok()
}

impl SailingPattern {
    fn parsed(&self) -> &ParsedPattern {
        self.parsed.get_or_init(|| ParsedPattern {
            from: ymd(&self.valid_from),
            to: ymd(&self.valid_to),
            anchor: ymd(&self.anchor),
            departs_minute: NaiveTime::parse_from_str(&self.departs, "%H:%M")
                .ok()
                .map(|time| time.hour_minutes()),
            weekdays: self.weekdays.iter().filter_map(|w| weekday(w)).collect(),
        })
    }

    /// The departure time as minutes after local midnight.
    pub fn departs_minute(&self) -> Option<u32> {
        self.parsed().departs_minute
    }

    /// Whether this pattern sails on `day`, read as the operator's date
    /// ([`CalendarDay::operator_date`]): in season, on one of its weekdays,
    /// and, for an every-other-week pattern, in a week of the right parity
    /// from its anchor.
    pub fn sails_on(&self, day: CalendarDay) -> bool {
        let day = day.operator_date();
        let parsed = self.parsed();
        let (Some(from), Some(to)) = (parsed.from, parsed.to) else {
            return false;
        };
        if day < from || day > to {
            return false;
        }
        if !parsed.weekdays.contains(&day.weekday()) {
            return false;
        }
        if self.every_weeks <= 1 {
            return true;
        }
        let Some(anchor) = parsed.anchor else {
            return false;
        };
        let weeks = (day - anchor).num_days().div_euclid(7);
        weeks.rem_euclid(i64::from(self.every_weeks)) == 0
    }
}

trait HourMinutes {
    fn hour_minutes(&self) -> u32;
}

impl HourMinutes for NaiveTime {
    fn hour_minutes(&self) -> u32 {
        use chrono::Timelike;
        self.hour() * 60 + self.minute()
    }
}

/// One departure of a route on a 2026 date.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Departure<'a> {
    pub date: NaiveDate,
    /// Minutes after local midnight at the departure port.
    pub departs_minute: u32,
    pub crossing_minutes: u32,
    /// The longest vehicle the ship on this departure takes.
    pub vehicle_limit: &'a VehicleLimit,
}

impl FerryRoute {
    /// Whether the operator has cancelled every sailing on `day`.
    pub fn cancelled_on(&self, day: CalendarDay) -> bool {
        let day = day.operator_date();
        self.no_sailing
            .iter()
            .any(|gap| matches!(gap.dates(), (Some(from), Some(to)) if from <= day && day <= to))
    }

    /// The departures on a day, earliest first.
    pub fn departures_on(&self, day: CalendarDay) -> Vec<Departure<'_>> {
        if self.cancelled_on(day) {
            return Vec::new();
        }
        let mut out: Vec<Departure<'_>> = self
            .sailings
            .iter()
            .filter(|p| p.sails_on(day))
            .filter_map(|p| {
                Some(Departure {
                    date: day.date,
                    departs_minute: p.departs_minute()?,
                    crossing_minutes: p.crossing_minutes,
                    vehicle_limit: &p.vehicle_limit,
                })
            })
            .collect();
        if let Some(pattern) = self.day_pattern_on(day) {
            out.extend(
                pattern
                    .departs_minutes()
                    .iter()
                    .map(|&departs_minute| Departure {
                        date: day.date,
                        departs_minute,
                        crossing_minutes: pattern.crossing_minutes,
                        vehicle_limit: &pattern.vehicle_limit,
                    }),
            );
        }
        out.sort_by_key(|d| d.departs_minute);
        out
    }

    /// The day pattern the calendar gives a day, read as the operator's
    /// date; `None` off the calendar.
    pub fn day_pattern_on(&self, day: CalendarDay) -> Option<&DayPattern> {
        if self.calendar.is_empty() {
            return None;
        }
        let date = day.operator_date();
        let entry = self.calendar.iter().find(|e| e.holds(date))?;
        self.day_patterns.iter().find(|p| p.name == entry.pattern)
    }

    /// Every ship the route runs, as (longest vehicle, crossing minutes).
    pub fn ships(&self) -> impl Iterator<Item = (f64, u32)> + '_ {
        self.sailings
            .iter()
            .map(|p| (p.vehicle_limit.max_length_ft, p.crossing_minutes))
            .chain(
                self.day_patterns
                    .iter()
                    .map(|p| (p.vehicle_limit.max_length_ft, p.crossing_minutes)),
            )
    }

    /// The vehicle and driver fare for an overall length in feet, in the
    /// operator's currency; `None` when the route has no fare for a vehicle
    /// that long.
    pub fn fare_local(&self, length_ft: f64) -> Option<f64> {
        let fare = &self.fare;
        let vehicle = if let Some(rate) = &fare.length_rate {
            rate.price(length_ft)?
        } else if let Some(band) = fare.bands.iter().find(|b| length_ft <= b.up_to_ft) {
            band.amount
        } else {
            let last = fare.bands.last()?;
            let per_foot = fare.per_foot_over?;
            let over = (length_ft - last.up_to_ft).ceil().max(0.0);
            last.amount + over * per_foot
        };
        let surcharge = fare.surcharge_percent.as_ref().map_or(0.0, |s| s.value);
        Some((vehicle + fare.driver) * (1.0 + surcharge / 100.0))
    }

    /// [`Self::fare_local`] in US dollars, what the career pays.
    pub fn fare_usd(&self, length_ft: f64) -> Option<f64> {
        self.fare_local(length_ft)
            .map(|amount| self.currency.to_usd(amount))
    }
}

impl FerryData {
    /// The operator that sails a route.
    pub fn operator_of(&self, route: &FerryRoute) -> &FerryOperator {
        &self.operators[route.operator]
    }

    /// The loaded length the game books a truck under a load at.
    pub fn loaded_length_ft(&self) -> f64 {
        self.loaded_length_ft.value
    }

    /// The heaviest gross a route's ramps take, pounds.
    pub fn max_gross_lb(&self, route: &FerryRoute) -> f64 {
        self.operator_of(route).load_limits.max_gross_lb.value
    }

    /// The longest trailer a route's ships take, feet.
    pub fn max_trailer_ft(&self, route: &FerryRoute) -> f64 {
        self.operator_of(route).load_limits.max_trailer_ft.value
    }

    /// The route from one port to another, by code.
    pub fn route(&self, from: &str, to: &str) -> Option<&FerryRoute> {
        self.routes.iter().find(|r| r.from == from && r.to == to)
    }

    pub fn port(&self, code: &str) -> Option<&FerryPort> {
        self.ports.iter().find(|p| p.code == code)
    }

    /// The port in a map city.
    pub fn port_in(&self, city: &str) -> Option<&FerryPort> {
        self.ports.iter().find(|p| p.city == city)
    }

    /// The routes that sail from a map city, in the file's order.
    pub fn routes_from(&self, city: &str) -> Vec<&FerryRoute> {
        let Some(port) = self.port_in(city) else {
            return Vec::new();
        };
        self.routes.iter().filter(|r| r.from == port.code).collect()
    }

    /// Whether no road reaches a map city: it is a ferry port and no leg
    /// touches it (Juneau, Ketchikan). Derived from the data alone; the one
    /// place the game asks it.
    pub fn ferry_only(&self, world: &super::world::World, city: &str) -> bool {
        let key = world.resolve_city_key(city);
        self.port_in(&key).is_some() && world.neighbors(&key).is_empty()
    }

    /// The shortest crossing, in minutes, any pattern on this route makes
    /// with a truck of `length_ft`; `None` when no pattern takes it.
    pub fn shortest_crossing_minutes(route: &FerryRoute, length_ft: f64) -> Option<u32> {
        route
            .ships()
            .filter(|(max_length_ft, _)| max_length_ft + 1e-9 >= length_ft)
            .map(|(_, crossing)| crossing)
            .min()
    }

    /// What a route's ships take under a load.
    pub fn route_freight(&self, route: &FerryRoute) -> RouteFreight {
        let operator = self.operator_of(route);
        RouteFreight {
            max_trailer_ft: operator.load_limits.max_trailer_ft.value,
            rule: route.freight.unwrap_or(operator.freight),
        }
    }

    /// Whether a terminal name belongs to the port in `city`.
    pub fn is_terminal(&self, city: &str, name: &str) -> bool {
        self.port_in(city).is_some_and(|p| p.terminal == name)
    }

    /// Every port's city is on the map. Run by the world loader.
    pub fn validate_cities(&self, has_city: impl Fn(&str) -> bool) -> Result<(), DataError> {
        for port in &self.ports {
            if !has_city(&port.city) {
                return Err(bad(format!(
                    "port {} names {}, which is not a map city",
                    port.code, port.city
                )));
            }
        }
        Ok(())
    }
}

pub fn parse_ferries(text: &str) -> Result<FerryData, DataError> {
    let file: FerryFile = serde_json::from_str(text).map_err(|e| bad(e.to_string()))?;
    let mut data = FerryData {
        operators: Vec::new(),
        ports: Vec::new(),
        tractor_length_ft: file.tractor_length_ft,
        loaded_length_ft: file.loaded_length_ft,
        routes: Vec::new(),
    };
    for (index, block) in file.operators.into_iter().enumerate() {
        let currency = block.info.currency;
        data.operators.push(block.info);
        data.ports.extend(block.ports.into_iter().map(|mut port| {
            port.operator = index;
            port
        }));
        data.routes
            .extend(block.routes.into_iter().map(|mut route| {
                route.operator = index;
                route.currency = currency;
                route
            }));
    }
    data.validate()?;
    Ok(data)
}

/// The ferries under a specific data root, for the world loader; `None`
/// when the file is absent (a trimmed test tree).
pub fn ferries_at(data_dir: &Path) -> Result<Option<FerryData>, DataError> {
    match read_text_at(&data_dir.join(FERRIES_FILE)) {
        Some(text) => parse_ferries(&text).map(Some),
        None => Ok(None),
    }
}

static FERRIES: OnceCell<Option<FerryData>> = OnceCell::new();

/// The ferries under the game's data root, loaded once. The world loader
/// has already rejected a broken file, so a failure here is logged and
/// costs the ferry rows, not the game.
pub fn ferries() -> Option<&'static FerryData> {
    FERRIES
        .get_or_init(|| {
            let text = read_data_text(FERRIES_FILE)?;
            match parse_ferries(&text) {
                Ok(data) => Some(data),
                Err(err) => {
                    log::warn!("{err}");
                    None
                }
            }
        })
        .as_ref()
}

#[cfg(test)]
#[path = "ferries_tests.rs"]
mod tests;
