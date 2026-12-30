//! Which road a crossing record is on, and whether it is the leg's road.
//!
//! Route numbers come written many ways: "US 77", "US-77", "US HWY 77",
//! "US77", "US-183 Hwy", "N-92", "NE 92", "N 88", "K-96", "KS 96",
//! "STATE HWY 71 SB", "HWY 30/HWY 81", "I-80". Each is read into
//! [`RouteRef`]s: a class and a number. Street names are compared after the
//! usual abbreviations are folded ("Street" and "St", "Avenue" and "Ave").
//!
//! The rule is equality, never likeness: a crossing is on the leg's road
//! when one of its refs equals one of the road's refs, or its street name
//! equals the road's name. A bare "Hwy 30" (no class) matches any class
//! numbered 30, and the match says so (see [`RoadMatch::Bare`]).

use std::collections::BTreeSet;

/// A numbered route's class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RouteClass {
    Interstate,
    Us,
    /// A state or provincial route ("N-92", "K-96", "Hwy 63" in Alberta).
    State,
    /// A number with no class ("Hwy 30").
    Bare,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RouteRef {
    pub class: RouteClass,
    /// The digits, with no leading zeros.
    pub number: String,
    /// "BUS", "ALT", "BYP", "SPUR", "LOOP" or empty.
    pub modifier: String,
}

impl std::fmt::Display for RouteRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let class = match self.class {
            RouteClass::Interstate => "I",
            RouteClass::Us => "US",
            RouteClass::State => "ST",
            RouteClass::Bare => "HWY",
        };
        write!(f, "{class}-{}", self.number)?;
        if !self.modifier.is_empty() {
            write!(f, " {}", self.modifier)?;
        }
        Ok(())
    }
}

/// Words that name a class when they stand before a number.
fn class_of(word: &str) -> Option<RouteClass> {
    Some(match word {
        "I" | "IH" | "INTERSTATE" => RouteClass::Interstate,
        "US" | "USH" | "USHWY" | "USHY" | "USRT" | "USR" => RouteClass::Us,
        // State prefixes: the postal code, the old Nebraska and Kansas
        // letters, and the generic words.
        "N" | "NE" | "NEB" | "K" | "KS" | "KAN" | "SH" | "SR" | "ST" | "STATE" | "STH"
        | "STHWY" | "M" | "MO" | "IA" | "CO" | "OK" | "WY" | "SD" | "TX" | "PR" | "RTE" | "R" => {
            RouteClass::State
        }
        "HWY" | "HIGHWAY" | "HY" | "HGWY" | "ROUTE" | "RT" => RouteClass::Bare,
        _ => return None,
    })
}

/// Words that may sit between a class and its number ("US HWY 77",
/// "STATE HWY 71").
fn is_filler(word: &str) -> bool {
    matches!(
        word,
        "HWY" | "HIGHWAY" | "HY" | "ROUTE" | "RT" | "RTE" | "NO" | "#"
    )
}

fn modifier_of(word: &str) -> Option<&'static str> {
    Some(match word {
        "BUS" | "BUSINESS" | "BR" | "BL" => "BUS",
        "ALT" | "ALTERNATE" => "ALT",
        "BYP" | "BYPASS" => "BYP",
        "SPUR" => "SPUR",
        "LOOP" => "LOOP",
        _ => return None,
    })
}

/// Split into upper-case words, breaking between letters and digits
/// ("US77" is "US", "77"; "US-83N-23" is "US", "83", "N", "23").
fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut cur_digit = false;
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            let d = c.is_ascii_digit();
            if !cur.is_empty() && d != cur_digit {
                out.push(std::mem::take(&mut cur));
            }
            cur_digit = d;
            cur.push(c.to_ascii_uppercase());
        } else {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            if c == '/' || c == ';' || c == ',' || c == '&' {
                out.push("/".into());
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Every route ref written in `text`. A number needs a class word before
/// it; a lone number is not a route ("6051" is a county road code).
pub fn parse_refs(text: &str) -> BTreeSet<RouteRef> {
    let w = words(&text.replace("U.S.", "US").replace("u.s.", "US"));
    let mut out = BTreeSet::new();
    let mut i = 0;
    while i < w.len() {
        let Some(class) = class_of(&w[i]) else {
            i += 1;
            continue;
        };
        let mut j = i + 1;
        let mut class = class;
        // "US HWY 77", "STATE HWY 71": the filler keeps the first class.
        while j < w.len() && is_filler(&w[j]) {
            j += 1;
        }
        // "HWY US 77": a class word after the bare one wins.
        if class == RouteClass::Bare && j < w.len() {
            if let Some(c) = class_of(&w[j]).filter(|c| *c != RouteClass::Bare) {
                class = c;
                j += 1;
            }
        }
        let ordinal = w
            .get(j + 1)
            .is_some_and(|s| matches!(s.as_str(), "TH" | "ST" | "ND" | "RD"));
        if j < w.len() && w[j].chars().all(|c| c.is_ascii_digit()) && !ordinal {
            let number = w[j].trim_start_matches('0').to_string();
            let modifier = w
                .get(j + 1)
                .and_then(|m| modifier_of(m))
                .unwrap_or_default()
                .to_string();
            if !number.is_empty() {
                out.insert(RouteRef {
                    class,
                    number,
                    modifier,
                });
            }
            i = j + 1;
        } else {
            i += 1;
        }
    }
    out
}

/// A street name folded for comparison: upper case, no punctuation, the
/// common suffixes and directions abbreviated.
pub fn fold_name(text: &str) -> String {
    let w: Vec<String> = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(|s| {
            let up = s.to_ascii_uppercase();
            match up.as_str() {
                "STREET" => "ST",
                "AVENUE" | "AV" => "AVE",
                "ROAD" => "RD",
                "HIGHWAY" | "HY" | "HGWY" => "HWY",
                "BOULEVARD" => "BLVD",
                "DRIVE" => "DR",
                "PARKWAY" => "PKWY",
                "NORTH" => "N",
                "SOUTH" => "S",
                "EAST" => "E",
                "WEST" => "W",
                "FIRST" => "1ST",
                "SECOND" => "2ND",
                "THIRD" => "3RD",
                "FOURTH" => "4TH",
                "FIFTH" => "5TH",
                "THIRTEENTH" => "13TH",
                _ => return up,
            }
            .to_string()
        })
        .collect();
    w.join(" ")
}

/// Names that say nothing about the road: placeholders in the inventory.
pub fn is_placeholder(text: &str) -> bool {
    let f = fold_name(text);
    f.is_empty()
        || matches!(
            f.as_str(),
            "TBD"
                | "NA"
                | "N A"
                | "BLANK"
                | "NONE"
                | "UNKNOWN"
                | "PRIVATE"
                | "PRIVATE RD"
                | "LS"
                | "CNTY"
                | "COUNTY RD"
                | "CITY ST"
                | "NOT YET REPORTED BY STATE"
                | "US HWY"
                | "STATE HWY"
                | "HWY"
        )
}

/// The leg's road at one place: the route refs and street names it carries.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RoadAt {
    pub refs: BTreeSet<RouteRef>,
    pub names: BTreeSet<String>,
}

impl RoadAt {
    pub fn add_ref_text(&mut self, text: &str) {
        self.refs.extend(parse_refs(text));
    }

    pub fn add_name(&mut self, text: &str) {
        if !is_placeholder(text) {
            self.names.insert(fold_name(text));
        }
        // A name that is itself a route ("US Highway 77") is a ref too.
        self.refs.extend(parse_refs(text));
    }
}

/// How a crossing record's road matched the leg's road.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoadMatch {
    /// A ref of the same class and number.
    Ref(String),
    /// A bare number ("Hwy 30") equal to one of the road's.
    Bare(String),
    /// The same street name.
    Name(String),
    No,
}

impl RoadMatch {
    pub fn matched(&self) -> bool {
        !matches!(self, RoadMatch::No)
    }

    pub fn describe(&self) -> String {
        match self {
            RoadMatch::Ref(r) => format!("ref {r}"),
            RoadMatch::Bare(r) => format!("bare number {r}"),
            RoadMatch::Name(n) => format!("name {n}"),
            RoadMatch::No => "no".into(),
        }
    }
}

/// Whether a record's road (its ref and name text) is the road at a place.
pub fn road_matches(road: &RoadAt, record_ref: &str, record_name: &str) -> RoadMatch {
    let mut theirs = parse_refs(record_ref);
    theirs.extend(parse_refs(record_name));
    for r in &theirs {
        if r.class == RouteClass::Bare {
            continue;
        }
        if road.refs.contains(r) {
            return RoadMatch::Ref(r.to_string());
        }
    }
    for r in theirs.iter().filter(|r| r.class == RouteClass::Bare) {
        if road
            .refs
            .iter()
            .any(|o| o.number == r.number && o.modifier == r.modifier)
        {
            return RoadMatch::Bare(r.to_string());
        }
    }
    if !is_placeholder(record_name) {
        let folded = fold_name(record_name);
        if road.names.contains(&folded) {
            return RoadMatch::Name(folded);
        }
    }
    RoadMatch::No
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refs(t: &str) -> Vec<String> {
        parse_refs(t).iter().map(|r| r.to_string()).collect()
    }

    #[test]
    fn route_numbers_read_every_way_they_are_written() {
        for t in [
            "US 77",
            "US-77",
            "US HWY 77",
            "US77",
            "US 77 Highway",
            "U.S. 77",
        ] {
            assert_eq!(refs(t), vec!["US-77"], "{t}");
        }
        assert_eq!(refs("US-183 Hwy"), vec!["US-183"]);
        assert_eq!(refs("N-92"), vec!["ST-92"]);
        assert_eq!(refs("NE 92"), vec!["ST-92"]);
        assert_eq!(refs("K-96"), vec!["ST-96"]);
        assert_eq!(refs("STATE HWY 71 SB"), vec!["ST-71"]);
        assert_eq!(refs("I-80"), vec!["I-80"]);
        assert_eq!(refs("HWY 30/HWY 81"), vec!["HWY-30", "HWY-81"]);
        assert_eq!(refs("US-83N-23"), vec!["US-83", "ST-23"]);
        assert_eq!(refs("US 75 BUS"), vec!["US-75 BUS"]);
    }

    #[test]
    fn county_codes_and_placeholders_are_not_routes() {
        assert!(refs("6051").is_empty());
        assert!(refs("TBD").is_empty());
        assert!(refs("Not Yet Reported by State").is_empty());
        assert!(refs("51st Avenue").is_empty());
        assert!(refs("N 27th St").is_empty());
        assert!(is_placeholder("Not Yet Reported by State"));
        assert!(is_placeholder("TBD"));
    }

    #[test]
    fn a_crossing_matches_only_its_own_road() {
        let mut road = RoadAt::default();
        road.add_ref_text("US-30");
        road.add_name("Lincoln Highway");
        assert!(road_matches(&road, "US-30", "Lincoln Highway").matched());
        assert!(road_matches(&road, "TBD", "Lincoln Hwy").matched());
        assert!(!road_matches(&road, "TBD", "250TH AVENUE").matched());
        assert!(!road_matches(&road, "N-39", "NORTH 39").matched());
        assert!(!road_matches(&road, "US 81", "Thirteenth Street").matched());
        assert_eq!(
            road_matches(&road, "TBD", "HWY 30/HWY 81"),
            RoadMatch::Bare("HWY-30".into())
        );
        // A business route is a different road.
        assert!(!road_matches(&road, "US 30 BUS", "").matched());
    }
}
