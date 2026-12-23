//! Quebec's regional county municipalities and equivalent territories, from
//! the province's own administrative boundaries: Ministère des Ressources
//! naturelles et des Forêts, "Découpages administratifs" at 1:100 000
//! (BDAT adm, layers `mrc_s` and `munic_s`, DBF dated 2026-12-15), CC BY
//! 4.0, read 2026-12-22 from
//! `diffusion.mern.gouv.qc.ca/diffusion/RGQ/Vectoriel/Theme/Regional/SDA_100k/SHP/BDAT(adm)_SHP.zip`
//! and turned into GeoJSON with
//! `ogr2ogr -f GeoJSON -t_srs EPSG:4326 -lco COORDINATE_PRECISION=6 -simplify 0.0002`.
//!
//! The province's file rather than the census divisions: Statistics Canada
//! merges some regional county municipalities with a neighbour
//! (Sept-Rivières with Caniapiscau, Le Fjord-du-Saguenay with the city of
//! Saguenay), and the province keeps each one apart.
//!
//! - A regional county municipality is spoken in its official English form,
//!   "the Témiscouata Regional County Municipality", name as recorded,
//!   accents included.
//! - A territory equivalent to a regional county municipality
//!   (`MRS_DE_IND` "Municipalité régionale de comté géographique") is
//!   either a city that holds the powers itself (Laval, Lévis, Gatineau,
//!   Sherbrooke) or an urban agglomeration (Montréal, Longueuil, Québec,
//!   La Tuque), plus the north. The game names the municipality under the
//!   truck, by its recorded name: "Laval", "Dorval", "Brossard". See
//!   [`spoken_municipality`].
//! - An Indigenous territory (`MUS_DE_IND` "Territoire autochtone") is
//!   recorded but not spoken, inside an MRC or not: no MRC governs it.

use std::collections::HashSet;
use std::path::Path;

use super::shp::Polygon;
use super::statcan::{rings, Division};
use crate::util::Result;

const EQUIVALENT_TERRITORY: &str = "Municipalité régionale de comté géographique";

fn features(path: &Path) -> Result<Vec<serde_json::Value>> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let v: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    match v.get("features").and_then(|f| f.as_array()) {
        Some(list) if !list.is_empty() => Ok(list.clone()),
        _ => Err(format!("{} holds no feature", path.display())),
    }
}

fn prop(f: &serde_json::Value, k: &str) -> String {
    f.pointer(&format!("/properties/{k}"))
        .and_then(|x| x.as_str())
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn outline(f: &serde_json::Value) -> Option<Polygon> {
    let rings = rings(f.get("geometry"));
    if rings.is_empty() {
        return None;
    }
    let mut bbox = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for &(x, y) in rings.iter().flatten() {
        bbox = (bbox.0.min(x), bbox.1.min(y), bbox.2.max(x), bbox.3.max(y));
    }
    Some(Polygon { rings, bbox })
}

/// The spoken form of a regional county municipality. A name that opens
/// with its own French article ("Les Moulins", "L'Islet") takes no "the".
pub fn spoken_mrc(name: &str) -> String {
    let has_article = ["Le ", "La ", "Les ", "L'", "L’"]
        .iter()
        .any(|a| name.starts_with(a));
    if has_article {
        format!("{name} Regional County Municipality")
    } else {
        format!("the {name} Regional County Municipality")
    }
}

/// The spoken form of a municipality inside a territory equivalent to a
/// regional county municipality: by its recorded name, with no type word,
/// like its neighbours ("Montréal", "Brossard", "Senneville"). Unorganized
/// and water territories (`NO`, `G`) have no municipality and stay silent.
///
/// - The capital is recorded as plain "Québec", which a listener takes for
///   the province, so it is spoken "Québec City", its common English form.
/// - The Eeyou Istchee Baie-James regional government's territory (`GR`)
///   is spoken by its English name, "the Eeyou Istchee James Bay
///   Territory", as Quebec's Act establishing the Eeyou Istchee James Bay
///   Regional Government (CQLR c. G-1.04, s. 37, LégisQuébec, read
///   2026-12-23) names it.
pub fn spoken_municipality(name: &str, designation: &str) -> Option<String> {
    match (designation, name) {
        ("GR", "Eeyou Istchee Baie-James") => {
            Some("the Eeyou Istchee James Bay Territory".to_string())
        }
        ("V", "Québec") => Some("Québec City".to_string()),
        ("V" | "VL" | "M" | "P", _) => Some(name.to_string()),
        _ => None,
    }
}

/// Quebec's areas in lookup order: first the municipalities that stand
/// for themselves (inside an equivalent territory, and every Indigenous
/// territory), then the regional county municipalities around them.
pub fn read(mrc_path: &Path, munic_path: &Path) -> Result<Vec<Division>> {
    let mrcs = features(mrc_path)?;
    let equivalent: HashSet<String> = mrcs
        .iter()
        .filter(|f| prop(f, "MRS_DE_IND") == EQUIVALENT_TERRITORY)
        .map(|f| prop(f, "MRS_CO_MRC"))
        .collect();
    let mut out = Vec::new();
    for f in features(munic_path)? {
        let (name, designation) = (prop(&f, "MUS_NM_MUN"), prop(&f, "MUS_CO_DES"));
        let indigenous = prop(&f, "MUS_DE_IND") == "Territoire autochtone";
        let in_territory = equivalent.contains(&prop(&f, "MUS_CO_MRC"));
        if !indigenous && !in_territory {
            continue;
        }
        let Some(shape) = outline(&f) else { continue };
        out.push(Division {
            record: format!("{name} ({designation})"),
            spoken: if indigenous {
                None
            } else {
                spoken_municipality(&name, &designation)
            },
            province: "Quebec",
            source: None,
            shape,
        });
    }
    for f in &mrcs {
        if equivalent.contains(&prop(f, "MRS_CO_MRC")) {
            continue;
        }
        let Some(shape) = outline(f) else { continue };
        let name = prop(f, "MRS_NM_MRC");
        out.push(Division {
            spoken: Some(spoken_mrc(&name)),
            record: format!("{name} (MRC)"),
            province: "Quebec",
            source: None,
            shape,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quebec_names_its_mrcs_in_english_and_its_cities_as_recorded() {
        assert_eq!(
            spoken_mrc("Témiscouata"),
            "the Témiscouata Regional County Municipality"
        );
        assert_eq!(
            spoken_mrc("Les Jardins-de-Napierville"),
            "Les Jardins-de-Napierville Regional County Municipality"
        );
        assert_eq!(
            spoken_mrc("L'Islet"),
            "L'Islet Regional County Municipality"
        );
        assert_eq!(spoken_municipality("Laval", "V").as_deref(), Some("Laval"));
        assert_eq!(
            spoken_municipality("Senneville", "VL").as_deref(),
            Some("Senneville")
        );
        assert_eq!(
            spoken_municipality("Lac-Édouard", "M").as_deref(),
            Some("Lac-Édouard")
        );
        assert_eq!(
            spoken_municipality("Eeyou Istchee Baie-James", "GR").as_deref(),
            Some("the Eeyou Istchee James Bay Territory")
        );
        assert_eq!(
            spoken_municipality("TNO aquatique de la MRC géographique de Montréal", "G"),
            None
        );
        assert_eq!(
            spoken_municipality("Québec", "V").as_deref(),
            Some("Québec City")
        );
    }
}
