//! Canadian street labels say a route number the way the province signs it.
//!
//! The street bake labels a street "{name} ({ref})". A US ref carries its
//! own word ("Main Street (US 20)"); a Canadian one is often a bare number
//! ("Boulevard Pierre-Ouellet (138)", "Dundas Street (2)"), which a screen
//! reader says as a stray number. At load, each bare number is named with
//! the exit lines' rule, [`provincial_route`], so streets and exits say one
//! thing:
//!
//! - a number the rule names takes its word: "(Route 138)";
//! - a number the street's own name already says is said once: "Highway 2
//!   (2)" is "Highway 2";
//! - a number the rule cannot name is dropped from a named street, since
//!   most of those are county and regional roads, and calling one a
//!   highway would be false: "Stevenson Road South (53)" is "Stevenson Road
//!   South";
//! - a label that is only a number the rule cannot name stays as read.
//!
//! The same label inside a stored sentence ("Use Boulevard Pierre-Ouellet
//! (138) for the facility approach.") changes with it.
//!
//! Then, on both sides of the border, refs that carry their own letters
//! ("OR 99", "SR 17", "NB 144") are said as words by
//! [`super::route_words`], and one the street's name already says is said
//! once: "Highway 99 (OR 99)" is "Highway 99". A bare number on a US street
//! stays as read. The stored data and the baked container keep the labels as
//! the bake read them; Owner ruling 2026-12-09.

use indexmap::IndexMap;

use super::national_network::city_key_state_country;
use super::route_words::{spoken_ref_list, spoken_refs_in_parentheses};
use super::world_models::{
    provincial_route, FacilityApproach, LocalApproach, LocalGeometry, LocalGeometrySegment,
};

/// A bare route number: digits with at most one capital letter after them
/// ("138", "1A", "97C").
fn is_bare_number(chunk: &str) -> bool {
    let digits = chunk.trim_end_matches(|c: char| c.is_ascii_uppercase());
    !digits.is_empty()
        && chunk.len() - digits.len() <= 1
        && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Byte offsets of every whole-word `needle` in `haystack`: no letter or
/// digit touches it on either side.
fn whole_word_matches(haystack: &str, needle: &str) -> Vec<usize> {
    if needle.is_empty() {
        return Vec::new();
    }
    haystack
        .match_indices(needle)
        .filter(|(at, _)| {
            let before = haystack[..*at].chars().next_back();
            let after = haystack[at + needle.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
        .map(|(at, _)| at)
        .collect()
}

/// `label` with its bare route numbers named for `province` (a code or an
/// English name). See the module docs for the four outcomes.
pub fn canadian_street_label(province: &str, label: &str) -> String {
    if let Some((name, refs)) = label
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" ("))
        .filter(|(name, refs)| !name.trim().is_empty() && !refs.contains(['(', ')']))
    {
        let chunks: Vec<&str> = refs.split(';').map(str::trim).collect();
        if !chunks.iter().any(|c| is_bare_number(c)) {
            return label.to_string();
        }
        let kept: Vec<String> = chunks
            .iter()
            .filter_map(|chunk| {
                if !is_bare_number(chunk) {
                    Some(chunk.to_string())
                } else if !whole_word_matches(name, chunk).is_empty() {
                    None
                } else {
                    provincial_route(province, chunk)
                }
            })
            .collect();
        return if kept.is_empty() {
            name.to_string()
        } else {
            format!("{name} ({})", kept.join(";"))
        };
    }
    let chunks: Vec<&str> = label.split(';').map(str::trim).collect();
    if !label.trim().is_empty() && chunks.iter().all(|c| is_bare_number(c)) {
        return chunks
            .iter()
            .map(|chunk| provincial_route(province, chunk).unwrap_or_else(|| chunk.to_string()))
            .collect::<Vec<_>>()
            .join(";");
    }
    label.to_string()
}

/// `label` as a street in `state` (a state or province code) says it: a
/// Canadian bare number named (see [`canadian_street_label`]), then each
/// lettered ref said as words.
pub fn street_label(state: &str, canadian: bool, label: &str) -> String {
    // Most streets carry no route number at all.
    if !label.bytes().any(|b| b.is_ascii_digit()) {
        return label.to_string();
    }
    let label = if canadian {
        canadian_street_label(state, label)
    } else {
        label.to_string()
    };
    lettered_street_label(state, &label).unwrap_or(label)
}

/// `label` with its lettered refs said as words; None when nothing changes.
fn lettered_street_label(state: &str, label: &str) -> Option<String> {
    if let Some((name, refs)) = label
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" ("))
        .filter(|(name, refs)| !name.trim().is_empty() && !refs.contains(['(', ')']))
    {
        let refs = spoken_refs_in_parentheses(state, name, refs)?;
        return Some(if refs.is_empty() {
            name.to_string()
        } else {
            format!("{name} ({refs})")
        });
    }
    spoken_ref_list(state, label)
}

/// `sentence` with every whole-word `old` label replaced by `new`.
fn replace_label(sentence: &str, old: &str, new: &str) -> String {
    let matches = whole_word_matches(sentence, old);
    if matches.is_empty() {
        return sentence.to_string();
    }
    let mut out = String::with_capacity(sentence.len() + 16);
    let mut from = 0;
    for at in matches {
        out.push_str(&sentence[from..at]);
        out.push_str(new);
        from = at + old.len();
    }
    out.push_str(&sentence[from..]);
    out
}

/// The state or province code of a city key (`baie_comeau_qc_ca` is "QC",
/// `eugene_or_us` "OR"), and whether it is Canadian.
fn state_of_city(city_key: &str) -> Option<(String, bool)> {
    let (state, country) = city_key_state_country(city_key)?;
    Some((state.to_ascii_uppercase(), matches!(country, "ca")))
}

fn name_segments(state: &(String, bool), segments: &mut [LocalGeometrySegment]) {
    for segment in segments {
        let named = street_label(&state.0, state.1, &segment.road);
        if named != segment.road {
            segment.cue = replace_label(&segment.cue, &segment.road, &named);
            segment.road = named;
        }
    }
}

/// Name the route numbers in every facility approach: its road, its street
/// chain and each chain from a ramp terminal.
pub(crate) fn name_facility_approaches(approaches: &mut IndexMap<String, FacilityApproach>) {
    for approach in approaches.values_mut() {
        let Some(state) = state_of_city(&approach.city) else {
            continue;
        };
        approach.approach_road = street_label(&state.0, state.1, &approach.approach_road);
        name_segments(&state, &mut approach.segments);
        for chain in approach
            .exit_chains
            .iter_mut()
            .chain(&mut approach.departure)
        {
            name_segments(&state, &mut chain.segments);
        }
    }
}

/// Name the route numbers in every local approach: its road and the
/// sentences that say it.
pub(crate) fn name_local_approaches(approaches: &mut IndexMap<String, LocalApproach>) {
    for approach in approaches.values_mut() {
        let Some(state) = state_of_city(&approach.city) else {
            continue;
        };
        let named = street_label(&state.0, state.1, &approach.road);
        if named != approach.road {
            for sentence in &mut approach.turn_segments {
                *sentence = replace_label(sentence, &approach.road, &named);
            }
            approach.road = named;
        }
    }
}

/// Name the route numbers in every local street chain.
pub(crate) fn name_local_geometries(geometries: &mut IndexMap<String, LocalGeometry>) {
    for geometry in geometries.values_mut() {
        if let Some(state) = state_of_city(&geometry.city) {
            name_segments(&state, &mut geometry.segments);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_province_names_or_drops_a_bare_street_number() {
        let table = [
            // A number the province's rule names takes its word.
            (
                "QC",
                "Boulevard Pierre-Ouellet (138)",
                "Boulevard Pierre-Ouellet (Route 138)",
            ),
            (
                "QC",
                "Boulevard Industriel (20)",
                "Boulevard Industriel (A-20)",
            ),
            ("NB", "Main Street (2)", "Main Street (Route 2)"),
            (
                "PE",
                "Riverside Drive (1;TCH)",
                "Riverside Drive (Route 1;TCH)",
            ),
            ("NL", "Kenmount Road (1)", "Kenmount Road (Route 1)"),
            ("NS", "Prince Street (4)", "Prince Street (Trunk 4)"),
            ("ON", "Falls Avenue (420)", "Falls Avenue (Highway 420)"),
            ("MB", "Main Street (9)", "Main Street (Highway 9)"),
            (
                "SK",
                "1st Avenue Southeast (2)",
                "1st Avenue Southeast (Highway 2)",
            ),
            ("AB", "2 Street West (873)", "2 Street West (Highway 873)"),
            ("BC", "Fraser Highway (1A)", "Fraser Highway (Highway 1A)"),
            ("YT", "Two Mile Hill (1)", "Two Mile Hill (Highway 1)"),
            (
                "NT",
                "Yellowknife Highway (3)",
                "Yellowknife Highway (Highway 3)",
            ),
            // A lettered number keeps its letter.
            (
                "BC",
                "Okanagan Highway (97C)",
                "Okanagan Highway (Highway 97C)",
            ),
            // A number the rule cannot name is dropped from a named street.
            ("ON", "Stevenson Road South (53)", "Stevenson Road South"),
            ("MB", "Range Road (200)", "Range Road"),
            (
                "ON",
                "Victoria Street North (7;RR 55)",
                "Victoria Street North (RR 55)",
            ),
            // A number the name already says is said once.
            ("ON", "Highway 2 (2)", "Highway 2"),
            ("QC", "Route 122 (122)", "Route 122"),
            ("ON", "Highway 11/17 (11;17)", "Highway 11/17"),
            ("SK", "2 Avenue West (2;3)", "2 Avenue West (Highway 3)"),
            // A label that is only a number.
            ("QC", "132", "Route 132"),
            ("AB", "43", "Highway 43"),
            ("ON", "37", "37"),
            // Refs with their own letters, and streets with no ref, stay.
            ("NB", "Roy Avenue (NB 144)", "Roy Avenue (NB 144)"),
            ("NS", "Bell Road (102 IN)", "Bell Road (102 IN)"),
            ("AB", "14 Street NW", "14 Street NW"),
            ("ON", "", ""),
        ];
        for (province, label, spoken) in table {
            assert_eq!(
                canadian_street_label(province, label),
                spoken,
                "{province}: {label}"
            );
        }
    }

    #[test]
    fn a_label_in_a_sentence_changes_with_the_label() {
        let mut segments = vec![LocalGeometrySegment {
            road: "Boulevard Pierre-Ouellet (138)".into(),
            cue: "Use Boulevard Pierre-Ouellet (138) for the facility approach.".into(),
            ..Default::default()
        }];
        name_segments(&("QC".into(), true), &mut segments);
        assert_eq!(segments[0].road, "Boulevard Pierre-Ouellet (Route 138)");
        assert_eq!(
            segments[0].cue,
            "Use Boulevard Pierre-Ouellet (Route 138) for the facility approach."
        );
        let mut bare = vec![LocalGeometrySegment {
            road: "132".into(),
            cue: "Turn left onto 132.".into(),
            ..Default::default()
        }];
        name_segments(&("QC".into(), true), &mut bare);
        assert_eq!(bare[0].cue, "Turn left onto Route 132.");
    }

    #[test]
    fn a_us_label_does_not_change() {
        let mut approaches = IndexMap::new();
        let us = LocalApproach {
            city: "eugene_or_us".into(),
            road: "Main Street (20)".into(),
            turn_segments: vec!["Use Main Street (20) for the local approach.".into()],
            ..Default::default()
        };
        approaches.insert("facility:x".to_string(), us.clone());
        let ca = LocalApproach {
            city: "baie_comeau_qc_ca".into(),
            road: "Boulevard Pierre-Ouellet (138)".into(),
            turn_segments: vec!["Use Boulevard Pierre-Ouellet (138) for the local approach.".into()],
            ..Default::default()
        };
        approaches.insert("facility:y".to_string(), ca);
        name_local_approaches(&mut approaches);
        assert_eq!(approaches["facility:x"], us);
        assert_eq!(
            approaches["facility:y"].turn_segments[0],
            "Use Boulevard Pierre-Ouellet (Route 138) for the local approach."
        );
        assert_eq!(
            canadian_street_label("Oregon", "Main Street (US 20)"),
            "Main Street (US 20)"
        );
    }
}
