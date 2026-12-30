//! Separations at one place, from three real places in the NJ/PA run
//! (2026-12-30), rebuilt by hand around the synthetic road of `tests.rs`
//! (latitude 0.5, longitude 0.50 to 0.60, "Synthetic Highway 1", which
//! stands for the leg's road).

use serde_json::json;

use super::export::{read_region, Confidence, Export};
use super::matching::{match_leg, Index, LegRail};
use super::roads::RoadAt;
use crate::world::layers::Route;
use crate::world::osm::geo::{LegLine, M_PER_MI};

fn road() -> Route {
    let pts: Vec<(f64, f64)> = (0..=100).map(|i| (0.5, 0.50 + i as f64 * 0.001)).collect();
    let line = LegLine::new(pts);
    let miles = line.length_m() / M_PER_MI;
    Route::new(&line, miles)
}

fn highway_one(_: f64) -> RoadAt {
    let mut r = RoadAt::default();
    r.add_name("Synthetic Highway 1");
    r
}

/// A track across the road at `lon`, carrying freight.
fn track(id: &str, lon: f64) -> serde_json::Value {
    json!({"t":"segment","id":id,"region":"US-ZZ","line":[[0.49,lon],[0.51,lon]],
           "traffic":"freight","usage":"main","tracks":1,"source":{"key":"t","id":id},
           "verified":"2026-12-30","confidence":"read","licence":"public-domain"})
}

/// A separation record on `seg`, `north_m` up the track from the road.
fn record(
    id: &str,
    seg: &str,
    lon: f64,
    north_m: f64,
    position: &str,
    road: &str,
) -> serde_json::Value {
    json!({"t":"crossing","id":id,"region":"US-ZZ","lat":0.5 + north_m / 111_319.5,"lon":lon,
           "segment":seg,"at_m":0,"position":position,"access":"public","purpose":"highway",
           "road":{"name":road,"ref":null,"class":null,"osm_way":null},
           "warning":[],"horn":"unknown","source":{"key":"t","id":id},
           "verified":"2026-12-30","confidence":"read","licence":"public-domain"})
}

fn run(lines: &[serde_json::Value], derive: bool) -> LegRail {
    let mut e = Export::default();
    let text = lines
        .iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    read_region("US-ZZ", &text, &mut e);
    assert!(e.refused.is_empty(), "{:?}", e.refused);
    e.derive_separations = derive;
    match_leg(&Index::new(&e), &road(), &highway_one)
}

fn verdict<'a>(out: &'a LegRail, id: &str) -> (&'a str, &'a str) {
    let row = out
        .rows
        .iter()
        .find(|r| r.id == id)
        .unwrap_or_else(|| panic!("{id}: {:#?}", out.rows));
    (row.verdict, row.reason.as_str())
}

/// I-476 at the C&F Secondary: Locomotive's record says the track is on a
/// bridge and names the Turnpike, 63 m from the leg's line. It used to be
/// left off, and the road-over guess took its place.
#[test]
fn a_separation_naming_the_legs_road_links_within_150_m_and_replaces_the_guess() {
    let out = run(
        &[
            track("c_and_f", 0.55),
            record(
                "ovx:cf",
                "c_and_f",
                0.55,
                100.0,
                "rail_over",
                "Synthetic Highway 1",
            ),
        ],
        true,
    );
    let here: Vec<(&str, bool, Confidence)> = out
        .separations
        .iter()
        .map(|s| (s.id.as_str(), s.rail_over, s.kind))
        .collect();
    assert_eq!(
        here,
        vec![("ovx:cf", true, Confidence::Read)],
        "{:#?}",
        out.rows
    );
    // A record 100 m off that names another road keeps the 60 m rule.
    let out = run(
        &[
            track("c_and_f", 0.55),
            record("ovx:cf", "c_and_f", 0.55, 100.0, "rail_over", "Eck Road"),
        ],
        true,
    );
    assert_eq!(verdict(&out, "ovx:cf").0, "left off");
    // And nothing is guessed in its place.
    assert!(out.separations.is_empty(), "{:#?}", out.separations);
}

/// I-76 over the NS Harrisburg Line: one federal record says the track is
/// over and names "SR 0076 / SCHUYLKILL"; a second federal record and
/// Locomotive's record name the leg's road and say the track is under.
#[test]
fn a_record_naming_another_road_gives_way_and_id_order_never_decides() {
    let out = run(
        &[
            track("harl", 0.55),
            record(
                "fra:515659S",
                "harl",
                0.55,
                12.0,
                "rail_over",
                "SR 0076 / SCHUYLKILL",
            ),
            record(
                "fra:592871R",
                "harl",
                0.55,
                8.0,
                "rail_under",
                "Synthetic Highway 1",
            ),
            record(
                "ovx:harl",
                "harl",
                0.55,
                6.0,
                "rail_under",
                "Synthetic Highway 1",
            ),
        ],
        false,
    );
    let here: Vec<(&str, bool)> = out
        .separations
        .iter()
        .map(|s| (s.id.as_str(), s.rail_over))
        .collect();
    assert_eq!(here, vec![("fra:592871R", false)]);
    assert_eq!(verdict(&out, "fra:515659S").0, "left off");
    assert!(verdict(&out, "fra:515659S")
        .1
        .starts_with("names another road"));

    // Two sources, one each way, and no third: kept, which-on-top assumed.
    let out = run(
        &[
            track("harl", 0.55),
            record(
                "fra:515659S",
                "harl",
                0.55,
                12.0,
                "rail_over",
                "Synthetic Highway 1",
            ),
            record(
                "ovx:harl",
                "harl",
                0.55,
                6.0,
                "rail_under",
                "Synthetic Highway 1",
            ),
        ],
        false,
    );
    assert_eq!(out.separations.len(), 1);
    assert_eq!(out.separations[0].kind, Confidence::Assumed);
    assert_eq!(verdict(&out, "ovx:harl").0, "conflict");
    assert!(verdict(&out, out.separations[0].id.as_str())
        .1
        .contains("no third reading"));

    // A third reading settles it: the side two sources take wins.
    let mut lines = vec![
        track("harl", 0.55),
        record(
            "fra:515659S",
            "harl",
            0.55,
            12.0,
            "rail_over",
            "Synthetic Highway 1",
        ),
        record(
            "ovx:harl",
            "harl",
            0.55,
            6.0,
            "rail_under",
            "Synthetic Highway 1",
        ),
    ];
    lines.push(record(
        "tc:9",
        "harl",
        0.55,
        4.0,
        "rail_under",
        "Synthetic Highway 1",
    ));
    let out = run(&lines, false);
    let here: Vec<(&str, bool, Confidence)> = out
        .separations
        .iter()
        .map(|s| (s.id.as_str(), s.rail_over, s.kind))
        .collect();
    assert_eq!(here, vec![("tc:9", false, Confidence::Read)]);
    assert_eq!(verdict(&out, "fra:515659S").0, "conflict");
}

/// Morris Avenue at I-80: a federal record for Morris Avenue, 43 m off,
/// says the track is over; the federal record for I-80 says it is under.
#[test]
fn a_federal_record_for_another_road_gives_way_to_the_one_for_the_legs_road() {
    let out = run(
        &[
            track("dover", 0.55),
            record(
                "fra:266341E",
                "dover",
                0.55,
                43.0,
                "rail_over",
                "MORRIS AVE",
            ),
            record(
                "fra:172487K",
                "dover",
                0.55,
                0.0,
                "rail_under",
                "Synthetic Highway 1",
            ),
        ],
        false,
    );
    let here: Vec<(&str, bool)> = out
        .separations
        .iter()
        .map(|s| (s.id.as_str(), s.rail_over))
        .collect();
    assert_eq!(here, vec![("fra:172487K", false)]);
    let (v, why) = verdict(&out, "fra:266341E");
    assert_eq!(
        (v, why),
        (
            "left off",
            "names another road; fra:172487K names the leg's road"
        )
    );
}

/// A read separation and a crossing at grade within 0.03 mi of each other:
/// on the same track the crossing gives way and is listed as a conflict;
/// on another track (a bridge over a second line beside a level crossing)
/// both stand.
#[test]
fn a_separation_drops_a_crossing_only_on_the_same_track() {
    let at_grade = |id: &str, seg: &str, lon: f64| {
        let mut v = record(id, seg, lon, 5.0, "at_grade", "Synthetic Highway 1");
        v["warning"] = json!(["gates", "lights", "bell"]);
        v
    };
    // One track: the federal crossing and a bridge record on it.
    let same = run(
        &[
            track("t1", 0.55),
            at_grade("fra:x", "t1", 0.55),
            record(
                "fra:b",
                "t1",
                0.5503,
                5.0,
                "rail_over",
                "Synthetic Highway 1",
            ),
        ],
        false,
    );
    assert!(same.crossings.is_empty(), "{:#?}", same.crossings);
    assert_eq!(verdict(&same, "fra:x").0, "conflict");
    // Two tracks 20 m apart: the crossing on one, the bridge on the other.
    let two = run(
        &[
            track("t1", 0.55),
            track("t2", 0.5502),
            at_grade("fra:x", "t1", 0.55),
            record(
                "fra:b",
                "t2",
                0.5502,
                5.0,
                "rail_over",
                "Synthetic Highway 1",
            ),
        ],
        false,
    );
    assert_eq!(two.crossings.len(), 1, "{:#?}", two.rows);
    assert_eq!(two.separations.len(), 1, "{:#?}", two.rows);
    assert_eq!(verdict(&two, "fra:x").0, "crossing");
}

/// Two kinds of record from Locomotive's export, `ovx` and `ovc`, are one
/// source: against one federal record they do not outvote it, so which is
/// on top is stored as assumed with the conflict named.
#[test]
fn records_from_one_dataset_are_one_vote() {
    let out = run(
        &[
            track("t1", 0.55),
            record(
                "fra:u",
                "t1",
                0.55,
                5.0,
                "rail_under",
                "Synthetic Highway 1",
            ),
            record("ovx:o", "t1", 0.55, 8.0, "rail_over", "Synthetic Highway 1"),
            record(
                "ovc:o",
                "t1",
                0.55,
                11.0,
                "rail_over",
                "Synthetic Highway 1",
            ),
        ],
        false,
    );
    assert_eq!(out.separations.len(), 1, "{:#?}", out.rows);
    let kept = &out.separations[0];
    assert_eq!(kept.id, "fra:u");
    assert_eq!(kept.kind, Confidence::Assumed);
    assert!(verdict(&out, "fra:u").1.contains("no third reading"));
    assert_eq!(
        super::settle::dataset_of("ovx:1"),
        super::settle::dataset_of("ovc:1")
    );
    assert_eq!(super::settle::dataset_of("d:ovs:1"), "Locomotive export");
}
