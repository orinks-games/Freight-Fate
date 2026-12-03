//! Tests for `facility-endpoints`: matching, the border test and the rows.

use std::collections::HashSet;

use super::common::{Target, EARTH_RADIUS_MI};
use super::endpoints::{assign, candidate_from_tags, city_rows, crosses_border, Candidate};
use super::endpoints_record::{approach_miles, endpoint_coverage};
use crate::pyjson::{Object, Value};

fn tags(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn target(id: &str, kind: &str, lat: f64, lon: f64, city: (f64, f64)) -> Target {
    Target {
        facility_id: id.into(),
        city: "fixture_on_ca".into(),
        state: "Ontario".into(),
        country: "CA".into(),
        name: format!("Fixture {kind}"),
        facility_type: kind.into(),
        lat,
        lon,
        city_lat: city.0,
        city_lon: city.1,
        estimated: false,
        source_note: String::new(),
    }
}

fn cand(name: &str, industrial: &str, lat: f64, lon: f64, id: i64) -> Candidate {
    candidate_from_tags(
        &tags(&[("name", name), ("industrial", industrial)]),
        lat,
        lon,
        &format!("way/{id}"),
    )
    .expect("a candidate")
}

fn get<'a>(row: &'a Object, k: &str) -> &'a Value {
    row.get(k).unwrap_or_else(|| panic!("no {k}"))
}

fn rows_to_object(rows: Vec<(String, Value)>) -> Object {
    let mut o = Object::new();
    for (k, v) in rows {
        o.insert(k, v);
    }
    o
}

#[test]
fn classifies_a_lakefront_warehouse() {
    let c = cand(
        "Lakefront Distribution Warehouse",
        "logistics",
        41.005,
        -86.995,
        10,
    );
    let t = target("fixture:warehouse", "warehouse", 41.0, -87.0, (41.0, -87.0));
    let rows = city_rows(
        &[t],
        vec![c],
        &[],
        10.0,
        "2026-11-29",
        "canada-latest.osm.pbf",
    );
    let o = rows_to_object(rows);
    let Value::Object(row) = o.get("fixture:warehouse").unwrap() else {
        panic!("row")
    };
    assert_eq!(
        get(row, "endpoint_name").as_str(),
        Some("Lakefront Distribution Warehouse")
    );
    assert_eq!(get(row, "source_backed"), &Value::Bool(true));
    assert_eq!(get(row, "fallback"), &Value::Bool(false));
    assert_eq!(
        get(row, "approach_road").as_str(),
        Some("local facility access road")
    );
    assert_eq!(get(row, "endpoint_screen").as_str(), Some("passed"));
    assert_eq!(get(row, "match_kind").as_str(), Some("read"));
    assert_eq!(get(row, "source_ref").as_str(), Some("way/10"));
    let note = get(row, "source_note").as_str().unwrap();
    assert!(note.contains("not claimed by this layer"), "{note}");
    assert!(note.contains("for fixture_on_ca, Ontario"), "{note}");
}

#[test]
fn no_candidate_is_a_labelled_fallback() {
    let t = target("fixture:warehouse", "warehouse", 41.0, -87.0, (41.0, -87.0));
    let rows = city_rows(
        &[t],
        vec![],
        &[],
        6.4,
        "2026-11-29",
        "canada-latest.osm.pbf",
    );
    let Value::Object(row) = &rows[0].1 else {
        panic!("row")
    };
    assert_eq!(get(row, "fallback"), &Value::Bool(true));
    assert_eq!(get(row, "approach_miles"), &Value::Float(0.0));
    assert_eq!(
        get(row, "source_type").as_str(),
        Some("representative_fallback")
    );
    let why = get(row, "fallback_reason").as_str().unwrap();
    assert!(
        why.starts_with(
            "No high-confidence source-backed OSM facility endpoint found within 6.4 miles"
        ),
        "{why}"
    );
    assert!(row.get("endpoint_screen").is_none());
}

#[test]
fn windsor_refuses_a_detroit_candidate() {
    let anchor = (42.3149, -83.0364);
    let detroit = (42.3314, -83.0458);
    let river = [[(42.33, -83.07), (42.30, -82.98)]];
    assert!(crosses_border(anchor, detroit, &river));
    assert!(!crosses_border(anchor, (42.30, -83.03), &river));
    let c = cand(
        "Detroit Riverfront Warehouse",
        "logistics",
        detroit.0,
        detroit.1,
        77,
    );
    let t = target("windsor:warehouse", "warehouse", anchor.0, anchor.1, anchor);
    let rows = city_rows(
        &[t],
        vec![c],
        &river,
        6.4,
        "2026-11-29",
        "canada-latest.osm.pbf",
    );
    let Value::Object(row) = &rows[0].1 else {
        panic!("row")
    };
    assert_eq!(get(row, "fallback"), &Value::Bool(true));
}

#[test]
fn most_constrained_target_picks_first() {
    // A company yard may take any warehouse, a cold store only the cold one.
    let cold = cand("Arctic Cold Storage", "cold_storage", 41.001, -87.0, 1);
    let dry = cand("Plain Logistics Warehouse", "logistics", 41.0005, -87.0, 2);
    let yard = target("a:yard", "company_yard", 41.0, -87.0, (41.0, -87.0));
    let store = target("b:cold", "cold_storage", 41.0, -87.0, (41.0, -87.0));
    let cands = vec![dry, cold];
    let picks = assign(&[yard, store], &cands, &HashSet::new(), 6.4);
    let pick = |id: &str| picks.iter().find(|(k, _)| k == id).unwrap().1;
    let (a, b) = (pick("a:yard"), pick("b:cold"));
    assert!(a.is_some() && b.is_some(), "{picks:?}");
    assert_ne!(a, b);
    assert_eq!(cands[b.unwrap()].name, "Arctic Cold Storage");
}

#[test]
fn a_reserved_object_is_not_assigned() {
    let only = cand("Plain Logistics Warehouse", "logistics", 41.0005, -87.0, 7);
    let one = target("a:one", "warehouse", 41.0, -87.0, (41.0, -87.0));
    let two = target("b:two", "warehouse", 41.0, -87.0, (41.0, -87.0));
    let cands = vec![only];
    let kept: HashSet<String> = ["way/7".to_string()].into();
    let picks = assign(&[one.clone(), two.clone()], &cands, &kept, 6.4);
    assert!(picks.iter().all(|(_, pick)| pick.is_none()), "{picks:?}");
    let picks = assign(&[one, two], &cands, &HashSet::new(), 6.4);
    assert_eq!(picks.iter().filter(|(_, p)| *p == Some(0)).count(), 1);
}

#[test]
fn an_unmatched_line_is_tab_separated() {
    let t = tags(&[
        ("building", "warehouse"),
        ("name", "Entrepôt Tremblay"),
        ("note", "rear\tgate"),
    ]);
    let wanted = ["dry_warehouse".to_string(), "warehouse".to_string()];
    assert_eq!(
        super::endpoints::unmatched_line(
            "Quebec",
            "fixture_qc_ca",
            "way/9",
            "Entrepôt Tremblay",
            &t,
            &wanted
        ),
        "Quebec\tfixture_qc_ca\tway/9\tEntrepôt Tremblay\t\
         building=warehouse;name=Entrepôt Tremblay;note=rear gate\tdry_warehouse;warehouse"
    );
}

#[test]
fn approach_miles_clamps() {
    let mi_per_deg = EARTH_RADIUS_MI.to_radians();
    let at = |mi: f64| approach_miles((41.0, -87.0), (41.0 + mi / mi_per_deg, -87.0));
    assert_eq!(at(0.5), 2.1);
    assert_eq!(at(40.0), 35.0);
    assert_eq!(at(4.0), 5.0);
}

#[test]
fn coverage_adds_up() {
    let a = cand(
        "Lakefront Distribution Warehouse",
        "logistics",
        41.005,
        -86.995,
        10,
    );
    let t1 = target("x:one", "warehouse", 41.0, -87.0, (41.0, -87.0));
    let t2 = target("x:two", "cold_storage", 41.0, -87.0, (41.0, -87.0));
    let rows = rows_to_object(city_rows(
        &[t1, t2],
        vec![a],
        &[],
        6.4,
        "2026-11-29",
        "canada-latest.osm.pbf",
    ));
    let cov = endpoint_coverage(&rows);
    let n = |path: &[&str]| {
        let mut v = &cov;
        for p in path {
            v = v.get(p).unwrap_or_else(|| panic!("no {p}"));
        }
        v.as_i64().unwrap()
    };
    assert_eq!(n(&["facilities"]), 2);
    assert_eq!(n(&["source_backed"]) + n(&["fallback"]), n(&["facilities"]));
    assert_eq!(n(&["source_backed"]), 1);
    assert_eq!(n(&["screen", "not_screened"]), 0);
    assert_eq!(n(&["screen", "passed"]), 1);
    assert_eq!(n(&["by_type", "warehouse", "screen_passed"]), 1);
}

#[test]
fn classify_names_the_best_role() {
    let t = tags(&[("industrial", "logistics")]);
    let (roles, tier, why) = super::endpoints::classify(&t, "Lakefront Distribution Warehouse");
    assert!(roles.contains("warehouse"), "{roles:?}");
    assert!(tier >= 2, "{tier}");
    assert!(!why.is_empty());
    assert_eq!(
        super::endpoints::classify(&tags(&[("highway", "service")]), "Some Road").1,
        0
    );
}
