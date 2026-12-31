//! The railways on the map's legs, checked at real places in each batch of
//! `rail-layer` regions after the first six (brief 04): one crossing that
//! blocks, one bridge the right way up, one line beside the road that never
//! blocks. Read from the federal layers in `data/rail_export/`.

use crate::data_support::world;
use ff_core::data::world_models::Leg;
use ff_core::sim::trains::route::RouteRail;

fn rail(a: &str, b: &str) -> &'static RouteRail {
    let leg: &'static Leg = world()
        .legs
        .iter()
        .find(|l| l.a == a && l.b == b)
        .unwrap_or_else(|| panic!("no leg {a} to {b}"));
    &leg.rail().rail
}

/// Batch 1. US-2 (Gateway Drive) in Grand Forks crosses BNSF at grade with
/// flashing lights, 8 trains a day.
#[test]
fn batch_1_us2_gateway_drive_crossing_blocks() {
    let r = rail("grand_forks_nd_us", "fargo_nd_us");
    let c = r
        .crossings
        .iter()
        .find(|c| c.id == "fra:081297E")
        .expect("fra:081297E");
    assert!((c.at_mi - 1.04).abs() < 0.2, "{c:?}");
    assert_eq!(c.line.trains_day + c.line.trains_night, 8.0);
    assert_eq!(c.line.operator, "BNSF");
}

/// Batch 1. I-80 leaving Laramie goes over Union Pacific's main line: the
/// track is under the road, and nothing blocks.
#[test]
fn batch_1_i80_at_laramie_bridges_the_union_pacific() {
    let r = rail("laramie_wy_us", "rawlins_wy_us");
    let s = r
        .separations
        .iter()
        .find(|s| s.id == "fra:446984X")
        .expect("fra:446984X");
    assert!((s.at_mi - 0.91).abs() < 0.2 && !s.rail_over, "{s:?}");
    assert!(r.crossings.is_empty(), "{:?}", r.crossings);
}

/// Batch 1. East of Rock Springs the Union Pacific main runs beside I-80
/// for 13 miles; no crossing at grade along it.
#[test]
fn batch_1_union_pacific_beside_i80_never_blocks() {
    let r = rail("rock_springs_wy_us", "cheyenne_wy_us");
    let b = r
        .beside
        .iter()
        .find(|b| b.from_mi < 5.0 && b.to_mi > 15.0 && b.line.operator == "UP")
        .unwrap_or_else(|| panic!("{:?}", r.beside));
    assert!(b.line.trains_day + b.line.trains_night >= 40.0);
    // The only crossing is fra:245696X on Lincolnway in Cheyenne, at the
    // leg's far end.
    assert!(
        r.crossings.iter().all(|c| c.at_mi > b.to_mi + 100.0),
        "{:?}",
        r.crossings
    );
}

/// The road rule's map test (director, 2026-12-30). The federal row in
/// Pierre says "US Route 14B", but the map's level crossing sits on the
/// leg's own US 14 (S Washington Avenue), 0 m from the leg's line, so the
/// crossing blocks.
#[test]
fn pierre_crossing_blocks_by_the_map_despite_its_route_label() {
    let r = rail("pierre_sd_us", "mitchell_sd_us");
    let c = r
        .crossings
        .iter()
        .find(|c| c.id == "fra:189846A")
        .expect("fra:189846A");
    assert!((c.at_mi - 1.0).abs() < 0.2, "{c:?}");
    assert!(c.line.trains_day + c.line.trains_night > 0.0);
}

/// The Durango and Silverton runs only tourist passenger trains: a
/// tourist railway, so nothing on US 550 north of Durango blocks for it.
#[test]
fn the_durango_and_silverton_never_blocks() {
    for (a, b) in [
        ("durango_co_us", "montrose_co_us"),
        ("durango_co_us", "pagosa_springs_co_us"),
        ("durango_co_us", "moab_ut_us"),
    ] {
        let r = rail(a, b);
        assert!(
            r.crossings
                .iter()
                .filter(|c| c.line.operator == "DSNG")
                .all(|c| c.line.trains_day + c.line.trains_night == 0.0),
            "{:?}",
            r.crossings
        );
        assert!(
            r.crossings
                .iter()
                .all(|c| !matches!(c.id.as_str(), "fra:253709S" | "fra:253705P")
                    || c.line.trains_day + c.line.trains_night == 0.0),
            "{:?}",
            r.crossings
        );
    }
}

/// Crossings the map's test places that later rules must not lose (the
/// reviewer's checks of 3f1fdcfd): Cedar Rapids, where I-380's ramps pass
/// 20 m from the node but the leg follows 29th St NE; Bemidji, on a
/// primary_link; Springfield CO, whose federal track is drawn more than
/// 150 m off and is placed by the map's own track; Paxton Street in
/// Harrisburg, which the leg reaches across a gap in its way list and the
/// map's way names too.
#[test]
fn crossings_placed_by_the_map_stay_placed() {
    for (a, b, id, mile) in [
        ("cedar_rapids_ia_us", "davenport_ia_us", "fra:307841T", 1.15),
        ("bemidji_mn_us", "st_cloud_mn_us", "fra:097817J", 1.6),
        ("boise_city_ok_us", "lamar_co_us", "fra:003713T", 48.8),
        ("lancaster_pa_us", "harrisburg_pa_us", "fra:591910B", 37.63),
    ] {
        let r = rail(a, b);
        let c = r
            .crossings
            .iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("{a} to {b}: no {id}"));
        assert!((c.at_mi - mile).abs() < 0.3, "{c:?}");
        assert!(c.line.trains_day + c.line.trains_night > 0.0, "{c:?}");
    }
}

/// Batch 2. US-41 (Third Street) in Terre Haute crosses CSX at grade with
/// flashing lights, 20 trains a day.
#[test]
fn batch_2_us41_terre_haute_crossing_blocks() {
    let r = rail("bloomington_in_us", "terre_haute_in_us");
    let c = r
        .crossings
        .iter()
        .find(|c| c.id == "fra:542310R")
        .expect("fra:542310R");
    assert!((c.at_mi - 60.07).abs() < 0.2, "{c:?}");
    assert_eq!(c.line.trains_day + c.line.trains_night, 20.0);
    assert_eq!(c.line.operator, "CSXT");
}

/// Batch 2. CSX's two-track main goes over I-77 north of Akron: the track
/// is on the bridge.
#[test]
fn batch_2_csx_bridges_i77_north_of_akron() {
    let r = rail("akron_oh_us", "cleveland_oh_us");
    let s = r
        .separations
        .iter()
        .find(|s| s.id == "fra:524289P")
        .expect("fra:524289P");
    assert!((s.at_mi - 33.01).abs() < 0.2 && s.rail_over, "{s:?}");
}

/// Batch 2. Norfolk Southern's main runs beside US-23 north of Ashland for
/// 19 miles; no crossing at grade on the leg.
#[test]
fn batch_2_norfolk_southern_beside_us23_never_blocks() {
    let r = rail("ashland_ky_us", "chillicothe_oh_us");
    let b = r
        .beside
        .iter()
        .find(|b| b.from_mi < 7.0 && b.to_mi > 24.0 && b.line.operator == "NS")
        .unwrap_or_else(|| panic!("{:?}", r.beside));
    assert!(b.line.trains_day + b.line.trains_night >= 20.0);
    assert!(r.crossings.is_empty(), "{:?}", r.crossings);
}

/// Delaware-Lackawanna runs Steamtown trips but reads more trains than
/// passenger trains, so the tourist verdict does not spread to it: beside
/// the road out of Scranton it keeps its 16 trains a day.
#[test]
fn a_freight_railroad_with_tourist_trips_keeps_its_trains() {
    let r = rail("scranton_pa_us", "allentown_pa_us");
    let b = r
        .beside
        .iter()
        .find(|b| b.line.operator == "DL" && b.from_mi < 1.0)
        .unwrap_or_else(|| panic!("{:?}", r.beside));
    assert_eq!(b.line.trains_day + b.line.trains_night, 16.0, "{b:?}");
}

/// The reviewer's batch 2 misses: a leg's way list has gaps where a way
/// carries no lanes tag, often the piece at a crossing. The road there
/// is read from the map road its archived line follows. Each of these
/// crossings is on the street the leg drives and must block.
#[test]
fn crossings_on_the_street_the_leg_follows_block() {
    for (a, b, id) in [
        ("marion_oh_us", "findlay_oh_us", "fra:481541D"),
        ("fond_du_lac_wi_us", "oshkosh_wi_us", "fra:690102V"),
        ("lima_oh_us", "muncie_in_us", "fra:879204S"),
        ("peoria_il_us", "rockford_il_us", "fra:290029V"),
        ("jackson_mi_us", "kalamazoo_mi_us", "fra:536562D"),
        ("findlay_oh_us", "lima_oh_us", "fra:532707Y"),
        ("fort_wayne_in_us", "lima_oh_us", "fra:532710G"),
        ("jackson_mi_us", "ann_arbor_mi_us", "fra:545284N"),
    ] {
        let r = rail(a, b);
        let c = r
            .crossings
            .iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("{a} to {b}: no {id}"));
        assert!(
            c.line.trains_day + c.line.trains_night > 0.0,
            "{a} to {b}: {c:?}"
        );
    }
}

/// Two rows at one place: a counted row on the road is kept before a row
/// with no trains or one on a bike path (director, 2026-12-30).
#[test]
fn a_counted_road_row_wins_its_place() {
    for (a, b, keep, lose) in [
        (
            "akron_oh_us",
            "mansfield_oh_us",
            "fra:502661F",
            "fra:152164K",
        ),
        (
            "rockford_il_us",
            "madison_wi_us",
            "fra:391714S",
            "fra:391713K",
        ),
    ] {
        let r = rail(a, b);
        assert!(
            r.crossings.iter().any(|c| c.id == keep),
            "{a} to {b}: no {keep}"
        );
        assert!(
            !r.crossings.iter().any(|c| c.id == lose),
            "{a} to {b}: {lose} kept"
        );
    }
}

/// The I-25 frontage roads in Colorado cross the Union Pacific beside the
/// freeway; the freeway does not, and the follow read never names a
/// frontage road.
#[test]
fn the_i25_frontage_crossings_stay_off() {
    for (a, b) in [
        ("fort_collins_co_us", "denver_co_us"),
        ("cheyenne_wy_us", "denver_co_us"),
        ("pueblo_co_us", "cheyenne_wy_us"),
    ] {
        let r = rail(a, b);
        for id in ["fra:849336V", "fra:872112F", "fra:244855Y"] {
            assert!(!r.crossings.iter().any(|c| c.id == id), "{a} to {b}: {id}");
        }
    }
}

/// Batch 3. Church Street (NH 12A) in Keene crosses the New England
/// Central at grade with gates, 4 trains a day.
#[test]
fn batch_3_keene_church_street_crossing_blocks() {
    let r = rail("keene_nh_us", "rutland_vt_us");
    let c = r
        .crossings
        .iter()
        .find(|c| c.id == "fra:052767G")
        .expect("fra:052767G");
    assert!((c.at_mi - 22.92).abs() < 0.2, "{c:?}");
    assert_eq!(c.line.trains_day + c.line.trains_night, 4.0);
    assert_eq!(c.line.operator, "NECR");
}

/// Batch 3. The Vermont Railway goes over the road south of Burlington:
/// the track is on the bridge.
#[test]
fn batch_3_vermont_railway_bridges_the_road_south_of_burlington() {
    let r = rail("burlington_vt_us", "albany_ny_us");
    let s = r
        .separations
        .iter()
        .find(|s| s.id == "fra:851378G")
        .expect("fra:851378G");
    assert!((s.at_mi - 21.69).abs() < 0.2 && s.rail_over, "{s:?}");
}

/// Two counted road rows at one place: the one nearer the leg's line, on
/// the road the line drives, is kept (director, 2026-12-30, Kenosha).
#[test]
fn the_row_on_the_road_the_line_drives_wins_its_place() {
    let r = rail("kenosha_wi_us", "milwaukee_wi_us");
    assert!(
        r.crossings.iter().any(|c| c.id == "fra:176844Y"),
        "{:?}",
        r.crossings
    );
    assert!(!r.crossings.iter().any(|c| c.id == "fra:176843S"));
}

fn trains_at(r: &RouteRail, id: &str) -> Option<f64> {
    r.crossings
        .iter()
        .find(|c| c.id == id)
        .map(|c| c.line.trains_day + c.line.trains_night)
}

/// Conway Scenic runs tourist trains only: its one piece that reads more
/// trains than passenger trains is itself marked tourist, so NH 16 at
/// fra:903611K never blocks (director, 2026-12-30).
#[test]
fn conway_scenic_never_blocks() {
    let r = rail("portland_me_us", "montpelier_vt_us");
    assert_eq!(
        trains_at(r, "fra:903611K").unwrap_or(0.0),
        0.0,
        "{:?}",
        r.crossings
    );
}

/// Freight railroads with tourist-marked track keep their trains: the
/// Green Mountain's Bellows Falls line and the Susquehanna main
/// (reviewer, batch 3).
#[test]
fn freight_on_tourist_marked_track_keeps_blocking() {
    for (a, b, ids) in [
        (
            "keene_nh_us",
            "rutland_vt_us",
            &[
                "fra:859813N",
                "fra:859849W",
                "fra:859886Y",
                "fra:859887F",
                "fra:851286U",
            ][..],
        ),
        ("rutland_vt_us", "albany_ny_us", &["fra:851286U"][..]),
        ("ithaca_ny_us", "binghamton_ny_us", &["fra:265746D"][..]),
        ("binghamton_ny_us", "utica_ny_us", &["fra:913192S"][..]),
    ] {
        let r = rail(a, b);
        for id in ids {
            assert!(
                trains_at(r, id).unwrap_or(0.0) > 0.0,
                "{a} {b} {id}: {:?}",
                r.crossings
            );
        }
    }
}

/// A bridge that names another road says nothing about a crossing at
/// grade beside it: Hyannis Road in Barnstable (fra:536713R) blocks
/// although a farm road passes under the track 44 m off. Tulsa's
/// fra:413357G blocks since the batch 5 review: the leg's line follows
/// East 2nd Street through the level crossing node itself and no separated
/// way, so the separation naming the leg's road says nothing about it.
#[test]
fn a_bridge_on_another_road_leaves_the_crossing_standing() {
    for b in ["boston_ma_us", "newport_ri_us", "providence_ri_us"] {
        let r = rail("barnstable_ma_us", b);
        assert!(
            trains_at(r, "fra:536713R").unwrap_or(0.0) > 0.0,
            "{b}: {:?}",
            r.crossings
        );
    }
    let r = rail("tulsa_ok_us", "bartlesville_ok_us");
    assert!(
        trains_at(r, "fra:413357G").unwrap_or(0.0) > 0.0,
        "{:?}",
        r.crossings
    );
}

/// Stops sit at the crossing (director, 2026-12-30): at the map's level
/// crossing node on the same pass of the line. Vincennes to Evansville's
/// US 41 crossing (fra:539796S) moves to its node at mile 48.12; Presque
/// Isle (fra:051068D), which the Madawaska to Bangor line passes twice,
/// keeps one stop on its first pass; Kalamazoo (fra:544052V) stays at the
/// East Kalamazoo Avenue node.
#[test]
fn stops_sit_at_the_crossing_node() {
    for (a, b, id, mi) in [
        ("vincennes_in_us", "evansville_in_us", "fra:539796S", 48.12),
        ("madawaska_me_us", "bangor_me_us", "fra:051068D", 58.97),
        ("jackson_mi_us", "kalamazoo_mi_us", "fra:544052V", 65.14),
        // The first pass the truck meets, not the return pass at 23.31.
        ("topeka_ks_us", "lawrence_ks_us", "fra:813842U", 18.97),
    ] {
        let r = rail(a, b);
        let at: Vec<f64> = r
            .crossings
            .iter()
            .filter(|c| c.id == id)
            .map(|c| c.at_mi)
            .collect();
        assert_eq!(at.len(), 1, "{a} {b} {id}: {at:?}");
        assert!((at[0] - mi).abs() < 0.006, "{a} {b} {id}: {at:?}");
    }
}

/// Batch 4. NC 43 Business (Grand Avenue) in Rocky Mount crosses CSX's
/// main at grade with gates, 21 trains a day.
#[test]
fn batch_4_rocky_mount_grand_avenue_crossing_blocks() {
    let r = rail("rocky_mount_nc_us", "raleigh_nc_us");
    let c = r
        .crossings
        .iter()
        .find(|c| c.id == "fra:630082X")
        .expect("fra:630082X");
    assert!((c.at_mi - 1.22).abs() < 0.2, "{c:?}");
    assert_eq!(c.line.trains_day + c.line.trains_night, 21.0);
    assert_eq!(c.line.operator, "CSXT");
}

/// Batch 4. Norfolk Southern passes under the road at fra:723530M on the
/// way into Valdosta: a bridge, and nothing blocks there.
#[test]
fn batch_4_norfolk_southern_passes_under_the_road_at_valdosta() {
    let r = rail("albany_ga_us", "valdosta_ga_us");
    let s = r
        .separations
        .iter()
        .find(|s| s.id == "fra:723530M")
        .expect("fra:723530M");
    assert!((s.at_mi - 80.01).abs() < 0.2 && !s.rail_over, "{s:?}");
    assert!(r.crossings.iter().all(|c| (c.at_mi - s.at_mi).abs() > 0.05));
}

/// Batch 4. Norfolk Southern runs beside the road for four and a half
/// miles out of Americus; a line beside the road never blocks.
#[test]
fn batch_4_norfolk_southern_beside_the_road_out_of_americus() {
    let r = rail("americus_ga_us", "albany_ga_us");
    let b = r
        .beside
        .iter()
        .find(|b| b.from_mi < 6.5 && b.to_mi > 10.0 && b.line.operator == "NS")
        .unwrap_or_else(|| panic!("{:?}", r.beside));
    assert!(b.line.trains_day + b.line.trains_night > 0.0);
}

/// Batch 4 review. County Road 470 crosses CSX's Wildwood line at grade
/// with gates: a county road is a road class of its own, so the row's
/// CR470 matches the CR 470 the leg follows.
#[test]
fn batch_4_wildwood_county_road_470_crossing_blocks() {
    let r = rail("lakeland_fl_us", "ocala_fl_us");
    let c = r
        .crossings
        .iter()
        .find(|c| c.id == "fra:625284K")
        .expect("fra:625284K");
    assert!((c.at_mi - 55.55).abs() < 0.05, "{c:?}");
    assert_eq!(c.line.trains_day + c.line.trains_night, 6.0);
    assert_eq!(c.line.operator, "CSXT");
}

/// Batch 4 review. Broad Street in New Bern blocks from Greenville too:
/// the federal track is drawn 149 m off there, so the map's track through
/// the record's own level crossing node places it, as on the legs from
/// Fayetteville and Morehead City.
#[test]
fn batch_4_new_bern_broad_street_blocks_on_every_leg() {
    for (a, mi) in [
        ("greenville_nc_us", 57.83),
        ("fayetteville_nc_us", 133.84),
        ("morehead_city_nc_us", 40.84),
    ] {
        let r = rail(a, "new_bern_nc_us");
        let c = r
            .crossings
            .iter()
            .find(|c| c.id == "fra:722701H")
            .unwrap_or_else(|| panic!("fra:722701H from {a}"));
        assert!((c.at_mi - mi).abs() < 0.05, "{a}: {c:?}");
    }
}

/// Batch 5. US 70 and US 84 at Farwell cross BNSF's Southern Transcon at
/// grade with gates, 65 trains a day.
#[test]
fn batch_5_farwell_us70_crossing_blocks() {
    let r = rail("clovis_nm_us", "lubbock_tx_us");
    let c = r
        .crossings
        .iter()
        .find(|c| c.id == "fra:014787R")
        .expect("fra:014787R");
    assert!((c.at_mi - 9.61).abs() < 0.2, "{c:?}");
    assert_eq!(c.line.trains_day + c.line.trains_night, 65.0);
    assert_eq!(c.line.operator, "BNSF");
}

/// Batch 5. Leaving Amarillo toward Dallas the road passes under BNSF's
/// line (fra:014601A): the track is over the road, and nothing blocks.
#[test]
fn batch_5_bnsf_bridges_the_road_out_of_amarillo() {
    let r = rail("amarillo_tx_us", "dallas_tx_us");
    let s = r
        .separations
        .iter()
        .find(|s| s.id == "fra:014601A")
        .expect("fra:014601A");
    assert!((s.at_mi - 3.74).abs() < 0.2 && s.rail_over, "{s:?}");
    assert!(r.crossings.iter().all(|c| (c.at_mi - s.at_mi).abs() > 0.05));
}

/// Batch 5. BNSF runs beside US 287 for 24 miles north of Stratford; a
/// line beside the road never blocks.
#[test]
fn batch_5_bnsf_beside_us287_north_of_stratford() {
    let r = rail("stratford_tx_us", "boise_city_ok_us");
    let b = r
        .beside
        .iter()
        .find(|b| b.from_mi < 1.0 && b.to_mi > 24.0 && b.line.operator == "BNSF")
        .unwrap_or_else(|| panic!("{:?}", r.beside));
    assert!(b.line.trains_day + b.line.trains_night > 0.0);
}

/// Batch 5 review. Both legs into New Orleans ride the elevated Westbank
/// Expressway over the New Orleans Gulf Coast track; the level crossing is
/// on LA 23, the surface road under it, 16 and 24 m from the line.
#[test]
fn batch_5_westbank_expressway_rides_over_the_track() {
    for (a, b) in [
        ("houma_la_us", "new_orleans_la_us"),
        ("venice_la_us", "new_orleans_la_us"),
    ] {
        let r = rail(a, b);
        assert!(
            !r.crossings.iter().any(|c| c.id == "fra:928816A"),
            "{a} to {b}"
        );
    }
}

/// Batch 5 review. Where the leg's line follows the way through the level
/// crossing node itself, that way is the leg's road: a frontage road, a
/// ramp or a town street.
#[test]
fn batch_5_crossings_on_the_way_through_the_node_block() {
    for (a, b, id, mile) in [
        ("corpus_christi_tx_us", "laredo_tx_us", "fra:793756P", 17.40),
        (
            "corpus_christi_tx_us",
            "mcallen_tx_us",
            "fra:793756P",
            17.34,
        ),
        ("fort_smith_ar_us", "texarkana_ar_us", "fra:434553W", 7.74),
        ("gulfport_ms_us", "hammond_la_us", "fra:300192X", 92.95),
    ] {
        let r = rail(a, b);
        let c = r
            .crossings
            .iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("{a} to {b}: {id}"));
        assert!((c.at_mi - mile).abs() < 0.2, "{c:?}");
        assert!(c.line.trains_day + c.line.trains_night > 0.0, "{c:?}");
    }
}

/// The leg's way list is the second source (director, 2026-12-30): where
/// it names a way separated from the track, the truck is not stopped,
/// whatever road the archived line follows. New Orleans to Houston's line
/// runs on South Boulevard in Baton Rouge, under the I-10 bridge its list
/// names (a route fault), and Austin to San Antonio's list names the I-35
/// bridge over the Central Subdivision beside the frontage road.
#[test]
fn a_separated_way_in_the_way_list_never_stops_the_truck() {
    for (a, b, id) in [
        ("new_orleans_la_us", "houston_tx_us", "fra:302924P"),
        ("new_orleans_la_us", "houston_tx_us", "fra:762590C"),
        ("austin_tx_us", "san_antonio_tx_us", "fra:765743N"),
    ] {
        let r = rail(a, b);
        assert!(!r.crossings.iter().any(|c| c.id == id), "{a} to {b}: {id}");
    }
}

/// A place of both kinds blocks only where the way list holds the way
/// through the node and no separated way, and the way through the node is
/// the nearer. Beaumont to Houston follows the I-10 frontage road 1.1 m
/// off and the freeway bridge 13.3 m off, but its list names another way
/// there, so nothing blocks.
#[test]
fn a_place_of_both_kinds_without_the_way_list_blocks_nothing() {
    let r = rail("beaumont_tx_us", "houston_tx_us");
    assert!(!r.crossings.iter().any(|c| c.id == "fra:762590C"));
}

/// Batch 5 review. The Arkansas and Missouri runs excursions and freight;
/// its US 412 row at Springdale states Freight service and counts 2 trains
/// a night.
#[test]
fn batch_5_springdale_us_412_blocks() {
    let r = rail("fayetteville_ar_us", "harrison_ar_us");
    let c = r
        .crossings
        .iter()
        .find(|c| c.id == "fra:667177L")
        .expect("fra:667177L");
    assert!((c.at_mi - 7.77).abs() < 0.2, "{c:?}");
    assert_eq!(c.line.trains_day + c.line.trains_night, 2.0);
    assert_eq!(c.line.operator, "AM");
}

/// Review of cface055. A listed way speaks for the leg's road only where
/// it lies at the crossing: Vicksburg to Jackson's lane run names the
/// I-20 bridge for two miles, but the line runs on US 51, South State
/// Street, across the CN, and the truck stops there.
#[test]
fn a_way_list_run_that_does_not_reach_the_crossing_says_nothing() {
    let r = rail("vicksburg_ms_us", "jackson_ms_us");
    let c = r
        .crossings
        .iter()
        .find(|c| c.id == "fra:310027P")
        .expect("fra:310027P");
    assert!(c.line.trains_day + c.line.trains_night > 0.0, "{c:?}");
}

/// Review of cface055. Madison to Chicago crosses the track on John Nolen
/// Drive at the node the line runs over, not at the row's own node on the
/// other carriageway, 19 m off.
#[test]
fn the_node_the_line_crosses_is_the_rows_node() {
    let r = rail("madison_wi_us", "chicago_il_us");
    let c = r
        .crossings
        .iter()
        .find(|c| c.id == "fra:391714S")
        .expect("fra:391714S");
    assert!((c.at_mi - 2.83).abs() < 0.1, "{c:?}");
}

/// Review of a00ea350. A node linked to a row by the stop rule must lie
/// on the row's own track and on a road the row names. Clovis to Lubbock:
/// US 84 bridges the track, and the line's chord passes a frontage road's
/// node. Childress: the node is on a spur 106 m off the BNSF main.
/// Elkhart: the line drives South Main Street, so the Main Street row
/// blocks and the Middlebury Street row does not.
#[test]
fn a_linked_node_must_be_on_the_rows_track_and_road() {
    let r = rail("clovis_nm_us", "lubbock_tx_us");
    assert!(!r.crossings.iter().any(|c| c.id == "fra:900281W"));
    let r = rail("childress_tx_us", "clarendon_tx_us");
    assert!(!r.crossings.iter().any(|c| c.id == "fra:276675P"));
    let r = rail("fort_wayne_in_us", "elkhart_in_us");
    assert!(!r.crossings.iter().any(|c| c.id == "fra:522662S"));
    let c = r
        .crossings
        .iter()
        .find(|c| c.id == "fra:522506F")
        .expect("fra:522506F");
    assert!(c.line.trains_day + c.line.trains_night > 0.0, "{c:?}");
}

/// I-10 passes over Missouri Avenue in El Paso. The leg's lane run names
/// another way of I-10 there, so the motorway reads by its route number:
/// the row that names I-10 never stops the truck on the freeway.
#[test]
fn a_freeway_over_a_street_crossing_never_stops_the_truck() {
    let r = rail("el_paso_tx_us", "van_horn_tx_us");
    assert!(!r.crossings.iter().any(|c| c.id == "fra:741614F"));
}

/// The Cumbres and Toltec runs heritage passenger trains: its one row that
/// states Freight lies on a spur in Antonito, so US 285 there never stops
/// the truck for it.
#[test]
fn the_cumbres_and_toltec_never_blocks() {
    let r = rail("alamosa_co_us", "santa_fe_nm_us");
    assert!(r
        .crossings
        .iter()
        .filter(|c| c.id == "fra:844975W" || c.line.operator == "CTSR")
        .all(|c| c.line.trains_day + c.line.trains_night == 0.0));
}

/// Batch 6. The Parks Highway crosses the Alaska Railroad at grade with
/// gates south of Healy; the federal row counts 20 trains a day, read.
#[test]
fn batch_6_parks_highway_alaska_railroad_crossing_blocks() {
    let r = rail("healy_ak_us", "wasilla_ak_us");
    let c = r
        .crossings
        .iter()
        .find(|c| c.id == "fra:868343G")
        .expect("fra:868343G");
    assert!((c.at_mi - 79.58).abs() < 0.2, "{c:?}");
    assert_eq!(c.line.trains_day + c.line.trains_night, 20.0);
    assert_eq!(c.line.operator, "ARR");
}

/// Batch 6. I-40 passes over BNSF's Southern Transcon east of Winslow: a
/// bridge, and nothing blocks there.
#[test]
fn batch_6_i40_bridges_bnsf_in_arizona() {
    let r = rail("albuquerque_nm_us", "phoenix_az_us");
    let s = r
        .separations
        .iter()
        .find(|s| s.id == "fra:025107Y")
        .expect("fra:025107Y");
    assert!((s.at_mi - 281.73).abs() < 0.2 && !s.rail_over, "{s:?}");
    assert!(r.crossings.iter().all(|c| (c.at_mi - s.at_mi).abs() > 0.05));
}

/// Batch 6. BNSF runs beside I-40 for 15 miles in Arizona; a line beside
/// the road never blocks.
#[test]
fn batch_6_bnsf_beside_i40_in_arizona() {
    let r = rail("albuquerque_nm_us", "phoenix_az_us");
    let b = r
        .beside
        .iter()
        .find(|b| b.from_mi < 267.0 && b.to_mi > 281.0 && b.line.operator == "BNSF")
        .unwrap_or_else(|| panic!("{:?}", r.beside));
    assert!(b.line.trains_day + b.line.trains_night > 0.0);
    assert!(r
        .crossings
        .iter()
        .all(|c| c.at_mi < b.from_mi || c.at_mi > b.to_mi || c.line.operator != "BNSF"));
}

/// Batch 7. Highway 16 crosses CN's main line at grade with gates west of
/// Portage la Prairie; Transport Canada's estimate is 27.86 trains a day.
#[test]
fn batch_7_yellowhead_cn_crossing_blocks() {
    let r = rail("portage_la_prairie_mb_ca", "yorkton_sk_ca");
    let c = r
        .crossings
        .iter()
        .find(|c| c.id == "tc:13185")
        .expect("tc:13185");
    assert!((c.at_mi - 10.16).abs() < 0.2, "{c:?}");
    assert!(c.line.trains_day + c.line.trains_night > 20.0, "{c:?}");
    assert_eq!(c.line.operator, "CN");
}

/// Batch 7. The Trans-Canada crosses CPKC's main line several times
/// between Calgary and Golden, each on a bridge Transport Canada does not
/// list as a grade crossing: nothing blocks there.
#[test]
fn batch_7_trans_canada_in_the_rockies_never_blocks() {
    let r = rail("calgary_ab_ca", "golden_bc_ca");
    for mi in [63.47, 82.99, 112.0, 115.6, 119.13] {
        assert!(
            r.crossings.iter().all(|c| (c.at_mi - mi).abs() > 0.1),
            "{mi}"
        );
    }
}

fn blocks(r: &RouteRail, id: &str) -> bool {
    r.crossings
        .iter()
        .any(|c| c.id == id && c.line.trains_day + c.line.trains_night > 0.0)
}

/// Review of c1751db7. Edmonton's 82 Street crossing is on the Capital
/// Line light rail: the simulation runs no train there.
#[test]
fn a_light_rail_crossing_never_blocks() {
    for to in ["lloydminster_ab_ca", "wandering_river_ab_ca"] {
        assert!(!blocks(rail("edmonton_ab_ca", to), "tc:5272"), "{to}");
    }
}

/// Transport Canada marks both Milk River rows on Highway 4 "Remove".
#[test]
fn a_crossing_transport_canada_marks_remove_never_blocks() {
    for (a, b) in [
        ("lethbridge_ab_ca", "shelby_mt_us"),
        ("shelby_mt_us", "lethbridge_ab_ca"),
    ] {
        let r = rail(a, b);
        assert!(!blocks(r, "tc:51126") && !blocks(r, "tc:51127"), "{a}:{b}");
    }
}

/// Three real crossings the review found missing: PTH 1A at Portage la
/// Prairie (a route number with a letter), the Yellowhead at Terrace (the
/// map leaves the crossing unjoined), Highway 44 at Alcomdale (Transport
/// Canada's row names its old number, 794).
#[test]
fn the_western_canada_misses_block() {
    assert!(blocks(
        rail("portage_la_prairie_mb_ca", "winnipeg_mb_ca"),
        "tc:13168"
    ));
    for (a, b) in [
        ("terrace_bc_ca", "prince_rupert_bc_ca"),
        ("prince_rupert_bc_ca", "terrace_bc_ca"),
    ] {
        assert!(blocks(rail(a, b), "tc:14496"), "{a}:{b}");
    }
    for (a, b) in [
        ("edmonton_ab_ca", "slave_lake_ab_ca"),
        ("slave_lake_ab_ca", "edmonton_ab_ca"),
    ] {
        assert!(blocks(rail(a, b), "tc:32795"), "{a}:{b}");
    }
}

/// Batch 8. Highway 101 crosses CN's Kapuskasing line at grade with
/// flashing lights west of Timmins; Transport Canada estimates 20.86
/// trains a day.
#[test]
fn batch_8_highway_101_cn_crossing_blocks() {
    let r = rail("chapleau_on_ca", "timmins_on_ca");
    let c = r
        .crossings
        .iter()
        .find(|c| c.id == "tc:13813")
        .expect("tc:13813");
    assert!((c.at_mi - 59.64).abs() < 0.2, "{c:?}");
    assert!(c.line.trains_day + c.line.trains_night > 10.0, "{c:?}");
}

/// Review of 02303b36. Kapuskasing's city point lies on the mill's
/// private road, which crosses the yard track: a private way the leg
/// follows is never the leg's road, so no leg stops there.
#[test]
fn a_private_road_never_makes_a_crossing_block() {
    for (a, b) in [
        ("kapuskasing_on_ca", "hearst_on_ca"),
        ("hearst_on_ca", "kapuskasing_on_ca"),
        ("kapuskasing_on_ca", "cochrane_on_ca"),
        ("cochrane_on_ca", "kapuskasing_on_ca"),
    ] {
        assert!(!blocks(rail(a, b), "tc:7566"), "{a}:{b}");
    }
}

/// Dothan's crossing node is also on public Museum Avenue: the private
/// rule tests only the way the leg follows, so it keeps blocking.
#[test]
fn a_public_road_through_the_node_keeps_blocking() {
    assert!(blocks(rail("dothan_al_us", "albany_ga_us"), "fra:733686N"));
    assert!(blocks(
        rail("valdosta_ga_us", "dothan_al_us"),
        "fra:733686N"
    ));
}

/// Moncton: the legs to Prince Edward Island name the carriageway row,
/// not the off-ramp row at the same place.
#[test]
fn the_carriageway_row_wins_over_a_ramp_row() {
    for to in ["charlottetown_pe_ca", "summerside_pe_ca"] {
        let r = rail("moncton_nb_ca", to);
        assert!(blocks(r, "tc:779262"), "{to}");
        assert!(!r.crossings.iter().any(|c| c.id == "tc:49386"), "{to}");
    }
}
