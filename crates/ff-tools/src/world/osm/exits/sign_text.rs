//! Sign text rules shared by `osm-exits` (which reads the signs) and
//! `osm-exit-routes` (which re-reads stored exits): a compass word is a
//! direction, not a place, a bilingual sign is said in one language, and a
//! place spelled twice is said once.

/// The English compass word a destination is made of alone ("East",
/// "nord", "Westbound"), or `None` when it names a place.
pub fn compass_word(place: &str) -> Option<&'static str> {
    match place.trim().to_lowercase().as_str() {
        "north" | "nord" | "northbound" | "n" => Some("North"),
        "south" | "sud" | "southbound" | "s" => Some("South"),
        "east" | "est" | "eastbound" | "e" => Some("East"),
        "west" | "ouest" | "westbound" | "w" => Some("West"),
        _ => None,
    }
}

/// Whether the last word of a road already says its direction.
fn has_direction(road: &str) -> bool {
    road.split_whitespace()
        .last()
        .is_some_and(|w| compass_word(w).is_some())
}

/// Take the bare compass words out of an exit's destinations. OpenStreetMap
/// sometimes carries a road's direction in `destination` ("East" beside
/// `destination:ref=8`), which spoke as "exit 70 for 8 toward East". When
/// the exit signs one road with no direction of its own, the word joins
/// that road ("8 East"); otherwise it is dropped. Returns whether anything
/// changed.
pub fn fold_compass(dests: &mut Vec<String>, via: &mut String) -> bool {
    let words: Vec<&'static str> = dests.iter().filter_map(|d| compass_word(d)).collect();
    if words.is_empty() {
        return false;
    }
    dests.retain(|d| compass_word(d).is_none());
    let road = via.trim();
    if words.len() == 1 && !road.is_empty() && !road.contains(';') && !has_direction(road) {
        *via = format!("{road} {}", words[0]);
    }
    true
}

/// A destination with accents set aside, "St" read as Saint and "Ste" as
/// Sainte, case and punctuation dropped: two places that compare equal
/// here are one place written twice. The refresh gate folds with it too,
/// so the gate and the exit tools agree on what "the same place" means.
pub fn place_key(place: &str) -> String {
    let folded: String = place
        .chars()
        .filter(|c| !matches!(c, '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}'))
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ä' | 'À' | 'Á' | 'Â' | 'Ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'Î' | 'Ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'Ô' | 'Ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            other => other,
        })
        .collect::<String>()
        .to_lowercase();
    folded
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| match w {
            "st" => "saint",
            "ste" => "sainte",
            other => other,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Which of two spellings of one place to keep: the accented one, then the
/// one without brackets, then "Saint" written out (the longer), then the
/// one with its capitals.
fn spelling_rank(place: &str) -> (usize, bool, usize, usize) {
    (
        place.chars().filter(|c| !c.is_ascii()).count(),
        !place.contains('('),
        place.chars().count(),
        place.chars().filter(|c| c.is_uppercase()).count(),
    )
}

/// Drop a destination that repeats an earlier one ("St-Andre-LeBlanc" and
/// "Saint-André-LeBlanc", "Rosemere" and "Rosemère"), so a sign that
/// carries a place in two spellings says it once. The kept spelling takes
/// the first one's place in the list. Returns whether anything changed.
pub fn drop_repeated(dests: &mut Vec<String>) -> bool {
    let mut kept: Vec<(String, String)> = Vec::new();
    for place in dests.iter() {
        let key = place_key(place);
        match kept.iter_mut().find(|(k, _)| *k == key) {
            Some((_, have)) => {
                if spelling_rank(place) > spelling_rank(have) {
                    *have = place.clone();
                }
            }
            None => kept.push((key, place.clone())),
        }
    }
    if kept.len() == dests.len() {
        return false;
    }
    *dests = kept.into_iter().map(|(_, p)| p).collect();
    true
}

/// Which half of a bilingual sign is spoken: French in Quebec, as signed
/// there, English everywhere else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignLanguage {
    English,
    French,
}

/// Short words that sit either side of a slash inside a phrase
/// ("Village of/de Gagetown").
const FUNCTION_WORDS: &[(&str, &str)] =
    &[("of", "de"), ("and", "et"), ("the", "le"), ("the", "la")];

/// Words and letters that mark the French half of a sign.
const FRENCH_WORDS: &[&str] = &[
    "de",
    "du",
    "des",
    "la",
    "le",
    "les",
    "fret",
    "aéroport",
    "nord",
    "sud",
    "est",
    "ouest",
    "rue",
    "chemin",
    "île",
    "nouvelle",
    "pont",
    "bfc",
    "sortie",
    "centre-ville",
    "ville",
];

fn looks_french(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.chars().any(|c| "àâçéèêëîïôûùüÿœ".contains(c))
        || lower
            .split(|c: char| c.is_whitespace() || c == '(' || c == ')')
            .any(|w| FRENCH_WORDS.contains(&w))
}

/// One half of a slashed pair of words ("of/de", "North/Nord"), or `None`
/// when the token is not such a pair.
fn token_half(token: &str, lang: SignLanguage) -> Option<String> {
    let (a, b) = token.split_once('/')?;
    if a.is_empty() || b.is_empty() || b.contains('/') {
        return None;
    }
    let pair = FUNCTION_WORDS.iter().any(|(en, fr)| {
        a.eq_ignore_ascii_case(en) && b.eq_ignore_ascii_case(fr)
            || a.eq_ignore_ascii_case(fr) && b.eq_ignore_ascii_case(en)
    }) || (compass_word(a).is_some() && compass_word(a) == compass_word(b));
    if !pair {
        return None;
    }
    let a_french = looks_french(a) && !looks_french(b);
    let keep_a = (lang == SignLanguage::French) == a_french;
    Some(if keep_a { a } else { b }.to_string())
}

/// Facilities a sign names by kind, with the town in brackets.
const FACILITY_WORDS: &[&str] = &["Airport", "Aéroport", "Hospital", "Hôpital"];

/// "Airport (Fredericton)" to "Fredericton Airport": a facility named by
/// its kind with the town in brackets reads as two phrases; the sign means
/// one. A town with a street in brackets ("Dégelis (7e Rue)") is left as
/// signed.
fn unbracket(text: &str) -> String {
    let Some((head, rest)) = text.split_once(" (") else {
        return text.to_string();
    };
    let Some(inner) = rest.strip_suffix(')') else {
        return text.to_string();
    };
    if !FACILITY_WORDS.contains(&head.trim()) || inner.contains('(') {
        return text.to_string();
    }
    format!("{} {}", inner.trim(), head.trim())
}

/// Municipal titles a sign puts before a town's name. "City of" is left
/// out: City of Industry, California, is the town's whole name.
const TOWN_TITLES: &[&str] = &["Village of ", "Town of ", "Village de "];

/// "Village of Gagetown" to "Gagetown": the title is the sign's, not the
/// name the driver knows the town by.
pub fn plain_place(place: &str) -> String {
    TOWN_TITLES
        .iter()
        .find_map(|t| place.strip_prefix(t))
        .filter(|rest| !rest.trim().is_empty())
        .map_or_else(|| place.to_string(), |rest| rest.trim().to_string())
}

/// A sign written in both languages, said in one: a phrase pair split by a
/// slash ("Air Cargo / Fret") keeps the half in `lang`, a slashed pair of
/// short words inside a phrase ("Village of/de Gagetown", "105 North/Nord")
/// keeps its word in `lang`. Text with no such pair is returned as read.
/// Prefer the sign's own `:lang:en` and `:lang:fr` tags where it has them;
/// this is for signs that carry only the joined text.
pub fn one_language(text: &str, lang: SignLanguage) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut changed = false;
    let rebuilt: Vec<String> = words
        .iter()
        .map(|w| match token_half(w, lang) {
            Some(half) => {
                changed = true;
                half
            }
            None => (*w).to_string(),
        })
        .collect();
    if changed {
        return unbracket(&rebuilt.join(" "));
    }
    if let Some((a, b)) = text.split_once('/') {
        let (a, b) = (a.trim(), b.trim());
        if !a.is_empty() && !b.is_empty() && !b.contains('/') {
            let (fa, fb) = (looks_french(a), looks_french(b));
            if fa != fb {
                let keep = if (lang == SignLanguage::French) == fa {
                    a
                } else {
                    b
                };
                return unbracket(keep);
            }
        }
    }
    unbracket(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fold(dests: &[&str], via: &str) -> (Vec<String>, String, bool) {
        let mut d: Vec<String> = dests.iter().map(|s| s.to_string()).collect();
        let mut v = via.to_string();
        let changed = fold_compass(&mut d, &mut v);
        (d, v, changed)
    }

    #[test]
    fn a_lone_direction_joins_the_one_road_the_exit_signs() {
        assert_eq!(fold(&["East"], "8"), (vec![], "8 East".into(), true));
        assert_eq!(
            fold(&["Saint Matthews", "Swansea", "North"], "SC 6"),
            (
                vec!["Saint Matthews".into(), "Swansea".into()],
                "SC 6 North".into(),
                true
            )
        );
    }

    #[test]
    fn a_direction_with_no_single_road_is_dropped() {
        assert_eq!(fold(&["West"], ""), (vec![], String::new(), true));
        assert_eq!(
            fold(&["US 181", "TX 361", "North"], ""),
            (vec!["US 181".into(), "TX 361".into()], String::new(), true)
        );
        assert_eq!(
            fold(&["North"], "US 1;US 9"),
            (vec![], "US 1;US 9".into(), true)
        );
        assert_eq!(fold(&["East"], "8 West"), (vec![], "8 West".into(), true));
    }

    #[test]
    fn places_are_left_alone() {
        assert_eq!(
            fold(&["East Brunswick", "Westfield"], "NJ 18"),
            (
                vec!["East Brunswick".into(), "Westfield".into()],
                "NJ 18".into(),
                false
            )
        );
    }

    #[test]
    fn a_bilingual_sign_keeps_one_language() {
        use SignLanguage::{English, French};
        assert_eq!(one_language("Air Cargo / Fret", English), "Air Cargo");
        assert_eq!(one_language("Air Cargo / Fret", French), "Fret");
        assert_eq!(
            one_language("Village of/de Gagetown", English),
            "Village of Gagetown"
        );
        assert_eq!(
            one_language("Village of/de Gagetown", French),
            "Village de Gagetown"
        );
        assert_eq!(one_language("105 North/Nord", English), "105 North");
        assert_eq!(one_language("105 North/Nord", French), "105 Nord");
        assert_eq!(
            one_language("Prince Edward Island / Île-du-Prince-Édouard", English),
            "Prince Edward Island"
        );
        assert_eq!(
            one_language("Airport (Fredericton)", English),
            "Fredericton Airport"
        );
        assert_eq!(
            plain_place(&one_language("Village of/de Gagetown", English)),
            "Gagetown"
        );
    }

    #[test]
    fn a_sign_with_no_language_pair_is_read_as_written() {
        use SignLanguage::English;
        assert_eq!(one_language("Saint-André", English), "Saint-André");
        assert_eq!(one_language("Grand Falls", English), "Grand Falls");
        assert_eq!(one_language("I-95 N/S", English), "I-95 N/S");
        assert_eq!(
            one_language("Dallas/Fort Worth", English),
            "Dallas/Fort Worth"
        );
    }

    #[test]
    fn a_place_spelled_twice_is_said_once_with_its_accents() {
        let mut dests: Vec<String> = ["Cap-Pele", "St-Andre-LeBlanc", "Saint-André-LeBlanc"]
            .map(String::from)
            .to_vec();
        assert!(drop_repeated(&mut dests));
        assert_eq!(dests, ["Cap-Pele", "Saint-André-LeBlanc"]);
        let mut dests: Vec<String> = ["Boisbriand", "Rosemere", "Rosemère"]
            .map(String::from)
            .to_vec();
        assert!(drop_repeated(&mut dests));
        assert_eq!(dests, ["Boisbriand", "Rosemère"]);
        let mut dests: Vec<String> = ["Alexandria", "St Bernardin", "Saint Bernardin"]
            .map(String::from)
            .to_vec();
        assert!(drop_repeated(&mut dests));
        assert_eq!(dests, ["Alexandria", "Saint Bernardin"]);
        let mut dests: Vec<String> = ["Sainte-Agathe", "Saint-Agathe"].map(String::from).to_vec();
        assert!(!drop_repeated(&mut dests));
    }
}
