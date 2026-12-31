//! Where a crossing's stop goes on the leg (director, 2026-12-30, after
//! the batch 3 stop-to-node report).
//!
//! A federal or Transport Canada row is first placed where the leg's line
//! crosses the record's track. Federal tracks are drawn up to tens of
//! metres off the real ones, so at a shallow angle that place can lie
//! 60 m or more along the road from the crossing (Vincennes to Evansville,
//! fra:539796S, 72 m). Where the map has a level crossing node for the
//! record, the stop moves to the node:
//!
//! * the record's own node is the level crossing node within
//!   [`LEVEL_CROSSING_M`] of the record and [`NODE_LINE_M`] of the line
//!   that lies nearest the line's crossing of the track (Kalamazoo, fra:544052V: the node on East
//!   Kalamazoo Avenue, not the one on East Water Street, which is nearer
//!   the record);
//! * the stop is the place on the leg's line nearest that node, looked for
//!   only within [`PASS_MI`] of one pass of the line.
//!
//! A line that passes the same crossing twice attaches the record to the
//! first pass the truck meets (director, 2026-12-30): Topeka to Lawrence,
//! fra:813842U, first placed at mile 23.31, moves to its first pass near
//! mile 19.0. Presque Isle (fra:051068D on Madawaska to Bangor, passed at
//! miles 58.97 and 59.48) already sat on its first pass. A second pass is
//! often a fault in the route itself, so the reports list every one.
//!
//! With no node, the stop stays where the line crosses the track. A record
//! by the other carriageway keeps the place its own rule gave it. Then the
//! check: no stop lies more than [`STOP_M`] along the line from its node's
//! place, or from the record's place when it has no node. A crossing that
//! fails is kept, named `stop_far_from_record`, and screened at load.
//!
//! [`LEVEL_CROSSING_M`]: super::osm_state::LEVEL_CROSSING_M

use super::geom::dist;
use super::matching::CrossingOut;
use super::osm_state::NodeWays;
use crate::world::layers::Route;

const M_PER_MI: f64 = 1609.344;
/// How far either side of the first place the line is searched for the
/// node: past the farthest a node can lie from the line's crossing of the
/// track (60 m to the record, 60 m on to the node, and the angle), short
/// of the next pass of a looping line (half a mile at Presque Isle).
pub const PASS_MI: f64 = 0.15;
/// The farthest a stop may lie along the line from its node or record.
pub const STOP_M: f64 = 60.0;

/// One stop that moved, for the report.
#[derive(Debug, Clone, PartialEq)]
pub struct Moved {
    pub id: String,
    pub from_mi: f64,
    pub to_mi: f64,
    /// The node's distance from the leg's line.
    pub node_off_m: f64,
}

/// The point on the line at mile `mi`, `(lat, lon)`.
fn at_mile(route: &Route, mi: f64) -> Option<(f64, f64)> {
    let i = route.cum_mi.iter().position(|&m| m >= mi)?;
    if i == 0 {
        return route.points.first().copied();
    }
    let (m0, m1) = (route.cum_mi[i - 1], route.cum_mi[i]);
    let t = if m1 > m0 { (mi - m0) / (m1 - m0) } else { 0.0 };
    let (a, b) = (route.points[i - 1], route.points[i]);
    Some((a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1)))
}

/// Metres between two `(lat, lon)` points, on a local plane.
fn metres(a: (f64, f64), b: (f64, f64)) -> f64 {
    let k = (a.0.to_radians()).cos();
    dist(
        ((a.1 - b.1) * 111_320.0 * k, (a.0 - b.0) * 111_320.0),
        (0.0, 0.0),
    )
}

/// The place on the line nearest `p`, among the line's pieces within
/// `PASS_MI` of mile `around`: `(mile, metres off the line)`.
pub fn project_near(route: &Route, p: (f64, f64), around: f64) -> Option<(f64, f64)> {
    let (lo, hi) = (around - PASS_MI, around + PASS_MI);
    let mut best: Option<(f64, f64)> = None;
    for i in 1..route.points.len() {
        let (m0, m1) = (route.cum_mi[i - 1], route.cum_mi[i]);
        if m1 < lo || m0 > hi {
            continue;
        }
        let (mi, off) = foot(route, i, p, lo, hi);
        if best.is_none_or(|(_, d)| off < d) {
            best = Some((mi, off));
        }
    }
    best
}

/// The foot of `p` on the line's piece `i` (from point `i - 1`), kept
/// between miles `lo` and `hi`: `(mile, metres off)`.
fn foot(route: &Route, i: usize, p: (f64, f64), lo: f64, hi: f64) -> (f64, f64) {
    let (m0, m1) = (route.cum_mi[i - 1], route.cum_mi[i]);
    let (a, b) = (route.points[i - 1], route.points[i]);
    let k = (p.0.to_radians()).cos();
    let (dx, dy) = ((b.1 - a.1) * k, b.0 - a.0);
    let (px, py) = ((p.1 - a.1) * k, p.0 - a.0);
    let len2 = dx * dx + dy * dy;
    let mut t = if len2 > 0.0 {
        ((px * dx + py * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let span = m1 - m0;
    if span > 0.0 {
        t = t.clamp(((lo - m0) / span).max(0.0), ((hi - m0) / span).min(1.0));
    }
    let q = (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1));
    (m0 + t * span, metres(p, q))
}

/// Other passes of the line by `p`: each run of line pieces within
/// [`LOOP_M`] of it that lies more than [`PASS_MI`] from mile `at_mi`,
/// as its nearest mile. A line that passes a crossing twice may be a fault
/// in the route itself (director, 2026-12-30), so the reports list them.
pub fn other_passes(route: &Route, p: (f64, f64), at_mi: f64) -> Vec<f64> {
    let mut out: Vec<(f64, f64)> = Vec::new();
    let mut last_hit = false;
    for i in 1..route.points.len() {
        let (mi, off) = foot(route, i, p, f64::NEG_INFINITY, f64::INFINITY);
        let hit = off <= LOOP_M && (mi - at_mi).abs() > PASS_MI;
        if hit {
            match out.last_mut() {
                Some(l) if last_hit => {
                    if off < l.1 {
                        *l = (mi, off);
                    }
                }
                _ => out.push((mi, off)),
            }
        }
        last_hit = hit;
    }
    out.into_iter()
        .map(|o| (o.0 * 100.0).round() / 100.0)
        .collect()
}

/// A pass of the line this close to a crossing's node counts as passing
/// it again.
pub const LOOP_M: f64 = 30.0;

/// The record's own node: the one nearest the line's crossing of the
/// track, at mile `at_mi`.
/// Only a node within [`NODE_LINE_M`] of the line counts: one farther off
/// is on another road or the other carriageway (Prince Albert to
/// Saskatoon, tc:17694, whose nearest node lies 61 m off this one).
pub fn own_node(route: &Route, at_mi: f64, nodes: &[NodeWays]) -> Option<(f64, f64)> {
    let here = at_mile(route, at_mi)?;
    nodes
        .iter()
        .map(|n| (n.at[0], n.at[1]))
        .filter(|n| project_near(route, *n, at_mi).is_some_and(|(_, off)| off <= NODE_LINE_M))
        .min_by(|a, b| metres(*a, here).total_cmp(&metres(*b, here)))
}

/// The farthest a node may lie from the leg's line and still be the
/// crossing's: the map test's own bound (`weak.rs`).
pub const NODE_LINE_M: f64 = 30.0;

/// Move each federal or Transport Canada crossing's stop to its node, and
/// name any that fails the check. `nodes` gives a record's level crossing
/// nodes by its place.
pub fn place(
    route: &Route,
    crossings: &mut [CrossingOut],
    nodes: &dyn Fn((f64, f64)) -> Vec<NodeWays>,
) -> (Vec<Moved>, Vec<(String, f64)>) {
    let mut moved = Vec::new();
    let mut far = Vec::new();
    for c in crossings.iter_mut() {
        if !super::osm_state::needs_level_node(&c.id) {
            continue;
        }
        let own = own_node(route, c.at_mi, &nodes(c.line.probe));
        let target = own.unwrap_or(c.line.probe);
        // A record by the other carriageway lies 60 to 150 m off by the
        // rule that placed it (`CARRIAGEWAY_LEVEL_M`): it keeps its place.
        if own.is_none() && c.other_carriageway {
            continue;
        }
        // The first pass the truck meets.
        let first = other_passes(route, target, c.at_mi)
            .into_iter()
            .fold(c.at_mi, f64::min);
        let looped = first < c.at_mi;
        let Some((mi, off_m)) = project_near(route, target, first) else {
            continue;
        };
        if own.is_none() && !looped {
            let along = (mi - c.at_mi).abs() * M_PER_MI;
            if along > STOP_M {
                far.push((c.id.clone(), along));
                c.conflict
                    .get_or_insert_with(|| "stop_far_from_record".into());
            }
            continue;
        }
        let to = (mi * 100.0).round() / 100.0;
        if (to - c.at_mi).abs() >= 0.005 {
            moved.push(Moved {
                id: c.id.clone(),
                from_mi: c.at_mi,
                to_mi: to,
                node_off_m: off_m,
            });
            c.at_mi = to;
        }
        // The check, on the stop as stored.
        if let Some((node_mi, _)) = project_near(route, target, c.at_mi) {
            let along = (node_mi - c.at_mi).abs() * M_PER_MI;
            if along > STOP_M {
                far.push((c.id.clone(), along));
                c.conflict
                    .get_or_insert_with(|| "stop_far_from_record".into());
            }
        }
    }
    (moved, far)
}

/// [`place`] on one leg's result, printing each move and each failure
/// for the batch reports, and naming a failure in its row.
pub fn report(
    id: &str,
    route: &Route,
    result: &mut super::matching::LegRail,
    nodes: &dyn Fn((f64, f64)) -> Vec<NodeWays>,
) {
    let (moved, far) = place(route, &mut result.crossings, nodes);
    for c in &result.crossings {
        if !super::osm_state::needs_level_node(&c.id) {
            continue;
        }
        let target = own_node(route, c.at_mi, &nodes(c.line.probe)).unwrap_or(c.line.probe);
        let again = other_passes(route, target, c.at_mi);
        if !again.is_empty() {
            let miles: Vec<String> = again.iter().map(|m| format!("{m:.2}")).collect();
            println!(
                "STOPLOOP\t{id}\t{}\t{:.2}\t{}",
                c.id,
                c.at_mi,
                miles.join(",")
            );
        }
    }
    for m in &moved {
        println!(
            "STOPMOVE\t{id}\t{}\t{:.2}\t{:.2}\t{:.0}\t{:.1}",
            m.id,
            m.from_mi,
            m.to_mi,
            (m.to_mi - m.from_mi).abs() * M_PER_MI,
            m.node_off_m
        );
        if let Some(row) = result
            .rows
            .iter_mut()
            .find(|r| r.id == m.id && r.verdict == "crossing")
        {
            row.at_mi = m.to_mi;
        }
    }
    for (rec, along) in &far {
        println!("STOPFAR\t{id}\t{rec}\t{along:.0}");
        if let Some(row) = result
            .rows
            .iter_mut()
            .find(|r| &r.id == rec && r.verdict == "crossing")
        {
            row.verdict = "conflict";
            row.reason = format!(
                "conflict: the stop lies {along:.0} m along the line from the record's crossing; \
                 nothing blocks here until that is explained"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line() -> Route {
        // East along a parallel for a mile, then back west 10 m north.
        let lat: f64 = 40.0;
        let deg_mi = 1.0 / (69.172 * lat.to_radians().cos());
        let north = 10.0 / 111_320.0;
        Route {
            points: vec![
                (lat, -100.0),
                (lat, -100.0 + deg_mi),
                (lat + north, -100.0 + deg_mi),
                (lat + north, -100.0),
            ],
            cum_mi: vec![0.0, 1.0, 1.0062, 2.0062],
        }
    }

    #[test]
    fn a_looping_line_keeps_its_pass() {
        let r = line();
        // A node 1 m south of mile 0.5: the first pass is at 0.5, the
        // return pass, 11 m off, at about 1.5.
        let deg_mi = 1.0 / (69.172 * 40f64.to_radians().cos());
        let node = (40.0 - 1.0 / 111_320.0, -100.0 + 0.5 * deg_mi);
        let (mi, off) = project_near(&r, node, 0.52).unwrap();
        assert!((mi - 0.5).abs() < 0.001 && off < 2.0, "{mi} {off}");
        let (mi, _) = project_near(&r, node, 1.49).unwrap();
        assert!((mi - 1.5062).abs() < 0.01, "{mi}");
        assert_eq!(other_passes(&r, node, 0.5), vec![1.51]);
    }

    /// A crossing with no node, its record at `probe`, placed at `at_mi`.
    fn crossing(at_mi: f64, probe: (f64, f64)) -> CrossingOut {
        use super::super::export::Confidence::Read;
        let line = super::super::matching::LineOut {
            segment: "narn:1".into(),
            traffic: "freight",
            traffic_kind: Read,
            traffic_confidence: None,
            tracks: 1,
            day: 2.0,
            night: 0.0,
            trains_kind: Read,
            passenger: None,
            passenger_kind: Read,
            split_kind: None,
            traffic_conflict: None,
            speed_mph: 20.0,
            speed_kind: Read,
            operator: String::new(),
            probe,
            conflict: None,
            track: String::new(),
        };
        CrossingOut {
            at_mi,
            id: "fra:000001A".into(),
            warning: "gates",
            horn: "sounded",
            angle_deg: 90.0,
            line,
            road: String::new(),
            matched: String::new(),
            other_carriageway: false,
            drawn_off: false,
            divided: false,
            conflict: None,
            weak: None,
            cross_at: (0.0, 0.0),
            near_road: Vec::new(),
            near_road_mi: Vec::new(),
            track_line: Vec::new(),
        }
    }

    #[test]
    fn a_stop_far_from_its_record_is_named() {
        let r = line();
        let deg_mi = 1.0 / (69.172 * 40f64.to_radians().cos());
        // No node; the record lies at mile 0.6, 161 m on.
        let mut c = crossing(0.5, (40.0, -100.0 + 0.6 * deg_mi));
        let (moved, far) = place(&r, std::slice::from_mut(&mut c), &|_| Vec::new());
        assert!(moved.is_empty());
        assert_eq!(far.len(), 1, "{far:?}");
        assert_eq!(c.conflict.as_deref(), Some("stop_far_from_record"));
    }

    #[test]
    fn a_looping_line_attaches_to_the_first_pass() {
        let r = line();
        let deg_mi = 1.0 / (69.172 * 40f64.to_radians().cos());
        // The record 1 m south of mile 0.5, first placed on the return
        // pass near mile 1.51: it moves to the pass the truck meets first.
        let mut c = crossing(1.51, (40.0 - 1.0 / 111_320.0, -100.0 + 0.5 * deg_mi));
        let (moved, far) = place(&r, std::slice::from_mut(&mut c), &|_| Vec::new());
        assert!(far.is_empty(), "{far:?}");
        assert_eq!(moved.len(), 1, "{moved:?}");
        assert!((c.at_mi - 0.5).abs() < 0.005, "{}", c.at_mi);
        // Already on its first pass: it stays.
        let mut c = crossing(0.5, (40.0 - 1.0 / 111_320.0, -100.0 + 0.5 * deg_mi));
        let (moved, _) = place(&r, std::slice::from_mut(&mut c), &|_| Vec::new());
        assert!(moved.is_empty(), "{moved:?}");
    }
}
