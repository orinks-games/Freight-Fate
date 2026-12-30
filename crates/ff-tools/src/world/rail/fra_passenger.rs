//! Passenger trains per day at each US crossing, read from FRA's current
//! crossing inventory (Form 71) on data.transportation.gov, joined to the
//! NTAD rows by crossing number.
//!
//! NTAD's grade-crossing layer carries only through trains, and FRA counts
//! passenger trains apart: the Northeast Corridor's 531574F reads 0 through
//! trains and 173 passenger trains a day. Only the rows the export keeps are
//! asked for, and only the fields used.

use std::collections::HashMap;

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
