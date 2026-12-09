//! `osm-villages`: the towns and villages a leg passes, as `village`
//! landmarks the ride-along names.
//!
//! A port of the deleted `tools/bake_villages.py` and its place extractor
//! (`tools/extract_osm_places.py`). Named `place=town|village` nodes (never
//! hamlets: a handful of houses is not somewhere the driver arrives, and
//! never a ghost town or abandoned place, see [`is_gone`]) within
//! 12 miles of the road are projected onto it, nearest first, at most 30 a
//! leg. Each keeps its `off_mi`, so the game can name only the ones the road
//! reaches and still answer "eleven miles ahead" for the rest. Dropped: a
//! place whose name another landmark, a checkpoint or either end city
//! already speaks; a place within 4 miles of a dispatch city (20 miles when
//! the names match), which is that city; a name a screen reader cannot read
//! as one place ("Camp Verde / Matthi:wa"). A village the road runs through
//! (half a mile or closer) that sits just before a speed drop to 45 or less
//! moves to 0.2 mile ahead of the drop, so its name explains the limit.
//! With `--boundaries` (an extract holding the province and state
//! boundaries), a place on the other side of the Canada–United States border
//! from the road is dropped: Youngstown, New York is across the Niagara from
//! the QEW, not on it. A place within a mile of the road's own crossing is
//! kept, since the road itself is on both sides there. A First Nations
//! reserve's number is not spoken ("Okanagan 1" is "Okanagan"), and the
//! neighbourhoods in [`CITY_NEIGHBOURHOODS`] are not named on legs to their
//! city. Run after `osm-landmarks`.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::border::Provinces;
use super::features::{self, tag, Select};
use super::landmarks::clean_name;
use super::town_water::Water;
use super::water_drops::{self, Drop, Ledger};
use super::{corridor_mut, leg_id, leg_miles, pbf_paths, round, Grid, Only, Route, Run};
use crate::cli::{Args, Spec};
use crate::pyjson::{Object, Value};
use crate::util::Result;
use crate::world::osm::geo::{haversine_m, M_PER_MI};
use crate::world::osm::region::{canadian_states, LegRegions};

const USAGE: &str = "usage: osm-villages --pbf FILE [--pbf FILE ...] [--boundaries FILE] \
                     [--water FILE ...] [--stored] [--report FILE] [--only from:to;from:to] [--extract-date YYYY-MM-DD] [--snapshot NAME] [--write]";

pub const CATCHMENT_MI: f64 = 12.0;
pub const CITY_DEDUPE_MI: f64 = 4.0;
pub const CITY_NAME_DEDUPE_MI: f64 = 20.0;
pub const TOWN_ZONE_MPH: i64 = 45;
pub const ZONE_PAIR_WINDOW_MI: f64 = 1.5;
pub const ZONE_PAIR_LEAD_MI: f64 = 0.2;
pub const MAX_PER_LEG: usize = 30;
pub const ENTER_OFF_MI: f64 = 0.5;
const UNSPEAKABLE: &[char] = &['/', ':', ';', '|', '(', ')', '='];
const CELL_DEG: f64 = 0.25;
/// A place this close to the road's own country crossing is not judged by
/// side: the road is in both countries there.
pub const BORDER_KEEP_MI: f64 = 1.0;

/// A city's own neighbourhoods that OpenStreetMap maps as villages, as
/// `(place, city slug)`. On a leg to or from that city the name would sound
/// like one more town before the city itself. No distance separates these
/// from a real town beside a small city (Muscle Shoals by Florence, Pouce
/// Coupe by Dawson Creek), so they are named.
pub const CITY_NEIGHBOURHOODS: &[(&str, &str)] = &[
    ("Steele Creek", "fairbanks_ak_us"),
    ("Farmers Loop", "fairbanks_ak_us"),
];

/// `name` without a First Nations reserve's number ("Chapel Island 5",
/// "Okanagan 1", "Sahhaltkum 4"; a letter may follow, "6A"). A number after
/// "Lot" is the name itself, as in Prince Edward Island's "Belmont Lot 16".
pub fn reserve_number_dropped(name: &str) -> String {
    let Some((head, last)) = name.rsplit_once(' ') else {
        return name.to_string();
    };
    let digits = last.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let is_number = !digits.is_empty()
        && digits.chars().all(|c| c.is_ascii_digit())
        && last.len() - digits.len() <= 1;
    let lot = head
        .rsplit(' ')
        .next()
        .is_some_and(|w| matches!(w.to_lowercase().as_str(), "lot" | "no." | "no" | "number"));
    if is_number && !lot && head.chars().any(char::is_alphabetic) {
        head.trim_end().to_string()
    } else {
        name.to_string()
    }
}

/// Whether a place is a neighbourhood of either end city.
fn is_neighbourhood(leg: &Value, name: &str) -> bool {
    ["from", "to"].iter().any(|end| {
        let slug = leg.get(end).and_then(Value::as_str).unwrap_or("");
        CITY_NEIGHBOURHOODS
            .iter()
            .any(|(place, city)| *place == name && *city == slug)
    })
}

#[derive(Debug, Clone)]
pub struct Place {
    pub id: i64,
    pub name: String,
    pub rank: String,
    pub lat: f64,
    pub lon: f64,
}

fn norm(name: &str) -> String {
    name.to_lowercase()
        .replace(['.', '-', '\u{2013}'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn speakable(name: &str) -> bool {
    !name.contains(UNSPEAKABLE)
}

/// Miles where a posted limit of 45 or less steps down.
pub fn zone_starts(leg: &Value) -> Vec<f64> {
    let mut rows: Vec<(f64, Option<i64>)> = leg
        .get("corridor")
        .and_then(|c| c.get("speed_limits"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let at = s.get("at_mi").and_then(Value::as_f64)?;
            let mph = s.get("mph").and_then(Value::as_f64).map(|m| m as i64);
            Some((at, mph))
        })
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut starts = Vec::new();
    let mut previous: Option<i64> = None;
    for (at, mph) in rows {
        let Some(mph) = mph else { continue };
        if mph <= TOWN_ZONE_MPH && previous.is_none_or(|p| mph < p) {
            starts.push(at);
        }
        previous = Some(mph);
    }
    starts
}

/// The mile for a village whose name explains a nearby drop.
pub fn paired_mile(at_mi: f64, starts: &[f64]) -> Option<f64> {
    let start = starts
        .iter()
        .filter(|s| (-0.5..=ZONE_PAIR_WINDOW_MI).contains(&(*s - at_mi)))
        .min_by(|a, b| (*a - at_mi).abs().total_cmp(&(*b - at_mi).abs()))?;
    Some(round(start - ZONE_PAIR_LEAD_MI, 1).max(0.0))
}

pub fn spoken(name: &str, off_mi: f64) -> String {
    if off_mi <= ENTER_OFF_MI {
        format!("Entering {name}")
    } else {
        format!("Passing {name}")
    }
}

/// Dispatch cities: `(lat, lon, normalized spoken name)`.
pub fn city_anchors(world: &Object) -> Vec<(f64, f64, String)> {
    let Some(cities) = world.get("cities").and_then(Value::as_object) else {
        return Vec::new();
    };
    cities
        .iter()
        .filter_map(|(slug, c)| {
            let lat = c.get("lat").and_then(Value::as_f64)?;
            let lon = c.get("lon").and_then(Value::as_f64)?;
            let name = c.get("spoken_city").and_then(Value::as_str).unwrap_or(slug);
            Some((lat, lon, norm(name)))
        })
        .collect()
}

/// Names the leg already speaks: other landmarks, checkpoints, both ends.
fn taken_names(leg: &Value, world: &Object) -> HashSet<String> {
    let corridor = leg.get("corridor");
    let names = |key: &str| -> Vec<String> {
        corridor
            .and_then(|c| c.get(key))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|r| {
                key != "landmarks" || r.get("category").and_then(Value::as_str) != Some("village")
            })
            .filter_map(|r| r.get("name").and_then(Value::as_str).map(norm))
            .collect()
    };
    let mut taken: HashSet<String> = names("landmarks").into_iter().collect();
    taken.extend(names("checkpoints"));
    for end in ["from", "to"] {
        let slug = leg.get(end).and_then(Value::as_str).unwrap_or("");
        let city = world.get("cities").and_then(|c| c.get(slug));
        let name = city
            .and_then(|c| c.get("spoken_city"))
            .and_then(Value::as_str)
            .unwrap_or(slug);
        taken.insert(norm(name));
    }
    taken
}

/// Whether `place=city` nodes are named on this leg as well as towns and
/// villages. In the United States the cities between two dispatch cities
/// are spoken from the GNIS checkpoints; a Canadian leg has no such list,
/// so OpenStreetMap's cities (Chilliwack, Abbotsford) are its only source.
/// A leg that starts or ends in Canada takes them.
pub fn names_cities(leg: &Value, world: &Object) -> bool {
    crate::world::country::leg_touches(world, leg, "CA")
}

#[derive(Default)]
pub struct Counts {
    pub paired: usize,
    pub unspeakable: usize,
    pub across_border: usize,
    pub unjudged: usize,
    /// Places dropped as across water, in the order found.
    pub across_water: Vec<Drop>,
    /// Villages left out because the across-water ledger holds them.
    pub pinned: usize,
}

/// The places read from the extracts, their grid, and the dispatch cities.
pub struct Found {
    pub places: Vec<Place>,
    pub grid: Grid,
    pub anchors: Vec<(f64, f64, String)>,
}

/// The border check for one leg: the provinces, and the leg's stretches.
pub struct Sides<'a> {
    pub provinces: &'a Provinces,
    pub regions: LegRegions,
}

/// The leg's village records, in mile order.
pub fn bake_leg(
    leg: &Value,
    world: &Object,
    route: &Route,
    found: &Found,
    sides: Option<&Sides>,
    water: Option<&Water>,
    counts: &mut Counts,
) -> Vec<Object> {
    let Found {
        places,
        grid,
        anchors,
    } = found;
    let miles = leg_miles(leg);
    let taken = taken_names(leg, world);
    let cities_named = names_cities(leg, world);
    let reach = (CATCHMENT_MI / 69.0 / CELL_DEG).ceil() as i64 + 1;
    let mut best: BTreeMap<String, Object> = BTreeMap::new();
    for i in grid.along(&route.points, reach) {
        let place = &places[i as usize];
        if place.rank == "city" && !cities_named {
            continue;
        }
        let name = reserve_number_dropped(&clean_name(&place.name));
        if name.is_empty() || is_neighbourhood(leg, &name) {
            continue;
        }
        if !speakable(&name) {
            counts.unspeakable += 1;
            continue;
        }
        let key = norm(&name);
        if taken.contains(&key) {
            continue;
        }
        let (at_mi, off_mi, foot_lat, foot_lon) = route.project(place.lat, place.lon);
        if off_mi > CATCHMENT_MI {
            continue;
        }
        let is_city = anchors.iter().any(|(lat, lon, city)| {
            let limit = if *city == key {
                CITY_NAME_DEDUPE_MI
            } else {
                CITY_DEDUPE_MI
            };
            haversine_m(place.lat, place.lon, *lat, *lon) / M_PER_MI <= limit
        });
        if is_city {
            continue;
        }
        if let Some(sides) = sides {
            let at = at_mi.clamp(0.0, miles);
            let near_line = sides
                .regions
                .borders
                .iter()
                .any(|b| (b.mile() - at).abs() <= BORDER_KEEP_MI);
            match sides.provinces.in_canada(place.lat, place.lon) {
                None => counts.unjudged += 1,
                Some(canada) if canada != sides.regions.in_canada(at) && !near_line => {
                    counts.across_border += 1;
                    continue;
                }
                Some(_) => {}
            }
        }
        let off = round(off_mi, 2);
        if best
            .get(&key)
            .and_then(|r| r.get("off_mi"))
            .and_then(Value::as_f64)
            .is_some_and(|prev| prev <= off)
        {
            continue;
        }
        if let Some(span) =
            water.and_then(|w| w.separating((foot_lat, foot_lon), (place.lat, place.lon)))
        {
            counts.across_water.push(Drop {
                leg: leg_id(leg),
                name: name.clone(),
                node: place.id,
                kind: span.kind,
                water: span.name,
                span_mi: span.span_mi,
                crossing_mi: span.crossing_mi,
            });
            continue;
        }
        best.insert(
            key,
            crate::pyobj! {
                "name" => name.as_str(),
                "at_mi" => round(at_mi.clamp(0.0, miles), 1),
                "off_mi" => off,
                "category" => "village",
                "kind" => "point",
                "source" => format!(
                    "OpenStreetMap place={} node {}, projected onto the leg's checked-in route geometry",
                    place.rank, place.id
                ),
            },
        );
    }
    let off = |r: &Object| r.get("off_mi").and_then(Value::as_f64).unwrap_or(0.0);
    let at = |r: &Object| r.get("at_mi").and_then(Value::as_f64).unwrap_or(0.0);
    let mut records: Vec<Object> = best.into_values().collect();
    records.sort_by(|a, b| off(a).total_cmp(&off(b)));
    records.truncate(MAX_PER_LEG);
    let starts = zone_starts(leg);
    for r in &mut records {
        let (o, a) = (off(r), at(r));
        if o <= ENTER_OFF_MI {
            if let Some(adjusted) = paired_mile(a, &starts) {
                r.insert("at_mi", Value::Float(adjusted));
                let source = r.get("source").map(Value::py_str).unwrap_or_default();
                r.insert(
                    "source",
                    Value::Str(format!(
                        "{source}, placed ahead of the speed zone it explains"
                    )),
                );
                counts.paired += 1;
            }
        }
        let name = r.get("name").map(Value::py_str).unwrap_or_default();
        r.insert("spoken", Value::Str(spoken(&name, o)));
    }
    records.sort_by(|a, b| at(a).total_cmp(&at(b)));
    records
}

/// The places read from the extracts, by node id.
pub struct PlaceIndex<'a> {
    pub places: &'a [Place],
    pub by_id: HashMap<i64, usize>,
}

/// The node id in a village record's source note.
pub fn source_node(record: &Value) -> Option<i64> {
    let source = record.get("source").and_then(Value::as_str)?;
    let rest = source.split(" node ").nth(1)?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// One `--report` line: a place, how far it is from the road, and each
/// stretch of water on the straight line between them.
fn report_line(
    leg: &str,
    name: &str,
    kind: &str,
    node: Option<i64>,
    off_mi: f64,
    spans: &[super::town_water::Span],
) -> String {
    let spans: Vec<serde_json::Value> = spans
        .iter()
        .map(|s| {
            serde_json::json!({
                "kind": s.kind.word(),
                "name": s.name,
                "span_mi": round(s.span_mi, 3),
                "crossing_mi": s.crossing_mi.map(|d| round(d, 2)),
                "way_across": s.way_across,
                "separates": s.separates(),
            })
        })
        .collect();
    serde_json::json!({
        "leg": leg, "name": name, "kind": kind, "node": node,
        "off_mi": round(off_mi, 2), "spans": spans,
    })
    .to_string()
}

/// Prints each village a run dropped as across water.
fn print_drops(drops: &[Drop]) {
    for d in drops {
        println!(
            "  across water: {}: {} ({} {}, {:.2} mi of water)",
            d.leg,
            d.name,
            d.kind.word(),
            d.water,
            d.span_mi
        );
    }
}

/// Leaves out the leg's village records whose node the across-water ledger
/// holds, so a run without the water files keeps the towns it dropped.
/// Returns how many it left out.
fn leave_out_pinned(leg: &str, records: &mut Vec<Object>, ledger: &Ledger) -> usize {
    let before = records.len();
    records.retain(|r| {
        r.get("source")
            .and_then(Value::as_str)
            .and_then(|s| s.split(" node ").nth(1))
            .and_then(|rest| {
                let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
                digits.parse::<i64>().ok()
            })
            .is_none_or(|node| !ledger.holds(leg, node))
    });
    before - records.len()
}

/// `--stored`: judge the leg's stored village records against the water
/// and drop the ones across it, leaving every other record as it is. This
/// applies the water rule without re-reading the places, so a newer extract
/// changes nothing else. Returns how many village records are kept.
fn prune_stored(
    leg: &mut Value,
    route: &Route,
    places: &PlaceIndex,
    water: &Water,
    counts: &mut Counts,
    unresolved: &mut usize,
    report: &mut Option<Vec<String>>,
) -> Result<usize> {
    let id = leg_id(leg);
    if let Some(lines) = report.as_mut() {
        for cp in leg
            .get("corridor")
            .and_then(|c| c.get("checkpoints"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|c| c.get("type").and_then(Value::as_str) == Some("place"))
        {
            let (Some(lat), Some(lon)) = (
                cp.get("lat").and_then(Value::as_f64),
                cp.get("lon").and_then(Value::as_f64),
            ) else {
                continue;
            };
            let (_, off_mi, flat, flon) = route.project(lat, lon);
            let name = cp.get("name").map(Value::py_str).unwrap_or_default();
            lines.push(report_line(
                &id,
                &name,
                "checkpoint",
                None,
                off_mi,
                &water.spans((flat, flon), (lat, lon)),
            ));
        }
    }
    let corridor = corridor_mut(leg)?;
    let Some(rows) = corridor.get("landmarks").and_then(Value::as_array) else {
        return Ok(0);
    };
    let mut kept_rows = Vec::with_capacity(rows.len());
    let mut kept = 0;
    let mut dropped = false;
    for row in rows {
        if row.get("category").and_then(Value::as_str) != Some("village") {
            kept_rows.push(row.clone());
            continue;
        }
        let place = source_node(row)
            .and_then(|id| places.by_id.get(&id))
            .map(|&i| &places.places[i]);
        let Some(place) = place else {
            *unresolved += 1;
            kept += 1;
            kept_rows.push(row.clone());
            continue;
        };
        let (_, off_mi, foot_lat, foot_lon) = route.project(place.lat, place.lon);
        if let Some(lines) = report.as_mut() {
            let name = row.get("name").map(Value::py_str).unwrap_or_default();
            let spans = water.spans((foot_lat, foot_lon), (place.lat, place.lon));
            lines.push(report_line(
                &id,
                &name,
                "village",
                Some(place.id),
                off_mi,
                &spans,
            ));
        }
        if let Some(span) = water.separating((foot_lat, foot_lon), (place.lat, place.lon)) {
            let name = row.get("name").map(Value::py_str).unwrap_or_default();
            counts.across_water.push(Drop {
                leg: id.clone(),
                name,
                node: place.id,
                kind: span.kind,
                water: span.name,
                span_mi: span.span_mi,
                crossing_mi: span.crossing_mi,
            });
            dropped = true;
            continue;
        }
        kept += 1;
        kept_rows.push(row.clone());
    }
    if dropped {
        corridor.insert("landmarks", Value::Array(kept_rows));
    }
    Ok(kept)
}

/// Tags that mark a place nobody lives in any more: a ghost town, a site
/// kept for its history, or a town abandoned or flooded. Mappers often keep
/// the old `place=village` on such a node, so the rank alone lets them in.
const GONE_KEYS: &[&str] = &[
    "abandoned",
    "abandoned:place",
    "disused",
    "disused:place",
    "historic:place",
    "was:place",
    "demolished:place",
    "destroyed:place",
    "end_date",
];

/// `historic=*` values that mean the place itself is gone. Not `district`:
/// a living New England village is often a historic district too.
const GONE_HISTORIC: &[&str] = &[
    "ghost_town",
    "abandoned",
    "deserted_village",
    "ruins",
    "archaeological_site",
    "settlement",
];

/// Whether a place node's tags say it is gone.
pub fn is_gone(t: &[(&str, &str)]) -> bool {
    let has = |k: &str| t.iter().find(|(tk, _)| *tk == k).map(|(_, v)| *v);
    let no = |v: &str| matches!(v, "no" | "0");
    GONE_KEYS.iter().any(|k| has(k).is_some_and(|v| !no(v)))
        || has("historic").is_some_and(|v| GONE_HISTORIC.contains(&v))
        || has("population").is_some_and(|v| v.trim() == "0")
        || has("name").is_some_and(|n| n.to_lowercase().contains("(historical)"))
}

pub fn read_places(pbfs: &[std::path::PathBuf]) -> Result<Vec<Place>> {
    let keep = |t: &[(&str, &str)]| {
        let has = |k: &str| t.iter().find(|(tk, _)| *tk == k).map(|(_, v)| *v);
        matches!(has("place"), Some("town" | "village" | "city"))
            && has("name").is_some_and(|n| !n.trim().is_empty())
            && !is_gone(t)
    };
    let found = features::read(
        pbfs,
        &Select {
            node: Some(&keep),
            way: None,
            relation: None,
        },
    )?;
    Ok(found
        .nodes
        .into_iter()
        .map(|n| Place {
            id: n.id,
            name: crate::world::spoken_name::spoken_name(
                tag(&n.tags, "name").unwrap_or(""),
                tag(&n.tags, "name:en"),
            ),
            rank: tag(&n.tags, "place").unwrap_or("").to_string(),
            lat: n.lat,
            lon: n.lon,
        })
        .collect())
}

pub fn main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &[
                "pbf",
                "boundaries",
                "water",
                "report",
                "only",
                "extract-date",
                "snapshot",
            ],
            flags: &["write", "stored"],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    let pbfs = pbf_paths(&args, USAGE)?;
    let _ = super::extract_date(&args, &pbfs)?;
    let only = Only::parse(&args);
    let mut run = Run::load()?;
    let places = read_places(&pbfs)?;
    println!("{} named towns and villages in the extracts", places.len());
    let mut grid = Grid::new(CELL_DEG);
    for (i, p) in places.iter().enumerate() {
        grid.insert_point(p.lat, p.lon, i as u32);
    }
    let found = Found {
        places,
        grid,
        anchors: city_anchors(&run.world),
    };
    let world = run.world.clone();
    let canadian = canadian_states(&world);
    let provinces = match args.value("boundaries") {
        Some(path) => {
            let p = Provinces::read(&std::path::PathBuf::from(path), &canadian)?;
            println!(
                "Border check from {} provinces; left out (their boundary does not close in \
                 the extract): {}",
                p.read.len(),
                if p.left_out.is_empty() {
                    "none".to_string()
                } else {
                    p.left_out.join(", ")
                }
            );
            Some(p)
        }
        None => {
            println!(
                "WARNING: no --boundaries file, so places across the Canada–United States \
                 border from the road are not dropped."
            );
            None
        }
    };
    let water_paths: Vec<std::path::PathBuf> = args
        .all("water")
        .iter()
        .map(std::path::PathBuf::from)
        .collect();
    let water = if water_paths.is_empty() {
        println!(
            "WARNING: no --water file, so places across wide water from the road are not dropped."
        );
        None
    } else {
        let w = Water::read(&water_paths)?;
        println!(
            "Water check from {} bodies of water ({} edges) and {} road bridges and tunnels over them",
            w.bodies.len(),
            w.edge_count(),
            w.crossing_count()
        );
        Some(w)
    };
    let by_id: HashMap<i64, usize> = found
        .places
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id, i))
        .collect();
    let by_id = PlaceIndex {
        places: &found.places,
        by_id,
    };
    let mut unresolved = 0usize;
    let mut report: Option<Vec<String>> = args.value("report").map(|_| Vec::new());
    let archive = std::mem::take(&mut run.archive);
    let mut counts = Counts::default();
    let ledger_path = water_drops::path();
    let ledger = Ledger::read(&ledger_path)?;
    let mut ran: HashSet<String> = HashSet::new();
    let (mut changed, mut same, mut total, mut no_archive) = (0, 0, 0, 0);
    for leg in run.legs_mut()?.iter_mut() {
        let id = leg_id(leg);
        if !only.wants(&id) {
            continue;
        }
        let Some(line) = archive.get(&id) else {
            no_archive += 1;
            continue;
        };
        let route = Route::new(line, leg_miles(leg));
        if args.flag("stored") {
            let Some(water) = water.as_ref() else {
                return Err(format!("--stored needs --water\n{USAGE}"));
            };
            ran.insert(id.clone());
            let before = counts.across_water.len();
            let kept = prune_stored(
                leg,
                &route,
                &by_id,
                water,
                &mut counts,
                &mut unresolved,
                &mut report,
            )?;
            print_drops(&counts.across_water[before..]);
            total += kept;
            if counts.across_water.len() > before {
                changed += 1;
            } else {
                same += 1;
            }
            continue;
        }
        let sides = provinces.as_ref().map(|provinces| Sides {
            provinces,
            regions: LegRegions::of(leg, line, &canadian),
        });
        let before = counts.across_water.len();
        let records = bake_leg(
            leg,
            &world,
            &route,
            &found,
            sides.as_ref(),
            water.as_ref(),
            &mut counts,
        );
        print_drops(&counts.across_water[before..]);
        let mut records = records;
        if water.is_none() {
            counts.pinned += leave_out_pinned(&id, &mut records, &ledger);
        }
        ran.insert(id.clone());
        total += records.len();
        if only.is_some() {
            let list: Vec<String> = records
                .iter()
                .map(|r| {
                    format!(
                        "{} ({})",
                        r.get("spoken").map(Value::py_str).unwrap_or_default(),
                        r.get("at_mi").map(Value::py_str).unwrap_or_default()
                    )
                })
                .collect();
            println!("  {id}: {}", list.join("; "));
        }
        let corridor = corridor_mut(leg)?;
        let mut rows: Vec<Value> = corridor
            .get("landmarks")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|lm| lm.get("category").and_then(Value::as_str) != Some("village"))
            .cloned()
            .collect();
        rows.extend(records.into_iter().map(Value::Object));
        let at = |v: &Value| v.get("at_mi").and_then(Value::as_f64).unwrap_or(0.0);
        rows.sort_by(|a, b| at(a).total_cmp(&at(b)));
        let rows = Value::Array(rows);
        if corridor.get("landmarks") == Some(&rows) {
            same += 1;
        } else {
            changed += 1;
            corridor.insert("landmarks", rows);
        }
    }
    run.archive = archive;
    if let (Some(path), Some(lines)) = (args.value("report"), report.as_ref()) {
        std::fs::write(path, lines.join("\n") + "\n").map_err(|e| format!("{path}: {e}"))?;
        println!("Wrote {} places to the report {path}", lines.len());
    }
    if water.is_some() {
        if args.flag("write") {
            let planet = args.value("extract-date").unwrap_or("unknown");
            let text = ledger.rewritten(&ran, &counts.across_water, planet);
            std::fs::write(&ledger_path, text)
                .map_err(|e| format!("{}: {e}", ledger_path.display()))?;
            println!(
                "Wrote the across-water ledger {} ({} records from this run).",
                ledger_path.display(),
                counts.across_water.len()
            );
        }
    } else if !ledger.is_empty() {
        println!(
            "{} villages left out as across water by the ledger ({} records); run with \
             --water to judge new ones.",
            counts.pinned,
            ledger.len()
        );
    }
    if args.flag("stored") {
        println!(
            "Judged the stored village records only; {unresolved} records whose node is not \
             in the extracts were kept."
        );
    }
    println!(
        "{total} villages; {} placed ahead of a speed zone, {} names refused as unspeakable, \
         {} across the border from the road dropped, {} not judged by side, \
         {} across water from the road dropped; \
         {changed} legs changed, {same} the same, {no_archive} with no archived road kept.",
        counts.paired,
        counts.unspeakable,
        counts.across_border,
        counts.unjudged,
        counts.across_water.len()
    );
    run.finish(args.flag("write"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reread_without_water_does_not_bring_a_ledger_town_back() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("villages_across_water.jsonl");
        let hope = Drop {
            leg: "anchorage_ak_us:seward_ak_us".into(),
            name: "Hope".into(),
            node: 150936432,
            kind: super::super::town_water::Kind::Bay,
            water: "Turnagain Arm".into(),
            span_mi: 4.43,
            crossing_mi: Some(5.16),
        };
        let text = Ledger::default().rewritten(
            &HashSet::from([hope.leg.clone()]),
            std::slice::from_ref(&hope),
            "2026-11-16",
        );
        std::fs::write(&file, text).unwrap();
        let ledger = Ledger::read(&file).unwrap();
        let record = |name: &str, node: i64| -> Object {
            crate::pyobj! {
                "name" => name,
                "category" => "village",
                "source" => format!("OpenStreetMap place=village node {node}, projected"),
            }
        };
        let mut records = vec![record("Hope", 150936432), record("Girdwood", 150940000)];
        let left_out = leave_out_pinned(&hope.leg, &mut records, &ledger);
        assert_eq!(left_out, 1);
        let names: Vec<_> = records
            .iter()
            .map(|r| r.get("name").map(Value::py_str))
            .collect();
        assert_eq!(names, [Some("Girdwood".to_string())]);
        // The same town on another leg is not the ledger's to drop.
        let mut other = vec![record("Hope", 150936432)];
        assert_eq!(
            leave_out_pinned("seward_ak_us:soldotna_ak_us", &mut other, &ledger),
            0
        );
    }

    #[test]
    fn cities_are_named_on_canadian_legs_only() {
        let world = crate::pyjson::loads(
            r#"{"cities": {"surrey_bc_ca": {"country": "CA"}, "hope_bc_ca": {"country": "CA"},
                "blaine_wa_us": {"country": "US"}, "seattle_wa_us": {"country": "US"}}}"#,
        )
        .unwrap();
        let world = world.as_object().unwrap();
        let leg = |a: &str, b: &str| {
            crate::pyjson::loads(&format!(r#"{{"from": "{a}", "to": "{b}"}}"#)).unwrap()
        };
        assert!(names_cities(&leg("surrey_bc_ca", "hope_bc_ca"), world));
        assert!(names_cities(&leg("blaine_wa_us", "surrey_bc_ca"), world));
        assert!(!names_cities(&leg("seattle_wa_us", "blaine_wa_us"), world));
    }

    #[test]
    fn a_village_moves_ahead_of_the_drop_it_explains() {
        assert_eq!(paired_mile(10.0, &[10.6, 30.0]), Some(10.4));
        assert_eq!(paired_mile(10.0, &[12.0]), None);
        assert_eq!(paired_mile(0.1, &[0.2]), Some(0.0));
    }

    #[test]
    fn only_steps_down_into_a_town_zone_count() {
        let leg = crate::pyjson::loads(
            r#"{"corridor": {"speed_limits": [
                {"at_mi": 0.0, "mph": 65}, {"at_mi": 5.0, "mph": 45},
                {"at_mi": 6.0, "mph": 35}, {"at_mi": 7.0, "mph": 45},
                {"at_mi": 9.0, "mph": null}, {"at_mi": 12.0, "mph": 40}]}}"#,
        )
        .unwrap();
        assert_eq!(zone_starts(&leg), vec![5.0, 6.0, 12.0]);
    }

    #[test]
    fn ghost_towns_are_not_read_as_places() {
        let live = [
            ("place", "village"),
            ("name", "Savage"),
            ("population", "269"),
        ];
        assert!(!is_gone(&live));
        assert!(!is_gone(&[
            ("place", "town"),
            ("name", "Pine"),
            ("disused", "no")
        ]));
        assert!(!is_gone(&[
            ("place", "village"),
            ("name", "Bean Hill"),
            ("historic", "district")
        ]));
        for gone in [
            ("historic", "ghost_town"),
            ("abandoned", "yes"),
            ("abandoned:place", "village"),
            ("end_date", "1958"),
            ("population", "0"),
        ] {
            assert!(
                is_gone(&[("place", "village"), ("name", "Bodie"), gone]),
                "{gone:?}"
            );
        }
        assert!(is_gone(&[
            ("place", "village"),
            ("name", "Ore'q (historical)")
        ]));
    }

    #[test]
    fn a_reserve_number_is_dropped_and_a_lot_number_kept() {
        assert_eq!(reserve_number_dropped("Chapel Island 5"), "Chapel Island");
        assert_eq!(reserve_number_dropped("Okanagan 1"), "Okanagan");
        assert_eq!(reserve_number_dropped("Stoney 142B"), "Stoney");
        assert_eq!(reserve_number_dropped("Belmont Lot 16"), "Belmont Lot 16");
        assert_eq!(reserve_number_dropped("Lot 16"), "Lot 16");
        assert_eq!(reserve_number_dropped("Sahhaltkum"), "Sahhaltkum");
        assert_eq!(reserve_number_dropped("100 Mile House"), "100 Mile House");
    }

    #[test]
    fn slashed_names_are_not_spoken() {
        assert!(!speakable("Camp Verde / Matthi:wa"));
        assert!(speakable("Pine"));
        assert_eq!(spoken("Pine", 0.2), "Entering Pine");
        assert_eq!(spoken("Pine", 3.0), "Passing Pine");
    }
}
