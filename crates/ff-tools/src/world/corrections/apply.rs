//! Applying speed limit corrections to a leg's step function.
//!
//! A posting row is `{at_mi, mph, ...}`: the limit from that mile to the
//! next row. A record covers `[from_mi, to_mi)`. Inside it the record's
//! value is read; postings that began inside are removed; at `to_mi` the
//! value the original profile had there resumes, so no mile outside the
//! span changes. Applying the same record again gives the same rows.

use std::collections::HashSet;

use super::ledger::{Kind, LimitRecord, SpanRecord};
use crate::pyjson::{Object, Value};
use crate::world::osm::geo::{haversine_m, LegLine};
use crate::world::osm::region::LegRegions;

/// How far a span's `start` or `end` may sit from the leg's road at its
/// mile before the record is refused as misplaced.
pub const PLACEMENT_M: f64 = 150.0;

/// Every applied posting's `source` starts with one of these. The read
/// prefix is the one the game's load-time filter checks, so the two cannot
/// drift.
pub use ff_core::data::world_parsing::AGENCY_READ_PREFIX as READ_PREFIX;
pub const ASSUMED_PREFIX: &str = "Assumed (statute default): ";
pub use ff_core::data::world_parsing::DERIVED_LOWER_PREFIX as DERIVED_PREFIX;

const EPS: f64 = 1e-6;

/// Which file a row list comes from: the world source corridor, or the
/// gameplay `speed_limits.jsonl` (which carries the leg id on each row).
#[derive(Debug, Clone, Copy)]
pub enum RowShape<'a> {
    World,
    Gameplay(&'a str),
}

fn at(row: &Value) -> f64 {
    row.get("at_mi").and_then(Value::as_f64).unwrap_or(0.0)
}

fn mph_of(row: &Value) -> Option<i64> {
    row.get("mph").and_then(Value::as_i64)
}

fn hgv_of(row: &Value) -> bool {
    matches!(row.get("hgv"), Some(Value::Bool(true)))
}

/// The one-sentence `source` an applied posting carries.
pub fn source_of(span: &SpanRecord) -> String {
    let prefix = match span.kind {
        Kind::Read => READ_PREFIX,
        Kind::Assumed => ASSUMED_PREFIX,
        Kind::Derived => DERIVED_PREFIX,
    };
    let mut parts: Vec<&str> = [span.agency.as_str(), span.dataset.as_str()]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect();
    let read = format!("read {}", span.date_read);
    if !span.date_read.is_empty() {
        parts.push(&read);
    }
    if parts.is_empty() {
        return format!("{prefix}no agency publishes this value.");
    }
    format!("{prefix}{}.", parts.join(", "))
}

/// The posting the record writes at `from_mi`.
pub fn posting_row(rec: &LimitRecord, shape: RowShape) -> Value {
    let mut row = Object::new();
    let source = Value::Str(source_of(&rec.span));
    match shape {
        RowShape::World => {
            row.insert("at_mi", Value::Float(rec.span.from_mi));
            row.insert("mph", Value::Int(i128::from(rec.mph)));
            if let Some(kmh) = rec.kmh {
                row.insert("kmh", Value::Int(i128::from(kmh)));
            }
            row.insert("source", source);
            row.insert("hgv", Value::Bool(rec.hgv));
        }
        // The gameplay file is written with sorted keys, and read back so.
        RowShape::Gameplay(leg) => {
            row.insert("at_mi", Value::Float(rec.span.from_mi));
            row.insert("hgv", Value::Bool(rec.hgv));
            if let Some(kmh) = rec.kmh {
                row.insert("kmh", Value::Int(i128::from(kmh)));
            }
            row.insert("leg", Value::Str(leg.to_string()));
            row.insert("mph", Value::Int(i128::from(rec.mph)));
            row.insert("source", source);
        }
    }
    Value::Object(row)
}

fn gap_row(at_mi: f64, shape: RowShape) -> Value {
    let mut row = Object::new();
    row.insert("at_mi", Value::Float(at_mi));
    if let RowShape::Gameplay(leg) = shape {
        row.insert("hgv", Value::Bool(false));
        row.insert("leg", Value::Str(leg.to_string()));
    }
    row.insert("mph", Value::Null);
    Value::Object(row)
}

/// The row in force at `mile` (the last one starting at or before it).
fn in_force(rows: &[Value], mile: f64) -> Option<&Value> {
    rows.iter().rfind(|r| at(r) <= mile + EPS)
}

/// The rows whose run overlaps `[from, to)`: the one in force at `from`,
/// and every one that starts inside. `rows` must be sorted by `at_mi`.
pub fn covered(rows: &[Value], from: f64, to: f64) -> Vec<&Value> {
    let first = rows.iter().rposition(|r| at(r) <= from + EPS);
    rows.iter()
        .enumerate()
        .filter(|(i, r)| Some(*i) == first || (at(r) > from + EPS && at(r) < to - EPS))
        .map(|(_, r)| r)
        .collect()
}

fn is_truck(row: &Value) -> bool {
    hgv_of(row) && mph_of(row).is_some()
}

/// Whether the record leaves truck postings inside its span standing.
fn keeps_trucks(rec: &LimitRecord) -> bool {
    rec.truck_limit_stands && !rec.hgv
}

/// The span cut at every posting that starts inside it: `(from, to, row in
/// force)`. `sorted` must be sorted by `at_mi`.
fn pieces(sorted: &[Value], from: f64, to: f64) -> Vec<(f64, f64, Option<&Value>)> {
    let mut bounds: Vec<f64> = vec![from];
    bounds.extend(
        sorted
            .iter()
            .map(at)
            .filter(|m| *m > from + EPS && *m < to - EPS),
    );
    bounds.push(to);
    bounds
        .windows(2)
        .map(|w| (w[0], w[1], in_force(sorted, w[0])))
        .collect()
}

/// The truck limits a `truck_limit_stands` record leaves standing in its
/// span: `(mph, from, to)`, cut to the span.
pub fn truck_limits_standing(rows: &[Value], rec: &LimitRecord) -> Vec<(i64, f64, f64)> {
    if !keeps_trucks(rec) {
        return Vec::new();
    }
    let mut sorted: Vec<Value> = rows.to_vec();
    sorted.sort_by(|a, b| at(a).total_cmp(&at(b)));
    let mut out: Vec<(i64, f64, f64)> = Vec::new();
    for (a, b, row) in pieces(&sorted, rec.span.from_mi, rec.span.to_mi) {
        let Some(row) = row.filter(|r| is_truck(r)) else {
            continue;
        };
        let mph = mph_of(row).unwrap_or_default();
        match out.last_mut() {
            Some(last) if last.0 == mph && (last.2 - a).abs() < EPS => last.2 = b,
            _ => out.push((mph, a, b)),
        }
    }
    out
}

/// `rows` with the record applied. `leg_miles` is the leg's length: a span
/// that runs to the end needs nothing to resume.
pub fn apply(rows: &[Value], rec: &LimitRecord, leg_miles: f64, shape: RowShape) -> Vec<Value> {
    let (from, to) = (rec.span.from_mi, rec.span.to_mi);
    let mut sorted: Vec<Value> = rows.to_vec();
    sorted.sort_by(|a, b| at(a).total_cmp(&at(b)));
    let resume = if to >= leg_miles - EPS || sorted.iter().any(|r| (at(r) - to).abs() < EPS) {
        None
    } else {
        Some(match in_force(&sorted, to) {
            Some(r) => {
                let mut r = r.clone();
                if let Some(o) = r.as_object_mut() {
                    o.insert("at_mi", Value::Float(to));
                }
                r
            }
            // Nothing was posted before: the road past the span goes back
            // to the game's own unposted rule.
            None => gap_row(to, shape),
        })
    };
    let inside: Vec<Value> = if keeps_trucks(rec) {
        // The car value around each truck posting, the truck postings as
        // they were read.
        let mut inside: Vec<Value> = Vec::new();
        let mut car_open = false;
        for (a, _, row) in pieces(&sorted, from, to) {
            match row.filter(|r| is_truck(r)) {
                // A truck posting that began before the span runs on.
                Some(truck) => {
                    if at(truck) >= a - EPS {
                        inside.push(truck.clone());
                    }
                    car_open = false;
                }
                None => {
                    if !car_open {
                        let mut r = posting_row(rec, shape);
                        if let Some(o) = r.as_object_mut() {
                            o.insert("at_mi", Value::Float(a));
                        }
                        inside.push(r);
                    }
                    car_open = true;
                }
            }
        }
        inside
    } else {
        vec![posting_row(rec, shape)]
    };
    let mut out: Vec<Value> = sorted
        .into_iter()
        .filter(|r| at(r) < from - EPS || at(r) >= to - EPS)
        .collect();
    out.extend(inside);
    out.extend(resume);
    out.sort_by(|a, b| at(a).total_cmp(&at(b)));
    out
}

/// A car value must never overwrite a truck limit. `Some(message)` when the
/// record is a car value and a truck posting runs inside its span.
pub fn truck_guard(rows: &[Value], rec: &LimitRecord) -> Option<String> {
    if rec.hgv || rec.truck_limit_stands {
        return None;
    }
    let mut sorted: Vec<Value> = rows.to_vec();
    sorted.sort_by(|a, b| at(a).total_cmp(&at(b)));
    covered(&sorted, rec.span.from_mi, rec.span.to_mi)
        .into_iter()
        .find(|r| hgv_of(r) && mph_of(r).is_some())
        .map(|r| {
            format!(
                "{}: a car value (hgv false) would overwrite the truck limit {} posted at mile {}",
                rec.span.name(),
                mph_of(r).unwrap_or_default(),
                at(r)
            )
        })
}

/// A span may start on miles the map has no posting for (before a leg's
/// first posting), but it must not end on them: the step function it writes
/// cannot go back to "no posting" before its first row. `Some(message)` when
/// the record ends where no row at all is in force in `rows` and none of
/// `starts` (the other records of the leg) begins. A coverage gap's own row
/// (`mph` null) is a row: a span may end where a gap starts or inside one,
/// and the gap resumes after it.
pub fn unposted_end(
    rows: &[Value],
    rec: &LimitRecord,
    leg_miles: f64,
    starts: &[f64],
) -> Option<String> {
    let to = rec.span.to_mi;
    if to >= leg_miles - EPS || starts.iter().any(|s| (s - to).abs() < EPS) {
        return None;
    }
    let mut sorted: Vec<Value> = rows.to_vec();
    sorted.sort_by(|a, b| at(a).total_cmp(&at(b)));
    if in_force(&sorted, to).is_some() {
        return None;
    }
    Some(format!(
        "{}: ends at mile {to}, before the leg's first posting, where no other record starts; a \
         span on unposted miles must end at a posting or where another span starts",
        rec.span.name()
    ))
}

/// Miles inside the span where `rows` do not already read the record.
pub fn miles_changed(rows: &[Value], rec: &LimitRecord, leg_miles: f64) -> f64 {
    let mut sorted: Vec<Value> = rows.to_vec();
    sorted.sort_by(|a, b| at(a).total_cmp(&at(b)));
    let (from, to) = (rec.span.from_mi, rec.span.to_mi.min(leg_miles));
    pieces(&sorted, from, to)
        .into_iter()
        // A truck posting that stands is not the record's to change.
        .filter(|(_, _, row)| !(keeps_trucks(rec) && row.is_some_and(is_truck)))
        .filter(|(_, _, row)| {
            !row.is_some_and(|r| {
                mph_of(r) == Some(rec.mph)
                    && hgv_of(r) == rec.hgv
                    && r.get("kmh").and_then(Value::as_i64) == rec.kmh
            })
        })
        .map(|(a, b, _)| b - a)
        .sum()
}

/// One posting's value and whether it is a truck limit.
pub type Reading = (Option<i64>, bool);

fn reading(row: &Value) -> Reading {
    (mph_of(row), hgv_of(row))
}

/// What a fresh reading says over a record's span.
#[derive(Debug, Clone, PartialEq)]
pub enum Agreement {
    /// Every posting over the span reads the record's value.
    Agrees,
    /// Something else; the values read, in order, each with its truck flag.
    Disagrees(Vec<Reading>),
}

/// Compare a fresh profile with a record over its span. A posting agrees
/// only when both its value and its truck flag match the record.
pub fn agreement(rows: &[Value], rec: &LimitRecord) -> Agreement {
    let mut sorted: Vec<Value> = rows.to_vec();
    sorted.sort_by(|a, b| at(a).total_cmp(&at(b)));
    let covered: Vec<&Value> = covered(&sorted, rec.span.from_mi, rec.span.to_mi)
        .into_iter()
        .filter(|r| !(keeps_trucks(rec) && is_truck(r)))
        .collect();
    if covered.is_empty() && keeps_trucks(rec) {
        return Agreement::Agrees;
    }
    let values: Vec<Reading> = covered.iter().map(|r| reading(r)).collect();
    if !covered.is_empty() && values.iter().all(|v| *v == (Some(rec.mph), rec.hgv)) {
        Agreement::Agrees
    } else {
        Agreement::Disagrees(values)
    }
}

/// The readings a record's `replaced` list holds, for comparing a fresh
/// reading with what was refused or corrected before.
pub fn replaced_values(rec: &LimitRecord) -> Vec<Reading> {
    rec.span.replaced.iter().map(reading).collect()
}

/// Checks that need the leg: the span lies on it, its ends sit on its road,
/// and a Canadian span carries its km/h. Returns every problem found.
pub fn check_on_leg(
    rec: &LimitRecord,
    leg: &Value,
    line: Option<&LegLine>,
    canadian: &HashSet<String>,
) -> Vec<String> {
    let name = rec.span.name();
    let mut errors = Vec::new();
    let miles = leg.get("miles").and_then(Value::as_f64).unwrap_or(0.0);
    if rec.span.to_mi > miles + 0.05 {
        errors.push(format!("{name}: runs past the leg's end at mile {miles}"));
    }
    let Some(line) = line else {
        errors.push(format!(
            "{name}: the leg has no archived road or cached route to place the span on"
        ));
        return errors;
    };
    for (label, mile, (lat, lon)) in [
        ("start", rec.span.from_mi, rec.span.start),
        ("end", rec.span.to_mi, rec.span.end),
    ] {
        let (rlat, rlon) = line.point_at(mile, miles);
        let off = haversine_m(lat, lon, rlat, rlon);
        if off > PLACEMENT_M {
            errors.push(format!(
                "{name}: `{label}` is {off:.0} m from the leg's road at mile {mile} \
                 ({rlat:.5}, {rlon:.5}); the most allowed is {PLACEMENT_M:.0} m"
            ));
        }
    }
    let regions = LegRegions::of(leg, line, canadian);
    let canada = regions.in_canada(rec.span.from_mi) || regions.in_canada(rec.span.to_mi - 0.01);
    match (canada, rec.kmh) {
        (true, None) => errors.push(format!(
            "{name}: a span in Canada needs `kmh`, the number on the sign"
        )),
        (false, Some(_)) => errors.push(format!("{name}: `kmh` is only for a span in Canada")),
        _ => {}
    }
    errors
}

#[cfg(test)]
#[path = "apply_tests.rs"]
mod tests;
