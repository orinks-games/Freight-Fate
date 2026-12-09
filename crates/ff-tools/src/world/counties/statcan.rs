//! Canada's census divisions (Statistics Canada, 2021 Census boundary
//! files, Open Government Licence - Canada), as the county layer for
//! Canadian miles.
//!
//! A census division is the province's own county-level unit where the
//! province has one: a county in Nova Scotia, New Brunswick, Prince Edward
//! Island and much of Ontario, a regional municipality, district or united
//! counties elsewhere in Ontario, a regional county municipality (MRC) in
//! Quebec, a regional district in British Columbia. Where the province has
//! none, Statistics Canada numbers its own ("Division No. 6" on the
//! prairies and in Newfoundland, "Region 1" in the Northwest Territories),
//! and no driver sees those on a sign, so they are not spoken.
//!
//! Input (`--geojson`): the 2021 census division boundaries as GeoJSON in
//! longitude and latitude, with the columns `CDNAME`, `CDTYPE` and `PRUID`.
//! Statistics Canada's own download page and map service refuse a cloud
//! session with a security check, so the copy read on 2026-12-09 came from
//! Esri Canada's republication of the same file, "Canadian Census Division
//! (CD) Boundaries - 2021"
//! (`services.arcgis.com/wjcPoefzjpzCgffS/arcgis/rest/services/Census_Division/FeatureServer/0`,
//! all 293 divisions, `outSR=4326`, `maxAllowableOffset=0.0002`). The
//! merged file is kept as `statcan-cd-2021.geojson.gz` in the project's
//! `map-roadmap/brief-6` folder.

use std::path::Path;

use super::shp::Polygon;
use crate::util::Result;

/// One division: its spoken name (None when it is not spoken) and outline.
pub struct Division {
    /// The name as Statistics Canada records it, spaces collapsed.
    pub record: String,
    pub spoken: Option<String>,
    pub province: &'static str,
    pub shape: Polygon,
}

/// The province of a Statistics Canada province code.
pub fn province(pruid: &str) -> &'static str {
    match pruid {
        "10" => "Newfoundland and Labrador",
        "11" => "Prince Edward Island",
        "12" => "Nova Scotia",
        "13" => "New Brunswick",
        "24" => "Quebec",
        "35" => "Ontario",
        "46" => "Manitoba",
        "47" => "Saskatchewan",
        "48" => "Alberta",
        "59" => "British Columbia",
        "60" => "Yukon",
        "61" => "Northwest Territories",
        "62" => "Nunavut",
        _ => "",
    }
}

/// The name a driver would say for a division, by its census type
/// (`CDTYPE`), or None for a division no sign names. Statistics Canada
/// pads "Division No.  1" with two spaces; a numbered division is silent
/// whatever its spacing.
pub fn spoken_division(name: &str, cdtype: &str) -> Option<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    match cdtype {
        // County (NS, PE, ON) and the New Brunswick county (CT).
        "CTY" | "CT" => Some(format!("{name} County")),
        "RM" => Some(format!("{name} Region")),
        "DIS" => Some(format!("{name} District")),
        "DM" => Some(format!("District Municipality of {name}")),
        "UC" => Some(format!("United Counties of {name}")),
        "MRC" => Some(format!("{name} Regional County Municipality")),
        "RD" => Some(format!("Regional District of {name}")),
        // Numbered divisions (prairies, Newfoundland), the NWT's numbered
        // regions, Yukon's single division, Quebec's cities that stand as
        // their own division (TÉ), Ontario's single-tier cities (CDR), and
        // Nunavut's regions: no county a driver would name.
        _ => None,
    }
}

/// Every division in the file.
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
                .to_string()
        };
        let rings = rings(f.get("geometry"));
        if rings.is_empty() {
            continue;
        }
        let mut bbox = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &(x, y) in rings.iter().flatten() {
            bbox = (bbox.0.min(x), bbox.1.min(y), bbox.2.max(x), bbox.3.max(y));
        }
        out.push(Division {
            record: prop("CDNAME")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
            spoken: spoken_division(&prop("CDNAME"), &prop("CDTYPE")),
            province: province(&prop("PRUID")),
            shape: Polygon { rings, bbox },
        });
    }
    if out.is_empty() {
        return Err(format!("{} holds no census division", path.display()));
    }
    Ok(out)
}

/// Every ring of a Polygon or MultiPolygon, as `(lon, lat)`.
fn rings(geometry: Option<&serde_json::Value>) -> Vec<Vec<(f64, f64)>> {
    let Some(g) = geometry else {
        return Vec::new();
    };
    let ring = |r: &serde_json::Value| -> Vec<(f64, f64)> {
        r.as_array()
            .into_iter()
            .flatten()
            .filter_map(|pt| Some((pt.get(0)?.as_f64()?, pt.get(1)?.as_f64()?)))
            .collect()
    };
    let coords = g.get("coordinates").and_then(|c| c.as_array());
    match g.get("type").and_then(|t| t.as_str()) {
        Some("Polygon") => coords.into_iter().flatten().map(ring).collect(),
        Some("MultiPolygon") => coords
            .into_iter()
            .flatten()
            .filter_map(|p| p.as_array())
            .flatten()
            .map(ring)
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn divisions_are_named_by_their_kind_and_numbered_ones_stay_silent() {
        assert_eq!(
            spoken_division("Hastings", "CTY").as_deref(),
            Some("Hastings County")
        );
        assert_eq!(
            spoken_division("Kings", "CT").as_deref(),
            Some("Kings County")
        );
        assert_eq!(
            spoken_division("Durham", "RM").as_deref(),
            Some("Durham Region")
        );
        assert_eq!(
            spoken_division("East Kootenay", "RD").as_deref(),
            Some("Regional District of East Kootenay")
        );
        assert_eq!(spoken_division("Division No.  6", "CDR"), None);
        assert_eq!(spoken_division("Region 5", "REG"), None);
        assert_eq!(spoken_division("Lévis", "TÉ"), None);
    }

    #[test]
    fn multipolygons_keep_every_ring() {
        let g = serde_json::json!({
            "type": "MultiPolygon",
            "coordinates": [
                [[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 0.0]]],
                [[[2.0, 0.0], [3.0, 0.0], [3.0, 1.0], [2.0, 0.0]]]
            ]
        });
        assert_eq!(rings(Some(&g)).len(), 2);
    }
}
