//! `cargo tools facility-wheel-seconds`: what each stored street chain costs
//! the player at the wheel, priced the way the router prices a path
//! (`street_cost`), for comparing two bakes and checking the price against
//! driven trips. Reads a `facility_approaches.json`; writes one JSON line
//! per chain to stdout. Changes nothing.

use serde_json::{json, Value};

use super::segments::TURN_MIN_DEG;
use super::street_cost::{link_secs, priced_time_scale, turn_secs};
use crate::cli::{Args, Spec};
use crate::util::Result;

const USAGE: &str = "usage: cargo tools facility-wheel-seconds --input FILE [--pacing N]";

/// The wheel seconds of one chain's stored segments at pacing `full`, with
/// its miles and its priced corners.
pub fn chain_wheel_secs(segments: &[Value], full: f64) -> (f64, f64, usize) {
    let mut secs = 0.0;
    let mut miles = 0.0;
    let mut corners = 0;
    let mut prev_mph: Option<f64> = None;
    for seg in segments {
        let mi = seg["miles"].as_f64().unwrap_or(0.0);
        let mph = seg["speed_mph"]
            .as_f64()
            .or_else(|| seg["limit_mph"].as_f64())
            .unwrap_or(25.0);
        let cue = seg["cue"].as_str().unwrap_or("").to_lowercase();
        let deg = seg["turn_deg"].as_f64().unwrap_or(0.0).abs();
        if let Some(in_mph) = prev_mph {
            let sign = if cue.contains(" left") { -1.0 } else { 1.0 };
            if deg >= TURN_MIN_DEG && !cue.starts_with("continue") {
                corners += 1;
                secs += turn_secs(sign * deg, in_mph, mph, full);
            }
        }
        secs += link_secs(mi, mph, full);
        miles += mi;
        prev_mph = Some(mph);
    }
    (secs, miles, corners)
}

pub fn main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &["input", "pacing"],
            flags: &[],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let input = args.value("input").ok_or(USAGE)?;
    let full = match args.value("pacing") {
        Some(p) => p.parse::<f64>().map_err(|e| format!("--pacing: {e}"))?,
        None => priced_time_scale(),
    };
    let text = std::fs::read_to_string(input).map_err(|e| format!("{input}: {e}"))?;
    let data: Value = serde_json::from_str(&text).map_err(|e| format!("{input}: {e}"))?;
    let empty = serde_json::Map::new();
    let rows = data["approaches"].as_object().unwrap_or(&empty);
    let mut out = String::new();
    for (id, row) in rows {
        if !row["turn_level"].as_bool().unwrap_or(false) {
            continue;
        }
        let mut chains: Vec<(String, &Value)> = vec![("default".into(), &row["segments"])];
        if let Some(exits) = row["exit_chains"].as_array() {
            for (i, chain) in exits.iter().enumerate() {
                let node = chain["terminal_node"].as_i64().unwrap_or(-1);
                chains.push((format!("exit{i}:{node}"), &chain["segments"]));
            }
        }
        chains.push(("departure".into(), &row["departure"]["segments"]));
        for (kind, segs) in chains {
            let Some(segs) = segs.as_array() else {
                continue;
            };
            if segs.is_empty() {
                continue;
            }
            let (secs, miles, corners) = chain_wheel_secs(segs, full);
            out.push_str(
                &json!({
                    "id": id, "chain": kind, "wheel_s": (secs * 10.0).round() / 10.0,
                    "miles": (miles * 100.0).round() / 100.0, "corners": corners,
                    "fresh": !row["street_choice"].is_null(),
                })
                .to_string(),
            );
            out.push('\n');
        }
    }
    print!("{out}");
    Ok(0)
}
