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
/// for 13 miles; no crossing at grade on the leg.
#[test]
fn batch_1_union_pacific_beside_i80_never_blocks() {
    let r = rail("rock_springs_wy_us", "cheyenne_wy_us");
    let b = r
        .beside
        .iter()
        .find(|b| b.from_mi < 5.0 && b.to_mi > 15.0 && b.line.operator == "UP")
        .unwrap_or_else(|| panic!("{:?}", r.beside));
    assert!(b.line.trains_day + b.line.trains_night >= 40.0);
    assert!(r.crossings.is_empty(), "{:?}", r.crossings);
}
