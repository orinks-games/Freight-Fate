//! The French trade words and Canadian names in the matcher's tables. Every
//! case is a real object of the Geofabrik Canada extract (2026-12-01) that the
//! Canadian endpoint run had left unmatched, or one it must go on refusing.

use std::collections::BTreeMap;

use super::matcher::{match_roles, RoleMatch};

fn roles(name: &str, extra: &[(&str, &str)]) -> BTreeMap<String, RoleMatch> {
    let mut tags = vec![("name".to_string(), name.to_string())];
    tags.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    match_roles(&tags, name)
}

/// `(name, tags, the facility type it must stand for)`.
type Case<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a str);

const INDUSTRIAL_BUILDING: &[(&str, &str)] = &[("building", "industrial")];
const INDUSTRIAL_LAND: &[(&str, &str)] = &[("landuse", "industrial")];

#[test]
fn french_and_canadian_names_state_a_trade() {
    let cases: &[Case] = &[
        // way/932761131, Edmonton; way/427599479, London.
        ("Manitoulin Transport", INDUSTRIAL_LAND, "terminal"),
        // way/184856609, Kitchener.
        ("Erb Transport", INDUSTRIAL_LAND, "company_yard"),
        // way/1477835423, Montreal.
        ("Entrepôt BRB", INDUSTRIAL_BUILDING, "warehouse"),
        // node/8171289574, Montreal.
        (
            "MLP Entreposage - Transport",
            &[("office", "transport"), ("industrial", "transport")],
            "warehouse",
        ),
        // way/23143633, Oshawa.
        (
            "Sobeys Whitby Retail Support Centre",
            INDUSTRIAL_BUILDING,
            "grocery_retail_dc",
        ),
        // way/1014501742, Brampton: "tire" is not a tire shop here.
        (
            "Canadian Tire Distribution Centre",
            INDUSTRIAL_BUILDING,
            "retail_distribution",
        ),
        // way/327071156, Quebec City.
        ("Usine Barbo", INDUSTRIAL_BUILDING, "manufacturing"),
        // way/389396318, Saguenay.
        (
            "Aluminerie Laterrière",
            INDUSTRIAL_BUILDING,
            "manufacturing_plant",
        ),
        // way/958915255, Rouyn-Noranda.
        ("Fonderie Horne", INDUSTRIAL_LAND, "steel_industrial"),
        // way/515893588, Quebec City.
        ("Les Aciers Fax", INDUSTRIAL_BUILDING, "steel_industrial"),
        // way/47175446, Montreal.
        (
            "Les Aliments Da Vinci",
            INDUSTRIAL_BUILDING,
            "food_processor",
        ),
        // way/491945019, Saguenay.
        ("Fromagerie Boivin", INDUSTRIAL_BUILDING, "food_processor"),
        // way/1177654377, Quebec City.
        ("Boulangerie Samson", INDUSTRIAL_BUILDING, "food_processor"),
        // way/345273414, Edmundston.
        (
            "Béton Brunswick Ltée",
            INDUSTRIAL_BUILDING,
            "construction_materials_yard",
        ),
        // way/1174464662, Trois-Rivieres.
        (
            "Asphalte Spémont",
            &[("landuse", "industrial"), ("industrial", "depot")],
            "construction_materials_yard",
        ),
        // way/439195707, Sherbrooke.
        ("Meunerie Coté-Girard", INDUSTRIAL_LAND, "farm_elevator"),
        // way/40833325, Gatineau.
        (
            "Produits Forestiers Résolu",
            INDUSTRIAL_LAND,
            "lumber_paper",
        ),
        // way/352917656, Riviere-du-Loup.
        (
            "Papiers White Birch",
            &[("landuse", "industrial"), ("industrial", "papermill")],
            "lumber_paper",
        ),
        // way/41192599, Quebec City.
        (
            "Parc Industriel Frontenac",
            INDUSTRIAL_LAND,
            "industrial_park",
        ),
        // way/41226955, Quebec City.
        (
            "Zone Industrielle du Colisée",
            INDUSTRIAL_LAND,
            "industrial_park",
        ),
        // way/149309553, Kitchener.
        ("Canada Post", INDUSTRIAL_BUILDING, "parcel_hub"),
        // way/191507804, Quebec City.
        (
            "Postes Canada - Établissement de traitement du courrier Québec-Randin",
            INDUSTRIAL_BUILDING,
            "parcel_hub",
        ),
        // way/1370853279, Brampton.
        ("Canpar Courier", INDUSTRIAL_BUILDING, "parcel_hub"),
    ];
    for (name, tags, role) in cases {
        let found = roles(name, tags);
        assert!(
            found.get(*role).is_some_and(|m| m.kind == "read"),
            "{name}: wanted {role}, read {:?}",
            found.keys().collect::<Vec<_>>()
        );
    }
}

#[test]
fn the_same_words_on_the_wrong_place_state_nothing() {
    let cases: &[(&str, &[(&str, &str)])] = &[
        // way/932640500, Montreal: the province's road depot.
        (
            "Transports Québec",
            &[("landuse", "industrial"), ("industrial", "depot")],
        ),
        // way/1354511849, Quebec City.
        (
            "Ministère des Transports",
            &[("landuse", "industrial"), ("industrial", "depot")],
        ),
        // way/46842768, Montreal: a city bus garage.
        ("Centre de transport Anjou - STM", INDUSTRIAL_BUILDING),
        // way/68853860, Gatineau: the bus agency's offices, by its operator.
        (
            "Centre administratif Antoine-Grégoire",
            &[
                ("building", "industrial"),
                ("operator", "Société de transport de l'Outaouais"),
            ],
        ),
        // way/321077946, Ottawa.
        ("Transport Training Centre of Canada", INDUSTRIAL_BUILDING),
        // way/733353790, North Bay: an air base's transport section.
        ("22 Wing Transport & RCEME", INDUSTRIAL_BUILDING),
        // way/162041024, Gatineau: a water works.
        (
            "Usine de production d'eau potable (secteur de Hull)",
            INDUSTRIAL_LAND,
        ),
        // way/47178167, Montreal.
        ("Usine d'épuration de Candiac", INDUSTRIAL_BUILDING),
        // way/794929386, Montreal.
        ("Usine de filtration La Prairie", INDUSTRIAL_BUILDING),
        // way/820306437, Drummondville: a former plant.
        ("Ancienne usine de traitement des eaux", INDUSTRIAL_BUILDING),
        // A post office, a mail box and a supermarket are not freight sites.
        ("Canada Post", &[("amenity", "post_office")]),
        ("Canada Post Community Mail Box", &[("amenity", "post_box")]),
        ("Loblaws", &[("shop", "supermarket"), ("building", "yes")]),
        ("Sobeys", &[("shop", "supermarket"), ("building", "retail")]),
        (
            "Canadian Tire",
            &[("shop", "department_store"), ("building", "retail")],
        ),
    ];
    for (name, tags) in cases {
        let found = roles(name, tags);
        assert!(
            found.is_empty(),
            "{name}: read {:?}",
            found.keys().collect::<Vec<_>>()
        );
    }
}

#[test]
fn usine_does_not_match_inside_business() {
    let found = roles("Smith Business Centre", INDUSTRIAL_BUILDING);
    assert!(!found.contains_key("manufacturing"), "{found:?}");
    assert!(!found.contains_key("manufacturing_plant"), "{found:?}");
}

#[test]
fn entrepot_reads_with_and_without_the_accent() {
    for name in [
        "Entrepôt Tremblay",
        "Entrepot Tremblay",
        "ENTREPÔTS TREMBLAY",
    ] {
        let found = roles(name, INDUSTRIAL_BUILDING);
        assert!(found.contains_key("warehouse"), "{name}: {found:?}");
    }
}

#[test]
fn a_tire_shop_is_still_civic() {
    // The Canadian Tire exemption is the retailer's name only.
    let found = roles("Kal Tire Distribution", INDUSTRIAL_BUILDING);
    assert!(!found.contains_key("warehouse"), "{found:?}");
}

#[test]
fn a_commuter_layover_yard_is_not_a_freight_ramp() {
    // way of the Abbotsford row replaced on 2026-12-01.
    let found = roles("West Coast Express Layover yard", &[("railway", "yard")]);
    assert!(!found.contains_key("intermodal_ramp"), "{found:?}");
    let freight = roles("CPKC Lambton Yard", &[("railway", "yard")]);
    assert!(freight.contains_key("intermodal_ramp"), "{freight:?}");
}
