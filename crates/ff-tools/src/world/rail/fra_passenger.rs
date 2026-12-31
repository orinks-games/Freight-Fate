//! Passenger trains per day at each US crossing, read from FRA's current
//! crossing inventory (Form 71) on data.transportation.gov, joined to the
//! NTAD rows by crossing number.
//!
//! NTAD's grade-crossing layer carries only through trains, and FRA counts
//! passenger trains apart: the Northeast Corridor's 531574F reads 0 through
//! trains and 173 passenger trains a day. Only the rows the export keeps are
//! asked for, and only the fields used.

use std::collections::{HashMap, HashSet};

use serde_json::Value as J;

use crate::util::Result;
use crate::world::layers::hpms::Client;

/// The dataset, read 2026-12-30 from its own metadata
/// (`https://data.transportation.gov/api/views/m2f8-22s6.json`): licence
/// "Public Domain", publisher Federal Railroad Administration.
pub const DATASET: &str = "https://data.transportation.gov/resource/m2f8-22s6.json";
pub const METADATA: &str = "https://data.transportation.gov/api/views/m2f8-22s6.json";
pub const NAME: &str = "FRA Crossing Inventory Data (Form 71) - Current";
pub const LICENCE: &str = "public-domain";
pub const FIELDS: &str = "crossingid,numberpassengertrainperday,revisiondate";

/// Crossing numbers asked for in one query.
const BATCH: usize = 150;

/// Each crossing's passenger trains per day where the inventory states
/// one. A row with no figure is left out: it says nothing.
pub fn fetch(ids: &[String], refresh: bool) -> Result<HashMap<String, f64>> {
    let client = Client::service(NAME, DATASET, "rail-fra", refresh);
    let mut ids: Vec<&String> = ids.iter().collect();
    ids.sort();
    ids.dedup();
    let mut best: HashMap<String, (String, f64)> = HashMap::new();
    for chunk in ids.chunks(BATCH) {
        let list = chunk
            .iter()
            .map(|id| format!("'{}'", id.replace('\'', "")))
            .collect::<Vec<_>>()
            .join(",");
        let rows = client.query(&[
            ("$select", FIELDS.to_string()),
            ("$where", format!("crossingid in({list})")),
            ("$limit", "50000".to_string()),
        ])?;
        let rows = rows
            .as_array()
            .ok_or_else(|| format!("{NAME}: the answer is not a list of rows"))?;
        for r in rows {
            let id = text(r, "crossingid");
            let date = text(r, "revisiondate");
            let Some(n) = number(r, "numberpassengertrainperday") else {
                continue;
            };
            // The newest revision of a row stands.
            let keep = best.get(&id).is_none_or(|(d, _)| date > *d);
            if keep {
                best.insert(id, (date, n));
            }
        }
    }
    Ok(best.into_iter().map(|(k, (_, n))| (k, n)).collect())
}

/// The fields that say what trains a row's track carries.
pub const SERVICE_FIELDS: &str =
    "crossingid,revisiondate,typeoftrainservice1,typeoftrainservice2,typeoftrainservice3,typeoftrainservice4";

/// The crossings whose newest inventory revision states Freight among its
/// types of train service (director, 2026-12-30, batch 5 review: freight
/// evidence for a railroad that also runs tourist trains). READ.
pub fn freight_service(ids: &[String], refresh: bool) -> Result<HashSet<String>> {
    let client = Client::service(NAME, DATASET, "rail-fra", refresh);
    let mut ids: Vec<&String> = ids.iter().collect();
    ids.sort();
    ids.dedup();
    let mut best: HashMap<String, (String, bool)> = HashMap::new();
    for chunk in ids.chunks(BATCH) {
        let list = chunk
            .iter()
            .map(|id| format!("'{}'", id.replace('\'', "")))
            .collect::<Vec<_>>()
            .join(",");
        let rows = client.query(&[
            ("$select", SERVICE_FIELDS.to_string()),
            ("$where", format!("crossingid in({list})")),
            ("$limit", "50000".to_string()),
        ])?;
        let rows = rows
            .as_array()
            .ok_or_else(|| format!("{NAME}: the answer is not a list of rows"))?;
        for r in rows {
            let id = text(r, "crossingid");
            let date = text(r, "revisiondate");
            let freight = (1..=4).any(|i| text(r, &format!("typeoftrainservice{i}")) == "Freight");
            if best.get(&id).is_none_or(|(d, _)| date > *d) {
                best.insert(id, (date, freight));
            }
        }
    }
    Ok(best
        .into_iter()
        .filter(|(_, (_, f))| *f)
        .map(|(k, _)| k)
        .collect())
}

/// The dataset's own date of its newest rows, from its metadata.
pub fn release(refresh: bool) -> Result<String> {
    let client = Client::service(NAME, METADATA, "rail-fra", refresh);
    let meta = client.query(&[])?;
    let at = meta["rowsUpdatedAt"]
        .as_i64()
        .ok_or_else(|| format!("{NAME}: no rowsUpdatedAt in its metadata"))?;
    let licence = meta["license"]["name"].as_str().unwrap_or_default();
    if licence != "Public Domain" {
        return Err(format!("{NAME}: licence is {licence:?}, not Public Domain"));
    }
    Ok(chrono::DateTime::from_timestamp(at, 0)
        .map(|t| t.format("%Y-%m-%d").to_string())
        .unwrap_or_default())
}

fn text(v: &J, k: &str) -> String {
    v[k].as_str().unwrap_or_default().to_string()
}

fn number(v: &J, k: &str) -> Option<f64> {
    match &v[k] {
        J::Number(n) => n.as_f64(),
        J::String(x) => x.trim().parse().ok(),
        _ => None,
    }
}

/// How a line's passenger count is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Known {
    /// Every row on the line states one.
    Read,
    /// Some rows on the line, or rows on its subdivision, state one.
    Derived,
}

impl Known {
    pub fn name(self) -> &'static str {
        match self {
            Known::Read => "read",
            Known::Derived => "derived",
        }
    }
}

/// A line's passenger trains per day: the median of its own rows' figures,
/// read where every row states one and derived where only some do; else
/// the median on its subdivision, derived; else none. A median of 0 is no
/// passenger service, and none is given.
pub fn line_passenger(own: &[Option<f64>], subdivision: &[f64]) -> Option<(f64, Known, String)> {
    let stated: Vec<f64> = own.iter().flatten().copied().collect();
    let (values, kind, from) = if !stated.is_empty() {
        let kind = if stated.len() == own.len() {
            Known::Read
        } else {
            Known::Derived
        };
        (
            stated,
            kind,
            format!("the median of FRA's passenger trains per day at its crossings ({NAME})"),
        )
    } else if !subdivision.is_empty() {
        (
            subdivision.to_vec(),
            Known::Derived,
            format!("the median of FRA's passenger trains per day on its subdivision ({NAME})"),
        )
    } else {
        return None;
    };
    let mut w = values;
    w.sort_by(f64::total_cmp);
    let m = w[w.len() / 2];
    (m > 0.0).then_some((m, kind, from))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_passenger_count_is_read_derived_or_absent() {
        // Every row states one: read.
        let (n, k, _) = line_passenger(&[Some(173.0), Some(150.0), Some(180.0)], &[]).unwrap();
        assert_eq!((n, k), (173.0, Known::Read));
        // Only some do: derived from those.
        let (n, k, _) = line_passenger(&[Some(40.0), None], &[]).unwrap();
        assert_eq!((n, k), (40.0, Known::Derived));
        // None on the line, some on its subdivision: derived.
        let (n, k, _) = line_passenger(&[None], &[12.0]).unwrap();
        assert_eq!((n, k), (12.0, Known::Derived));
        // Nothing stated anywhere, or a freight branch whose rows say 0:
        // no passenger trains.
        assert!(line_passenger(&[None], &[]).is_none());
        assert!(line_passenger(&[Some(0.0), Some(0.0)], &[]).is_none());
    }
}

/// FRA's own reading of its counts, quoted in the manifest: through trains
/// include passenger trains, so the passenger figure is part of the total.
pub const THRU_INCLUDES_PASSENGER: &str = "FRA, U.S. DOT Crossing Inventory Guide \
     (FRA Form 6180.71), Part II Item 1.A, Total Day Thru Trains: \"passenger and commuter rail \
     train movements are considered to be thru train movements for purposes of the Crossing \
     Inventory.\" Part I Item 22, Average Passenger Train Count Per Day: the value \"may not \
     exceed the sum of the total train count in Part II, Item 1.\" \
     https://railroads.dot.gov/sites/fra.dot.gov/files/fra_net/18855/Crossing_Inventory_Guide_01916.pdf";

/// A row's trains a day, with its passenger trains inside the total.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowTotal {
    pub day: f64,
    pub night: f64,
    pub passenger: Option<f64>,
    /// The day and night split is assumed (half each): it came from a
    /// passenger figure, which FRA gives for the whole day.
    pub split_assumed: bool,
    /// The row's passenger figure is above its through count, which FRA's
    /// guide says includes passenger trains: the row contradicts itself,
    /// and the passenger figure is taken as the total.
    pub contradicts: bool,
}

/// The row's total from its through count (`None` where it states none,
/// or says nothing) and its passenger figure. A train is never counted
/// twice: the passenger trains are part of the through count.
pub fn row_total(through: Option<(f64, f64)>, passenger: Option<f64>) -> Option<RowTotal> {
    let p = passenger.filter(|p| *p > 0.0);
    let kept = |day: f64, night: f64, passenger| RowTotal {
        day,
        night,
        passenger,
        split_assumed: false,
        contradicts: false,
    };
    match (through, p) {
        (None, None) => None,
        (Some((day, night)), None) => Some(kept(day, night, None)),
        (Some((day, night)), Some(p)) if p <= day + night => Some(kept(day, night, Some(p))),
        (through, Some(p)) => Some(RowTotal {
            day: p / 2.0,
            night: p / 2.0,
            passenger: Some(p),
            split_assumed: true,
            contradicts: through.is_some(),
        }),
    }
}

/// The traffic word a line's counts give: no passenger trains is freight,
/// some is shared, all is passenger only.
pub fn traffic_of_counts(total: f64, passenger: Option<f64>) -> &'static str {
    match passenger.filter(|p| *p > 0.0) {
        None => "freight",
        Some(p) if p < total => "shared",
        Some(_) => "passenger_only",
    }
}

#[cfg(test)]
mod total_tests {
    use super::*;

    #[test]
    fn passenger_trains_are_inside_the_through_count() {
        // A shared line: 20 through trains, 6 of them passenger trains.
        let t = row_total(Some((12.0, 8.0)), Some(6.0)).unwrap();
        assert_eq!((t.day, t.night, t.contradicts), (12.0, 8.0, false));
        assert_eq!(traffic_of_counts(20.0, Some(6.0)), "shared");
        // The Northeast Corridor's 531574F: 0 through, 173 passenger. The
        // row contradicts itself; the passenger figure is the total.
        let t = row_total(Some((0.0, 0.0)), Some(173.0)).unwrap();
        assert_eq!((t.day, t.night), (86.5, 86.5));
        assert!(t.contradicts && t.split_assumed);
        assert_eq!(traffic_of_counts(173.0, Some(173.0)), "passenger_only");
        // A row stating passenger trains only.
        let t = row_total(None, Some(4.0)).unwrap();
        assert!(t.split_assumed && !t.contradicts);
        // No passenger trains: freight.
        assert_eq!(
            row_total(Some((3.0, 1.0)), Some(0.0)).unwrap().passenger,
            None
        );
        assert_eq!(traffic_of_counts(4.0, None), "freight");
        assert_eq!(row_total(None, None), None);
    }
}
