//! Match an OpenStreetMap object to the freight facility types it can stand
//! for (the first version was `facility_endpoint_match.py`, in git history
//! before a62d3e33^).
//!
//! Every value is read from the object: its primary-key tags and the words of
//! its own name, operator and brand. Nothing is inferred from a tag value that
//! happens to contain a trade word, and nothing is guessed from position.
//!
//! 1. The gate: a pair (object, facility type) is a match only if
//!    [`screen_endpoint`] accepts it, so an endpoint written here is one the
//!    approaches builder will route to.
//! 2. The trade: on top of the gate the object must say what it is, by a tag
//!    of its own or by whole words in its name, operator or brand. The word
//!    lists are in `matcher_tables`. Two name vetoes apply: a utility, former,
//!    military, pipeline or converted-building name vetoes the warehouse,
//!    manufacturing, food, steel, automotive and chemical rules outright; a
//!    civic or service name vetoes those rules unless both a tag and the name
//!    state the trade.
//! 3. The assumed tier: for the warehouse and manufacturing families only, an
//!    accepted freight site that states no trade of any family and whose name
//!    reads as a business is offered last, and the record says the trade is
//!    assumed. Builders, contractors and farms are left out.
//!
//! Rank is derived: `tier` = 1 + (trade stated by tag) + (trade stated by
//! name), so 3 is both, 2 is one, and 1 is the assumed tier. Candidates are
//! taken best tier first, then nearest; no distance threshold lives here.

use std::collections::BTreeMap;

use super::matcher_tables::*;
use super::screen::{
    screen_endpoint, tag, tag_in, tag_is, TagList, ELEVATOR_TYPES, FOREST_TYPES, INTERMODAL_TYPES,
    LOGISTICS_OFFICES, MATERIALS_TYPES, PORT_TYPES, QUARRY_TYPES, SITE_BUILDINGS, TRADE_RULES,
};

const TIER_ASSUMED: u8 = 1;

/// How a facility type was matched to an object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleMatch {
    pub tier: u8,
    pub reason: String,
    /// Provenance of the trade claim: `read` from the object's tags or name,
    /// or `assumed` (a freight site that states no trade).
    pub kind: &'static str,
}

impl RoleMatch {
    fn new(tier: u8, reason: String) -> RoleMatch {
        RoleMatch {
            tier,
            reason,
            kind: if tier == TIER_ASSUMED {
                "assumed"
            } else {
                "read"
            },
        }
    }
}

/// Every facility type this object can stand for, with its rank.
pub fn match_roles(tags: &TagList, name: &str) -> BTreeMap<String, RoleMatch> {
    let text = naming_text(tags, name);
    let industrial = tag(tags, "industrial").unwrap_or("");
    let utility = UTILITY_NAME.is_match(&text);
    // "Tires" is a tire shop, except in the name of the retailer.
    let civic = CIVIC_NAME.is_match(&text.replace("canadian tire", "canadian retailer"));
    let self_storage = SELF_STORAGE_NAME.is_match(&text);
    let mut out = BTreeMap::new();
    let is = |key: &str, value: &str| tag_is(tags, key, value);
    let industrial_tag = || format!("industrial={industrial} tag");

    // Warehouse family.
    let warehouse_tag = if is("building", "warehouse") {
        "building=warehouse tag".to_string()
    } else if WAREHOUSE_INDUSTRIAL.contains(&industrial) {
        industrial_tag()
    } else if tag_in(tags, "office", LOGISTICS_OFFICES)
        // A courier's desk in an office tower is a logistics office too: the
        // tag counts when the object is also a building or land of the trade.
        && (tag_in(tags, "building", SITE_BUILDINGS) || is("landuse", "industrial"))
    {
        "logistics office tag".to_string()
    } else {
        String::new()
    };
    let warehouse_name = if WAREHOUSE_NAME.is_match(&text) {
        "freight or warehouse words in the name"
    } else {
        ""
    };
    if !self_storage && !utility {
        offer(
            &mut out,
            (tags, name),
            WAREHOUSE_TYPES,
            &warehouse_tag,
            warehouse_name,
            civic,
        );
    }

    // Manufacturing.
    let manufacturing_tag = if is("man_made", "works") {
        "man_made=works tag".to_string()
    } else if tag_in(tags, "building", &["factory", "manufacture"]) {
        format!("building={} tag", tag(tags, "building").unwrap_or(""))
    } else if MANUFACTURING_INDUSTRIAL.contains(&industrial) {
        industrial_tag()
    } else {
        String::new()
    };
    let manufacturing_name = if MANUFACTURING_NAME.is_match(&text) {
        "manufacturing words in the name"
    } else {
        ""
    };
    if !utility {
        offer(
            &mut out,
            (tags, name),
            MANUFACTURING_TYPES,
            &manufacturing_tag,
            manufacturing_name,
            civic,
        );
    }
    if is("landuse", "industrial") && INDUSTRIAL_PARK_NAME.is_match(&text) {
        offer(
            &mut out,
            (tags, name),
            &["industrial_park"],
            "landuse=industrial tag",
            "industrial park words in the name",
            false,
        );
    }

    // Intermodal and rail.
    if !PASSENGER_RAIL_NAME.is_match(&text) {
        let rail_tag = if is("railway", "yard") {
            "railway=yard tag"
        } else if is("landuse", "railway") {
            "landuse=railway tag"
        } else {
            ""
        };
        if INTERMODAL_TRADE_NAME.is_match(&text) {
            offer(
                &mut out,
                (tags, name),
                INTERMODAL_TYPES,
                rail_tag,
                "intermodal words in the name",
                false,
            );
        } else if is("railway", "yard") {
            offer(
                &mut out,
                (tags, name),
                INTERMODAL_TYPES,
                rail_tag,
                "",
                false,
            );
        } else if !rail_tag.is_empty() && RAIL_YARD_NAME.is_match(&text) {
            // Railway land is often a corridor strip; only a named yard counts.
            offer(
                &mut out,
                (tags, name),
                INTERMODAL_TYPES,
                "",
                "railway land named a yard, ramp or terminal",
                false,
            );
        }
    }

    // Ports.
    if !NOT_PORT_NAME.is_match(&text) {
        offer(
            &mut out,
            (tags, name),
            PORT_TYPES,
            if industrial == "port" {
                "industrial=port tag"
            } else {
                ""
            },
            if PORT_NAME.is_match(&text) {
                "port words in the name"
            } else {
                ""
            },
            false,
        );
    }

    // Cold storage, food, grocery and retail distribution.
    offer(
        &mut out,
        (tags, name),
        &["cold_storage"],
        &if COLD_INDUSTRIAL.contains(&industrial) {
            industrial_tag()
        } else {
            String::new()
        },
        if COLD_NAME.is_match(&text) {
            "cold storage words in the name"
        } else {
            ""
        },
        false,
    );
    let product = tag(tags, "product")
        .unwrap_or("")
        .to_lowercase()
        .replace(';', " ");
    let food_tag = if FOOD_INDUSTRIAL.contains(&industrial) {
        industrial_tag()
    } else if FOOD_PRODUCT.is_match(&product) {
        "food product tag".to_string()
    } else {
        String::new()
    };
    if !utility {
        offer(
            &mut out,
            (tags, name),
            &["food_processor"],
            &food_tag,
            if FOOD_NAME.is_match(&text) {
                "food words in the name"
            } else {
                ""
            },
            civic,
        );
    }
    if (!warehouse_tag.is_empty() || !warehouse_name.is_empty())
        && GROCER_NAME.is_match(&text)
        && !self_storage
    {
        offer(
            &mut out,
            (tags, name),
            RETAIL_DC_TYPES,
            &warehouse_tag,
            "a grocer's or retailer's name",
            false,
        );
    }
    if FOOD_TERMINAL_NAME.is_match(&text) && FOOD_TERMINAL_KIND.is_match(&text) && !civic {
        offer(
            &mut out,
            (tags, name),
            &["food_terminal"],
            "",
            "food terminal words in the name",
            false,
        );
    }

    // Parcel and air cargo.
    if !NOT_PARCEL_NAME.is_match(&text) {
        offer(
            &mut out,
            (tags, name),
            &["parcel_hub"],
            if is("amenity", "post_depot") {
                "amenity=post_depot tag"
            } else {
                ""
            },
            if PARCEL_NAME.is_match(&text) {
                "parcel carrier words in the name"
            } else {
                ""
            },
            false,
        );
    }
    offer(
        &mut out,
        (tags, name),
        &["air_cargo"],
        "",
        if AIR_CARGO_NAME.is_match(&text) {
            "air cargo words in the name"
        } else {
            ""
        },
        false,
    );

    // Grain elevators, quarries, construction materials, lumber and paper.
    if !utility {
        // A silo is a structure, not a business: every farmyard has one, so
        // the tag alone is not a grain elevator and must be named as one.
        let elevator_trade = if ELEVATOR_INDUSTRIAL.contains(&industrial) {
            industrial_tag()
        } else {
            String::new()
        };
        let elevator_silo = if is("man_made", "silo") || is("building", "silo") {
            "man_made=silo tag".to_string()
        } else {
            String::new()
        };
        let elevator_name = if ELEVATOR_NAME.is_match(&text) && !NOT_ELEVATOR_NAME.is_match(&text) {
            "grain elevator words in the name"
        } else {
            ""
        };
        if !elevator_trade.is_empty() || !elevator_name.is_empty() {
            // The silo only rides along for the rank; it never carries a match.
            let by_tag = if elevator_trade.is_empty() {
                &elevator_silo
            } else {
                &elevator_trade
            };
            offer(
                &mut out,
                (tags, name),
                ELEVATOR_TYPES,
                by_tag,
                elevator_name,
                civic,
            );
        }
        let quarry_tag = if is("landuse", "quarry") {
            "landuse=quarry tag".to_string()
        } else if QUARRY_INDUSTRIAL.contains(&industrial) {
            industrial_tag()
        } else {
            String::new()
        };
        offer(
            &mut out,
            (tags, name),
            QUARRY_TYPES,
            &quarry_tag,
            if QUARRY_NAME.is_match(&text) {
                "quarry or mine words in the name"
            } else {
                ""
            },
            civic,
        );
        offer(
            &mut out,
            (tags, name),
            MATERIALS_TYPES,
            &if MATERIALS_INDUSTRIAL.contains(&industrial) {
                industrial_tag()
            } else {
                String::new()
            },
            if MATERIALS_NAME.is_match(&text) {
                "construction materials words in the name"
            } else {
                ""
            },
            civic,
        );
        let forest_tag = if is("craft", "sawmill") {
            "craft=sawmill tag".to_string()
        } else if FOREST_INDUSTRIAL.contains(&industrial) {
            industrial_tag()
        } else {
            String::new()
        };
        offer(
            &mut out,
            (tags, name),
            FOREST_TYPES,
            &forest_tag,
            if FOREST_NAME.is_match(&text) {
                "lumber or paper words in the name"
            } else {
                ""
            },
            civic,
        );
    }

    // Steel, automotive, chemical: the screen's trade rule is the match.
    for rule in TRADE_RULES.iter() {
        let role = rule.facility_type;
        if role == "automotive_plant" && NOT_AUTOMOTIVE_INDUSTRIAL.contains(&industrial) {
            continue;
        }
        if civic && !rule.name_words.is_match(&text) {
            continue; // a city's scrap yard is not a steel works
        }
        if !utility && screen_endpoint(role, name, Some(tags)).0 {
            let by_tag = rule.industrial_values.contains(&industrial);
            let (tier, reason) = if by_tag {
                (3, industrial_tag())
            } else {
                (2, "trade stated by product or name".to_string())
            };
            out.insert(role.to_string(), RoleMatch::new(tier, reason));
        }
    }

    // The assumed tier: a freight site of no stated trade with a business name.
    let states_a_trade = !out.is_empty()
        || !industrial.is_empty()
        || tags.iter().any(|(k, _)| k == "aeroway")
        || self_storage;
    if !states_a_trade
        && !utility
        && !civic
        && BUSINESS_NAME.is_match(&text)
        && !NOT_ASSUMED_NAME.is_match(&text)
    {
        for role in WAREHOUSE_TYPES.iter().chain(MANUFACTURING_TYPES) {
            if screen_endpoint(role, name, Some(tags)).0 {
                out.insert(
                    role.to_string(),
                    RoleMatch::new(
                        TIER_ASSUMED,
                        "freight site by tag with a business name; trade assumed".to_string(),
                    ),
                );
            }
        }
    }
    out
}

/// The object's own naming tags, lowercased, for whole-word tests; the given
/// name when it carries none.
pub(super) fn naming_text(tags: &TagList, name: &str) -> String {
    let named = ["name", "operator", "brand"]
        .iter()
        .any(|key| tag(tags, key).is_some_and(|v| !v.is_empty()));
    if !named {
        return name.to_lowercase();
    }
    ["name", "operator", "brand"]
        .iter()
        .map(|key| tag(tags, key).unwrap_or(""))
        .collect::<Vec<_>>()
        .join(" ; ")
        .to_lowercase()
}

/// Offer `roles` a match: `both` demands a tag and a name reason together (a
/// civic name must be backed by a tag). The screen gates each role, and a role
/// keeps its best tier.
fn offer(
    out: &mut BTreeMap<String, RoleMatch>,
    object: (&TagList, &str),
    roles: &[&str],
    by_tag: &str,
    by_name: &str,
    both: bool,
) {
    let (tags, name) = object;
    if both && (by_tag.is_empty() || by_name.is_empty()) {
        return;
    }
    if by_tag.is_empty() && by_name.is_empty() {
        return;
    }
    let tier = 1 + u8::from(!by_tag.is_empty()) + u8::from(!by_name.is_empty());
    let reason = [by_tag, by_name]
        .iter()
        .filter(|part| !part.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join("; ");
    for role in roles {
        if !screen_endpoint(role, name, Some(tags)).0 {
            continue;
        }
        if out.get(*role).is_none_or(|best| tier > best.tier) {
            out.insert((*role).to_string(), RoleMatch::new(tier, reason.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Case<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a str);

    fn tags(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    /// The roles an object named `name` with these tags can stand for.
    fn classify(name: &str, extra: &[(&str, &str)]) -> BTreeMap<String, RoleMatch> {
        let mut all = vec![("name", name)];
        all.extend_from_slice(extra);
        match_roles(&tags(&all), name)
    }

    fn has(roles: &BTreeMap<String, RoleMatch>, role: &str) -> bool {
        roles.contains_key(role)
    }

    #[test]
    fn matcher_refuses_what_the_substring_matcher_took() {
        let cases: &[(&str, &[(&str, &str)])] = &[
            (
                "Elm Street Substation",
                &[("power", "substation"), ("substation", "distribution")],
            ),
            (
                "UP Coast Subdivision",
                &[("railway", "rail"), ("usage", "freight")],
            ),
            ("Tower 12", &[("power", "tower"), ("material", "steel")]),
            (
                "Aberdeen Regional Airport Terminal",
                &[("aeroway", "terminal"), ("building", "yes")],
            ),
            ("Steele Street", &[("highway", "residential")]),
            (
                "First Assembly of God",
                &[("amenity", "place_of_worship"), ("building", "yes")],
            ),
            (
                "Greyhound Terminal",
                &[("highway", "bus_stop"), ("public_transport", "platform")],
            ),
            ("Costco Food Court", &[("amenity", "fast_food")]),
            (
                "The UPS Store",
                &[("shop", "copyshop"), ("brand", "The UPS Store")],
            ),
            (
                "Miller Works Apartments",
                &[("building", "apartments"), ("landuse", "residential")],
            ),
        ];
        for (name, extra) in cases {
            assert!(classify(name, extra).is_empty(), "{name}");
        }
    }

    #[test]
    fn matcher_reads_whole_words_not_substrings() {
        let site = [("landuse", "industrial")];
        assert!(has(&classify("Gerdau Steel", &site), "steel_industrial"));
        assert!(!has(&classify("Steele Inc", &site), "steel_industrial"));

        let port = classify("Port of Tampa", &site);
        assert!(has(&port, "port") && has(&port, "port_terminal"));
        let transport = classify("Acme Transport Sports Co", &site);
        assert!(!has(&transport, "port") && !has(&transport, "port_terminal"));
    }

    #[test]
    fn matcher_ranks_tag_and_name_above_either_above_assumed() {
        let both = classify(
            "Lakefront Distribution Warehouse",
            &[("building", "warehouse")],
        );
        let tag_only = classify("Pactiv", &[("building", "warehouse")]);
        let assumed = classify("Hub City Inc", &[("landuse", "industrial")]);
        assert_eq!(both["cross_dock"].tier, 3);
        assert_eq!(tag_only["cross_dock"].tier, 2);
        assert_eq!(assumed["cross_dock"].tier, 1);
        assert_eq!(assumed["cross_dock"].kind, "assumed");
        assert_eq!(both["cross_dock"].kind, "read");
        // The assumed tier never reaches a type that names a trade.
        assert!(!has(&assumed, "cold_storage"));
        assert!(!has(&assumed, "steel_industrial"));
    }

    #[test]
    fn matcher_vetoes_via_rail_but_not_a_via_word() {
        // The real tags of OSM way/35193873, a passenger train shop.
        let via = classify(
            "VIA Toronto Maintenance Centre",
            &[
                ("landuse", "railway"),
                ("operator", "VIA Rail"),
                ("railway", "yard"),
            ],
        );
        assert!(!has(&via, "intermodal"));
        assert!(!has(&via, "intermodal_ramp"));
        assert!(via.is_empty());
        let logistics = classify("Via Logistics Warehouse", &[("building", "warehouse")]);
        assert!(has(&logistics, "dry_warehouse"));
        let cn = classify(
            "CN Brampton Intermodal Terminal",
            &[
                ("railway", "yard"),
                ("operator", "Canadian National Railway"),
            ],
        );
        assert!(has(&cn, "intermodal_ramp"));
    }

    #[test]
    fn matcher_keeps_the_rail_and_port_exceptions() {
        let yard = classify("Corwith Yard", &[("railway", "yard")]);
        let strip = classify("BNSF Railway", &[("landuse", "railway")]);
        let amtrak = classify("Amtrak Coach Yard", &[("railway", "yard")]);
        let marina = classify("Embarcadero Marina", &[("landuse", "harbour")]);
        let port = classify(
            "Tenth Avenue Terminal",
            &[("landuse", "industrial"), ("industrial", "port")],
        );
        assert!(has(&yard, "intermodal_ramp"));
        assert!(!has(&yard, "cross_dock"));
        assert!(strip.is_empty());
        assert!(amtrak.is_empty());
        assert!(marina.is_empty());
        assert!(has(&port, "port_terminal"));
    }

    #[test]
    fn matcher_reads_the_four_families_that_had_no_rule() {
        let found: &[Case] = &[
            (
                "Farmers Cooperative Elevator",
                &[("man_made", "silo")],
                "farm_elevator",
            ),
            (
                "Cargill Grain Terminal",
                &[("landuse", "industrial")],
                "farm_elevator",
            ),
            (
                "Vulcan Materials Quarry",
                &[("landuse", "quarry")],
                "mine_quarry",
            ),
            (
                "Ready Mix Concrete Co",
                &[("industrial", "concrete_plant")],
                "construction_materials_yard",
            ),
            (
                "Martin Marietta Sand and Gravel",
                &[("landuse", "quarry")],
                "construction_materials_yard",
            ),
            (
                "Pine Ridge Sawmill",
                &[("craft", "sawmill")],
                "lumber_paper",
            ),
            (
                "Georgia-Pacific Paper Mill",
                &[("man_made", "works")],
                "lumber_paper",
            ),
        ];
        for (name, extra, role) in found {
            let roles = classify(name, extra);
            assert!(has(&roles, role), "{name}: {roles:?}");
        }
        let absent: &[Case] = &[
            // A silo is a structure every farmyard has; "elevator" alone is a
            // lift company; "pit" a barbecue and "paper" a stationer.
            ("Hillside Farm", &[("man_made", "silo")], "farm_elevator"),
            (
                "Otis Elevator Company",
                &[("building", "warehouse")],
                "farm_elevator",
            ),
            ("The Pit BBQ", &[("landuse", "industrial")], "mine_quarry"),
            (
                "The Paper Store",
                &[("building", "warehouse")],
                "lumber_paper",
            ),
        ];
        for (name, extra, role) in absent {
            let roles = classify(name, extra);
            assert!(!has(&roles, role), "{name}: {roles:?}");
        }
        // Each family's site tag serves that family alone.
        let silo = classify("Farmers Cooperative Elevator", &[("man_made", "silo")]);
        let quarry = classify("Vulcan Materials Quarry", &[("landuse", "quarry")]);
        for role in ["cross_dock", "dry_warehouse", "company_yard"] {
            assert!(!has(&silo, role), "{role}");
        }
        for role in ["dry_warehouse", "manufacturing_plant"] {
            assert!(!has(&quarry, role), "{role}");
        }
    }

    #[test]
    fn matcher_vetoes_utilities_and_converted_buildings() {
        let cases: &[(&str, &[(&str, &str)])] = &[
            (
                "City Water Treatment Plant",
                &[("man_made", "works"), ("landuse", "industrial")],
            ),
            ("Central Heating Plant", &[("man_made", "works")]),
            ("The Warehouse Lofts", &[("building", "warehouse")]),
            ("Former Michigan Seat Co.", &[("landuse", "industrial")]),
            (
                "Lincoln Truck & Auto Parts",
                &[("landuse", "industrial"), ("industrial", "scrap_yard")],
            ),
        ];
        for (name, extra) in cases {
            let roles = classify(name, extra);
            for role in ["manufacturing_plant", "dry_warehouse", "automotive_plant"] {
                assert!(!has(&roles, role), "{name}: {role}");
            }
        }
        // A civic name needs the tag and the name to agree.
        let kept = classify("County Food Bank Warehouse", &[("building", "warehouse")]);
        let dropped = classify("County Fleet Garage", &[("building", "warehouse")]);
        assert!(has(&kept, "warehouse"));
        assert!(dropped.is_empty());
    }

    #[test]
    fn french_warehouse_name_is_not_a_wrong_type() {
        let roles = classify("Entrepôt Laval", &[("building", "warehouse")]);
        let allowed = [
            "warehouse",
            "dry_warehouse",
            "distribution",
            "cross_dock",
            "terminal",
            "company_yard",
        ];
        // The tag and the French word agree since 2026-12-01 (it was the tag
        // alone before "entrepôt" was in the tables), and still as nothing
        // but a warehouse.
        for (role, m) in &roles {
            assert!(allowed.contains(&role.as_str()), "{role}");
            assert_eq!(m.tier, 3, "{role}");
        }
        assert!(has(&roles, "warehouse"));
    }

    #[test]
    fn screen_reads_the_object_not_a_substring_of_its_tags() {
        let accepted = |facility_type: &str, name: &str, extra: &[(&str, &str)]| {
            screen_endpoint(facility_type, name, Some(&tags(extra))).0
        };
        // `substation=distribution` is how a substation became a cross-dock.
        assert!(!accepted(
            "cross_dock",
            "Veterans Substation",
            &[("power", "substation"), ("substation", "distribution")]
        ));
        assert!(!accepted(
            "intermodal_ramp",
            "UP Coast Subdivision",
            &[("railway", "rail"), ("usage", "main")]
        ));
        assert!(!accepted(
            "dry_warehouse",
            "Redwood Highway",
            &[("highway", "trunk")]
        ));
        assert!(!accepted(
            "dry_warehouse",
            "Costco",
            &[("building", "warehouse"), ("shop", "wholesale")]
        ));
        assert!(!screen_endpoint("cross_dock", "Gone", None).0);
        // Director ruling 2026-12-10: four places the screen was too broad.
        // A wholesale distributor's warehouse, named as one, is a site.
        assert!(accepted(
            "grocery_retail_dc",
            "Best Value Wholesale Distribution Incorporated",
            &[("building", "warehouse"), ("shop", "wholesale")]
        ));
        assert!(accepted(
            "company_yard",
            "Shamrock Foodservice Warehouse",
            &[("shop", "wholesale")]
        ));
        // A warehouse club is still a shop (Costco, above).
        // A building of no stated kind, named for the trade.
        assert!(accepted(
            "parcel_hub",
            "UPS Chicago Hub",
            &[("building", "yes"), ("operator", "UPS")]
        ));
        assert!(!accepted(
            "dry_warehouse",
            "Ames Lab - Warehouse",
            &[("building", "university")]
        ));
        assert!(!accepted(
            "parcel_hub",
            "Main Street Bakery",
            &[("building", "yes")]
        ));
        assert!(!accepted(
            "manufacturing_plant",
            "Ralls Hall: Electronics Engineering Technology & Automotive Manufacturing Technology",
            &[("building", "yes")]
        ));
        // An industrial building with a historic tag.
        assert!(accepted(
            "grocery_retail_dc",
            "Glorioso's Importers & Distributors of Specialty Foods",
            &[("building", "industrial"), ("historic", "building")]
        ));
        assert!(!accepted(
            "port_terminal",
            "The 1833 Buffalo Lighthouse",
            &[("historic", "lighthouse")]
        ));
        // A rail-served site's own spur; never a main line, never for a
        // warehouse.
        assert!(accepted(
            "intermodal_ramp",
            "",
            &[
                ("railway", "rail"),
                ("service", "spur"),
                ("usage", "industrial")
            ]
        ));
        assert!(!accepted(
            "dry_warehouse",
            "",
            &[("railway", "rail"), ("service", "spur")]
        ));
        assert!(!accepted(
            "intermodal_ramp",
            "Red Rock Subdivision",
            &[("railway", "rail"), ("usage", "main")]
        ));
        assert!(accepted(
            "cold_storage",
            "Americold",
            &[("building", "warehouse")]
        ));
        assert!(accepted(
            "intermodal_ramp",
            "Oak Point Yard",
            &[("railway", "yard")]
        ));
        // The three name-matched types must also state their trade.
        assert!(!accepted(
            "automotive_plant",
            "First Assembly of God",
            &[("amenity", "place_of_worship")]
        ));
        assert!(!accepted(
            "steel_industrial",
            "General Mills",
            &[("landuse", "industrial")]
        ));
        assert!(!accepted(
            "steel_industrial",
            "Steele Street Storage",
            &[("building", "industrial")]
        ));
        assert!(accepted(
            "steel_industrial",
            "Nucor Steel Birmingham",
            &[("landuse", "industrial"), ("industrial", "steel_mill")]
        ));
        assert!(accepted(
            "automotive_plant",
            "Flint Truck Assembly",
            &[("landuse", "industrial"), ("product", "automobiles")]
        ));
        assert!(accepted(
            "chemical_petroleum_terminal",
            "Houma Terminal",
            &[
                ("landuse", "industrial"),
                ("industrial", "petroleum_terminal")
            ]
        ));
    }

    #[test]
    fn screen_sentences_and_constants_are_verbatim() {
        let (ok, reason) =
            screen_endpoint("cross_dock", "x", Some(&tags(&[("power", "substation")])));
        assert!(!ok);
        assert_eq!(
            reason,
            "The sourced endpoint is a power-grid object, not a freight site."
        );
        assert_eq!(super::super::screen::TARGET_FACILITY_TYPES.len(), 28);
        assert_eq!(
            super::super::screen::SCREEN_REFUSAL_PREFIX,
            "Sourced endpoint failed the freight-site screen: "
        );
    }
}
