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
