//! How a gate flag ends, and the file that remembers it.
//!
//! Each flag is `open` until a reader checks it against the agency that
//! owns the road. It then ends `confirmed` (the agency gives the new
//! value), `rejected` (the old value stays; the reading is refused) or
//! `kept, no source` (no agency publishes the value, so the old one stays).
//! [`next`] is the only place the state moves, and the test table below
//! lists every transition.
//!
//! The outcome is written to `data/world_source/corrections/refresh_flags.jsonl`,
//! one record per flag. The gate reads it on every run: a flag that matches a
//! record (same rule, leg and reading, on an overlapping stretch) takes the
//! record's state, so a rejected reading does not flag again next month. A
//! different reading on the same road is a new flag.
//!
//! A confirmation or a rejection needs a second, separate reader who
//! re-read the agency (refresh gate plan, Part 4): one agency reading in
//! seven was overturned by that check in the 2026-12-09 speed limit audit.

use std::path::Path;

use serde_json::{json, Map, Value};

use crate::util::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlagState {
    Open,
    Confirmed,
    Rejected,
    KeptNoSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlagEvent {
    /// An agency gives the new value.
    Confirm,
    /// The agency disagrees with the reading; the old value stays.
    Reject,
    /// No agency publishes the value.
    NoSource,
    /// A second reader overturned the resolution, or a source appeared
    /// that changes it: the flag is checked again.
    Reopen,
}

impl FlagState {
    pub fn word(self) -> &'static str {
        match self {
            FlagState::Open => "open",
            FlagState::Confirmed => "confirmed",
            FlagState::Rejected => "rejected",
            FlagState::KeptNoSource => "kept, no source",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        [
            FlagState::Open,
            FlagState::Confirmed,
            FlagState::Rejected,
            FlagState::KeptNoSource,
        ]
        .into_iter()
        .find(|s| s.word() == word)
    }

    /// Whether a blocking flag in this state still fails the run.
    pub fn blocks(self) -> bool {
        self == FlagState::Open
    }

    /// Whether the resolution refuses the new reading, so the old value
    /// must stay in the map. A refused flag that the gate finds again
    /// fails the run (`gate::Status::StillShips`): the verdict is recorded,
    /// but only a ledger pin keeps the old value.
    pub fn refused(self) -> bool {
        matches!(self, FlagState::Rejected | FlagState::KeptNoSource)
    }
}

impl FlagEvent {
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "confirm" | "confirmed" => Some(FlagEvent::Confirm),
            "reject" | "rejected" => Some(FlagEvent::Reject),
            "no-source" | "kept, no source" => Some(FlagEvent::NoSource),
            "reopen" | "open" => Some(FlagEvent::Reopen),
            _ => None,
        }
    }
}

/// The one transition function. A move the table does not hold is an
/// error, said to the person who asked for it.
pub fn next(state: FlagState, event: FlagEvent) -> Result<FlagState> {
    use FlagEvent as E;
    use FlagState as S;
    match (state, event) {
        (S::Open | S::KeptNoSource, E::Confirm) => Ok(S::Confirmed),
        (S::Open | S::KeptNoSource, E::Reject) => Ok(S::Rejected),
        (S::Open, E::NoSource) => Ok(S::KeptNoSource),
        (S::Confirmed | S::Rejected | S::KeptNoSource, E::Reopen) => Ok(S::Open),
        (state, event) => Err(format!(
            "a flag that is {} cannot take {event:?}; reopen it first",
            state.word()
        )),
    }
}

/// What a resolution must carry for the state it ends in.
pub fn check_fields(state: FlagState, record: &Map<String, Value>) -> Result<()> {
    let has = |k: &str| {
        record
            .get(k)
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty())
    };
    let need: &[&str] = match state {
        FlagState::Open => &[],
        FlagState::Confirmed => &["source", "reader", "second_reader"],
        FlagState::Rejected => &["reason", "reader", "second_reader"],
        FlagState::KeptNoSource => &["reason", "reader"],
    };
    for key in need {
        if !has(key) {
            return Err(format!("a {} flag needs `{key}`", state.word()));
        }
    }
    if matches!(state, FlagState::Confirmed | FlagState::Rejected)
        && record.get("reader") == record.get("second_reader")
    {
        return Err("the second reader must be someone other than the first".into());
    }
    Ok(())
}

/// One record of the resolutions file.
#[derive(Debug, Clone)]
pub struct Resolution {
    pub rule: String,
    pub leg: String,
    pub from_mi: f64,
    pub to_mi: f64,
    pub reading: String,
    pub state: FlagState,
    pub raw: Map<String, Value>,
}

impl Resolution {
    /// Whether this record speaks for a flag: same rule, leg and reading,
    /// and stretches that overlap or lie within half a mile (a re-read moves
    /// a posting's ends by a few tenths).
    pub fn covers(&self, rule: &str, leg: &str, reading: &str, from_mi: f64, to_mi: f64) -> bool {
        const SLACK_MI: f64 = 0.5;
        self.rule == rule
            && self.leg == leg
            && self.reading == reading
            && from_mi <= self.to_mi + SLACK_MI
            && self.from_mi <= to_mi + SLACK_MI
    }
}

/// Read the resolutions file. No file is no resolutions.
pub fn load(path: &Path) -> Result<Vec<Resolution>> {
    match std::fs::read_to_string(path) {
        Ok(text) => parse(&text, &path.display().to_string()),
        Err(_) => Ok(Vec::new()),
    }
}

/// The records of a resolutions file's text; `label` names it in errors.
pub fn parse(text: &str, label: &str) -> Result<Vec<Resolution>> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let at = || format!("{label}:{}", n + 1);
        let Value::Object(raw) =
            serde_json::from_str(line).map_err(|e| format!("{}: {e}", at()))?
        else {
            return Err(format!("{}: not a JSON object", at()));
        };
        let text = |k: &str| raw.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        // A method-change line is read by [`super::method_change`].
        if text("kind") == super::method_change::KIND {
            continue;
        }
        let num = |k: &str| raw.get(k).and_then(Value::as_f64);
        let state = FlagState::parse(&text("state")).ok_or_else(|| {
            format!(
                "{}: state must be open, confirmed, rejected or \"kept, no source\"",
                at()
            )
        })?;
        check_fields(state, &raw).map_err(|e| format!("{}: {e}", at()))?;
        let (Some(from_mi), Some(to_mi)) = (num("from_mi"), num("to_mi")) else {
            return Err(format!("{}: needs from_mi and to_mi", at()));
        };
        out.push(Resolution {
            rule: text("rule"),
            leg: text("leg"),
            from_mi,
            to_mi,
            reading: text("reading"),
            state,
            raw,
        });
    }
    Ok(out)
}

/// The method-change lines of a resolutions file's text.
pub fn method_changes(text: &str, label: &str) -> Result<Vec<super::method_change::MethodChange>> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let Ok(Value::Object(raw)) = serde_json::from_str::<Value>(line) else {
            continue; // `parse` reports a bad line
        };
        if raw.get("kind").and_then(Value::as_str) == Some(super::method_change::KIND) {
            out.push(
                super::method_change::parse(&raw).map_err(|e| format!("{label}:{}: {e}", n + 1))?,
            );
        }
    }
    Ok(out)
}

/// The record a resolution writes, from the flag it ends and the reader's
/// words.
pub fn record(flag: &Value, state: FlagState, words: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for key in ["id", "rule", "leg", "from_mi", "to_mi", "reading", "was"] {
        if let Some(v) = flag.get(key) {
            out.insert(key.into(), v.clone());
        }
    }
    out.insert("state".into(), json!(state.word()));
    for (k, v) in words {
        out.insert(k.clone(), v.clone());
    }
    out
}

/// Write the file back, one record per line, sorted by leg, mile and rule.
pub fn save(path: &Path, records: &[Map<String, Value>]) -> Result<()> {
    let mut rows: Vec<&Map<String, Value>> = records.iter().collect();
    let key = |r: &Map<String, Value>| {
        (
            r.get("leg")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            (r.get("from_mi").and_then(Value::as_f64).unwrap_or(0.0) * 10.0).round() as i64,
            r.get("rule")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        )
    };
    rows.sort_by_key(|r| key(r));
    let mut text = String::new();
    for r in rows {
        text.push_str(&serde_json::to_string(r).map_err(|e| e.to_string())?);
        text.push('\n');
    }
    crate::util::write_text(path, &text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use FlagEvent as E;
    use FlagState as S;

    /// Every state against every event: where it goes, or `None` where the
    /// move is refused.
    const TABLE: &[(FlagState, FlagEvent, Option<FlagState>)] = &[
        (S::Open, E::Confirm, Some(S::Confirmed)),
        (S::Open, E::Reject, Some(S::Rejected)),
        (S::Open, E::NoSource, Some(S::KeptNoSource)),
        (S::Open, E::Reopen, None),
        (S::Confirmed, E::Confirm, None),
        (S::Confirmed, E::Reject, None),
        (S::Confirmed, E::NoSource, None),
        (S::Confirmed, E::Reopen, Some(S::Open)),
        (S::Rejected, E::Confirm, None),
        (S::Rejected, E::Reject, None),
        (S::Rejected, E::NoSource, None),
        (S::Rejected, E::Reopen, Some(S::Open)),
        (S::KeptNoSource, E::Confirm, Some(S::Confirmed)),
        (S::KeptNoSource, E::Reject, Some(S::Rejected)),
        (S::KeptNoSource, E::NoSource, None),
        (S::KeptNoSource, E::Reopen, Some(S::Open)),
    ];

    #[test]
    fn every_transition_follows_the_table() {
        assert_eq!(TABLE.len(), 16, "four states by four events");
        for &(state, event, want) in TABLE {
            assert_eq!(next(state, event).ok(), want, "{state:?} + {event:?}");
        }
    }

    #[test]
    fn only_an_open_flag_blocks() {
        assert!(S::Open.blocks());
        for s in [S::Confirmed, S::Rejected, S::KeptNoSource] {
            assert!(!s.blocks());
            assert_eq!(S::parse(s.word()), Some(s));
        }
    }

    #[test]
    fn a_confirmation_needs_a_source_and_a_second_reader() {
        let mut r = Map::new();
        r.insert("source".into(), json!("ADOT speed zones, read 2026-12-09"));
        r.insert("reader".into(), json!("thread A"));
        assert!(check_fields(S::Confirmed, &r).is_err());
        r.insert("second_reader".into(), json!("thread A"));
        assert!(
            check_fields(S::Confirmed, &r).is_err(),
            "the same reader twice"
        );
        r.insert("second_reader".into(), json!("thread B"));
        assert!(check_fields(S::Confirmed, &r).is_ok());
        assert!(
            check_fields(S::Rejected, &r).is_err(),
            "a rejection needs a reason"
        );
    }

    #[test]
    fn a_rejection_covers_the_same_reading_only() {
        let res = Resolution {
            rule: "long-low-posting".into(),
            leg: "a:b".into(),
            from_mi: 20.0,
            to_mi: 27.0,
            reading: "35 mph".into(),
            state: S::Rejected,
            raw: Map::new(),
        };
        assert!(res.covers("long-low-posting", "a:b", "35 mph", 20.3, 27.4));
        assert!(!res.covers("long-low-posting", "a:b", "40 mph", 20.3, 27.4));
        assert!(!res.covers("long-low-posting", "a:b", "35 mph", 40.0, 46.0));
        assert!(!res.covers("long-low-posting", "b:a", "35 mph", 20.3, 27.4));
    }
}
