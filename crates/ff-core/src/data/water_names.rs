//! The line a water crossing says: "Crossing" and the water's name, with
//! "the" where English wants it.
//!
//! The name decides the article, not the map's tag, because the name is what
//! the player hears: "Crossing the Rio Grande.", "Crossing Lake
//! Pontchartrain.", "Crossing Kentucky Lake.", "Crossing Tampa Bay.". A kind
//! word is never added to a name. A name with no kind word that is not a
//! river has no line yet ([`Spoken::NoKindWord`]), and a name in French has
//! none until it is ruled on ([`Spoken::NotEnglish`]); both still get the
//! water sound.
//!
//! The rule (director, brief 5, 2026-12-09):
//!
//! * "the": a name that ends in River, Canal, Channel, Strait, Reservoir,
//!   Waterway, Narrows or Passage; a name that begins "Bay of", "Gulf of",
//!   "Strait of" or "Straits of"; a river whose name has none of the words.
//! * no article: a name that begins or ends with Lake; a name that ends in
//!   Bay, Sound, Harbor, Harbour, Inlet, Creek, Bayou, Lagoon, Pond or Cove,
//!   or begins with Bayou.
//!
//! A French name is held back only when no English kind word decides it, so
//! "Lac qui Parle River" and "Bayou des Glaises" are spoken.
//!
//! The last word decides before the first: "Lake Washington Ship Canal" is
//! a canal ("the"), "Bay of Quinte" begins "Bay of" ("the"), "Lake of the
//! Woods" begins with Lake (none).

/// Last words that take "the".
const THE_LAST: &[&str] = &[
    "river",
    "canal",
    "channel",
    "strait",
    "reservoir",
    "waterway",
    "narrows",
    "passage",
];
/// Last words that take no article.
const BARE_LAST: &[&str] = &[
    "lake", "lakes", "bay", "sound", "harbor", "harbour", "inlet", "creek", "bayou", "lagoon",
    "pond", "cove",
];
/// Openings that take "the".
const THE_FIRST: &[&str] = &["bay of ", "gulf of ", "strait of ", "straits of "];
/// Openings that take no article.
const BARE_FIRST: &[&str] = &["lake ", "bayou "];

/// French words for water. A name that holds one is French (Quebec, New
/// Brunswick), and waits on a ruling before it is spoken.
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
];

/// What a water crossing says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Spoken {
    /// The whole line, without a full stop ("Crossing Tampa Bay").
    Line(String),
    /// Not a river, and the name carries no kind word.
    NoKindWord,
    /// The name is not English.
    NotEnglish,
    /// No name.
    Unnamed,
}

impl Spoken {
    pub fn line(&self) -> Option<&str> {
        match self {
            Spoken::Line(line) => Some(line),
            _ => None,
        }
    }

    /// Why a crossing has no line, as a record or a report names it.
    pub fn reason(&self) -> Option<&'static str> {
        match self {
            Spoken::Line(_) => None,
            Spoken::NoKindWord => Some("no_kind_word"),
            Spoken::NotEnglish => Some("not_english"),
            Spoken::Unnamed => Some("unnamed"),
        }
    }
}

/// Whether `name` holds a French water word as a whole word.
pub fn is_french(name: &str) -> bool {
    let low = format!(" {} ", name.to_lowercase().replace(['-', '\''], " "));
    FRENCH_WORDS.iter().any(|w| low.contains(&format!(" {w} ")))
}

/// "the", "" (no article), or `None` when the name decides nothing.
fn article_from_name(name: &str) -> Option<&'static str> {
    let low = name.trim().to_lowercase();
    let last = low.rsplit(' ').next().unwrap_or("");
    if THE_LAST.contains(&last) {
        return Some("the ");
    }
    if BARE_LAST.contains(&last) {
        return Some("");
    }
    if THE_FIRST.iter().any(|p| low.starts_with(p)) {
        return Some("the ");
    }
    if BARE_FIRST.iter().any(|p| low.starts_with(p)) {
        return Some("");
    }
    None
}

/// The crossing line for water named `name`. `is_river` is whether the map
/// draws it as a river, which gives a name with no kind word "the" ("the
/// Rio Grande").
pub fn crossing_line(name: &str, is_river: bool) -> Spoken {
    let name = name.trim();
    if name.is_empty() {
        return Spoken::Unnamed;
    }
    match article_from_name(name) {
        Some(article) => Spoken::Line(format!("Crossing {article}{name}")),
        None if is_french(name) => Spoken::NotEnglish,
        None if is_river => Spoken::Line(format!("Crossing the {name}")),
        None => Spoken::NoKindWord,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(name: &str, river: bool) -> String {
        crossing_line(name, river).line().unwrap_or("-").to_string()
    }

    #[test]
    fn the_article_follows_the_name() {
        let cases = [
            ("Mississippi River", true, "Crossing the Mississippi River"),
            ("Rio Grande", true, "Crossing the Rio Grande"),
            ("Lake Pontchartrain", false, "Crossing Lake Pontchartrain"),
            ("Kentucky Lake", false, "Crossing Kentucky Lake"),
            ("Tampa Bay", false, "Crossing Tampa Bay"),
            ("Puget Sound", false, "Crossing Puget Sound"),
            ("Lake Marion", false, "Crossing Lake Marion"),
            ("Bay of Fundy", false, "Crossing the Bay of Fundy"),
            ("Strait of Canso", false, "Crossing the Strait of Canso"),
            (
                "Straits of Mackinac",
                false,
                "Crossing the Straits of Mackinac",
            ),
            ("Gulf of Mexico", false, "Crossing the Gulf of Mexico"),
            (
                "Northumberland Strait",
                false,
                "Crossing the Northumberland Strait",
            ),
            (
                "Ross Barnett Reservoir",
                false,
                "Crossing the Ross Barnett Reservoir",
            ),
            (
                "Intracoastal Waterway",
                false,
                "Crossing the Intracoastal Waterway",
            ),
            ("Tacoma Narrows", false, "Crossing the Tacoma Narrows"),
            ("Inside Passage", false, "Crossing the Inside Passage"),
            (
                "Houston Ship Channel",
                false,
                "Crossing the Houston Ship Channel",
            ),
            (
                "Lake Washington Ship Canal",
                false,
                "Crossing the Lake Washington Ship Canal",
            ),
            ("Lake of the Woods", false, "Crossing Lake of the Woods"),
            ("Bayou Teche", false, "Crossing Bayou Teche"),
            ("Bayou Lafourche", true, "Crossing Bayou Lafourche"),
            ("Mobile Bay", false, "Crossing Mobile Bay"),
            ("Baltimore Harbor", false, "Crossing Baltimore Harbor"),
            ("Halifax Harbour", false, "Crossing Halifax Harbour"),
            ("Cook Inlet", false, "Crossing Cook Inlet"),
            ("Laguna Madre", false, "-"),
            ("Indian River Lagoon", false, "Crossing Indian River Lagoon"),
            ("Mill Pond", false, "Crossing Mill Pond"),
            ("Big Creek", true, "Crossing Big Creek"),
            ("Chesapeake Bay", false, "Crossing Chesapeake Bay"),
        ];
        for (name, river, want) in cases {
            assert_eq!(line(name, river), want, "{name}");
        }
    }

    #[test]
    fn a_name_with_no_kind_word_is_spoken_only_for_a_river() {
        assert_eq!(line("Rio Grande", true), "Crossing the Rio Grande");
        assert_eq!(crossing_line("Lake Texoma", false).reason(), None);
        assert_eq!(crossing_line("Laguna Madre", false), Spoken::NoKindWord);
        assert_eq!(crossing_line("Turnagain Arm", false), Spoken::NoKindWord);
        assert_eq!(crossing_line("", false), Spoken::Unnamed);
    }

    #[test]
    fn french_names_wait_for_a_ruling() {
        for name in [
            "Rivière des Prairies",
            "Fleuve Saint-Laurent",
            "Lac Saint-Jean",
            "Baie des Chaleurs",
        ] {
            assert_eq!(crossing_line(name, true), Spoken::NotEnglish, "{name}");
        }
        // English names that only look close stay English.
        assert_eq!(line("Lachine Canal", false), "Crossing the Lachine Canal");
        assert_eq!(
            line("Lac qui Parle River", true),
            "Crossing the Lac qui Parle River"
        );
        assert_eq!(
            line("Grande Ronde River", true),
            "Crossing the Grande Ronde River"
        );
        assert_eq!(line("Grand River", true), "Crossing the Grand River");
    }
}
