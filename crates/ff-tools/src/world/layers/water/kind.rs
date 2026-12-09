//! What kind of water an OpenStreetMap element is, and which rule it
//! crosses under.
//!
//! The name decides first, because it is what the player hears: "Lake
//! Marion" is a lake whatever the area is tagged, "Ross Barnett Reservoir"
//! a reservoir. A name with no kind word falls back to the tags. An area
//! tagged `natural=water` alone carries no kind at all; it is called a lake,
//! and the record says that kind was assumed.

use super::super::features::{tag, Tags};

/// Which rule a crossing goes by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Class {
    /// Lakes, reservoirs, bays, sounds, straits, harbours, inlets, lagoons,
    /// coves, gulfs and passages: named wherever the road crosses them.
    Big,
    /// A river: named where the road crosses its line, as before.
    River,
    /// Creeks, canals, bayous, channels, ponds and water with no name or no
    /// kind: only where the water under the road is wide.
    Small,
}

impl Class {
    pub fn name(self) -> &'static str {
        match self {
            Class::Big => "big",
            Class::River => "river",
            Class::Small => "small",
        }
    }
}

/// The kind word a name ends or begins with, if any.
pub fn kind_from_name(name: &str) -> Option<&'static str> {
    let low = name.trim().to_lowercase();
    for (prefix, kind) in [
        ("bay of ", "bay"),
        ("gulf of ", "gulf"),
        ("strait of ", "strait"),
        ("straits of ", "strait"),
    ] {
        if low.starts_with(prefix) {
            return Some(kind);
        }
    }
    let last = low.rsplit(' ').next().unwrap_or("");
    let kind = match last {
        "lake" | "lakes" => "lake",
        "reservoir" => "reservoir",
        "bay" => "bay",
        "sound" => "sound",
        "strait" | "straits" | "narrows" => "strait",
        "harbor" | "harbour" => "harbour",
        "inlet" => "inlet",
        "lagoon" => "lagoon",
        "cove" => "cove",
        "passage" => "passage",
        "pond" => "pond",
        "creek" | "brook" | "run" | "kill" | "branch" | "slough" | "draw" | "wash" | "arroyo"
        | "ditch" | "drain" => "creek",
        "bayou" => "bayou",
        "canal" => "canal",
        "channel" => "channel",
        "waterway" => "waterway",
        "river" => "river",
        "sea" => "sea",
        "ocean" => "ocean",
        _ => {
            if low.starts_with("lake ") {
                "lake"
            } else if low.starts_with("bayou ") {
                "bayou"
            } else {
                return None;
            }
        }
    };
    Some(kind)
}

/// Whether a name holds a river word anywhere ("Estuaire de la Rivière
/// Portneuf", "Rivière Kouchibouguacis"). An AREA so named is that river,
/// whatever its tag (director, 2026-12-09); a line keeps its tag's kind.
pub fn names_a_river(name: &str) -> bool {
    name.to_lowercase()
        .split(|c: char| c.is_whitespace() || c == '-')
        .any(|w| matches!(w, "river" | "rivière" | "riviere"))
}

/// The kind the tags give an area or line, and whether it was assumed
/// (`natural=water` with no `water=*`).
pub fn kind_from_tags(tags: &Tags) -> (&'static str, bool) {
    if let Some(ww) = tag(tags, "waterway") {
        return match ww {
            "river" | "riverbank" | "flowline" => ("river", false),
            "canal" => ("canal", false),
            "stream" | "tidal_channel" => ("creek", false),
            "dock" => ("harbour", false),
            _ => ("water", true),
        };
    }
    match tag(tags, "natural") {
        Some("bay") => return ("bay", false),
        Some("strait") => return ("strait", false),
        _ => {}
    }
    match tag(tags, "water") {
        Some("lake" | "oxbow" | "lake;pond") => ("lake", false),
        Some("reservoir" | "basin") => ("reservoir", false),
        Some("lagoon") => ("lagoon", false),
        Some("pond") => ("pond", false),
        Some("river") => ("river", false),
        Some("canal") => ("canal", false),
        Some("stream" | "ditch" | "drain") => ("creek", false),
        Some("harbour" | "dock" | "marina") => ("harbour", false),
        Some("bay") => ("bay", false),
        Some("strait") => ("strait", false),
        Some(_) => ("water", true),
        None => ("lake", true),
    }
}

/// The class a kind crosses under.
pub fn class_of(kind: &str) -> Class {
    match kind {
        "lake" | "reservoir" | "bay" | "sound" | "strait" | "harbour" | "inlet" | "lagoon"
        | "cove" | "gulf" | "sea" | "ocean" | "passage" => Class::Big,
        "river" => Class::River,
        _ => Class::Small,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(pairs: &[(&str, &str)]) -> Tags {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect()
    }

    #[test]
    fn the_name_decides_before_the_tags() {
        assert_eq!(kind_from_name("Lake Marion"), Some("lake"));
        assert_eq!(kind_from_name("Kentucky Lake"), Some("lake"));
        assert_eq!(kind_from_name("Ross Barnett Reservoir"), Some("reservoir"));
        assert_eq!(kind_from_name("Bay of Fundy"), Some("bay"));
        assert!(names_a_river("Rivière Kouchibouguacis"));
        assert!(names_a_river("Estuaire de la Rivière Portneuf"));
        assert!(!names_a_river("Riverside Lake"));
        assert_eq!(kind_from_name("Rivière Kouchibouguacis"), None);
        assert_eq!(kind_from_name("Gulf of Maine"), Some("gulf"));
        assert_eq!(kind_from_name("Labrador Sea"), Some("sea"));
        assert_eq!(kind_from_name("Tacoma Narrows"), Some("strait"));
        assert_eq!(kind_from_name("Bayou Teche"), Some("bayou"));
        assert_eq!(kind_from_name("Rio Grande"), None);
        assert_eq!(kind_from_name("Turnagain Arm"), None);
    }

    #[test]
    fn tags_fill_in_and_say_when_they_assume() {
        assert_eq!(
            kind_from_tags(&tags(&[("natural", "water")])),
            ("lake", true)
        );
        assert_eq!(
            kind_from_tags(&tags(&[("natural", "water"), ("water", "reservoir")])),
            ("reservoir", false)
        );
        assert_eq!(kind_from_tags(&tags(&[("natural", "bay")])), ("bay", false));
        assert_eq!(
            kind_from_tags(&tags(&[("waterway", "riverbank")])),
            ("river", false)
        );
    }

    #[test]
    fn big_water_is_named_anywhere_and_small_only_when_wide() {
        assert_eq!(class_of("lake"), Class::Big);
        assert_eq!(class_of("bay"), Class::Big);
        assert_eq!(class_of("river"), Class::River);
        assert_eq!(class_of("creek"), Class::Small);
        assert_eq!(class_of("canal"), Class::Small);
        assert_eq!(class_of("water"), Class::Small);
    }
}
