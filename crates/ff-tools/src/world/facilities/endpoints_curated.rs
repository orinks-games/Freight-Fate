//! A curated site keeps its own business (`facility-endpoints
//! --curated-by-name`).
//!
//! The trade matcher picks, for each facility type, the best-ranked object of
//! that trade near the pin. That suits a generated stand-in ("Anchorage Cross
//! Dock"), which names no business. A curated site names one: "Costco
//! Anchorage Dimond" is a Costco. Run on the Alaska sites on 2026-12-09, the
//! trade matcher put Costco on "Greatlands Food", Carlile's terminal on
//! "Paragon Distributing" and Spenard Builders Supply on a gravel pit, each
//! the nearest object of the trade and each another business. A chain routed
//! to one leads the driver to the wrong gate.
//!
//! With the flag, a curated site (a location that is not a template, not a
//! representative spot and not a named stand-in) whose row this run chose
//! takes only an object whose name shares a word of
//! the site's own name, within [`NAME_REACH_MI`] of its pin: READ, the same
//! business on the map. With none it is a labelled fallback that names the
//! object the trade matcher would have taken, so the evidence stays readable.
//!
//! Such an endpoint skips the freight-site tag screen in
//! `facility-approaches`: the screen asks whether an object of unknown
//! business looks like a freight site, and here the business is known by
//! name. A Costco or a Safeway is mapped as a shop and receives its freight
//! at its own dock.

use super::common::{haversine_mi, Target};
use super::endpoints::Candidate;
use super::endpoints_record::{fallback_record, sourced_record};
use crate::pyjson::Value;

/// Every mapping this rule writes carries these words, so a later stage
/// can tell a site held by its own name from one the trade matcher chose.
pub const CURATED_MARK: &str = "curated site's";

/// Whether an endpoint row's source note says the name rule placed it.
pub fn placed_by_name(endpoint_source_note: &str) -> bool {
    endpoint_source_note.contains(CURATED_MARK)
}

/// How far from a curated pin the same business may be mapped. The pins were
/// placed from the operator's own address, so the object is at most a lot
/// away; a mile covers a large terminal's far corner and no other town.
pub const NAME_REACH_MI: f64 = 1.0;

/// Words that say what kind of place a site is, not whose it is.
const GENERIC_WORDS: &[&str] = &[
    "alaska",
    "anchorage",
    "fairbanks",
    "center",
    "centre",
    "distribution",
    "warehouse",
    "terminal",
    "shipping",
    "service",
    "services",
    "facility",
    "plant",
    "yard",
    "depot",
    "station",
    "store",
    "company",
    "street",
    "avenue",
    "highway",
    "road",
    "drive",
    "west",
    "east",
    "north",
    "south",
    "the",
    "and",
    "inc",
    "llc",
    "ltd",
    "supply",
    "industrial",
    "freight",
    "prudhoe",
    "transport",
    "transportation",
    "seafoods",
    "seafood",
    "processing",
    "port",
    "dock",
    "mine",
    "products",
    "building",
    "bulk",
    "sales",
    "market",
    "travel",
];

/// The words of a name that can say whose a site is: lower case, at least
/// four letters, not a place or kind word, not the city's own name. Words in
/// parentheses (an address or a store number) are left out.
pub fn brand_words(name: &str, city_words: &[String]) -> Vec<String> {
    let mut text = String::new();
    let mut depth = 0;
    for ch in name.chars() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if depth == 0 => text.push(ch),
            _ => {}
        }
    }
    text.split(|c: char| !c.is_alphanumeric() && c != '\'')
        .map(|w| w.trim_matches('\'').to_lowercase())
        .filter(|w| w.chars().count() >= 4)
        .filter(|w| !GENERIC_WORDS.contains(&w.as_str()))
        .filter(|w| !city_words.contains(w))
        .collect()
}

/// The words of a city key's spoken name (`fort_knox_ak_us` -> fort, knox).
pub fn city_words(city: &str) -> Vec<String> {
    let parts: Vec<&str> = city.split('_').collect();
    let keep = parts.len().saturating_sub(2);
    parts[..keep].iter().map(|w| w.to_string()).collect()
}

/// Words that say what a business sells, not whose it is: they count only
/// beside a word that names the business.
const WEAK_WORDS: &[&str] = &["fuel", "camp", "lumber", "express"];

/// Whether two names name the same business: the brand words of one are all
/// in the other (Costco and Costco Dimond; Carlile and Carlile Enterprises),
/// or the two lead with the same word and share at least two (Madison Lumber
/// and Hardware, mapped as "Madison Lumber & Harware"). One shared word that
/// leads both is not enough: Sourdough Express is not Sourdough Fuel. A
/// match on weak words alone never counts.
pub fn same_business(site: &str, object: &str, city: &[String]) -> bool {
    let a = brand_words(site, city);
    let b = brand_words(object, city);
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let shared: Vec<&String> = a.iter().filter(|w| b.contains(w)).collect();
    if shared.iter().all(|w| WEAK_WORDS.contains(&w.as_str())) {
        return false;
    }
    let contained = a.iter().all(|w| b.contains(w)) || b.iter().all(|w| a.contains(w));
    contained || (a[0] == b[0] && shared.len() >= 2)
}

/// A stand-in the world file names as one ("Mat-Su Valley freight stand-in
/// (Palmer)") names no business, so the name rule does not apply to it.
pub fn is_stand_in(name: &str) -> bool {
    name.to_lowercase().contains("stand-in")
}

/// A named site object in reach of a city.
#[derive(Clone, Debug, PartialEq)]
pub struct NamedObject {
    pub source_ref: String,
    /// The name it is known by (name, else operator, else brand).
    pub name: String,
    /// Its operator and brand, which also say whose it is.
    pub owner: String,
    pub lat: f64,
    pub lon: f64,
}

/// The OpenStreetMap object a curated location's own source note cites
/// ("OpenStreetMap way 599467167"), as a `way/599467167` reference.
pub fn cited_object(note: &str) -> Option<String> {
    let at = note.find("OpenStreetMap ")?;
    let mut words = note[at + "OpenStreetMap ".len()..].split_whitespace();
    let kind = words.next()?;
    let id: String = words
        .next()?
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    (matches!(kind, "way" | "node" | "relation") && !id.is_empty()).then(|| format!("{kind}/{id}"))
}

/// The row a curated target stands on: the sweep's own row when it already
/// names the same business, else the nearest same-named object in reach,
/// else a labelled fallback.
pub fn curated_row(target: &Target, swept: &Value, named: &[NamedObject], accessed: &str) -> Value {
    let city = city_words(&target.city);
    let as_endpoint = |o: &NamedObject, mapping: &str| {
        let cand = Candidate {
            roles: vec![target.facility_type.clone()],
            name: o.name.clone(),
            lat: o.lat,
            lon: o.lon,
            score: 0,
            source_ref: o.source_ref.clone(),
            mapping: mapping.into(),
            matches: Vec::new(),
        };
        Value::Object(sourced_record(target, &cand, accessed, None))
    };
    // The location's own note cites the object it was placed on: READ.
    if let Some(cited) = cited_object(&target.source_note) {
        if swept.get("source_ref").and_then(Value::as_str) == Some(cited.as_str()) {
            return swept.clone();
        }
        if let Some(o) = named.iter().find(|o| o.source_ref == cited) {
            return as_endpoint(o, "the object the curated site's own source note cites");
        }
    }
    // A name made only of place and kind words ("Fort Knox Mine", "Port
    // MacKenzie") cannot be checked against a business; the sweep stands.
    if brand_words(&target.name, &city).is_empty() {
        return swept.clone();
    }
    let swept_name = swept
        .get("endpoint_name")
        .and_then(Value::as_str)
        .unwrap_or("");
    let backed = swept.get("source_backed") == Some(&Value::Bool(true));
    if backed && same_business(&target.name, swept_name, &city) {
        return swept.clone();
    }
    // An object named for the business beats one only operated by it (the
    // Pilot lot, not its CAT scale), the fuller name beats a partial one
    // (BJ's Wholesale Club, not BJ's Gas), then the nearer one.
    let site_words = brand_words(&target.name, &city);
    let shared = |name: &str| {
        let words = brand_words(name, &city);
        site_words.iter().filter(|w| words.contains(w)).count()
    };
    let best = named
        .iter()
        .filter_map(|o| {
            let d = haversine_mi(target.lat, target.lon, o.lat, o.lon);
            if d > NAME_REACH_MI {
                return None;
            }
            if same_business(&target.name, &o.name, &city) {
                Some((0u8, usize::MAX - shared(&o.name), d, o))
            } else if same_business(&target.name, &o.owner, &city) {
                Some((1u8, usize::MAX - shared(&o.owner), d, o))
            } else {
                None
            }
        })
        .min_by(|a, b| {
            a.0.cmp(&b.0)
                .then(a.1.cmp(&b.1))
                .then_with(|| a.2.total_cmp(&b.2))
                .then_with(|| a.3.source_ref.cmp(&b.3.source_ref))
        });
    if let Some((_, _, _, o)) = best {
        return as_endpoint(
            o,
            "the object's name or operator names the curated site's business",
        );
    }
    let reason = if backed {
        format!(
            "Curated site: no mapped object within {NAME_REACH_MI} mile of the pin carries its \
             name; the nearest object of its trade, {swept_name}, is another business, so it \
             is not used."
        )
    } else {
        format!("Curated site: no mapped object within {NAME_REACH_MI} mile of the pin carries its name.")
    };
    let mut row = fallback_record(target, &reason);
    // The player still hears the curated name; the record says plainly that
    // the approach ends at a stand-in on the curated pin.
    row.insert(
        "source_note",
        format!(
            "Stand-in: the approach ends at the curated pin for {}, not at a mapped \
             object; the site's kind there is assumed.",
            target.name
        )
        .into(),
    );
    Value::Object(row)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(name: &str) -> Target {
        Target {
            facility_id: "anchorage-ak-us:retail_distribution:costco".into(),
            city: "anchorage_ak_us".into(),
            state: "Alaska".into(),
            country: "US".into(),
            name: name.into(),
            facility_type: "retail_distribution".into(),
            lat: 61.14,
            lon: -149.87,
            city_lat: 61.2,
            city_lon: -149.9,
            estimated: false,
            source_note: String::new(),
        }
    }

    #[test]
    fn brand_words_drop_kind_place_and_address() {
        let city = city_words("anchorage_ak_us");
        assert_eq!(
            brand_words("Costco Anchorage Dimond (330 W Dimond Blvd)", &city),
            ["costco", "dimond"]
        );
        assert_eq!(
            brand_words("Carlile Anchorage Shipping Terminal", &city),
            ["carlile"]
        );
        assert!(same_business("Costco Anchorage Dimond", "Costco", &city));
        assert!(!same_business(
            "Costco Anchorage Dimond",
            "Greatlands Food",
            &city
        ));
        assert!(!same_business(
            "Spenard Builders Supply Anchorage Distribution Center",
            "Sand & Gravel Operations",
            &city
        ));
        let fai = city_words("fairbanks_ak_us");
        assert!(!same_business(
            "Sourdough Express Fairbanks Terminal",
            "Sourdough Bulk Fuel Depot",
            &fai
        ));
        assert!(same_business(
            "Sourdough Fuel (1688 Airport Way)",
            "Sourdough Fuel",
            &fai
        ));
        let ket = city_words("ketchikan_ak_us");
        assert!(same_business(
            "Madison Lumber and Hardware",
            "Madison Lumber & Harware - True Value",
            &ket
        ));
        let dh = city_words("deadhorse_ak_us");
        assert!(!same_business(
            "Carlile Prudhoe Bay Shipping Terminal",
            "Prudhoe Bay Hotel",
            &dh
        ));
        assert!(!same_business(
            "Glennallen Fuel & Service",
            "Hub Fuel",
            &city_words("glennallen_ak_us")
        ));
    }

    #[test]
    fn another_business_of_the_trade_is_refused_for_the_same_name() {
        let t = target("Costco Anchorage Dimond");
        let swept = Value::Object(crate::pyobj! {
            "endpoint_name" => "Greatlands Food", "source_backed" => true,
        });
        let obj = |r: &str, name: &str, owner: &str, lat: f64, lon: f64| NamedObject {
            source_ref: r.into(),
            name: name.into(),
            owner: owner.into(),
            lat,
            lon,
        };
        let named = vec![
            obj("way/1", "Greatlands Food", "", 61.141, -149.871),
            obj("way/2", "Costco", "", 61.142, -149.872),
            obj("way/3", "Costco", "", 61.3, -149.8),
        ];
        let row = curated_row(&t, &swept, &named, "2026-12-09");
        assert_eq!(
            row.get("endpoint_name").and_then(Value::as_str),
            Some("Costco")
        );
        assert_eq!(row.get("source_ref").and_then(Value::as_str), Some("way/2"));
        // A name with no business in it leaves the sweep's row alone.
        let mut mine = target("Fort Knox Mine");
        mine.city = "fort_knox_ak_us".into();
        let swept_mine = Value::Object(crate::pyobj! { "endpoint_name" => "Fort Knox Mine" });
        assert_eq!(
            curated_row(&mine, &swept_mine, &named, "2026-12-09"),
            swept_mine
        );
        // The operator names the business; the note's cited object wins.
        let mut kinross = target("Kinross Fort Knox Mine");
        kinross.city = "fort_knox_ak_us".into();
        kinross.lat = 64.9987;
        kinross.lon = -147.3386;
        let pit = vec![obj(
            "way/599467167",
            "Fort Knox Mine",
            "Kinross Gold Corporation",
            64.999,
            -147.339,
        )];
        let row = curated_row(&kinross, &swept_mine, &pit, "2026-12-09");
        assert_eq!(
            row.get("source_ref").and_then(Value::as_str),
            Some("way/599467167")
        );
        kinross.source_note = "Read: OpenStreetMap way 599467167 (industrial=mine)".into();
        assert_eq!(
            cited_object(&kinross.source_note).as_deref(),
            Some("way/599467167")
        );
        let row = curated_row(&kinross, &swept_mine, &pit, "2026-12-09");
        assert!(row
            .get("mapping")
            .and_then(Value::as_str)
            .unwrap()
            .contains("source note"));
        // With no Costco in reach it is a labelled fallback naming the other.
        let row = curated_row(&t, &swept, &named[..1], "2026-12-09");
        assert_eq!(row.get("fallback"), Some(&Value::Bool(true)));
        let why = row.get("fallback_reason").and_then(Value::as_str).unwrap();
        assert!(why.contains("Greatlands Food"), "{why}");
    }

    #[test]
    fn the_fuller_name_wins_and_a_named_object_beats_an_operated_one() {
        let mut t = target("BJ's Wholesale Club");
        t.city = "pinehurst_nc_us".into();
        let obj = |r: &str, name: &str, owner: &str, lat: f64| NamedObject {
            source_ref: r.into(),
            name: name.into(),
            owner: owner.into(),
            lat,
            lon: t.lon,
        };
        let named = vec![
            obj("node/1", "BJ's Gas", "", t.lat),
            obj("way/2", "BJ's Wholesale Club", "", t.lat + 0.002),
        ];
        let row = curated_row(
            &t,
            &Value::Object(crate::pyobj! { "endpoint_name" => "" }),
            &named,
            "2026-12-09",
        );
        assert_eq!(row.get("source_ref").and_then(Value::as_str), Some("way/2"));

        let mut t = target("Pilot Travel Center Laraway Road");
        t.city = "joliet_il_us".into();
        let named = vec![
            obj("node/3", "CAT Scale", "Pilot", t.lat),
            obj("way/4", "Pilot", "", t.lat + 0.002),
        ];
        let row = curated_row(
            &t,
            &Value::Object(crate::pyobj! { "endpoint_name" => "" }),
            &named,
            "2026-12-09",
        );
        assert_eq!(row.get("source_ref").and_then(Value::as_str), Some("way/4"));
    }

    #[test]
    fn sourdough_express_is_never_moved_onto_sourdough_fuel() {
        let mut t = target("Sourdough Express Fairbanks Terminal");
        t.city = "fairbanks_ak_us".into();
        t.lat = 64.84;
        t.lon = -147.75;
        let swept = Value::Object(crate::pyobj! {
            "endpoint_name" => "Sourdough Bulk Fuel Depot", "source_backed" => true,
        });
        let obj = |r: &str, name: &str, lat: f64| NamedObject {
            source_ref: r.into(),
            name: name.into(),
            owner: String::new(),
            lat,
            lon: -147.75,
        };
        let fuel = vec![
            obj("way/1", "Sourdough Bulk Fuel Depot", 64.841),
            obj("node/2", "Sourdough Fuel", 64.842),
        ];
        let row = curated_row(&t, &swept, &fuel, "2026-12-09");
        assert_eq!(row.get("fallback"), Some(&Value::Bool(true)));
        let why = row.get("fallback_reason").and_then(Value::as_str).unwrap();
        assert!(why.contains("Sourdough Bulk Fuel Depot"), "{why}");
        let note = row.get("source_note").and_then(Value::as_str).unwrap();
        assert!(
            note.starts_with("Stand-in:") && note.contains("assumed"),
            "{note}"
        );
        // Its own object, once mapped, is the one used.
        let mut both = fuel.clone();
        both.push(obj("way/3", "Sourdough Express", 64.845));
        let row = curated_row(&t, &swept, &both, "2026-12-09");
        assert_eq!(row.get("source_ref").and_then(Value::as_str), Some("way/3"));
    }
}
