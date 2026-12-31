//! Flat geometry for one leg: latitude and longitude projected to metres
//! around the leg's middle latitude. Over a 500-mile leg the scale drifts by
//! a few percent, well inside the 60-metre crossing test.

const M_PER_DEG_LAT: f64 = 110_574.0;
const M_PER_DEG_LON_EQ: f64 = 111_320.0;

#[derive(Debug, Clone, Copy)]
pub struct Plane {
    coslat: f64,
}

impl Plane {
    pub fn around(points: &[(f64, f64)]) -> Self {
        let lat = if points.is_empty() {
            0.0
        } else {
            points.iter().map(|p| p.0).sum::<f64>() / points.len() as f64
        };
        Self {
            coslat: lat.to_radians().cos().max(0.05),
        }
    }

    /// `(x, y)` in metres: east, north.
    pub fn xy(&self, lat: f64, lon: f64) -> (f64, f64) {
        (lon * M_PER_DEG_LON_EQ * self.coslat, lat * M_PER_DEG_LAT)
    }

    pub fn latlon(&self, x: f64, y: f64) -> (f64, f64) {
        (y / M_PER_DEG_LAT, x / (M_PER_DEG_LON_EQ * self.coslat))
    }
}

/// Where two segments meet: `(t, u)` along each, or none.
pub fn seg_intersect(
    a: (f64, f64),
    b: (f64, f64),
    c: (f64, f64),
    d: (f64, f64),
) -> Option<(f64, f64)> {
    let r = (b.0 - a.0, b.1 - a.1);
    let s = (d.0 - c.0, d.1 - c.1);
    let den = r.0 * s.1 - r.1 * s.0;
    if den.abs() < 1e-12 {
        return None;
    }
    let q = (c.0 - a.0, c.1 - a.1);
    let t = (q.0 * s.1 - q.1 * s.0) / den;
    let u = (q.0 * r.1 - q.1 * r.0) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some((t, u))
}

/// The nearest point of a polyline to `p`: `(distance, vertex index of the
/// piece, t along it, foot)`.
pub fn nearest_on(line: &[(f64, f64)], p: (f64, f64)) -> (f64, usize, f64, (f64, f64)) {
    let mut best = (f64::INFINITY, 0, 0.0, p);
    if line.len() == 1 {
        let d = dist(line[0], p);
        return (d, 0, 0.0, line[0]);
    }
    for i in 1..line.len() {
        let (a, b) = (line[i - 1], line[i]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len2 = dx * dx + dy * dy;
        let t = if len2 == 0.0 {
            0.0
        } else {
            (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
        };
        let foot = (a.0 + t * dx, a.1 + t * dy);
        let d = dist(foot, p);
        if d < best.0 {
            best = (d, i - 1, t, foot);
        }
    }
    best
}

pub fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

/// The heading of a piece in degrees, 0 east, counter-clockwise.
pub fn heading(a: (f64, f64), b: (f64, f64)) -> f64 {
    (b.1 - a.1).atan2(b.0 - a.0).to_degrees()
}

/// The angle from the road's heading to the track, 0 to 180, measured
/// clockwise as the driver turns: 90 is square, under 90 the track runs
/// ahead to the right.
pub fn crossing_angle(road_heading: f64, track_heading: f64) -> f64 {
    (road_heading - track_heading).rem_euclid(180.0)
}

/// Douglas-Peucker in the plane: the points kept, within `tol` metres.
pub fn simplify(points: &[(f64, f64)], tol: f64) -> Vec<usize> {
    if points.len() <= 2 {
        return (0..points.len()).collect();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut stack = vec![(0usize, points.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        if b <= a + 1 {
            continue;
        }
        let (mut far, mut far_d) = (a, 0.0);
        for i in a + 1..b {
            let d = nearest_on(&[points[a], points[b]], points[i]).0;
            if d > far_d {
                far = i;
                far_d = d;
            }
        }
        if far_d > tol {
            keep[far] = true;
            stack.push((a, far));
            stack.push((far, b));
        }
    }
    (0..points.len()).filter(|&i| keep[i]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_cross_where_they_should() {
        let hit = seg_intersect((0.0, 0.0), (10.0, 0.0), (5.0, -5.0), (5.0, 5.0)).unwrap();
        assert!((hit.0 - 0.5).abs() < 1e-9 && (hit.1 - 0.5).abs() < 1e-9);
        assert!(seg_intersect((0.0, 0.0), (10.0, 0.0), (5.0, 1.0), (5.0, 5.0)).is_none());
        assert!(seg_intersect((0.0, 0.0), (10.0, 0.0), (0.0, 1.0), (10.0, 1.0)).is_none());
    }

    #[test]
    fn a_square_crossing_is_ninety_degrees() {
        assert!((crossing_angle(0.0, 90.0) - 90.0).abs() < 1e-9);
        assert!((crossing_angle(0.0, -90.0) - 90.0).abs() < 1e-9);
        assert!((crossing_angle(0.0, 45.0) - 135.0).abs() < 1e-9);
    }

    #[test]
    fn simplify_keeps_the_corner() {
        let pts = [(0.0, 0.0), (5.0, 0.1), (10.0, 0.0), (10.0, 10.0)];
        assert_eq!(simplify(&pts, 1.0), vec![0, 2, 3]);
    }
}
