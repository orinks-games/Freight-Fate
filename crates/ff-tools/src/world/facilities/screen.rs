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
//!    Three exceptions (director ruling 2026-12-10): a `shop=wholesale`
//!    object named as a warehouse or distributor, for the warehouse and
//!    distribution types; a `historic` tag on a warehouse, industrial or
//!    factory building; and a spur, siding or yard track (`service=*`) for
//!    the rail-served types. Main and branch lines stay refused.
//! 2. Accepted as a freight site: `building` = warehouse, industrial, factory
//!    or manufacture; `landuse=industrial`; `man_made=works`; any
//!    `industrial=*`; `office` = logistics or freight_forwarder;
//!    `amenity=post_depot`; a `building=yes` whose name, operator or brand
//!    the matcher reads as the facility's trade; the three exceptions above.
//!    A rail yard or railway land also serves the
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

use super::matcher::naming_text;
use super::matcher_tables::{
    AIR_CARGO_NAME, CIVIC_NAME, FOOD_NAME, GROCER_NAME, MANUFACTURING_NAME, MANUFACTURING_TYPES,
    NOT_PARCEL_NAME, PARCEL_NAME, PORT_NAME, RETAIL_DC_TYPES, SELF_STORAGE_NAME, UTILITY_NAME,
    WAREHOUSE_NAME, WAREHOUSE_TYPES,
};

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
/// Types whose trade is served by rail: a spur, siding or yard track at one
/// is the site's own track.
pub const RAIL_SERVED_TYPES: &[&str] = &[
    "intermodal_ramp",
    "intermodal",
    "rail",
    "port",
    "port_terminal",
    "farm_elevator",
    "mine_quarry",
    "lumber_paper",
    "steel_industrial",
    "chemical_petroleum_terminal",
];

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
    let wholesale = wholesale_distributor(facility_type, name, tags);
    let spur = rail_spur(facility_type, tags);
    let site_building = tag_in(tags, "building", SITE_BUILDINGS);
    for key in REFUSED_KEYS {
        // A wholesale distributor's warehouse is a freight site, and an
        // industrial building stays one with a historic tag.
        let excused = (*key == "shop" && wholesale) || (*key == "historic" && site_building);
        if has(tags, key) && !excused {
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
    if railway.is_some_and(|r| r != "yard") && !spur {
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
        || amenity == Some("post_depot")
        || wholesale
        || spur
        || untyped_building_of_the_trade(facility_type, name, tags);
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

/// READ: a `shop=wholesale` object whose name or operator says it is a
/// warehouse or distributor (the matcher's own freight words), for the
/// warehouse and distribution types. A warehouse club stays retail.
fn wholesale_distributor(facility_type: &str, name: &str, tags: &TagList) -> bool {
    tag_is(tags, "shop", "wholesale")
        && (WAREHOUSE_TYPES.contains(&facility_type) || RETAIL_DC_TYPES.contains(&facility_type))
        && WAREHOUSE_NAME.is_match(&naming_text(tags, name))
}

/// READ: track that serves a site rather than carries traffic
/// (`service=spur`, `siding` or `yard`), for the types that are rail-served by
/// their trade. Main and branch lines stay refused for every type.
fn rail_spur(facility_type: &str, tags: &TagList) -> bool {
    tag_is(tags, "railway", "rail")
        && tag_in(tags, "service", &["spur", "siding", "yard"])
        && RAIL_SERVED_TYPES.contains(&facility_type)
}

/// READ: a building of no stated kind (`building=yes`) whose name, operator
/// or brand carries this facility's trade words from the matcher's own
/// tables (its carrier list among them). A utility, civic or self-storage
/// name never counts.
fn untyped_building_of_the_trade(facility_type: &str, name: &str, tags: &TagList) -> bool {
    if !tag_is(tags, "building", "yes") {
        return false;
    }
    let text = naming_text(tags, name);
    if UTILITY_NAME.is_match(&text)
        || CIVIC_NAME.is_match(&text)
        || SELF_STORAGE_NAME.is_match(&text)
    {
        return false;
    }
    let words: &[&LazyLock<Regex>] = if WAREHOUSE_TYPES.contains(&facility_type) {
        &[&WAREHOUSE_NAME]
    } else if RETAIL_DC_TYPES.contains(&facility_type) {
        &[&WAREHOUSE_NAME, &GROCER_NAME]
    } else if MANUFACTURING_TYPES.contains(&facility_type) {
        &[&MANUFACTURING_NAME]
    } else if facility_type == "parcel_hub" {
        if NOT_PARCEL_NAME.is_match(&text) {
            return false;
        }
        &[&PARCEL_NAME]
    } else if facility_type == "air_cargo" {
        &[&AIR_CARGO_NAME]
    } else if facility_type == "food_processor" {
        &[&FOOD_NAME]
    } else if PORT_TYPES.contains(&facility_type) {
        &[&PORT_NAME]
    } else {
        return false;
    };
    words.iter().all(|w| w.is_match(&text))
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
