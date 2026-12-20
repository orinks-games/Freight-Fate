//! Tests for the endpoint re-sweep: what is kept, replaced, refused, filled.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::common::Target;
use super::endpoints::{candidate_from_tags, Candidate};
use super::endpoints_record::{fallback_record, sourced_record};
use super::endpoints_resweep::{resweep_block, resweep_city, CityInput, Summary};
use super::screen::{BORDER_REFUSAL, MATCHER_REFUSAL, STATE_LINE_REFUSAL};
use crate::pyjson::{Object, Value};

type TagList = Vec<(String, String)>;

const CITY: (f64, f64) = (41.0, -87.0);
const ACCESSED: &str = "2026-12-01";
const EXTRACT: &str = "canada-latest.osm.pbf";

fn tags(pairs: &[(&str, &str)]) -> TagList {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn target(id: &str, kind: &str) -> Target {
    Target {
        facility_id: id.into(),
        city: "fixture_on_ca".into(),
        state: "Ontario".into(),
        country: "CA".into(),
        name: format!("Fixture {kind}"),
        facility_type: kind.into(),
        lat: CITY.0,
        lon: CITY.1,
        city_lat: CITY.0,
        city_lon: CITY.1,
        estimated: false,
        source_note: String::new(),
    }
}

fn warehouse_tags(name: &str) -> TagList {
    tags(&[("name", name), ("industrial", "logistics")])
}

fn cand(name: &str, lat: f64, id: i64) -> Candidate {
    candidate_from_tags(&warehouse_tags(name), lat, CITY.1, &format!("way/{id}"))
        .expect("a candidate")
}

/// A sourced row for `target` standing on `cand`, as an earlier run wrote it.
fn kept_row(target: &Target, cand: &Candidate) -> Object {
    sourced_record(target, cand, "2026-11-29", None)
}

struct Fixture {
    targets: Vec<Target>,
    existing: BTreeMap<String, Object>,
    cands: Vec<Candidate>,
    object_tags: HashMap<String, TagList>,
    border: Vec<[(f64, f64); 2]>,
    state_line: Vec<[(f64, f64); 2]>,
    rivals: Vec<(f64, f64)>,
}

impl Fixture {
    fn new(targets: Vec<Target>) -> Self {
        Fixture {
            targets,
            existing: BTreeMap::new(),
            cands: Vec::new(),
            object_tags: HashMap::new(),
            border: Vec::new(),
            state_line: Vec::new(),
            rivals: Vec::new(),
        }
    }

    fn row(mut self, id: &str, row: Object) -> Self {
        self.existing.insert(id.into(), row);
        self
    }

    fn object(mut self, source_ref: &str, tags: TagList) -> Self {
        self.object_tags.insert(source_ref.into(), tags);
        self
    }

    fn run(&self) -> (BTreeMap<String, Object>, Summary) {
        let mut summary = Summary::new();
        let mut by_type = BTreeMap::new();
        let rows = resweep_city(
            &CityInput {
                targets: &self.targets,
                existing: &self.existing,
                cands: &self.cands,
                object_tags: &self.object_tags,
                border: &self.border,
                state_line: &self.state_line,
                rivals: &self.rivals,
                radius_mi: 6.4,
                accessed: ACCESSED,
                extract: EXTRACT,
            },
            &mut summary,
            &mut by_type,
        );
        let rows = rows
            .into_iter()
            .map(|(k, v)| match v {
                Value::Object(o) => (k, o),
                other => panic!("row {k} is {other:?}"),
            })
            .collect();
        (rows, summary)
    }
}

fn text<'a>(row: &'a Object, key: &str) -> &'a str {
    row.get(key)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("no {key}"))
}

fn n(summary: &Summary, label: &str) -> i64 {
    summary.get(label).copied().unwrap_or(0)
}

#[test]
fn a_passing_row_is_kept_and_its_object_reserved() {
    let (one, two) = (target("a:one", "warehouse"), target("b:two", "warehouse"));
    let site = cand("Plain Logistics Warehouse", 41.001, 1);
    let old = kept_row(&one, &site);
    let mut fx = Fixture::new(vec![one, two])
        .row("a:one", old.clone())
        .object("way/1", warehouse_tags("Plain Logistics Warehouse"));
    fx.cands = vec![site];
    let (rows, summary) = fx.run();
    assert_eq!(rows["a:one"], old);
    assert_eq!(rows["b:two"].get("fallback"), Some(&Value::Bool(true)));
    assert_eq!(n(&summary, "kept_passing"), 1);
    assert_eq!(n(&summary, "fallback_unfilled"), 1);
}

#[test]
fn a_kept_row_loses_an_old_refusal() {
    let one = target("a:one", "warehouse");
    let site = cand("Plain Logistics Warehouse", 41.001, 1);
    let old = kept_row(&one, &site);
    let mut refused = old.clone();
    refused.insert("endpoint_screen", Value::from("refused"));
    refused.insert("endpoint_screen_reason", Value::from("An older verdict."));
    let fx = Fixture::new(vec![one])
        .row("a:one", refused)
        .object("way/1", warehouse_tags("Plain Logistics Warehouse"));
    let (rows, _) = fx.run();
    assert_eq!(rows["a:one"], old);
}

#[test]
fn a_failing_row_with_a_candidate_is_replaced() {
    let one = target("a:one", "warehouse");
    let old = kept_row(&one, &cand("Plain Logistics Warehouse", 41.001, 1));
    let mut fx = Fixture::new(vec![one])
        .row("a:one", old)
        .object("way/1", tags(&[("amenity", "post_office")]));
    fx.cands = vec![cand("Harbour Freight Lines", 41.002, 2)];
    let (rows, summary) = fx.run();
    let row = &rows["a:one"];
    assert_eq!(text(row, "source_ref"), "way/2");
    let replaced = row.get("replaced").and_then(Value::as_object).unwrap();
    assert_eq!(text(replaced, "endpoint_name"), "Plain Logistics Warehouse");
    assert_eq!(
        text(replaced, "reason"),
        "The sourced endpoint is a public amenity, not a freight site."
    );
    assert_eq!(text(replaced, "accessed"), ACCESSED);
    assert_eq!(n(&summary, "replaced"), 1);
}

#[test]
fn a_failing_row_with_no_candidate_is_refused_in_place() {
    let one = target("a:one", "warehouse");
    let old = kept_row(&one, &cand("Plain Logistics Warehouse", 41.001, 1));
    let fx = Fixture::new(vec![one])
        .row("a:one", old.clone())
        .object("way/1", tags(&[("amenity", "post_office")]));
    let (rows, summary) = fx.run();
    let mut row = rows["a:one"].clone();
    assert_eq!(text(&row, "endpoint_screen"), "refused");
    assert!(row.remove("endpoint_screen_reason").is_some());
    row.insert("endpoint_screen", Value::from("passed"));
    assert_eq!(row, old, "every other field is the old row's");
    assert_eq!(n(&summary, "refused_unreplaced"), 1);
}

#[test]
fn a_row_whose_object_is_gone_is_refused() {
    let one = target("a:one", "warehouse");
    let old = kept_row(&one, &cand("Plain Logistics Warehouse", 41.001, 1));
    let (rows, _) = Fixture::new(vec![one]).row("a:one", old).run();
    assert_eq!(
        text(&rows["a:one"], "endpoint_screen_reason"),
        "The endpoint's source object is no longer in the local extract."
    );
}

/// A warehouse the screen accepts for a cold store's row, but whose tags
/// state no cold trade for the matcher.
fn cold_row_on_a_dry_warehouse() -> (Target, Object) {
    let cold = target("a:cold", "cold_storage");
    let site = cand("Plain Logistics Warehouse", 41.001, 1);
    let mut row = kept_row(&target("a:cold", "warehouse"), &site);
    row.insert("facility_type", Value::from("cold_storage"));
    (cold, row)
}

#[test]
fn a_row_the_matcher_no_longer_reads_is_refused() {
    let (cold, row) = cold_row_on_a_dry_warehouse();
    let fx = Fixture::new(vec![cold])
        .row("a:cold", row)
        .object("way/1", warehouse_tags("Plain Logistics Warehouse"));
    let (rows, _) = fx.run();
    assert_eq!(
        text(&rows["a:cold"], "endpoint_screen_reason"),
        MATCHER_REFUSAL
    );
}

#[test]
fn a_row_without_match_kind_skips_the_matcher() {
    let (cold, mut row) = cold_row_on_a_dry_warehouse();
    row.remove("match_kind");
    let fx = Fixture::new(vec![cold])
        .row("a:cold", row)
        .object("way/1", warehouse_tags("Plain Logistics Warehouse"));
    let (rows, summary) = fx.run();
    assert_eq!(text(&rows["a:cold"], "endpoint_screen"), "passed");
    assert_eq!(n(&summary, "kept_passing"), 1);
}

#[test]
fn a_row_across_the_border_is_refused() {
    let one = target("a:one", "warehouse");
    let old = kept_row(&one, &cand("Plain Logistics Warehouse", 41.01, 1));
    let mut fx = Fixture::new(vec![one])
        .row("a:one", old)
        .object("way/1", warehouse_tags("Plain Logistics Warehouse"));
    fx.border = vec![[(41.005, -87.1), (41.005, -86.9)]];
    let (rows, _) = fx.run();
    assert_eq!(
        text(&rows["a:one"], "endpoint_screen_reason"),
        BORDER_REFUSAL
    );
}

#[test]
fn a_fallback_row_is_filled() {
    let one = target("a:one", "warehouse");
    let old = fallback_record(&one, "Nothing in reach.");
    let mut fx = Fixture::new(vec![one]).row("a:one", old);
    fx.cands = vec![cand("Harbour Freight Lines", 41.002, 2)];
    let (rows, summary) = fx.run();
    let row = &rows["a:one"];
    assert_eq!(text(row, "source_ref"), "way/2");
    assert!(row.get("replaced").is_none());
    assert_eq!(n(&summary, "filled_fallback"), 1);
}

#[test]
fn an_unfilled_fallback_row_is_unchanged() {
    let one = target("a:one", "warehouse");
    let old = fallback_record(&one, "Nothing in reach on an earlier day.");
    let (rows, summary) = Fixture::new(vec![one]).row("a:one", old.clone()).run();
    assert_eq!(rows["a:one"], old);
    assert_eq!(n(&summary, "fallback_unfilled"), 1);
}

#[test]
fn an_estimated_row_is_untouched() {
    let one = target("a:one", "warehouse");
    let mut old = fallback_record(&one, "Estimated near the city.");
    old.insert("estimated", Value::Bool(true));
    let mut fx = Fixture::new(vec![one]).row("a:one", old.clone());
    fx.cands = vec![cand("Harbour Freight Lines", 41.002, 2)];
    let (rows, summary) = fx.run();
    assert_eq!(rows["a:one"], old);
    assert_eq!(n(&summary, "estimated_untouched"), 1);
}

#[test]
fn a_target_with_no_row_gets_one() {
    let (rows, summary) = Fixture::new(vec![target("a:one", "warehouse")]).run();
    let row = &rows["a:one"];
    assert_eq!(row.get("fallback"), Some(&Value::Bool(true)));
    assert!(text(row, "fallback_reason").contains(EXTRACT));
    assert_eq!(n(&summary, "fallback_unfilled"), 1);
}

#[test]
fn the_resweep_block_unions_provinces() {
    let prior = crate::pyobj! {
        "states" => Value::Array(vec![Value::from("Ontario")]),
    };
    let provinces: BTreeSet<String> = ["Quebec".to_string()].into();
    let summary: Summary = [("kept_passing", 3)].into();
    let block = resweep_block(Some(&prior), &provinces, &summary, 6.4, ACCESSED);
    let names = |v: &Value| -> Vec<String> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|s| s.as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(names(block.get("states").unwrap()), ["Ontario", "Quebec"]);
    let last = block.get("last_batch").and_then(Value::as_object).unwrap();
    assert_eq!(names(last.get("states").unwrap()), ["Quebec"]);
    assert_eq!(last.get("kept_passing").and_then(Value::as_i64), Some(3));
    assert_eq!(text(&block, "accessed"), ACCESSED);
    assert_eq!(block.get("radius_mi").and_then(Value::as_f64), Some(6.4));
    assert_eq!(
        text(&block, "matcher"),
        "matcher::match_roles gated by screen::screen_endpoint"
    );
}

/// A kept row 0.7 miles north of its city, with a line between them.
fn row_over_the_line() -> Fixture {
    let one = target("a:one", "warehouse");
    let old = kept_row(&one, &cand("Plain Logistics Warehouse", 41.01, 1));
    let mut fx = Fixture::new(vec![one])
        .row("a:one", old)
        .object("way/1", warehouse_tags("Plain Logistics Warehouse"));
    fx.state_line = vec![[(41.005, -87.1), (41.005, -86.9)]];
    fx
}

#[test]
fn a_row_at_another_citys_site_over_the_state_line_is_refused() {
    // Gatineau's ramp at Ottawa's CN Walkley Yard, driven 2026-12-01.
    let mut fx = row_over_the_line();
    fx.rivals = vec![(41.012, -87.0)];
    let (rows, _) = fx.run();
    assert_eq!(
        text(&rows["a:one"], "endpoint_screen_reason"),
        STATE_LINE_REFUSAL
    );
}

#[test]
fn a_row_over_the_state_line_but_nearest_its_own_city_is_kept() {
    // Lloydminster: the line runs through town and no other city is nearer.
    let mut fx = row_over_the_line();
    fx.rivals = vec![(41.5, -87.0)];
    let (rows, summary) = fx.run();
    assert_eq!(text(&rows["a:one"], "endpoint_screen"), "passed");
    assert_eq!(n(&summary, "kept_passing"), 1);
}

#[test]
fn a_row_nearer_another_city_on_its_own_side_of_the_line_is_kept() {
    // Sarnia: nearer Port Huron's centre, but no state line between.
    let one = target("a:one", "warehouse");
    let old = kept_row(&one, &cand("Plain Logistics Warehouse", 41.01, 1));
    let mut fx = Fixture::new(vec![one])
        .row("a:one", old)
        .object("way/1", warehouse_tags("Plain Logistics Warehouse"));
    fx.rivals = vec![(41.012, -87.0)];
    let (rows, _) = fx.run();
    assert_eq!(text(&rows["a:one"], "endpoint_screen"), "passed");
}
