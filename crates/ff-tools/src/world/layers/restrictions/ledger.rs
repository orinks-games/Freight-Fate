//! The restrictions ledger: `data/world_source/corrections/restrictions.jsonl`.
//!
//! One JSON record per line, one OpenStreetMap reading each, with the verdict
//! a check against the agency that owns the structure gave it. The shape
//! follows the speed limit ledger (see the README beside the file). A
//! `confirmed` reading is written with the agency's record beside it; a
//! `rejected` one is skipped on every later read and reported, so the same
//! wrong reading does not come back. A `not checked` one is written as an
//! OpenStreetMap reading, with the reason no agency could check it. A
//! different reading at the same place (another value, another kind)
//! matches nothing and is judged afresh.

use std::path::{Path, PathBuf};

use super::{Advisory, Kind};
use crate::util::Result;
use crate::world::osm::geo;

/// How far a fresh reading's way may sit from the ledger's point and still
/// be the same reading: a way that is redrawn or split moves its middle
/// vertex, but not as far as the next reading of the same value on the same
/// leg, which stood 375 m away at the closest in the 2026-12-09 ledger.
pub const SAME_READING_M: f64 = 120.0;
/// The same posted value, to the stored precision (feet to 0.01, tons 0.1).
const SAME_VALUE: f64 = 0.051;

#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    /// An agency record at this place holds the reading: written.
    Confirmed,
    /// The low structure is over another road, or the agency has none:
    /// never written, and skipped on later reads.
    Rejected,
    /// The agency that was checked does not inventory this kind of
    /// structure (a railroad bridge is not in the NBI, a road's weight class
    /// is not a bridge posting): written as an OpenStreetMap reading no
    /// agency data confirmed, with the reason.
    Unchecked,
}

/// The agency record a verdict rests on.
#[derive(Debug, Clone, PartialEq)]
pub struct AgencyRecord {
    pub structure: String,
    /// The agency's measured value, in the record's unit (feet or tons).
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub leg: String,
    pub at_mi: f64,
    pub at: (f64, f64),
    pub kind: Kind,
    pub value: f64,
    pub verdict: Verdict,
    /// `wrong road` or `no structure` on a rejection.
    pub reason: String,
    pub agency: String,
    pub dataset: String,
    pub url: String,
    pub date_read: String,
    pub record: Option<AgencyRecord>,
    pub line: usize,
}

pub fn path() -> PathBuf {
    crate::world::source_root()
        .join("corrections")
        .join("restrictions.jsonl")
}

fn field<'a>(v: &'a serde_json::Value, k: &str) -> Option<&'a serde_json::Value> {
    v.get(k).filter(|x| !x.is_null())
}

fn text(v: &serde_json::Value, k: &str) -> String {
    field(v, k)
        .and_then(|x| x.as_str())
        .unwrap_or_default()
        .to_string()
}

/// One ledger line, checked. The error names the line.
pub fn parse_line(text_line: &str, line: usize) -> Result<Entry> {
    let bad = |what: &str| format!("restrictions ledger line {line}: {what}");
    let v: serde_json::Value = serde_json::from_str(text_line).map_err(|e| bad(&e.to_string()))?;
    let kind = match text(&v, "kind").as_str() {
        "low_clearance" => Kind::LowClearance,
        "weight_limit" => Kind::WeightLimit,
        other => return Err(bad(&format!("unknown kind {other:?}"))),
    };
    let unit = match kind {
        Kind::LowClearance => "feet",
        Kind::WeightLimit => "tons",
    };
    let value = field(&v, unit)
        .and_then(|x| x.as_f64())
        .ok_or_else(|| bad(&format!("no {unit}")))?;
    let at = field(&v, "at")
        .and_then(|a| a.as_array())
        .filter(|a| a.len() == 2)
        .and_then(|a| Some((a[0].as_f64()?, a[1].as_f64()?)))
        .ok_or_else(|| bad("at must be [lat, lon]"))?;
    let verdict = match text(&v, "verdict").as_str() {
        "confirmed" => Verdict::Confirmed,
        "rejected" => Verdict::Rejected,
        "not checked" => Verdict::Unchecked,
        other => return Err(bad(&format!("unknown verdict {other:?}"))),
    };
    let reason = text(&v, "reason");
    if verdict == Verdict::Rejected && !matches!(reason.as_str(), "wrong road" | "no structure") {
        return Err(bad(
            "a rejection needs reason \"wrong road\" or \"no structure\"",
        ));
    }
    if verdict == Verdict::Unchecked && reason.is_empty() {
        return Err(bad("a reading left unchecked says why in reason"));
    }
    let record = field(&v, "record").map(|r| AgencyRecord {
        structure: text(r, "structure"),
        value: field(r, unit).and_then(|x| x.as_f64()).unwrap_or(0.0),
    });
    let entry = Entry {
        leg: text(&v, "leg"),
        at_mi: field(&v, "at_mi").and_then(|x| x.as_f64()).unwrap_or(-1.0),
        at,
        kind,
        value,
        verdict,
        reason,
        agency: text(&v, "agency"),
        dataset: text(&v, "dataset"),
        url: text(&v, "url"),
        date_read: text(&v, "date_read"),
        record,
        line,
    };
    if !entry.leg.contains(':') || entry.at_mi < 0.0 {
        return Err(bad("needs leg \"from:to\" and at_mi"));
    }
    for (k, s) in [
        ("agency", &entry.agency),
        ("dataset", &entry.dataset),
        ("url", &entry.url),
        ("date_read", &entry.date_read),
    ] {
        if s.is_empty() {
            return Err(bad(&format!("no {k}")));
        }
    }
    if entry.verdict == Verdict::Confirmed
        && entry.record.as_ref().is_none_or(|r| r.structure.is_empty())
    {
        return Err(bad(
            "a confirmed reading names the agency record it rests on",
        ));
    }
    Ok(entry)
}

pub fn load(file: &Path) -> Result<Vec<Entry>> {
    let Ok(body) = std::fs::read_to_string(file) else {
        return Ok(Vec::new());
    };
    body.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(i, l)| parse_line(l, i + 1))
        .collect()
}

/// The ledger entry a fresh reading on `leg` is, if any: the same leg (in
/// either direction), kind and value, with its way within
/// [`SAME_READING_M`] of the entry's point.
pub fn find<'a>(ledger: &'a [Entry], leg: &str, a: &Advisory) -> Option<&'a Entry> {
    let (x, y) = leg.split_once(':').unwrap_or_default();
    let back = format!("{y}:{x}");
    ledger
        .iter()
        .filter(|e| e.leg == leg || e.leg == back)
        .filter(|e| e.kind == a.kind && (e.value - a.value).abs() < SAME_VALUE)
        .map(|e| (e, geo::haversine_m(e.at.0, e.at.1, a.lat, a.lon)))
        .filter(|(_, d)| *d <= SAME_READING_M)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(e, _)| e)
}

/// The `source` of a written record whose reading the agency confirmed.
pub fn confirmed_source(e: &Entry, osm_note: &str) -> String {
    let r = e.record.as_ref();
    format!(
        "Agency read: {} {}, structure {}, read {}; the agency's measured value agrees with \
         this OpenStreetMap reading within the ledger tolerance. {osm_note}",
        e.agency,
        e.dataset,
        r.map(|r| r.structure.as_str()).unwrap_or(""),
        e.date_read,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(verdict: &str, extra: &str) -> String {
        format!(
            r#"{{"leg":"a_x_us:b_x_us","at_mi":3.2,"at":[40.0,-75.0],"kind":"low_clearance","feet":13.0,"verdict":"{verdict}","agency":"FHWA","dataset":"NBI","url":"https://x","date_read":"2026-12-09"{extra}}}"#
        )
    }

    fn advisory(lat: f64, value: f64) -> Advisory {
        Advisory {
            at_mi: 3.2,
            kind: Kind::LowClearance,
            value,
            way: 0,
            lat,
            lon: -75.0,
            off_m: 5.0,
        }
    }

    #[test]
    fn a_rejection_needs_a_reason_and_a_confirmation_a_record() {
        assert!(parse_line(&line("rejected", ""), 1).is_err());
        assert!(parse_line(&line("rejected", r#","reason":"wrong road""#), 1).is_ok());
        assert!(parse_line(&line("confirmed", ""), 1).is_err());
        let ok = parse_line(
            &line("confirmed", r#","record":{"structure":"42-1","feet":13.4}"#),
            1,
        )
        .unwrap();
        assert_eq!(ok.record.unwrap().value, 13.4);
        assert!(parse_line(&line("maybe", ""), 1).is_err());
        assert!(parse_line(&line("not checked", ""), 1).is_err());
        assert!(parse_line(&line("not checked", r#","reason":"railroad bridge""#), 1).is_ok());
    }

    #[test]
    fn the_same_reading_matches_and_a_different_one_does_not() {
        let e = parse_line(&line("rejected", r#","reason":"no structure""#), 1).unwrap();
        let ledger = [e];
        assert!(find(&ledger, "a_x_us:b_x_us", &advisory(40.0005, 13.0)).is_some());
        assert!(find(&ledger, "b_x_us:a_x_us", &advisory(40.0005, 13.0)).is_some());
        // Another value at the same place is a new reading.
        assert!(find(&ledger, "a_x_us:b_x_us", &advisory(40.0005, 12.5)).is_none());
        // The same value at the next structure along is a new reading.
        assert!(find(&ledger, "a_x_us:b_x_us", &advisory(40.003, 13.0)).is_none());
        assert!(find(&ledger, "a_x_us:c_x_us", &advisory(40.0, 13.0)).is_none());
    }
}
