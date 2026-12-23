//! Canada's census subdivisions (Statistics Canada, 2021 Census boundary
//! files, Open Government Licence - Canada): the municipalities, for the
//! places where a municipality is the local level a driver would name.
//!
//! - Alberta, Saskatchewan and Manitoba: every subdivision. Their census
//!   divisions are numbered statistical areas no sign names; their counties,
//!   municipal districts and rural municipalities are the local governments.
//! - Ontario: the single-tier municipalities that stand outside any county,
//!   region or district (Toronto, Hamilton, the separated cities such as
//!   Kingston and Barrie), from the province's own list. They come before
//!   the census divisions, so the city is named inside its county's
//!   outline.
//!
//! Input (`--csd`): the 2021 census subdivision boundaries as GeoJSON in
//! longitude and latitude, with the columns `CSDUID`, `CSDNAME`, `CSDTYPE`
//! and `PRUID`. Statistics Canada's own site refuses a cloud session, so
//! the copy read on 2026-12-22 came from Esri Canada's republication,
//! "Canadian Census Subdivision (CSD) Boundaries - 2021"
//! (`services.arcgis.com/wjcPoefzjpzCgffS/arcgis/rest/services/CensusSubdivision/FeatureServer/0`,
//! all 5,161 subdivisions, `outSR=4326`, `maxAllowableOffset=0.0002`). The
//! merged file is kept as `statcan-csd-2021.geojson.gz` in the project's
//! `liam-stream-feedback/data` folder.
//!
//! Type words come from Statistics Canada's census subdivision types
//! (`CSDTYPE`: CY city, T town, RM rural municipality, MU municipality, MD
//! municipal district, SM specialized municipality, ID improvement district,
//! SA special area). Villages, summer villages, resort villages, northern
//! villages and hamlets, First Nations reserves and settlements, Métis
//! settlements, local government districts and unorganized areas are kept
//! with `spoken` false (director's ruling, 2026-12-22), except Saskatchewan's
//! unorganized north, which is the Northern Saskatchewan Administration
//! District.

use std::path::Path;

use super::shp::Polygon;
use super::statcan::{province, rings, Division};
use crate::util::Result;

/// Ontario's single-tier municipalities outside any county, region or
/// district, by the census subdivision that holds each one (`CSDUID`, then
/// the recorded name for the reader: there is also a Hamilton township in
/// Northumberland), named as the
/// Ministry of Municipal Affairs and Housing lists them ("List of Ontario
/// municipalities", data.ontario.ca, `municipalities_-_en_2026-0526.csv`,
/// Open Government Licence - Ontario, read 2026-12-22): every "Single Tier"
/// row whose geographic area is not one of the ten districts, plus Greater
/// Sudbury, which lies inside the Sudbury District's outline but is its own
/// census division. The single-tier municipalities inside a district are
/// spoken by the district. Pelee is an island off the map, listed for
/// completeness.
const ONTARIO_SINGLE_TIER: &[(&str, &str, &str)] = &[
    ("3543042", "Barrie", "the City of Barrie"),
    ("3512005", "Belleville", "the City of Belleville"),
    ("3529005", "Brant", "the County of Brant"),
    ("3529006", "Brantford", "the City of Brantford"),
    ("3507015", "Brockville", "the City of Brockville"),
    (
        "3536020",
        "Chatham-Kent",
        "the Municipality of Chatham-Kent",
    ),
    ("3501012", "Cornwall", "the City of Cornwall"),
    ("3507024", "Gananoque", "the Town of Gananoque"),
    (
        "3553005",
        "Greater Sudbury / Grand Sudbury",
        "the City of Greater Sudbury",
    ),
    ("3523008", "Guelph", "the City of Guelph"),
    ("3528018", "Haldimand County", "Haldimand County"),
    ("3525005", "Hamilton", "the City of Hamilton"),
    ("3516010", "Kawartha Lakes", "the City of Kawartha Lakes"),
    ("3510010", "Kingston", "the City of Kingston"),
    ("3539036", "London", "the City of London"),
    ("3528052", "Norfolk County", "Norfolk County"),
    ("3543052", "Orillia", "the City of Orillia"),
    ("3506008", "Ottawa", "the City of Ottawa"),
    ("3537001", "Pelee", "the Township of Pelee"),
    ("3547064", "Pembroke", "the City of Pembroke"),
    ("3515014", "Peterborough", "the City of Peterborough"),
    ("3507008", "Prescott", "the Town of Prescott"),
    (
        "3513020",
        "Prince Edward County",
        "the County of Prince Edward",
    ),
    ("3512015", "Quinte West", "the City of Quinte West"),
    ("3509004", "Smiths Falls", "the Town of Smiths Falls"),
    ("3531016", "St. Marys", "the Town of St. Marys"),
    ("3534021", "St. Thomas", "the City of St. Thomas"),
    ("3531011", "Stratford", "the City of Stratford"),
    ("3520005", "Toronto", "the City of Toronto"),
    ("3537039", "Windsor", "the City of Windsor"),
];

/// Alberta's specialized municipalities whose recorded name does not carry
/// their kind, as each municipality names itself on its own site, read
/// 2026-12-22 (jasper-alberta.ca "Municipality of Jasper", rmwb.ca
/// "Regional Municipality of Wood Buffalo", crowsnestpass.com, whose
/// accounts are "MunicipalityofCNP"). Strathcona, Lac la Biche and Mackenzie
/// carry "County" in their recorded name.
const ALBERTA_SPECIALIZED: &[(&str, &str)] = &[
    ("Crowsnest Pass", "the Municipality of Crowsnest Pass"),
    ("Jasper", "the Municipality of Jasper"),
    ("Wood Buffalo", "the Regional Municipality of Wood Buffalo"),
];

/// "Corman Park No. 344" without its number: the number is the province's
/// filing number, not part of how the municipality is named aloud.
fn without_number(name: &str) -> &str {
    match name.find(" No. ") {
        Some(i) => name[..i].trim_end(),
        None => name,
    }
}

/// The name a driver would say for a subdivision, or None when it is kept
/// silent. `name` is the recorded name with its spaces collapsed.
pub fn spoken_subdivision(uid: &str, name: &str, csdtype: &str) -> Option<String> {
    let pruid = uid.get(..2).unwrap_or_default();
    // "Flin Flon (Part)": the census splits a city across a provincial
    // line; the part is still the city.
    let name = name.strip_suffix(" (Part)").unwrap_or(name);
    if pruid == "35" {
        return ONTARIO_SINGLE_TIER
            .iter()
            .find(|(code, _, _)| *code == uid)
            .map(|(_, _, spoken)| spoken.to_string());
    }
    if !matches!(pruid, "46" | "47" | "48") {
        return None;
    }
    let bare = without_number(name);
    Some(match (pruid, csdtype) {
        (_, "CY") => format!("the City of {name}"),
        (_, "T") => format!("the Town of {name}"),
        // North Battleford is Saskatchewan's one "CN" subdivision; it names
        // itself the City of North Battleford (cityofnb.ca, read 2026-12-22).
        ("47", "CN") if name == "North Battleford" => "the City of North Battleford".into(),
        ("46" | "47", "RM") => format!("the Rural Municipality of {bare}"),
        ("46", "MU") => format!("the Municipality of {name}"),
        // Alberta's counties are municipal districts in the census and
        // carry "County" in their name ("Cypress County", "Forty Mile County
        // No. 8"); the rest are "the Municipal District of Taber".
        ("48", "MD") if bare.contains("County") => bare.to_string(),
        ("48", "MD") => format!("the Municipal District of {bare}"),
        ("48", "SM") => match ALBERTA_SPECIALIZED.iter().find(|(r, _)| *r == name) {
            Some((_, spoken)) => spoken.to_string(),
            None if name.contains("County") => name.to_string(),
            None => return None,
        },
        // "Improvement District No. 9 Banff" is its legal name, number and
        // all; Kananaskis is recorded bare.
        ("48", "ID") if name.starts_with("Improvement District") => name.to_string(),
        ("48", "ID") => format!("the {name} Improvement District"),
        ("48", "SA") => name.to_string(),
        ("47", "NO") if name == "Division No. 18, Unorganized" => {
            "the Northern Saskatchewan Administration District".into()
        }
        _ => return None,
    })
}

/// The subdivisions the county layer uses: every one on the prairies, and
/// Ontario's single-tier municipalities outside a county.
pub fn read(path: &Path) -> Result<Vec<Division>> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let v: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut out = Vec::new();
    for f in v
        .get("features")
        .and_then(|f| f.as_array())
        .into_iter()
        .flatten()
    {
        let prop = |k: &str| {
            f.pointer(&format!("/properties/{k}"))
                .and_then(|x| x.as_str())
                .unwrap_or_default()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        };
        let (uid, name, kind, pruid) = (
            prop("CSDUID"),
            prop("CSDNAME"),
            prop("CSDTYPE"),
            prop("PRUID"),
        );
        let spoken = spoken_subdivision(&uid, &name, &kind);
        let wanted = match pruid.as_str() {
            "46" | "47" | "48" => true,
            "35" => spoken.is_some(),
            _ => false,
        };
        if !wanted {
            continue;
        }
        let rings = rings(f.get("geometry"));
        if rings.is_empty() {
            continue;
        }
        let mut bbox = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &(x, y) in rings.iter().flatten() {
            bbox = (bbox.0.min(x), bbox.1.min(y), bbox.2.max(x), bbox.3.max(y));
        }
        out.push(Division {
            record: format!("{name} ({kind})"),
            spoken,
            province: province(&pruid),
            shape: Polygon { rings, bbox },
        });
    }
    if out.is_empty() {
        return Err(format!("{} holds no census subdivision", path.display()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prairie_municipalities_are_named_by_their_kind_without_their_number() {
        // The subdivision code only matters for its province here.
        let said = |n, t, p: &str| spoken_subdivision(&format!("{p}00000"), n, t);
        assert_eq!(
            said("Calgary", "CY", "48").as_deref(),
            Some("the City of Calgary")
        );
        assert_eq!(
            said("Corman Park No. 344", "RM", "47").as_deref(),
            Some("the Rural Municipality of Corman Park")
        );
        assert_eq!(
            said("Forty Mile County No. 8", "MD", "48").as_deref(),
            Some("Forty Mile County")
        );
        assert_eq!(
            said("Pincher Creek No. 9", "MD", "48").as_deref(),
            Some("the Municipal District of Pincher Creek")
        );
        assert_eq!(
            said("Wood Buffalo", "SM", "48").as_deref(),
            Some("the Regional Municipality of Wood Buffalo")
        );
        assert_eq!(
            said("Strathcona County", "SM", "48").as_deref(),
            Some("Strathcona County")
        );
        assert_eq!(
            said("Rhineland", "MU", "46").as_deref(),
            Some("the Municipality of Rhineland")
        );
        assert_eq!(
            said("Flin Flon (Part)", "CY", "46").as_deref(),
            Some("the City of Flin Flon")
        );
        assert_eq!(
            said("Division No. 18, Unorganized", "NO", "47").as_deref(),
            Some("the Northern Saskatchewan Administration District")
        );
        assert_eq!(
            said("Kananaskis", "ID", "48").as_deref(),
            Some("the Kananaskis Improvement District")
        );
        // Villages, reserves and unorganized land are recorded, not spoken.
        assert_eq!(said("Duchess", "VL", "48"), None);
        assert_eq!(said("Siksika 146", "IRI", "48"), None);
        assert_eq!(said("Division No. 23, Unorganized", "NO", "46"), None);
        assert_eq!(said("Pinawa", "LGD", "46"), None);
    }

    #[test]
    fn ontario_names_only_its_single_tier_municipalities_outside_a_county() {
        let said = |uid, n, t| spoken_subdivision(uid, n, t);
        assert_eq!(
            said("3520005", "Toronto", "C").as_deref(),
            Some("the City of Toronto")
        );
        assert_eq!(
            said("3525005", "Hamilton", "C").as_deref(),
            Some("the City of Hamilton")
        );
        // Northumberland's Hamilton township is spoken by its county.
        assert_eq!(said("3514019", "Hamilton", "TP"), None);
        assert_eq!(
            said("3510010", "Kingston", "CY").as_deref(),
            Some("the City of Kingston")
        );
        assert_eq!(
            said("3536020", "Chatham-Kent", "MU").as_deref(),
            Some("the Municipality of Chatham-Kent")
        );
        assert_eq!(
            said("3529005", "Brant", "CY").as_deref(),
            Some("the County of Brant")
        );
        assert_eq!(
            said("3553005", "Greater Sudbury / Grand Sudbury", "CV").as_deref(),
            Some("the City of Greater Sudbury")
        );
        // A lower-tier municipality is spoken by its county.
        assert_eq!(said("3518013", "Oshawa", "CY"), None);
        // A single-tier municipality in a district is spoken by the district.
        assert_eq!(said("3560027", "Dryden", "CY"), None);
    }
}
