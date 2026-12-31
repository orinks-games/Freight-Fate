//! Totals over a `rail-layer` run: what it printed and what goes in the
//! layer's meta.

use std::collections::{BTreeMap, BTreeSet};

use super::export::Confidence;
use super::matching::LegRail;

/// Totals over a run.
#[derive(Debug, Clone, Default)]
pub struct Totals {
    pub legs: usize,
    pub legs_with_rail: usize,
    pub crossings: usize,
    pub separations: usize,
    pub beside: usize,
    pub beside_mi: f64,
    pub side_crossings: usize,
    pub left_off: BTreeMap<String, usize>,
    pub unexplained: usize,
    pub assumed: usize,
    pub values: usize,
    /// Records kept whose line a second source says carries no trains:
    /// `(crossings, separations, beside)`.
    pub conflicts: (usize, usize, usize),
    /// Distinct lines written, and those whose train counts are assumed.
    pub lines: BTreeSet<String>,
    pub assumed_lines: BTreeSet<String>,
    /// Locomotive lines with no train because only Locomotive's word says
    /// trains run (`locomotive_traffic_alone`), and the records on them:
    /// `(lines, separations, beside)`.
    pub locomotive_alone: BTreeSet<String>,
    pub locomotive_alone_records: (usize, usize),
}

impl Totals {
    pub fn add(&mut self, r: &LegRail) {
        self.legs += 1;
        self.legs_with_rail += usize::from(!r.is_empty());
        self.crossings += r.crossings.len();
        self.separations += r.separations.len();
        self.beside += r.beside.len();
        self.beside_mi += r.beside.iter().map(|b| b.to_mi - b.from_mi).sum::<f64>();
        self.side_crossings += r
            .beside
            .iter()
            .map(|b| b.side_crossings.len())
            .sum::<usize>();
        for row in r
            .rows
            .iter()
            .filter(|r| r.verdict == "left off" || r.verdict == "conflict")
        {
            let key = if row.reason.starts_with("on another road") {
                "on another road".to_string()
            } else if row.reason.starts_with("same place") {
                "same place as another record".to_string()
            } else if row.reason.contains("no third reading") {
                "conflict: two sources disagree on which is on top and no third settles it; \
                 kept as assumed"
                    .to_string()
            } else if row.reason.contains("on which is on top") {
                "conflict: outvoted on which is on top by the other sources here".to_string()
            } else if row.reason.starts_with("names another road") {
                "names another road; a record here names the leg's road".to_string()
            } else if row
                .reason
                .starts_with("OpenStreetMap has no level crossing")
            {
                "Transport Canada row with no OpenStreetMap level crossing within 60 m".to_string()
            } else if row.reason.starts_with("conflict: disagrees") {
                "conflict: at grade, where a record says separated; nothing blocks".to_string()
            } else if row.reason.starts_with("OpenStreetMap calls") {
                "conflict: OpenStreetMap calls the track out of use; kept with no trains"
                    .to_string()
            } else if row.reason.starts_with("conflict: the export says level") {
                "conflict: \"level\" on its own track's bridge or tunnel; a separation".to_string()
            } else {
                row.reason.clone()
            };
            *self.left_off.entry(key).or_default() += 1;
        }
        self.unexplained += r.unexplained.len();
        let c = |l: &super::matching::LineOut| usize::from(l.conflict.is_some());
        self.conflicts.0 += r.crossings.iter().map(|x| c(&x.line)).sum::<usize>();
        self.conflicts.1 += r.separations.iter().map(|x| c(&x.line)).sum::<usize>();
        self.conflicts.2 += r.beside.iter().map(|x| c(&x.line)).sum::<usize>();
        let (a, n) = r.assumed_values();
        self.assumed += a;
        self.values += n;
        let all = r
            .crossings
            .iter()
            .map(|x| &x.line)
            .chain(r.separations.iter().map(|x| &x.line))
            .chain(r.beside.iter().map(|x| &x.line));
        let alone = |l: &super::matching::LineOut| {
            l.conflict.as_deref() == Some(super::federal_link::LOCOMOTIVE_ALONE)
        };
        self.locomotive_alone_records.0 += r.separations.iter().filter(|x| alone(&x.line)).count();
        self.locomotive_alone_records.1 += r.beside.iter().filter(|x| alone(&x.line)).count();
        for l in all {
            if alone(l) {
                self.locomotive_alone.insert(l.segment.clone());
            }
            self.lines.insert(l.segment.clone());
            if l.trains_kind == Confidence::Assumed {
                self.assumed_lines.insert(l.segment.clone());
            }
        }
    }

    /// The share of lines written whose train counts are assumed.
    pub fn assumed_line_share(&self) -> f64 {
        if self.lines.is_empty() {
            0.0
        } else {
            self.assumed_lines.len() as f64 / self.lines.len() as f64
        }
    }

    pub fn assumed_share(&self) -> f64 {
        if self.values == 0 {
            0.0
        } else {
            self.assumed as f64 / self.values as f64
        }
    }

    pub fn print(&self) {
        println!(
            "{} legs read; {} take railway records: {} crossings at grade, {} separations, \
             {} stretches beside the road ({:.1} mi, {} side crossings).",
            self.legs,
            self.legs_with_rail,
            self.crossings,
            self.separations,
            self.beside,
            self.beside_mi,
            self.side_crossings
        );
        if self.conflicts != (0, 0, 0) {
            println!(
                "Kept with no trains, a second source calling the track out of use or heritage: {} crossings, \
                 {} separations, {} stretches beside the road.",
                self.conflicts.0, self.conflicts.1, self.conflicts.2
            );
        }
        println!("Records near the road left off:");
        for (why, n) in &self.left_off {
            println!("  {n:>5}  {why}");
        }
        println!(
            "{} places where the lines cross and no record says how.",
            self.unexplained
        );
        println!(
            "Lines with assumed train counts: {} of {} ({:.0}%)",
            self.assumed_lines.len(),
            self.lines.len(),
            self.assumed_line_share() * 100.0
        );
        let share = self.assumed_share();
        println!(
            "Assumed values: {} of {} ({:.0}%){}",
            self.assumed,
            self.values,
            share * 100.0,
            if share > 0.5 {
                "  -- MOSTLY ASSUMED"
            } else {
                ""
            }
        );
    }
}
