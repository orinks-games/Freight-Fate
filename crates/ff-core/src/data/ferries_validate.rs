//! The load-time screen for `ferries.json`: every rule a broken file breaks
//! stops the world loading, with an error that names the operator, port or
//! route.

use chrono::{Datelike, NaiveDate, Weekday};

use super::{
    bad, date, weekday, CalendarDay, FerryData, FerryRoute, ValueKind, MAX_DAYS_BETWEEN_SAILINGS,
};
use crate::data::world_models::DataError;

impl FerryData {
    /// Every rule a load-time screen enforces. Errors name the route.
    pub fn validate(&self) -> Result<(), DataError> {
        if self.operators.is_empty() {
            return Err(bad("no operators".to_string()));
        }
        for (index, info) in self.operators.iter().enumerate() {
            let name = &info.operator;
            if name.trim().is_empty() || !name.is_ascii() {
                return Err(bad("an operator needs a plain spoken name".to_string()));
            }
            if self.operators[..index].iter().any(|o| &o.operator == name) {
                return Err(bad(format!("operator {name} is listed twice")));
            }
            info.source.check(&format!("operator {name}"))?;
            if !self.ports.iter().any(|p| p.operator == index)
                || !self.routes.iter().any(|r| r.operator == index)
            {
                return Err(bad(format!("operator {name} has no ports or no routes")));
            }
            for (what, limit) in [
                ("trailer limit", &info.load_limits.max_trailer_ft),
                ("gross limit", &info.load_limits.max_gross_lb),
            ] {
                limit.source.check(&format!("operator {name} {what}"))?;
                if limit.value <= 0.0 {
                    return Err(bad(format!("operator {name} {what} must be positive")));
                }
            }
        }
        for (index, port) in self.ports.iter().enumerate() {
            let context = format!("port {}", port.code);
            if self.ports[..index].iter().any(|p| p.code == port.code) {
                return Err(bad(format!("{context} is listed twice")));
            }
            port.source.check(&context)?;
            if let Some(position) = &port.position {
                position.source.check(&format!("{context} position"))?;
                if !(-90.0..=90.0).contains(&position.lat)
                    || !(-180.0..=180.0).contains(&position.lon)
                {
                    return Err(bad(format!("{context} position is not on the globe")));
                }
            }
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
        let loaded = &self.loaded_length_ft;
        loaded.source.check("the loaded length")?;
        if loaded.value <= 0.0 {
            return Err(bad("the loaded length must be positive".to_string()));
        }
        for route in &self.routes {
            self.validate_route(route)?;
        }
        Ok(())
    }

    fn validate_route(&self, route: &FerryRoute) -> Result<(), DataError> {
        let name = format!("route {} to {}", route.from, route.to);
        let ours = |code: &str| {
            self.port(code)
                .is_some_and(|port| port.operator == route.operator)
        };
        if !ours(&route.from) || !ours(&route.to) {
            return Err(bad(format!(
                "{name} names a port its operator does not list"
            )));
        }
        if route.from == route.to {
            return Err(bad(format!("{name} sails to itself")));
        }
        route.check_in.check(&format!("{name} check-in"))?;
        let fare = &route.fare;
        fare.source.check(&format!("{name} fare"))?;
        let driver_ok = if fare.driver_included {
            fare.driver == 0.0
        } else {
            fare.driver > 0.0
        };
        if !driver_ok {
            return Err(bad(format!(
                "{name} fare needs a driver fare, or says the vehicle fare includes the driver"
            )));
        }
        if let Some(surcharge) = &fare.surcharge_percent {
            surcharge.source.check(&format!("{name} fare surcharge"))?;
            if !(0.0..100.0).contains(&surcharge.value) {
                return Err(bad(format!("{name} has a surcharge out of range")));
            }
        }
        if let Some(rate) = &fare.length_rate {
            if !fare.bands.is_empty() || fare.per_foot_over.is_some() {
                return Err(bad(format!(
                    "{name} fare has both a length rate and length bands"
                )));
            }
            if rate.base < 0.0 || rate.per_unit <= 0.0 || rate.up_to.is_some_and(|max| max <= 0.0) {
                return Err(bad(format!(
                    "{name} has a length rate that is not positive"
                )));
            }
        } else if fare.bands.is_empty()
            || fare
                .bands
                .iter()
                .any(|b| b.amount <= 0.0 || b.up_to_ft <= 0.0)
            || fare.per_foot_over.is_some_and(|f| f <= 0.0)
            || fare
                .bands
                .windows(2)
                .any(|w| w[1].up_to_ft <= w[0].up_to_ft || w[1].amount < w[0].amount)
        {
            return Err(bad(format!(
                "{name} has a fare that is not positive and rising"
            )));
        }
        if route.sailings.is_empty() && route.calendar.is_empty() {
            return Err(bad(format!("{name} has no sailings")));
        }
        self.validate_calendar(route, &name)?;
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
        let tractor_fare = match &fare.length_rate {
            Some(rate) => rate.price(lengths_max(self)).is_some(),
            None => {
                fare.bands.iter().any(|b| b.up_to_ft >= lengths_max(self))
                    || fare.per_foot_over.is_some()
            }
        };
        if !tractor_fare {
            return Err(bad(format!("{name} has no fare for a tractor")));
        }
        Ok(())
    }

    /// A route's day patterns and calendar: names unique, every entry's
    /// pattern listed, dates inside 2026, times and weekdays that read, a
    /// read vehicle limit on every pattern.
    fn validate_calendar(&self, route: &FerryRoute, name: &str) -> Result<(), DataError> {
        if route.calendar.is_empty() != route.day_patterns.is_empty() {
            return Err(bad(format!(
                "{name} needs both day patterns and a calendar, or neither"
            )));
        }
        for (index, pattern) in route.day_patterns.iter().enumerate() {
            let context = format!("{name} day pattern {}", pattern.name);
            pattern.source.check(&context)?;
            if pattern.name.trim().is_empty()
                || route.day_patterns[..index]
                    .iter()
                    .any(|p| p.name == pattern.name)
            {
                return Err(bad(format!("{context} needs a name of its own")));
            }
            if pattern.departs.is_empty()
                || pattern.departs_minutes().len() != pattern.departs.len()
            {
                return Err(bad(format!("{context} has an invalid departure time")));
            }
            if pattern.crossing_minutes == 0 {
                return Err(bad(format!("{context} has no crossing time")));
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
        }
        for entry in &route.calendar {
            let context = format!("{name} calendar from {}", entry.from);
            entry.source.check(&context)?;
            let from = date(&entry.from, &context)?;
            let to = date(&entry.to, &context)?;
            if from > to || from.year() != 2026 || to.year() != 2026 {
                return Err(bad(format!("{context} is not a range inside 2026")));
            }
            if entry.weekdays.iter().any(|w| weekday(w).is_none()) {
                return Err(bad(format!("{context} has an invalid weekday")));
            }
            if !route.day_patterns.iter().any(|p| p.name == entry.pattern) {
                return Err(bad(format!(
                    "{context} names day pattern {}, which the route does not list",
                    entry.pattern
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
