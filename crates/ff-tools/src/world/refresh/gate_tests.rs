//! The gate's rules on hand-made legs, and a whole compare over two small
//! trees on disk.

use serde_json::{json, Value};

use super::gate::{self, Pin, Status};
use super::layers::LEDGERS;
use super::resolution::{FlagState, Resolution};
use super::rules::{self, Flag};
use super::tree::Tree;

const OSM: &str = "OpenStreetMap maxspeed tags on the corridor highway ways";

fn posting(at: f64, mph: f64, hgv: bool) -> Value {
    json!({"at_mi": at, "mph": mph, "source": OSM, "hgv": hgv})
}

fn leg(highway: &str, miles: f64, limits: Vec<Value>) -> Value {
    json!({
        "from": "a_oh_us", "to": "b_oh_us", "miles": miles, "highway": highway,
        "corridor": {
            "speed_limits": limits,
            "state_miles": [{"state": "Ohio", "miles": miles}],
        }
    })
}

fn rule_hits(flags: &[Flag], name: &str) -> Vec<(f64, f64, String)> {
    flags
        .iter()
        .filter(|f| f.rule.name == name)
        .map(|f| (f.from_mi, f.to_mi, f.reading.clone()))
        .collect()
}

#[test]
fn a_new_long_low_posting_on_open_road_is_flagged() {
    let base = leg("US-23", 60.0, vec![posting(0.0, 65.0, false)]);
    let new = leg(
        "US-23",
        60.0,
        vec![
            posting(0.0, 65.0, false),
            posting(20.0, 35.0, false),
            posting(27.0, 65.0, false),
        ],
    );
    let mut flags = Vec::new();
    rules::speed_limits(Some(&base), &new, &mut flags);
    assert_eq!(
        rule_hits(&flags, "long-low-posting"),
        [(20.0, 27.0, "35 mph".to_string())]
    );
    // The same drop, judged against itself: nothing new, nothing flagged.
    let mut again = Vec::new();
    rules::speed_limits(Some(&new), &new, &mut again);
    assert!(rule_hits(&again, "long-low-posting").is_empty());
}

#[test]
fn a_short_or_town_end_low_posting_is_not_a_long_low_one() {
    let base = leg("US-23", 60.0, vec![posting(0.0, 65.0, false)]);
    // 4 miles of open road, and 8 miles inside the first ten.
    let new = leg(
        "US-23",
        60.0,
        vec![
            posting(0.0, 35.0, false),
            posting(8.0, 65.0, false),
            posting(30.0, 40.0, false),
            posting(34.0, 65.0, false),
        ],
    );
    let mut flags = Vec::new();
    rules::speed_limits(Some(&base), &new, &mut flags);
    assert!(rule_hits(&flags, "long-low-posting").is_empty());
    // The 25 mph drop is reported, not blocking.
    let drops = rule_hits(&flags, "drop-10-mph");
    assert_eq!(drops, [(30.0, 34.0, "40 mph".to_string())]);
    const { assert!(!rules::DROP_10.blocking) };
}

#[test]
fn an_agency_reading_is_not_a_suspect() {
    let agency = json!({"at_mi": 20.0, "mph": 35, "hgv": false,
        "source": "Agency read: Ohio DOT speed zones, read 2026-12-09"});
    let base = leg("US-23", 60.0, vec![posting(0.0, 65.0, false)]);
    let new = leg(
        "US-23",
        60.0,
        vec![
            posting(0.0, 65.0, false),
            agency,
            posting(30.0, 65.0, false),
        ],
    );
    let mut flags = Vec::new();
    rules::speed_limits(Some(&base), &new, &mut flags);
    assert!(rule_hits(&flags, "long-low-posting").is_empty());
}

#[test]
fn a_rising_limit_is_flagged_once_per_stretch() {
    let base = leg(
        "I-35",
        60.0,
        vec![posting(0.0, 70.0, false), posting(40.0, 65.0, false)],
    );
    let new = leg(
        "I-35",
        60.0,
        vec![
            // 70 to 75 for 20 miles, then 65 to 75 straight after it: one
            // stretch, both changes listed.
            posting(0.0, 70.0, false),
            posting(20.0, 75.0, false),
            posting(50.0, 65.0, false),
            // A 5 mph rise over half a mile is not flagged...
            posting(52.0, 70.0, false),
            posting(52.5, 65.0, false),
            // ...but a 10 mph rise over a third of a mile is.
            posting(55.0, 75.0, false),
            posting(55.4, 65.0, false),
        ],
    );
    let mut flags = Vec::new();
    rules::speed_limits(Some(&base), &new, &mut flags);
    let hits: Vec<(f64, f64, String, String)> = flags
        .iter()
        .filter(|f| f.rule.name == "limit-raised")
        .map(|f| (f.from_mi, f.to_mi, f.reading.clone(), f.was.clone()))
        .collect();
    assert_eq!(
        hits,
        [
            (
                20.0,
                50.0,
                "75 mph".to_string(),
                "70 mph, 65 mph".to_string()
            ),
            (55.0, 55.4, "75 mph".to_string(), "65 mph".to_string()),
        ]
    );
    const { assert!(rules::LIMIT_RAISED.blocking) };
}

#[test]
fn an_interstate_under_45_and_a_lost_truck_limit_are_flagged() {
    let base = leg("I-75", 60.0, vec![posting(0.0, 65.0, true)]);
    let new = leg(
        "I-75",
        60.0,
        vec![
            posting(0.0, 70.0, false),
            posting(30.0, 40.0, false),
            posting(31.0, 90.0, false),
        ],
    );
    let mut flags = Vec::new();
    rules::speed_limits(Some(&base), &new, &mut flags);
    assert_eq!(
        rule_hits(&flags, "interstate-under-45"),
        [(30.0, 31.0, "40 mph".to_string())]
    );
    assert_eq!(
        rule_hits(&flags, "truck-limit-lost").len(),
        3,
        "70, 40, 90 for cars"
    );
}

#[test]
fn a_new_one_lane_interstate_piece_and_a_two_lane_drop_are_flagged() {
    let piece = |a: f64, b: f64, lanes: i64| json!({"start_mi": a, "end_mi": b, "lanes": lanes, "oneway": true});
    let mut base = leg("I-90", 30.0, vec![]);
    base["corridor"]["lane_segments"] = json!([piece(0.0, 30.0, 3)]);
    let mut new = base.clone();
    new["corridor"]["lane_segments"] = json!([
        piece(0.0, 10.0, 3),
        piece(10.0, 10.5, 1),
        piece(10.5, 30.0, 3)
    ]);
    let mut flags = Vec::new();
    rules::lanes(Some(&base), &new, &mut flags);
    assert_eq!(
        rule_hits(&flags, "one-lane-interstate"),
        [(10.0, 10.5, "1 lane".to_string())]
    );
    assert_eq!(rule_hits(&flags, "lane-drop-2").len(), 1);
}

/// Oconee Street, Athens (athens_ga_us:chattanooga_tn_us, mile 1.2): three
/// lanes, two in the leg's direction and one back. The game plays two
/// driving the leg and one driven back, so the gate reads the same.
#[test]
fn an_uneven_split_is_read_the_way_the_game_plays_each_direction() {
    let mut base = leg("I-20", 3.0, vec![]);
    base["corridor"]["lane_segments"] = json!([{"start_mi": 1.0, "end_mi": 1.5, "lanes": 4}]);
    let mut new = base.clone();
    new["corridor"]["lane_segments"] = json!([{
        "start_mi": 1.0, "end_mi": 1.5, "lanes": 3,
        "lanes_forward": 2, "lanes_backward": 1, "lanes_sides": "leg"
    }]);
    let mut flags = Vec::new();
    rules::lanes(Some(&base), &new, &mut flags);
    assert_eq!(
        rule_hits(&flags, "one-lane-interstate"),
        [(1.0, 1.5, "1 lane, driven back".to_string())]
    );
    // A split the game cannot place (it does not add up) plays the smaller
    // side both ways, and is judged once.
    new["corridor"]["lane_segments"] = json!([{
        "start_mi": 1.0, "end_mi": 1.5, "lanes": 4,
        "lanes_forward": 2, "lanes_backward": 1, "lanes_sides": "leg"
    }]);
    let mut flags = Vec::new();
    rules::lanes(Some(&base), &new, &mut flags);
    assert_eq!(
        rule_hits(&flags, "one-lane-interstate"),
        [(1.0, 1.5, "1 lane".to_string())]
    );
}

#[test]
fn a_new_low_bridge_on_an_interstate_is_flagged_and_a_legal_one_is_not() {
    let mut base = leg("I-80", 30.0, vec![]);
    base["corridor"]["restrictions"] =
        json!([{"at_mi": 5.0, "kind": "low_clearance", "feet": 12.0}]);
    let mut new = base.clone();
    new["corridor"]["restrictions"] = json!([
        {"at_mi": 5.0, "kind": "low_clearance", "feet": 12.0},
        {"at_mi": 9.0, "kind": "low_clearance", "feet": 13.0},
        {"at_mi": 12.0, "kind": "low_clearance", "feet": 14.5},
        {"at_mi": 15.0, "kind": "weight_limit", "tons": 20.0},
    ]);
    let mut flags = Vec::new();
    rules::restrictions(Some(&base), &new, &mut flags);
    let hits = rule_hits(&flags, "restriction-on-national-network");
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].2, "low clearance 13 ft");
    // Off the Interstate system the rule does not apply.
    new["highway"] = json!("OH-2");
    let mut none = Vec::new();
    rules::restrictions(Some(&base), &new, &mut none);
    assert!(none.is_empty());
}

#[test]
fn a_lost_exit_a_renamed_sign_a_lost_stop_and_an_unsayable_name_are_flagged() {
    let mut base = leg("I-71", 50.0, vec![]);
    base["corridor"]["interchanges"] = json!([
        {"at_mi": 5.0, "exit_ref": "12", "name": "", "destinations": ["Lebanon"], "via": "OH 48"},
        {"at_mi": 9.0, "exit_ref": "16", "name": "", "destinations": ["Mason"], "via": ""},
    ]);
    base["corridor"]["landmarks"] =
        json!([{"at_mi": 20.0, "category": "river", "name": "Little Miami River"}]);
    base["stops"] = json!([{"at_mi": 30.0, "name": "Pilot Travel Center Lebanon"}]);
    let mut new = base.clone();
    new["corridor"]["interchanges"] = json!([
        {"at_mi": 5.4, "exit_ref": "12", "name": "", "destinations": ["Lebanon", "Morrow"], "via": "OH 48"},
    ]);
    new["corridor"]["landmarks"] = json!([
        {"at_mi": 20.1, "category": "river", "name": "Little Miami"},
        {"at_mi": 25.0, "category": "park", "name": "Parc \u{6771}"},
    ]);
    new["stops"] = json!([]);
    let mut flags = Vec::new();
    rules::exits_stops_names(Some(&base), &new, &mut flags);
    assert_eq!(rule_hits(&flags, "exit-gone").len(), 1);
    assert_eq!(
        rule_hits(&flags, "name-changed").len(),
        2,
        "exit 12 and the river"
    );
    assert_eq!(rule_hits(&flags, "stop-gone").len(), 1);
    assert_eq!(rule_hits(&flags, "name-unsayable").len(), 1);
}

#[test]
fn a_sign_that_says_the_same_words_is_respelled_not_changed() {
    let exit = |dest: Value, via: &str| json!({"at_mi": 5.0, "exit_ref": "12", "name": "", "destinations": dest, "via": via});
    let cases = [
        // Capitals, punctuation, St. for Saint, a duplicate dropped: same words.
        (
            exit(json!(["DOWNTOWN"]), "OH 48"),
            exit(json!(["Downtown"]), "OH 48"),
            "name-respelled",
        ),
        (
            exit(json!(["St. Joseph"]), ""),
            exit(json!(["Saint Joseph"]), ""),
            "name-respelled",
        ),
        (
            exit(json!(["Medicine Hat", "Medicine-Hat"]), "1 West"),
            exit(json!(["Medicine Hat"]), "1 West"),
            "name-respelled",
        ),
        (
            exit(json!(["Lebanon"]), "US 377;OK 99"),
            exit(json!(["Lebanon"]), "US 377; OK 99"),
            "name-respelled",
        ),
        (
            exit(json!(["Hightstown", "Freehold", "Highstown"]), "NJ 33"),
            exit(json!(["Hightstown", "Freehold"]), "NJ 33"),
            "name-respelled",
        ),
        // A new place, a lost place, or a new road: the words changed.
        (
            exit(
                json!(["New Haven", "New York City", "Hartford"]),
                "I 91 South",
            ),
            exit(json!(["New Haven", "New York City"]), "I 91 South"),
            "name-changed",
        ),
        (
            exit(json!(["Lebanon"]), "OH 48"),
            exit(json!(["Lebanon", "Morrow"]), "OH 48"),
            "name-changed",
        ),
        (
            exit(json!(["Lebanon", "Morrow"]), "OH 48"),
            exit(json!(["Lebanon"]), "OH 48"),
            "name-changed",
        ),
        (
            exit(json!(["Medicine Hat"]), "201"),
            exit(json!(["Medicine Hat"]), "Stoney Trail NW"),
            "name-changed",
        ),
    ];
    for (old, new, want) in cases {
        let mut base = leg("I-71", 50.0, vec![]);
        base["corridor"]["interchanges"] = json!([old.clone()]);
        let mut now = base.clone();
        now["corridor"]["interchanges"] = json!([new.clone()]);
        let mut flags = Vec::new();
        rules::exits_stops_names(Some(&base), &now, &mut flags);
        let names: Vec<&str> = flags.iter().map(|f| f.rule.name).collect();
        assert_eq!(names, [want], "{old} to {new}");
    }
    const { assert!(!rules::NAME_RESPELLED.blocking) };
    // A landmark spelled differently in the same words is respelled too.
    let mut base = leg("I-71", 50.0, vec![]);
    base["corridor"]["landmarks"] =
        json!([{"at_mi": 20.0, "category": "park", "name": "St. Francis State Park"}]);
    let mut now = base.clone();
    now["corridor"]["landmarks"] =
        json!([{"at_mi": 20.0, "category": "park", "name": "Saint Francis State Park"}]);
    let mut flags = Vec::new();
    rules::exits_stops_names(Some(&base), &now, &mut flags);
    assert_eq!(rule_hits(&flags, "name-respelled").len(), 1);
}

fn flag(rule: &'static rules::Rule, from: f64, to: f64, reading: &str) -> Flag {
    Flag {
        rule,
        leg: "a_oh_us:b_oh_us".into(),
        from_mi: from,
        to_mi: to,
        reading: reading.into(),
        was: "65 mph".into(),
        exit: None,
        first_directed: false,
    }
}

/// A pin of the named ledger, with its row's `covers`.
fn pin(ledger: &'static str, from_mi: f64, to_mi: f64, exit_ref: Option<&str>) -> Pin {
    let row = LEDGERS.iter().find(|l| l.file == ledger).unwrap();
    Pin {
        ledger: row.file,
        covers: row.covers,
        leg: "a_oh_us:b_oh_us".into(),
        from_mi,
        to_mi,
        exit_ref: exit_ref.map(str::to_string),
    }
}

fn exit_flag(rule: &'static rules::Rule, at: f64, exit: &str) -> Flag {
    Flag {
        exit: Some(exit.into()),
        first_directed: false,
        ..flag(rule, at, at, &format!("exit {exit}: | Lebanon | OH 48"))
    }
}

/// Each ledger row against a flag of every kind: which flags its pin
/// excuses. A whole-leg pin (no miles) is the hard case.
#[test]
fn each_ledger_pins_only_the_flags_of_its_own_layer() {
    let whole = (f64::NEG_INFINITY, f64::INFINITY);
    let speed = flag(&rules::LONG_LOW, 20.0, 27.0, "35 mph");
    let lanes = flag(&rules::ONE_LANE_INTERSTATE, 21.0, 21.5, "1 lane");
    let low_bridge = flag(&rules::RESTRICTION_ON_NN, 22.0, 22.0, "low clearance 13 ft");
    let sign = exit_flag(&rules::NAME_CHANGED, 23.0, "12");
    let other_sign = exit_flag(&rules::NAME_CHANGED, 23.0, "14");
    let gone = exit_flag(&rules::EXIT_GONE, 23.0, "12");
    let river = flag(&rules::NAME_CHANGED, 24.0, 24.0, "river: Little Miami");
    let all = [
        &speed,
        &lanes,
        &low_bridge,
        &sign,
        &other_sign,
        &gone,
        &river,
    ];
    let rows: [(Pin, &[&Flag]); 7] = [
        (
            pin("exits_kept.jsonl", whole.0, whole.1, Some("12")),
            &[&sign, &gone],
        ),
        (pin("speed_limits.jsonl", 0.0, 60.0, None), &[&speed]),
        (
            pin("restrictions.jsonl", 21.75, 22.25, None),
            &[&low_bridge],
        ),
        (
            pin("exit_signs.jsonl", whole.0, whole.1, Some("12")),
            &[&sign],
        ),
        (
            pin("landmark_names.jsonl", whole.0, whole.1, None),
            &[&river],
        ),
        (
            pin("villages_across_water.jsonl", whole.0, whole.1, None),
            &[&river],
        ),
        (pin("structures.jsonl", whole.0, whole.1, None), &[]),
    ];
    for (p, pinned) in &rows {
        for f in all {
            let want = pinned.iter().any(|g| std::ptr::eq(*g, f));
            assert_eq!(
                p.covers(f),
                want,
                "{} on {} {:?}",
                p.ledger,
                f.rule.name,
                f.exit
            );
        }
    }
    assert_eq!(rows.len(), LEDGERS.len(), "a row for every ledger");
}

/// The two wrong pins the 2026-12-14 dry run showed: an exit sign change
/// "pinned by villages_across_water.jsonl" and a vanished exit "pinned by
/// restrictions.jsonl", both from records on the same leg.
#[test]
fn a_village_or_a_restriction_does_not_pin_an_exit() {
    let pins = [
        pin(
            "villages_across_water.jsonl",
            f64::NEG_INFINITY,
            f64::INFINITY,
            None,
        ),
        pin("restrictions.jsonl", 22.75, 23.25, None),
    ];
    let sign = exit_flag(&rules::NAME_CHANGED, 23.0, "12");
    let gone = exit_flag(&rules::EXIT_GONE, 23.0, "12");
    for f in [&sign, &gone] {
        assert_eq!(
            gate::status(f, &pins, &[]),
            Status::State(FlagState::Open),
            "{}",
            f.rule.name
        );
    }
}

#[test]
fn a_pin_covers_a_flag_inside_its_span_only() {
    let pins = [pin("speed_limits.jsonl", 20.0, 27.0, None)];
    let inside = flag(&rules::LONG_LOW, 20.0, 27.0, "35 mph");
    assert_eq!(
        gate::status(&inside, &pins, &[]),
        Status::Pinned("speed_limits.jsonl")
    );
    let wider = flag(&rules::LONG_LOW, 15.0, 27.0, "35 mph");
    assert_eq!(
        gate::status(&wider, &pins, &[]),
        Status::State(FlagState::Open)
    );
    // A pin never excuses its own loss.
    let lost = flag(&rules::AGENCY_DIFFERS, 21.0, 22.0, "55 mph");
    assert_eq!(
        gate::status(&lost, &pins, &[]),
        Status::State(FlagState::Open)
    );
}

#[test]
fn a_rejected_reading_found_again_fails_and_a_new_one_flags() {
    let res = Resolution {
        rule: "long-low-posting".into(),
        leg: "a_oh_us:b_oh_us".into(),
        from_mi: 20.0,
        to_mi: 27.0,
        reading: "35 mph".into(),
        state: FlagState::Rejected,
        raw: Default::default(),
    };
    // Found again, the rejected reading is still in the map: it fails,
    // and the report names the ledger that can hold the old value.
    let same = flag(&rules::LONG_LOW, 20.2, 27.1, "35 mph");
    let status = gate::status(&same, &[], std::slice::from_ref(&res));
    assert_eq!(
        status,
        Status::StillShips(FlagState::Rejected, Some("speed_limits.jsonl"))
    );
    assert!(status
        .word()
        .contains("pin the old value in speed_limits.jsonl"));
    // Kept with no source on a layer no ledger holds (lanes): it fails, and
    // says no ledger can keep the old value yet.
    let lane_res = Resolution {
        rule: "one-lane-interstate".into(),
        reading: "1 lane".into(),
        state: FlagState::KeptNoSource,
        ..res.clone()
    };
    let lane = flag(&rules::ONE_LANE_INTERSTATE, 21.0, 21.5, "1 lane");
    let status = gate::status(&lane, &[], std::slice::from_ref(&lane_res));
    assert_eq!(status, Status::StillShips(FlagState::KeptNoSource, None));
    assert!(status.word().contains("no corrections ledger"));
    // A confirmed reading ships as read and passes.
    let confirmed = Resolution {
        state: FlagState::Confirmed,
        ..res.clone()
    };
    assert_eq!(
        gate::status(&same, &[], &[confirmed]),
        Status::State(FlagState::Confirmed)
    );
    let other = flag(&rules::LONG_LOW, 20.2, 27.1, "30 mph");
    assert_eq!(
        gate::status(&other, &[], &[res]),
        Status::State(FlagState::Open)
    );
}

#[test]
fn a_compare_over_two_trees_reads_pins_and_resolutions_from_the_new_one() {
    let dir = std::env::temp_dir().join(format!("ff-refresh-gate-{}", std::process::id()));
    let (old, new) = (dir.join("old"), dir.join("new"));
    for t in [&old, &new] {
        std::fs::create_dir_all(t.join("legs")).unwrap();
        std::fs::create_dir_all(t.join("corrections")).unwrap();
    }
    let before = leg("US-23", 60.0, vec![posting(0.0, 65.0, false)]);
    let after = leg(
        "US-23",
        60.0,
        vec![
            posting(0.0, 65.0, false),
            posting(20.0, 35.0, false),
            posting(27.0, 65.0, false),
        ],
    );
    let write = |root: &std::path::Path, l: &Value| {
        std::fs::write(root.join("legs/OH.json"), json!({"legs": [l]}).to_string()).unwrap();
    };
    write(&old, &before);
    write(&new, &after);
    let result = gate::compare(&Tree::Dir(old.clone()), &Tree::Dir(new.clone())).unwrap();
    assert_eq!(result.failing(), 1);
    assert!((result.stats.limit_changed_mi - 7.0).abs() < 0.11);

    // Rejected by a reader and a second reader, but the reading is still
    // in the map: the run still fails, now on the refused reading.
    let line = json!({"rule": "long-low-posting", "leg": "a_oh_us:b_oh_us", "from_mi": 20.0,
        "to_mi": 27.0, "reading": "35 mph", "state": "rejected",
        "reason": "Ohio DOT posts 65 here", "reader": "one", "second_reader": "two"});
    std::fs::write(
        new.join("corrections/refresh_flags.jsonl"),
        format!("{line}\n"),
    )
    .unwrap();
    let result = gate::compare(&Tree::Dir(old.clone()), &Tree::Dir(new.clone())).unwrap();
    assert_eq!(result.failing(), 1);
    assert!(matches!(
        result.found[0].status,
        Status::StillShips(FlagState::Rejected, Some("speed_limits.jsonl"))
    ));

    // A rejected report-only flag that still ships fails too.
    let mut f = result.found[0].clone();
    f.flag.rule = &rules::DROP_10;
    assert!(f.fails());

    // A ledger record on the span pins it instead.
    std::fs::remove_file(new.join("corrections/refresh_flags.jsonl")).unwrap();
    let pin = json!({"leg": "a_oh_us:b_oh_us", "from_mi": 19.9, "to_mi": 27.0, "mph": 35, "kind": "derived"});
    std::fs::write(
        new.join("corrections/speed_limits.jsonl"),
        format!("{pin}\n"),
    )
    .unwrap();
    let result = gate::compare(&Tree::Dir(old), &Tree::Dir(new)).unwrap();
    assert_eq!(result.failing(), 0);
    assert_eq!(result.pins, 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The 2026-12-24 method change speaks only for exit flags whose base
/// record had no `ways`, and never over a refused reading.
#[test]
fn a_method_change_covers_only_the_first_directed_read() {
    let method = super::method_change::MethodChange {
        date: "2026-12-24".into(),
        rules: vec!["name-changed".into(), "exit-gone".into()],
    };
    let first = |rule: &'static rules::Rule| Flag {
        first_directed: true,
        ..exit_flag(rule, 23.0, "12")
    };
    for rule in [&rules::NAME_CHANGED, &rules::EXIT_GONE] {
        let status = gate::status_with(&first(rule), &[], &[], std::slice::from_ref(&method));
        assert_eq!(status, Status::MethodChange("2026-12-24".into()));
        assert!(status.word().contains("method change"));
        // A later month's change, on records that already carry `ways`.
        let later = exit_flag(rule, 23.0, "12");
        assert_eq!(
            gate::status_with(&later, &[], &[], std::slice::from_ref(&method)),
            Status::State(FlagState::Open)
        );
    }
    // Another rule on the same exit stays open.
    let unsayable = first(&rules::NAME_UNSAYABLE);
    assert_eq!(
        gate::status_with(&unsayable, &[], &[], std::slice::from_ref(&method)),
        Status::State(FlagState::Open)
    );
    // A refused reading still fails.
    let flag = first(&rules::NAME_CHANGED);
    let refused = Resolution {
        rule: "name-changed".into(),
        leg: flag.leg.clone(),
        from_mi: 23.0,
        to_mi: 23.0,
        reading: flag.reading.clone(),
        state: FlagState::Rejected,
        raw: Default::default(),
    };
    assert!(matches!(
        gate::status_with(&flag, &[], &[refused], &[method]),
        Status::StillShips(..)
    ));
}

/// Only a leg's first read by way counts as the read's doing. Once the
/// base leg carries `ways` anywhere, an exit signed both ways is checked
/// like any other, so a monthly run's flags are never the method change's.
#[test]
fn a_leg_already_read_by_way_is_never_first_directed() {
    let both = json!({"at_mi": 5.0, "exit_ref": "12", "name": "", "destinations": ["Lebanon"], "via": "OH 48"});
    let fwd = json!({"at_mi": 5.0, "exit_ref": "12", "name": "", "destinations": ["Morrow"], "via": "OH 48", "ways": "forward"});
    let back = json!({"at_mi": 9.0, "exit_ref": "16", "name": "", "destinations": ["Mason"], "via": "", "ways": "reverse"});
    let flags_for = |base_exits: Value| {
        let mut base = leg("I-71", 50.0, vec![]);
        base["corridor"]["interchanges"] = base_exits;
        let mut now = base.clone();
        now["corridor"]["interchanges"] = json!([fwd.clone(), back.clone()]);
        let mut flags = Vec::new();
        rules::exits_stops_names(Some(&base), &now, &mut flags);
        flags
    };
    let first = flags_for(json!([both.clone()]));
    assert_eq!(rule_hits(&first, "name-changed").len(), 1);
    assert!(first.iter().all(|f| f.first_directed));
    let later = flags_for(json!([both, back.clone()]));
    assert_eq!(rule_hits(&later, "name-changed").len(), 1);
    assert!(later.iter().all(|f| !f.first_directed));
}
