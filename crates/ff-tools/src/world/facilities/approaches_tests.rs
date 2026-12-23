use std::collections::BTreeSet;

use super::approaches_coverage::{approach_coverage, coverage_keeping_other_passes};
use super::approaches_merge::{
    chain_is_current, merge_existing, shared_turn_level_guard, FreshRow,
};
use super::approaches_record::{
    approach_record, build_targets, ApproachTarget, Chain, NoRouter, RouteFailure, RouteOutcome,
    Router,
};
use super::common::Target;
use super::endpoints_record::endpoint_coverage;
use super::screen::SCREEN_REFUSAL_PREFIX;
use crate::pyjson::{self, Object, Value};
use crate::pyobj;
use crate::util;

fn target(id: &str) -> ApproachTarget {
    ApproachTarget {
        facility_id: id.into(),
        city: "toronto_on_ca".into(),
        state: "Ontario".into(),
        facility_name: "Toronto Cold Storage".into(),
        facility_type: "cold_storage".into(),
        endpoint_name: "Acme Cold Storage".into(),
        lat: 43.70,
        lon: -79.40,
        start_lat: 43.6532,
        start_lon: -79.3832,
        endpoint_source_backed: true,
        endpoint_fallback: false,
        endpoint_source_note: "Source-backed endpoint.".into(),
        local_approach_miles: 4.5,
        local_approach_road: "Eastern Avenue".into(),
        endpoint_source_ref: "way/1".into(),
        left_across_a_line: None,
    }
}

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row.get(key).and_then(Value::as_str).unwrap_or("")
}

fn seg(road: &str, cue: &str, miles: f64) -> Value {
    Value::Object(pyobj! {
        "road" => road, "miles" => miles, "cue" => cue, "speed_mph" => 30.0f64,
        "turn_deg" => 0.0f64, "limit_mph" => 30.0f64, "limit_source" => "read",
        "controls" => Value::Array(Vec::new()),
    })
}

fn chain(total: f64, yard: f64, segments: usize) -> RouteOutcome {
    RouteOutcome::Chain(Chain {
        segments: (0..segments)
            .map(|i| {
                seg(
                    &format!("Street {i}"),
                    "Start on Street.",
                    total / segments as f64,
                )
            })
            .collect(),
        total_miles: total,
        yard_miles: yard,
        fields: Object::new(),
    })
}

#[test]
fn not_attempted_is_a_fallback_with_its_reason() {
    let t = target("toronto-on-ca:cold_storage:acme");
    let row = approach_record(&t, &NoRouter.route(&t));
    assert_eq!(text(&row, "source_type"), "facility_approach_fallback");
    assert_eq!(row.get("turn_level"), Some(&Value::Bool(false)));
    assert_eq!(row.get("fallback"), Some(&Value::Bool(true)));
    assert_eq!(row.get("total_miles").and_then(Value::as_f64), Some(4.5));
    assert_eq!(
        text(&row, "fallback_reason"),
        "Source-backed endpoint is outside this road-snap batch."
    );
    assert_eq!(text(&row, "route_failure"), "");
    let segments = row.get("segments").and_then(Value::as_array).unwrap();
    assert_eq!(segments.len(), 1);
    assert_eq!(
        text(&segments[0], "cue"),
        "Use Eastern Avenue for the facility approach."
    );
    assert_eq!(text(&row, "approach_road"), "Eastern Avenue");
}

#[test]
fn representative_endpoint_reason_wins_over_batch() {
    let mut t = target("toronto-on-ca:cold_storage:acme");
    t.endpoint_source_backed = false;
    t.endpoint_fallback = true;
    t.local_approach_road = String::new();
    let row = approach_record(&t, &RouteOutcome::NotAttempted);
    assert_eq!(
        text(&row, "fallback_reason"),
        "Facility endpoint is representative fallback, so source-backed routing is not claimed."
    );
    assert_eq!(row.get("representative_fallback"), Some(&Value::Bool(true)));
    assert_eq!(text(&row, "approach_road"), "local facility access road");
    let cue = text(&row.get("segments").unwrap().as_array().unwrap()[0], "cue").to_string();
    assert_eq!(
        cue,
        "Use the local facility access road for the facility approach."
    );
}

#[test]
fn a_type_or_distance_that_never_routes_keeps_its_own_reason() {
    let mut t = target("a");
    t.facility_type = "retail_store".into();
    let row = approach_record(&t, &RouteOutcome::NotAttempted);
    assert_eq!(
        text(&row, "fallback_reason"),
        "Facility type was outside the high-confidence road-snap category set."
    );
    let mut far = target("b");
    far.lat = 44.5;
    let row = approach_record(&far, &RouteOutcome::NotAttempted);
    assert_eq!(
        text(&row, "fallback_reason"),
        "Facility is beyond the bounded local route distance for this pass."
    );
}

#[test]
fn route_failures_name_their_sentence_and_code() {
    let t = target("a");
    let row = approach_record(&t, &RouteOutcome::Failed(RouteFailure::Disconnected));
    assert_eq!(text(&row, "route_failure"), "disconnected");
    assert!(text(&row, "fallback_reason").starts_with("The roads at the sourced endpoint"));
    let row = approach_record(&t, &RouteOutcome::Failed(RouteFailure::TerminalOffGraph));
    assert!(text(&row, "fallback_reason").starts_with("No connected public-road path"));
    assert_eq!(RouteFailure::BeyondRouteLimit.code(), "beyond_route_limit");
    assert_eq!(RouteFailure::YardTooLong.code(), "yard_too_long");
}

#[test]
fn a_refused_endpoint_contributes_no_road() {
    let t = target("a");
    let out = RouteOutcome::Failed(RouteFailure::ScreenRefused("It is a shop.".into()));
    let row = approach_record(&t, &out);
    assert_eq!(
        text(&row, "fallback_reason"),
        format!("{SCREEN_REFUSAL_PREFIX}It is a shop. A street chain to it is not claimed.")
    );
    assert_eq!(
        text(&row, "route_failure"),
        format!("{SCREEN_REFUSAL_PREFIX}It is a shop.")
    );
    assert_eq!(text(&row, "approach_road"), "local facility access road");
}

#[test]
fn a_routed_chain_is_turn_level_unless_it_is_too_short_or_too_yardy() {
    let t = target("a");
    let row = approach_record(&t, &chain(3.0, 0.0, 3));
    assert_eq!(row.get("turn_level"), Some(&Value::Bool(true)));
    assert_eq!(text(&row, "source_type"), "osm_local_road_graph");
    assert_eq!(text(&row, "fallback_reason"), "");
    assert_eq!(row.get("total_miles").and_then(Value::as_f64), Some(3.0));

    let short = approach_record(&t, &chain(0.4, 0.0, 3));
    assert_eq!(short.get("turn_level"), Some(&Value::Bool(false)));
    assert_eq!(short.get("road_snapped"), Some(&Value::Bool(true)));
    assert!(text(&short, "fallback_reason").starts_with("Public-road path is shorter"));
    // One segment under the playable floor is also too short.
    let one = approach_record(&t, &chain(1.5, 0.0, 1));
    assert_eq!(one.get("turn_level"), Some(&Value::Bool(false)));

    let yardy = approach_record(&t, &chain(5.0, 1.5, 3));
    assert_eq!(yardy.get("turn_level"), Some(&Value::Bool(false)));
    assert!(text(&yardy, "fallback_reason").starts_with("The sourced endpoint is reached only"));
    let allowed = target("gary-in-us:steel_industrial:gary-works-steel-mill");
    let row = approach_record(&allowed, &chain(5.0, 1.5, 3));
    assert_eq!(row.get("turn_level"), Some(&Value::Bool(true)));
}

#[test]
fn a_chain_carries_the_blocks_its_router_measured() {
    let t = target("a");
    let mut c = Chain {
        segments: vec![
            seg("A", "Start on A.", 1.0),
            seg("B", "Turn left onto B.", 1.0),
        ],
        total_miles: 2.0,
        yard_miles: 0.0,
        fields: Object::new(),
    };
    c.fields
        .insert("driveway", Value::Object(pyobj! { "at_mi" => 1.9f64 }));
    c.fields.insert(
        "street_counts",
        Value::Object(pyobj! { "intersections" => 3i64 }),
    );
    c.fields.insert("exit_chains", Value::Array(vec![]));
    c.fields.insert("exit_chains_failed", Value::Array(vec![]));
    let row = approach_record(&t, &RouteOutcome::Chain(c));
    assert!(row.get("driveway").is_some());
    assert!(row.get("exit_chains").is_some());
    assert!(row.get("street_counts").is_some());
}

fn fresh(id: &str, row: Value, attempted: bool) -> FreshRow {
    FreshRow {
        id: id.into(),
        row,
        attempted,
        left_across_a_line: None,
        matched: None,
    }
}

fn stub(id: &str, turn_level: bool, reason: &str) -> Value {
    Value::Object(pyobj! {
        "facility_id" => id, "turn_level" => turn_level, "road_snapped" => turn_level,
        "fallback" => !turn_level, "fallback_reason" => reason, "estimated" => false,
        "endpoint_source_backed" => true, "representative_fallback" => false,
        "gate_hint" => false, "yard_hint" => false, "dock_hint" => false,
        "state" => "Ontario", "endpoint_name" => "Acme", "source_note" => "note",
        "route_failure" => "",
    })
}

fn rows(items: Vec<(&str, Value)>) -> Object {
    let mut o = Object::new();
    for (k, v) in items {
        o.insert(k, v);
    }
    o
}

fn everything(_: &str, _: &Value) -> bool {
    true
}

fn batch() -> BTreeSet<String> {
    ["Ontario".to_string()].into()
}

#[test]
fn merge_keeps_old_turn_level_when_fresh_fails() {
    let old = rows(vec![("a", stub("a", true, ""))]);
    let f = [fresh(
        "a",
        stub("a", false, "No connected public-road path."),
        true,
    )];
    let (merged, summary) = merge_existing(&old, &f, &everything, "2026-11-29", &batch());
    assert_eq!(merged.get("a"), old.get("a"));
    assert_eq!(summary.kept_turn_level, 1);
    assert_eq!(summary.demoted, 0);
}

#[test]
fn truck_banned_demotes() {
    let old = rows(vec![("a", stub("a", true, ""))]);
    let mut banned = stub("a", false, "x");
    banned
        .as_object_mut()
        .unwrap()
        .insert("route_failure", "truck_banned".into());
    let f = [fresh("a", banned.clone(), true)];
    let (merged, summary) = merge_existing(&old, &f, &everything, "2026-11-29", &batch());
    assert_eq!(merged.get("a"), Some(&banned));
    assert_eq!(summary.demoted, 1);
    let value = summary.to_value("2026-11-29", &["Ontario".to_string()]);
    assert_eq!(
        value
            .get("chain_dropped_truck_banned")
            .and_then(Value::as_i64),
        Some(1)
    );
    // A chain lost with no reason refuses the write; this one has a reason.
    assert!(shared_turn_level_guard(&old, &merged, 0).is_err());
    assert!(shared_turn_level_guard(&old, &merged, summary.dropped_on_purpose()).is_ok());
}

#[test]
fn a_chain_to_a_site_left_across_a_line_is_dropped() {
    // Ottawa's dry warehouse, 2026-12-01: its endpoint moved off a Gatineau
    // site, the new one could not be routed, and the Gatineau streets stayed.
    let named = |turn_level: bool, endpoint: &str, reason: &str| {
        let mut row = stub("a", turn_level, reason);
        row.as_object_mut()
            .unwrap()
            .insert("endpoint_name", endpoint.into());
        row
    };
    let old = rows(vec![("a", named(true, "Postes Canada Distribution", ""))]);
    let failed = named(false, "Canada Post - Ottawa Distribution Centre", "x");
    let mut f = [fresh("a", failed.clone(), true)];
    // An ordinary replaced endpoint keeps its stale chain.
    let (merged, summary) = merge_existing(&old, &f, &everything, "2026-12-01", &batch());
    assert!(merged.get("a").unwrap().get("stale_endpoint").is_some());
    assert_eq!(summary.refused, 0);
    // One replaced for lying across a line does not.
    f[0].left_across_a_line = Some("Postes Canada Distribution".into());
    let (merged, summary) = merge_existing(&old, &f, &everything, "2026-12-01", &batch());
    assert_eq!(merged.get("a"), Some(&failed));
    assert_eq!(summary.refused, 1);
}

#[test]
fn a_refused_endpoint_drops_its_chain() {
    let old = rows(vec![("a", stub("a", true, ""))]);
    let mut refused = stub("a", false, "x");
    refused.as_object_mut().unwrap().insert(
        "route_failure",
        format!("{SCREEN_REFUSAL_PREFIX}It is another city's yard.").into(),
    );
    let f = [fresh("a", refused.clone(), true)];
    let (merged, summary) = merge_existing(&old, &f, &everything, "2026-12-01", &batch());
    assert_eq!(merged.get("a"), Some(&refused));
    assert_eq!((summary.refused, summary.demoted), (1, 0));
    let value = summary.to_value("2026-12-01", &["Quebec".to_string()]);
    assert_eq!(
        value
            .get("chain_dropped_endpoint_refused")
            .and_then(Value::as_i64),
        Some(1)
    );
    assert!(shared_turn_level_guard(&old, &merged, summary.dropped_on_purpose()).is_ok());
}

#[test]
fn merge_keeps_chains_and_untried_rows_across_a_partial_batch() {
    let residual = "Re-geocode within city bounds found no high-confidence OSM name+type match.";
    let outside = "Source-backed endpoint is outside this road-snap batch.";
    let no_path = "No connected public-road path was found.";
    let mut est = stub("tx:residual", false, residual);
    est.as_object_mut().unwrap().insert("state", "Texas".into());
    let old = rows(vec![
        ("tx:chain", stub("tx:chain", true, "")),
        ("tx:residual", est),
        ("on:chain", stub("on:chain", true, "")),
        ("on:untried", stub("on:untried", false, outside)),
        ("on:new", stub("on:new", false, outside)),
        ("on:retired", stub("on:retired", false, outside)),
    ]);
    let owned = |k: &str, _: &Value| k.starts_with("on:");
    let f = [
        fresh("on:chain", stub("on:chain", false, no_path), true),
        fresh("on:untried", stub("on:untried", false, outside), false),
        fresh("on:new", stub("on:new", true, ""), true),
        fresh("on:added", stub("on:added", true, ""), true),
    ];
    let (merged, s) = merge_existing(&old, &f, &owned, "2026-11-29", &batch());
    assert_eq!(merged.get("tx:chain"), old.get("tx:chain"));
    assert_eq!(merged.get("tx:residual"), old.get("tx:residual"));
    assert_eq!(merged.get("on:chain"), old.get("on:chain"));
    assert_eq!(merged.get("on:untried"), old.get("on:untried"));
    assert_eq!(
        merged.get("on:new").unwrap().get("turn_level"),
        Some(&Value::Bool(true))
    );
    assert!(merged.contains_key("on:added"));
    assert!(!merged.contains_key("on:retired"));
    assert_eq!(
        (
            s.new_geometry,
            s.kept_turn_level,
            s.refreshed,
            s.kept,
            s.added
        ),
        (1, 1, 0, 1, 1)
    );
    assert_eq!(merged.0.len(), 6);
}

#[test]
fn merge_refreshes_only_what_the_batch_attempted() {
    let outside = "Source-backed endpoint is outside this road-snap batch.";
    let no_path = "No connected public-road path was found.";
    let old = rows(vec![
        ("tried", stub("tried", false, outside)),
        ("missed", stub("missed", false, outside)),
    ]);
    let f = [
        fresh("tried", stub("tried", false, no_path), true),
        fresh("missed", stub("missed", false, no_path), false),
    ];
    let (merged, s) = merge_existing(&old, &f, &everything, "2026-11-29", &batch());
    assert_eq!(
        text(merged.get("tried").unwrap(), "fallback_reason"),
        no_path
    );
    assert_eq!(
        text(merged.get("missed").unwrap(), "fallback_reason"),
        outside
    );
    assert_eq!((s.refreshed, s.kept), (1, 1));
}

#[test]
fn merge_rebuilds_a_chain_whose_endpoint_was_replaced() {
    let row = |id: &str, turn: bool, endpoint: &str, note: &str, reason: &str| {
        let mut r = stub(id, turn, reason);
        let o = r.as_object_mut().unwrap();
        o.insert("endpoint_name", endpoint.into());
        o.insert("source_note", note.into());
        r
    };
    let old = rows(vec![
        ("rebuilt", row("rebuilt", true, "UP Subdivision", "old", "")),
        ("no_path", row("no_path", true, "Elm Substation", "old", "")),
        ("refused", row("refused", true, "Bus Terminal", "old", "")),
        ("rail", row("rail", false, "NS Main Line", "old", "type")),
    ]);
    let disconnected = "The roads do not join.";
    let f = [
        fresh(
            "rebuilt",
            row("rebuilt", true, "Lakefront Warehouse", "resweep", ""),
            true,
        ),
        fresh(
            "no_path",
            row(
                "no_path",
                false,
                "Island Cold Storage",
                "resweep",
                disconnected,
            ),
            true,
        ),
        fresh(
            "refused",
            row("refused", false, "Bus Terminal", "old", "refused"),
            true,
        ),
        fresh(
            "rail",
            row("rail", false, "Corwith Yard", "resweep", "type"),
            false,
        ),
    ];
    let (merged, s) = merge_existing(&old, &f, &everything, "2026-09-17", &batch());
    assert_eq!(
        text(merged.get("rebuilt").unwrap(), "endpoint_name"),
        "Lakefront Warehouse"
    );
    let kept = merged.get("no_path").unwrap();
    assert_eq!(kept.get("turn_level"), Some(&Value::Bool(true)));
    assert_eq!(text(kept, "endpoint_name"), "Elm Substation");
    let stale = kept.get("stale_endpoint").unwrap();
    assert_eq!(text(stale, "endpoint_now"), "Island Cold Storage");
    assert_eq!(text(stale, "rebuild_failed"), disconnected);
    assert_eq!(text(stale, "accessed"), "2026-09-17");
    assert_eq!(merged.get("refused"), old.get("refused"));
    assert_eq!(
        text(merged.get("rail").unwrap(), "endpoint_name"),
        "Corwith Yard"
    );
    assert_eq!((s.rebuilt, s.stale), (1, 1));
    assert!(!chain_is_current(old.get("rebuilt").unwrap(), &f[0].row));
    let coverage = approach_coverage(&merged);
    assert_eq!(coverage.get("turn_level").and_then(Value::as_i64), Some(3));
    assert_eq!(
        coverage.get("stale_chain_kept").and_then(Value::as_i64),
        Some(1)
    );
    let block = s.to_value("2026-09-17", &["Ontario".to_string()]);
    assert_eq!(
        block.get("rebuilt_to_new_endpoint").and_then(Value::as_i64),
        Some(1)
    );
    assert_eq!(
        block.get("stale_chain_kept").and_then(Value::as_i64),
        Some(1)
    );
}

#[test]
fn write_guard_refuses_lost_turn_level() {
    let old = rows(vec![
        ("a", stub("a", true, "")),
        ("retired", stub("retired", true, "")),
        ("b", stub("b", false, "x")),
    ]);
    let healthy = rows(vec![("a", stub("a", true, "")), ("b", stub("b", true, ""))]);
    assert!(shared_turn_level_guard(&old, &healthy, 0).is_ok());
    let lost = rows(vec![
        ("a", stub("a", false, "x")),
        ("b", stub("b", false, "x")),
    ]);
    assert!(shared_turn_level_guard(&old, &lost, 0)
        .unwrap_err()
        .contains("lost its turn-level chain"));
}

#[test]
fn merge_leaves_unowned_rows_in_place() {
    let old = rows(vec![
        ("us:a", stub("us:a", true, "")),
        ("ca:a", stub("ca:a", false, "x")),
        ("us:z", stub("us:z", false, "y")),
    ]);
    let owned = |k: &str, _: &Value| k.starts_with("ca:");
    let f = [fresh("ca:a", stub("ca:a", true, ""), true)];
    let (merged, _) = merge_existing(&old, &f, &owned, "d", &batch());
    let keys: Vec<&str> = merged.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(keys, ["us:a", "ca:a", "us:z"]);
    assert_eq!(merged.get("us:a"), old.get("us:a"));
    assert_eq!(merged.get("us:z"), old.get("us:z"));
}

fn world_target(id: &str, ty: &str) -> Target {
    Target {
        facility_id: id.into(),
        city: "toronto_on_ca".into(),
        state: "Ontario".into(),
        country: "CA".into(),
        name: id.into(),
        facility_type: ty.into(),
        lat: 43.66,
        lon: -79.39,
        city_lat: 43.6532,
        city_lon: -79.3832,
        estimated: false,
        source_note: String::new(),
    }
}

#[test]
fn coverage_matches_endpoint_coverage() {
    let ids = [
        ("t:cold_storage:one", "cold_storage", true),
        ("t:warehouse:two", "warehouse", true),
        ("t:port:three", "port", false),
        ("t:rail:four", "rail", false),
    ];
    let mut a = Object::new();
    let mut b = Object::new();
    let mut world = Vec::new();
    for (id, ty, backed) in ids {
        world.push(world_target(id, ty));
        a.insert(
            id,
            Value::Object(pyobj! {
                "facility_id" => id, "facility_type" => ty, "endpoint_name" => "Endpoint",
                "lat" => 43.67f64, "lon" => -79.40f64, "source_backed" => backed,
                "fallback" => !backed, "source_note" => "n", "source_ref" => "way/9",
            }),
        );
        b.insert(
            format!("facility:{id}"),
            Value::Object(pyobj! { "approach_miles" => 3.0f64, "road" => "Queen Street" }),
        );
    }
    let (targets, skipped) = build_targets(&world, &a, &b, "facility:");
    assert!(skipped.is_empty());
    assert_eq!(targets.len(), 4);
    let mut out = Object::new();
    for t in &targets {
        out.insert(
            t.facility_id.clone(),
            approach_record(t, &NoRouter.route(t)),
        );
    }
    let ours = approach_coverage(&out);
    let theirs = endpoint_coverage(&a);
    let n = |v: &Value, k: &str| v.get(k).and_then(Value::as_i64).unwrap();
    assert_eq!(n(&ours, "facilities"), n(&theirs, "facilities"));
    assert_eq!(
        n(&ours, "source_backed_endpoints"),
        n(&theirs, "source_backed")
    );
    assert_eq!(n(&ours, "representative_fallback"), n(&theirs, "fallback"));
    assert_eq!(n(&ours, "turn_level"), 0);
    assert_eq!(
        n(&ours, "road_snapped") + n(&ours, "nearest_road_fallback"),
        n(&ours, "source_backed_endpoints")
    );
}

#[test]
fn targets_without_both_rows_are_skipped() {
    let world = [
        world_target("t:a", "warehouse"),
        world_target("t:b", "warehouse"),
    ];
    let a = rows(vec![(
        "t:a",
        Value::Object(pyobj! { "source_backed" => true }),
    )]);
    let b = rows(vec![(
        "facility:t:a",
        Value::Object(pyobj! { "approach_miles" => 2.0f64, "road" => "X" }),
    )]);
    let (targets, skipped) = build_targets(&world, &a, &b, "facility:");
    assert_eq!(targets.len(), 1);
    assert_eq!(skipped, ["t:b"]);
}

#[test]
fn coverage_reproduces_the_committed_file() {
    let path = util::repo_root()
        .join("data")
        .join("facility_approaches.json");
    let Ok(Value::Object(file)) = pyjson::load_path(&path) else {
        return; // a checkout with no data tree has nothing to compare
    };
    let rows = file.get("approaches").and_then(Value::as_object).unwrap();
    // Compared as the writer dumps them: the file is sorted, the block is built in order.
    let show = |v: &Value| pyjson::dumps(v, &pyjson::Options::indent(2).sorted());
    let mut stored = file
        .get("coverage")
        .and_then(Value::as_object)
        .unwrap()
        .clone();
    // `street_limits` describes the run merged by `facility-limit-merge`.
    stored.remove("street_limits");

    // The brief 13 audit in ROADMAP.md counts rejected candidates that
    // never became rows and slower re-bakes whose older chains were kept.
    for (key, count) in [
        ("exit_chains_left_out_no_trip_takes", 18),
        ("exit_chains_left_out_slower_than_today", 331),
        ("exit_chains_left_out_slower_by_the_wheel", 5),
    ] {
        assert_eq!(
            stored.remove(key).and_then(|v| v.as_i64()),
            Some(count),
            "{key}"
        );
    }
    let kept = stored
        .remove("rebaked_chains_kept_as_stored_slower")
        .expect("slower re-bake counts");
    let expected =
        Value::Object(pyobj! { "arrival" => 46i64, "departure" => 61i64, "exit" => 102i64 });
    assert_eq!(show(&kept), show(&expected));

    assert_eq!(show(&approach_coverage(rows)), show(&Value::Object(stored)));
}

#[test]
fn an_owned_facility_with_no_endpoint_row_drops_from_the_merge() {
    let world = [world_target("t:a", "warehouse")];
    let a = Object::new();
    let b = rows(vec![(
        "facility:t:a",
        Value::Object(pyobj! { "approach_miles" => 2.0f64, "road" => "X" }),
    )]);
    let (targets, skipped) = build_targets(&world, &a, &b, "facility:");
    assert!(targets.is_empty());
    assert_eq!(skipped, ["t:a"]);
    let old = rows(vec![
        ("t:a", stub("t:a", false, "x")),
        ("us:z", stub("us:z", false, "y")),
    ]);
    let owned = |k: &str, _: &Value| k.starts_with("t:");
    let (merged, _) = merge_existing(&old, &[], &owned, "d", &batch());
    assert!(!merged.contains_key("t:a"));
    assert!(merged.contains_key("us:z"));
}

#[test]
fn a_source_record_carries_the_extract_date_and_every_path() {
    use super::approaches::approach_source;
    let one = approach_source("Ontario", &["a.osm.pbf".into()], "2026-11-01");
    assert_eq!(text(&one, "extract_date"), "2026-11-01");
    assert_eq!(text(&one, "file"), "a.osm.pbf");
    assert!(one.get("files").is_none());
    let two = approach_source("Ontario", &["a.pbf".into(), "b.pbf".into()], "2026-11-01");
    assert_eq!(
        two.get("files").and_then(Value::as_array).map(Vec::len),
        Some(2)
    );
}

#[test]
fn a_driveway_is_written_only_with_street_counts() {
    let t = target("a");
    let mut c = Chain {
        segments: vec![
            seg("A", "Start on A.", 1.0),
            seg("B", "Turn left onto B.", 1.0),
        ],
        total_miles: 2.0,
        yard_miles: 0.0,
        fields: Object::new(),
    };
    c.fields
        .insert("driveway", Value::Object(pyobj! { "at_mi" => 1.9f64 }));
    let row = approach_record(&t, &RouteOutcome::Chain(c.clone()));
    assert!(row.get("driveway").is_none());
    c.fields.insert(
        "street_counts",
        Value::Object(pyobj! { "intersections" => 3i64 }),
    );
    let row = approach_record(&t, &RouteOutcome::Chain(c));
    assert!(row.get("driveway").is_some());
}

#[test]
fn row_changes_counts_owned_rows_and_flags_any_other() {
    use super::approaches::row_changes;
    let mut old = Object::new();
    old.insert("a:1", Value::Object(pyobj! { "city" => "a", "x" => 1i64 }));
    old.insert("b:1", Value::Object(pyobj! { "city" => "b", "x" => 1i64 }));
    let mut merged = old.clone();
    merged.insert("a:2", Value::Object(pyobj! { "city" => "a", "x" => 2i64 }));
    let owned = |_: &str, row: &Value| row.get("city").and_then(Value::as_str) == Some("a");
    let moved = row_changes(&old, &merged, &owned);
    assert_eq!((moved.kept, moved.added, moved.changed), (1, 1, 0));
    assert_eq!(moved.changed_elsewhere, 0);
    merged.insert("b:1", Value::Object(pyobj! { "city" => "b", "x" => 9i64 }));
    assert_eq!(row_changes(&old, &merged, &owned).changed_elsewhere, 1);
}

#[test]
fn a_rewrite_keeps_the_figures_other_passes_recorded() {
    // The Forks run of 2026-12-22 rebuilt the block from the rows alone and
    // erased `street_limits` and the brief 13 audit counts with it.
    let rows = Object::new();
    let mut stored = approach_coverage(&rows).as_object().cloned().unwrap();
    stored.insert("exit_chains_left_out_no_trip_takes", 18i64.into());
    stored.insert(
        "street_limits",
        Value::Object(pyobj! { "chains_reannotated" => 9313i64 }),
    );
    // A figure the rows do produce is recounted, never carried.
    stored.insert("turn_level", 99i64.into());
    let written = coverage_keeping_other_passes(&rows, Some(&Value::Object(stored)));
    let written = written.as_object().unwrap();
    assert_eq!(
        written
            .get("exit_chains_left_out_no_trip_takes")
            .and_then(Value::as_i64),
        Some(18)
    );
    assert!(written.contains_key("street_limits"));
    assert_eq!(written.get("turn_level").and_then(Value::as_i64), Some(0));
}
