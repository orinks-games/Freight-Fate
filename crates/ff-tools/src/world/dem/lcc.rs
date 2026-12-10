//! EPSG:3979, NAD83(CSRS) / Canada Atlas Lambert: the projection the
//! Natural Resources Canada elevation models are gridded in.
//!
//! Lambert conformal conic on two standard parallels (49 and 77 degrees
//! north), origin 49 N 95 W, no false easting or northing, on the GRS 1980
//! ellipsoid (Snyder, "Map Projections: A Working Manual", USGS Professional
//! Paper 1395, equations 15-1 to 15-10). The map's points are WGS 84; the
//! one-metre datum shift to NAD83(CSRS) is under a thirtieth of a 30 m cell
//! and is not applied.

const A: f64 = 6_378_137.0;
const INV_F: f64 = 298.257_222_101;
const LAT_1: f64 = 49.0;
const LAT_2: f64 = 77.0;
const LAT_0: f64 = 49.0;
const LON_0: f64 = -95.0;

fn e() -> f64 {
    let f = 1.0 / INV_F;
    (2.0 * f - f * f).sqrt()
}

fn m(phi: f64, e: f64) -> f64 {
    phi.cos() / (1.0 - (e * phi.sin()).powi(2)).sqrt()
}

fn t(phi: f64, e: f64) -> f64 {
    let s = e * phi.sin();
    (std::f64::consts::FRAC_PI_4 - phi / 2.0).tan() / ((1.0 - s) / (1.0 + s)).powf(e / 2.0)
}

/// `(x, y)` in metres for a WGS 84 `(lat, lon)`.
pub fn forward(lat: f64, lon: f64) -> (f64, f64) {
    let e = e();
    let (p1, p2, p0) = (LAT_1.to_radians(), LAT_2.to_radians(), LAT_0.to_radians());
    let (m1, m2) = (m(p1, e), m(p2, e));
    let (t1, t2, t0) = (t(p1, e), t(p2, e), t(p0, e));
    let n = (m1.ln() - m2.ln()) / (t1.ln() - t2.ln());
    let f = m1 / (n * t1.powf(n));
    let rho0 = A * f * t0.powf(n);
    let rho = A * f * t(lat.to_radians(), e).powf(n);
    let theta = n * (lon - LON_0).to_radians();
    (rho * theta.sin(), rho0 - rho * theta.cos())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reference values from PROJ 9 (`pyproj`, EPSG:4326 to EPSG:3979),
    /// which applies the datum shift this port leaves out.
    #[test]
    fn matches_proj_within_the_datum_shift() {
        for (lat, lon, x, y) in [
            (68.13, -149.48, -1_942_204.11, 2_970_302.42),
            (51.3, -117.5, -1_523_996.83, 527_141.85),
            (43.7, -79.4, 1_274_749.28, -438_745.00),
            (49.0, -95.0, 0.64, -0.94),
        ] {
            let (px, py) = forward(lat, lon);
            assert!(
                (px - x).abs() < 2.5 && (py - y).abs() < 2.5,
                "{lat},{lon}: {px},{py}"
            );
        }
    }
}
