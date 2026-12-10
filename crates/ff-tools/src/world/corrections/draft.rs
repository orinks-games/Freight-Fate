//! `speed-limit-corrections --draft FILE`: turn a reviewed list of spans
//! into full ledger records.
//!
//! ```text
//! cargo tools speed-limit-corrections --draft spans.jsonl                  # print the drafts
//! cargo tools speed-limit-corrections --draft spans.jsonl --out ledger.jsonl
//! ```
//!
//! Each candidate line carries the span and its source (`leg`, `from_mi`,
//! `to_mi`, `mph`, `kmh` in Canada, `hgv`, `kind`, `agency`, `dataset`,
//! `url`, `date_read`, `origin`, optional `note`). The draft fills `start`
//! and `end` from the leg's road at those miles (the line and mile scaling
//! the placement check uses), `replaced` from the postings the span covers
//! in the tree as it stands, and `verdict` "corrected". A candidate may
//! carry `"verdict": "confirmed"` instead, for a span where the agency reads
//! the map's own number: it is drafted only when every posting it covers
//! already reads that number (car limits on both sides). Every check the
//! apply step runs is run on each draft; a candidate that fails one, or
//! that would change no mile, is reported and left out, and the rest are
//! drafted. `--out` gets the whole ledger, existing records and drafts
//! sorted together. Nothing in the source tree or the map is written.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use ff_core::pyfmt::round_py_n;

use super::apply;
use super::ledger::{self, Kind, LimitRecord, Verdict};
use crate::pyjson::{self, Object, Options, Value};
use crate::world::osm::geo::LegLine;

/// The fields a candidate may carry. The draft fills the rest.
const CANDIDATE_KEYS: &[&str] = &[
    "leg",
    "from_mi",
    "to_mi",
    "mph",
    "kmh",
    "hgv",
    "kind",
    "agency",
    "dataset",
    "url",
    "date_read",
    "origin",
    "note",
    "verdict",
];

/// What the map holds that the draft reads: each leg by id, its road, and
/// its gameplay rows.
pub struct MapView<'a> {
    pub legs: &'a BTreeMap<String, Value>,
    pub lines: &'a HashMap<String, LegLine>,
    pub gameplay: &'a BTreeMap<String, Vec<Value>>,
    pub canadian: &'a HashSet<String>,
}

/// One drafted record.
#[derive(Debug, Clone)]
pub struct Drafted {
    pub record: LimitRecord,
    /// The record as it goes in the ledger.
    pub raw: Value,
    /// Miles of the span the tree does not already read at the record's
    /// value; for a confirmed record, the span's miles.
    pub miles: f64,
}

/// What a draft run produced.
#[derive(Debug, Default)]
pub struct Draft {
    pub read: usize,
    pub drafted: Vec<Drafted>,
    /// Each refused candidate, with its reason.
    pub refused: Vec<String>,
}

fn corridor_rows(leg: &Value) -> Vec<Value> {
    let mut rows = leg
        .get("corridor")
        .and_then(|c| c.get("speed_limits"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    rows.sort_by(|a, b| {
        let at = |r: &Value| r.get("at_mi").and_then(Value::as_f64).unwrap_or(0.0);
        at(a).total_cmp(&at(b))
    });
    rows
}

/// The full record for a candidate, in the ledger's key order.
fn full_record(
    cand: &Object,
    start: (f64, f64),
    end: (f64, f64),
    replaced: Vec<Value>,
    verdict: Verdict,
) -> Value {
    let point = |(lat, lon): (f64, f64)| {
        Value::Array(vec![
            Value::Float(round_py_n(lat, 5)),
            Value::Float(round_py_n(lon, 5)),
        ])
    };
    let mut out = Object::new();
    let copy = |out: &mut Object, key: &str| {
        if let Some(v) = cand.get(key) {
            out.insert(key, v.clone());
        }
    };
    for key in ["leg", "from_mi", "to_mi"] {
        copy(&mut out, key);
    }
    out.insert("start", point(start));
    out.insert("end", point(end));
    for key in [
        "mph",
        "kmh",
        "hgv",
        "kind",
        "agency",
        "dataset",
        "url",
        "date_read",
    ] {
        copy(&mut out, key);
    }
    out.insert("replaced", Value::Array(replaced));
    copy(&mut out, "origin");
    out.insert("verdict", Value::Str(verdict.as_str().into()));
    copy(&mut out, "note");
    Value::Object(out)
}

/// Whether two spans of one leg overlap.
fn overlaps(a: &ledger::SpanRecord, b: &ledger::SpanRecord) -> bool {
    a.leg == b.leg && a.from_mi < b.to_mi - 1e-6 && b.from_mi < a.to_mi - 1e-6
}

/// Draft one candidate, or say why not.
fn draft_one(
    line_no: usize,
    raw: &Value,
    map: &MapView,
    taken: &[&ledger::SpanRecord],
) -> Result<Drafted, String> {
    let at = format!("candidate line {line_no}");
    let cand = raw
        .as_object()
        .ok_or_else(|| format!("{at}: not a JSON object"))?;
    let unknown: Vec<&str> = cand
        .iter()
        .map(|(k, _)| k.as_str())
        .filter(|k| !CANDIDATE_KEYS.contains(k))
        .collect();
    if !unknown.is_empty() {
        return Err(format!(
            "{at}: fields a draft fills or does not know: {}",
            unknown.join(", ")
        ));
    }
    let id = cand.get("leg").map(Value::py_str).unwrap_or_default();
    let at = format!("{at} ({id})");
    // A draft fills the verdict; a candidate may only ask for "confirmed".
    let verdict = match cand.get("verdict") {
        None => Verdict::Corrected,
        Some(Value::Str(v)) if v == "confirmed" => Verdict::Confirmed,
        Some(other) => {
            return Err(format!(
                "{at}: fields a draft fills or does not know: verdict {} (a candidate may \
                 only carry \"confirmed\")",
                other.py_str()
            ))
        }
    };
    let Some(leg) = map.legs.get(&id) else {
        let reversed = id
            .split_once(':')
            .map(|(a, b)| format!("{b}:{a}"))
            .filter(|r| map.legs.contains_key(r));
        return Err(match reversed {
            Some(r) => format!(
                "{at}: the map stores this leg as {r}; give the span in that direction, with \
                 its miles counted from {}",
                r.split(':').next().unwrap_or_default()
            ),
            None => format!("{at}: no such leg in the world source"),
        });
    };
    let miles = leg.get("miles").and_then(Value::as_f64).unwrap_or(0.0);
    let num = |k: &str| cand.get(k).and_then(Value::as_f64);
    let (Some(from), Some(to)) = (num("from_mi"), num("to_mi")) else {
        return Err(format!("{at}: `from_mi` and `to_mi` must be numbers"));
    };
    let Some(line) = map.lines.get(&id) else {
        return Err(format!(
            "{at}: the leg has no archived road or cached route to place the span on"
        ));
    };
    let start = line.point_at(from, miles);
    let end = line.point_at(to.min(miles), miles);
    let rows = corridor_rows(leg);
    // Empty before the leg's first posting: the span replaced the game's
    // unposted rule, not a posting.
    let replaced: Vec<Value> = apply::covered(&rows, from, to)
        .into_iter()
        .cloned()
        .collect();
    let raw = full_record(cand, start, end, replaced, verdict);
    let record = ledger::parse_limit(&raw, line_no).map_err(|e| format!("{at}: {e}"))?;
    let mut problems = apply::check_on_leg(&record, leg, Some(line), map.canadian);
    problems.extend(apply::truck_guard(&rows, &record));
    if let Some(play) = map.gameplay.get(&id) {
        if let Some(e) = apply::truck_guard(play, &record) {
            problems.push(format!("{e} (gameplay speed_limits.jsonl)"));
        }
    }
    if let Some(other) = taken.iter().find(|t| overlaps(t, &record.span)) {
        problems.push(format!("overlaps {}", other.name()));
    }
    if !problems.is_empty() {
        return Err(format!("{at}: {}", problems.join("; ")));
    }
    let changed = apply::miles_changed(&rows, &record, miles);
    if verdict == Verdict::Confirmed {
        if changed > 1e-9 || record.hgv {
            return Err(format!(
                "{at}: confirmed, but the map does not read {}{} across miles {from}-{to}; a \
                 confirmed span changes no number",
                record.mph,
                if record.hgv { " (truck)" } else { "" }
            ));
        }
        return Ok(Drafted {
            miles: record.span.to_mi.min(miles) - record.span.from_mi,
            record,
            raw,
        });
    }
    if changed <= 1e-9 {
        return Err(format!(
            "{at}: the map already reads {} across miles {from}-{to}; nothing would change",
            record.mph
        ));
    }
    Ok(Drafted {
        record,
        raw,
        miles: changed,
    })
}

/// Draft every candidate in `text` against the map and the existing
/// ledger. `Err` only when a line is not JSON.
pub fn draft(text: &str, existing: &[LimitRecord], map: &MapView) -> Result<Draft, Vec<String>> {
    let mut out = Draft::default();
    for (line_no, raw) in ledger::records(text)? {
        out.read += 1;
        let mut taken: Vec<&ledger::SpanRecord> = existing.iter().map(|r| &r.span).collect();
        taken.extend(out.drafted.iter().map(|d| &d.record.span));
        match draft_one(line_no, &raw, map, &taken) {
            Ok(d) => out.drafted.push(d),
            Err(e) => out.refused.push(e),
        }
    }
    // A span on unposted miles must end at a posting or where another span
    // starts; refusing one can strand the span before it, so repeat.
    while let Some((i, why)) = out.drafted.iter().enumerate().find_map(|(i, d)| {
        let id = &d.record.span.leg;
        let leg = map.legs.get(id)?;
        let miles = leg.get("miles").and_then(Value::as_f64).unwrap_or(0.0);
        let starts: Vec<f64> = existing
            .iter()
            .map(|r| &r.span)
            .chain(out.drafted.iter().map(|x| &x.record.span))
            .filter(|s| &s.leg == id)
            .map(|s| s.from_mi)
            .collect();
        apply::unposted_end(&corridor_rows(leg), &d.record, miles, &starts).map(|e| (i, e))
    }) {
        out.drafted.remove(i);
        out.refused.push(why);
    }
    Ok(out)
}

fn dump(v: &Value) -> String {
    pyjson::dumps(v, &Options::compact())
}

/// The whole ledger: the existing file's lines as they are, and the drafts,
/// sorted by leg then `from_mi`. Checked by loading it back.
pub fn ledger_text(existing_text: &str, drafted: &[Drafted]) -> Result<String, String> {
    let mut lines: Vec<(String, f64, String)> = Vec::new();
    for line in existing_text.lines().filter(|l| !l.trim().is_empty()) {
        let raw = pyjson::loads(line).map_err(|e| format!("the ledger is not JSON: {e}"))?;
        lines.push((
            raw.get("leg").map(Value::py_str).unwrap_or_default(),
            raw.get("from_mi").and_then(Value::as_f64).unwrap_or(0.0),
            line.to_string(),
        ));
    }
    for d in drafted {
        lines.push((
            d.record.span.leg.clone(),
            d.record.span.from_mi,
            dump(&d.raw),
        ));
    }
    lines.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut text: String = lines.into_iter().map(|(_, _, l)| l + "\n").collect();
    if text.is_empty() {
        text.push('\n');
    }
    ledger::parse_limit_ledger(&text).map_err(|e| {
        format!(
            "the drafted ledger does not load back:\n  {}",
            e.join("\n  ")
        )
    })?;
    Ok(text)
}

/// Print the run's summary.
pub fn summary(d: &Draft) -> String {
    let confirmed = |x: &&Drafted| x.record.span.verdict == Verdict::Confirmed;
    let miles = |kind: Kind| -> f64 {
        d.drafted
            .iter()
            .filter(|x| x.record.span.kind == kind && !confirmed(x))
            .map(|x| x.miles)
            .fold(0.0, |a, b| a + b)
    };
    let (read, derived, assumed) = (
        miles(Kind::Read),
        miles(Kind::Derived),
        miles(Kind::Assumed),
    );
    let (n_confirmed, confirmed_mi) = d
        .drafted
        .iter()
        .filter(confirmed)
        .fold((0, 0.0), |(n, m), x| (n + 1, m + x.miles));
    let mut out = format!(
        "{} candidates read: {} drafted, {} refused. {:.1} miles would change: {:.1} read, \
         {:.1} derived, {:.1} assumed. {n_confirmed} confirmed spans, {confirmed_mi:.1} \
         miles, change no number.",
        d.read,
        d.drafted.len(),
        d.refused.len(),
        read + derived + assumed,
        read,
        derived,
        assumed
    );
    if assumed > read {
        out.push_str(
            "\nWARNING: most of the drafted miles are ASSUMED: statute defaults, not values an \
             agency publishes.",
        );
    }
    for r in &d.refused {
        out.push_str(&format!("\n  refused: {r}"));
    }
    out
}

/// Whether two paths name one file, whether or not `a` exists yet.
fn same_file(a: &Path, b: &Path) -> bool {
    let resolve = |p: &Path| -> Option<PathBuf> {
        if let Ok(full) = std::fs::canonicalize(p) {
            return Some(full);
        }
        let parent = p
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        Some(std::fs::canonicalize(parent).ok()?.join(p.file_name()?))
    };
    a == b || (resolve(a).is_some() && resolve(a) == resolve(b))
}

/// The `--draft` command: `source` is the world source root; `out` the file
/// to write the whole ledger to, never the ledger in the tree.
pub fn run(
    candidates: &Path,
    out: Option<&Path>,
    source: &Path,
    existing: &[LimitRecord],
    map: &MapView,
) -> crate::util::Result<i32> {
    let ledger_path = ledger::speed_limit_ledger_path(source);
    if out.is_some_and(|o| same_file(o, &ledger_path)) {
        return Err(format!(
            "--out must not be the ledger in the source tree ({}); write the draft \
             elsewhere, review it, then copy it in",
            ledger_path.display()
        ));
    }
    let text = crate::util::read_text(candidates)?;
    let drafted = draft(&text, existing, map).map_err(|e| e.join("\n"))?;
    let existing_text = crate::util::read_text_lf(&ledger_path).unwrap_or_default();
    let whole = ledger_text(&existing_text, &drafted.drafted)?;
    match out {
        Some(path) => {
            crate::util::write_text(path, &whole)?;
            println!("Wrote the whole ledger to {}.", path.display());
        }
        None => {
            for d in &drafted.drafted {
                println!("{}", dump(&d.raw));
            }
        }
    }
    println!("{}", summary(&drafted));
    Ok(0)
}

#[cfg(test)]
#[path = "draft_tests.rs"]
mod tests;
