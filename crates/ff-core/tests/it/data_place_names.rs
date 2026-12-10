//! Town names the road speaks are names of places that still exist.
//!
//! Some corridor checkpoints were named from the USGS place list, which keeps
//! retired census names and old village sites at the same spot as the town
//! that replaced them. "Knife River", Montana was the 2010 census name for
//! Savage, so the drive said both at the same mile. A check against the
//! 2024 Census place list and the current OpenStreetMap nodes found these;
//! this keeps them from coming back with a re-bake.

use crate::data_support::world;

/// Places the map once named that are not towns now, and what is there.
const RETIRED: &[(&str, &str)] = &[
    (
        "Knife River",
        "Savage, Montana: 2010 census name, dropped in 2020",
    ),
    ("Ore'q", "Orick, California: a former Yurok village site"),
    (
        "West Side Highway",
        "Lexington, Washington: a road, not a town",
    ),
    (
        "Picnic Point-North Lynnwood",
        "split into Picnic Point and North Lynnwood for 2020",
    ),
    (
        "Lysander New Community",
        "a 1970s planned town near Radisson, New York, removed from the map",
    ),
];

fn key(name: &str) -> String {
    name.to_lowercase()
        .replace(['.', '-', '\u{2013}'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn test_no_place_is_named_after_a_town_that_is_gone() {
    let mut found = Vec::new();
    for leg in &world().legs {
        let names = leg
            .checkpoints()
            .iter()
            .map(|c| c.name.as_str())
            .chain(leg.landmarks().iter().map(|l| l.name.as_str()));
        for name in names {
            // Knife River, Minnesota (on MN 61 up the North Shore) is a real
            // place; only Montana's retired census name is wrong.
            let montana = [&leg.a, &leg.b].iter().any(|c| c.ends_with("_mt_us"));
            if name == "Knife River" && !montana {
                continue;
            }
            if let Some((_, why)) = RETIRED.iter().find(|(r, _)| *r == name) {
                found.push(format!("{}:{} names {name} ({why})", leg.a, leg.b));
            }
        }
    }
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn test_a_town_is_not_spoken_twice_under_two_spellings() {
    let mut found = Vec::new();
    for leg in &world().legs {
        for cp in leg.checkpoints() {
            if cp.checkpoint_type != "place" {
                continue;
            }
            for lm in leg.landmarks() {
                if lm.category == "village"
                    && lm.name != cp.name
                    && key(&lm.name) == key(&cp.name)
                    && (lm.at_mi - cp.at_mi).abs() <= 1.0
                {
                    found.push(format!(
                        "{}:{} {} at {} and {} at {}",
                        leg.a, leg.b, cp.name, cp.at_mi, lm.name, lm.at_mi
                    ));
                }
            }
        }
    }
    assert!(found.is_empty(), "{found:#?}");
}

/// No landmark line says "X ahead" (owner rule, 2026-11-09): a museum is
/// "Passing ...". Billboard copy is the one exception, being the board's own
/// words.
#[test]
fn no_landmark_line_says_ahead() {
    let mut found: Vec<String> = Vec::new();
    for leg in &world().legs {
        for l in leg.landmarks() {
            if l.category == "billboard_sign" {
                continue;
            }
            if l.spoken.ends_with(" ahead") || l.spoken.starts_with("Museum ahead:") {
                found.push(format!("{}:{} {}", leg.a, leg.b, l.spoken));
            }
        }
    }
    assert!(
        found.is_empty(),
        "{} lines, first {:#?}",
        found.len(),
        &found[..found.len().min(5)]
    );
}

/// A character a game voice reads in a Latin name: ASCII, Latin-1 and the
/// Latin Extended letters, combining accents, Latin Extended Additional, and
/// general punctuation.
fn readable(c: char) -> bool {
    matches!(c,
        '\u{0}'..='\u{7f}'
        | '\u{a0}'..='\u{24f}'
        | '\u{300}'..='\u{36f}'
        | '\u{1e00}'..='\u{1eff}'
        | '\u{2000}'..='\u{206f}')
}

/// No spoken name holds a script the voice cannot read (2026-11-22): Cree
/// syllabics in "ᐸᐢᒁᐤ Pasqua First Nation" came out as silence or as
/// character names. The map tools keep `name:en`, or the Latin part.
#[test]
fn no_spoken_name_holds_a_script_the_voice_cannot_read() {
    let mut found: Vec<String> = Vec::new();
    for leg in &world().legs {
        let names = leg
            .landmarks()
            .iter()
            .flat_map(|l| [l.name.as_str(), l.spoken.as_str()])
            .chain(leg.checkpoints().iter().map(|c| c.name.as_str()))
            .chain(leg.interchanges().iter().map(|i| i.name.as_str()))
            .chain(leg.toll_events().iter().map(|t| t.name.as_str()))
            .chain(leg.counties().iter().map(|c| c.name.as_str()))
            .chain(leg.state_crossings().iter().map(|s| s.place.as_str()))
            .chain(leg.stops.iter().map(|s| s.name.as_str()));
        for name in names {
            if !name.chars().all(readable) {
                found.push(format!("{}:{} {name}", leg.a, leg.b));
            }
        }
    }
    found.sort();
    found.dedup();
    assert!(
        found.is_empty(),
        "{} names: {:#?}",
        found.len(),
        &found[..found.len().min(10)]
    );
}

/// Trail passes beside the highway are not named as if the road went over
/// them (2026-11-22): "Approaching Saddleback Pass" came on Highway 1 by
/// Lake Louise for a hiking pass 3.9 km off. The map tool keeps a pass only
/// within 0.4 mile of the leg's road.
#[test]
fn a_trail_pass_beside_the_highway_is_not_named() {
    const TRAIL_PASSES: &[&str] = &["Saddleback Pass", "Balu Pass", "Firebrand Pass"];
    let mut found = Vec::new();
    for leg in &world().legs {
        for l in leg.landmarks() {
            if l.category == "mountain_pass" && TRAIL_PASSES.contains(&l.name.as_str()) {
                found.push(format!("{}:{} {}", leg.a, leg.b, l.name));
            }
        }
    }
    assert!(found.is_empty(), "{found:#?}");
}

/// No spoken name carries a slipped shift key (2026-11-22): "JIm River" was
/// read letter by letter. Only the slip is caught, a word of two capitals
/// and then lower case; McBride, DeKalb and all-capital words like "US" are
/// real spellings. ONroute is a brand.
#[test]
fn no_spoken_name_has_a_slipped_capital() {
    let slipped = |word: &str| {
        let c: Vec<char> = word.chars().collect();
        c.len() >= 3
            && c[0].is_uppercase()
            && c[1].is_uppercase()
            && c[2..].iter().all(|c| c.is_lowercase())
            && word != "ONroute"
    };
    let mut found = Vec::new();
    for leg in &world().legs {
        let names = leg
            .landmarks()
            .iter()
            .flat_map(|l| [l.name.as_str(), l.spoken.as_str()])
            .chain(leg.checkpoints().iter().map(|c| c.name.as_str()))
            .chain(leg.stops.iter().map(|s| s.name.as_str()));
        for name in names {
            if name.split(' ').any(slipped) {
                found.push(format!("{}:{} {name}", leg.a, leg.b));
            }
        }
    }
    found.sort();
    found.dedup();
    assert!(found.is_empty(), "{found:#?}");
}

/// A First Nations reserve is named without its reserve number
/// (2026-11-22): "Passing Okanagan 1" read the map's number as part of the
/// name. A number after "Lot" is a Prince Edward Island lot name and stays.
#[test]
fn no_village_is_named_with_a_reserve_number() {
    let mut found = Vec::new();
    for leg in &world().legs {
        for l in leg.landmarks() {
            if l.category != "village" {
                continue;
            }
            let Some((head, last)) = l.name.rsplit_once(' ') else {
                continue;
            };
            let digits = last.trim_end_matches(|c: char| c.is_ascii_alphabetic());
            let numbered = !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit());
            if numbered && !head.ends_with("Lot") {
                found.push(format!("{}:{} {}", leg.a, leg.b, l.name));
            }
        }
    }
    assert!(found.is_empty(), "{found:#?}");
}

/// A town across wide water with no bridge near is not named (2026-12-09):
/// Alt+3 named Hope, Alaska, 4.4 miles across Turnagain Arm from the Seward
/// Highway, and Waddington, New York, across the St. Lawrence from the 401.
/// The map tool drops a village when the line from the road to it crosses a
/// quarter mile of water and no land or bridge joins the two within four
/// miles; the border rule drops Waddington too.
#[test]
fn a_town_across_wide_water_with_no_bridge_is_not_named() {
    let across: &[(&str, &[&str])] = &[
        (
            "Hope",
            &[
                "anchorage_ak_us",
                "seward_ak_us",
                "soldotna_ak_us",
                "bear_valley_ak_us",
            ],
        ),
        (
            "Waddington",
            &["brockville_on_ca", "cornwall_on_ca", "ottawa_on_ca"],
        ),
    ];
    let mut found = Vec::new();
    for leg in &world().legs {
        for (town, ends) in across {
            if !(ends.contains(&leg.a.as_str()) && ends.contains(&leg.b.as_str())) {
                continue;
            }
            let named = leg.landmarks().iter().any(|l| l.name == *town)
                || leg.checkpoints().iter().any(|c| c.name == *town);
            if named {
                found.push(format!("{}:{} names {town}", leg.a, leg.b));
            }
        }
    }
    assert!(found.is_empty(), "{found:#?}");
}

/// A river town with a bridge close by is still named: Duncannon and
/// Marysville sit across the Susquehanna from US 22 and US 322, with the
/// Clarks Ferry Bridge between them.
#[test]
fn a_river_town_with_a_bridge_is_still_named() {
    let leg = world()
        .legs
        .iter()
        .find(|l| l.a == "state_college_pa_us" && l.b == "harrisburg_pa_us")
        .expect("State College to Harrisburg is on the map");
    for town in ["Duncannon", "Marysville"] {
        assert!(
            leg.landmarks()
                .iter()
                .any(|l| l.category == "village" && l.name == town),
            "{town} is not named on State College to Harrisburg"
        );
    }
}
