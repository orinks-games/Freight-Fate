//! `census-counties`: write the county each stretch of every leg runs
//! through, for the location key that names it.
//!
//! ```text
//! cargo tools census-counties --shp tl_2021_us_county.shp            # dry run
//! cargo tools census-counties --shp tl_2021_us_county.shp --write    # write it
//! cargo tools census-counties --shp ... --only a:b;c:d --write    # just these legs
//! ```
//!
//! Input: the Census Bureau's TIGER/Line county file (`--shp`, with its
//! `.dbf` beside it), from
//! `https://www2.census.gov/geo/tiger/TIGER2021/COUNTY/tl_2021_us_county.zip`.
//! The 2021 vintage is the last with Connecticut's eight counties; from 2022
//! the Census files carry its planning regions instead, which no sign or
//! driver uses. TIGER/Line rather than the generalized cartographic files,
//! so a road that runs along a county line is placed against the surveyed
//! line, and county water area counts as the county (a bridge over a bay
//! stays in its county).
//!
//! Each leg's archived route (`world_data/us/geometry/`) is sampled every
//! tenth of a mile on the leg's own mileage scale; each change of county
//! between two samples is placed by bisection and rounded to a tenth.
//! A sample in no county (open water off the coast, or outside the country)
//! keeps the county before it. Output, with `--write`: `corridor.counties`
//! on each leg in `world_source/`, then `index-world`. Re-bake
//! `world.ffdata` afterwards.

pub mod quebec;
pub mod shp;
pub mod statcan;
pub mod subdivisions;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use rayon::prelude::*;

use super::osm::geo::{self, LegLine};
use super::{load_world, save_world, source_root};
use crate::cli::{Args, Spec};
use crate::pyjson::{Object, Value};
use crate::util::Result;
use shp::Polygon;

const USAGE: &str = "usage: census-counties [--shp tl_2021_us_county.shp] \
                     [--geojson statcan-cd-2021.geojson] [--csd statcan-csd-2021.geojson] \
                     [--qc-mrc qc-mrc.geojson --qc-munic qc-munic.geojson] [--country CA] \
                     [--only from:to;from:to] [--write]";

/// The sampling step along a leg, in leg miles: the precision `at_mi` is
/// stored at everywhere else in the corridor.
const STEP_MI: f64 = 0.1;

/// The grid the county lookup is bucketed on, in degrees.
const CELL_DEG: f64 = 0.25;

const SOURCE: &str = "Derived: the archived route geometry sampled every 0.1 mi against the \
                      U.S. Census Bureau TIGER/Line 2021 county boundaries (public domain); \
                      a county line is placed by bisection between samples.";

const SOURCE_CD: &str = "Read: Statistics Canada 2021 Census census divisions (Open Government \
                         Licence - Canada), the copy Esri Canada republishes as Canadian Census \
                         Division (CD) Boundaries - 2021, read 2026-12-09; British Columbia's \
                         names as the Province's ABMS Regional Districts layer gives them, read \
                         2026-12-22. The line is placed where the archived route geometry, \
                         sampled every 0.1 mi, crosses the boundary (bisection between samples). \
                         A division no sign names is kept with spoken false.";

const SOURCE_CSD: &str = "Read: Statistics Canada 2021 Census census subdivisions (Open \
                          Government Licence - Canada), the copy Esri Canada republishes as \
                          Canadian Census Subdivision (CSD) Boundaries - 2021, read 2026-12-22; \
                          Ontario's single-tier names from the Ministry of Municipal Affairs and \
                          Housing's List of Ontario municipalities, read 2026-12-22. The line is \
                          placed where the archived route geometry, sampled every 0.1 mi, \
                          crosses the boundary (bisection between samples). A reserve \
                          or unorganized area is kept with spoken false.";

const SOURCE_QC: &str = "Read: Quebec's Découpages administratifs 1:100 000 (Ministère des \
                         Ressources naturelles et des Forêts, CC BY 4.0, mrc_s and munic_s dated \
                         2026-12-15), read 2026-12-22. The line is placed where the archived \
                         route geometry, sampled every 0.1 mi, crosses the boundary (bisection \
                         between samples). An Indigenous territory, or a municipality other \
                         than a city inside an equivalent territory, is kept with spoken false.";

/// One county or census division: its spoken name (None for a division no
/// sign names), the region it lies in, and its outline.
struct County {
    /// The name as the boundary file records it.
    record: String,
    name: Option<String>,
    region: &'static str,
    source: &'static str,
    shape: Polygon,
}

/// The name a driver says: "Lake County", "Orleans Parish", and "Richmond
/// City" for an independent city, the way Virginia, Baltimore and St. Louis
/// say it. Census writes those "Richmond city". No article, so the line
/// reads "In Richmond City." the way Alt+1 reads "In District of Columbia."
pub fn spoken_county(name: &str, name_lsad: &str, lsad: &str) -> String {
    if lsad == "25" {
        if let Some(stem) = name_lsad.strip_suffix(" city") {
            return format!("{stem} City");
        }
    }
    if name_lsad.is_empty() {
        name.to_string()
    } else {
        name_lsad.to_string()
    }
}

struct Lookup {
    counties: Vec<County>,
    cells: HashMap<(i32, i32), Vec<usize>>,
}

fn cell_of(lon: f64, lat: f64) -> (i32, i32) {
    (
        (lon / CELL_DEG).floor() as i32,
        (lat / CELL_DEG).floor() as i32,
    )
}

impl Lookup {
    fn new(counties: Vec<County>) -> Self {
        let mut cells: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (i, county) in counties.iter().enumerate() {
            let (x0, y0, x1, y1) = county.shape.bbox;
            if county.shape.rings.is_empty() {
                continue;
            }
            let (cx0, cy0) = cell_of(x0, y0);
            let (cx1, cy1) = cell_of(x1, y1);
            for cx in cx0..=cx1 {
                for cy in cy0..=cy1 {
                    cells.entry((cx, cy)).or_default().push(i);
                }
            }
        }
        Self { counties, cells }
    }

    fn at(&self, lat: f64, lon: f64) -> Option<usize> {
        self.cells
            .get(&cell_of(lon, lat))?
            .iter()
            .copied()
            .find(|&i| self.counties[i].shape.contains(lon, lat))
    }
}

/// A leg's archived road on its own mileage scale.
struct Walker<'a> {
    line: &'a LegLine,
    miles: Vec<f64>,
}

impl<'a> Walker<'a> {
    fn new(line: &'a LegLine, leg_miles: f64) -> Self {
        let raw_mi = line.length_m() / geo::M_PER_MI;
        let scale = if leg_miles > 0.0 && raw_mi > 0.0 {
            leg_miles / raw_mi
        } else {
            1.0
        };
        let miles = line
            .cum_m
            .iter()
            .map(|m| m / geo::M_PER_MI * scale)
            .collect();
        Self { line, miles }
    }

    fn point(&self, mile: f64) -> (f64, f64) {
        let n = self.line.points.len();
        let i = self.miles.partition_point(|m| *m < mile).clamp(1, n - 1);
        let (m0, m1) = (self.miles[i - 1], self.miles[i]);
        let t = if m1 <= m0 {
            0.0
        } else {
            ((mile - m0) / (m1 - m0)).clamp(0.0, 1.0)
        };
        let (a, b) = (self.line.points[i - 1], self.line.points[i]);
        (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1))
    }
}

/// What a run saw in one region, for the report.
#[derive(Default)]
struct RegionTally {
    miles: f64,
    /// Miles under a run that is spoken, and under one kept silent.
    spoken_mi: f64,
    unspoken_mi: f64,
    /// Miles on legs with no archived road to read, by the leg's own
    /// state and province miles.
    missing_mi: f64,
    /// Miles of samples that fell in no outline and kept the run before
    /// them: an assumed fill, not a reading.
    carried_mi: f64,
    spoken_lines: usize,
    silent_lines: usize,
    samples: Vec<String>,
}

/// `(at_mi, county index)` runs along one leg, with the samples taken, how
/// many of them fell in no county, and the county each such sample carried
/// on (none before the first run).
type LegRuns = (Vec<(f64, usize)>, usize, usize, Vec<usize>);

/// The county runs along one leg; empty when no sample lands in any county.
fn leg_runs(line: &LegLine, leg_miles: f64, lookup: &Lookup) -> LegRuns {
    let walk = Walker::new(line, leg_miles);
    let county_at = |mile: f64| {
        let (lat, lon) = walk.point(mile);
        lookup.at(lat, lon)
    };
    let steps = (leg_miles / STEP_MI).ceil().max(1.0) as usize;
    let mut runs: Vec<(f64, usize)> = Vec::new();
    let (mut samples, mut missed) = (0, 0);
    let mut carried = Vec::new();
    let mut last: Option<(f64, usize)> = None;
    for k in 0..=steps {
        let mile = (k as f64 * STEP_MI).min(leg_miles);
        samples += 1;
        let Some(here) = county_at(mile) else {
            missed += 1;
            if let Some((_, before)) = last {
                carried.push(before);
            }
            continue;
        };
        match last {
            None => runs.push((0.0, here)),
            Some((_, before)) if before == here => {}
            Some((from, before)) => {
                // The line lies between the two samples: halve the gap
                // until it is under a hundredth of a mile.
                let (mut lo, mut hi) = (from, mile);
                while hi - lo > 0.01 {
                    let mid = (lo + hi) / 2.0;
                    if county_at(mid) == Some(before) {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                let at = ff_core::pyfmt::round_py_n(hi, 1).clamp(0.0, leg_miles);
                // Two lines inside one tenth: the later county wins the slot.
                if runs.last().is_some_and(|r| r.0 >= at) {
                    runs.pop();
                }
                if runs.last().map(|r| r.1) != Some(here) {
                    runs.push((at, here));
                }
            }
        }
        last = Some((mile, here));
    }
    (runs, samples, missed, carried)
}

fn leg_id(leg: &Value) -> String {
    let end = |k| leg.get(k).map(Value::py_str).unwrap_or_default();
    format!("{}:{}", end("from"), end("to"))
}

/// The Census Bureau's TIGER/Line counties, named the way drivers say them.
fn read_tiger(shp_path: &std::path::Path) -> Result<Vec<County>> {
    let dbf_path = shp_path.with_extension("dbf");
    let shapes = shp::read_polygons(shp_path)?;
    let table = shp::read_table(&dbf_path)?;
    if shapes.len() != table.len() {
        return Err(format!(
            "{} has {} shapes but {} has {} rows",
            shp_path.display(),
            shapes.len(),
            dbf_path.display(),
            table.len()
        ));
    }
    let column = |row: &[(String, String)], key: &str| {
        row.iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    let counties: Vec<County> = shapes
        .into_iter()
        .zip(&table)
        .map(|(shape, row)| {
            let name = spoken_county(
                &column(row, "NAME"),
                &column(row, "NAMELSAD"),
                &column(row, "LSAD"),
            );
            County {
                record: name.clone(),
                name: Some(name),
                region: "United States",
                source: SOURCE,
                shape,
            }
        })
        .collect();
    println!(
        "{} counties read from {}",
        counties.len(),
        shp_path.display()
    );
    Ok(counties)
}

pub fn main(argv: &[String]) -> Result<i32> {
    let args = Args::parse(
        argv,
        &Spec {
            values: &[
                "shp", "geojson", "csd", "qc-mrc", "qc-munic", "only", "country",
            ],
            flags: &["write"],
        },
    )
    .map_err(|e| format!("{e}\n{USAGE}"))?;
    if args.value("shp").is_none() && args.value("geojson").is_none() {
        return Err(format!("--shp or --geojson is required\n{USAGE}"));
    }
    // Lookup order is priority: a point takes the first outline that holds
    // it. Areas that stand for themselves inside a larger one come first
    // (Ontario's separated cities inside their county, Quebec's cities and
    // Indigenous territories inside an MRC's outline), then the provincial
    // levels, then the census divisions for the rest of Canada.
    let as_county = |source: &'static str| {
        move |d: statcan::Division| County {
            record: d.record,
            name: d.spoken,
            region: d.province,
            source: d.source.unwrap_or(source),
            shape: d.shape,
        }
    };
    let mut first: Vec<County> = Vec::new();
    let mut then: Vec<County> = Vec::new();
    // Provinces whose census divisions another file replaces.
    let mut replaced: Vec<&str> = Vec::new();
    if let (Some(mrc), Some(munic)) = (args.value("qc-mrc"), args.value("qc-munic")) {
        let areas = quebec::read(&PathBuf::from(mrc), &PathBuf::from(munic))?;
        println!("{} Quebec areas read from {mrc} and {munic}", areas.len());
        let (own, mrcs): (Vec<_>, Vec<_>) = areas
            .into_iter()
            .partition(|d| !d.record.ends_with("(MRC)"));
        first.extend(own.into_iter().map(as_county(SOURCE_QC)));
        then.extend(mrcs.into_iter().map(as_county(SOURCE_QC)));
        replaced.push("Quebec");
    }
    if let Some(path) = args.value("csd") {
        let areas = subdivisions::read(&PathBuf::from(path))?;
        println!("{} census subdivisions read from {path}", areas.len());
        let (ontario, prairies): (Vec<_>, Vec<_>) =
            areas.into_iter().partition(|d| d.province == "Ontario");
        first.extend(ontario.into_iter().map(as_county(SOURCE_CSD)));
        then.extend(prairies.into_iter().map(as_county(SOURCE_CSD)));
        replaced.extend(["Alberta", "Saskatchewan", "Manitoba"]);
    }
    if let Some(path) = args.value("geojson") {
        let divisions = statcan::read(&PathBuf::from(path))?;
        println!("{} census divisions read from {path}", divisions.len());
        then.extend(
            divisions
                .into_iter()
                .filter(|d| !replaced.contains(&d.province))
                .map(as_county(SOURCE_CD)),
        );
    }
    let mut counties = first;
    counties.append(&mut then);
    if let Some(shp) = args.value("shp") {
        counties.extend(read_tiger(&PathBuf::from(shp))?);
    }
    let lookup = Lookup::new(counties);

    let source = source_root();
    let mut world = load_world(&source)?;
    let world_cities = {
        let mut o = Object::new();
        o.insert(
            "cities",
            world.get("cities").cloned().unwrap_or(Value::Null),
        );
        o
    };
    let lines = crate::world::country::load_archives()?;
    let legs = world
        .get_mut("legs")
        .and_then(Value::as_array_mut)
        .ok_or("world_source has no legs")?;
    // `--only` keeps a run to the legs being built, so a regional build
    // does not also rewrite legs it never touched (Canadian crossings whose
    // US side was built without counties, 2026-11-22).
    let only: Option<HashSet<String>> = args.value("only").map(|o| {
        o.split(';')
            .filter(|p| p.contains(':'))
            .map(str::to_string)
            .collect()
    });
    // `--country CA` keeps a run to the legs that start or end there.
    let country = args.value("country").map(str::to_string);
    let wanted: Vec<bool> = legs
        .iter()
        .map(|leg| {
            only.as_ref().is_none_or(|o| o.contains(&leg_id(leg)))
                && country
                    .as_ref()
                    .is_none_or(|c| crate::world::country::leg_touches(&world_cities, leg, c))
        })
        .collect();
    let computed: Vec<Option<LegRuns>> = legs
        .par_iter()
        .zip(&wanted)
        .map(|(leg, wanted)| {
            if !wanted {
                return None;
            }
            let line = lines.get(&leg_id(leg))?;
            let miles = leg.get("miles").and_then(Value::as_f64)?;
            Some(leg_runs(line, miles, &lookup))
        })
        .collect();
    let (mut changed, mut same, mut no_archive, mut no_county) = (0, 0, 0, 0);
    let (mut samples, mut missed, mut runs_total) = (0usize, 0usize, 0usize);
    let mut tally: BTreeMap<String, RegionTally> = BTreeMap::new();
    for ((leg, result), wanted) in legs.iter_mut().zip(computed).zip(wanted) {
        if !wanted {
            continue;
        }
        let had_archive = result.is_some();
        let runs = match result {
            Some((runs, leg_samples, leg_missed, carried)) => {
                samples += leg_samples;
                missed += leg_missed;
                for i in carried {
                    let region = lookup.counties[i].region.to_string();
                    tally.entry(region).or_default().carried_mi += STEP_MI;
                }
                runs
            }
            None => {
                no_archive += 1;
                Vec::new()
            }
        };
        if runs.is_empty() {
            // Nothing to place a line on: the leg's miles count as missing
            // in the state or province each one lies in.
            for row in leg
                .get("corridor")
                .and_then(|c| c.get("state_miles"))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let state = row.get("state").map(Value::py_str).unwrap_or_default();
                let region = if ff_core::data::world_parsing::is_province(&state) {
                    state
                } else {
                    "United States".to_string()
                };
                let t = tally.entry(region).or_default();
                let mi = row.get("miles").and_then(Value::as_f64).unwrap_or(0.0);
                t.miles += mi;
                t.missing_mi += mi;
            }
            if had_archive {
                no_county += 1;
            }
            continue;
        }
        runs_total += runs.len();
        let leg_mi = leg.get("miles").and_then(Value::as_f64).unwrap_or(0.0);
        for (k, (at, i)) in runs.iter().enumerate() {
            let county = &lookup.counties[*i];
            let end = runs.get(k + 1).map_or(leg_mi, |r| r.0);
            let t = tally.entry(county.region.to_string()).or_default();
            t.miles += end - at;
            if county.name.is_some() {
                t.spoken_mi += end - at;
            } else {
                t.unspoken_mi += end - at;
            }
            if k > 0 {
                if county.name.is_some() {
                    t.spoken_lines += 1;
                } else {
                    t.silent_lines += 1;
                }
            }
            if let Some(name) = &county.name {
                if t.samples.len() < 5 && !t.samples.contains(name) {
                    t.samples.push(name.clone());
                }
            }
        }
        let rows: Vec<Value> = runs
            .iter()
            .map(|(at, i)| {
                let county = &lookup.counties[*i];
                let mut row = Object::new();
                row.insert("at_mi", Value::Float(*at));
                row.insert(
                    "name",
                    Value::Str(county.name.clone().unwrap_or_else(|| county.record.clone())),
                );
                if county.name.is_none() {
                    row.insert("spoken", Value::Bool(false));
                }
                // A Canadian run names its province, so the game can refuse
                // it on ground across a provincial line or the border.
                if county.region != "United States" {
                    row.insert("province", Value::Str(county.region.to_string()));
                }
                row.insert("source", Value::Str(county.source.to_string()));
                Value::Object(row)
            })
            .collect();
        let rows = Value::Array(rows);
        let id = leg_id(leg);
        let corridor = leg
            .as_object_mut()
            .ok_or_else(|| format!("{id} is not an object"))?
            .get_mut("corridor")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| format!("{id} has no corridor"))?;
        if corridor.get("counties") == Some(&rows) {
            same += 1;
        } else {
            changed += 1;
            corridor.insert("counties", rows);
        }
    }
    println!(
        "{changed} legs changed, {same} the same, {no_archive} with no archived road and \
         {no_county} with no county kept as they were; {runs_total} county runs."
    );
    println!(
        "{missed} of {samples} samples ({:.2}%) fell in no county and kept the county before them.",
        if samples == 0 {
            0.0
        } else {
            100.0 * missed as f64 / samples as f64
        }
    );
    println!("Lines crossed and miles by region (legs counted in both directions):");
    let mut provinces = Object::new();
    for (region, t) in &tally {
        let per_100 = if t.miles > 0.0 {
            100.0 * t.spoken_lines as f64 / t.miles
        } else {
            0.0
        };
        let share = |mi: f64| if t.miles > 0.0 { mi / t.miles } else { 0.0 };
        let loud = if share(t.spoken_mi) < 0.5 && region != "United States" {
            "  MOSTLY UNSPOKEN"
        } else {
            ""
        };
        println!(
            "  {region}: {:.0} mi, {:.0}% spoken, {:.0}% unspoken, {:.0}% missing{loud}; {} named \
             lines ({per_100:.2} per 100 mi), {} into unnamed areas; e.g. {}",
            t.miles,
            100.0 * share(t.spoken_mi),
            100.0 * share(t.unspoken_mi),
            100.0 * share(t.missing_mi),
            t.spoken_lines,
            t.silent_lines,
            t.samples.join(", ")
        );
        if region != "United States" {
            provinces.insert(
                region.clone(),
                Value::Object(crate::pyobj! {
                    "miles" => crate::world::layers::round(t.miles, 1),
                    "spoken_share" => crate::world::layers::round(share(t.spoken_mi), 3),
                    "unspoken_share" => crate::world::layers::round(share(t.unspoken_mi), 3),
                    "missing_share" => crate::world::layers::round(share(t.missing_mi), 3),
                    "carried_share" => crate::world::layers::round(share(t.carried_mi), 4),
                }),
            );
        }
    }
    // The layer's meta row, rewritten by a whole-Canada run only.
    if country.as_deref() == Some("CA") && only.is_none() && !provinces.is_empty() {
        world.insert(
            "ca_regions_bake",
            Value::Object(crate::pyobj! {
                "kind" => "read: the local area each Canadian mile lies in, from the \
                           boundary files named in each run's source",
                "provinces" => Value::Object(provinces),
                "carried" => Value::Object(crate::pyobj! {
                    "kind" => "assumed: a sample every 0.1 mi that falls in no outline (open \
                               water, the line itself, a gap between two files) keeps the run \
                               before it; carried_share is that fill's share of each \
                               province's miles, and samples_share its share of all samples",
                    "samples_share" => crate::world::layers::round(
                        if samples == 0 { 0.0 } else { missed as f64 / samples as f64 },
                        4,
                    ),
                }),
                "accessed" => "2026-12-23",
            }),
        );
    }
    if !args.flag("write") {
        println!("(dry run; pass --write to update the map data)");
        return Ok(0);
    }
    save_world(&world, &source)?;
    super::index::main(&[])?;
    println!("Wrote the world source and world_data/. Re-bake world.ffdata next.");
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counties_are_named_the_way_drivers_say_them() {
        assert_eq!(spoken_county("Lake", "Lake County", "06"), "Lake County");
        assert_eq!(
            spoken_county("Orleans", "Orleans Parish", "15"),
            "Orleans Parish"
        );
        assert_eq!(
            spoken_county("Richmond", "Richmond city", "25"),
            "Richmond City"
        );
        assert_eq!(
            spoken_county("Carson City", "Carson City", "25"),
            "Carson City"
        );
        assert_eq!(
            spoken_county("District of Columbia", "District of Columbia", "00"),
            "District of Columbia"
        );
    }

    fn square(x0: f64, x1: f64) -> Polygon {
        Polygon {
            rings: vec![vec![(x0, 0.0), (x1, 0.0), (x1, 1.0), (x0, 1.0), (x0, 0.0)]],
            bbox: (x0, 0.0, x1, 1.0),
        }
    }

    #[test]
    fn a_county_line_is_placed_between_samples() {
        let lookup = Lookup::new(vec![
            County {
                record: "West County".into(),
                name: Some("West County".into()),
                region: "United States",
                source: SOURCE,
                shape: square(-1.0, 0.0),
            },
            County {
                record: "East County".into(),
                name: Some("East County".into()),
                region: "United States",
                source: SOURCE,
                shape: square(0.0, 1.0),
            },
        ]);
        // Due east along latitude 0.5, from lon -0.5 to 0.5.
        let line = LegLine::new(vec![(0.5, -0.5), (0.5, 0.5)]);
        let miles = line.length_m() / geo::M_PER_MI;
        let (runs, _, missed, _) = leg_runs(&line, miles, &lookup);
        assert_eq!(missed, 0);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0], (0.0, 0));
        assert_eq!(runs[1].1, 1);
        assert!(
            (runs[1].0 - miles / 2.0).abs() <= 0.1,
            "{runs:?} on {miles}"
        );
    }
}
