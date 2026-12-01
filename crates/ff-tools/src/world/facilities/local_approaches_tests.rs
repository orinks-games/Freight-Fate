//! Tests for `local-approaches`: the road label, the snap and the rows.

use super::clip::{Clip, ClipWay};
use super::common::{merge_rows, Target};
use super::local_approaches::{
    approach_record, local_coverage, road_label_b, snap_target, OWNED_PREFIX,
};
use crate::pyjson::{Object, Value};

fn tags(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn target(estimated: bool) -> Target {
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
        estimated,
        source_note: "A note.".into(),
    }
}

type Way<'a> = (&'a [(&'a str, &'a str)], &'a [(f64, f64)]);

/// One way per entry: its tags and its nodes, as (lat, lon).
fn clip(ways: &[Way]) -> Clip {
    let mut c = Clip::default();
    let mut next = 1i64;
    for (i, (t, pts)) in ways.iter().enumerate() {
        let mut refs = Vec::new();
        for p in pts.iter() {
            c.nodes.insert(next, *p);
            refs.push(next);
            next += 1;
        }
        c.ways.push(ClipWay {
            id: i as i64 + 1,
            tags: tags(t),
            refs,
            gaps: vec![],
        });
    }
    c
}

fn get<'a>(row: &'a Value, k: &str) -> &'a Value {
    row.get(k).unwrap_or_else(|| panic!("no {k}"))
}

#[test]
fn estimated_target_never_reads_osm() {
    let t = target(true);
    // A named street right on the pin must not be used.
    let c = clip(&[(
        &[("highway", "residential"), ("name", "Real Street")],
        &[(43.0, -80.0)],
    )]);
    let snap = snap_target(&t, &c);
    let row = approach_record(&t, Some(&snap));
    assert_eq!(get(&row, "road").as_str(), Some("a service road"));
    assert_eq!(
        get(&row, "source_type").as_str(),
        Some("representative_target_generated_context")
    );
    assert_eq!(get(&row, "estimated"), &Value::Bool(true));
    assert_eq!(get(&row, "fallback"), &Value::Bool(true));
    let straight = super::common::haversine_mi(43.1, -80.0, 43.0, -80.0);
    let want = ff_core::pyfmt::round_py_n((straight * 1.25 + 0.5).clamp(2.1, 35.0), 1);
    assert_eq!(get(&row, "approach_miles").as_f64(), Some(want));
    assert_eq!(get(&row, "distance_to_road_mi").as_f64(), Some(0.0));
}

#[test]
fn snap_prefers_named_street_over_service() {
    let t = target(false);
    let c = clip(&[
        (
            &[("highway", "service"), ("name", "Depot Lane")],
            &[(43.0, -80.0)],
        ),
        (
            &[("highway", "residential"), ("name", "Main Street")],
            &[(43.004, -80.0)],
        ),
        (&[("highway", "service")], &[(43.0, -80.0001)]),
    ]);
    let row = approach_record(&t, Some(&snap_target(&t, &c)));
    assert_eq!(get(&row, "road").as_str(), Some("Main Street"));
    assert_eq!(get(&row, "source_type").as_str(), Some("osm_nearest_road"));
    assert_eq!(get(&row, "fallback"), &Value::Bool(false));
    assert_eq!(get(&row, "estimated"), &Value::Bool(false));
    // Without a named street the named service way wins over the unnamed one.
    let c = clip(&[
        (
            &[("highway", "service"), ("name", "Depot Lane")],
            &[(43.003, -80.0)],
        ),
        (&[("highway", "service")], &[(43.0, -80.0)]),
    ]);
    let row = approach_record(&t, Some(&snap_target(&t, &c)));
    assert_eq!(get(&row, "road").as_str(), Some("Depot Lane"));
    // Only an unnamed way: a service road, still a sourced row.
    let c = clip(&[(&[("highway", "service")], &[(43.0, -80.0)])]);
    let row = approach_record(&t, Some(&snap_target(&t, &c)));
    assert_eq!(get(&row, "road").as_str(), Some("a service road"));
    assert_eq!(get(&row, "fallback"), &Value::Bool(false));
}

#[test]
fn name_and_ref_written_even_when_equal() {
    let l = road_label_b(&tags(&[
        ("highway", "primary"),
        ("name", "Highway 7"),
        ("ref", "Highway 7"),
    ]));
    assert_eq!(l.as_deref(), Some("Highway 7 (Highway 7)"));
    // Motorway is allowed here, a link is not.
    assert_eq!(
        road_label_b(&tags(&[("highway", "motorway"), ("ref", "401")])).as_deref(),
        Some("401")
    );
    assert_eq!(road_label_b(&tags(&[("highway", "primary_link")])), None);
    assert_eq!(
        road_label_b(&tags(&[
            ("highway", "service"),
            ("service", "Drive-Through")
        ])),
        None
    );
    assert_eq!(
        road_label_b(&tags(&[("highway", "residential"), ("access", "private")])),
        None
    );
    assert_eq!(
        road_label_b(&tags(&[("highway", "residential")])).as_deref(),
        Some("a side street")
    );
    assert_eq!(
        road_label_b(&tags(&[("highway", "living_street")])).as_deref(),
        Some("a service road")
    );
}

#[test]
fn beyond_1_25_mi_is_fallback_context() {
    let t = target(false);
    // 0.03 degrees of latitude is about 2.07 miles.
    let c = clip(&[(
        &[("highway", "residential"), ("name", "Far Street")],
        &[(43.03, -80.0)],
    )]);
    let row = approach_record(&t, Some(&snap_target(&t, &c)));
    assert_eq!(get(&row, "road").as_str(), Some("a service road"));
    assert_eq!(get(&row, "source_type").as_str(), Some("fallback_context"));
    assert_eq!(get(&row, "fallback"), &Value::Bool(true));
    assert_eq!(get(&row, "estimated"), &Value::Bool(true));
    assert_eq!(
        get(&row, "fallback_reason").as_str(),
        Some("No named public OSM road found within 1.25 miles of the target coordinate.")
    );
    assert_eq!(get(&row, "distance_to_road_mi").as_f64(), Some(0.0));
}

#[test]
fn city_service_rows_untouched() {
    let mut keep = Object::new();
    keep.insert("city", Value::from("fixture_on_ca"));
    keep.insert("target_type", Value::from("city_service"));
    let mut old = Object::new();
    old.insert("city", Value::from("fixture_on_ca"));
    old.insert("target_type", Value::from("facility"));
    let mut existing = Object::new();
    existing.insert(
        "city_service:fixture_on_ca:garage",
        Value::Object(keep.clone()),
    );
    existing.insert("facility:fixture-on-ca:a:old", Value::Object(old));
    let t = target(true);
    let fresh = vec![(
        format!("{OWNED_PREFIX}{}", t.facility_id),
        approach_record(&t, None),
    )];
    let merged = merge_rows(&existing, fresh, |k, _| k.starts_with(OWNED_PREFIX));
    assert_eq!(
        merged.get("city_service:fixture_on_ca:garage"),
        Some(&Value::Object(keep))
    );
    assert!(!merged.contains_key("facility:fixture-on-ca:a:old"));
    assert!(merged.contains_key("facility:fixture-on-ca:dry_warehouse:fixture"));
}

#[test]
fn coverage_counts_by_type() {
    let t = target(true);
    let mut all = Object::new();
    all.insert("facility:a", approach_record(&t, None));
    let cov = local_coverage(&all);
    assert_eq!(cov.get("approaches").and_then(Value::as_i64), Some(1));
    assert_eq!(cov.get("fallback").and_then(Value::as_i64), Some(1));
    assert_eq!(cov.get("osm_road").and_then(Value::as_i64), Some(0));
    let ft = cov.get("by_type").and_then(|b| b.get("facility")).unwrap();
    assert_eq!(ft.get("estimated").and_then(Value::as_i64), Some(1));
}
