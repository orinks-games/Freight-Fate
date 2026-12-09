//! The published count tables `ca-traffic` reads, each turned into
//! [`Count`]s. Every download is cached under `.route-cache/ca-traffic/`
//! (keyed by its URL, the way the HPMS client caches), so a re-run is
//! offline and gives the same answer; `--refresh` asks again.
//!
//! What each province publishes, checked 2026-12-09 (the report in
//! `/mnt/project-files/map-roadmap/brief-6/` has the full table):
//!
//! - Ontario: MTO's "Historical AADT & AADTT" layer (iCorridor), one
//!   polyline per traffic section, AADT and truck AADTT 1988 to 2019.
//! - Quebec: MTMD's "Débit de circulation" (Données Québec, CC-BY 4.0), one
//!   polyline per traffic section, DJMA by year for the last ten years.
//! - New Brunswick: DTI's AADT counts at point locations (2023), one point
//!   per counting station.
//! - Prince Edward Island: "OD0068 2018 Traffic Volumes", one polyline per
//!   section.
//! - The US side of a cross-border leg: FHWA HPMS, as `hpms-traffic` reads it.
//!
//! The rest publish no table that can be placed on a road: Alberta and Nova
//! Scotia publish tables keyed to section names with no geometry, British
//! Columbia's Traffic Data Program has no open licence, Saskatchewan and
//! Manitoba publish PDF maps and reports, the Northwest Territories key
//! their counters to highway kilometres, and Yukon publishes none.

use std::time::Duration;

use rayon::prelude::*;
use sha2::{Digest, Sha256};

use super::matching::{normalise_route, Agency, Count};
use crate::http;
use crate::util::{self, Result};
use crate::world::layers::hpms::traffic::{envelopes_with, ENVELOPE_PAD_M};
use crate::world::layers::hpms::{envelope, Client};
use crate::world::layers::Route;

const MTO_URL: &str = "https://services.arcgis.com/6iGx1Dq91oKtcE7x/arcgis/rest/services/\
                       Historical_AADT/FeatureServer/0/query";
const PEI_URL: &str = "https://services9.arcgis.com/zow9Ot3ujGSyJI3C/arcgis/rest/services/\
                       OD0068_2018_Traffic_Volumes/FeatureServer/0/query";
const MTMD_URL: &str = "https://ws.mapserver.transports.gouv.qc.ca/swtq?service=wfs&version=2.0.0\
                        &request=getfeature&typename=ms:circulation_routier\
                        &srsname=EPSG:4326&outputformat=geojson";
const DTI_URL: &str = "https://gnb.socrata.com/api/views/gdx2-xdus/rows.csv?accessType=DOWNLOAD";
const PAGE: usize = 1000;

/// The source note for a count from `agency`, for the year it holds.
pub fn source(agency: Agency, years: &str, accessed: &str) -> String {
    let (who, url) = match agency {
        Agency::Ontario => (
            "Ontario Ministry of Transportation, Historical AADT & AADTT (provincial highway \
             traffic sections, iCorridor)",
            "https://icorridor-mto-on-ca.hub.arcgis.com/",
        ),
        Agency::Quebec => (
            "Ministère des Transports et de la Mobilité durable du Québec, Débit de circulation \
             (DJMA by traffic section, CC-BY 4.0)",
            "https://www.donneesquebec.ca/recherche/dataset/debit-de-circulation",
        ),
        Agency::NewBrunswick => (
            "New Brunswick Department of Transportation and Infrastructure, AADT Counts at \
             Point Locations on the DTI Highway Network (Open Government Licence - New \
             Brunswick)",
            "https://gnb.socrata.com/datasets/gdx2-xdus",
        ),
        Agency::PrinceEdwardIsland => (
            "Government of Prince Edward Island, OD0068 2018 Traffic Volumes (Open Government \
             Licence - Prince Edward Island)",
            "https://data.princeedwardisland.ca/datasets/1d525965924f49ad8e81ca39a5a57918",
        ),
        Agency::Hpms => (
            "FHWA Highway Performance Monitoring System (HPMS) AADT, national ArcGIS Living \
             Atlas layer hpms_v2_view",
            "https://www.fhwa.dot.gov/policyinformation/hpms.cfm",
        ),
    };
    format!(
        "Read: {who}, AADT for {years}. Sections running the road's way within 120 m of the \
         leg's archived road (a counting station within 150 m covers halfway to the next one) \
         on the leg's own route numbers; median of each 5-mile window, rounded to the nearest \
         500, lone dips between agreeing neighbours carried across. Lanes each way from the \
         leg's own lane record. Accessed {accessed}: {url}"
    )
}

/// One cached GET of a whole file.
fn fetch(url: &str, refresh: bool) -> Result<Vec<u8>> {
    let key = hex::encode(Sha256::digest(url.as_bytes()));
    let path = util::repo_root()
        .join(".route-cache")
        .join("ca-traffic")
        .join(format!("{}.bin", &key[..24]));
    if !refresh {
        if let Ok(bytes) = std::fs::read(&path) {
            return Ok(bytes);
        }
    }
    let agent = http::agent(Some(Duration::from_secs(600)));
    let mut last = String::new();
    for attempt in 0..4 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_secs(2 << attempt));
        }
        match http::request(&agent, "GET", url, &[], None) {
            Ok(r) if r.status == 200 => {
                std::fs::create_dir_all(path.parent().ok_or("no cache folder")?)
                    .map_err(|e| e.to_string())?;
                std::fs::write(&path, &r.body).map_err(|e| e.to_string())?;
                return Ok(r.body);
            }
            Ok(r) => last = format!("{url} answered {}", r.status),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Polylines from an ArcGIS JSON answer, as `(lat, lon)`.
fn paths(feature: &serde_json::Value) -> Vec<(f64, f64)> {
    feature
        .pointer("/geometry/paths")
        .and_then(|p| p.as_array())
        .into_iter()
        .flatten()
        .filter_map(|path| path.as_array())
        .flatten()
        .filter_map(|pt| Some((pt.get(1)?.as_f64()?, pt.get(0)?.as_f64()?)))
        .collect()
}

/// Every feature of an ArcGIS layer, paged.
fn arcgis_all(client: &Client, fields: &str, order: &str) -> Result<Vec<serde_json::Value>> {
    let mut out = Vec::new();
    let mut offset = 0;
    loop {
        let v = client.query(&[
            ("where", "1=1".into()),
            ("outFields", fields.into()),
            ("returnGeometry", "true".into()),
            ("outSR", "4326".into()),
            ("geometryPrecision", "6".into()),
            ("orderByFields", order.into()),
            ("resultOffset", offset.to_string()),
            ("resultRecordCount", PAGE.to_string()),
            ("f", "json".into()),
        ])?;
        let features = v
            .get("features")
            .and_then(|f| f.as_array())
            .cloned()
            .unwrap_or_default();
        let n = features.len();
        out.extend(features);
        if n == 0 || v.get("exceededTransferLimit").and_then(|x| x.as_bool()) != Some(true) {
            break;
        }
        offset += n;
    }
    Ok(out)
}

/// Ontario: the latest year with a count, 2019 back to 2015.
pub fn ontario(refresh: bool) -> Result<Vec<Count>> {
    let client = Client::service("MTO", MTO_URL, "ca-traffic/mto", refresh);
    let years = [19, 18, 17, 16, 15];
    let fields = std::iter::once("FID,HIGHWAY".to_string())
        .chain(years.iter().map(|y| format!("AADT{y}")))
        .collect::<Vec<_>>()
        .join(",");
    let mut out = Vec::new();
    for f in arcgis_all(&client, &fields, "FID")? {
        let route = f
            .pointer("/attributes/HIGHWAY")
            .and_then(|h| h.as_str())
            .map(str::trim)
            .filter(|h| !h.is_empty())
            .map(normalise_route);
        let Some((year, aadt)) = years.iter().find_map(|y| {
            let v = f.pointer(&format!("/attributes/AADT{y}"))?.as_f64()?;
            (v > 0.0).then_some((2000 + y, v))
        }) else {
            continue;
        };
        out.push(Count {
            agency: Agency::Ontario,
            aadt,
            year,
            route,
            vertices: paths(&f),
        });
    }
    Ok(out)
}

/// Prince Edward Island: the 2018 sections.
pub fn pei(refresh: bool) -> Result<Vec<Count>> {
    let client = Client::service("PEI", PEI_URL, "ca-traffic/pei", refresh);
    let mut out = Vec::new();
    for f in arcgis_all(
        &client,
        "ObjectId,Route_Number,Annual_Average_Daily_Traffic,the_geom",
        "ObjectId",
    )? {
        let attr = |k: &str| f.pointer(&format!("/attributes/{k}")).cloned();
        let aadt = attr("Annual_Average_Daily_Traffic")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0);
        let route = attr("Route_Number")
            .and_then(|v| v.as_str().map(normalise_route))
            .filter(|r| r != "0");
        // The layer is a table: its lines are WKT text in `the_geom`.
        let wkt = attr("the_geom")
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default();
        for line in wkt_lines(&wkt) {
            out.push(Count {
                agency: Agency::PrinceEdwardIsland,
                aadt,
                year: 2018,
                route: route.clone(),
                vertices: line,
            });
        }
    }
    Ok(out)
}

/// Quebec: the latest year with a DJMA. The route number is the first five
/// digits of the section's RTSS (road, section, subsection) reference.
pub fn quebec(refresh: bool) -> Result<Vec<Count>> {
    let bytes = fetch(MTMD_URL, refresh)?;
    let v: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| format!("MTMD GeoJSON: {e}"))?;
    let mut out = Vec::new();
    for f in v
        .get("features")
        .and_then(|f| f.as_array())
        .into_iter()
        .flatten()
    {
        let p = |k: &str| f.pointer(&format!("/properties/{k}"));
        let latest = (1..=10).find_map(|i| {
            let value = p(&format!("val_djma_annee_{i}"))?
                .as_str()?
                .parse::<f64>()
                .ok()?;
            let year = p(&format!("djma_annee_{i}"))?.as_f64()? as i32;
            (value > 0.0).then_some((year, value))
        });
        let Some((year, aadt)) = latest else { continue };
        let route = p("rtss_debut")
            .and_then(|r| r.as_str())
            .and_then(|r| r.get(..5))
            .filter(|r| r.chars().all(|c| c.is_ascii_digit()))
            .map(normalise_route);
        for line in geojson_lines(f.get("geometry")) {
            out.push(Count {
                agency: Agency::Quebec,
                aadt,
                year,
                route: route.clone(),
                vertices: line,
            });
        }
    }
    Ok(out)
}

/// The lines of a GeoJSON LineString or MultiLineString, as `(lat, lon)`.
fn geojson_lines(geometry: Option<&serde_json::Value>) -> Vec<Vec<(f64, f64)>> {
    let Some(g) = geometry else {
        return Vec::new();
    };
    let line = |c: &serde_json::Value| -> Vec<(f64, f64)> {
        c.as_array()
            .into_iter()
            .flatten()
            .filter_map(|pt| Some((pt.get(1)?.as_f64()?, pt.get(0)?.as_f64()?)))
            .collect()
    };
    match g.get("type").and_then(|t| t.as_str()) {
        Some("LineString") => g.get("coordinates").map(line).into_iter().collect(),
        Some("MultiLineString") => g
            .get("coordinates")
            .and_then(|c| c.as_array())
            .into_iter()
            .flatten()
            .map(line)
            .collect(),
        _ => Vec::new(),
    }
}

/// New Brunswick: one point per counting station. The route is the four
/// digits after the R of its road-centreline id ("R0133001" is Route 133).
pub fn new_brunswick(refresh: bool) -> Result<Vec<Count>> {
    let bytes = fetch(DTI_URL, refresh)?;
    let text = String::from_utf8_lossy(&bytes);
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().ok_or("empty DTI table")?.split(',').collect();
    let col = |name: &str| {
        header
            .iter()
            .position(|h| h.trim() == name)
            .ok_or_else(|| format!("DTI table has no {name} column"))
    };
    let (c_geom, c_nid, c_aadt, c_year) = (
        col("the_geom")?,
        col("RCS_NID")?,
        col("AADT")?,
        col("VALID_YEAR")?,
    );
    let mut out = Vec::new();
    for row in lines {
        // The point is the only quoted field with commas in it: none.
        let cells: Vec<&str> = row.split(',').collect();
        let get = |i: usize| cells.get(i).map(|s| s.trim().trim_matches('"'));
        let Some(point) = get(c_geom).and_then(parse_point) else {
            continue;
        };
        let aadt = get(c_aadt)
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(0.0);
        let year = get(c_year).and_then(|s| s.parse().ok()).unwrap_or(0);
        let route = get(c_nid).and_then(route_from_nid);
        out.push(Count {
            agency: Agency::NewBrunswick,
            aadt,
            year,
            route,
            vertices: vec![point],
        });
    }
    Ok(out)
}

/// The lines of a WKT `LINESTRING` or `MULTILINESTRING`, as `(lat, lon)`.
fn wkt_lines(wkt: &str) -> Vec<Vec<(f64, f64)>> {
    let body = wkt
        .trim_start_matches(|c: char| c.is_ascii_alphabetic() || c.is_whitespace())
        .trim();
    body.split(['(', ')'])
        .map(str::trim)
        .filter(|part| part.chars().any(|c| c.is_ascii_digit()))
        .map(|part| {
            part.split(',')
                .filter_map(|pt| {
                    let mut it = pt.split_whitespace();
                    let lon: f64 = it.next()?.parse().ok()?;
                    let lat: f64 = it.next()?.parse().ok()?;
                    Some((lat, lon))
                })
                .collect::<Vec<_>>()
        })
        .filter(|line| line.len() >= 2)
        .collect()
}

/// `POINT (lon lat)` as `(lat, lon)`.
fn parse_point(wkt: &str) -> Option<(f64, f64)> {
    let inner = wkt.trim().strip_prefix("POINT")?.trim();
    let inner = inner.strip_prefix('(')?.strip_suffix(')')?;
    let mut it = inner.split_whitespace();
    let lon: f64 = it.next()?.parse().ok()?;
    let lat: f64 = it.next()?.parse().ok()?;
    Some((lat, lon))
}

/// "R0133001" or "Canada Street/Rue (R0008)" -> "133" / "8".
fn route_from_nid(nid: &str) -> Option<String> {
    nid.match_indices('R').find_map(|(at, _)| {
        let digits = nid.get(at + 1..at + 5)?;
        digits
            .chars()
            .all(|c| c.is_ascii_digit())
            .then(|| normalise_route(digits))
    })
}

/// HPMS sections (functional systems 1 to 4) along a road, with their route
/// numbers, for the US side of a cross-border leg.
pub fn hpms_along(client: &Client, route: &Route) -> Result<Vec<Count>> {
    let boxes = envelopes_with(route, 30.0, ENVELOPE_PAD_M);
    let pages: Result<Vec<Vec<Count>>> = boxes
        .par_iter()
        .map(|b| {
            let mut out = Vec::new();
            let mut offset = 0;
            loop {
                let v = client.query(&[
                    ("where", "F_SYSTEM<=4 AND AADT>0".into()),
                    ("geometry", envelope(*b)),
                    ("geometryType", "esriGeometryEnvelope".into()),
                    ("inSR", "4326".into()),
                    ("outSR", "4326".into()),
                    ("spatialRel", "esriSpatialRelIntersects".into()),
                    ("outFields", "AADT,ROUTE_NUMBER,Year_Record".into()),
                    ("returnGeometry", "true".into()),
                    ("maxAllowableOffset", "0.0005".into()),
                    ("geometryPrecision", "5".into()),
                    ("resultOffset", offset.to_string()),
                    ("resultRecordCount", "2000".into()),
                    ("f", "json".into()),
                ])?;
                let features = v
                    .get("features")
                    .and_then(|f| f.as_array())
                    .cloned()
                    .unwrap_or_default();
                for f in &features {
                    let attr = |k: &str| f.pointer(&format!("/attributes/{k}")).cloned();
                    out.push(Count {
                        agency: Agency::Hpms,
                        aadt: attr("AADT").and_then(|v| v.as_f64()).unwrap_or(0.0),
                        year: attr("Year_Record").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
                        route: attr("ROUTE_NUMBER")
                            .and_then(|v| v.as_f64())
                            .map(|n| (n as i64).to_string()),
                        vertices: paths(f),
                    });
                }
                if v.get("exceededTransferLimit").and_then(|x| x.as_bool()) != Some(true) {
                    break;
                }
                offset += features.len().max(1);
            }
            Ok(out)
        })
        .collect();
    Ok(pages?.into_iter().flatten().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_brunswick_ids_and_points_parse() {
        assert_eq!(route_from_nid("R0133001").as_deref(), Some("133"));
        assert_eq!(
            route_from_nid("Canada Street/Rue (R0008)").as_deref(),
            Some("8")
        );
        assert_eq!(route_from_nid("Wasis Road/Chemin"), None);
        assert_eq!(
            parse_point("POINT (-64.5088 46.2253)"),
            Some((46.2253, -64.5088))
        );
    }

    #[test]
    fn wkt_multilines_split() {
        let lines =
            wkt_lines("MULTILINESTRING ((-63.4 46.4, -63.5 46.5), (-63.6 46.6, -63.7 46.7))");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0][1], (46.5, -63.5));
        assert_eq!(wkt_lines("LINESTRING (-63.4 46.4, -63.5 46.5)").len(), 1);
    }

    #[test]
    fn geojson_multilines_split() {
        let g: serde_json::Value = serde_json::json!({
            "type": "MultiLineString",
            "coordinates": [[[-71.0, 46.0], [-71.1, 46.1]], [[-72.0, 47.0], [-72.1, 47.1]]]
        });
        let lines = geojson_lines(Some(&g));
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1][0], (47.0, -72.0));
    }
}
