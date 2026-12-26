//! The junction audit: what became of every numbered junction on a road
//! the leg drives, each way of travel.
//!
//! A numbered junction within 600 m of the leg's line ends one of two ways
//! for each way of travel it serves: as an exit record for that way, or
//! counted with a named reason (its road crosses the line, the leg joins
//! or leaves the road there, it is on another numbered road, and so on). A junction no reason covers is counted as
//! unexplained, so a read that loses exits shows it in the report rather
//! than at the gate a month later.

use std::collections::BTreeMap;

use ff_core::data::pavement::Ways;

use super::discover::Fate;
use super::discover::MIN_EXIT_SPACING_MI;
use super::record::{bare_ref, ways_of};
use super::spacing::{Dropped, SIDES_APART_MI};
use crate::pyjson::{self, Object, Options, Value};

/// A junction that became a record for its way.
pub const RECORD: &str = "a record for its way";
/// No record of its number for its way nearby, and no reason recorded.
pub const UNEXPLAINED: &str = "no record and no reason";

/// Outcomes summed over the run, by way of travel ("forward", "reverse",
/// or "either" for a junction whose road crosses the line), and one JSON
/// line per junction that is not a record.
#[derive(Debug, Default)]
pub struct Audit {
    pub counts: BTreeMap<(&'static str, &'static str), usize>,
    /// Of those not a record, the ones with no record for their way within
    /// two miles: the driver passes nothing there, so spacing must never
    /// be their reason.
    pub alone: BTreeMap<(&'static str, &'static str), usize>,
    pub lines: Vec<String>,
}

fn expand(ways: Ways) -> &'static [(Ways, &'static str)] {
    match ways {
        Ways::Both => &[(Ways::Forward, "forward"), (Ways::Reverse, "reverse")],
        Ways::Forward => &[(Ways::Forward, "forward")],
        Ways::Reverse => &[(Ways::Reverse, "reverse")],
    }
}

impl Audit {
    /// Settle one leg's junctions against its final records.
    pub fn leg(&mut self, leg: &str, fates: &[Fate], dropped: &[Dropped], records: &[Value]) {
        for fate in fates {
            let Some(ways) = fate.ways else {
                self.count(leg, fate, "either", fate.dropped.unwrap_or(UNEXPLAINED));
                continue;
            };
            for &(way, name) in expand(ways) {
                if let Some(why) = fate.dropped {
                    self.count(leg, fate, name, why);
                    continue;
                }
                let near = |at: f64| (at - fate.at_mi).abs() <= SIDES_APART_MI;
                let recorded = records.iter().filter_map(Value::as_object).any(|o| {
                    bare_ref(o) == fate.exit_ref
                        && ways_of(o).holds(way == Ways::Forward)
                        && o.get("at_mi").and_then(Value::as_f64).is_some_and(near)
                });
                // Where a dropped side settles it, distances run from that
                // side's place (the mean of its junction nodes), as the
                // spacing measured them.
                let (outcome, at) = if recorded {
                    (RECORD, fate.at_mi)
                } else {
                    dropped
                        .iter()
                        .find(|d| {
                            d.exit_ref == fate.exit_ref
                                && d.ways.holds(way == Ways::Forward)
                                && near(d.at_mi)
                        })
                        .map_or((UNEXPLAINED, fate.at_mi), |d| (d.why, d.at_mi))
                };
                let nearest = records
                    .iter()
                    .filter_map(Value::as_object)
                    .filter(|o| ways_of(o).holds(way == Ways::Forward))
                    .filter_map(|o| o.get("at_mi").and_then(Value::as_f64))
                    .map(|m| (m - at).abs())
                    .fold(f64::INFINITY, f64::min);
                // Records keep a tenth of a mile, so a twentieth is rounding.
                if outcome != RECORD && nearest > MIN_EXIT_SPACING_MI + 0.05 {
                    *self.alone.entry((name, outcome)).or_default() += 1;
                }
                self.count(leg, fate, name, outcome);
            }
        }
    }

    fn count(&mut self, leg: &str, fate: &Fate, way: &'static str, outcome: &'static str) {
        *self.counts.entry((way, outcome)).or_default() += 1;
        if outcome != RECORD {
            let mut o = Object::new();
            o.insert("leg", Value::from(leg));
            o.insert("exit_ref", Value::from(fate.exit_ref.as_str()));
            o.insert("at_mi", Value::Float((fate.at_mi * 100.0).round() / 100.0));
            o.insert("way", Value::from(way));
            o.insert("outcome", Value::from(outcome));
            self.lines
                .push(pyjson::dumps(&Value::Object(o), &Options::compact()));
        }
    }

    /// The report: each way's junctions, and how many ended each way.
    pub fn report(&self) -> Vec<String> {
        ["forward", "reverse", "either"]
            .iter()
            .filter_map(|way| {
                let rows: Vec<(&str, usize)> = self
                    .counts
                    .iter()
                    .filter(|((w, _), _)| w == way)
                    .map(|((_, o), n)| (*o, *n))
                    .collect();
                if rows.is_empty() {
                    return None;
                }
                let total: usize = rows.iter().map(|r| r.1).sum();
                let parts: Vec<String> = rows.iter().map(|(o, n)| format!("{n} {o}")).collect();
                Some(format!(
                    "  {way}: {total} numbered junctions: {}.",
                    parts.join("; ")
                ))
            })
            .chain(["forward", "reverse"].iter().map(|way| {
                let rows: Vec<String> = self
                    .alone
                    .iter()
                    .filter(|((w, _), _)| w == way)
                    .map(|((_, o), n)| format!("{n} {o}"))
                    .collect();
                let total: usize = self
                    .alone
                    .iter()
                    .filter(|((w, _), _)| w == way)
                    .map(|(_, n)| n)
                    .sum();
                format!(
                    "  {way}, with no exit that way within two miles: {total}{}{}.",
                    if rows.is_empty() { "" } else { ": " },
                    rows.join("; ")
                )
            }))
            .collect()
    }
}
