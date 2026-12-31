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
    /// A county road ("CR 470", "County Road 5"). Found in batch 4
    /// (2026-12-30): with no county class, the Wildwood row on CR 470
    /// (fra:625284K) could not match the county road the leg follows.
    County,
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
            RouteClass::County => "CR",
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
        // Every other state's postal code, as OpenStreetMap writes a state
        // route ("MN 371", "IL 64"), and Minnesota's trunk highway words.
        "AL" | "AK" | "AZ" | "AR" | "CA" | "CT" | "DE" | "FL" | "GA" | "HI" | "ID" | "IL"
        | "IN" | "KY" | "LA" | "ME" | "MD" | "MA" | "MI" | "MN" | "MS" | "MT" | "NV" | "NH"
        | "NJ" | "NM" | "NY" | "NC" | "ND" | "OH" | "OR" | "PA" | "RI" | "SC" | "TN" | "UT"
        | "VT" | "VA" | "WA" | "WV" | "WI" | "MNTH" | "TH" => RouteClass::State,
        "HWY" | "HIGHWAY" | "HY" | "HGWY" | "ROUTE" | "RT" => RouteClass::Bare,
        "CR" | "CNTY" | "COUNTY" => RouteClass::County,
        _ => return None,
    })
}

/// Words that may sit between a class and its number ("US HWY 77",
/// "STATE HWY 71").
fn is_filler(word: &str) -> bool {
    matches!(
        word,
        "HWY" | "HIGHWAY" | "HY" | "ROUTE" | "RT" | "RTE" | "NO" | "#" | "RD" | "ROAD"
    )
}

fn modifier_of(word: &str) -> Option<&'static str> {
    Some(match word {
        "BUS" | "BUSINESS" | "BR" | "BL" => "BUS",
        "ALT" | "ALTERNATE" => "ALT",
        "BYP" | "BYPASS" => "BYP",
        "SPUR" => "SPUR",
        "LOOP" => "LOOP",
        "TRUCK" | "TRK" => "TRUCK",
        // A letter written onto the number ("US 14A", "I-35W"); see
        // `mark_suffixes`.
        "SFXA" => "A",
        "SFXB" => "B",
        "SFXC" => "C",
        "SFXD" => "D",
        "SFXE" => "E",
        "SFXW" => "W",
        _ => return None,
    })
}

/// A business, alternate, bypass, spur, truck or loop route is a different
/// road from its parent, and so is a lettered route: "US 14A" in South
/// Dakota, "SH 64D" in Oklahoma, "I-35W" in Minnesota. A letter written
/// straight onto the number becomes its own word, `SFX` and the letter,
/// which [`modifier_of`] reads. Only A to D and the split-route E and W:
/// Nebraska's "US-136N-4" is a reference post, not a route.
fn mark_suffixes(text: &str) -> String {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r"(\d)([A-Ea-eWw])\b").expect("a fixed pattern"));
    re.replace_all(text, |c: &regex::Captures| {
        format!("{} SFX{}", &c[1], c[2].to_ascii_uppercase())
    })
    .into_owned()
}

/// A Colorado federal row's ref with the Colorado DOT's segment letter
/// taken off: "US 385C" and "SH 14C" are pieces of US 385 and SH 14, not
/// lettered routes. Derived, not read: the department's route field is
/// "a unique (3 number - 1 letter) highway identification code"
/// (dtdapps.codot.gov/otis/catalog/StrOn/Route), so every Colorado route
/// carries a letter, and the rows themselves name the parent beside it
/// ("US 287C / North College Avenue/CO 14/US 287", "US 40A / SH 40").
/// Only for rows the FRA files under Colorado.
pub fn cdot_segment_ref(text: &str) -> String {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r"(\d)[A-Za-z]\b").expect("a fixed pattern"));
    re.replace_all(text, "$1").into_owned()
}

/// Provincial routes renumbered since a Transport Canada row was written:
/// `(region, former number, current number, source)`. READ from each
/// source.
pub const FORMER_ROUTES: &[(&str, &str, &str, &str)] = &[(
    "CA-AB",
    "794",
    "44",
    "Alberta Highway 44: \"The stretch between Highway 16 and Westlock was formerly \
     Secondary Highway 794\", upgraded to Highway 44 in 1999 \
     (https://en.wikipedia.org/wiki/Alberta_Highway_44, read 2026-12-31)",
)];

/// A Transport Canada row's road text with a former route number written
/// as the current one (Alcomdale, tc:32795, "Hwy 794 Near Alcomdale" on
/// Highway 44), or `None` where it names none.
pub fn current_route(region: &str, text: &str) -> Option<String> {
    let mut out = text.to_string();
    let mut changed = false;
    for (_, old, new, _) in FORMER_ROUTES.iter().filter(|f| f.0 == region) {
        let re = regex::Regex::new(&format!(r"\b{old}\b")).expect("a route number");
        if re.is_match(&out) {
            out = re.replace_all(&out, *new).into_owned();
            changed = true;
        }
    }
    changed.then_some(out)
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
    let w = words(&mark_suffixes(
        &text.replace("U.S.", "US").replace("u.s.", "US"),
    ));
    let mut out = BTreeSet::new();
    let mut i = 0;
    while i < w.len() {
        let Some(class) = class_of(&w[i]) else {
            i += 1;
            continue;
        };
        let mut j = i + 1;
        let mut class = class;
        // "Business US 20", "ALT US 20": a route kind written first.
        let before = i
            .checked_sub(1)
            .and_then(|k| modifier_of(&w[k]))
            .unwrap_or_default();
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
                .unwrap_or(before)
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

/// The same refs, read the way a Transport Canada row writes them: a
/// number after `&` or `/` keeps the class before it ("Hwy 6 & 16" is
/// highways 6 and 16). Only for Canadian records: a United States record's
/// lone number stays a county code.
pub fn parse_refs_ca(text: &str) -> BTreeSet<RouteRef> {
    let mut out = parse_refs(text);
    let w = words(text);
    let mut last: Option<RouteClass> = None;
    for (i, word) in w.iter().enumerate() {
        if let Some(c) = class_of(word) {
            last = Some(c);
        } else if word.chars().all(|c| c.is_ascii_digit()) {
            let after_list = i > 0 && w[i - 1] == "/";
            let number = word.trim_start_matches('0');
            if let (true, Some(class), false) = (after_list, last, number.is_empty()) {
                out.insert(RouteRef {
                    class,
                    number: number.to_string(),
                    modifier: String::new(),
                });
            }
        } else if word != "/" && !is_filler(word) {
            last = None;
        }
    }
    out
}

/// A Canadian way's `ref` tag: OpenStreetMap writes provincial highways as
/// bare numbers ("6;39", "16;20"), so each bare number is a highway number
/// here. Never used on a United States way.
pub fn parse_way_ref_ca(text: &str) -> BTreeSet<RouteRef> {
    let mut out = parse_refs(text);
    for part in text.split(';') {
        let t = part.trim();
        let number = t.trim_start_matches('0');
        if !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()) && !number.is_empty() {
            out.insert(RouteRef {
                class: RouteClass::Bare,
                number: number.to_string(),
                modifier: String::new(),
            });
        }
    }
    out
}

/// Words that say which carriageway, not which road: "EB", "W/B",
/// "Eastbound", "Lanes".
fn is_carriageway_word(w: &str) -> bool {
    matches!(
        w,
        "EB" | "WB"
            | "NB"
            | "SB"
            | "EASTBOUND"
            | "WESTBOUND"
            | "NORTHBOUND"
            | "SOUTHBOUND"
            | "LANES"
    )
}

/// A street name folded for comparison: upper case, no punctuation, the
/// common suffixes and directions abbreviated, and the words that only say
/// which carriageway left out ("Eb. Ring Rd" and "Ring Road E/B Lanes" are
/// both RING RD).
pub fn fold_name(text: &str) -> String {
    let mut t = text.to_ascii_uppercase();
    for d in ["E/B", "W/B", "N/B", "S/B"] {
        t = t.replace(d, &d.replace('/', ""));
    }
    let w: Vec<String> = t
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty() && !is_carriageway_word(s))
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

/// A frontage or service road named after the route it runs beside
/// ("E I25 FRNTGE RD", "East I-25 Frontage Road"). Its route number names
/// the freeway, not this road, so it never matches by ref (found in batch
/// 1, 2026-12-30: fra:849336V on the I-25 frontage road attached to I-25).
pub fn is_frontage(text: &str) -> bool {
    let f = fold_name(text);
    let words: Vec<&str> = f.split(' ').collect();
    words.iter().any(|w| {
        matches!(
            *w,
            "FRONTAGE" | "FRNTGE" | "FRNTG" | "FRTG" | "FRTGE" | "FTG" | "SVC" | "SERVICE"
        )
    })
}

/// The leg's road at one place: the route refs and street names it carries.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RoadAt {
    pub refs: BTreeSet<RouteRef>,
    pub names: BTreeSet<String>,
    /// The OpenStreetMap ways the leg follows here.
    pub ways: BTreeSet<i64>,
    /// Every way the leg follows here is one-way: one carriageway of a
    /// divided road (or a one-way street).
    pub oneway: bool,
    /// A way the leg follows at this very mile is `highway=motorway`: no
    /// road there crosses a railway at grade.
    pub motorway: bool,
    /// Names that reach this mile only through the 0.2-mile slack around
    /// a way that does not itself cover it: a gap in the leg's way list. A
    /// match by one of them is weak (see `weak.rs`).
    pub slack_names: BTreeSet<String>,
    /// Refs and names that are here only because the leg's archived line
    /// follows a map road way that carries them (`follow.rs`): a match by
    /// one of them alone says so ([`RoadMatch::Followed`]).
    pub followed_refs: BTreeSet<RouteRef>,
    pub followed_names: BTreeSet<String>,
    /// Each followed road as added: `[ref, name]`, read the Canadian way,
    /// and the metres the line follows it.
    pub followed_roads: Vec<([String; 2], bool, f64)>,
}

impl RoadAt {
    /// Add a road the archived line follows here (`follow.rs`): its ref,
    /// read the Canadian way when `canadian`, and its name. Whatever the
    /// leg's own ways and checkpoints did not already give is marked.
    pub fn add_followed(&mut self, way_ref: &str, name: &str, canadian: bool, len_m: f64) {
        self.followed_roads
            .push(([way_ref.to_string(), name.to_string()], canadian, len_m));
        let mut more = RoadAt::default();
        if canadian {
            more.add_way_ref_ca(way_ref);
        }
        more.add_ref_text(way_ref);
        more.add_name(name);
        for r in more.refs {
            if self.refs.insert(r.clone()) {
                self.followed_refs.insert(r);
            }
        }
        for n in more.names {
            // A name the leg reached only across a gap in its way list is
            // the follow's too: a match by it says road_followed.
            let was_slack = self.slack_names.remove(&n);
            if self.names.insert(n.clone()) || was_slack {
                self.followed_names.insert(n);
            }
        }
    }

    /// The road without what only the archived line's follow gave it.
    fn without_followed(&self) -> RoadAt {
        let mut r = self.clone();
        r.refs.retain(|x| !self.followed_refs.contains(x));
        r.names.retain(|x| !self.followed_names.contains(x));
        r.followed_refs.clear();
        r.followed_names.clear();
        r.followed_roads.clear();
        r
    }

    /// The longest follow among the followed roads that alone give a match.
    fn followed_len(&self, again: &impl Fn(&RoadAt) -> RoadMatch) -> Option<f64> {
        self.followed_roads
            .iter()
            .filter(|(r, ca, _)| {
                let mut one = RoadAt::default();
                one.add_followed(&r[0], &r[1], *ca, 0.0);
                again(&one).matched()
            })
            .map(|r| r.2)
            .max_by(f64::total_cmp)
    }

    pub fn add_ref_text(&mut self, text: &str) {
        self.refs.extend(parse_refs(text));
    }

    /// A Canadian way's `ref` tag (see [`parse_way_ref_ca`]).
    pub fn add_way_ref_ca(&mut self, text: &str) {
        self.refs.extend(parse_way_ref_ca(text));
    }

    /// A name, or several written "A / B" ("Hwy 16 / Yellowhead Highway").
    pub fn add_name(&mut self, text: &str) {
        for part in std::iter::once(text).chain(text.split(" / ")) {
            if !is_placeholder(part) {
                self.names.insert(fold_name(part));
            }
        }
        // A name that is itself a route ("US Highway 77") is a ref too.
        self.refs.extend(parse_refs(text));
    }
}

/// How a crossing record's road matched the leg's road.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoadMatch {
    /// One of the leg's own OpenStreetMap ways.
    Way(i64),
    /// A ref of the same class and number.
    Ref(String),
    /// A bare number ("Hwy 30") equal to one of the road's.
    Bare(String),
    /// The same street name.
    Name(String),
    /// A federal row and the map's level crossing that both say so.
    Pair(String),
    /// A match only by a road the leg's archived line follows here
    /// (`follow.rs`): the match it made, described.
    Followed(String),
    No,
}

impl RoadMatch {
    pub fn matched(&self) -> bool {
        !matches!(self, RoadMatch::No)
    }

    pub fn describe(&self) -> String {
        match self {
            RoadMatch::Way(w) => format!("way {w}"),
            RoadMatch::Ref(r) => format!("ref {r}"),
            RoadMatch::Bare(r) => format!("bare number {r}"),
            RoadMatch::Name(n) => format!("name {n}"),
            RoadMatch::Pair(p) => p.clone(),
            RoadMatch::Followed(m) => {
                let (what, len) = m.split_once("; followed ").unwrap_or((m, "?"));
                format!(
                    "{what}, the road the leg's archived line follows here for {len} \
                     (road_followed)"
                )
            }
            RoadMatch::No => "no".into(),
        }
    }
}

/// Whether a record's road (its ref and name text) is the road at a place.
#[cfg(test)]
pub fn road_matches(road: &RoadAt, record_ref: &str, record_name: &str) -> RoadMatch {
    road_matches_in(road, record_ref, record_name, false)
}

/// A record's road with its OpenStreetMap ways: on the leg's road when a
/// way is one the leg follows here, tried first, or by [`road_matches_in`].
pub fn road_matches_ways(
    road: &RoadAt,
    ways: &[i64],
    record_ref: &str,
    record_name: &str,
    canadian: bool,
) -> RoadMatch {
    if let Some(w) = ways.iter().find(|w| road.ways.contains(w)) {
        return RoadMatch::Way(*w);
    }
    road_matches_in(road, record_ref, record_name, canadian)
}

/// [`road_matches`], with a Canadian record's refs read by
/// [`parse_refs_ca`] when `canadian`.
pub fn road_matches_in(
    road: &RoadAt,
    record_ref: &str,
    record_name: &str,
    canadian: bool,
) -> RoadMatch {
    let m = road_matches_raw(road, record_ref, record_name, canadian);
    mark_followed(road, m, |r| {
        road_matches_raw(r, record_ref, record_name, canadian)
    })
}

/// A match that holds only with the roads the archived line follows is
/// [`RoadMatch::Followed`].
fn mark_followed(road: &RoadAt, m: RoadMatch, again: impl Fn(&RoadAt) -> RoadMatch) -> RoadMatch {
    let some = !road.followed_refs.is_empty() || !road.followed_names.is_empty();
    if m.matched() && some && !again(&road.without_followed()).matched() {
        let len = road.followed_len(&again).unwrap_or(0.0);
        RoadMatch::Followed(format!("{}; followed {len:.0} m", m.describe()))
    } else {
        m
    }
}

fn road_matches_raw(
    road: &RoadAt,
    record_ref: &str,
    record_name: &str,
    canadian: bool,
) -> RoadMatch {
    let parse = if canadian { parse_refs_ca } else { parse_refs };
    let mut theirs = parse(record_ref);
    theirs.extend(parse(record_name));
    if is_frontage(record_name) || is_frontage(record_ref) {
        // Only the frontage road's own name can match.
        theirs.clear();
    }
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

/// Whether an OpenStreetMap way (its `ref` and `name` tags) is the leg's
/// road. A way's ref is a list, "16;20" or "I 25 Business;US 20". A
/// Canadian way writes its highways as bare numbers, so its ref is read
/// with [`parse_way_ref_ca`], and a bare number matches the leg's highway
/// of that number; otherwise the way is compared as a record is.
pub fn way_matches_in(road: &RoadAt, way_ref: &str, way_name: &str, canadian: bool) -> RoadMatch {
    let m = way_matches_raw(road, way_ref, way_name, canadian);
    mark_followed(road, m, |r| way_matches_raw(r, way_ref, way_name, canadian))
}

fn way_matches_raw(road: &RoadAt, way_ref: &str, way_name: &str, canadian: bool) -> RoadMatch {
    if canadian && !is_frontage(way_name) && !is_frontage(way_ref) {
        for r in parse_way_ref_ca(way_ref) {
            if road
                .refs
                .iter()
                .any(|o| o.number == r.number && o.modifier == r.modifier)
            {
                return RoadMatch::Bare(r.to_string());
            }
        }
    }
    road_matches_raw(road, way_ref, way_name, canadian)
}

#[cfg(test)]
mod tests {
    /// A county road is its own class, however the row writes it, and a
    /// county road matches the same county road the leg follows (Wildwood,
    /// fra:625284K on CR 470). "CO" stays Colorado's state prefix.
    #[test]
    fn a_county_road_matches_by_its_number() {
        use super::*;
        let county = |n: &str| RouteRef {
            class: RouteClass::County,
            number: n.into(),
            modifier: String::new(),
        };
        for text in ["CR 470", "CR-470", "CR470", "County Road 470", "CNTY 470"] {
            assert!(parse_refs(text).contains(&county("470")), "{text}");
        }
        assert!(!parse_refs("CO 470").contains(&county("470")));
        let mut road = RoadAt::default();
        road.add_ref_text("CR 470");
        assert!(road_matches(&road, "CR470", "CR-470").matched());
        assert!(!road_matches(&road, "CR471", "").matched());
        assert_eq!(county("470").to_string(), "CR-470");
    }

    #[test]
    fn a_frontage_road_never_matches_its_freeway_by_ref() {
        use super::*;
        let mut road = RoadAt::default();
        road.add_ref_text("I-25");
        assert!(road_matches(&road, "I-25", "").matched());
        assert!(!road_matches(&road, "public", "E  I25 FRNTGE RD").matched());
        assert!(!road_matches(&road, "", "East I-25 Frontage Road").matched());
        assert!(!road_matches(&road, "cr", "i25 east frontage road").matched());
        assert!(is_frontage("I-70 SERVICE RD"));
        assert!(!is_frontage("FRONT STREET"));
    }

    /// A business, alternate, bypass, spur, truck, loop or lettered route
    /// is a different road from its parent, written before or after the
    /// number; Colorado's segment letters are not routes.
    #[test]
    fn a_route_kind_never_matches_its_parent() {
        use super::*;
        let mut road = RoadAt::default();
        road.add_ref_text("US-20");
        road.add_ref_text("I-35");
        for t in [
            "US 20 Business",
            "Business US 20",
            "BUS US-20",
            "US 20 Alt",
            "ALT US 20",
            "US 20 Bypass",
            "US 20 Spur",
            "US 20 Truck",
            "US 20 Loop",
            "US 20A",
            "US Route 20B",
            "I-35W",
            "I 35E",
        ] {
            assert!(!road_matches(&road, t, "").matched(), "{t}");
        }
        assert!(road_matches(&road, "US 20", "").matched());
        let mut alt = RoadAt::default();
        alt.add_ref_text("US 14A");
        assert!(road_matches(&alt, "US Route 14A", "").matched());
        assert!(!road_matches(&alt, "US 14", "").matched());
        assert_eq!(cdot_segment_ref("US 385C"), "US 385");
        assert_eq!(cdot_segment_ref("SH 14C / x"), "SH 14 / x");
        assert_eq!(refs("21ST AVE"), Vec::<String>::new());
    }

    /// A way's ref is a list. "16;20" on Railway Avenue in Yorkton is
    /// highways 16 and 20; the leg on Highway 16 is that road.
    #[test]
    fn a_canadian_way_ref_list_matches_each_highway_in_it() {
        use super::*;
        let mut road = RoadAt::default();
        road.add_name("Hwy 16");
        road.add_name("Yellowhead Hwy");
        assert!(way_matches_in(&road, "16;20", "Railway Avenue", true).matched());
        assert!(way_matches_in(&road, "16", "Yellowhead Route", true).matched());
        assert!(!way_matches_in(&road, "20", "Railway Avenue", true).matched());
        assert!(!way_matches_in(&road, "16", "Railway Avenue", false).matched());
        let mut us = RoadAt::default();
        us.add_ref_text("US-20");
        assert!(way_matches_in(
            &us,
            "I 25 Business;US 20;US 26",
            "North Beverly Street",
            false
        )
        .matched());
    }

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

    /// The Saskatchewan records the review found left off, each with the
    /// OpenStreetMap tags of the way the leg drives there.
    #[test]
    fn canadian_bare_refs_and_carriageway_words_find_the_legs_own_road() {
        let ca_way = |reference: &str, name: &str, leg: &str| {
            let mut road = RoadAt::default();
            road.add_ref_text(leg);
            road.add_name(leg);
            road.add_way_ref_ca(reference);
            road.add_name(name);
            road
        };
        // tc:26883, Weyburn to Regina mile 43.95: the way is ref "6;39".
        let road = ca_way("6;39", "CanAm Highway", "Hwy 39");
        assert!(road_matches_in(&road, "Hwy 6", "Hwy 6", true).matched());
        // tc:28683, Saskatoon to Yorkton mile 103: ref "16;20", and the
        // row names two highways.
        let road = ca_way(
            "16;20",
            "Trans Canada Highway: Yellowhead Route",
            "Hwy 16 / Yellowhead Highway",
        );
        assert_eq!(
            parse_refs_ca("Hwy 6 & 16")
                .iter()
                .map(|r| r.to_string())
                .collect::<Vec<_>>(),
            vec!["HWY-16", "HWY-6"]
        );
        assert!(road_matches_in(&road, "Hwy 6 & 16", "Hwy 6 & 16", true).matched());
        // tc:45060, Saskatoon to Yorkton mile 15.73: the leg is named
        // "Hwy 16 / Yellowhead Highway".
        let road = ca_way(
            "16",
            "Trans Canada Highway: Yellowhead Route",
            "Hwy 16 / Yellowhead Highway",
        );
        assert!(road_matches_in(&road, "", "Yellowhead Hwy", true).matched());
        // tc:34404, tc:34405, tc:34406 on Regina's Ring Road.
        let road = ca_way("", "Ring Road", "Hwy 11");
        for name in ["Eb. Ring Rd", "Ring Road E/B Lanes", "Wb. Ring Rd"] {
            assert!(road_matches_in(&road, "", name, true).matched(), "{name}");
        }
    }

    #[test]
    fn a_united_states_lone_number_is_still_not_a_route() {
        assert!(refs("6051").is_empty());
        assert_eq!(refs("Hwy 6 & 16"), vec!["HWY-6"]);
        let mut road = RoadAt::default();
        road.add_ref_text("US 30;NE 92");
        assert!(!road_matches(&road, "", "Road 92").matched());
    }
}
