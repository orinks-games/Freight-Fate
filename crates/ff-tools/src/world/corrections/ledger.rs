//! Reading a corrections ledger: one JSON record per line, each one span of
//! one leg, with the source that says what the road really is there.
//!
//! The span fields ([`SpanRecord`]) are shared by every layer; a layer adds
//! its own value fields (the speed limit ledger adds `mph`, `kmh` and `hgv`,
//! see [`LimitRecord`]). Everything here is checked without the map: the
//! checks that need the leg (does it exist, do the ends sit on its road) are
//! in [`super::apply`].

use std::path::{Path, PathBuf};

use crate::pyjson::{self, Value};

/// Where the speed limit ledger lives, under the world source tree.
pub fn speed_limit_ledger_path(source_root: &Path) -> PathBuf {
    source_root.join("corrections").join("speed_limits.jsonl")
}

/// What kind of value a record holds (CLAUDE.md, Provenance).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The agency that owns the road publishes it.
    Read,
    /// No agency publishes it; the statute default stands in.
    Assumed,
    /// Two sources disagree and a stated rule picks the number (the lower
    /// of an agency layer and a recently edited OpenStreetMap). Neither an
    /// agency reading nor a statute default: the `dataset` names both
    /// inputs and the rule, and the `note` says why.
    Derived,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Read => "read",
            Kind::Assumed => "assumed",
            Kind::Derived => "derived",
        }
    }
}

/// Where the record came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Audit,
    PlayerReport,
    RefreshFlag,
}

impl Origin {
    pub fn as_str(self) -> &'static str {
        match self {
            Origin::Audit => "audit",
            Origin::PlayerReport => "player report",
            Origin::RefreshFlag => "refresh flag",
        }
    }
}

/// What the record decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Our map was wrong; the record's value replaces it.
    Corrected,
    /// A re-read offered a different value and it was refused; the record's
    /// value is ours and stays, and `replaced` holds the refused reading.
    Rejected,
    /// The agency reads the map's own number; the record changes no limit
    /// and pins the number to the agency. Always a "read" record.
    Confirmed,
}

impl Verdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Corrected => "corrected",
            Verdict::Rejected => "rejected",
            Verdict::Confirmed => "confirmed",
        }
    }
}

/// The fields every ledger record carries, whatever the layer.
#[derive(Debug, Clone)]
pub struct SpanRecord {
    /// 1-based line in the ledger file, for messages.
    pub line: usize,
    /// `from_id:to_id`, in the leg's stored direction.
    pub leg: String,
    pub from_mi: f64,
    pub to_mi: f64,
    /// `(lat, lon)` of the span's ends.
    pub start: (f64, f64),
    pub end: (f64, f64),
    pub kind: Kind,
    pub agency: String,
    pub dataset: String,
    pub url: String,
    pub date_read: String,
    /// The records the span replaced (or refused), each as it stood.
    pub replaced: Vec<Value>,
    pub origin: Origin,
    pub verdict: Verdict,
    pub note: String,
}

impl SpanRecord {
    /// How a message names the record.
    pub fn name(&self) -> String {
        format!(
            "ledger line {} ({} miles {}-{})",
            self.line, self.leg, self.from_mi, self.to_mi
        )
    }
}

/// The keys every layer's record may carry.
const SPAN_KEYS: &[&str] = &[
    "leg",
    "from_mi",
    "to_mi",
    "start",
    "end",
    "kind",
    "agency",
    "dataset",
    "url",
    "date_read",
    "replaced",
    "origin",
    "verdict",
    "note",
];

fn text(raw: &Value, key: &str) -> Option<String> {
    raw.get(key).and_then(Value::as_str).map(str::to_string)
}

fn number(raw: &Value, key: &str, errors: &mut Vec<String>) -> f64 {
    match raw.get(key).and_then(Value::as_f64) {
        Some(v) if v.is_finite() => v,
        _ => {
            errors.push(format!("`{key}` must be a number"));
            f64::NAN
        }
    }
}

fn point(raw: &Value, key: &str, errors: &mut Vec<String>) -> (f64, f64) {
    let pair = raw
        .get(key)
        .and_then(Value::as_array)
        .filter(|a| a.len() == 2)
        .and_then(|a| Some((a[0].as_f64()?, a[1].as_f64()?)))
        .filter(|(lat, lon)| lat.abs() <= 90.0 && lon.abs() <= 180.0);
    pair.unwrap_or_else(|| {
        errors.push(format!("`{key}` must be [lat, lon]"));
        (f64::NAN, f64::NAN)
    })
}

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// Parse and check the shared span fields of one record. `layer_keys` are
/// the extra keys the layer allows; any other key is refused, so a typo in
/// a field name cannot pass as a missing optional one.
pub fn parse_span(raw: &Value, line: usize, layer_keys: &[&str]) -> Result<SpanRecord, String> {
    let Some(object) = raw.as_object() else {
        return Err(format!("ledger line {line}: not a JSON object"));
    };
    let mut errors = Vec::new();
    for (key, _) in object.iter() {
        if !SPAN_KEYS.contains(&key.as_str()) && !layer_keys.contains(&key.as_str()) {
            errors.push(format!("unknown field `{key}`"));
        }
    }
    let leg = text(raw, "leg").unwrap_or_default();
    let ends: Vec<&str> = leg.split(':').collect();
    if ends.len() != 2 || ends.iter().any(|e| e.is_empty()) {
        errors.push("`leg` must be \"from_id:to_id\"".into());
    }
    let from_mi = number(raw, "from_mi", &mut errors);
    let to_mi = number(raw, "to_mi", &mut errors);
    if from_mi < 0.0 || from_mi >= to_mi {
        errors.push(format!(
            "`from_mi` must be 0 or more and below `to_mi` ({from_mi}, {to_mi})"
        ));
    }
    let start = point(raw, "start", &mut errors);
    let end = point(raw, "end", &mut errors);
    let kind = match text(raw, "kind").as_deref() {
        Some("read") => Kind::Read,
        Some("assumed") => Kind::Assumed,
        Some("derived") => Kind::Derived,
        other => {
            errors.push(format!(
                "`kind` must be \"read\", \"assumed\" or \"derived\", not {other:?}"
            ));
            Kind::Assumed
        }
    };
    let origin = match text(raw, "origin").as_deref() {
        Some("audit") => Origin::Audit,
        Some("player report") => Origin::PlayerReport,
        Some("refresh flag") => Origin::RefreshFlag,
        other => {
            errors.push(format!(
                "`origin` must be \"audit\", \"player report\" or \"refresh flag\", not {other:?}"
            ));
            Origin::Audit
        }
    };
    let verdict = match text(raw, "verdict").as_deref() {
        Some("corrected") => Verdict::Corrected,
        Some("rejected") => Verdict::Rejected,
        Some("confirmed") => Verdict::Confirmed,
        other => {
            errors.push(format!(
                "`verdict` must be \"corrected\", \"rejected\" or \"confirmed\", not {other:?}"
            ));
            Verdict::Corrected
        }
    };
    let field = |key: &str, errors: &mut Vec<String>| match raw.get(key) {
        None | Some(Value::Null) => String::new(),
        Some(Value::Str(s)) => s.trim().to_string(),
        Some(_) => {
            errors.push(format!("`{key}` must be text"));
            String::new()
        }
    };
    let agency = field("agency", &mut errors);
    let dataset = field("dataset", &mut errors);
    let url = field("url", &mut errors);
    let date_read = field("date_read", &mut errors);
    let note = field("note", &mut errors);
    if kind != Kind::Assumed {
        for (key, value) in [
            ("agency", &agency),
            ("dataset", &dataset),
            ("url", &url),
            ("date_read", &date_read),
        ] {
            if value.is_empty() {
                errors.push(format!("a \"{}\" record needs `{key}`", kind.as_str()));
            }
        }
    }
    if kind == Kind::Derived && note.is_empty() {
        errors.push(
            "a \"derived\" record needs a `note` saying why the rule picks its number".into(),
        );
    }
    if verdict == Verdict::Confirmed && kind != Kind::Read {
        errors.push(
            "a \"confirmed\" record must be \"read\": only an agency reading confirms a number"
                .into(),
        );
    }
    if !date_read.is_empty() && !is_date(&date_read) {
        errors.push(format!("`date_read` must be YYYY-MM-DD, not {date_read:?}"));
    }
    if !url.is_empty() && !url.starts_with("https://") && !url.starts_with("http://") {
        errors.push(format!("`url` must be a web address, not {url:?}"));
    }
    // An empty list is a span on miles the map has no posting for (before a
    // leg's first posting): it replaced the game's unposted rule, not a row.
    let replaced = match raw.get("replaced").and_then(Value::as_array) {
        Some(rows) => {
            if rows
                .iter()
                .any(|r| r.get("at_mi").and_then(Value::as_f64).is_none())
            {
                errors.push("every `replaced` entry needs its `at_mi`".into());
            }
            rows.clone()
        }
        None => {
            errors.push(
                "`replaced` must list what the span replaced, as it stood (an empty list on \
                 unposted miles)"
                    .into(),
            );
            Vec::new()
        }
    };
    if !errors.is_empty() {
        return Err(format!("ledger line {line} ({leg}): {}", errors.join("; ")));
    }
    Ok(SpanRecord {
        line,
        leg,
        from_mi,
        to_mi,
        start,
        end,
        kind,
        agency,
        dataset,
        url,
        date_read,
        replaced,
        origin,
        verdict,
        note,
    })
}

/// The records of a ledger file's text, by line, skipping blank lines.
pub fn records(text: &str) -> Result<Vec<(usize, Value)>, Vec<String>> {
    let mut out = Vec::new();
    let mut errors = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        match pyjson::loads(line) {
            Ok(v) => out.push((i + 1, v)),
            Err(e) => errors.push(format!("ledger line {}: not JSON: {e}", i + 1)),
        }
    }
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors)
    }
}

/// The file must be sorted by leg, then `from_mi`, and no two spans of one
/// leg may overlap.
pub fn check_order(spans: &[&SpanRecord]) -> Vec<String> {
    let mut errors = Vec::new();
    for pair in spans.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let order = a.leg.cmp(&b.leg).then(a.from_mi.total_cmp(&b.from_mi));
        if order == std::cmp::Ordering::Greater {
            errors.push(format!(
                "{} comes after {}; keep the ledger sorted by leg, then from_mi",
                b.name(),
                a.name()
            ));
        }
        if a.leg == b.leg && b.from_mi < a.to_mi - 1e-6 && a.from_mi < b.to_mi - 1e-6 {
            errors.push(format!("{} overlaps {}", b.name(), a.name()));
        }
    }
    errors
}

/// One speed limit correction.
#[derive(Debug, Clone)]
pub struct LimitRecord {
    pub span: SpanRecord,
    pub mph: i64,
    /// The number on a km/h sign (Canada).
    pub kmh: Option<i64>,
    /// The value is a truck limit.
    pub hgv: bool,
    /// A truck posting read inside the span stands: the car value applies
    /// only around it. Set only once the collision has been reviewed; without
    /// it a car record over a truck posting is refused.
    pub truck_limit_stands: bool,
}

const LIMIT_KEYS: &[&str] = &["mph", "kmh", "hgv", "truck_limit_stands"];

/// A km/h sign's mph, as the bake writes it: the nearest 5, half to even.
pub fn kmh_to_mph(kmh: i64) -> i64 {
    let mph = kmh as f64 * 0.621371;
    ((mph / 5.0).round_ties_even() * 5.0).min(85.0) as i64
}

/// One speed limit record, checked on its own (not against its neighbours).
pub fn parse_limit(raw: &Value, line: usize) -> Result<LimitRecord, String> {
    let span = parse_span(raw, line, LIMIT_KEYS)?;
    let mut errors = Vec::new();
    let mph = raw.get("mph").and_then(Value::as_i64);
    let mph = match mph {
        Some(m) if (5..=85).contains(&m) && m % 5 == 0 => m,
        _ => {
            errors.push("`mph` must be a whole number from 5 to 85, a multiple of 5".to_string());
            0
        }
    };
    let kmh = match raw.get("kmh") {
        None | Some(Value::Null) => None,
        Some(v) => match v.as_i64() {
            Some(k) if (10..=130).contains(&k) => {
                if kmh_to_mph(k) != mph {
                    errors.push(format!(
                        "`mph` must be {}, the bake's reading of {k} km/h",
                        kmh_to_mph(k)
                    ));
                }
                Some(k)
            }
            _ => {
                errors.push("`kmh` must be a whole number from 10 to 130".into());
                None
            }
        },
    };
    let hgv = match raw.get("hgv") {
        Some(Value::Bool(b)) => *b,
        _ => {
            errors.push("`hgv` must be true or false".into());
            false
        }
    };
    let truck_limit_stands = match raw.get("truck_limit_stands") {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => {
            errors.push("`truck_limit_stands` must be true or false".into());
            false
        }
    };
    if !errors.is_empty() {
        return Err(format!("{}: {}", span.name(), errors.join("; ")));
    }
    Ok(LimitRecord {
        span,
        mph,
        kmh,
        hgv,
        truck_limit_stands,
    })
}

/// Every record of a speed limit ledger's text, checked on its own and
/// against its neighbours. All the problems are returned at once.
pub fn parse_limit_ledger(text: &str) -> Result<Vec<LimitRecord>, Vec<String>> {
    let mut errors = Vec::new();
    let mut out = Vec::new();
    for (line, raw) in records(text)? {
        match parse_limit(&raw, line) {
            Ok(r) => out.push(r),
            Err(e) => errors.push(e),
        }
    }
    let spans: Vec<&SpanRecord> = out.iter().map(|r| &r.span).collect();
    errors.extend(check_order(&spans));
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors)
    }
}

/// The speed limit ledger under `source_root`; empty when there is none.
pub fn load_limit_ledger(source_root: &Path) -> Result<Vec<LimitRecord>, String> {
    let path = speed_limit_ledger_path(source_root);
    let Some(text) = crate::util::read_text_lf(&path) else {
        return Ok(Vec::new());
    };
    parse_limit_ledger(&text).map_err(|e| {
        format!(
            "{} is not valid; nothing was written:\n  {}",
            path.display(),
            e.join("\n  ")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"{"leg": "a:b", "from_mi": 10.0, "to_mi": 20.0, "start": [40.0, -100.0], "end": [40.0, -99.8], "mph": 65, "hgv": false, "kind": "read", "agency": "State DOT", "dataset": "Speed zones", "url": "https://example.org/zones", "date_read": "2026-12-09", "replaced": [{"at_mi": 10.0, "mph": 25, "hgv": false, "source": "OpenStreetMap maxspeed tags"}], "origin": "audit", "verdict": "corrected"}"#;

    fn with(edit: &str, value: &str) -> String {
        let mut v = pyjson::loads(GOOD).unwrap();
        let o = v.as_object_mut().unwrap();
        if value.is_empty() {
            o.remove(edit);
        } else {
            o.insert(edit, pyjson::loads(value).unwrap());
        }
        pyjson::dumps(&v, &pyjson::Options::compact())
    }

    #[test]
    fn a_good_record_reads() {
        let got = parse_limit_ledger(GOOD).unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].mph, got[0].kmh, got[0].hgv), (65, None, false));
        assert_eq!(got[0].span.kind, Kind::Read);
        assert_eq!(got[0].span.verdict, Verdict::Corrected);
    }

    #[test]
    fn a_read_record_needs_its_agency_dataset_url_and_date() {
        for key in ["agency", "dataset", "url", "date_read"] {
            let err = parse_limit_ledger(&with(key, "")).unwrap_err().join("\n");
            assert!(err.contains(&format!("needs `{key}`")), "{key}: {err}");
        }
        // An assumed record may name no agency.
        let assumed = with("kind", r#""assumed""#);
        let assumed = assumed.replace(r#""agency": "State DOT", "#, "");
        assert!(parse_limit_ledger(&assumed).is_ok());
    }

    #[test]
    fn a_misspelt_field_or_value_is_refused() {
        let err = parse_limit_ledger(&GOOD.replace("\"origin\"", "\"notes\": \"x\", \"origin\""))
            .unwrap_err()
            .join("\n");
        assert!(err.contains("unknown field `notes`"), "{err}");
        assert!(parse_limit_ledger(&with("verdict", r#""fixed""#)).is_err());
        assert!(parse_limit_ledger(&with("mph", "62")).is_err());
        assert!(parse_limit_ledger(&with("date_read", r#""9 Dec 2026""#)).is_err());
        assert!(parse_limit_ledger(&with("replaced", "")).is_err());
        assert!(parse_limit_ledger(&with("replaced", r#""none""#)).is_err());
        // An empty list is a span on unposted miles: it replaced no row.
        assert!(parse_limit_ledger(&with("replaced", "[]")).is_ok());
        assert!(parse_limit_ledger(&with("to_mi", "5.0")).is_err());
    }

    #[test]
    fn kmh_must_agree_with_mph() {
        let ok = with("kmh", "100").replace("\"mph\": 65", "\"mph\": 60");
        assert_eq!(parse_limit_ledger(&ok).unwrap()[0].kmh, Some(100));
        let err = parse_limit_ledger(&with("kmh", "100"))
            .unwrap_err()
            .join("\n");
        assert!(err.contains("must be 60"), "{err}");
        assert_eq!(kmh_to_mph(90), 55);
        assert_eq!(kmh_to_mph(80), 50);
        assert_eq!(kmh_to_mph(70), 45);
    }

    #[test]
    fn overlapping_or_unsorted_spans_are_refused() {
        let second = GOOD
            .replace("\"from_mi\": 10.0", "\"from_mi\": 15.0")
            .replace("\"to_mi\": 20.0", "\"to_mi\": 25.0");
        let err = parse_limit_ledger(&format!("{GOOD}\n{second}\n"))
            .unwrap_err()
            .join("\n");
        assert!(err.contains("overlaps"), "{err}");
        let later = GOOD
            .replace("\"from_mi\": 10.0", "\"from_mi\": 20.0")
            .replace("\"to_mi\": 20.0", "\"to_mi\": 30.0");
        assert!(parse_limit_ledger(&format!("{GOOD}\n{later}\n")).is_ok());
        let err = parse_limit_ledger(&format!("{later}\n{GOOD}\n"))
            .unwrap_err()
            .join("\n");
        assert!(err.contains("keep the ledger sorted"), "{err}");
    }

    #[test]
    fn a_rejected_record_reads() {
        let got = parse_limit_ledger(&with("verdict", r#""rejected""#)).unwrap();
        assert_eq!(got[0].span.verdict, Verdict::Rejected);
    }

    #[test]
    fn a_confirmed_record_reads_and_must_be_an_agency_reading() {
        let got = parse_limit_ledger(&with("verdict", r#""confirmed""#)).unwrap();
        assert_eq!(got[0].span.verdict, Verdict::Confirmed);
        assert_eq!(got[0].span.verdict.as_str(), "confirmed");
        let assumed =
            with("verdict", r#""confirmed""#).replace(r#""kind": "read""#, r#""kind": "assumed""#);
        let err = parse_limit_ledger(&assumed).unwrap_err().join("\n");
        assert!(err.contains("must be \"read\""), "{err}");
    }

    #[test]
    fn a_derived_record_needs_its_sources_and_a_note_and_never_confirms() {
        let derived = with("kind", r#""derived""#);
        let err = parse_limit_ledger(&derived).unwrap_err().join("\n");
        assert!(err.contains("needs a `note`"), "{err}");
        let derived = with(
            "note",
            r#""Highways layer reads 65; OpenStreetMap reads 55.""#,
        )
        .replace(r#""kind": "read""#, r#""kind": "derived""#);
        let got = parse_limit_ledger(&derived).unwrap();
        assert_eq!(got[0].span.kind, Kind::Derived);
        for key in ["agency", "dataset", "url", "date_read"] {
            let without = pyjson::loads(&derived).unwrap();
            let mut without = without;
            without.as_object_mut().unwrap().remove(key);
            let text = pyjson::dumps(&without, &pyjson::Options::compact());
            let err = parse_limit_ledger(&text).unwrap_err().join("\n");
            assert!(
                err.contains(&format!("a \"derived\" record needs `{key}`")),
                "{key}: {err}"
            );
        }
        let confirmed = derived.replace(r#""verdict": "corrected""#, r#""verdict": "confirmed""#);
        let err = parse_limit_ledger(&confirmed).unwrap_err().join("\n");
        assert!(err.contains("must be \"read\""), "{err}");
    }

    #[test]
    fn truck_limit_stands_is_false_unless_set_and_must_be_a_flag() {
        assert!(!parse_limit_ledger(GOOD).unwrap()[0].truck_limit_stands);
        let set = parse_limit_ledger(&with("truck_limit_stands", "true")).unwrap();
        assert!(set[0].truck_limit_stands);
        let err = parse_limit_ledger(&with("truck_limit_stands", r#""yes""#))
            .unwrap_err()
            .join("\n");
        assert!(
            err.contains("`truck_limit_stands` must be true or false"),
            "{err}"
        );
    }

    #[test]
    fn the_checked_in_ledger_is_valid() {
        let root = crate::util::repo_root().join("data").join("world_source");
        let got = load_limit_ledger(&root).unwrap();
        assert!(!got.is_empty());
    }
}
