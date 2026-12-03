//! Ferry timetables and fares (`ferries.json`).
//!
//! Sourced the way the Whittier tunnel's hours are (`TunnelData`): every
//! record carries its source URL, the day it was read, and whether the value
//! is read (the operator states it), derived (worked out from a named input)
//! or assumed (a fallback because the operator is silent). The file is
//! checked when it loads, so a broken timetable stops the world loading
//! instead of stranding a driver at the dock.
//!
//! Sailings are kept as the operator publishes them, on the 2026 calendar: a
//! season is a date range and a weekly (or every-other-week) pattern of
//! departures on named weekdays. They are met on the calendar the player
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

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct FerryData {
    /// The operator as spoken ("Alaska Marine Highway").
    pub operator: String,
    #[serde(flatten)]
    pub source: Provenance,
    pub ports: Vec<FerryPort>,
    /// The tractor's length by cab, for the fare.
    pub tractor_length_ft: TractorLengths,
    /// What a truck under a load may weigh and measure to board.
    pub load_limits: LoadLimits,
    pub routes: Vec<FerryRoute>,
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
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TractorLengths {
    pub day_cab: f64,
    pub sleeper: f64,
    #[serde(flatten)]
    pub source: Provenance,
}

/// The operator's limits for a truck under a load, and the overall length
/// the game charges a loaded truck by.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct LoadLimits {
    /// The longest trailer any of the operator's ships takes.
    pub max_trailer_ft: SourcedValue,
    /// The heaviest gross the loading ramps take.
    pub max_gross_lb: SourcedValue,
    /// A tractor with a 48-foot semitrailer, end to end.
    pub loaded_length_ft: SourcedValue,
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
    pub sailings: Vec<SailingPattern>,
    /// Dates with no sailing inside a season (a ship in overhaul).
    #[serde(default)]
    pub no_sailing: Vec<NoSailing>,
    /// Why the route may go more than two weeks without a sailing (a
    /// seasonal route). Empty means it never may.
    #[serde(default)]
    pub gap_note: String,
}

/// The fare for a vehicle and its driver, in US dollars.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Fare {
    /// The driver's own passenger fare, added to the vehicle's.
    pub driver_usd: f64,
    /// Vehicle fares by overall length, shortest band first.
    pub bands: Vec<FareBand>,
    /// Dollars for each foot past the last band; none means a longer
    /// vehicle has no fare here.
    #[serde(default)]
    pub per_foot_over_usd: Option<f64>,
    #[serde(flatten)]
    pub source: Provenance,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct FareBand {
    pub up_to_ft: f64,
    pub usd: f64,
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
    pub pattern: &'a SailingPattern,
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
                    pattern: p,
                })
            })
            .collect();
        out.sort_by_key(|d| d.departs_minute);
        out
    }

    /// The vehicle and driver fare for an overall length in feet; `None`
    /// when the route has no fare for a vehicle that long.
    pub fn fare_usd(&self, length_ft: f64) -> Option<f64> {
        let fare = &self.fare;
        if let Some(band) = fare.bands.iter().find(|b| length_ft <= b.up_to_ft) {
            return Some(band.usd + fare.driver_usd);
        }
        let last = fare.bands.last()?;
        let per_foot = fare.per_foot_over_usd?;
        let over = (length_ft - last.up_to_ft).ceil().max(0.0);
        Some(last.usd + over * per_foot + fare.driver_usd)
    }
}

impl FerryData {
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
            .sailings
            .iter()
            .filter(|p| p.vehicle_limit.max_length_ft + 1e-9 >= length_ft)
            .map(|p| p.crossing_minutes)
            .min()
    }

    /// Whether a terminal name belongs to the port in `city`.
    pub fn is_terminal(&self, city: &str, name: &str) -> bool {
        self.port_in(city).is_some_and(|p| p.terminal == name)
    }

    /// Every rule a load-time screen enforces. Errors name the route.
    pub fn validate(&self) -> Result<(), DataError> {
        if self.operator.trim().is_empty() || !self.operator.is_ascii() {
            return Err(bad("the operator needs a plain spoken name".to_string()));
        }
        self.source.check("the file")?;
        if self.ports.is_empty() || self.routes.is_empty() {
            return Err(bad("no ports or no routes".to_string()));
        }
        for port in &self.ports {
            let context = format!("port {}", port.code);
            port.source.check(&context)?;
            if port.city.trim().is_empty() || port.terminal.trim().is_empty() {
                return Err(bad(format!("{context} needs a city and a terminal name")));
            }
            if !port.terminal.is_ascii() {
                return Err(bad(format!("{context} terminal is not plain text")));
            }
        }
        let lengths = &self.tractor_length_ft;
        lengths.source.check("the tractor lengths")?;
        if lengths.day_cab <= 0.0 || lengths.sleeper <= 0.0 {
            return Err(bad("tractor lengths must be positive".to_string()));
        }
        let limits = &self.load_limits;
        for (name, limit) in [
            ("the trailer limit", &limits.max_trailer_ft),
            ("the gross limit", &limits.max_gross_lb),
            ("the loaded length", &limits.loaded_length_ft),
        ] {
            limit.source.check(name)?;
            if limit.value <= 0.0 {
                return Err(bad(format!("{name} must be positive")));
            }
        }
        for route in &self.routes {
            self.validate_route(route)?;
        }
        Ok(())
    }

    fn validate_route(&self, route: &FerryRoute) -> Result<(), DataError> {
        let name = format!("route {} to {}", route.from, route.to);
        if self.port(&route.from).is_none() || self.port(&route.to).is_none() {
            return Err(bad(format!("{name} names a port the file does not list")));
        }
        if route.from == route.to {
            return Err(bad(format!("{name} sails to itself")));
        }
        route.check_in.check(&format!("{name} check-in"))?;
        let fare = &route.fare;
        fare.source.check(&format!("{name} fare"))?;
        if fare.bands.is_empty()
            || fare.driver_usd <= 0.0
            || fare.bands.iter().any(|b| b.usd <= 0.0 || b.up_to_ft <= 0.0)
            || fare.per_foot_over_usd.is_some_and(|f| f <= 0.0)
            || fare
                .bands
                .windows(2)
                .any(|w| w[1].up_to_ft <= w[0].up_to_ft || w[1].usd < w[0].usd)
        {
            return Err(bad(format!(
                "{name} has a fare that is not positive and rising"
            )));
        }
        if route.sailings.is_empty() {
            return Err(bad(format!("{name} has no sailings")));
        }
        for pattern in &route.sailings {
            let context = format!("{name} sailings from {}", pattern.valid_from);
            pattern.source.check(&context)?;
            let from = date(&pattern.valid_from, &context)?;
            let to = date(&pattern.valid_to, &context)?;
            if from > to || from.year() != 2026 || to.year() != 2026 {
                return Err(bad(format!("{context} is not a range inside 2026")));
            }
            if pattern.departs_minute().is_none() {
                return Err(bad(format!(
                    "{context} has an invalid departure time {:?}",
                    pattern.departs
                )));
            }
            pattern
                .vehicle_limit
                .source
                .check(&format!("{context} vehicle limit"))?;
            if pattern.vehicle_limit.source.kind != ValueKind::Read
                || pattern.vehicle_limit.max_length_ft <= 0.0
            {
                return Err(bad(format!(
                    "{context} needs a vehicle limit read from the operator"
                )));
            }
            if pattern.crossing_minutes == 0 {
                return Err(bad(format!("{context} has no crossing time")));
            }
            if pattern.weekdays.is_empty() || pattern.weekdays.iter().any(|w| weekday(w).is_none())
            {
                return Err(bad(format!("{context} has an invalid weekday")));
            }
            if pattern.every_weeks == 0
                || (pattern.every_weeks > 1 && date(&pattern.anchor, &context).is_err())
            {
                return Err(bad(format!("{context} has an invalid week pattern")));
            }
        }
        for gap in &route.no_sailing {
            let context = format!("{name} break from {}", gap.from);
            gap.source.check(&context)?;
            if date(&gap.from, &context)? > date(&gap.to, &context)? {
                return Err(bad(format!("{context} ends before it starts")));
            }
        }
        // Every 14 days has a sailing, or the data says why not: a declared
        // break, or a note for a seasonal route. Checked over two laps of the
        // year (the career calendar wraps to January) and for each of the
        // seven weekdays the year can start on, since the game names the
        // days.
        if route.gap_note.trim().is_empty() {
            let jan_1 = NaiveDate::from_ymd_opt(2026, 1, 1).expect("valid date");
            for shift in 0..7 {
                let first = jan_1.weekday().num_days_from_monday() as i64 + shift;
                let mut last = -1_i64;
                for i in 0..730_i64 {
                    let day = CalendarDay {
                        date: jan_1 + chrono::Duration::days(i % 365),
                        weekday: Weekday::try_from(((first + i) % 7) as u8).unwrap_or(Weekday::Mon),
                    };
                    // A declared break says why there is no ship; the two
                    // weeks count again from its end.
                    if route.cancelled_on(day) || !route.departures_on(day).is_empty() {
                        last = i;
                    }
                    if i - last >= MAX_DAYS_BETWEEN_SAILINGS {
                        return Err(bad(format!(
                            "{name} has no sailing in the 14 days to {} (weekdays moved \
                             {shift}) and no note saying why",
                            day.date.format("%B %-d")
                        )));
                    }
                }
            }
        }
        if fare.bands.iter().all(|b| b.up_to_ft < lengths_max(self))
            && fare.per_foot_over_usd.is_none()
        {
            return Err(bad(format!("{name} has no fare for a tractor")));
        }
        Ok(())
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

fn lengths_max(data: &FerryData) -> f64 {
    data.tractor_length_ft
        .day_cab
        .max(data.tractor_length_ft.sleeper)
}

pub fn parse_ferries(text: &str) -> Result<FerryData, DataError> {
    let data: FerryData = serde_json::from_str(text).map_err(|e| bad(e.to_string()))?;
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
