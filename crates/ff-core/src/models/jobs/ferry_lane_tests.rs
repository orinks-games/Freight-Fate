use super::*;

fn road(permitted: bool, miles: f64) -> Option<LaneOption> {
    Some(LaneOption { permitted, miles })
}

/// One row of the table: the road, the ferry, the cap, and the mode.
type Row = (
    Option<LaneOption>,
    Option<LaneOption>,
    Option<f64>,
    LaneMode,
);

#[test]
fn the_dispatch_rule_table() {
    use LaneMode::*;
    // (road, ferry, cap, expected)
    let rows: [Row; 13] = [
        // 1. The road, open and inside the cap, wins whatever the ferry.
        (road(true, 500.0), road(true, 100.0), Some(850.0), Road),
        (road(true, 850.0), None, Some(850.0), Road),
        // 2. A road over the cap: the ferry when its driven miles fit.
        (road(true, 2400.0), road(true, 848.0), Some(850.0), Ferry),
        (
            road(true, 2400.0),
            road(true, 851.0),
            Some(850.0),
            NotPosted,
        ),
        // A road the carrier may not run: the ferry, when it may.
        (road(false, 1800.0), road(true, 90.0), Some(300.0), Ferry),
        (road(false, 200.0), road(true, 90.0), Some(300.0), Ferry),
        (
            road(false, 200.0),
            road(false, 90.0),
            Some(300.0),
            NotPosted,
        ),
        // No road at all.
        (None, road(true, 90.0), Some(300.0), Ferry),
        (None, None, Some(3000.0), NotPosted),
        // A carrier that posts nothing on the lane.
        (road(true, 100.0), road(true, 10.0), None, NotPosted),
        // 3. The ferry only where it drives fewer miles than the road, so a
        // lane that drives past the town to sail back (Haines to Skagway by
        // way of Bellingham) is never posted, even where the carrier may
        // not run the road.
        (
            road(false, 360.0),
            road(true, 360.0),
            Some(3000.0),
            NotPosted,
        ),
        (
            road(false, 360.0),
            road(true, 900.0),
            Some(3000.0),
            NotPosted,
        ),
        (road(false, 360.0), road(true, 359.0), Some(3000.0), Ferry),
    ];
    for (i, (r, f, cap, expected)) in rows.into_iter().enumerate() {
        assert_eq!(lane_mode(r, f, cap), expected, "row {i}");
    }
}

#[test]
fn the_sea_counts_against_a_carrier_s_own_run_band() {
    use LaneMode::*;
    // (driven, freight, band ceiling, cap, expected): the road is closed.
    let rows: [(f64, f64, Option<f64>, f64, LaneMode); 6] = [
        // Bellingham to Skagway for a drayage band of 300: 0 driven, 1,050
        // with the sea. Out of the band.
        (0.0, 1050.0, Some(300.0), 300.0, NotPosted),
        // Seattle to Skagway, 89 driven: the band still holds the sea.
        (89.0, 1139.0, Some(300.0), 300.0, NotPosted),
        // A band long enough to hold the crossing.
        (89.0, 1139.0, Some(1200.0), 1200.0, Ferry),
        // Just inside and just over the band.
        (0.0, 1200.0, Some(1200.0), 1200.0, Ferry),
        (0.0, 1200.5, Some(1200.0), 1200.0, NotPosted),
        // A lane the level alone caps (a highway run out or home): the
        // driven miles only, as before.
        (848.0, 2400.0, None, 850.0, Ferry),
    ];
    for (i, (driven, freight, band, cap, expected)) in rows.into_iter().enumerate() {
        let ferry = Some(ferry_option(true, driven, freight, band));
        assert_eq!(lane_mode(None, ferry, Some(cap)), expected, "row {i}");
    }
    assert!(!ferry_option(false, 0.0, 10.0, None).permitted);
}

#[test]
fn the_fare_passes_through_the_payout_untouched() {
    let mut job = crate::models::jobs::Job::new(
        crate::models::jobs::cargo_type("food").unwrap(),
        11.0,
        "haines_ak_us",
        "Haines Packing Company",
        "bellingham_wa_us",
        0.0,
        360.0 + 4540.0,
        200.0,
    );
    job.ferry = Some(FerryLoad {
        from: "HNS".to_string(),
        to: "BEL".to_string(),
        depart_city: "haines_ak_us".to_string(),
        arrive_city: "bellingham_wa_us".to_string(),
        to_port_mi: 0.0,
        from_port_mi: 0.0,
        fare_usd: 4540.0,
        after_road_h: 0.0,
        to_port_h: 0.0,
        passage: FerryPassage::None,
        final_stop: None,
        empty: false,
        to_port_cities: Vec::new(),
    });
    // On time: the bonus is on the freight's pay, not the ship's ticket.
    assert!((job.payout(100.0, 0.0, 0.15) - (360.0 * 1.15 + 4540.0)).abs() < 0.01);
    // Late: the cut takes the freight's pay only.
    assert!((job.payout(300.0, 0.0, 0.15) - (360.0 * 0.4 + 4540.0)).abs() < 0.01);
    // A load that does not ride is paid as it always was.
    job.ferry = None;
    assert!((job.payout(100.0, 0.0, 0.15) - 4900.0 * 1.15).abs() < 0.01);
}

#[test]
fn which_routes_carry_loads_is_read_from_the_data() {
    let data = crate::data::ferries::ferries().expect("ferries.json loads");
    let carries = |from: &str, to: &str| {
        let route = data
            .routes
            .iter()
            .find(|r| r.from == from && r.to == to)
            .unwrap_or_else(|| panic!("route {from} to {to}"));
        route_carries_loads(data, route)
    };
    // (from, to, carries a loaded truck both ways)
    let rows = [
        ("BEL", "KTN", true),
        ("KTN", "BEL", true),
        ("BEL", "JNU", true),
        ("JNU", "BEL", true),
        ("KTN", "JNU", true),
        ("JNU", "KTN", true),
        ("BEL", "HNS", true),
        ("SGY", "BEL", true),
        ("KTN", "HNS", true),
        ("SGY", "KTN", true),
        // The Bellingham ship also runs Juneau to Haines and Skagway; the
        // day boats on those routes are too short, the ship is not.
        ("JNU", "HNS", true),
        ("SGY", "JNU", true),
        // Day boats only: 60 feet against the loaded 69.
        ("HNS", "SGY", false),
        ("SGY", "HNS", false),
        ("WTR", "VDZ", false),
        ("VDZ", "WTR", false),
    ];
    for (from, to, expected) in rows {
        assert_eq!(carries(from, to), expected, "{from} to {to}");
    }
}

#[test]
fn the_southeast_ports_are_the_towns_no_road_reaches() {
    let world = crate::data::world::get_world();
    let data = crate::data::ferries::ferries().expect("ferries.json loads");
    for city in [
        "juneau_ak_us",
        "ketchikan_ak_us",
        "sitka_ak_us",
        "wrangell_ak_us",
        "petersburg_ak_us",
    ] {
        assert!(data.ferry_only(world, city), "{city}");
    }
    for city in [
        "haines_ak_us",
        "skagway_ak_us",
        "bellingham_wa_us",
        "whittier_ak_us",
        "anchorage_ak_us",
    ] {
        assert!(!data.ferry_only(world, city), "{city}");
    }
}
