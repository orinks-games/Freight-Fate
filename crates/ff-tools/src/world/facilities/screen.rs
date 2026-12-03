//! Screen a sourced facility endpoint: is the OpenStreetMap object a place a
//! truck is sent? (The first version was `facility_endpoint_screen.py`, in git
//! history before a62d3e33^.)
//!
//! The rule is a positive list read from the object's own tags, never from a
//! substring of a tag dump:
//!
//! 1. Refused outright: any `highway`, `power`, `shop`, `tourism`, `leisure`,
//!    `historic`, `waterway`, `public_transport` or `pipeline` object; any
//!    `amenity` except a post depot; any `railway` except a yard; a
//!    lifecycle-prefixed site (`disused:`, `abandoned:` ...). A `barrier` is not
//!    refused: a fenced industrial area is often drawn as its own fence.
//! 2. Accepted as a freight site: `building` = warehouse, industrial, factory
//!    or manufacture; `landuse=industrial`; `man_made=works`; any
//!    `industrial=*`; `office` = logistics or freight_forwarder;
//!    `amenity=post_depot`. A rail yard or railway land also serves the
//!    intermodal types, harbour or port land the port types, a silo the grain
//!    elevators, quarry land the quarries and aggregate yards, and
//!    `craft=sawmill` the lumber and paper sites.
//! 3. Steel, automotive and chemical facilities were matched by name, so they
//!    must also say what they make: an `industrial` or `product` tag of the
//!    right kind, or the type's word in the name on a word boundary.
//!
//! This is a screen, not an edit: every record stays, and the refusal and its
//! reason go in the approach row.

use std::sync::LazyLock;

use regex::Regex;

/// A tag list as the clip reader returns it. A repeated key resolves to its
/// last value, as a map built from the list would.
pub type TagList = [(String, String)];

pub const REFUSED_KEYS: &[&str] = &[
    "highway",
    "power",
    "shop",
    "tourism",
    "leisure",
    "historic",
    "waterway",
    "public_transport",
    "pipeline",
];
pub const LIFECYCLE_PREFIXES: &[&str] =
    &["disused:", "abandoned:", "demolished:", "razed:", "was:"];
pub const SITE_BUILDINGS: &[&str] = &["warehouse", "industrial", "factory", "manufacture"];
pub const LOGISTICS_OFFICES: &[&str] = &["logistics", "freight_forwarder"];
pub const INTERMODAL_TYPES: &[&str] = &["intermodal_ramp", "intermodal", "rail"];
pub const PORT_TYPES: &[&str] = &["port", "port_terminal"];
// Four families whose sites state their trade with a tag the general list
// cannot hold. Each tag is scoped to its own family, so a farm silo never
// becomes a cross-dock.
pub const ELEVATOR_TYPES: &[&str] = &["farm_elevator"];
pub const QUARRY_TYPES: &[&str] = &["mine_quarry"];
pub const MATERIALS_TYPES: &[&str] = &["construction_materials_yard"];
pub const FOREST_TYPES: &[&str] = &["lumber_paper"];

/// The twenty-eight facility types an endpoint can be sourced for.
pub const TARGET_FACILITY_TYPES: &[&str] = &[
    "air_cargo",
    "automotive_plant",
    "chemical_petroleum_terminal",
    "cold_storage",
    "company_yard",
    "construction_materials_yard",
    "cross_dock",
    "distribution",
    "dry_warehouse",
    "farm_elevator",
    "food_processor",
    "food_terminal",
    "grocery_retail_dc",
    "industrial_park",
    "intermodal",
    "intermodal_ramp",
    "lumber_paper",
    "manufacturing",
    "manufacturing_plant",
    "mine_quarry",
    "parcel_hub",
    "port",
    "port_terminal",
    "rail",
    "retail_distribution",
    "steel_industrial",
    "terminal",
    "warehouse",
];

/// The types an approach chain is built for on a sourced endpoint.
pub const HIGH_CONFIDENCE_TYPES: &[&str] = &[
    "air_cargo",
    "cold_storage",
    "company_yard",
    "construction_materials_yard",
    "cross_dock",
    "distribution",
    "dry_warehouse",
    "farm_elevator",
    "food_processor",
    "food_terminal",
    "grocery_retail_dc",
    "industrial_park",
    "intermodal",
    "intermodal_ramp",
    "lumber_paper",
    "manufacturing",
    "manufacturing_plant",
    "mine_quarry",
    "parcel_hub",
    "port",
    "port_terminal",
    "rail",
    "retail_distribution",
    "terminal",
    "warehouse",
];

/// Types matched by name, which must also state their trade.
pub const NAME_MATCHED_TYPES: &[&str] = &[
    "steel_industrial",
    "automotive_plant",
    "chemical_petroleum_terminal",
];

pub const SCREEN_REFUSAL_PREFIX: &str = "Sourced endpoint failed the freight-site screen: ";
pub const BORDER_REFUSAL: &str =
    "The sourced endpoint lies across the national border from its city.";
pub const STATE_LINE_REFUSAL: &str = "The sourced endpoint lies across the provincial or state \
     line from its city, nearer a city on the other side.";
pub const MATCHER_REFUSAL: &str =
    "The sourced endpoint no longer states this facility's trade under the matcher's rules.";

/// One name-matched type's trade rule: the `industrial` values, the words of a
/// `product` tag, and the words of the name that state the trade.
pub struct TradeRule {
    pub facility_type: &'static str,
    pub industrial_values: &'static [&'static str],
    pub product_words: LazyLock<Regex>,
    pub name_words: LazyLock<Regex>,
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("fixed pattern")
}

pub static TRADE_RULES: [TradeRule; 3] = [
    TradeRule {
        facility_type: "steel_industrial",
        industrial_values: &[
            "steel_mill",
            "metal_processing",
            "scrap_yard",
            "foundry",
            "steelworks",
        ],
        product_words: LazyLock::new(|| re(r"\b(steel|metal|iron|alumin(i)?um)\b")),
        name_words: LazyLock::new(|| {
            re(concat!(
                r"\b(steel|metals?|foundry|iron ?works|alumin(i)?um|forge|forging|",
                r"aciers?|aci[eé]rie|fonderie|aluminerie|m[eé]taux)\b"
            ))
        }),
    },
    TradeRule {
        facility_type: "automotive_plant",
        industrial_values: &[
            "automotive_parts",
            "automobile_manufacturing",
            "automotive",
            "car_factory",
        ],
        product_words: LazyLock::new(|| re(r"\b(automobiles?|cars?|vehicles?|trucks?)\b")),
        name_words: LazyLock::new(|| {
            re(r"\b(automotive|assembly plant|truck assembly|auto parts)\b")
        }),
    },
    TradeRule {
        facility_type: "chemical_petroleum_terminal",
        industrial_values: &[
            "petroleum_terminal",
            "refinery",
            "chemical",
            "oil",
            "oil_terminal",
            "tank_farm",
        ],
        product_words: LazyLock::new(|| {
            re(r"\b(chemicals?|fertili[sz]er|petroleum|fuel|oil|gasoline)\b")
        }),
        name_words: LazyLock::new(|| {
            re(concat!(
                r"\b(chemicals?|petroleum|petrochemicals?|refinery|refining|polymers?|",
                r"phosphates?|fertili[sz]er|tank farm|oil terminal)\b"
            ))
        }),
    },
];

/// The trade rule for a type, if it is name-matched.
pub fn trade_rule(facility_type: &str) -> Option<&'static TradeRule> {
    TRADE_RULES
        .iter()
        .find(|rule| rule.facility_type == facility_type)
}

/// The value of a tag; a repeated key resolves to its last value.
pub fn tag<'a>(tags: &'a TagList, key: &str) -> Option<&'a str> {
    tags.iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

pub(super) fn tag_in(tags: &TagList, key: &str, set: &[&str]) -> bool {
    tag(tags, key).is_some_and(|v| set.contains(&v))
}

pub(super) fn tag_is(tags: &TagList, key: &str, value: &str) -> bool {
    tag(tags, key) == Some(value)
}

fn has(tags: &TagList, key: &str) -> bool {
    tags.iter().any(|(k, _)| k == key)
}

/// `(accepted, reason)`. The reason is a plain sentence either way and says
/// what was read from the object; nothing here is assumed.
pub fn screen_endpoint(facility_type: &str, name: &str, tags: Option<&TagList>) -> (bool, String) {
    let Some(tags) = tags else {
        return (
            false,
            "The endpoint's source object is no longer in the local extract.".into(),
        );
    };
    for key in REFUSED_KEYS {
        if has(tags, key) {
            return (
                false,
                format!(
                    "The sourced endpoint is a {} object, not a freight site.",
                    spoken(key)
                ),
            );
        }
    }
    if tags
        .iter()
        .any(|(k, _)| LIFECYCLE_PREFIXES.iter().any(|p| k.starts_with(p)))
    {
        return (
            false,
            "The sourced endpoint is tagged as a former site.".into(),
        );
    }
    let amenity = tag(tags, "amenity").filter(|v| !v.is_empty());
    if amenity.is_some_and(|a| a != "post_depot") {
        return (
            false,
            "The sourced endpoint is a public amenity, not a freight site.".into(),
        );
    }
    let railway = tag(tags, "railway").filter(|v| !v.is_empty());
    if railway.is_some_and(|r| r != "yard") {
        return (
            false,
            "The sourced endpoint is railway track or a station, not a freight site.".into(),
        );
    }

    let mut site = tag_in(tags, "building", SITE_BUILDINGS)
        || tag_is(tags, "landuse", "industrial")
        || tag_is(tags, "man_made", "works")
        || has(tags, "industrial")
        || tag_in(tags, "office", LOGISTICS_OFFICES)
        || amenity == Some("post_depot");
    if INTERMODAL_TYPES.contains(&facility_type) {
        site = site || railway == Some("yard") || tag_is(tags, "landuse", "railway");
    }
    if PORT_TYPES.contains(&facility_type) {
        site = site || tag_in(tags, "landuse", &["port", "harbour"]) || has(tags, "harbour");
    }
    if ELEVATOR_TYPES.contains(&facility_type) {
        site = site || tag_is(tags, "man_made", "silo") || tag_is(tags, "building", "silo");
    }
    if QUARRY_TYPES.contains(&facility_type) || MATERIALS_TYPES.contains(&facility_type) {
        site = site || tag_is(tags, "landuse", "quarry") || tag_is(tags, "man_made", "mineshaft");
    }
    if FOREST_TYPES.contains(&facility_type) {
        site = site || tag_is(tags, "craft", "sawmill");
    }
    if !site {
        return (
            false,
            "The sourced endpoint carries no warehouse, industrial or works tag.".into(),
        );
    }

    if let Some(rule) = trade_rule(facility_type) {
        let product = tag(tags, "product")
            .unwrap_or("")
            .to_lowercase()
            .replace(';', " ");
        let stated = tag_in(tags, "industrial", rule.industrial_values)
            || rule.product_words.is_match(&product)
            || rule.name_words.is_match(&name.to_lowercase());
        if !stated {
            return (
                false,
                "The sourced endpoint is an industrial site of some other trade.".into(),
            );
        }
    }
    (
        true,
        "The sourced endpoint is tagged as a warehouse, industrial or works site.".into(),
    )
}

fn spoken(key: &str) -> &str {
    match key {
        "highway" => "road",
        "power" => "power-grid",
        "shop" => "retail",
        "public_transport" => "transit",
        other => other,
    }
}
