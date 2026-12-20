//! Recorded node paths, for re-annotating stored chains on the paths they
//! were routed on (`FF_REPLAY_PATHS`). Brief C (2026-12-11) changed how a
//! street's limits are stored, not where a chain goes: a re-bake that
//! searched again would also move chains whose streets did not change, so
//! the bake replays each site's recorded paths in place of the search
//! (`street_cost::with_replay`).
//!
//! A file is JSON lines, one chain each, in either of two shapes: the
//! `FF_CHAIN_TRACE` line (`facility`, `nodes`) or a stretch dump
//! (`facility`, `chain`, and `segments` whose `edges` end in the edge's two
//! nodes). A departure is recorded leaving the site and searched on the
//! turned-around graph from the other end, so it is kept both ways.

use std::collections::HashMap;

use crate::util::Result;

/// Facility id to its recorded node paths, each with the chain it was
/// recorded for (`default`, `departure`, `exit:<terminal node>`).
pub type ReplayPaths = HashMap<String, Vec<(String, Vec<i64>)>>;

/// The paths in `FF_REPLAY_PATHS`, comma separated files; `None` unset.
pub fn from_env() -> Result<Option<ReplayPaths>> {
    let Some(files) = std::env::var_os("FF_REPLAY_PATHS") else {
        return Ok(None);
    };
    let mut out = ReplayPaths::new();
    for file in files.to_string_lossy().split(',').filter(|f| !f.is_empty()) {
        let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
        for line in text.lines() {
            let Ok(row) = serde_json::from_str::<serde_json::Value>(line) else {
                continue;
            };
            let Some(facility) = row.get("facility").and_then(|f| f.as_str()) else {
                continue;
            };
            let nodes = nodes_of(&row);
            if nodes.len() < 2 {
                continue;
            }
            let chain = row.get("chain").and_then(|c| c.as_str()).unwrap_or("");
            let paths = out.entry(facility.to_string()).or_default();
            if chain == "departure" {
                paths.push((chain.to_string(), nodes.iter().rev().copied().collect()));
            }
            paths.push((chain.to_string(), nodes));
        }
    }
    Ok(Some(out))
}

fn nodes_of(row: &serde_json::Value) -> Vec<i64> {
    if let Some(nodes) = row.get("nodes").and_then(|n| n.as_array()) {
        return nodes.iter().filter_map(serde_json::Value::as_i64).collect();
    }
    let mut nodes: Vec<i64> = Vec::new();
    let segments = row.get("segments").and_then(|s| s.as_array());
    for segment in segments.into_iter().flatten() {
        let edges = segment.get("edges").and_then(|e| e.as_array());
        for edge in edges.into_iter().flatten() {
            let Some(edge) = edge.as_array() else {
                continue;
            };
            let (Some(a), Some(b)) = (
                edge.get(edge.len().wrapping_sub(2))
                    .and_then(serde_json::Value::as_i64),
                edge.last().and_then(serde_json::Value::as_i64),
            ) else {
                continue;
            };
            if nodes.last() != Some(&a) {
                nodes.push(a);
            }
            nodes.push(b);
        }
    }
    nodes
}
