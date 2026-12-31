//! The railways on the map's legs (`corridor.rail`), checked at the ten
//! test places of `docs/train-activity-design.md`, and at checked places in
//! Saskatchewan, New Jersey, Pennsylvania and Delaware. Read from the
//! federal layers and Locomotive's export in `data/rail_export/`. Pairs 5,
//! 8, 9 and 10 are the ones that must attach no crossing.

use crate::data_support::world;
use ff_core::data::world_models::Leg;
use ff_core::sim::trains::route::{RouteRail, Warning};

fn leg(world: &'static ff_core::data::world::World, a: &str, b: &str) -> &'static Leg {
    world
        .legs
        .iter()
        .find(|l| l.a == a && l.b == b)
        .unwrap_or_else(|| panic!("no leg {a} to {b}"))
}

fn rail(leg: &Leg) -> &RouteRail {
    &leg.rail().rail
}

fn crossing_near<'a>(
    r: &'a RouteRail,
    id: &str,
    mile: f64,
) -> &'a ff_core::sim::trains::route::RouteCrossing {
    let c = r.crossings.iter().find(|c| c.id == id).unwrap_or_else(|| {
        panic!(
            "no crossing {id}: {:?}",
            r.crossings.iter().map(|c| &c.id).collect::<Vec<_>>()
        )
    });
    assert!(
        (c.at_mi - mile).abs() < 1.0,
        "{id} at {} not near {mile}",
        c.at_mi
    );
    c
}

#[test]
fn pair_1_us77_marysville_crossing_can_stop_the_truck() {
    let w = world();
    let r = rail(leg(w, "lincoln_ne_us", "junction_city_ks_us"));
    let c = crossing_near(r, "fra:813785H", 73.2);
    assert_eq!(c.warning, Warning::Gates);
    assert_eq!(c.line.trains_day + c.line.trains_night, 35.0);
    assert_eq!(c.line.speed_mph, 60.0);
    assert_eq!(c.line.operator, "UP");
}

#[test]
fn pair_2_us183_fast_train_in_a_small_town() {
    let w = world();
    let c = crossing_near(
        rail(leg(w, "kearney_ne_us", "hays_ks_us")),
        "fra:076565C",
        35.7,
    );
    assert_eq!(c.warning, Warning::Gates);
    assert_eq!(c.line.speed_mph, 79.0);
    assert_eq!(c.line.trains_day + c.line.trains_night, 8.0);
}

#[test]
fn pair_3_us275_slow_train_on_a_busy_street() {
    let w = world();
    let c = crossing_near(
        rail(leg(w, "norfolk_ne_us", "omaha_ne_us")),
        "fra:188950R",
        0.7,
    );
    assert_eq!(c.warning, Warning::Gates);
    assert_eq!(c.line.speed_mph, 10.0);
}

#[test]
fn pair_4_us20_rare_train_lights_and_bell() {
    let w = world();
    let c = crossing_near(
        rail(leg(w, "norfolk_ne_us", "sioux_city_ia_us")),
        "fra:074597B",
        41.9,
    );
    assert_eq!(c.warning, Warning::Lights);
    assert_eq!(c.line.trains_day + c.line.trains_night, 1.0);
}

#[test]
fn pair_5_us30_trains_run_beside_and_never_block() {
    let w = world();
    let r = rail(leg(w, "columbus_ne_us", "grand_island_ne_us"));
    let blocking: Vec<_> = r
        .crossings
        .iter()
        .filter(|c| (5.0..35.0).contains(&c.at_mi))
        .collect();
    assert!(
        blocking.is_empty(),
        "a crossing on US-30 between miles 5 and 35: {blocking:?}"
    );
    let covered: f64 = r
        .beside
        .iter()
        .map(|b| (b.to_mi.min(35.0) - b.from_mi.max(5.0)).max(0.0))
        .sum();
    assert!(
        covered >= 25.0,
        "only {covered} of 30 miles have the main line beside"
    );
    let main = r
        .beside
        .iter()
        .find(|b| b.from_mi < 10.0 && b.to_mi > 30.0)
        .expect("one long stretch");
    assert!(main.offset_ft < 400.0, "{}", main.offset_ft);
    assert!(
        main.side_crossings.len() >= 20,
        "{}",
        main.side_crossings.len()
    );
    assert!(main.line.trains_day + main.line.trains_night >= 20.0);
}

#[test]
fn pair_6_us30_columbus_road_bridge_over_the_track() {
    let w = world();
    let r = rail(leg(w, "columbus_ne_us", "grand_island_ne_us"));
    let s = r
        .separations
        .iter()
        .find(|s| s.id == "fra:920350G")
        .expect("920350G");
    assert!(s.at_mi < 1.0 && !s.rail_over, "{s:?}");
    assert!(r.crossings.iter().all(|c| c.at_mi > 1.0));
}

#[test]
fn pair_7_us385_track_on_a_bridge_over_the_road() {
    let w = world();
    let r = rail(leg(w, "scottsbluff_ne_us", "sidney_ne_us"));
    let s = r
        .separations
        .iter()
        .find(|s| s.id == "fra:089035A")
        .expect("089035A");
    assert!((s.at_mi - 80.4).abs() < 1.0 && s.rail_over, "{s:?}");
}

#[test]
fn pair_8_us81_side_streets_do_not_block() {
    let w = world();
    let r = rail(leg(w, "norfolk_ne_us", "grand_island_ne_us"));
    let near: Vec<_> = r
        .crossings
        .iter()
        .filter(|c| (43.5..45.2).contains(&c.at_mi))
        .collect();
    assert!(near.is_empty(), "{near:?}");
}

#[test]
fn pair_9_us385_county_roads_three_metres_away_do_not_block() {
    let w = world();
    let r = rail(leg(w, "scottsbluff_ne_us", "sidney_ne_us"));
    let near: Vec<_> = r
        .crossings
        .iter()
        .filter(|c| (62.0..64.5).contains(&c.at_mi))
        .collect();
    assert!(near.is_empty(), "{near:?}");
}

/// Pair 10 is I-80 across Nebraska, which crosses no track at grade. Legs
/// named for I-80 elsewhere can leave it: the Pennsylvania legs into State
/// College finish on US-322, which crosses R.J. Corman's line at grade.
#[test]
fn pair_10_no_i80_leg_has_a_crossing_at_grade() {
    let w = world();
    let mut bad = Vec::new();
    let in_nebraska = |l: &Leg| l.a.ends_with("_ne_us") || l.b.ends_with("_ne_us");
    for l in w
        .legs
        .iter()
        .filter(|l| l.highway == "I-80")
        .filter(|l| in_nebraska(l))
    {
        for c in &rail(l).crossings {
            bad.push(format!("{} to {}: {} at {}", l.a, l.b, c.id, c.at_mi));
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

#[test]
fn every_stored_record_lies_on_its_leg() {
    let w = world();
    for l in &w.legs {
        let r = rail(l);
        for c in &r.crossings {
            assert!(
                (0.0..=l.miles).contains(&c.at_mi),
                "{} to {}: {:?}",
                l.a,
                l.b,
                c
            );
            assert!(c.line.trains_day + c.line.trains_night > 0.0);
        }
        for b in &r.beside {
            assert!(b.from_mi < b.to_mi && b.to_mi <= l.miles + 1e-9);
        }
    }
}

/// The two crossings on the Nebraska, Kansas and Colorado Railway's Wallace
/// line. The federal layers call the line active and count a train a day,
/// and OpenStreetMap tags the track disused. A line any source calls out of
/// use carries no trains: each record stays in the layer with the reading
/// named, and the load screen drops it.
#[test]
fn crossings_on_a_line_openstreetmap_calls_disused_never_block() {
    let w = world();
    let source =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/world_source/legs");
    for (a, b, id, shard) in [
        ("colby_ks_us", "lexington_ne_us", "fra:077273J", "KS.json"),
        (
            "north_platte_ne_us",
            "colby_ks_us",
            "fra:077366D",
            "NE.json",
        ),
    ] {
        let r = rail(leg(w, a, b));
        assert!(
            r.crossings.iter().all(|c| c.id != id),
            "{id} on {a} to {b} still blocks"
        );
        let text = std::fs::read_to_string(source.join(shard)).unwrap();
        let at = text
            .find(&format!("\"id\": \"{id}\""))
            .unwrap_or_else(|| panic!("{id} is gone from {shard}: it must stay, marked"));
        let line_end = text[at..].find("\"matched\"").unwrap();
        let record = &text[at..at + line_end];
        assert!(
            record.contains(" out_of_use ") && record.contains("_railway_disused"),
            "{id} is not marked with the reading: {record}"
        );
    }
}

/// Saskatchewan, from Transport Canada's inventory: the Hwy 7 crossing of
/// CPKC's track west of Saskatoon blocks. Its row is at grade, names Hwy 7,
/// and OpenStreetMap has a level crossing within 60 m of it. The day and
/// night split is assumed, and so is the horn.
#[test]
fn saskatchewan_hwy_7_crossing_from_transport_canada_can_stop_the_truck() {
    use ff_core::sim::trains::route::{Horn, Kind};
    let w = world();
    let c = crossing_near(
        rail(leg(w, "kindersley_sk_ca", "saskatoon_sk_ca")),
        "tc:30451",
        119.3,
    );
    assert_eq!(c.warning, Warning::Lights);
    assert_eq!(c.horn, Horn::Sounded);
    assert_eq!(c.line.trains_day + c.line.trains_night, 4.0);
    assert_eq!(c.line.trains_kind, Kind::Assumed);
    assert_eq!(c.line.operator, "CPKC");
}

/// Saskatchewan: CPKC's track runs beside Hwy 11 from Saskatoon toward
/// Regina for about 40 miles. Its side crossings are on other roads and
/// never block.
#[test]
fn saskatchewan_hwy_11_track_beside_the_road_never_blocks() {
    let w = world();
    let r = rail(leg(w, "saskatoon_sk_ca", "regina_sk_ca"));
    let stretch = r
        .beside
        .iter()
        .find(|b| b.from_mi < 95.0 && b.to_mi > 125.0)
        .expect("a stretch beside Hwy 11 from about mile 90 to 132");
    assert!(stretch.offset_ft < 400.0, "{}", stretch.offset_ft);
    assert!(
        stretch.side_crossings.len() >= 20,
        "{}",
        stretch.side_crossings.len()
    );
    let blocking: Vec<_> = r
        .crossings
        .iter()
        .filter(|c| (stretch.from_mi..stretch.to_mi).contains(&c.at_mi))
        .collect();
    assert!(blocking.is_empty(), "{blocking:?}");
}

/// Saskatchewan Hwy 7 is divided where CPKC crosses it west of Rosetown.
/// Transport Canada's row tc:47561 lies by the Saskatoon-bound
/// carriageway, so only the Kindersley-bound leg met it within 60 m.
/// OpenStreetMap has a level crossing on each carriageway, so the truck
/// now stops both ways.
#[test]
fn a_divided_highway_crossing_stops_the_truck_both_ways() {
    let w = world();
    let west = crossing_near(
        rail(leg(w, "saskatoon_sk_ca", "kindersley_sk_ca")),
        "tc:47561",
        70.65,
    );
    let east = crossing_near(
        rail(leg(w, "kindersley_sk_ca", "saskatoon_sk_ca")),
        "tc:47561",
        55.27,
    );
    assert_eq!(west.warning, east.warning);
    assert_eq!(east.line.operator, west.line.operator);
}

/// Saskatchewan Hwy 10 at Fort Qu'Appelle: the federal track line meets
/// the road 72 m from the real crossing, but OpenStreetMap's level crossing
/// is 3 m from Transport Canada's row tc:12603. The crossing is placed at
/// that node and stops the truck both ways.
#[test]
fn a_crossing_placed_by_the_maps_level_crossing_stops_the_truck_both_ways() {
    let w = world();
    let north = crossing_near(
        rail(leg(w, "regina_sk_ca", "yorkton_sk_ca")),
        "tc:12603",
        44.7,
    );
    let south = crossing_near(
        rail(leg(w, "yorkton_sk_ca", "regina_sk_ca")),
        "tc:12603",
        73.3,
    );
    assert_eq!(north.warning, Warning::Lights);
    assert_eq!(south.warning, Warning::Lights);
}

/// Coffeyville: FRA's fra:672797K on E 7th Street lies 145 m off the leg.
/// Its node is on the road, but far from the record, so nothing blocks.
#[test]
fn a_record_far_from_the_maps_level_crossing_still_blocks_neither_way() {
    let w = world();
    for (from, to) in [
        ("coffeyville_ks_us", "joplin_mo_us"),
        ("joplin_mo_us", "coffeyville_ks_us"),
    ] {
        let Some(l) = w.legs.iter().find(|l| l.a == from && l.b == to) else {
            continue;
        };
        assert!(
            rail(l).crossings.iter().all(|c| c.id != "fra:672797K"),
            "{from} to {to}"
        );
    }
}

/// US-9 (River Avenue) in Lakewood NJ crosses the Delaware and Raritan
/// River Railroad at grade: FRA row 172064K, flashing lights, two trains a
/// day, paired with the map's level crossing on the same road.
#[test]
fn new_jersey_us9_crossing_can_stop_the_truck() {
    let w = world();
    let c = crossing_near(
        rail(leg(w, "toms_river_nj_us", "newark_nj_us")),
        "fra:172064K",
        10.0,
    );
    assert_eq!(c.warning, Warning::Lights);
    assert_eq!(c.line.trains_day + c.line.trains_night, 2.0);
}

/// SEPTA's track runs in a tunnel under the Vine Street Expressway (I-676)
/// at 9th Street. FRA row 592738L calls the track "RR Over", which
/// is wrong (OpenStreetMap and Locomotive's map put the track in the
/// tunnel); the map's record puts it under.
#[test]
fn the_vine_street_tunnel_runs_under_the_road() {
    let w = world();
    let r = rail(leg(w, "washington_dc_us", "philadelphia_pa_us"));
    let near: Vec<_> = r
        .separations
        .iter()
        .filter(|s| (141.4..141.9).contains(&s.at_mi))
        .collect();
    // The tunnel's track is Locomotive's alone: no federal row counts it
    // and no federal line runs with it, so the record is kept with no
    // trains and screened at load (director, 2026-12-30). Whatever is
    // left must not put the track over the road.
    assert!(near.iter().all(|s| !s.rail_over), "{near:?}");
    assert!(
        r.crossings
            .iter()
            .all(|c| !(141.4..141.9).contains(&c.at_mi)),
        "a crossing at Vine Street"
    );
}

/// I-76 crosses Norfolk Southern's Harrisburg Line on a bridge at West
/// Conshohocken. Two federal rows sit at the same point: 592871R says the
/// track is under, 515659S says over, and OpenStreetMap has I-76 on the
/// bridge. Only the right one is kept.
#[test]
fn i76_crosses_over_the_harrisburg_line() {
    let w = world();
    let r = rail(leg(w, "harrisburg_pa_us", "philadelphia_pa_us"));
    let s = r
        .separations
        .iter()
        .find(|s| s.id == "fra:592871R")
        .expect("592871R");
    assert!((s.at_mi - 99.0).abs() < 1.0 && !s.rail_over, "{s:?}");
    let wrong: Vec<_> = r
        .separations
        .iter()
        .filter(|s| (98.5..99.5).contains(&s.at_mi) && s.rail_over)
        .collect();
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// The Northeast Corridor runs beside I-95 through Bucks County, on the
/// left of a Philadelphia-bound truck. It crosses no road at grade there,
/// so nothing along the stretch can stop the truck; trains run on it, some
/// of them passenger trains.
#[test]
fn the_northeast_corridor_beside_i95_never_blocks() {
    let w = world();
    let r = rail(leg(w, "trenton_nj_us", "philadelphia_pa_us"));
    let stretch = r
        .beside
        .iter()
        .find(|b| b.left && b.from_mi < 18.0 && b.to_mi > 21.0 && b.line.speed_mph >= 100.0)
        .expect("the Northeast Corridor beside I-95 from about mile 17 to 22");
    assert!(stretch.offset_ft < 400.0, "{}", stretch.offset_ft);
    // Most of its federal rows give no through trains (FRA counts its
    // passenger trains apart), so those rows do not speak for the line:
    // its count comes from the rows that count trains.
    assert!(
        stretch.line.trains_day + stretch.line.trains_night > 0.0,
        "{:?}",
        stretch.line
    );
    let passenger = leg(w, "trenton_nj_us", "philadelphia_pa_us")
        .rail()
        .passenger
        .get(&stretch.line.segment)
        .copied();
    // Read from FRA's inventory: the Corridor carries passenger trains in
    // the hundreds a day.
    assert!(passenger.is_some_and(|p| p >= 100.0), "{passenger:?}");
    let blocking: Vec<_> = r
        .crossings
        .iter()
        .filter(|c| (stretch.from_mi..stretch.to_mi).contains(&c.at_mi))
        .collect();
    assert!(blocking.is_empty(), "{blocking:?}");
}

/// US-40 (Harding Highway) crosses a line at grade at FRA row 586526U,
/// whose own count is 0 by day and 0 by night: it never stops the truck,
/// whatever the line's count.
#[test]
fn a_crossing_whose_own_row_counts_no_trains_never_blocks() {
    let w = world();
    for (a, b) in [
        ("toms_river_nj_us", "vineland_nj_us"),
        ("vineland_nj_us", "atlantic_city_nj_us"),
    ] {
        let r = rail(leg(w, a, b));
        assert!(
            r.crossings.iter().all(|c| c.id != "fra:586526U"),
            "{a} to {b}"
        );
    }
}

/// The Wilmington and Western is a heritage railroad. Locomotive's map
/// calls it heritage and OpenStreetMap tags it usage=tourism, so no
/// simulated train runs on it: neither its crossing of DE 41 nor of DE 48
/// on Lancaster Pike stops the truck, though the federal rows count two
/// trains a day.
#[test]
fn the_wilmington_and_western_heritage_line_never_blocks() {
    let w = world();
    let r = rail(leg(w, "lancaster_pa_us", "wilmington_de_us"));
    let on_it: Vec<_> = r
        .crossings
        .iter()
        .filter(|c| c.id == "fra:140760B" || c.id == "fra:140742D")
        .collect();
    assert!(on_it.is_empty(), "{on_it:?}");
}

/// The Nebraska Central branch that US-30 crosses at FRA row 815628W, east
/// of Grand Island, carries freight alone: FRA states no passenger trains
/// there, so the line has none.
#[test]
fn a_freight_branch_has_no_passenger_trains() {
    let w = world();
    let l = leg(w, "columbus_ne_us", "grand_island_ne_us");
    let c = crossing_near(rail(l), "fra:815628W", 40.3);
    assert_eq!(c.line.operator, "NCRC");
    assert_eq!(l.rail().passenger.get(&c.line.segment), None);
}

/// The Toms River to Vineland leg ends at Vineland's city point, 20 m east
/// of the Millville track on Landis Avenue, and never crosses it: no
/// crossing is attached at its end (fra:586342U was, by nearness alone).
/// The Carneys Point leg leaves Landis Avenue short of the track too, and
/// Landis Avenue is not divided there, so the row is not its crossing
/// either.
#[test]
fn a_leg_that_ends_short_of_the_track_has_no_crossing_there() {
    let w = world();
    let r = rail(leg(w, "toms_river_nj_us", "vineland_nj_us"));
    let end: Vec<_> = r.crossings.iter().filter(|c| c.at_mi > 68.0).collect();
    assert!(end.is_empty(), "{end:?}");
    let r = rail(leg(w, "carneys_point_nj_us", "vineland_nj_us"));
    assert!(
        r.crossings.iter().all(|c| c.id != "fra:586342U"),
        "{:?}",
        r.crossings
    );
}

/// DE 41 at the Wilmington and Western: the row stands where the leg's
/// line crosses the map's own track (the heritage line the map's level
/// crossing is on), and is kept out of use, so the load screen drops it.
/// Read from the stored leg.
#[test]
fn the_de_41_crossing_is_placed_by_the_maps_level_crossing() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../data/world_source/legs/PA.json");
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let leg = v["legs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["from"] == "lancaster_pa_us" && l["to"] == "wilmington_de_us")
        .expect("the Lancaster to Wilmington leg");
    let c = leg["corridor"]["rail"]["crossings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "fra:140760B")
        .expect("fra:140760B stored");
    let at = c["at_mi"].as_f64().unwrap();
    assert!((at - 41.88).abs() < 0.05, "{at}");
    let line = c["line"].as_str().unwrap();
    assert!(line.starts_with("ovs:d7bfd15d"), "{c}");
    assert!(line.contains(" out_of_use "), "{c}");
}

/// US-183 in Holdrege crosses BNSF's Hastings subdivision, which Amtrak's
/// California Zephyr runs on: FRA reads 2 passenger trains a day there,
/// inside the 8 through trains. The crossing blocks, on a shared line,
/// with its passenger trains counted once.
#[test]
fn a_crossing_on_an_intercity_line_blocks_with_its_passenger_trains() {
    let w = world();
    let l = leg(w, "kearney_ne_us", "hays_ks_us");
    let c = crossing_near(rail(l), "fra:076565C", 35.7);
    assert_eq!(c.line.traffic, ff_core::sim::trains::route::Traffic::Shared);
    assert_eq!(c.line.trains_day + c.line.trains_night, 8.0);
    assert_eq!(l.rail().passenger.get(&c.line.segment), Some(&2.0));
}

/// FRA counts passenger trains inside the through count, so no stored line
/// may say more passenger trains than trains in all. The Corridor once read
/// 8 and 8 with 173 passenger trains.
#[test]
fn no_stored_line_has_more_passenger_trains_than_trains() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/world_source/legs");
    let mut lines = 0;
    let mut bad = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        for leg in v["legs"].as_array().into_iter().flatten() {
            let rail = &leg["corridor"]["rail"];
            let mut texts: Vec<String> = Vec::new();
            for c in rail["crossings"].as_array().into_iter().flatten() {
                texts.push(c["line"].as_str().unwrap_or_default().to_string());
            }
            for s in rail["separations"].as_array().into_iter().flatten() {
                let t = s.as_str().unwrap_or_default();
                texts.push(t.splitn(5, ' ').nth(4).unwrap_or_default().to_string());
            }
            for b in rail["beside"].as_array().into_iter().flatten() {
                let t = b.as_str().unwrap_or_default();
                texts.push(t.split(" | ").nth(1).unwrap_or_default().to_string());
            }
            for t in texts {
                lines += 1;
                let num = |k: &str| {
                    t.split(' ')
                        .find_map(|w| w.strip_prefix(k))
                        .and_then(|x| x.parse::<f64>().ok())
                };
                if let Some(p) = num("passenger=") {
                    let total = num("day=").unwrap_or(0.0) + num("night=").unwrap_or(0.0);
                    if p > total {
                        bad.push(format!("{}: {t}", path.display()));
                    }
                }
            }
        }
    }
    assert!(lines > 1000, "only {lines} line strings read");
    assert!(bad.is_empty(), "{bad:#?}");
}
