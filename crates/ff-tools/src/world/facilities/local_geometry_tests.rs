//! Tests for `local-geometry`: the facility row and the merge.

use super::common::{merge_rows, Target};
use super::local_geometry::{
    build_rows, facility_geometry, geometry_coverage, merge_geometry, OWNED_PREFIX,
    ROUTING_DECISION,
};
use crate::pyjson::{Object, Value};
use crate::pyobj;

fn target() -> Target {
    Target {
        facility_id: "fixture-on-ca:dry_warehouse:fixture".into(),
        city: "fixture_on_ca".into(),
        state: "Ontario".into(),
        country: "CA".into(),
        name: "Fixture Warehouse".into(),
        facility_type: "dry_warehouse".into(),
        lat: 43.0,
        lon: -80.0,
        city_lat: 43.1,
        city_lon: -80.0,
        estimated: true,
        source_note: "A note.".into(),
    }
}

fn b_row(road: &str, miles: f64) -> Value {
    Value::Object(pyobj! { "road" => road, "approach_miles" => miles })
}

fn get<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or_else(|| panic!("no {k}"))
}

fn approaches_for(t: &Target, road: &str, miles: f64) -> Object {
    let mut a = Object::new();
    a.insert(
        format!("{OWNED_PREFIX}{}", t.facility_id),
        b_row(road, miles),
    );
    a
}

#[test]
fn facility_row_is_a_transform_of_b() {
    let row = facility_geometry(&b_row("King Street", 0.1), &target());
    assert_eq!(get(&row, "turn_level"), &Value::Bool(false));
    assert_eq!(
        get(&row, "source_type").as_str(),
        Some("nearest_road_context")
    );
    assert_eq!(get(&row, "target_type").as_str(), Some("facility"));
    assert_eq!(get(&row, "role").as_str(), Some("dry_warehouse"));
    assert_eq!(get(&row, "source_note").as_str(), Some("A note."));
    assert_eq!(
        get(&row, "fallback_reason").as_str(),
        Some(
            "Facility target uses representative freight-market coordinates, so turn-level \
             gate, yard, or dock routing is not claimed yet."
        )
    );
    assert_eq!(
        get(&row, "final_hint").as_str(),
        Some("Final driveway, yard, gate, or dock path is not source-backed yet.")
    );
    let segs = get(&row, "segments").as_array().expect("array");
    assert_eq!(segs.len(), 1);
    let s = &segs[0];
    assert_eq!(get(s, "road").as_str(), Some("King Street"));
    assert_eq!(get(s, "miles").as_f64(), Some(0.4));
    assert_eq!(get(&row, "total_miles").as_f64(), Some(0.1));
    assert_eq!(
        get(s, "cue").as_str(),
        Some("Use King Street for the local approach.")
    );
    assert_eq!(get(s, "speed_mph").as_f64(), Some(25.0));
    assert_eq!(get(s, "turn_deg").as_f64(), Some(0.0));

    let far = facility_geometry(&b_row("", 2.345), &target());
    let s = &get(&far, "segments").as_array().expect("array")[0];
    assert_eq!(get(s, "road").as_str(), Some("local approach road"));
    assert_eq!(
        get(s, "cue").as_str(),
        Some("Use the local approach road for the local approach.")
    );
    assert_eq!(get(&far, "total_miles").as_f64(), Some(2.35));
    assert_eq!(get(s, "miles").as_f64(), Some(2.35));
}

#[test]
fn missing_b_row_is_skipped_with_warning() {
    let t = target();
    let (rows, missing) = build_rows(std::slice::from_ref(&t), &Object::new());
    assert!(rows.is_empty());
    assert_eq!(missing, vec![format!("{OWNED_PREFIX}{}", t.facility_id)]);
    let (rows, missing) = build_rows(std::slice::from_ref(&t), &approaches_for(&t, "A St", 2.1));
    assert_eq!(rows.len(), 1);
    assert!(missing.is_empty());
}

#[test]
fn foreign_rows_survive_the_merge_and_coverage_counts_all() {
    let svc = Value::Object(pyobj! {
        "city" => "albany_ny_us", "target_type" => "city_service",
        "turn_level" => true, "fallback" => false, "estimated" => false,
        "segments" => Value::Array(vec![Value::Object(pyobj! {
            "cue" => "Turn left onto X.", "turn_deg" => 0.0f64 })]),
    });
    let mut existing = Object::new();
    existing.insert("city_service:albany", svc.clone());
    let t = target();
    let (fresh, _) = build_rows(std::slice::from_ref(&t), &approaches_for(&t, "A St", 2.1));
    let merged = merge_rows(&existing, fresh, |k, _| k.starts_with(OWNED_PREFIX));
    assert_eq!(merged.get("city_service:albany"), Some(&svc));
    let cov = geometry_coverage(&merged);
    assert_eq!(get(&cov, "targets").as_i64(), Some(2));
    assert_eq!(get(&cov, "turn_level").as_i64(), Some(1));
    assert_eq!(get(&cov, "corners").as_i64(), Some(1));
    assert_eq!(get(&cov, "corners_angle_assumed").as_i64(), Some(1));
    let fac = get(get(&cov, "by_type"), "facility");
    assert_eq!(get(fac, "total").as_i64(), Some(1));
    assert_eq!(get(fac, "estimated").as_i64(), Some(1));
}

#[test]
fn routing_decision_text_survives() {
    // The loader's contract: the generated text still says what the routing
    // was and what it was not.
    assert!(ROUTING_DECISION.contains("OpenRouteService driving-hgv"));
    assert!(ROUTING_DECISION.contains("not ORS-certified HGV routes"));
    let root = crate::util::repo_root();
    let v = crate::pyjson::load_path(&root.join("data").join("local_geometry.json"))
        .expect("local_geometry.json loads");
    let text = get(get(&v, "generated"), "routing_decision")
        .as_str()
        .expect("string");
    assert_eq!(text, ROUTING_DECISION);
}

#[test]
fn skipped_facility_keeps_its_existing_row() {
    let t = target();
    let key = format!("{OWNED_PREFIX}{}", t.facility_id);
    let old = facility_geometry(&b_row("Old Road", 3.0), &t);
    let mut existing = Object::new();
    existing.insert(key.clone(), old.clone());
    let (fresh, missing) = build_rows(std::slice::from_ref(&t), &Object::new());
    let merged = merge_geometry(&existing, fresh, &missing, true, |_| true);
    assert_eq!(merged.get(&key), Some(&old));
}
