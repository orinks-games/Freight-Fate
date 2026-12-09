//! Is a point in town? The United States Census boundaries, read without a
//! GIS stack (the port of the deleted `tools/census_boundaries.py`).
//!
//! A state's in-town statutory speed limit governs only inside the territory
//! its code names: a business, residence or urban district (defined by how
//! densely the road frontage is built up), or the corporate limits of a city,
//! town or village. Neither is drawn on any map the game has, so the street
//! bake uses the nearest official boundary, chosen per state by the
//! `town_basis` of its row in `data/street_limits.json`:
//!
//! * `urban_area`: Census 2020 Urban Areas (TIGER/Line 2023, UAC20), the
//!   Bureau's own delineation of densely built-up territory. DERIVED as the
//!   stand-in for a frontage-density district: the statute measures
//!   frontage, the Census measures housing and population density, and the
//!   two edges do not coincide street by street.
//! * `municipal`: incorporated places (Census cartographic boundary 2023,
//!   1:500,000), every place whose LSAD is not a census designated place
//!   (57). READ: these ARE the corporate limits the code names, generalised
//!   to about 100 m.
//!
//! Download both (official, U.S. Census Bureau):
//!   <https://www2.census.gov/geo/tiger/TIGER2023/UAC/tl_2023_us_uac20.zip>
//!   <https://www2.census.gov/geo/tiger/GENZ2023/shp/cb_2023_us_place_500k.zip>
//! and unzip each into a folder of its own name inside the directory given
//! to [`CensusTowns::load`] (by default `~/.cache/freight-fate-census`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::town::{shp_polygons, Layer, TownJudge};
use crate::radio::dbf;
use crate::util::Result;

pub const URBAN_AREAS: &str = "tl_2023_us_uac20";
pub const PLACES: &str = "cb_2023_us_place_500k";
/// The LSAD code of a census designated place: a statistical area with no
/// corporate limits, so never a municipal boundary.
const CDP_LSAD: &str = "57";

/// Which Census boundary a state's in-town limit keys on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TownBasis {
    UrbanArea,
    Municipal,
}

impl TownBasis {
    /// A `town_basis` value from the limits table; anything else (or none)
    /// is the urban area, as in the Python bake.
    pub fn parse(text: Option<&str>) -> Self {
        match text {
            Some("municipal") => TownBasis::Municipal,
            _ => TownBasis::UrbanArea,
        }
    }
}

/// The state name to boundary map, from `data/street_limits.json`.
pub fn bases_from_limits(json: &serde_json::Value) -> HashMap<String, TownBasis> {
    json.get("limits")
        .and_then(serde_json::Value::as_object)
        .map(|rows| {
            rows.iter()
                .map(|(state, row)| {
                    let basis = row.get("town_basis").and_then(serde_json::Value::as_str);
                    (state.clone(), TownBasis::parse(basis))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The default download folder.
pub fn default_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join(".cache").join("freight-fate-census")
}

/// The Census boundaries, ready to answer [`TownJudge::in_town_in`].
pub struct CensusTowns {
    urban: Layer,
    municipal: Layer,
    bases: HashMap<String, TownBasis>,
}

/// Reads one shapefile layer in longitude and latitude, keeping the records
/// `keep` accepts (by their attribute row).
fn read_layer(dir: &Path, stem: &str, keep: impl Fn(&dbf::Row) -> bool) -> Result<Layer> {
    let base = dir.join(stem).join(stem);
    let shp = base.with_extension("shp");
    let prj = base.with_extension("prj");
    let missing = |path: &Path, e: std::io::Error| {
        format!(
            "{}: {e}. The Census boundaries are missing; download {stem}.zip (see \
             town_census.rs) and unzip it there. A street limit cannot be judged in \
             town or out without them.",
            path.display()
        )
    };
    // Geographic NAD83: the coordinates are longitude and latitude already.
    let wkt = std::fs::read_to_string(&prj).map_err(|e| missing(&prj, e))?;
    if !wkt.starts_with("GEOGCS") || !wkt.contains("North_American_1983") {
        return Err(format!(
            "{}: not geographic NAD83 longitude and latitude",
            prj.display()
        ));
    }
    let data = std::fs::read(&shp).map_err(|e| missing(&shp, e))?;
    let polygons =
        shp_polygons(&data, |x, y| (x, y)).map_err(|e| format!("{}: {e}", shp.display()))?;
    let rows = dbf::read(&base.with_extension("dbf"))?;
    if rows.len() != polygons.len() {
        return Err(format!(
            "{}: {} shapes but {} attribute rows",
            shp.display(),
            polygons.len(),
            rows.len()
        ));
    }
    let kept: Vec<_> = polygons
        .into_iter()
        .zip(&rows)
        .filter(|(_, row)| keep(row))
        .map(|(rings, _)| rings)
        .collect();
    Ok(Layer::new(kept))
}

impl CensusTowns {
    /// Reads both layers from `dir`, and each state's basis from the limits
    /// table. Refuses loudly without the files, as the Canadian judge does.
    pub fn load(dir: &Path, limits: &Path) -> Result<Self> {
        let text =
            std::fs::read_to_string(limits).map_err(|e| format!("{}: {e}", limits.display()))?;
        let json: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", limits.display()))?;
        Ok(CensusTowns {
            urban: read_layer(dir, URBAN_AREAS, |_| true)?,
            municipal: read_layer(dir, PLACES, |row| {
                row.get("LSAD").map(String::as_str) != Some(CDP_LSAD)
            })?,
            bases: bases_from_limits(&json),
        })
    }

    #[cfg(test)]
    pub(super) fn from_layers(
        urban: Layer,
        municipal: Layer,
        bases: HashMap<String, TownBasis>,
    ) -> Self {
        CensusTowns {
            urban,
            municipal,
            bases,
        }
    }

    pub fn basis(&self, state: &str) -> TownBasis {
        self.bases
            .get(state.trim())
            .copied()
            .unwrap_or(TownBasis::UrbanArea)
    }
}

impl TownJudge for CensusTowns {
    fn in_town(&self, lat: f64, lon: f64) -> bool {
        self.urban.contains(lat, lon)
    }

    fn in_town_in(&self, state: &str, lat: f64, lon: f64) -> bool {
        match self.basis(state) {
            TownBasis::UrbanArea => self.urban.contains(lat, lon),
            TownBasis::Municipal => self.municipal.contains(lat, lon),
        }
    }

    fn source_text(&self) -> &str {
        "the boundary the state's code keys on: Census 2020 Urban Areas (TIGER/Line 2023 \
         UAC20) as the stand-in for a built-up district, or the incorporated places of the \
         Census 2023 cartographic boundary file (1:500,000) as the corporate limits"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(w: f64, s: f64, e: f64, n: f64) -> Vec<Vec<(f64, f64)>> {
        vec![vec![(w, s), (e, s), (e, n), (w, n), (w, s)]]
    }

    fn judge() -> CensusTowns {
        let bases = HashMap::from([
            ("Alaska".to_string(), TownBasis::UrbanArea),
            ("Ohio".to_string(), TownBasis::Municipal),
        ]);
        CensusTowns::from_layers(
            Layer::new(vec![square(-150.0, 61.0, -149.0, 62.0)]),
            Layer::new(vec![square(-83.0, 40.0, -82.0, 41.0)]),
            bases,
        )
    }

    #[test]
    fn each_state_reads_the_boundary_its_code_names() {
        let j = judge();
        assert!(j.in_town_in("Alaska", 61.2, -149.9));
        // An urban area judge does not read the corporate limits layer.
        assert!(!j.in_town_in("Alaska", 40.5, -82.5));
        assert!(j.in_town_in("Ohio", 40.5, -82.5));
        assert!(!j.in_town_in("Ohio", 61.2, -149.9));
        // A state the table does not know takes the urban area, as before.
        assert!(j.in_town_in("Nowhere", 61.2, -149.9));
    }

    #[test]
    fn town_basis_reads_the_limits_table() {
        let json = serde_json::json!({"limits": {
            "Ohio": {"town_basis": "municipal"},
            "Alaska": {"town_basis": "urban_area"},
            "Texas": {}
        }});
        let bases = bases_from_limits(&json);
        assert_eq!(bases["Ohio"], TownBasis::Municipal);
        assert_eq!(bases["Alaska"], TownBasis::UrbanArea);
        assert_eq!(bases["Texas"], TownBasis::UrbanArea);
    }

    /// The committed table's municipal states are the six the Python bake
    /// knew, so a run keys each state on the boundary its code names.
    #[test]
    fn committed_table_names_six_municipal_states() {
        let path = crate::util::repo_root()
            .join("data")
            .join("street_limits.json");
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut municipal: Vec<String> = bases_from_limits(&json)
            .into_iter()
            .filter(|(_, b)| *b == TownBasis::Municipal)
            .map(|(s, _)| s)
            .collect();
        municipal.sort();
        assert_eq!(
            municipal,
            [
                "District of Columbia",
                "Michigan",
                "North Carolina",
                "Ohio",
                "Washington",
                "Wisconsin"
            ]
        );
    }
}
