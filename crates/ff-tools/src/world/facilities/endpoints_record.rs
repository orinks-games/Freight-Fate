//! The rows `facility-endpoints` writes, and the coverage block over them.

use ff_core::pyfmt::round_py_n;

use super::common::{haversine_mi, Target};
use super::endpoints::Candidate;
use crate::pyjson::{Object, Value};
use crate::pyobj;

/// Straight line times the 1.25 detour factor, clamped to the 2.1 to 35 mile
/// band, to one decimal.
pub fn approach_miles(start: (f64, f64), end: (f64, f64)) -> f64 {
    let straight = haversine_mi(start.0, start.1, end.0, end.1);
    round_py_n((straight * 1.25).clamp(2.1, 35.0), 1)
}

/// A facility matched to a real object. `replaced` names the endpoint a
/// re-sweep refused to make room for this one.
pub fn sourced_record(
    target: &Target,
    cand: &Candidate,
    accessed: &str,
    replaced: Option<Object>,
) -> Object {
    let (mapping, kind) = match cand.matches.iter().find(|m| m.0 == target.facility_type) {
        Some((_, _, reason, kind)) => (reason.as_str(), *kind),
        None => (cand.mapping.as_str(), "read"),
    };
    let mut record = pyobj! {
        "facility_id" => target.facility_id.as_str(),
        "city" => target.city.as_str(),
        "state" => target.state.as_str(),
        "facility_name" => target.name.as_str(),
        "facility_type" => target.facility_type.as_str(),
        "endpoint_name" => cand.name.as_str(),
        "lat" => round_py_n(cand.lat, 6),
        "lon" => round_py_n(cand.lon, 6),
        "approach_miles" => approach_miles((target.lat, target.lon), (cand.lat, cand.lon)),
        "approach_road" => "local facility access road",
        "source_type" => "osm_facility_endpoint",
        "source_ref" => cand.source_ref.as_str(),
        "source_backed" => true,
        "fallback" => false,
        "fallback_reason" => "",
        "nearest_road_context" => false,
        "turn_level_geometry" => false,
        "gate_hint" => false,
        "yard_hint" => false,
        "dock_hint" => false,
        "mapping" => mapping,
        // The site is read from the object's tags. The trade is read too,
        // unless this says assumed: a freight site that states no trade.
        "match_kind" => kind,
        "endpoint_screen" => "passed",
        "source_note" => format!(
            "Source-backed freight facility endpoint from a local OpenStreetMap extract \
             for {}, {}; matched to {} by {mapping} (trade {kind}); road snapping, gates, \
             yards, and docks are not claimed by this layer; accessed {accessed}.",
            target.city, target.state, target.facility_type
        ),
    };
    if let Some(replaced) = replaced {
        record.insert("replaced", Value::Object(replaced));
    }
    record
}

/// A facility with no object within reach: a labelled stand-in.
pub fn fallback_record(target: &Target, reason: &str) -> Object {
    pyobj! {
        "facility_id" => target.facility_id.as_str(),
        "city" => target.city.as_str(),
        "state" => target.state.as_str(),
        "facility_name" => target.name.as_str(),
        "facility_type" => target.facility_type.as_str(),
        "endpoint_name" => target.name.as_str(),
        "lat" => round_py_n(target.lat, 6),
        "lon" => round_py_n(target.lon, 6),
        "approach_miles" => 0.0,
        "approach_road" => "",
        "source_type" => "representative_fallback",
        "source_ref" => "",
        "source_backed" => false,
        "fallback" => true,
        "fallback_reason" => reason,
        "nearest_road_context" => false,
        "turn_level_geometry" => false,
        "gate_hint" => false,
        "yard_hint" => false,
        "dock_hint" => false,
        "mapping" => "",
        "source_note" => format!(
            "Representative fallback for {} in {}; not a claim about a specific \
             real-world shipper, gate, yard, or dock.",
            target.name, target.city
        ),
    }
}

fn flag(row: &Value, key: &str) -> bool {
    matches!(row.get(key), Some(Value::Bool(true)))
}

fn bump(o: &mut Object, key: &str) {
    let next = o.get(key).and_then(Value::as_i64).unwrap_or(0) + 1;
    o.insert(key, Value::from(next));
}

/// Counts over every row, the way the loader's tests expect them.
pub fn endpoint_coverage(rows: &Object) -> Value {
    let mut by_type = Object::new();
    let mut screen = pyobj! {
        "passed" => 0i64, "refused" => 0i64, "not_screened" => 0i64, "trade_assumed" => 0i64,
    };
    let (mut source_backed, mut fallback, mut hints) = (0i64, 0i64, 0i64);
    let (mut road_context, mut turn_level) = (0i64, 0i64);
    for (_, row) in rows.iter() {
        let kind = row
            .get("facility_type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if !by_type.contains_key(&kind) {
            by_type.insert(
                kind.clone(),
                Value::Object(pyobj! {
                    "total" => 0i64, "source_backed" => 0i64, "fallback" => 0i64,
                    "screen_passed" => 0i64,
                }),
            );
        }
        let item = by_type
            .get_mut(&kind)
            .and_then(Value::as_object_mut)
            .expect("just inserted");
        bump(item, "total");
        if flag(row, "source_backed") {
            source_backed += 1;
            bump(item, "source_backed");
            let verdict = match row.get("endpoint_screen").and_then(Value::as_str) {
                Some(v) if !v.is_empty() => v,
                _ => "not_screened",
            };
            bump(&mut screen, verdict);
            if verdict == "passed" {
                bump(item, "screen_passed");
            }
            if row.get("match_kind").and_then(Value::as_str) == Some("assumed") {
                bump(&mut screen, "trade_assumed");
            }
        } else {
            fallback += 1;
            bump(item, "fallback");
        }
        if flag(row, "gate_hint") || flag(row, "yard_hint") || flag(row, "dock_hint") {
            hints += 1;
        }
        road_context += i64::from(flag(row, "nearest_road_context"));
        turn_level += i64::from(flag(row, "turn_level_geometry"));
    }
    Value::Object(pyobj! {
        "facilities" => rows.0.len(),
        "source_backed" => source_backed,
        "fallback" => fallback,
        "nearest_road_context" => road_context,
        "turn_level_geometry" => turn_level,
        "gate_yard_dock_hints" => hints,
        "screen" => screen,
        "by_type" => by_type,
    })
}
