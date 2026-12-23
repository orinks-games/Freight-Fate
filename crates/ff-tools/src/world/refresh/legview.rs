//! Read-only views of one leg as `world_source` stores it: its postings,
//! lane pieces, state at a mile, and the spoken names it carries.

use ff_core::data::world_models::{LaneSegment, SpeedLimitSample};
use ff_core::data::world_parsing::is_agency_read;
use serde_json::Value;

/// The gate's sample step along a leg, the speed limit probes' step.
pub const STEP_MI: f64 = 0.1;

pub fn leg_id(leg: &Value) -> String {
    let end = |k: &str| leg.get(k).and_then(Value::as_str).unwrap_or("");
    format!("{}:{}", end("from"), end("to"))
}

pub fn miles(leg: &Value) -> f64 {
    leg.get("miles").and_then(Value::as_f64).unwrap_or(0.0)
}

pub fn highway(leg: &Value) -> &str {
    leg.get("highway").and_then(Value::as_str).unwrap_or("")
}

pub fn corridor<'a>(leg: &'a Value, key: &str) -> &'a [Value] {
    leg.get("corridor")
        .and_then(|c| c.get(key))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

/// Open road, as the speed limit probes measured it: more than ten miles
/// from both ends of the leg, which also clears the through-town window of
/// a city the route passes (that city is a leg end).
pub const OPEN_ROAD_MI: f64 = 10.0;

pub fn open_road(m: f64, total: f64) -> bool {
    m > OPEN_ROAD_MI && m < total - OPEN_ROAD_MI
}

/// The sample miles along a leg, mid-step.
pub fn samples(total: f64) -> impl Iterator<Item = f64> {
    let n = (total / STEP_MI).floor().max(0.0) as usize;
    (0..n).map(|i| (i as f64 + 0.5) * STEP_MI)
}

/// One posting, as the map stores it.
#[derive(Debug, Clone, PartialEq)]
pub struct Posting {
    pub sample: SpeedLimitSample,
    pub kmh: Option<f64>,
}

impl Posting {
    pub fn agency(&self) -> bool {
        is_agency_read(&self.sample)
    }

    /// The number on the sign, for messages: km/h where the map keeps it.
    pub fn reading(&self) -> String {
        match (self.kmh, self.sample.mph) {
            (Some(k), _) => format!("{k:.0} km/h{}", self.truck_word()),
            (None, Some(m)) => format!("{m:.0} mph{}", self.truck_word()),
            (None, None) => "no posting".into(),
        }
    }

    fn truck_word(&self) -> &'static str {
        if self.sample.hgv {
            " for trucks"
        } else {
            ""
        }
    }
}

pub fn postings(leg: &Value) -> Vec<Posting> {
    let mut out: Vec<Posting> = corridor(leg, "speed_limits")
        .iter()
        .map(|p| Posting {
            sample: SpeedLimitSample {
                at_mi: p.get("at_mi").and_then(Value::as_f64).unwrap_or(0.0),
                mph: p.get("mph").and_then(Value::as_f64),
                source: p
                    .get("source")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                hgv: p.get("hgv").and_then(Value::as_bool).unwrap_or(false),
            },
            kmh: p.get("kmh").and_then(Value::as_f64),
        })
        .collect();
    out.sort_by(|a, b| a.sample.at_mi.total_cmp(&b.sample.at_mi));
    out
}

/// The posting in force at `m`: the last one at or before it.
pub fn posting_at(postings: &[Posting], m: f64) -> Option<&Posting> {
    postings.iter().rfind(|p| p.sample.at_mi <= m)
}

pub fn lanes(leg: &Value) -> Vec<LaneSegment> {
    corridor(leg, "lane_segments")
        .iter()
        .map(|s| {
            let num = |k: &str| s.get(k).and_then(Value::as_f64).unwrap_or(0.0);
            let int = |k: &str| s.get(k).and_then(Value::as_i64).unwrap_or(0);
            LaneSegment {
                start_mi: num("start_mi"),
                end_mi: num("end_mi"),
                lanes: int("lanes"),
                lanes_forward: int("lanes_forward"),
                lanes_backward: int("lanes_backward"),
                oneway: s.get("oneway").and_then(Value::as_bool).unwrap_or(false),
                sides_follow_leg: s.get("lanes_sides").and_then(Value::as_str) == Some("leg"),
                source: String::new(),
            }
        })
        .collect()
}

/// Lanes on the driver's side at `m`, driving the leg `forward` (as stored)
/// or back, where a piece covers it: the count the game plays
/// ([`LaneSegment::your_side_toward`]), so an uneven split stored in the
/// leg's direction gives each side its own count.
pub fn lanes_toward(pieces: &[LaneSegment], m: f64, forward: bool) -> Option<i64> {
    pieces
        .iter()
        .find(|p| p.start_mi <= m && m < p.end_mi)
        .map(|p| p.your_side_toward(forward))
}

/// Both directions' counts at `m`, forward then back.
pub fn lanes_at(pieces: &[LaneSegment], m: f64) -> (Option<i64>, Option<i64>) {
    (
        lanes_toward(pieces, m, true),
        lanes_toward(pieces, m, false),
    )
}

/// The state or province at `m`, from the leg's state miles.
pub fn state_at(leg: &Value, m: f64) -> String {
    let mut run = 0.0;
    let rows = corridor(leg, "state_miles");
    for row in rows {
        run += row.get("miles").and_then(Value::as_f64).unwrap_or(0.0);
        if m < run {
            return row
                .get("state")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
        }
    }
    rows.last()
        .and_then(|r| r.get("state"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// Every spoken name a leg carries, with where it sits and what it is.
pub fn spoken_names(leg: &Value) -> Vec<(f64, &'static str, String)> {
    let mut out = Vec::new();
    for x in corridor(leg, "interchanges") {
        let at = x.get("at_mi").and_then(Value::as_f64).unwrap_or(0.0);
        for key in ["name", "via"] {
            if let Some(s) = x.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()) {
                out.push((at, "exit sign", s.to_string()));
            }
        }
        for d in x
            .get("destinations")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(s) = d.as_str() {
                out.push((at, "exit sign", s.to_string()));
            }
        }
    }
    for l in corridor(leg, "landmarks") {
        let at = l.get("at_mi").and_then(Value::as_f64).unwrap_or(0.0);
        for key in ["name", "spoken"] {
            if let Some(s) = l.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()) {
                out.push((at, "landmark", s.to_string()));
            }
        }
    }
    for s in leg
        .get("stops")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let at = s.get("at_mi").and_then(Value::as_f64).unwrap_or(0.0);
        if let Some(n) = s.get("name").and_then(Value::as_str) {
            out.push((at, "stop", n.to_string()));
        }
    }
    out
}

/// Whether the speech voices can say every character: Latin letters with
/// their accents (French and Spanish place names), digits, spaces and the
/// punctuation signs use. Anything else (another script, a symbol, a
/// control character) is what the 2026-11 spoken-name fix kept out.
pub fn sayable(text: &str) -> bool {
    text.chars().all(|c| {
        c.is_ascii_alphanumeric()
            || matches!(
                c,
                ' ' | '\''
                    | '\u{2019}'
                    | '-'
                    | '.'
                    | ','
                    | '&'
                    | '/'
                    | '('
                    | ')'
                    | '#'
                    | ':'
                    | ';'
                    | '!'
            )
            || (('\u{00C0}'..='\u{024F}').contains(&c) && c != '\u{00D7}' && c != '\u{00F7}')
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn state_follows_the_state_miles() {
        let leg = json!({"corridor": {"state_miles": [
            {"state": "Ohio", "miles": 10.0}, {"state": "Indiana", "miles": 5.0}
        ]}});
        assert_eq!(state_at(&leg, 3.0), "Ohio");
        assert_eq!(state_at(&leg, 12.0), "Indiana");
        assert_eq!(state_at(&leg, 99.0), "Indiana");
    }

    #[test]
    fn names_with_accents_are_sayable_and_other_scripts_are_not() {
        assert!(sayable("Trois-Rivières"));
        assert!(sayable("Exit 12: Rue St-Jean"));
        assert!(!sayable("東京"));
        assert!(!sayable("Main St \u{1F6A7}"));
        assert!(!sayable("tab\tname"));
    }
}
