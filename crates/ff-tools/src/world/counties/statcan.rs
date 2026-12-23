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
    /// A source of its own, in place of its file's (a dissolved village
    /// read as the municipality that took it in).
    pub source: Option<&'static str>,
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
/// (`CDTYPE`), or None for a division the game does not speak.
///
/// The division is the spoken level only where the province's own local
/// level matches it (director's ruling, 2026-12-22): British Columbia's
/// regional districts, Ontario's counties, regions and districts, and the
/// counties of New Brunswick, Nova Scotia and Prince Edward Island.
/// Alberta, Saskatchewan and Manitoba speak their municipalities instead
/// (`subdivisions`), and Quebec its regional county municipalities from the
/// province's own file (`quebec`). Numbered divisions, Yukon's single
/// division, the Northwest Territories' regions, Newfoundland's divisions
/// and Ontario's single-tier divisions (`CDR`, spoken by their
/// municipalities) are never spoken here. A name that reads with "the" in
/// a sentence carries it.
pub fn spoken_division(name: &str, cdtype: &str, pruid: &str) -> Option<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    match pruid {
        "59" => return british_columbia(&name).map(str::to_string),
        "11" | "12" | "13" | "35" => {}
        _ => return None,
    }
    match cdtype {
        // County (NS, PE, ON) and the New Brunswick county (CT).
        "CTY" | "CT" => Some(format!("{name} County")),
        "RM" => Some(format!("{name} Region")),
        "DIS" => Some(format!("{name} District")),
        "DM" => Some(format!("the District Municipality of {name}")),
        "UC" => Some(format!("the United Counties of {name}")),
        _ => None,
    }
}

/// British Columbia's divisions by each one's legal name as the Province
/// records it: the ABMS Regional Districts layer
/// (`WHSE_LEGAL_ADMIN_BOUNDARIES.ABMS_REGIONAL_DISTRICTS_SP` on
/// openmaps.gov.bc.ca, `ADMIN_AREA_NAME`), read 2026-12-22. The census
/// keeps two old names (Powell River is qathet since 2018, Skeena-Queen
/// Charlotte is North Coast since 2016) and Greater Vancouver for Metro
/// Vancouver. Stikine is the Province's "Stikine Region (Unincorporated)";
/// Northern Rockies is a regional municipality, not in that layer, named as
/// the Province's municipal list gives it.
fn british_columbia(name: &str) -> Option<&'static str> {
    Some(match name {
        "East Kootenay" => "the Regional District of East Kootenay",
        "Central Kootenay" => "the Regional District of Central Kootenay",
        "Kootenay Boundary" => "the Regional District of Kootenay Boundary",
        "Okanagan-Similkameen" => "the Regional District of Okanagan-Similkameen",
        "Fraser Valley" => "the Fraser Valley Regional District",
        "Greater Vancouver" => "the Metro Vancouver Regional District",
        "Capital" => "the Capital Regional District",
        "Cowichan Valley" => "the Cowichan Valley Regional District",
        "Nanaimo" => "the Regional District of Nanaimo",
        "Alberni-Clayoquot" => "the Regional District of Alberni-Clayoquot",
        "Strathcona" => "the Strathcona Regional District",
        "Comox Valley" => "the Comox Valley Regional District",
        "Powell River" => "the qathet Regional District",
        "Sunshine Coast" => "the Sunshine Coast Regional District",
        "Squamish-Lillooet" => "the Squamish-Lillooet Regional District",
        "Thompson-Nicola" => "the Thompson-Nicola Regional District",
        "Central Okanagan" => "the Regional District of Central Okanagan",
        "North Okanagan" => "the Regional District of North Okanagan",
        "Columbia-Shuswap" => "the Columbia Shuswap Regional District",
        "Cariboo" => "the Cariboo Regional District",
        "Mount Waddington" => "the Regional District of Mount Waddington",
        "Central Coast" => "the Central Coast Regional District",
        "Skeena-Queen Charlotte" => "the North Coast Regional District",
        "Kitimat-Stikine" => "the Regional District of Kitimat-Stikine",
        "Bulkley-Nechako" => "the Regional District of Bulkley-Nechako",
        "Fraser-Fort George" => "the Regional District of Fraser-Fort George",
        "Peace River" => "the Peace River Regional District",
        "Stikine" => "the Stikine Region",
        "Northern Rockies" => "the Northern Rockies Regional Municipality",
        _ => return None,
    })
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
            spoken: spoken_division(&prop("CDNAME"), &prop("CDTYPE"), &prop("PRUID")),
            province: province(&prop("PRUID")),
            source: None,
            shape: Polygon { rings, bbox },
        });
    }
    if out.is_empty() {
        return Err(format!("{} holds no census division", path.display()));
    }
    Ok(out)
}

/// Every ring of a Polygon or MultiPolygon, as `(lon, lat)`.
pub fn rings(geometry: Option<&serde_json::Value>) -> Vec<Vec<(f64, f64)>> {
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
        let said = |n, t, p| spoken_division(n, t, p);
        assert_eq!(
            said("Hastings", "CTY", "35").as_deref(),
            Some("Hastings County")
        );
        assert_eq!(said("Kings", "CT", "13").as_deref(), Some("Kings County"));
        assert_eq!(said("Durham", "RM", "35").as_deref(), Some("Durham Region"));
        assert_eq!(
            said("Leeds and Grenville", "UC", "35").as_deref(),
            Some("the United Counties of Leeds and Grenville")
        );
        assert_eq!(
            said("East Kootenay", "RD", "59").as_deref(),
            Some("the Regional District of East Kootenay")
        );
        assert_eq!(
            said("Greater Vancouver", "RD", "59").as_deref(),
            Some("the Metro Vancouver Regional District")
        );
        assert_eq!(
            said("Northern Rockies", "RD", "59").as_deref(),
            Some("the Northern Rockies Regional Municipality")
        );
        assert_eq!(
            said("Stikine", "REG", "59").as_deref(),
            Some("the Stikine Region")
        );
        // Quebec speaks from the province's own file, the prairies their
        // municipalities, Ontario's single-tier divisions theirs.
        assert_eq!(said("Témiscouata", "MRC", "24"), None);
        assert_eq!(said("Division No.  6", "CDR", "48"), None);
        assert_eq!(said("Toronto", "CDR", "35"), None);
        assert_eq!(said("Region 5", "REG", "61"), None);
        assert_eq!(said("Yukon", "TER", "60"), None);
        assert_eq!(said("Division No.  1", "CDR", "10"), None);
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
