//! The second reading of `osm-exit-routes`: a bare road number no route
//! relation names is read from the numbered road itself.
//!
//! Ontario's single-tier cities (Hamilton, Kingston, Chatham-Kent,
//! Belleville, Ottawa) number their roads with no relation in
//! OpenStreetMap, and a few county roads have none either. The road the
//! exit leads onto still carries the number in its own `ref`, and its
//! `name` says what it is:
//!
//! - a name that spells the number's kind ("Highway 38", "County Road 18")
//!   gives that kind, as the relation pass would have;
//! - a street name ("King Street West", "Joyceville Road") is what the
//!   driver turns onto, so it is spoken in place of the number, and a
//!   direction read beside the number is dropped, since the street name
//!   carries its own;
//! - a street the exit's destinations already name ("Centennial Parkway
//!   North") is said once, by them;
//! - an unnamed road, or none of that number within [`WAY_MATCH_M`], keeps
//!   the number as read.

use std::sync::LazyLock;

use regex::Regex;

use super::features::{self, tag, Select};
use crate::util::Result;
use crate::world::osm::geo::seg_dist_m;

/// How far from the exit the numbered road may run. Calibrated on the 51
/// Ontario and Quebec exits left bare on 2026-12-09 (2026-11-30 planet):
/// every road that was the exit's own crossroad lay within 908 m of the
/// exit's mile on the leg, and every same-numbered road that was not
/// (another stretch of King's Highway 118, Toronto's Kingston Road, Peel's
/// Mississauga Road) lay 6 km or more away. 2 km sits in that gap and
/// separates the two sets completely.
pub const WAY_MATCH_M: f64 = 2000.0;

/// Road classes a destination sign can lead onto.
const ROADS: &[&str] = &[
    "motorway",
    "trunk",
    "primary",
    "secondary",
    "tertiary",
    "unclassified",
    "residential",
    "motorway_link",
    "trunk_link",
    "primary_link",
    "secondary_link",
    "tertiary_link",
];

/// One numbered road way.
pub struct RefWay {
    pub id: i64,
    pub refs: Vec<String>,
    pub name: String,
    pub line: Vec<(f64, f64)>,
}

/// Every road way that carries a numbered `ref`.
pub fn read_ref_ways(pbfs: &[std::path::PathBuf]) -> Result<Vec<RefWay>> {
    let keep = |t: &[(&str, &str)]| {
        let has = |k: &str| t.iter().find(|(tk, _)| *tk == k).map(|(_, v)| *v);
        has("highway").is_some_and(|h| ROADS.contains(&h))
            && has("ref").is_some_and(|r| r.chars().any(|c| c.is_ascii_digit()))
    };
    let found = features::read(
        pbfs,
        &Select {
            node: None,
            way: Some(&keep),
            relation: None,
        },
    )?;
    Ok(found
        .ways
        .into_iter()
        .map(|w| RefWay {
            id: w.id,
            refs: tag(&w.tags, "ref")
                .unwrap_or("")
                .split(';')
                .map(|r| r.trim().to_uppercase())
                .collect(),
            name: tag(&w.tags, "name").unwrap_or("").trim().to_string(),
            line: w.coords,
        })
        .collect())
}

static KIND_IN_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(highway|county road|regional road|region road|district road)\s+(\d+[a-z]?)\b",
    )
    .unwrap()
});

/// "Highway 38" from a way named "Highway 38" with number 38; `None` when
/// the name does not spell this number's kind.
pub fn kind_in_name(name: &str, number: &str) -> Option<String> {
    let caps = KIND_IN_NAME.captures(name)?;
    if !caps[2].eq_ignore_ascii_case(number) {
        return None;
    }
    let kind = match caps[1].to_lowercase().as_str() {
        "highway" => "Highway",
        "county road" => "County Road",
        "district road" => "District Road",
        _ => "Regional Road",
    };
    Some(format!("{kind} {number}"))
}

/// The nearest way carrying `number` within [`WAY_MATCH_M`].
pub fn nearest_way<'a>(ways: &'a [RefWay], number: &str, lat: f64, lon: f64) -> Option<&'a RefWay> {
    let coslat = lat.to_radians().cos();
    let deg = WAY_MATCH_M / 111_000.0;
    ways.iter()
        .filter(|w| w.refs.iter().any(|r| r == number))
        .filter(|w| {
            w.line
                .iter()
                .any(|(a, b)| (a - lat).abs() < deg && (b - lon).abs() < deg / coslat.max(0.2))
        })
        .map(|w| {
            let d = w
                .line
                .windows(2)
                .map(|p| seg_dist_m(lat, lon, p[0], p[1], coslat))
                .fold(f64::INFINITY, f64::min);
            (d, w)
        })
        .filter(|(d, _)| *d <= WAY_MATCH_M)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, w)| w)
}

/// What a bare number becomes when read from its own road.
#[derive(Debug, Clone, PartialEq)]
pub enum WayReading {
    /// Spoken as this ("Highway 38 North", "King Street West"), read from
    /// the way with this id.
    Named(String, i64),
    /// Already said by the exit's destinations; the chunk goes.
    Dropped(i64),
}

/// Read bare `number` (with `rest`, the words read after it, such as a
/// direction) from the nearest way that carries it.
pub fn read_from_way(
    ways: &[RefWay],
    number: &str,
    rest: &str,
    destinations: &[String],
    lat: f64,
    lon: f64,
) -> Option<WayReading> {
    let way = nearest_way(ways, number, lat, lon)?;
    if let Some(kind) = kind_in_name(&way.name, number) {
        let spoken = [kind.as_str(), rest]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        return Some(WayReading::Named(spoken, way.id));
    }
    if way.name.is_empty() || way.name.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let lower = way.name.to_lowercase();
    if destinations
        .iter()
        .any(|d| d.to_lowercase().starts_with(&lower))
    {
        return Some(WayReading::Dropped(way.id));
    }
    Some(WayReading::Named(way.name.clone(), way.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn way(number: &str, name: &str, at: (f64, f64)) -> RefWay {
        RefWay {
            id: 7,
            refs: vec![number.into()],
            name: name.into(),
            line: vec![at, (at.0 + 0.001, at.1)],
        }
    }

    #[test]
    fn a_name_that_spells_the_kind_gives_it() {
        assert_eq!(
            kind_in_name("Highway 38", "38").as_deref(),
            Some("Highway 38")
        );
        assert_eq!(
            kind_in_name("County Road 18", "18").as_deref(),
            Some("County Road 18")
        );
        assert_eq!(kind_in_name("Highway 118", "18"), None);
        assert_eq!(kind_in_name("Paris Road", "2"), None);
    }

    #[test]
    fn a_street_is_spoken_by_name_once() {
        let ways = [
            way("8", "Main Street West", (43.25, -79.90)),
            way("20", "Centennial Parkway North", (43.23, -79.76)),
            way("38", "Highway 38", (44.27, -76.55)),
            way("2", "", (43.2, -80.3)),
        ];
        assert_eq!(
            read_from_way(&ways, "8", "East", &[], 43.25, -79.90),
            Some(WayReading::Named("Main Street West".into(), 7))
        );
        assert_eq!(
            read_from_way(
                &ways,
                "20",
                "",
                &["Centennial Parkway North".into()],
                43.23,
                -79.76
            ),
            Some(WayReading::Dropped(7))
        );
        assert_eq!(
            read_from_way(&ways, "38", "North", &[], 44.27, -76.55),
            Some(WayReading::Named("Highway 38 North".into(), 7))
        );
        assert_eq!(read_from_way(&ways, "2", "", &[], 43.2, -80.3), None);
    }

    #[test]
    fn a_road_out_of_reach_keeps_the_number() {
        let ways = [way("118", "Highway 118", (45.0, -79.3))];
        assert_eq!(read_from_way(&ways, "118", "West", &[], 45.06, -79.3), None);
    }
}
