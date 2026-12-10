use super::*;

#[test]
fn water_without_bridges_is_refused() {
    let err = water_inputs(&["water.osm.pbf".to_string()], &[]).unwrap_err();
    assert!(err.to_string().contains("--water needs --bridges"), "{err}");
    assert!(water_inputs(&[], &[]).unwrap().is_none());
    let both = water_inputs(&["w.osm.pbf".to_string()], &["b.osm.pbf".to_string()])
        .unwrap()
        .unwrap();
    assert_eq!(both.1, [std::path::PathBuf::from("b.osm.pbf")]);
}

#[test]
fn a_bridges_file_with_no_bridge_is_refused() {
    use super::super::town_water::bridges_found;
    let paths = [std::path::PathBuf::from("water-only15-west.osm.pbf")];
    let err = bridges_found(0, &paths).unwrap_err();
    assert!(
        err.to_string()
            .contains("hold no driven road on a bridge or in a tunnel"),
        "{err}"
    );
    assert!(bridges_found(1, &paths).is_ok());
}

#[test]
fn a_reread_without_water_does_not_bring_a_ledger_town_back() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("villages_across_water.jsonl");
    let hope = Drop {
        leg: "anchorage_ak_us:seward_ak_us".into(),
        name: "Hope".into(),
        node: 150936432,
        kind: super::super::town_water::Kind::Bay,
        water: "Turnagain Arm".into(),
        span_mi: 4.43,
        crossing_mi: Some(5.16),
    };
    let text = Ledger::default().rewritten(
        &HashSet::from([hope.leg.clone()]),
        std::slice::from_ref(&hope),
        "2026-11-16",
    );
    std::fs::write(&file, text).unwrap();
    let ledger = Ledger::read(&file).unwrap();
    let record = |name: &str, node: i64| -> Object {
        crate::pyobj! {
            "name" => name,
            "category" => "village",
            "source" => format!("OpenStreetMap place=village node {node}, projected"),
        }
    };
    let mut records = vec![record("Hope", 150936432), record("Girdwood", 150940000)];
    let left_out = leave_out_pinned(&hope.leg, &mut records, &ledger);
    assert_eq!(left_out, 1);
    let names: Vec<_> = records
        .iter()
        .map(|r| r.get("name").map(Value::py_str))
        .collect();
    assert_eq!(names, [Some("Girdwood".to_string())]);
    // The same town on another leg is not the ledger's to drop.
    let mut other = vec![record("Hope", 150936432)];
    assert_eq!(
        leave_out_pinned("seward_ak_us:soldotna_ak_us", &mut other, &ledger),
        0
    );
}

#[test]
fn cities_are_named_on_canadian_legs_only() {
    let world = crate::pyjson::loads(
        r#"{"cities": {"surrey_bc_ca": {"country": "CA"}, "hope_bc_ca": {"country": "CA"},
            "blaine_wa_us": {"country": "US"}, "seattle_wa_us": {"country": "US"}}}"#,
    )
    .unwrap();
    let world = world.as_object().unwrap();
    let leg = |a: &str, b: &str| {
        crate::pyjson::loads(&format!(r#"{{"from": "{a}", "to": "{b}"}}"#)).unwrap()
    };
    assert!(names_cities(&leg("surrey_bc_ca", "hope_bc_ca"), world));
    assert!(names_cities(&leg("blaine_wa_us", "surrey_bc_ca"), world));
    assert!(!names_cities(&leg("seattle_wa_us", "blaine_wa_us"), world));
}

#[test]
fn a_village_moves_ahead_of_the_drop_it_explains() {
    assert_eq!(paired_mile(10.0, &[10.6, 30.0]), Some(10.4));
    assert_eq!(paired_mile(10.0, &[12.0]), None);
    assert_eq!(paired_mile(0.1, &[0.2]), Some(0.0));
}

#[test]
fn only_steps_down_into_a_town_zone_count() {
    let leg = crate::pyjson::loads(
        r#"{"corridor": {"speed_limits": [
            {"at_mi": 0.0, "mph": 65}, {"at_mi": 5.0, "mph": 45},
            {"at_mi": 6.0, "mph": 35}, {"at_mi": 7.0, "mph": 45},
            {"at_mi": 9.0, "mph": null}, {"at_mi": 12.0, "mph": 40}]}}"#,
    )
    .unwrap();
    assert_eq!(zone_starts(&leg), vec![5.0, 6.0, 12.0]);
}

#[test]
fn ghost_towns_are_not_read_as_places() {
    let live = [
        ("place", "village"),
        ("name", "Savage"),
        ("population", "269"),
    ];
    assert!(!is_gone(&live));
    assert!(!is_gone(&[
        ("place", "town"),
        ("name", "Pine"),
        ("disused", "no")
    ]));
    assert!(!is_gone(&[
        ("place", "village"),
        ("name", "Bean Hill"),
        ("historic", "district")
    ]));
    for gone in [
        ("historic", "ghost_town"),
        ("abandoned", "yes"),
        ("abandoned:place", "village"),
        ("end_date", "1958"),
        ("population", "0"),
    ] {
        assert!(
            is_gone(&[("place", "village"), ("name", "Bodie"), gone]),
            "{gone:?}"
        );
    }
    assert!(is_gone(&[
        ("place", "village"),
        ("name", "Ore'q (historical)")
    ]));
}

#[test]
fn a_reserve_number_is_dropped_and_a_lot_number_kept() {
    assert_eq!(reserve_number_dropped("Chapel Island 5"), "Chapel Island");
    assert_eq!(reserve_number_dropped("Okanagan 1"), "Okanagan");
    assert_eq!(reserve_number_dropped("Stoney 142B"), "Stoney");
    assert_eq!(reserve_number_dropped("Belmont Lot 16"), "Belmont Lot 16");
    assert_eq!(reserve_number_dropped("Lot 16"), "Lot 16");
    assert_eq!(reserve_number_dropped("Sahhaltkum"), "Sahhaltkum");
    assert_eq!(reserve_number_dropped("100 Mile House"), "100 Mile House");
}

#[test]
fn slashed_names_are_not_spoken() {
    assert!(!speakable("Camp Verde / Matthi:wa"));
    assert!(speakable("Pine"));
    assert_eq!(spoken("Pine", 0.2), "Entering Pine");
    assert_eq!(spoken("Pine", 3.0), "Passing Pine");
}
