//! The coverage block over a whole `facility_approaches.json` row map,
//! recomputed from the rows so a merged file always describes itself.

use std::collections::BTreeMap;

use ff_core::pyfmt::round_py_n;

use super::osm_router::AFTER_LOOKOUT;
use super::screen::SCREEN_REFUSAL_PREFIX;
use crate::pyjson::{Object, Value};

const LIMIT_READ: &str = "read";
const CONTROL_KINDS: [&str; 4] = ["signal", "all_way_stop", "stop", "give_way"];

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Int(i)) => *i != 0,
        Some(Value::Float(f)) => *f != 0.0,
        Some(Value::Str(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

fn int(v: Option<&Value>) -> i64 {
    v.and_then(Value::as_i64).unwrap_or(0)
}

fn segments_of(row: &Value) -> &[Value] {
    row.get("segments")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
}

fn is_turn(seg: &Value) -> bool {
    seg.get("cue")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_lowercase()
        .starts_with("turn ")
}

fn float_map(m: &BTreeMap<String, f64>) -> Value {
    let mut o = Object::new();
    for (k, v) in m {
        o.insert(k.clone(), Value::from(round_py_n(*v, 2)));
    }
    Value::Object(o)
}

fn int_map(m: &BTreeMap<String, i64>) -> Value {
    let mut o = Object::new();
    for (k, v) in m {
        o.insert(k.clone(), Value::from(*v));
    }
    Value::Object(o)
}

/// One chain family's accounting: miles of each limit kind, controls, turns.
struct Block {
    chains: i64,
    unmeasured: i64,
    unmeasured_why: BTreeMap<String, i64>,
    matched: i64,
    limit_miles: BTreeMap<String, f64>,
    fill_miles: BTreeMap<String, f64>,
    mph_miles: BTreeMap<String, f64>,
    not_multiple_of_5: i64,
    town_line: i64,
    turns: i64,
    turns_with_control: i64,
    controls: BTreeMap<String, i64>,
    intersections: i64,
    intersections_with_control: i64,
    ambiguous: i64,
    conflicts: i64,
    driveways: i64,
    residential_mi: f64,
    designated_mi: f64,
    service_between_streets: i64,
    /// Chains whose streets come from the search that prices a corner
    /// after the lookout (`osm_router::AFTER_LOOKOUT`).
    corners_after_lookout: i64,
}

impl Block {
    fn new() -> Self {
        Block {
            chains: 0,
            unmeasured: 0,
            unmeasured_why: BTreeMap::new(),
            matched: 0,
            limit_miles: ["read", "statutory", "assumed"]
                .iter()
                .map(|k| (k.to_string(), 0.0))
                .collect(),
            fill_miles: BTreeMap::new(),
            mph_miles: BTreeMap::new(),
            not_multiple_of_5: 0,
            town_line: 0,
            turns: 0,
            turns_with_control: 0,
            controls: CONTROL_KINDS.iter().map(|k| (k.to_string(), 0)).collect(),
            intersections: 0,
            intersections_with_control: 0,
            ambiguous: 0,
            conflicts: 0,
            driveways: 0,
            residential_mi: 0.0,
            designated_mi: 0.0,
            service_between_streets: 0,
            corners_after_lookout: 0,
        }
    }

    fn add(&mut self, chain: &Value) {
        let segments = segments_of(chain);
        self.chains += 1;
        if chain.get("corner_reading").and_then(Value::as_str) == Some(AFTER_LOOKOUT) {
            self.corners_after_lookout += 1;
        }
        if !segments.iter().any(|s| s.get("limit_source").is_some()) {
            self.unmeasured += 1;
            let why = match chain.get("street_match_failure").and_then(Value::as_str) {
                Some(w) if !w.is_empty() => w,
                _ if truthy(chain.get("stale_endpoint")) => "stale_endpoint",
                _ => "not_matched_yet",
            };
            *self.unmeasured_why.entry(why.to_string()).or_insert(0) += 1;
            return;
        }
        if chain.get("street_detail").and_then(Value::as_str) == Some("matched") {
            self.matched += 1;
        }
        for (i, seg) in segments.iter().enumerate() {
            let source = seg
                .get("limit_source")
                .and_then(Value::as_str)
                .unwrap_or("");
            let miles = seg.get("miles").and_then(Value::as_f64).unwrap_or(0.0);
            *self.limit_miles.entry(source.to_string()).or_insert(0.0) += miles;
            if source != LIMIT_READ {
                let basis = match seg.get("limit_basis").and_then(Value::as_str) {
                    Some(b) if !b.is_empty() => b,
                    _ => "past_driveway",
                };
                *self
                    .fill_miles
                    .entry(format!("{source}_{basis}"))
                    .or_insert(0.0) += miles;
            }
            let mph = seg
                .get("limit_mph")
                .map_or("None".to_string(), Value::py_str);
            *self.mph_miles.entry(mph).or_insert(0.0) += miles;
            // MUTCD 11th ed. 2B.21: limits are posted in multiples of 5 mph.
            // Counted and kept: a screen never edits the bake.
            if source == LIMIT_READ
                && seg.get("limit_mph").and_then(Value::as_f64).unwrap_or(0.0) % 5.0 != 0.0
            {
                self.not_multiple_of_5 += 1;
            }
            let controls = seg
                .get("controls")
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice);
            for entry in controls {
                let kind = entry.get("kind").and_then(Value::as_str).unwrap_or("");
                *self.controls.entry(kind.to_string()).or_insert(0) += 1;
            }
            if i > 0 && is_turn(seg) {
                self.turns += 1;
                if controls
                    .iter()
                    .any(|e| e.get("at_mi").and_then(Value::as_f64) == Some(0.0))
                {
                    self.turns_with_control += 1;
                }
            }
        }
        let counts = chain.get("street_counts");
        let count = |k: &str| int(counts.and_then(|c| c.get(k)));
        self.intersections += count("intersections");
        self.intersections_with_control += count("controlled");
        self.ambiguous += count("ambiguous");
        self.conflicts += count("conflicts");
        self.town_line += count("crosses_town_line");
        self.driveways += i64::from(truthy(chain.get("driveway")));
        let miles = |k: &str| {
            counts
                .and_then(|c| c.get(k))
                .and_then(Value::as_f64)
                .unwrap_or(0.0)
        };
        self.residential_mi += miles("residential_mi");
        self.designated_mi += miles("designated_mi");
        self.service_between_streets += count("service_between_streets");
    }

    fn into_object(self) -> Object {
        let limit_miles: BTreeMap<String, f64> = self
            .limit_miles
            .iter()
            .map(|(k, v)| (k.clone(), round_py_n(*v, 2)))
            .collect();
        let miles: f64 = limit_miles.values().sum();
        let ratio = if miles != 0.0 {
            round_py_n(
                limit_miles.get(LIMIT_READ).copied().unwrap_or(0.0) / miles,
                4,
            )
        } else {
            0.0
        };
        let mut o = Object::new();
        o.insert("chains", self.chains.into());
        o.insert("chains_unmeasured", self.unmeasured.into());
        o.insert(
            "chains_corners_read_after_lookout",
            self.corners_after_lookout.into(),
        );
        o.insert("unmeasured_why", int_map(&self.unmeasured_why));
        o.insert("chains_matched_to_osm", self.matched.into());
        o.insert("limit_miles", float_map(&self.limit_miles));
        o.insert("fill_miles_by_basis", float_map(&self.fill_miles));
        o.insert("limit_mph_miles", float_map(&self.mph_miles));
        o.insert(
            "screen_read_limit_not_multiple_of_5",
            self.not_multiple_of_5.into(),
        );
        o.insert("segments_crossing_town_line", self.town_line.into());
        o.insert("turns", self.turns.into());
        o.insert("turns_with_control", self.turns_with_control.into());
        o.insert("controls_by_kind", int_map(&self.controls));
        o.insert("intersections", self.intersections.into());
        o.insert(
            "intersections_with_control",
            self.intersections_with_control.into(),
        );
        o.insert(
            "screen_ambiguous_stop_on_intersection_node",
            self.ambiguous.into(),
        );
        o.insert(
            "screen_signal_and_sign_at_one_intersection",
            self.conflicts.into(),
        );
        o.insert("driveways", self.driveways.into());
        o.insert("limit_read_ratio", ratio.into());
        // Shares of chain miles, READ from the way tags (2026-12-10 rulings:
        // counted, not weighed by the router).
        let share = |part: f64| {
            if miles != 0.0 {
                round_py_n(part / miles, 4)
            } else {
                0.0
            }
        };
        o.insert(
            "residential_miles",
            round_py_n(self.residential_mi, 2).into(),
        );
        o.insert("residential_share", share(self.residential_mi).into());
        o.insert(
            "hgv_designated_miles",
            round_py_n(self.designated_mi, 2).into(),
        );
        o.insert("hgv_designated_share", share(self.designated_mi).into());
        o.insert(
            "chains_with_service_way_between_streets",
            self.service_between_streets.into(),
        );
        o
    }
}

/// The `streets` block: per chain family, the limits, controls and turns.
fn street_coverage(rows: &Object) -> Value {
    let (mut default, mut exits, mut departures) = (Block::new(), Block::new(), Block::new());
    let mut failed: BTreeMap<String, i64> = BTreeMap::new();
    for (_, row) in rows.iter() {
        if truthy(row.get("turn_level")) {
            default.add(row);
            if let Some(departure) = row.get("departure").filter(|d| d.as_object().is_some()) {
                departures.add(departure);
            }
        }
        for chain in row
            .get("exit_chains")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
        {
            exits.add(chain);
        }
        for miss in row
            .get("exit_chains_failed")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
        {
            let why = match miss.get("route_failure").and_then(Value::as_str) {
                Some(w) if !w.is_empty() => w,
                _ => "unknown",
            };
            *failed.entry(why.to_string()).or_insert(0) += 1;
        }
    }
    let mut exit_obj = exits.into_object();
    exit_obj.insert("terminals_failed", int_map(&failed));
    let mut o = Object::new();
    o.insert("default_chains", Value::Object(default.into_object()));
    o.insert("exit_chains", Value::Object(exit_obj));
    o.insert("departure_chains", Value::Object(departures.into_object()));
    Value::Object(o)
}

/// The coverage block to write: what [`approach_coverage`] counts from the
/// rows, plus every figure another pass recorded in the stored block.
///
/// Some figures cannot be recounted from the rows: `street_limits` belongs to
/// `facility-limit-merge`, and the brief 13 audit counts chains that were
/// left out and never became rows. A run that rebuilt the block from the rows
/// alone erased them (the Forks run of 2026-12-22 did), so a key the count
/// does not produce is carried over as stored.
pub fn coverage_keeping_other_passes(rows: &Object, stored: Option<&Value>) -> Value {
    let mut coverage = approach_coverage(rows);
    if let (Some(fresh), Some(Value::Object(stored))) = (coverage.as_object_mut(), stored) {
        for (key, value) in stored.iter() {
            if !fresh.contains_key(key) {
                fresh.insert(key.clone(), value.clone());
            }
        }
    }
    coverage
}

/// The coverage block of the whole file, in the committed file's shape.
pub fn approach_coverage(rows: &Object) -> Value {
    let flag = |r: &Value, k: &str| truthy(r.get(k));
    let count = |f: &dyn Fn(&Value) -> bool| rows.values().filter(|r| f(r)).count() as i64;
    let (mut corners, mut read) = (0i64, 0i64);
    for (_, r) in rows.iter() {
        for s in segments_of(r) {
            if is_turn(s) {
                corners += 1;
                if s.get("turn_deg").and_then(Value::as_f64).unwrap_or(0.0) > 0.0 {
                    read += 1;
                }
            }
        }
    }
    let ratio = if corners > 0 {
        round_py_n(read as f64 / corners as f64, 4)
    } else {
        0.0
    };
    let mut o = Object::new();
    o.insert("corners", corners.into());
    o.insert("corners_angle_read", read.into());
    o.insert("corners_angle_assumed", (corners - read).into());
    o.insert("corners_angle_read_ratio", ratio.into());
    o.insert("facilities", rows.0.len().into());
    o.insert(
        "source_backed_endpoints",
        count(&|r| flag(r, "endpoint_source_backed")).into(),
    );
    o.insert("road_snapped", count(&|r| flag(r, "road_snapped")).into());
    o.insert("turn_level", count(&|r| flag(r, "turn_level")).into());
    // Chains this router did not make: kept from an older bake because the
    // fresh route failed, so never checked against one-way streets.
    let kept = |ca: bool| {
        count(&|r| {
            flag(r, "turn_level")
                && r.get("street_choice").is_none()
                && r.get("city")
                    .and_then(Value::as_str)
                    .is_some_and(|c| c.ends_with("_ca") == ca)
        })
    };
    o.insert("turn_level_kept_from_older_router_us", kept(false).into());
    o.insert("turn_level_kept_from_older_router_ca", kept(true).into());
    // Chains that end at the nearest node the truck can legally reach,
    // because the node nearest the endpoint cannot be (`end_resnapped`).
    o.insert(
        "turn_level_end_resnapped",
        count(&|r| flag(r, "turn_level") && r.get("end_resnapped").is_some()).into(),
    );
    o.insert(
        "nearest_road_fallback",
        count(&|r| flag(r, "endpoint_source_backed") && !flag(r, "road_snapped")).into(),
    );
    o.insert(
        "endpoint_screen_refused",
        count(&|r| {
            r.get("fallback_reason")
                .and_then(Value::as_str)
                .unwrap_or("")
                .starts_with(SCREEN_REFUSAL_PREFIX)
        })
        .into(),
    );
    o.insert(
        "representative_fallback",
        count(&|r| flag(r, "representative_fallback")).into(),
    );
    o.insert(
        "stale_chain_kept",
        count(&|r| flag(r, "stale_endpoint")).into(),
    );
    o.insert(
        "gate_yard_dock_hints",
        count(&|r| flag(r, "gate_hint") || flag(r, "yard_hint") || flag(r, "dock_hint")).into(),
    );
    o.insert("streets", street_coverage(rows));
    Value::Object(o)
}
