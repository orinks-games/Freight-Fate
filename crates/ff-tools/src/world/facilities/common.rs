//! Helpers shared by every facility stage: distance, the raw-text screen, the
//! target list, the country-filtered merge and the JSON writer.

use std::path::Path;

use ff_core::data::world::World;

use crate::pyjson::{self, Object, Options, Value};
use crate::util::{self, Result};

/// Miles; the radius the Python pipeline used, kept so distances match.
pub const EARTH_RADIUS_MI: f64 = 3958.7613;

/// Great-circle distance in miles.
pub fn haversine_mi(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let dphi = p2 - p1;
    let dlmb = (lon2 - lon1).to_radians();
    let a = (dphi / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dlmb / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS_MI * a.sqrt().asin()
}

/// Text that must never reach a player: raw OpenStreetMap vocabulary. The
/// Python seven (`osm_id`, `amenity=`, `highway=`, `operator=`, `node/`,
/// `way/`, `relation/`) plus `source_ref`.
pub const RAW_MARKERS: &[&str] = &[
    "osm_id",
    "amenity=",
    "highway=",
    "operator=",
    "node/",
    "way/",
    "relation/",
    "source_ref",
];

/// Whitespace collapsed to single spaces, or "" when a raw marker is present.
pub fn clean_text(s: &str) -> String {
    let text = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let lower = text.to_lowercase();
    if RAW_MARKERS.iter().any(|m| lower.contains(m)) {
        String::new()
    } else {
        text
    }
}

/// One facility the pipeline builds a row for.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub facility_id: String,
    /// The underscore city key, e.g. `toronto_on_ca`.
    pub city: String,
    /// The full state or province name, e.g. `Ontario`.
    pub state: String,
    pub country: String,
    pub name: String,
    pub facility_type: String,
    pub lat: f64,
    pub lon: f64,
    pub city_lat: f64,
    pub city_lon: f64,
    /// A template or representative location: it never reads OSM.
    pub estimated: bool,
    /// The location's own source note, carried into the rows built from it.
    pub source_note: String,
}

/// Which cities (and facilities) a run owns. Empty lists mean "all".
#[derive(Clone, Debug, Default)]
pub struct Selection {
    /// Country codes such as `CA`.
    pub countries: Vec<String>,
    /// Province or state names or codes.
    pub provinces: Vec<String>,
    /// Facility ids; empty keeps every facility.
    pub only_ids: Vec<String>,
    /// City keys such as `anchorage_ak_us`; empty keeps every city of the
    /// selected countries and provinces. Lets a run own a handful of towns
    /// spread over states whose other cities it must not touch.
    pub cities: Vec<String>,
}

impl Selection {
    pub fn owns_city(&self, world: &World, city: &str) -> bool {
        let Some(c) = world.cities.get(city) else {
            return false;
        };
        let in_list = |list: &[String], values: &[&str]| {
            list.is_empty()
                || list
                    .iter()
                    .any(|w| values.iter().any(|v| v.eq_ignore_ascii_case(w)))
        };
        in_list(&self.countries, &[&c.country, &c.country_name])
            && in_list(&self.provinces, &[&c.state, &c.state_code])
            && in_list(&self.cities, &[city])
    }
}

/// The `generated` key a run records itself under: `canada` for the Canada
/// run, else the country codes joined, else `run`.
pub fn run_key(sel: &Selection) -> String {
    if sel.countries.len() == 1 && sel.countries[0].eq_ignore_ascii_case("CA") {
        "canada".to_string()
    } else if sel.countries.is_empty() {
        "run".to_string()
    } else {
        sel.countries
            .iter()
            .map(|c| c.to_lowercase())
            .collect::<Vec<_>>()
            .join("_")
    }
}

/// Every facility of the selected cities, sorted by facility id.
pub fn targets(world: &World, sel: &Selection) -> Vec<Target> {
    let mut out = Vec::new();
    for (key, city) in &world.cities {
        if !sel.owns_city(world, key) {
            continue;
        }
        for loc in &city.locations {
            if !sel.only_ids.is_empty() && !sel.only_ids.contains(&loc.id) {
                continue;
            }
            let estimated =
                loc.template || loc.source_note.to_lowercase().contains("representative");
            out.push(Target {
                facility_id: loc.id.clone(),
                city: key.clone(),
                state: city.state.clone(),
                country: city.country.clone(),
                name: loc.name.clone(),
                facility_type: loc.facility_type.clone(),
                lat: loc.lat,
                lon: loc.lon,
                city_lat: city.lat,
                city_lon: city.lon,
                estimated,
                source_note: loc.source_note.clone(),
            });
        }
    }
    out.sort_by(|a, b| a.facility_id.cmp(&b.facility_id));
    out
}

/// A row map after a country-filtered rebuild: owned rows are replaced by
/// `fresh`, every other row is kept untouched and in place.
pub fn merge_rows(
    existing: &Object,
    fresh: Vec<(String, Value)>,
    owned: impl Fn(&str, &Value) -> bool,
) -> Object {
    let fresh_keys: std::collections::HashSet<&str> =
        fresh.iter().map(|(k, _)| k.as_str()).collect();
    let mut out = Object::new();
    for (k, v) in existing.iter() {
        if owned(k, v) && !fresh_keys.contains(k.as_str()) {
            continue;
        }
        out.insert(k.clone(), v.clone());
    }
    for (k, v) in fresh {
        out.insert(k, v);
    }
    out
}

/// Write a data file the way the committed ones are written: `json.dumps`
/// with indent 2 and sorted keys, plus a final newline.
pub fn write_payload(path: &Path, v: &Value) -> Result<()> {
    let mut text = pyjson::dumps(v, &Options::indent(2).sorted());
    text.push('\n');
    util::write_text(path, &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn haversine_matches_python() {
        let d = haversine_mi(43.6532, -79.3832, 43.2557, -79.8711);
        assert!((d - 36.785054037529235).abs() < 1e-6, "{d}");
    }

    #[test]
    fn clean_text_drops_raw_markers() {
        assert_eq!(clean_text("way/123 Depot"), "");
        assert_eq!(clean_text("relation/9 Depot"), "");
        assert_eq!(clean_text("  ACME   Freight "), "ACME Freight");
    }

    fn row(city: &str) -> Value {
        let mut o = Object::new();
        o.insert("city", Value::Str(city.into()));
        Value::Object(o)
    }

    #[test]
    fn merge_keeps_foreign_rows_identical() {
        let us = row("albany_ny_us");
        let mut existing = Object::new();
        existing.insert("albany-ny-us:depot:a", us.clone());
        existing.insert("toronto-on-ca:depot:old", row("toronto_on_ca"));
        let fresh = vec![("toronto-on-ca:depot:new".to_string(), row("toronto_on_ca"))];
        let merged = merge_rows(&existing, fresh, |k, _| k.contains("-ca:"));
        assert_eq!(merged.get("albany-ny-us:depot:a"), Some(&us));
        assert!(merged.contains_key("toronto-on-ca:depot:new"));
        assert!(!merged.contains_key("toronto-on-ca:depot:old"));
    }

    #[test]
    fn a_city_list_owns_only_its_cities() {
        let root = util::repo_root();
        let world = World::load_from_json(&root.join("data")).expect("world loads");
        let sel = Selection {
            countries: vec!["US".into()],
            cities: vec!["anchorage_ak_us".into(), "reading_pa_us".into()],
            ..Selection::default()
        };
        assert!(sel.owns_city(&world, "anchorage_ak_us"));
        assert!(sel.owns_city(&world, "reading_pa_us"));
        // Same state, not named: untouched.
        assert!(!sel.owns_city(&world, "fairbanks_ak_us"));
        assert!(!sel.owns_city(&world, "lancaster_pa_us"));
        let t = targets(&world, &sel);
        assert!(!t.is_empty());
        assert!(t
            .iter()
            .all(|x| x.city == "anchorage_ak_us" || x.city == "reading_pa_us"));
    }

    #[test]
    fn targets_list_template_facilities() {
        let root = util::repo_root();
        let world = World::load_from_json(&root.join("data")).expect("world loads");
        let sel = Selection {
            countries: vec!["CA".into()],
            ..Selection::default()
        };
        let t = targets(&world, &sel);
        assert!(t.len() >= 259, "{}", t.len());
        assert!(t
            .iter()
            .any(|x| x.facility_id.starts_with("toronto-on-ca:")));
        assert!(t.iter().all(|x| x.state.len() > 2), "state codes leaked");
        assert!(t.windows(2).all(|w| w[0].facility_id <= w[1].facility_id));
    }
}
