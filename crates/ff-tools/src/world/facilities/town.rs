//! Is a point in town? Statistics Canada's population centres, read without
//! a GIS stack.
//!
//! A province's in-town statutory speed limit governs inside a built-up
//! district, which no map the game has draws. The US bake used the Census
//! 2020 Urban Areas as the published stand-in; the Canadian one is the 2021
//! Census **Population Centres** digital boundary file (`lpc_000a21a_e`):
//! Statistics Canada's own delineation of territory with at least 1,000
//! people at 400 or more per square kilometre. DERIVED as that stand-in: the
//! statute measures how built-up the road frontage is, the census measures
//! population density, and the two edges do not coincide street by street.
//!
//! The boundary file is in Statistics Canada Lambert (EPSG:3347), metres on a
//! Lambert conformal conic, not longitude and latitude. Every ring is
//! reprojected once at load: a point compared against the raw coordinates
//! reads as outside every centre, and every city street would then take the
//! rural statute. The `.prj` beside the shapes is checked against the pinned
//! projection, so a file in another projection is refused, not misread.
//!
//! Every record in the file is a population centre, so the attribute table
//! is not read. Download it by hand (the site refuses automated clients) from
//! Statistics Canada's "2021 Census - Boundary files" page: English, Digital
//! Boundary Files, Population centres, Shapefile. Unzip it into the directory
//! given to [`StatCanCentres::load`]. The digital file (`000a`) covers the
//! centres' full extent, coastal water included; the cartographic one
//! (`000b`) is cut to the shoreline and would put a bridge out of town.

use std::collections::HashMap;
use std::path::Path;

use crate::util::Result;

/// The boundary file's name without its extension.
pub const STATCAN_STEM: &str = "lpc_000a21a_e";

/// Grid cell for the bounding-box index, degrees (the Python bake's value).
const CELL_DEG: f64 = 0.1;

// EPSG:3347, NAD83 / Statistics Canada Lambert, on the GRS80 ellipsoid.
const GRS80_A: f64 = 6_378_137.0;
const GRS80_INV_F: f64 = 298.257_222_101;
const STD_PARALLEL_1: f64 = 49.0;
const STD_PARALLEL_2: f64 = 77.0;
const ORIGIN_LAT: f64 = 63.390_675;
const ORIGIN_LON: f64 = -91.866_666_666_666_67;
const FALSE_EASTING: f64 = 6_200_000.0;
const FALSE_NORTHING: f64 = 3_000_000.0;

/// What the `.prj` must say, by WKT parameter name.
const PRJ_PINS: [(&str, f64); 6] = [
    ("standard_parallel_1", STD_PARALLEL_1),
    ("standard_parallel_2", STD_PARALLEL_2),
    ("latitude_of_origin", ORIGIN_LAT),
    ("central_meridian", ORIGIN_LON),
    ("false_easting", FALSE_EASTING),
    ("false_northing", FALSE_NORTHING),
];

/// Judges whether a point is inside the boundary a statute's in-town limit
/// keys on. The real bake hands in [`StatCanCentres`]; tests hand in a
/// fixture.
pub trait TownJudge {
    fn in_town(&self, lat: f64, lon: f64) -> bool;
    /// The same question where the statute that applies depends on the state
    /// or province (`state` is its full name): a United States code keys its
    /// in-town limit on either a built-up district or the corporate limits.
    /// A judge with one boundary for every state answers [`Self::in_town`].
    fn in_town_in(&self, state: &str, lat: f64, lon: f64) -> bool {
        let _ = state;
        self.in_town(lat, lon)
    }
    /// What the boundary is, for the layer's `generated` block.
    fn source_text(&self) -> &str;
}

/// The constants of one Lambert conformal conic, worked out once.
struct Lcc {
    e: f64,
    n: f64,
    /// Ellipsoid radius times Snyder's F.
    af: f64,
    rho0: f64,
    lon0: f64,
}

impl Lcc {
    fn statcan() -> Self {
        let f = 1.0 / GRS80_INV_F;
        let e = (2.0 * f - f * f).sqrt();
        let m = |lat: f64| lat.cos() / (1.0 - e * e * lat.sin().powi(2)).sqrt();
        let (p1, p2) = (STD_PARALLEL_1.to_radians(), STD_PARALLEL_2.to_radians());
        let n = (m(p1).ln() - m(p2).ln()) / (t_of(e, p1).ln() - t_of(e, p2).ln());
        let af = GRS80_A * m(p1) / (n * t_of(e, p1).powf(n));
        let rho0 = af * t_of(e, ORIGIN_LAT.to_radians()).powf(n);
        Lcc {
            e,
            n,
            af,
            rho0,
            lon0: ORIGIN_LON.to_radians(),
        }
    }

    fn inverse(&self, x: f64, y: f64) -> (f64, f64) {
        let dx = x - FALSE_EASTING;
        let dy = self.rho0 - (y - FALSE_NORTHING);
        // n is positive for this projection, so rho and theta need no sign flip.
        let rho = dx.hypot(dy);
        let theta = dx.atan2(dy);
        let t = (rho / self.af).powf(1.0 / self.n);
        let half_pi = std::f64::consts::FRAC_PI_2;
        let mut lat = half_pi - 2.0 * t.atan();
        // Converges to well under a millimetre in a handful of rounds.
        for _ in 0..8 {
            let es = self.e * lat.sin();
            lat = half_pi - 2.0 * (t * ((1.0 - es) / (1.0 + es)).powf(self.e / 2.0)).atan();
        }
        ((theta / self.n + self.lon0).to_degrees(), lat.to_degrees())
    }

    #[cfg(test)]
    fn forward(&self, lon: f64, lat: f64) -> (f64, f64) {
        let rho = self.af * t_of(self.e, lat.to_radians()).powf(self.n);
        let theta = self.n * (lon.to_radians() - self.lon0);
        (
            FALSE_EASTING + rho * theta.sin(),
            FALSE_NORTHING + self.rho0 - rho * theta.cos(),
        )
    }
}

/// Snyder's t: the conformal colatitude term for latitude `lat` (radians).
fn t_of(e: f64, lat: f64) -> f64 {
    let es = e * lat.sin();
    (std::f64::consts::FRAC_PI_4 - lat / 2.0).tan() / ((1.0 - es) / (1.0 + es)).powf(e / 2.0)
}

/// A Statistics Canada Lambert coordinate (metres) as (longitude, latitude)
/// in degrees.
pub fn lcc_3347_to_lonlat(x: f64, y: f64) -> (f64, f64) {
    Lcc::statcan().inverse(x, y)
}

pub(super) type Ring = Vec<(f64, f64)>;

struct Shape {
    /// West, south, east, north, degrees.
    bbox: [f64; 4],
    rings: Vec<Ring>,
}

/// Polygons under a bounding-box grid, coordinates in (lon, lat) degrees.
pub(super) struct Layer {
    shapes: Vec<Shape>,
    grid: HashMap<(i32, i32), Vec<u32>>,
}

fn cell(v: f64) -> i32 {
    (v / CELL_DEG).floor() as i32
}

impl Layer {
    pub(super) fn new(polygons: Vec<Vec<Ring>>) -> Self {
        let mut layer = Layer {
            shapes: Vec::new(),
            grid: HashMap::new(),
        };
        for rings in polygons {
            let mut bbox = [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ];
            for &(lon, lat) in rings.iter().flatten() {
                bbox = [
                    bbox[0].min(lon),
                    bbox[1].min(lat),
                    bbox[2].max(lon),
                    bbox[3].max(lat),
                ];
            }
            if !bbox[0].is_finite() {
                continue;
            }
            let idx = layer.shapes.len() as u32;
            for cx in cell(bbox[0])..=cell(bbox[2]) {
                for cy in cell(bbox[1])..=cell(bbox[3]) {
                    layer.grid.entry((cx, cy)).or_default().push(idx);
                }
            }
            layer.shapes.push(Shape { bbox, rings });
        }
        layer
    }

    pub(super) fn contains(&self, lat: f64, lon: f64) -> bool {
        let Some(candidates) = self.grid.get(&(cell(lon), cell(lat))) else {
            return false;
        };
        candidates.iter().any(|&idx| {
            let shape = &self.shapes[idx as usize];
            let [w, s, e, n] = shape.bbox;
            w <= lon && lon <= e && s <= lat && lat <= n && rings_contain(&shape.rings, lon, lat)
        })
    }
}

/// Even-odd ray cast over every ring, so a hole counts as outside.
fn rings_contain(rings: &[Ring], lon: f64, lat: f64) -> bool {
    let mut inside = false;
    for ring in rings {
        for (i, &(x, y)) in ring.iter().enumerate() {
            let (xn, yn) = ring[(i + 1) % ring.len()];
            if (y > lat) != (yn > lat) && lon < x + (lat - y) * (xn - x) / (yn - y) {
                inside = !inside;
            }
        }
    }
    inside
}

fn i32_be(data: &[u8], at: usize) -> Option<i32> {
    let b = data.get(at..at + 4)?;
    Some(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

fn i32_le(data: &[u8], at: usize) -> Option<i32> {
    let b = data.get(at..at + 4)?;
    Some(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn f64_le(data: &[u8], at: usize) -> Option<f64> {
    let b = data.get(at..at + 8)?;
    Some(f64::from_le_bytes(b.try_into().ok()?))
}

/// Every polygon record of an ESRI shapefile as its rings, each point passed
/// through `project`. Polygon, PolygonZ and PolygonM share the layout read
/// here (their Z and M blocks follow the points); a null shape gives no
/// rings; any other shape type is refused.
pub(super) fn shp_polygons(
    data: &[u8],
    project: impl Fn(f64, f64) -> (f64, f64),
) -> Result<Vec<Vec<Ring>>> {
    const TRUNCATED: &str = "the shapefile ends inside a record";
    if data.len() < 100 || i32_be(data, 0) != Some(9994) {
        return Err("not an ESRI shapefile".into());
    }
    let mut out = Vec::new();
    let mut at = 100;
    while at < data.len() {
        let words = i32_be(data, at + 4).ok_or(TRUNCATED)?;
        let len = usize::try_from(words).map_err(|_| TRUNCATED)? * 2;
        let body = data.get(at + 8..at + 8 + len).ok_or(TRUNCATED)?;
        at += 8 + len;
        match i32_le(body, 0).ok_or(TRUNCATED)? {
            0 => {
                out.push(Vec::new());
                continue;
            }
            5 | 15 | 25 => {}
            other => return Err(format!("shape type {other} is not a polygon")),
        }
        let parts = usize::try_from(i32_le(body, 36).ok_or(TRUNCATED)?).map_err(|_| TRUNCATED)?;
        let points = usize::try_from(i32_le(body, 40).ok_or(TRUNCATED)?).map_err(|_| TRUNCATED)?;
        let coords = 44 + 4 * parts;
        let mut starts = Vec::with_capacity(parts + 1);
        for k in 0..parts {
            let start = i32_le(body, 44 + 4 * k).ok_or(TRUNCATED)?;
            starts.push(usize::try_from(start).map_err(|_| TRUNCATED)?);
        }
        starts.push(points);
        let mut rings = Vec::with_capacity(parts);
        for pair in starts.windows(2) {
            if pair[0] > pair[1] || pair[1] > points {
                return Err("a polygon's ring offsets are out of order".into());
            }
            let mut ring = Vec::with_capacity(pair[1] - pair[0]);
            for p in pair[0]..pair[1] {
                let x = f64_le(body, coords + 16 * p).ok_or(TRUNCATED)?;
                let y = f64_le(body, coords + 16 * p + 8).ok_or(TRUNCATED)?;
                ring.push(project(x, y));
            }
            rings.push(ring);
        }
        out.push(rings);
    }
    Ok(out)
}

/// The numeric `PARAMETER["name",value]` entries of a projection's WKT, with
/// names lower-cased.
fn prj_parameters(wkt: &str) -> HashMap<String, f64> {
    let mut out = HashMap::new();
    for chunk in wkt.split("PARAMETER[").skip(1) {
        let Some(body) = chunk.split(']').next() else {
            continue;
        };
        let Some((name, value)) = body.split_once(',') else {
            continue;
        };
        if let Ok(value) = value.trim().parse::<f64>() {
            out.insert(name.trim().trim_matches('"').to_ascii_lowercase(), value);
        }
    }
    out
}

/// Refuses a `.prj` that is not Statistics Canada Lambert as pinned above.
fn check_prj(wkt: &str) -> Result<()> {
    if !wkt.contains("Lambert_Conformal_Conic") {
        return Err("its projection is not a Lambert conformal conic".into());
    }
    let found = prj_parameters(wkt);
    for (name, want) in PRJ_PINS {
        match found.get(name) {
            Some(got) if (got - want).abs() < 1e-5 => {}
            Some(got) => return Err(format!("its {name} is {got}, and the bake expects {want}")),
            None => return Err(format!("its projection has no {name}")),
        }
    }
    Ok(())
}

/// The 2021 population centres, ready to answer [`TownJudge::in_town`].
pub struct StatCanCentres {
    layer: Layer,
}

impl StatCanCentres {
    /// Reads `lpc_000a21a_e.shp` and its `.prj` from `dir`. Refuses loudly
    /// without them: a street limit cannot be judged in town or out, and a
    /// bake that guessed would ship statutory numbers under the wrong
    /// statute.
    pub fn load(dir: &Path) -> Result<Self> {
        let shp = dir.join(format!("{STATCAN_STEM}.shp"));
        let prj = dir.join(format!("{STATCAN_STEM}.prj"));
        let missing = |path: &Path, e: std::io::Error| {
            format!(
                "{}: {e}. The Statistics Canada population centre boundaries are missing; \
                 download {STATCAN_STEM}.zip from the 2021 Census boundary files and unzip it \
                 there. A street limit cannot be judged in town or out without them.",
                path.display()
            )
        };
        let wkt = std::fs::read_to_string(&prj).map_err(|e| missing(&prj, e))?;
        check_prj(&wkt).map_err(|e| format!("{}: {e}", prj.display()))?;
        let data = std::fs::read(&shp).map_err(|e| missing(&shp, e))?;
        let lcc = Lcc::statcan();
        let polygons = shp_polygons(&data, |x, y| lcc.inverse(x, y))
            .map_err(|e| format!("{}: {e}", shp.display()))?;
        let layer = Layer::new(polygons);
        if layer.shapes.is_empty() {
            return Err(format!(
                "{}: no population centres in the file",
                shp.display()
            ));
        }
        Ok(StatCanCentres { layer })
    }

    /// How many population centres were read.
    pub fn len(&self) -> usize {
        self.layer.shapes.len()
    }
}

impl TownJudge for StatCanCentres {
    fn in_town(&self, lat: f64, lon: f64) -> bool {
        self.layer.contains(lat, lon)
    }

    fn source_text(&self) -> &str {
        "Statistics Canada 2021 Census Population Centres (digital boundary file \
         lpc_000a21a_e) as the stand-in for a built-up district"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lcc_origin_is_the_false_origin() {
        let (lon, lat) = lcc_3347_to_lonlat(FALSE_EASTING, FALSE_NORTHING);
        assert!((lon - ORIGIN_LON).abs() < 1e-9, "{lon}");
        assert!((lat - ORIGIN_LAT).abs() < 1e-9, "{lat}");
    }

    #[test]
    fn lcc_round_trip_known_point() {
        let lcc = Lcc::statcan();
        for (lon, lat) in [
            (-79.3832, 43.6532),
            (-123.1207, 49.2827),
            (-52.7126, 47.5615),
            (-135.0568, 60.7212),
        ] {
            let (x, y) = lcc.forward(lon, lat);
            let (lon2, lat2) = lcc.inverse(x, y);
            assert!(
                (lon - lon2).abs() < 1e-6 && (lat - lat2).abs() < 1e-6,
                "{lon} {lat}"
            );
        }
    }

    /// The scale is true on a standard parallel: one degree of longitude at
    /// 49 north is the ellipsoid's own parallel arc, about 73.17 km. This
    /// pins the forward formula independently of the inverse.
    #[test]
    fn lcc_scale_is_true_on_the_standard_parallel() {
        let lcc = Lcc::statcan();
        let (x0, y0) = lcc.forward(ORIGIN_LON - 0.0005, 49.0);
        let (x1, y1) = lcc.forward(ORIGIN_LON + 0.0005, 49.0);
        let lat = 49.0_f64.to_radians();
        let e2 = lcc.e * lcc.e;
        let arc =
            GRS80_A * lat.cos() / (1.0 - e2 * lat.sin().powi(2)).sqrt() * 0.001_f64.to_radians();
        let got = (x1 - x0).hypot(y1 - y0);
        assert!((got - arc).abs() < 1e-4, "{got} against {arc}");
    }

    /// A shape type and its rings.
    type Record = (i32, Vec<Ring>);

    fn shp_bytes(records: &[Record]) -> Vec<u8> {
        let mut out = vec![0u8; 100];
        out[..4].copy_from_slice(&9994i32.to_be_bytes());
        for (n, (kind, rings)) in records.iter().enumerate() {
            let mut body = kind.to_le_bytes().to_vec();
            if *kind != 0 {
                body.extend([0u8; 32]);
                let points: usize = rings.iter().map(Vec::len).sum();
                body.extend((rings.len() as i32).to_le_bytes());
                body.extend((points as i32).to_le_bytes());
                let mut start = 0i32;
                for ring in rings {
                    body.extend(start.to_le_bytes());
                    start += ring.len() as i32;
                }
                for &(x, y) in rings.iter().flatten() {
                    body.extend(x.to_le_bytes());
                    body.extend(y.to_le_bytes());
                }
            }
            out.extend((n as i32 + 1).to_be_bytes());
            out.extend((body.len() as i32 / 2).to_be_bytes());
            out.extend(body);
        }
        out
    }

    fn square(w: f64, s: f64, e: f64, n: f64) -> Vec<(f64, f64)> {
        vec![(w, s), (w, n), (e, n), (e, s), (w, s)]
    }

    #[test]
    fn polygon_with_a_hole_counts_the_hole_as_outside() {
        let data = shp_bytes(&[
            (0, vec![]),
            (
                5,
                vec![
                    square(-80.0, 43.0, -79.0, 44.0),
                    square(-79.6, 43.4, -79.4, 43.6),
                ],
            ),
        ]);
        let layer = Layer::new(shp_polygons(&data, |x, y| (x, y)).unwrap());
        assert_eq!(layer.shapes.len(), 1);
        assert!(layer.contains(43.2, -79.8));
        assert!(!layer.contains(43.5, -79.5));
        assert!(!layer.contains(44.5, -79.5));
        assert!(!layer.contains(43.2, -100.0));
    }

    #[test]
    fn shapefile_points_are_reprojected_at_load() {
        let lcc = Lcc::statcan();
        let ring: Vec<_> = square(-79.5, 43.5, -79.2, 43.8)
            .into_iter()
            .map(|(lon, lat)| lcc.forward(lon, lat))
            .collect();
        let data = shp_bytes(&[(5, vec![ring])]);
        let layer = Layer::new(shp_polygons(&data, |x, y| lcc.inverse(x, y)).unwrap());
        assert!(layer.contains(43.6532, -79.3832));
        assert!(!layer.contains(44.55, -77.60));
    }

    #[test]
    fn a_line_shapefile_is_refused() {
        let data = shp_bytes(&[(3, vec![square(0.0, 0.0, 1.0, 1.0)])]);
        assert!(shp_polygons(&data, |x, y| (x, y)).is_err());
    }

    #[test]
    fn truncated_shapefile_is_refused() {
        let mut data = shp_bytes(&[(5, vec![square(0.0, 0.0, 1.0, 1.0)])]);
        data.truncate(data.len() - 9);
        assert!(shp_polygons(&data, |x, y| (x, y)).is_err());
    }

    const STATCAN_PRJ: &str = r#"PROJCS["PCS_Lambert_Conformal_Conic",GEOGCS["GCS_North_American_1983",DATUM["D_North_American_1983",SPHEROID["GRS_1980",6378137.0,298.257222101]],PRIMEM["Greenwich",0.0],UNIT["Degree",0.0174532925199433]],PROJECTION["Lambert_Conformal_Conic"],PARAMETER["False_Easting",6200000.0],PARAMETER["False_Northing",3000000.0],PARAMETER["Central_Meridian",-91.86666666666666],PARAMETER["Standard_Parallel_1",49.0],PARAMETER["Standard_Parallel_2",77.0],PARAMETER["Latitude_Of_Origin",63.390675],UNIT["Meter",1.0]]"#;

    #[test]
    fn prj_in_statcan_lambert_is_accepted() {
        check_prj(STATCAN_PRJ).unwrap();
    }

    #[test]
    fn prj_in_another_projection_is_refused() {
        let moved = STATCAN_PRJ.replace("-91.86666666666666", "-96.0");
        assert!(check_prj(&moved).unwrap_err().contains("central_meridian"));
        assert!(check_prj(r#"GEOGCS["GCS_North_American_1983"]"#).is_err());
    }

    #[test]
    fn missing_boundaries_refuse_to_load() {
        let err = StatCanCentres::load(Path::new("no-such-directory"))
            .err()
            .unwrap();
        assert!(
            err.contains("population centre boundaries are missing"),
            "{err}"
        );
    }

    /// Where the real boundary file is, when this machine has it.
    fn real_centres() -> Option<StatCanCentres> {
        let dir = std::env::var_os("FF_STATCAN_DIR")?;
        Some(StatCanCentres::load(Path::new(&dir)).unwrap())
    }

    #[test]
    #[ignore = "needs the Statistics Canada boundary file; set FF_STATCAN_DIR"]
    fn downtown_toronto_is_in_town() {
        let centres = real_centres().expect("FF_STATCAN_DIR is not set");
        assert!(centres.len() > 900, "{}", centres.len());
        assert!(centres.in_town(43.6532, -79.3832));
    }

    #[test]
    #[ignore = "needs the Statistics Canada boundary file; set FF_STATCAN_DIR"]
    fn rural_highway_7_is_not() {
        let centres = real_centres().expect("FF_STATCAN_DIR is not set");
        assert!(!centres.in_town(44.55, -77.60));
    }
}
