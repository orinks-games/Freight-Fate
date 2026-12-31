//! Route codes said as the words a driver uses.
//!
//! The map carries route codes with letters in front: "OR 99", "SR 17",
//! "CR 12", "NB 144", "Hwy 401". A screen reader spells them ("O R 99") or
//! reads them as a word ("or 99"). [`spoken_route`] turns one code into what
//! a GPS voice and the local sign say (owner, 2026-12-09: "as long as its
//! still realistic"; director ruling of the same day):
//!
//! - a US state code says the state's name, "Oregon 99", but only in that
//!   state or a state or province next to it, so a code read off the wrong
//!   road is never named as another state's highway;
//! - SR is State Road in Florida and Indiana and State Route elsewhere; CR is
//!   County Route in New York and New Jersey and County Road elsewhere; SH is
//!   State Highway;
//! - a province's code, and the Yellowhead, Crowsnest and Trans-Canada
//!   codes, take the province's word from [`provincial_route`]; Manitoba's PR
//!   is Provincial Road, Ontario's RR Regional Road;
//! - Michigan's M and Kansas's K gain only their dash, "M-85", as signed;
//! - US, I, FM, RM, Quebec's A and the US PR stay byte for byte;
//! - Bus, Alt, Byp, Trk and Conn after the number become Business,
//!   Alternate, Bypass, Truck and Connector.
//!
//! Nothing else changes: the number, a letter after it and a direction stay
//! as read. A code not on this list is left as read. Applied at load; the
//! stored data stays as read.

use super::national_network::city_key_state_country;
use super::street_route_refs::street_label;
use super::world_models::provincial_route;

/// US state and District of Columbia codes with their names, as
/// `data/world_data/geo.json` spells them (a test holds the two equal).
pub const US_STATES: &[(&str, &str)] = &[
    ("AK", "Alaska"),
    ("AL", "Alabama"),
    ("AR", "Arkansas"),
    ("AZ", "Arizona"),
    ("CA", "California"),
    ("CO", "Colorado"),
    ("CT", "Connecticut"),
    ("DC", "District of Columbia"),
    ("DE", "Delaware"),
    ("FL", "Florida"),
    ("GA", "Georgia"),
    ("HI", "Hawaii"),
    ("IA", "Iowa"),
    ("ID", "Idaho"),
    ("IL", "Illinois"),
    ("IN", "Indiana"),
    ("KS", "Kansas"),
    ("KY", "Kentucky"),
    ("LA", "Louisiana"),
    ("MA", "Massachusetts"),
    ("MD", "Maryland"),
    ("ME", "Maine"),
    ("MI", "Michigan"),
    ("MN", "Minnesota"),
    ("MO", "Missouri"),
    ("MS", "Mississippi"),
    ("MT", "Montana"),
    ("NC", "North Carolina"),
    ("ND", "North Dakota"),
    ("NE", "Nebraska"),
    ("NH", "New Hampshire"),
    ("NJ", "New Jersey"),
    ("NM", "New Mexico"),
    ("NV", "Nevada"),
    ("NY", "New York"),
    ("OH", "Ohio"),
    ("OK", "Oklahoma"),
    ("OR", "Oregon"),
    ("PA", "Pennsylvania"),
    ("RI", "Rhode Island"),
    ("SC", "South Carolina"),
    ("SD", "South Dakota"),
    ("TN", "Tennessee"),
    ("TX", "Texas"),
    ("UT", "Utah"),
    ("VA", "Virginia"),
    ("VT", "Vermont"),
    ("WA", "Washington"),
    ("WI", "Wisconsin"),
    ("WV", "West Virginia"),
    ("WY", "Wyoming"),
];

/// States and provinces that share a land border (a single corner point, as
/// at Four Corners, does not count), from the US Census Bureau's state
/// boundaries and the Canada-United States boundary. Each pair once.
const NEIGHBOURS: &[(&str, &str)] = &[
    ("AL", "FL"),
    ("AL", "GA"),
    ("AL", "MS"),
    ("AL", "TN"),
    ("AR", "LA"),
    ("AR", "MO"),
    ("AR", "MS"),
    ("AR", "OK"),
    ("AR", "TN"),
    ("AR", "TX"),
    ("AZ", "CA"),
    ("AZ", "NM"),
    ("AZ", "NV"),
    ("AZ", "UT"),
    ("CA", "NV"),
    ("CA", "OR"),
    ("CO", "KS"),
    ("CO", "NE"),
    ("CO", "NM"),
    ("CO", "OK"),
    ("CO", "UT"),
    ("CO", "WY"),
    ("CT", "MA"),
    ("CT", "NY"),
    ("CT", "RI"),
    ("DC", "MD"),
    ("DC", "VA"),
    ("DE", "MD"),
    ("DE", "NJ"),
    ("DE", "PA"),
    ("FL", "GA"),
    ("GA", "NC"),
    ("GA", "SC"),
    ("GA", "TN"),
    ("IA", "IL"),
    ("IA", "MN"),
    ("IA", "MO"),
    ("IA", "NE"),
    ("IA", "SD"),
    ("IA", "WI"),
    ("ID", "MT"),
    ("ID", "NV"),
    ("ID", "OR"),
    ("ID", "UT"),
    ("ID", "WA"),
    ("ID", "WY"),
    ("IL", "IN"),
    ("IL", "KY"),
    ("IL", "MO"),
    ("IL", "WI"),
    ("IN", "KY"),
    ("IN", "MI"),
    ("IN", "OH"),
    ("KS", "MO"),
    ("KS", "NE"),
    ("KS", "OK"),
    ("KY", "MO"),
    ("KY", "OH"),
    ("KY", "TN"),
    ("KY", "VA"),
    ("KY", "WV"),
    ("LA", "MS"),
    ("LA", "TX"),
    ("MA", "NH"),
    ("MA", "NY"),
    ("MA", "RI"),
    ("MA", "VT"),
    ("MD", "PA"),
    ("MD", "VA"),
    ("MD", "WV"),
    ("ME", "NH"),
    ("MI", "OH"),
    ("MI", "WI"),
    ("MN", "ND"),
    ("MN", "SD"),
    ("MN", "WI"),
    ("MO", "NE"),
    ("MO", "OK"),
    ("MO", "TN"),
    ("MS", "TN"),
    ("MT", "ND"),
    ("MT", "SD"),
    ("MT", "WY"),
    ("NC", "SC"),
    ("NC", "TN"),
    ("NC", "VA"),
    ("ND", "SD"),
    ("NE", "SD"),
    ("NE", "WY"),
    ("NH", "VT"),
    ("NJ", "NY"),
    ("NJ", "PA"),
    ("NM", "OK"),
    ("NM", "TX"),
    ("NV", "OR"),
    ("NV", "UT"),
    ("NY", "PA"),
    ("NY", "VT"),
    ("OH", "PA"),
    ("OH", "WV"),
    ("OK", "TX"),
    ("OR", "WA"),
    ("PA", "WV"),
    ("SD", "WY"),
    ("TN", "VA"),
    ("UT", "WY"),
    ("VA", "WV"),
    // Across the Canadian border.
    ("AK", "BC"),
    ("AK", "YT"),
    ("WA", "BC"),
    ("ID", "BC"),
    ("MT", "BC"),
    ("MT", "AB"),
    ("MT", "SK"),
    ("ND", "SK"),
    ("ND", "MB"),
    ("MN", "MB"),
    ("MN", "ON"),
    ("MI", "ON"),
    ("NY", "ON"),
    ("NY", "QC"),
    ("VT", "QC"),
    ("NH", "QC"),
    ("ME", "QC"),
    ("ME", "NB"),
];

/// The banner words a ref abbreviates after its number, spelled out.
fn banner_word(word: &str) -> Option<&'static str> {
    match word {
        "Bus" => Some("Business"),
        "Alt" => Some("Alternate"),
        "Byp" => Some("Bypass"),
        "Trk" => Some("Truck"),
        "Conn" => Some("Connector"),
        _ => None,
    }
}

/// The name of a US state code ("OR" is Oregon).
pub fn us_state_name(code: &str) -> Option<&'static str> {
    US_STATES
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, name)| *name)
}

/// The code for a state's or province's code or name ("Oregon" is "OR").
pub fn state_code(code_or_name: &str) -> Option<&'static str> {
    let key = code_or_name.trim();
    US_STATES
        .iter()
        .find(|(c, n)| *c == key || *n == key)
        .map(|(c, _)| *c)
        .or_else(|| province_code(key))
}

fn province_code(key: &str) -> Option<&'static str> {
    const PROVINCES: &[&str] = &[
        "BC", "AB", "SK", "MB", "ON", "QC", "NB", "NS", "PE", "NL", "YT", "NT", "NU",
    ];
    if let Some(code) = PROVINCES.iter().find(|c| **c == key) {
        return Some(code);
    }
    crate::models::economy::CANADA_DIESEL_CENTS_PER_L
        .iter()
        .find(|(_, name, _)| *name == key)
        .map(|(code, _, _)| *code)
        .or_else(|| matches!(key, "Newfoundland and Labrador").then_some("NL"))
}

fn is_province(code: &str) -> bool {
    province_code(code).is_some()
}

fn neighbours(a: &str, b: &str) -> bool {
    a == b
        || NEIGHBOURS
            .iter()
            .any(|(x, y)| (*x == a && *y == b) || (*x == b && *y == a))
}

/// A ref split into its code, its number as read, and the words after it:
/// "OR 99E" is ("OR", "99E", ""), "I 40 Bus" ("I", "40", "Bus"), "K-10"
/// ("K", "10", ""), "BC5" ("BC", "5", "").
fn split_ref(chunk: &str) -> Option<(&str, &str, &str)> {
    let chunk = chunk.trim();
    let code_end = chunk.find(|c: char| !c.is_ascii_alphabetic())?;
    let code = &chunk[..code_end];
    if code.is_empty() {
        return None;
    }
    let after = &chunk[code_end..];
    let after = after
        .strip_prefix('-')
        .or_else(|| after.strip_prefix(' '))
        .unwrap_or(after);
    if !after.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let number_end = after.find(' ').unwrap_or(after.len());
    Some((code, &after[..number_end], after[number_end..].trim_start()))
}

/// `rest` with its banner words spelled out.
fn spell_banners(rest: &str) -> String {
    rest.split(' ')
        .map(|w| banner_word(w).unwrap_or(w))
        .collect::<Vec<_>>()
        .join(" ")
}

fn with_rest(head: String, rest: &str) -> String {
    if rest.is_empty() {
        head
    } else {
        format!("{head} {}", spell_banners(rest))
    }
}

/// The words a driver uses for one route ref (`chunk`, as "OR 99", "SR-17"
/// or "NB 144 North") on a road in `state` (the code of the state or
/// province the label is in). None keeps the ref as read. See the module
/// docs for the table.
pub fn spoken_route(state: &str, chunk: &str) -> Option<String> {
    let (code, number, rest) = split_ref(chunk)?;
    let canadian_here = is_province(state);
    let head = match code {
        // Kept as signed: the banner words alone change.
        "US" | "I" | "FM" | "RM" | "A" | "PR" if !(code == "PR" && canadian_here) => {
            let spelled = spell_banners(rest);
            let chunk = chunk.trim();
            let head = &chunk[..chunk.len() - rest.len()];
            return (spelled != rest).then(|| format!("{head}{spelled}"));
        }
        "M" if state == "MI" => format!("M-{number}"),
        "K" if state == "KS" => format!("K-{number}"),
        "SR" if matches!(state, "FL" | "IN") => format!("State Road {number}"),
        "SR" => format!("State Route {number}"),
        "SH" => format!("State Highway {number}"),
        "CR" if matches!(state, "NY" | "NJ") => format!("County Route {number}"),
        "CR" => format!("County Road {number}"),
        "RR" if canadian_here => format!("Regional Road {number}"),
        "PR" => format!("Provincial Road {number}"),
        "Hwy" => match provincial_route(state, &format!("{state} {number}")) {
            Some(named) if canadian_here => named,
            _ => format!("Highway {number}"),
        },
        "YK" => provincial_route("YT", &format!("YT {number}"))?,
        "PTH" => provincial_route("MB", &format!("MB {number}"))?,
        "YH" | "CN" | "TCH" if canadian_here => {
            provincial_route(state, &format!("{state} {number}"))?
        }
        _ if is_province(code) => provincial_route(code, &format!("{code} {number}"))?,
        _ => {
            let name = us_state_name(code)?;
            if !neighbours(code, state) {
                return None;
            }
            format!("{name} {number}")
        }
    };
    Some(with_rest(head, rest))
}

/// Route words a street's own name can carry before its number.
fn names_route(name: &str, chunk: &str, spoken: &str) -> bool {
    let Some((code, number, _)) = split_ref(chunk) else {
        return false;
    };
    let words: Vec<&str> = name.split_whitespace().collect();
    let spoken_word = spoken.split(' ').next().unwrap_or("");
    words.windows(2).any(|pair| {
        let digits = pair[1].trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
        (digits == number || digits.split('/').any(|n| n == number))
            && (matches!(
                pair[0],
                "Highway" | "Hwy" | "Route" | "Road" | "Trunk" | "Autoroute" | "Interstate"
            ) || pair[0] == code
                || pair[0] == spoken_word)
    })
}

/// `name`'s refs (the `;` list in its parentheses) with each lettered code
/// said as words, and a ref the name already says left out: "Highway 99 (OR
/// 99)" is "Highway 99"; "Klondike Highway (YK 2)" is "Klondike Highway
/// (Highway 2)". Bare numbers are left to the caller.
pub fn spoken_refs_in_parentheses(state: &str, name: &str, refs: &str) -> Option<String> {
    let mut changed = false;
    let mut kept: Vec<String> = Vec::new();
    for chunk in refs.split(';').map(str::trim) {
        let spoken = spoken_route(state, chunk);
        let said = spoken.as_deref().unwrap_or(chunk);
        if split_ref(chunk).is_some() && names_route(name, chunk, said) {
            changed = true;
            continue;
        }
        if let Some(spoken) = spoken {
            changed = true;
            kept.push(spoken);
        } else {
            kept.push(chunk.to_string());
        }
    }
    changed.then(|| kept.join(separator(refs)))
}

/// The `;` separator a ref list was written with, with or without a space.
fn separator(refs: &str) -> &'static str {
    if refs.contains("; ") {
        "; "
    } else {
        ";"
    }
}

/// A whole label that is only refs ("SR 1718", "I 70 Bus;US 6"), each said
/// as words; None when the label is not all refs or nothing changes.
pub fn spoken_ref_list(state: &str, label: &str) -> Option<String> {
    let chunks: Vec<&str> = label.split(';').map(str::trim).collect();
    if label.trim().is_empty() || !chunks.iter().all(|c| split_ref(c).is_some()) {
        return None;
    }
    let mut changed = false;
    let out: Vec<String> = chunks
        .iter()
        .map(|chunk| match spoken_route(state, chunk) {
            Some(spoken) => {
                changed = true;
                spoken
            }
            None => chunk.to_string(),
        })
        .collect();
    changed.then(|| out.join(separator(label)))
}

/// An exit's via ("OR 99;US 20 Bus") said as words for an exit in `state`
/// (a code or name); every chunk that is not a ref stays as read.
pub fn spoken_via(state: &str, via: &str) -> String {
    let Some(code) = state_code(state) else {
        return via.to_string();
    };
    if via.trim().is_empty() {
        return via.to_string();
    }
    via.split(';')
        .map(|chunk| match spoken_route(code, chunk) {
            Some(spoken) => {
                let lead = &chunk[..chunk.len() - chunk.trim_start().len()];
                format!("{lead}{spoken}")
            }
            None => chunk.to_string(),
        })
        .collect::<Vec<_>>()
        .join(";")
}

/// A leg's highway name said as words: each part between " / " that is a
/// ref is named for the leg's start (`state`) and, for a Canadian "Hwy N",
/// the province's word only when both ends are in that province (`same`).
pub fn spoken_leg_highway(state: &str, same_province: bool, highway: &str) -> String {
    highway
        .split(" / ")
        .map(|part| {
            let Some((code, number, rest)) = split_ref(part) else {
                return part.to_string();
            };
            if code == "Hwy" && is_province(state) && !same_province {
                return with_rest(format!("Highway {number}"), rest);
            }
            spoken_route(state, part).unwrap_or_else(|| part.to_string())
        })
        .collect::<Vec<_>>()
        .join(" / ")
}

/// A complete compass + numbered street label. Leave signs, names with
/// initials, and other uses of St (including Saint) alone.
pub(crate) fn numbered_street(road: &str) -> Option<String> {
    let (direction, number) = road.strip_suffix(" St")?.split_once(' ')?;
    let direction = match direction {
        "E" => "East",
        "W" => "West",
        "N" => "North",
        "S" => "South",
        _ => return None,
    };
    let ordinal = match number {
        "1st" => "First",
        "2nd" => "Second",
        "3rd" => "Third",
        "4th" => "Fourth",
        "5th" => "Fifth",
        "6th" => "Sixth",
        "7th" => "Seventh",
        "8th" => "Eighth",
        "9th" => "Ninth",
        "10th" => "Tenth",
        _ => return None,
    };
    Some(format!("{direction} {ordinal} Street"))
}

/// A leg's road (`road`, its highway or street name) as the GPS says it on
/// a leg from city key `from_city` to `to_city`: a highway name through
/// [`spoken_leg_highway`], a street label with refs in parentheses through
/// [`street_label`]. The stored name stays as read; it is the leg's identity.
pub fn spoken_road(from_city: &str, to_city: &str, road: &str) -> String {
    if let Some(street) = numbered_street(road) {
        return street;
    }
    let Some((state, country)) = city_key_state_country(from_city) else {
        return road.to_string();
    };
    let state = state.to_ascii_uppercase();
    if road.ends_with(')') && road.contains(" (") {
        return street_label(&state, matches!(country, "ca"), road);
    }
    let same = city_key_state_country(to_city).is_some_and(|(s, _)| s.eq_ignore_ascii_case(&state));
    spoken_leg_highway(&state, same, road)
}

#[cfg(test)]
#[path = "route_words_tests.rs"]
mod tests;
