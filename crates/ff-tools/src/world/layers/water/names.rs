//! Reading a mapped water name: the half a voice says, and the names that
//! are map labels, works or landforms rather than water.

use ff_core::data::water_names::{article_from_name, is_french};

/// A map name as a voice should read it: a mapper's note in brackets
/// dropped ("San Francisco Bay (estuarial)"), and a name signed in two
/// languages ("Shemogue Harbour / Havre de Shemogue") read in the half with
/// an English kind word, else the first.
pub fn water_name(name_in: &str) -> String {
    // Bracketed text anywhere is a mapper's note ("Leith (Little Burnt)
    // River", "San Francisco Bay (estuarial)").
    let mut name = String::with_capacity(name_in.len());
    let mut depth = 0usize;
    for ch in name_in.chars() {
        match ch {
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            _ if depth == 0 => name.push(ch),
            _ => {}
        }
    }
    let mut name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    // Two names in one tag ("Kerr Lake;Buggs Island Lake", "Shemogue
    // Harbour / Havre de Shemogue"): the first with an English kind word,
    // else the first.
    if name.contains(" / ") || name.contains(';') {
        let halves: Vec<&str> = name
            .split(" / ")
            .flat_map(|h| h.split(';'))
            .map(str::trim)
            .filter(|h| !h.is_empty())
            .collect();
        let english = halves
            .iter()
            .find(|h| !is_french(h) && article_from_name(h).is_some())
            .unwrap_or(&halves[0]);
        name = english.to_string();
    }
    name.trim().to_string()
}

/// Misspelled kind words seen on the map: a name that holds one is read as
/// unnamed rather than said wrong.
const MISSPELT: &[&str] = &[
    "resevoir",
    "reservior",
    "resivoir",
    "resevior",
    "resovoir",
    "cuttoff",
];

/// Words that name a structure or works, not water (director, 2026-12-09):
/// water in a pipe under the road, or a works pond. Anywhere in the name.
const WORKS: &[&str] = &[
    "tunnel", "conduit", "culvert", "tube", "pipe", "siphon", "basin", "plant",
];

/// Words that name a landform (director, 2026-12-09): a waterway line
/// called "Wildcat Canyon" is mostly a dry canyon.
const LANDFORM: &[&str] = &[
    "canyon", "hollow", "gulch", "gully", "ravine", "coulee", "draw", "wash", "glade", "bed",
    "swamp",
];

fn name_words(name: &str) -> Vec<String> {
    name.to_lowercase()
        .split(|c: char| c.is_whitespace() || c == '-')
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Whether a name is a structure's or works' ("Junction Creek Box
/// Culvert", "Desert Basin", "Columbia Canal Power Plan", "Pond No. 2").
pub fn is_works(name: &str) -> bool {
    let low = name.to_lowercase();
    let words = name_words(name);
    words.iter().any(|w| WORKS.contains(&w.as_str()))
        || low.contains("power plan")
        || name.contains('#')
        || words.iter().any(|w| w == "no.")
}

/// Whether a name is a landform's: its last word is one ("Wildcat
/// Canyon", "Black River Swamp"; not "Bear Swamp River").
pub fn is_landform(name: &str) -> bool {
    name_words(name)
        .last()
        .is_some_and(|w| LANDFORM.contains(&w.as_str()))
}

/// French joining words: a name that holds one reads as French ("Canal de
/// Chambly") even with no French water word.
const FRENCH_PARTICLES: &[&str] = &["de", "du", "des", "d'", "aux"];

pub(super) fn reads_french(name: &str) -> bool {
    is_french(name)
        || name
            .to_lowercase()
            .split(|c: char| c.is_whitespace() || c == '-')
            .any(|w| FRENCH_PARTICLES.contains(&w) || w.starts_with("d'"))
}

/// Whether a name is one a voice should say (director, 2026-12-09). A
/// number ("Pool B", "Lock Canal 14", "Broseco Lake Number 1"), a tail
/// after a dash ("... - middle basin"), a misspelt kind word, or a works
/// label ("Chester Flood Control Ditch") reads as a map label, not a name,
/// so the water is unnamed: it still plays.
pub fn sayable(name: &str) -> bool {
    let low = name.to_lowercase();
    let words: Vec<&str> = name.split_whitespace().collect();
    !name.is_empty()
        && !name.chars().any(|c| c.is_ascii_digit())
        && !name.contains(" - ")
        && !name.contains(" \u{2013} ")
        && !words.iter().any(|w| w.to_lowercase() == "number")
        && !words
            .iter()
            .skip(1)
            .any(|w| w.len() == 1 && w.chars().all(|c| c.is_ascii_uppercase()))
        && !MISSPELT.iter().any(|m| low.contains(m))
        && !low.contains("flood control")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_reads_as_a_voice_should_say_it() {
        assert_eq!(
            water_name("San Francisco Bay (estuarial)"),
            "San Francisco Bay"
        );
        assert_eq!(
            water_name("Shemogue Harbour / Havre de Shemogue"),
            "Shemogue Harbour"
        );
        assert_eq!(
            water_name("Havre de Cocagne / Cocagne Harbour"),
            "Cocagne Harbour"
        );
        assert_eq!(water_name("Lac Unique / Lac Seul"), "Lac Unique");
        assert_eq!(water_name("Kerr Lake;Buggs Island Lake"), "Kerr Lake");
        assert_eq!(water_name("Leith (Little Burnt) River"), "Leith River");
        assert_eq!(water_name("Saddle (Burnt) River"), "Saddle River");
        assert_eq!(water_name("Á:gùntà:vàu; Washita River"), "Washita River");
    }

    #[test]
    fn works_and_landforms_are_told_apart() {
        for works in [
            "Park River Conduit",
            "Junction Creek Box Culvert",
            "Desert Basin",
            "Columbia Canal Power Plan",
            "Pond No. 2",
        ] {
            assert!(is_works(works), "{works}");
        }
        assert!(!is_works("Rouchleau Pit"));
        assert!(is_landform("Wildcat Canyon"));
        assert!(is_landform("Indian Bend Wash"));
        assert!(!is_landform("Kenduskeag Stream"));
        assert!(!is_landform("Bear Swamp River"));
        assert!(is_landform("Black River Swamp"));
    }

    #[test]
    fn map_labels_are_not_names() {
        for label in [
            "Pool B",
            "Lock Canal 14",
            "Lee Hall Resevoir - middle basin",
            "Broseco Lake Number 1",
            "Chester Flood Control Ditch",
            "Six Mile Cuttoff",
            "",
        ] {
            assert!(!sayable(label), "{label}");
        }
        for name in [
            "Lake Pontchartrain",
            "Rivière Blanche",
            "Golden Gate",
            "A Lake",
        ] {
            assert!(sayable(name), "{name}");
        }
    }
}
