//! Street names the map abbreviates, written out: "E 4th St" is East 4th
//! Street. A chain that drove East 4th Street onto a way named "E 4th St"
//! heard "Continue onto E 4th St." for the same street (Medford departure,
//! brief C, 2026-12-11). Written out, both spellings are one street.
//!
//! Only the forms that cannot be read another way are expanded:
//! - a street-type word after the first word ("Highland Dr", "Old Hwy 49");
//!   "St" and "Dr" only last or before a compass word, since "St. George"
//!   is Saint and "Dr Martin Luther King" is Doctor;
//! - N, S, E or W as the first of three or more words, unless a street-type
//!   word follows it ("E Street Southwest" is the lettered E Street).
//!
//! Canadian quadrant suffixes ("Memorial Drive SE") are the streets'
//! official names and stay as they are.

/// Street-type abbreviations and the word each stands for.
const TYPES: [(&str, &str); 17] = [
    ("Ave", "Avenue"),
    ("Av", "Avenue"),
    ("Blvd", "Boulevard"),
    ("Cir", "Circle"),
    ("Ct", "Court"),
    ("Dr", "Drive"),
    ("Expy", "Expressway"),
    ("Fwy", "Freeway"),
    ("Hwy", "Highway"),
    ("Ln", "Lane"),
    ("Pkwy", "Parkway"),
    ("Pl", "Place"),
    ("Rd", "Road"),
    ("St", "Street"),
    ("Ter", "Terrace"),
    ("Tpke", "Turnpike"),
    ("Trl", "Trail"),
];

const COMPASS: [(&str, &str); 4] = [("N", "North"), ("S", "South"), ("E", "East"), ("W", "West")];

/// Compass words a street-type word may stand before, as in "3rd Ave
/// Southeast".
const COMPASS_WORDS: [&str; 16] = [
    "North",
    "South",
    "East",
    "West",
    "Northeast",
    "Northwest",
    "Southeast",
    "Southwest",
    "N",
    "S",
    "E",
    "W",
    "NE",
    "NW",
    "SE",
    "SW",
];

fn full_type(word: &str) -> Option<&'static str> {
    let bare = word.trim_end_matches('.');
    TYPES
        .iter()
        .find(|(short, _)| *short == bare)
        .map(|(_, long)| *long)
}

/// `name` with its abbreviations written out; unchanged where it has none.
pub fn expand_street_name(name: &str) -> String {
    let words: Vec<&str> = name.split(' ').collect();
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    for (i, word) in words.iter().enumerate() {
        let next = words.get(i + 1).copied();
        let bare = word.trim_end_matches('.');
        let expanded = if i == 0 {
            let compass = COMPASS.iter().find(|(short, _)| *short == bare);
            match compass {
                Some((_, long))
                    if words.len() >= 3 && next.and_then(full_type_or_word).is_none() =>
                {
                    Some(*long)
                }
                _ => None,
            }
        } else {
            match full_type(word) {
                Some(long) if matches!(bare, "St" | "Dr") => {
                    let last = next.is_none() || next.is_some_and(|n| n.starts_with('('));
                    let before_compass = next.is_some_and(|n| COMPASS_WORDS.contains(&n));
                    (last || before_compass).then_some(long)
                }
                other => other,
            }
        };
        out.push(expanded.map_or_else(|| (*word).to_string(), str::to_string));
    }
    out.join(" ")
}

/// A street-type word, abbreviated or written out.
fn full_type_or_word(word: &str) -> Option<&'static str> {
    full_type(word).or_else(|| {
        TYPES
            .iter()
            .find(|(_, long)| *long == word)
            .map(|(_, long)| *long)
    })
}

#[cfg(test)]
mod tests {
    use super::expand_street_name;

    #[test]
    fn abbreviated_names_are_written_out() {
        for (short, long) in [
            ("E 4th St", "East 4th Street"),
            ("Highland Dr", "Highland Drive"),
            ("Old Hwy 49 North", "Old Highway 49 North"),
            ("3rd Ave Southeast", "3rd Avenue Southeast"),
            ("N Riverside Ave (OR 99)", "North Riverside Avenue (OR 99)"),
            (
                "S Pine Avenue (US 27;US 301;US 441)",
                "South Pine Avenue (US 27;US 301;US 441)",
            ),
            ("Martin Luther King Jr Dr", "Martin Luther King Jr Drive"),
            (
                "West Trans-Canada Hwy Frontage Road",
                "West Trans-Canada Highway Frontage Road",
            ),
        ] {
            assert_eq!(expand_street_name(short), long, "{short}");
        }
    }

    #[test]
    fn names_that_read_another_way_stay() {
        for name in [
            "Boulevard St. George Boulevard",
            "Rue St Olivier",
            "Old St Marys Pike",
            "Dr Martin Luther King Boulevard (SR 82)",
            "E Street Southwest",
            "N Street",
            "Memorial Drive SE",
            "East 4th Street",
        ] {
            assert_eq!(expand_street_name(name), name, "{name}");
        }
    }
}
