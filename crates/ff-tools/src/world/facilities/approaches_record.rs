//! The rows `facility-approaches` writes: the target a row is built for, what
//! routing said about it, and the record that results (a street chain, or a
//! labelled fallback with the reason).

use ff_core::pyfmt::round_py_n;

use super::common::{clean_text, haversine_mi, Target};
use super::screen::{
    BORDER_REFUSAL, HIGH_CONFIDENCE_TYPES, NAME_MATCHED_TYPES, SCREEN_REFUSAL_PREFIX,
    STATE_LINE_REFUSAL,
};
use crate::pyjson::{Object, Value};
use crate::pyobj;

/// The `--max-route-mi` default; also the bound the fallback sentence names.
pub const MAX_ROUTE_MI: f64 = 18.0;
/// A single-segment path shorter than this adds nothing over the fallback leg.
pub const MIN_PLAYABLE_ROUTE_MI: f64 = 2.0;
/// A chain whose public miles are at or under this is not a chain.
pub const MIN_CHAIN_ROUTE_MI: f64 = 0.5;
/// The longest private stretch a chain may begin on (calibrated against the
/// 2026-09-17 re-route; see the Python tool's comment in git history).
pub const MAX_YARD_STRETCH_MI: f64 = 1.0;
/// Owner ruling, 2026-09-17, by name: these take their chain past the cut.
pub const OWNER_ALLOWED_LONG_YARD_ROADS: &[&str] = &[
    "gary-in-us:steel_industrial:gary-works-steel-mill",
    "tampa-fl-us:cold_storage:tampa-cold-storage",
    "tampa-fl-us:port:port-tampa-bay-bulk-docks",
];
pub const YARD_STRETCH_TOO_LONG_REASON: &str =
    "The sourced endpoint is reached only over a long private road inside a large \
     site; whether a chain may run that far on private ground is left to the owner.";

const REPRESENTATIVE_REASON: &str =
    "Facility endpoint is representative fallback, so source-backed routing is not claimed.";
const NOT_ROUTED_REASON: &str = "Source-backed endpoint is outside this road-snap batch.";
const TOO_SHORT_REASON: &str =
    "Public-road path is shorter than the playable facility approach floor.";

/// One facility the command builds a row for: the world's facility, its
/// endpoint row (stage A) and its local approach row (stage B).
#[derive(Clone, Debug, PartialEq)]
pub struct ApproachTarget {
    pub facility_id: String,
    pub city: String,
    pub state: String,
    pub facility_name: String,
    pub facility_type: String,
    pub endpoint_name: String,
    pub lat: f64,
    pub lon: f64,
    pub start_lat: f64,
    pub start_lon: f64,
    pub endpoint_source_backed: bool,
    pub endpoint_fallback: bool,
    pub endpoint_source_note: String,
    pub local_approach_miles: f64,
    pub local_approach_road: String,
    /// `node/123` or `way/456`: the OSM object the endpoint sweep matched.
    pub endpoint_source_ref: String,
    /// The endpoint the re-sweep replaced because it lay across a national
    /// border or was another city's site across a provincial or state line.
    pub left_across_a_line: Option<String>,
}

/// Why a path search came back empty. `code` is the machine-readable half
/// of a row's `route_failure`.
// A road-graph router builds most of these; until one is wired in only the
// screen refusal is constructed.
#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq)]
pub enum RouteFailure {
    NoStartRoad,
    NoTargetRoad,
    TerminalOffGraph,
    OverBudget,
    TruckBanned,
    Gated,
    Disconnected,
    BeyondRouteLimit,
    YardTooLong,
    /// The freight-site screen refused the endpoint; carries why.
    ScreenRefused(String),
}

impl RouteFailure {
    /// The Python code. A screen refusal has no fixed code: its row text is
    /// the refusal prefix plus the reason (see [`RouteFailure::text`]).
    pub fn code(&self) -> &'static str {
        match self {
            RouteFailure::NoStartRoad => "no_start_road",
            RouteFailure::NoTargetRoad => "no_target_road",
            RouteFailure::TerminalOffGraph => "terminal_off_graph",
            RouteFailure::OverBudget => "over_budget",
            RouteFailure::TruckBanned => "truck_banned",
            RouteFailure::Gated => "gated",
            RouteFailure::Disconnected => "disconnected",
            RouteFailure::BeyondRouteLimit => "beyond_route_limit",
            RouteFailure::YardTooLong => "yard_too_long",
            RouteFailure::ScreenRefused(_) => SCREEN_REFUSAL_PREFIX,
        }
    }

    /// What a row's `route_failure` holds.
    pub fn text(&self) -> String {
        match self {
            RouteFailure::ScreenRefused(why) => format!("{SCREEN_REFUSAL_PREFIX}{why}"),
            other => other.code().to_string(),
        }
    }
}

/// The `street_choice` a freshly routed row carries: fastest by travel
/// time, under the one-way and truck rules of 2026-12-10.
pub const STREET_CHOICE: &str = "fastest_by_time_2026_12";

/// A routed path: the segments as they will be cleaned and written, plus
/// the optional row blocks the router measured.
#[derive(Clone, Debug, PartialEq)]
pub struct Chain {
    pub segments: Vec<Value>,
    pub total_miles: f64,
    pub yard_miles: f64,
    /// Optional row blocks: `driveway`, `street_counts`, `yard_road`,
    /// `exit_chains` (with `exit_chains_failed`).
    pub fields: Object,
}

/// What routing did with one target. `Chain` is built by a road-graph
/// router, which is not wired in yet.
#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq)]
pub enum RouteOutcome {
    NotAttempted,
    Failed(RouteFailure),
    Chain(Chain),
}

/// Routes one target over a road graph.
pub trait Router {
    fn route(&self, t: &ApproachTarget) -> RouteOutcome;

    /// Row blocks read while routing `t` that stand whatever became of its
    /// default chain (`exit_chains`, `exit_chains_failed`). Asked once, after
    /// [`Router::route`].
    fn exit_fields(&self, _t: &ApproachTarget) -> Object {
        Object::new()
    }

    /// The street detail of a chain baked before the street detail was,
    /// read back off the map (`chain_match.rs`): `segments`, `driveway` and
    /// `street_counts`, or `failure`. `None` when this router has no map.
    fn match_chain(&self, _t: &ApproachTarget, _recorded: &[Value]) -> Option<Value> {
        None
    }
    /// Lines for the run's report, once every target is routed.
    fn report(&self) -> Option<String> {
        None
    }
}

/// The router with no road graph behind it: every target is left unattempted
/// and so becomes a labelled fallback row.
pub struct NoRouter;

impl Router for NoRouter {
    fn route(&self, _t: &ApproachTarget) -> RouteOutcome {
        RouteOutcome::NotAttempted
    }
}

/// Expected road miles from the city context to the point being routed to:
/// the straight line to the endpoint times the 1.25 detour factor (capped
/// at 35), never less than the local approach figure.
pub fn routed_approach_miles(t: &ApproachTarget) -> f64 {
    let straight = haversine_mi(t.start_lat, t.start_lon, t.lat, t.lon);
    let to_endpoint = round_py_n((straight * 1.25).min(35.0), 1);
    to_endpoint.max(t.local_approach_miles)
}

/// Whether the type is one the command routes (the screen is always on).
pub fn type_eligible(facility_type: &str) -> bool {
    HIGH_CONFIDENCE_TYPES.contains(&facility_type) || NAME_MATCHED_TYPES.contains(&facility_type)
}

/// Every facility that has both an endpoint row (A) and a local approach row
/// (B), plus the ids that lack one.
pub fn build_targets(
    targets: &[Target],
    endpoints: &Object,
    local: &Object,
    local_prefix: &str,
) -> (Vec<ApproachTarget>, Vec<String>) {
    let mut out = Vec::new();
    let mut skipped = Vec::new();
    for t in targets {
        let a = endpoints.get(&t.facility_id);
        let b = local.get(&format!("{local_prefix}{}", t.facility_id));
        let (Some(a), Some(b)) = (a, b) else {
            skipped.push(t.facility_id.clone());
            continue;
        };
        let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let num = |v: &Value, k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0);
        let flag = |v: &Value, k: &str| v.get(k) == Some(&Value::Bool(true));
        out.push(ApproachTarget {
            facility_id: t.facility_id.clone(),
            city: t.city.clone(),
            state: t.state.clone(),
            facility_name: t.name.clone(),
            facility_type: t.facility_type.clone(),
            endpoint_name: text(a, "endpoint_name"),
            lat: num(a, "lat"),
            lon: num(a, "lon"),
            start_lat: t.city_lat,
            start_lon: t.city_lon,
            endpoint_source_backed: flag(a, "source_backed"),
            endpoint_fallback: flag(a, "fallback"),
            endpoint_source_note: text(a, "source_note"),
            local_approach_miles: num(b, "approach_miles"),
            local_approach_road: text(b, "road"),
            endpoint_source_ref: text(a, "source_ref"),
            left_across_a_line: a
                .get("replaced")
                .filter(|r| {
                    let why = r.get("reason").and_then(Value::as_str).unwrap_or("");
                    why == BORDER_REFUSAL || why == STATE_LINE_REFUSAL
                })
                .and_then(|r| r.get("endpoint_name"))
                .and_then(Value::as_str)
                .map(str::to_string),
        });
    }
    (out, skipped)
}

/// One sentence per way the path search can come back empty.
fn route_failure_sentence(failure: &RouteFailure) -> &'static str {
    match failure {
        RouteFailure::TruckBanned => {
            "Every public-road way in to the sourced endpoint is signed against trucks, so \
             no street chain is claimed."
        }
        RouteFailure::Gated => {
            "The only public-road way in to the sourced endpoint passes a gate or barrier on \
             a public street."
        }
        RouteFailure::NoStartRoad => {
            "No public road was found near the city context in the local extract."
        }
        RouteFailure::NoTargetRoad => {
            "No public surface road was found within the snap distance of the sourced endpoint."
        }
        RouteFailure::OverBudget => {
            "A public-road path to the sourced endpoint exists but is longer than the \
             bounded search for a facility at this distance."
        }
        RouteFailure::Disconnected => {
            "The roads at the sourced endpoint do not join the city context over public \
             surface roads, nor over a private road of the facility's own; a motorway, \
             water, a closed road or a gate on a public road lies between."
        }
        _ => {
            "No connected public-road path was found between the city context and sourced \
             endpoint."
        }
    }
}

/// Why a row is not turn level; "" when it is. The order is the Python
/// tool's, except that a target no router was asked about reads as outside
/// the batch only when its type and distance would have been routed: a type
/// or a distance that never qualifies keeps its own, more specific, reason.
pub fn fallback_reason(t: &ApproachTarget, turn_level: bool, outcome: &RouteOutcome) -> String {
    if turn_level {
        return String::new();
    }
    if !t.endpoint_source_backed || t.endpoint_fallback {
        return REPRESENTATIVE_REASON.to_string();
    }
    if let RouteOutcome::Failed(f @ RouteFailure::ScreenRefused(_)) = outcome {
        return format!("{} A street chain to it is not claimed.", f.text());
    }
    if !type_eligible(&t.facility_type) {
        return "Facility type was outside the high-confidence road-snap category set.".into();
    }
    if routed_approach_miles(t) > MAX_ROUTE_MI {
        return "Facility is beyond the bounded local route distance for this pass.".into();
    }
    match outcome {
        RouteOutcome::NotAttempted => NOT_ROUTED_REASON.to_string(),
        RouteOutcome::Failed(f) => route_failure_sentence(f).to_string(),
        // Unreachable: a chain that is not turn level has its own reason.
        RouteOutcome::Chain(_) => {
            route_failure_sentence(&RouteFailure::TerminalOffGraph).to_string()
        }
    }
}

/// A segment as it is written: the road and cue cleaned, the street detail
/// the router measured kept, miles to 2 places and the turn angle to 1.
pub fn clean_segment(segment: &Value) -> Value {
    let road = clean_text(
        segment
            .get("road")
            .map_or(String::new(), Value::py_str)
            .as_str(),
    );
    let road = if road.is_empty() {
        "a side street".to_string()
    } else {
        road
    };
    let cue = clean_text(
        segment
            .get("cue")
            .map_or(String::new(), Value::py_str)
            .as_str(),
    );
    let cue = if cue.is_empty() {
        format!("Use {road} for the facility approach.")
    } else {
        cue
    };
    let mut out = Object::new();
    for key in [
        "limit_mph",
        "limit_source",
        "limit_basis",
        "limit_input",
        "limit_changes",
        "controls",
    ] {
        if let Some(v) = segment.get(key) {
            out.insert(key, v.clone());
        }
    }
    let num = |k: &str, d: f64| segment.get(k).and_then(Value::as_f64).unwrap_or(d);
    out.insert("road", road.into());
    out.insert("miles", round_py_n(num("miles", 0.0), 2).into());
    out.insert("cue", cue.into());
    out.insert("speed_mph", num("speed_mph", 25.0).into());
    out.insert("turn_deg", round_py_n(num("turn_deg", 0.0), 1).into());
    Value::Object(out)
}

/// The row for one target.
pub fn approach_record(t: &ApproachTarget, outcome: &RouteOutcome) -> Value {
    let chain = match outcome {
        RouteOutcome::Chain(c) => Some(c),
        _ => None,
    };
    // The floors are held against PUBLIC miles: the facility's own private
    // road (`yard_miles`, zero for a public path) is not a street.
    let yard_miles = chain.map_or(0.0, |c| c.yard_miles);
    let public_miles = chain.map_or(0.0, |c| c.total_miles - c.yard_miles);
    let too_short = chain.is_some_and(|c| {
        public_miles <= MIN_CHAIN_ROUTE_MI
            || (public_miles <= MIN_PLAYABLE_ROUTE_MI && c.segments.len() < 2)
    });
    let owner_allowed = OWNER_ALLOWED_LONG_YARD_ROADS.contains(&t.facility_id.as_str());
    let too_long_yard =
        chain.is_some() && !too_short && yard_miles > MAX_YARD_STRETCH_MI && !owner_allowed;
    let turn_level = chain.is_some() && !too_short && !too_long_yard;

    let mut reason = fallback_reason(t, turn_level, outcome);
    if too_short {
        reason = TOO_SHORT_REASON.to_string();
    }
    if too_long_yard {
        reason = YARD_STRETCH_TOO_LONG_REASON.to_string();
    }
    // A REFUSED endpoint contributes nothing, its road context included: the
    // road was chosen by the very object the screen threw out.
    let screen_refused = reason.starts_with(SCREEN_REFUSAL_PREFIX);
    let approach_road = if screen_refused {
        ""
    } else {
        t.local_approach_road.as_str()
    };
    let segments: Vec<Value> = match chain {
        Some(c) if turn_level => c.segments.clone(),
        _ => vec![Value::Object(pyobj! {
            "road" => if approach_road.is_empty() { "local facility access road" } else { approach_road },
            "miles" => round_py_n(t.local_approach_miles.max(0.4), 2),
            "cue" => format!(
                "Use {} for the facility approach.",
                if approach_road.is_empty() { "the local facility access road" } else { approach_road }
            ),
            "speed_mph" => 25.0f64,
        })],
    };
    let cleaned: Vec<Value> = segments.iter().map(clean_segment).collect();
    let first_road = cleaned[0]
        .get("road")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let mut row = Object::new();
    let mut yard_road = false;
    if let Some(c) = chain.filter(|_| turn_level) {
        for key in [
            "yard_road",
            "street_counts",
            "driveway",
            "departure",
            "end_resnapped",
            "corner_reading",
        ] {
            if let Some(v) = c.fields.get(key).filter(|v| !matches!(v, Value::Null)) {
                if key == "yard_road" && yard_miles == 0.0 {
                    continue;
                }
                // The driveway rides with the street counts, and only when read.
                if key == "driveway"
                    && (!c.fields.contains_key("street_counts")
                        || v.as_object().is_none_or(Object::is_empty))
                {
                    continue;
                }
                yard_road |= key == "yard_road";
                row.insert(key, v.clone());
            }
        }
        // Marks a chain this router made, so a turn-level row kept from an
        // older bake is never read as one (coverage counts the rest).
        row.insert("street_choice", STREET_CHOICE.into());
    }
    let route_failure = match outcome {
        RouteOutcome::Failed(f) => f.text(),
        _ => String::new(),
    };
    let final_hint = if !turn_level {
        "Facility approach uses fallback road context; final gate, yard, dock, and driveway \
         are not source-backed."
    } else if yard_road {
        "Route reaches the sourced facility over its own private road; the gate, dock, and \
         position in the yard are not source-backed."
    } else {
        "Route reaches the sourced facility vicinity; final gate, yard, dock, and driveway \
         are not source-backed."
    };
    let total = match chain {
        Some(c) if turn_level => c.total_miles,
        _ => t.local_approach_miles,
    };
    for (k, v) in [
        ("target_type", Value::from("facility")),
        ("facility_id", t.facility_id.as_str().into()),
        ("city", t.city.as_str().into()),
        ("state", t.state.as_str().into()),
        ("facility_name", t.facility_name.as_str().into()),
        ("facility_type", t.facility_type.as_str().into()),
        ("endpoint_name", t.endpoint_name.as_str().into()),
        ("endpoint_source_backed", t.endpoint_source_backed.into()),
        ("road_snapped", chain.is_some().into()),
        ("turn_level", turn_level.into()),
        (
            "source_type",
            if turn_level {
                "osm_local_road_graph"
            } else {
                "facility_approach_fallback"
            }
            .into(),
        ),
        ("estimated", (!turn_level).into()),
        ("fallback", (!turn_level).into()),
        ("fallback_reason", reason.into()),
        // The machine-readable half of `fallback_reason`, so a merge can act
        // on WHY a route failed instead of matching on a sentence.
        ("route_failure", route_failure.into()),
        ("nearest_road_context", chain.is_some().into()),
        ("representative_fallback", t.endpoint_fallback.into()),
        ("gate_hint", false.into()),
        ("yard_hint", false.into()),
        ("dock_hint", false.into()),
        ("total_miles", round_py_n(total, 2).into()),
        ("approach_road", first_road.into()),
        ("segments", Value::Array(cleaned)),
        ("final_hint", final_hint.into()),
        ("source_note", t.endpoint_source_note.as_str().into()),
    ] {
        row.insert(k, v);
    }
    // The chains from the ramp terminals are the router's own reading,
    // whatever became of the city-centre chain.
    if let Some(c) = chain {
        for key in ["exit_chains", "exit_chains_failed"] {
            if let Some(v) = c.fields.get(key) {
                row.insert(key, v.clone());
            }
        }
    }
    Value::Object(row)
}
