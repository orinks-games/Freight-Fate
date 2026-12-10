//! The line a water crossing says: "Crossing" and the water's name, with
//! "the" where English wants it.
//!
//! The name decides the article where it carries a kind word, because the
//! name is what the player hears: "Crossing the Rio Grande.", "Crossing Lake
//! Pontchartrain.", "Crossing Kentucky Lake.", "Crossing Tampa Bay.". A kind
//! word is never added to a name. A name with no kind word (a French name,
//! "Golden Gate") takes its article from the kind the map tags it with:
//! "Crossing the Rivière Blanche.", "Crossing Lac Saint-Jean.".
//!
//! The rule (director, brief 5 and its two rulings, 2026-12-09; rule 4
//! reworded 2026-12-10). A kind word matches anywhere in the name, as a
//! whole word, case aside:
//!
//! 1. A name that starts with The takes no added article. One that starts
//!    with Le, La, Les or L' takes none unless it holds an English kind word
//!    from the "the" list below ("Crossing Le Petit Bras", "Crossing the La
//!    Plata River", "Crossing La Belle Rivière").
//! 2. A name that starts with Lake or Lac takes none when no other kind word
//!    follows ("Crossing Lake of the Woods"). With one after it, rule 4
//!    decides ("Crossing the Lac qui Parle River").
//! 3. A name that begins "Bay of", "Gulf of", "Strait of" or "Straits of"
//!    takes "the".
//! 4. Otherwise the last kind word in the name decides. River, Rio,
//!    Rivière, Canal, Channel, Strait, Reservoir, Waterway, Narrows,
//!    Passage, Cut, Cutoff, Overflow, Spillway, Floodway, Forebay, Pool,
//!    Flowage, Estuary and Seaway take "the" ("Crossing the South Fork Rio
//!    Grande", "Crossing the Lake Peosta Channel"). Lake, Lac, Bay, Baie,
//!    Sound, Harbor, Harbour, Havre, Inlet, Creek, Brook, Stream, Run,
//!    Ruisseau, Bayou, Lagoon, Pond, Millpond, Cove, Outlet, Pit, Décharge,
//!    Kill, Branch, Slough, Bight, Wash, Falls, Roads and Rapids take none
//!    ("Crossing Old River Lake", "Crossing Indian River Lagoon").
//! 5. A name whose only kind word is Cours d'eau takes none.
//! 6. Any other name takes the article of the map's kind: "the" for a
//!    river, canal, channel, strait, reservoir, waterway, passage or narrows
//!    ("Crossing the Rio Grande", "Crossing the Clark Fork", "Crossing the
//!    Golden Gate"), none for the rest. Fork and Arroyo are on neither list
//!    on purpose: the tag decides them.

/// Words that take "the" wherever they stand in the name.
const THE_WORDS: &[&str] = &[
    "river",
    "rio",
    "rivière",
    "riviere",
    "canal",
    "channel",
    "strait",
    "straits",
    "reservoir",
    "waterway",
    "narrows",
    "passage",
    "cut",
    "cutoff",
    "overflow",
    "spillway",
    "floodway",
    "forebay",
    "pool",
    "flowage",
    "estuary",
    "seaway",
];
/// Words that take no article wherever they stand, unless a "the" word is
/// in the name too.
const BARE_WORDS: &[&str] = &[
    "lake",
    "lakes",
    "lac",
    "bay",
    "baie",
    "sound",
    "harbor",
    "harbour",
    "havre",
    "inlet",
    "creek",
    "brook",
    "stream",
    "run",
    "ruisseau",
    "bayou",
    "lagoon",
    "pond",
    "millpond",
    "cove",
    "outlet",
    "pit",
    "décharge",
    "decharge",
    "kill",
    "branch",
    "slough",
    "bight",
    "wash",
    "falls",
    "roads",
    "rapids",
];
/// Phrases that take no article (more than one word).
const BARE_PHRASES: &[&str] = &["cours d'eau"];
/// French openings that bring their own article, unless an English "the"
/// word follows ("the La Plata River").
const FRENCH_ARTICLE: &[&str] = &["le ", "la ", "les ", "l'", "l\u{2019}"];
/// English kind words that take "the" even after a French opening.
const ENGLISH_THE_WORDS: &[&str] = &[
    "river",
    "canal",
    "channel",
    "strait",
    "straits",
    "reservoir",
    "waterway",
    "narrows",
    "passage",
    "cut",
    "cutoff",
    "overflow",
];
/// Openings that take no article whatever follows.
const BARE_FIRST: &[&str] = &["lake ", "lac "];
/// Openings that take "the".
const THE_FIRST: &[&str] = &["bay of ", "gulf of ", "strait of ", "straits of "];
/// Tag kinds that give a name with no kind word "the".
const THE_KINDS: &[&str] = &[
    "river",
    "canal",
    "channel",
    "strait",
    "reservoir",
    "waterway",
    "passage",
    "narrows",
];

/// French words for water. The tool lists names that hold one, for the
/// report; the line itself needs nothing from them.
const FRENCH_WORDS: &[&str] = &[
    "rivière",
    "riviere",
    "fleuve",
    "lac",
    "baie",
    "ruisseau",
    "chenal",
    "détroit",
    "bassin",
    "réservoir",
    "étang",
    "anse",
    "décharge",
    "havre",
    "voie",
    "marais",
];

/// Whether `name` holds a French water word as a whole word.
pub fn is_french(name: &str) -> bool {
    let low = format!(" {} ", name.to_lowercase().replace(['-', '\''], " "));
    FRENCH_WORDS.iter().any(|w| low.contains(&format!(" {w} ")))
}

/// The name's words, lower case, split at spaces and hyphens.
fn words(low: &str) -> Vec<&str> {
    low.split(|c: char| c.is_whitespace() || c == '-')
        .filter(|w| !w.is_empty())
        .collect()
}

/// "the", "" (no article), or `None` when the name carries no kind word
/// and the map's kind must decide.
pub fn article_from_name(name: &str) -> Option<&'static str> {
    let low = name.trim().to_lowercase();
    let w = words(&low);
    let is_kind = |x: &str| THE_WORDS.contains(&x) || BARE_WORDS.contains(&x);
    if low.starts_with("the ") {
        return Some("");
    }
    if BARE_FIRST.iter().any(|p| low.starts_with(p)) && !w.iter().skip(1).any(|x| is_kind(x)) {
        return Some("");
    }
    if FRENCH_ARTICLE.iter().any(|p| low.starts_with(p)) {
        let english = w.iter().any(|w| ENGLISH_THE_WORDS.contains(w));
        return Some(if english { "the " } else { "" });
    }
    if THE_FIRST.iter().any(|p| low.starts_with(p)) {
        return Some("the ");
    }
    // The last kind word decides: "Old River Lake" is a lake, "Lake Peosta
    // Channel" a channel.
    if let Some(last) = w.iter().rev().find(|x| is_kind(x)) {
        return Some(if THE_WORDS.contains(last) { "the " } else { "" });
    }
    if BARE_PHRASES.iter().any(|p| low.contains(p)) {
        return Some("");
    }
    None
}

/// The crossing line for water named `name`, which the map tags as `kind`
/// ("river", "lake", "bay"...), without a full stop; `None` with no name.
pub fn crossing_line(name: &str, kind: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let article = article_from_name(name).unwrap_or(if THE_KINDS.contains(&kind) {
        "the "
    } else {
        ""
    });
    Some(format!("Crossing {article}{name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(name: &str, kind: &str) -> String {
        crossing_line(name, kind).unwrap_or_else(|| "-".to_string())
    }

    #[test]
    fn the_article_follows_the_name() {
        let cases = [
            (
                "Mississippi River",
                "river",
                "Crossing the Mississippi River",
            ),
            ("Rio Grande", "river", "Crossing the Rio Grande"),
            ("Lake Pontchartrain", "lake", "Crossing Lake Pontchartrain"),
            ("Kentucky Lake", "reservoir", "Crossing Kentucky Lake"),
            ("Tampa Bay", "bay", "Crossing Tampa Bay"),
            ("Puget Sound", "sound", "Crossing Puget Sound"),
            ("Bay of Fundy", "bay", "Crossing the Bay of Fundy"),
            ("Strait of Canso", "strait", "Crossing the Strait of Canso"),
            ("Gulf of Mexico", "bay", "Crossing the Gulf of Mexico"),
            (
                "Ross Barnett Reservoir",
                "reservoir",
                "Crossing the Ross Barnett Reservoir",
            ),
            (
                "Intracoastal Waterway",
                "canal",
                "Crossing the Intracoastal Waterway",
            ),
            ("Tacoma Narrows", "strait", "Crossing the Tacoma Narrows"),
            (
                "Lake Washington Ship Canal",
                "canal",
                "Crossing the Lake Washington Ship Canal",
            ),
            ("Lake of the Woods", "lake", "Crossing Lake of the Woods"),
            ("Bayou Teche", "river", "Crossing Bayou Teche"),
            ("Halifax Harbour", "harbour", "Crossing Halifax Harbour"),
            ("Cook Inlet", "inlet", "Crossing Cook Inlet"),
            (
                "Indian River Lagoon",
                "lagoon",
                "Crossing Indian River Lagoon",
            ),
            ("Old River Lake", "lake", "Crossing Old River Lake"),
            ("Cooper River Lake", "lake", "Crossing Cooper River Lake"),
            (
                "Lake Peosta Channel",
                "river",
                "Crossing the Lake Peosta Channel",
            ),
            (
                "Lac qui Parle River",
                "river",
                "Crossing the Lac qui Parle River",
            ),
            ("La Belle Rivière", "river", "Crossing La Belle Rivière"),
            ("Big Creek", "creek", "Crossing Big Creek"),
            (
                "Bonnet Carre Spillway",
                "lake",
                "Crossing the Bonnet Carre Spillway",
            ),
            (
                "Saint Lawrence Seaway",
                "canal",
                "Crossing the Saint Lawrence Seaway",
            ),
            ("Clark Fork", "river", "Crossing the Clark Fork"),
            ("Cedar Fork", "creek", "Crossing Cedar Fork"),
            ("Hampton Roads", "bay", "Crossing Hampton Roads"),
            ("Kinderhook Kill", "river", "Crossing Kinderhook Kill"),
            ("Kenduskeag Stream", "river", "Crossing Kenduskeag Stream"),
            ("Canandaigua Outlet", "river", "Crossing Canandaigua Outlet"),
            (
                "East Bayou Lacassine",
                "river",
                "Crossing East Bayou Lacassine",
            ),
            (
                "South Fork Rio Grande",
                "creek",
                "Crossing the South Fork Rio Grande",
            ),
            ("River Philip", "lake", "Crossing the River Philip"),
            ("Arroyo Colorado", "river", "Crossing the Arroyo Colorado"),
            ("Rouchleau Pit", "lake", "Crossing Rouchleau Pit"),
            ("Six Mile Cutoff", "river", "Crossing the Six Mile Cutoff"),
        ];
        for (name, kind, want) in cases {
            assert_eq!(line(name, kind), want, "{name}");
        }
    }

    #[test]
    fn a_name_with_no_kind_word_takes_the_article_of_its_tag() {
        assert_eq!(line("Golden Gate", "strait"), "Crossing the Golden Gate");
        assert_eq!(line("Brokensword", "river"), "Crossing the Brokensword");
        assert_eq!(line("Laguna Madre", "lagoon"), "Crossing Laguna Madre");
        assert_eq!(line("Turnagain Arm", "bay"), "Crossing Turnagain Arm");
        assert_eq!(line("", "lake"), "-");
    }

    #[test]
    fn a_name_with_its_own_article_takes_no_other() {
        assert_eq!(line("The Bogs", "river"), "Crossing The Bogs");
        assert_eq!(line("Le Petit Bras", "river"), "Crossing Le Petit Bras");
        assert_eq!(
            line("La Belle Rivière", "river"),
            "Crossing La Belle Rivière"
        );
        assert_eq!(line("L'Acadie", "river"), "Crossing L'Acadie");
        assert_eq!(
            line("La Plata River", "river"),
            "Crossing the La Plata River"
        );
        assert_eq!(
            line("La Crosse River", "river"),
            "Crossing the La Crosse River"
        );
    }

    #[test]
    fn french_names_are_said_as_mapped() {
        assert_eq!(
            line("Rivière Blanche", "river"),
            "Crossing the Rivière Blanche"
        );
        assert_eq!(
            line("Petite rivière Blanche", "river"),
            "Crossing the Petite rivière Blanche"
        );
        assert_eq!(line("Lac Saint-Jean", "lake"), "Crossing Lac Saint-Jean");
        assert_eq!(
            line("Baie des Chaleurs", "bay"),
            "Crossing Baie des Chaleurs"
        );
        assert_eq!(line("Ruisseau Castle", "river"), "Crossing Ruisseau Castle");
        assert_eq!(
            line("Cours d'eau Samuel", "river"),
            "Crossing Cours d'eau Samuel"
        );
        assert!(is_french("Rivière des Prairies"));
        assert!(!is_french("Lachine Canal"));
        assert!(!is_french("Grande Ronde River"));
        // The last kind word decides (2026-12-10): a river named for a lake.
        assert_eq!(
            line("Lac qui Parle River", "river"),
            "Crossing the Lac qui Parle River"
        );
    }
}
