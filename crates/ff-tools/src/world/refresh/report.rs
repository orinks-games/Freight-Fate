//! The report a refresh or a gate run writes (refresh gate plan, Part 6,
//! step 4): what ran, every flag, how much of the map changed, the biggest
//! changes, the provenance ratio and the leg to drive.

use std::fmt::Write as _;

use super::gate::{GateResult, Status};
use super::resolution::FlagState;
use super::rules::RULES;

/// One step the refresh ran.
#[derive(Debug, Clone)]
pub struct Step {
    pub name: String,
    pub ok: bool,
    pub secs: f64,
    pub log: String,
    /// The last lines the tool printed: its own summary.
    pub tail: Vec<String>,
}

/// How a run was set up, for the report's head.
#[derive(Debug, Default)]
pub struct Head {
    pub title: String,
    pub planet_date: String,
    pub cut: String,
    pub mode: String,
    pub layers: Vec<String>,
    pub ledgers: Vec<String>,
    /// Hand-curated files the refresh does not touch.
    pub left_alone: Vec<String>,
}

/// Most flags of one rule listed in the report; `flags.jsonl` has them all.
const LISTED_PER_RULE: usize = 60;

fn pct(part: f64, whole: f64) -> String {
    if whole <= 0.0 {
        return "0%".into();
    }
    format!("{:.2}%", 100.0 * part / whole)
}

pub fn render(head: &Head, steps: &[Step], gate: Option<&GateResult>) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "# {}\n", head.title);
    if !head.planet_date.is_empty() {
        let _ = writeln!(s, "- OpenStreetMap planet date: {}", head.planet_date);
    }
    if !head.cut.is_empty() {
        let _ = writeln!(s, "- Cut: `{}`", head.cut);
    }
    if !head.mode.is_empty() {
        let _ = writeln!(s, "- Run: {}", head.mode);
    }
    if !head.layers.is_empty() {
        let _ = writeln!(s, "- Layers: {}", head.layers.join(", "));
    }
    if !head.ledgers.is_empty() {
        let _ = writeln!(s, "- Ledgers kept: {}", head.ledgers.join(", "));
    }
    if !head.left_alone.is_empty() {
        let _ = writeln!(
            s,
            "- Left alone, curated by hand: {}",
            head.left_alone.join("; ")
        );
    }
    if let Some(g) = gate {
        let verdict = if g.failing() == 0 && steps.iter().all(|s| s.ok) {
            "PASS"
        } else {
            "FAIL"
        };
        let _ = writeln!(s, "- Result: **{verdict}**");
        let _ = writeln!(s, "- Compared: {} against {}", g.new, g.base);
    }

    if !steps.is_empty() {
        s.push_str("\n## Steps\n\n");
        for step in steps {
            let _ = writeln!(
                s,
                "- {} {}, {:.0} s. Log: `{}`",
                step.name,
                if step.ok { "ok" } else { "FAILED" },
                step.secs,
                step.log
            );
            for line in &step.tail {
                let _ = writeln!(s, "  - `{}`", line.replace('`', "'"));
            }
        }
    }

    let Some(g) = gate else { return s };
    let st = &g.stats;
    s.push_str("\n## Flags\n\n");
    let open_blocking = g.failing();
    let _ = writeln!(
        s,
        "{} flags. {open_blocking} are open on a blocking rule and fail the run. \
         {} corrections ledger records were read as pins.\n",
        g.found.len(),
        g.pins
    );
    s.push_str(
        "A report-only rule lists what it would flag and fails nothing. Its bar is \
         not calibrated yet; three refreshes set it. Resolve a flag with \
         `cargo tools osm-refresh resolve ID --as confirm|reject|no-source ...`.\n",
    );
    for rule in RULES {
        let of_rule: Vec<_> = g
            .found
            .iter()
            .filter(|f| f.flag.rule.name == rule.name)
            .collect();
        let open = of_rule
            .iter()
            .filter(|f| f.status == Status::State(FlagState::Open))
            .count();
        let _ = writeln!(
            s,
            "\n### {} ({}, {})\n\n{} {}\n\n{} {}, {open} open.",
            rule.name,
            rule.layer,
            if rule.blocking {
                "blocking"
            } else {
                "report only"
            },
            rule.says,
            rule.bar,
            of_rule.len(),
            if of_rule.len() == 1 { "flag" } else { "flags" }
        );
        if !of_rule.is_empty() {
            s.push('\n');
        }
        for f in of_rule.iter().take(LISTED_PER_RULE) {
            let span = if (f.flag.to_mi - f.flag.from_mi).abs() < 0.05 {
                format!("mile {:.1}", f.flag.from_mi)
            } else {
                format!("miles {:.1} to {:.1}", f.flag.from_mi, f.flag.to_mi)
            };
            let was = if f.flag.was.is_empty() {
                String::new()
            } else {
                format!(" (was {})", f.flag.was)
            };
            let _ = writeln!(
                s,
                "- `{}` {} {span}: {}{was}. {}.",
                f.id,
                f.flag.leg,
                f.flag.reading,
                f.status.word()
            );
        }
        if of_rule.len() > LISTED_PER_RULE {
            let _ = writeln!(
                s,
                "- ... and {} more in flags.jsonl.",
                of_rule.len() - LISTED_PER_RULE
            );
        }
    }

    s.push_str("\n## How much changed\n\n");
    let _ = writeln!(
        s,
        "- Legs compared: {}. New legs: {}. Legs gone: {}.",
        st.legs,
        st.new_legs.len(),
        st.gone_legs.len()
    );
    let _ = writeln!(
        s,
        "- Road miles with a changed speed limit: {:.1} of {:.0} ({}).",
        st.limit_changed_mi,
        st.road_mi,
        pct(st.limit_changed_mi, st.road_mi)
    );
    let _ = writeln!(
        s,
        "- Road miles with a changed lane count: {:.1} ({}).",
        st.lane_changed_mi,
        pct(st.lane_changed_mi, st.road_mi)
    );
    for (key, n) in &st.legs_changed {
        let _ = writeln!(
            s,
            "- Legs whose `{key}` values changed (source notes aside): {n} ({}).",
            pct(*n as f64, st.legs as f64)
        );
    }
    s.push_str(
        "\nThe layer change share has no cutoff yet (report only). The first three \
         refreshes record what a normal month looks like.\n",
    );

    s.push_str("\n## Ten biggest changes\n\n");
    if st.changes.is_empty() {
        s.push_str("No leg changed its speed limits or lane counts.\n");
    }
    for c in st.changes.iter().take(10) {
        let _ = writeln!(
            s,
            "- {} ({}, {}): {:.1} miles of speed limits, {:.1} miles of lanes.",
            c.leg, c.state, c.highway, c.limit_mi, c.lane_mi
        );
    }

    s.push_str("\n## Provenance\n\n");
    let other = st
        .postings
        .saturating_sub(st.postings_agency + st.postings_assumed);
    let _ = writeln!(
        s,
        "Speed limit postings: {} in all. Agency readings: {} ({}). Assumed: {} ({}). \
         OpenStreetMap readings and the rest: {} ({}).",
        st.postings,
        st.postings_agency,
        pct(st.postings_agency as f64, st.postings as f64),
        st.postings_assumed,
        pct(st.postings_assumed as f64, st.postings as f64),
        other,
        pct(other as f64, st.postings as f64)
    );

    s.push_str("\n## Leg to drive\n\n");
    match st.changes.first() {
        Some(c) => {
            let _ = writeln!(
                s,
                "{} ({}): the most changed miles. Drive it on the agent server with \
                 Facility streets off.",
                c.leg, c.highway
            );
        }
        None => s.push_str("Nothing changed, so there is no leg to drive.\n"),
    }
    s
}
