//! Federal rows placed by the map's own level crossing nodes: the drawn-off
//! track and the other carriageway of a divided road (director, 2026-12-30).
//! Split from `osm_state.rs`.

use std::collections::{BTreeMap, BTreeSet};

use super::geom::{dist, nearest_on, Plane};
use super::matching::{CrossingOut, LegRail};
use super::osm_state::{
    key, Readings, CARRIAGEWAY_RECORD_M, ON_CARRIAGEWAY_M, SAME_TRACK_CROSSING_M,
};
/// A level crossing node this close to a record that names the leg's road
/// is the record's crossing, wherever the federal track is drawn
/// (director and reviewer, 2026-12-30: at tc:12603 the node is 3 m from
/// the record and NARN's line meets the road 72 m away).
pub const NODE_AT_RECORD_M: f64 = 60.0;

/// How far the measured distance from a level crossing node to where the
/// leg's line crosses the map's track may differ from what the line's
/// offset and the crossing angle explain, `on / sin(angle)` (director and
/// reviewer, 2026-12-30: the bound follows the angle, not a flat reach).
/// CALIBRATED on every node the rules weighed in the six first regions:
/// the two accepted (fra:586688W, tc:12603) fit within 2 m; the nearest
/// rejected (fra:912964W) misses by 107 m. Thin evidence: re-measure with
/// each batch (`RAIL_NODE_TRACE=1`).
pub const NODE_FIT_TOL_M: f64 = 15.0;

/// Measured distance minus what the offset and angle explain: 0 where the
/// map's track runs straight through the node to the leg's line.
pub fn node_fit_m(on_m: f64, to_hit_m: f64, angle_deg: f64) -> f64 {
    let s = angle_deg.to_radians().sin().abs().max(0.02);
    to_hit_m - on_m / s
}

/// Print every node a rule weighed, accepted or not, when
/// `RAIL_NODE_TRACE` is set: how the tolerance was chosen.
pub fn trace_node(rule: &str, id: &str, on: f64, to_hit: f64, angle: f64) {
    if std::env::var_os("RAIL_NODE_TRACE").is_some() {
        println!(
            "NODETRACE\t{rule}\t{id}\t{on:.1}\t{to_hit:.1}\t{angle:.1}\t{:.1}",
            node_fit_m(on, to_hit, angle)
        );
    }
}

/// The record's own crossing, read from OpenStreetMap: a level crossing
/// node within [`ON_CARRIAGEWAY_M`] of the leg's line and
/// [`NODE_AT_RECORD_M`] of the record, with the federal track's meeting
/// point within [`CARRIAGEWAY_RECORD_M`] of it. Returns `(leg mile nearest
/// the node, metres from the line, metres from the record)`.
/// Where a map node places a federal row, and the three numbers the
/// reviewer judges it by.
struct NodePlace {
    /// The leg's mile at the crossing of the map's track.
    mile: f64,
    /// Metres from the node to the leg's line.
    on: f64,
    /// Metres from the node to the record.
    from_rec: f64,
    /// Metres from the node to where the leg's line crosses the track.
    to_hit: f64,
    /// Degrees between the leg's line and the track there.
    angle: f64,
}

fn node_at_record(
    nodes: &[[f64; 2]],
    tracks: &[Vec<[f64; 2]>],
    c: &CrossingOut,
) -> Option<NodePlace> {
    let plane = Plane::around(&c.near_road);
    let line: Vec<(f64, f64)> = c.near_road.iter().map(|q| plane.xy(q.0, q.1)).collect();
    if line.len() < 2 {
        return None;
    }
    let at = plane.xy(c.cross_at.0, c.cross_at.1);
    let rec = plane.xy(c.line.probe.0, c.line.probe.1);
    let mi = &c.near_road_mi;
    // Where the leg's own line crosses the map's track (director,
    // 2026-12-30: nearness is never enough).
    let mut crossings: Vec<((f64, f64), f64, f64)> = Vec::new();
    for track in tracks {
        let t: Vec<(f64, f64)> = track.iter().map(|q| plane.xy(q[0], q[1])).collect();
        for j in 1..t.len() {
            for i in 1..line.len() {
                if let Some((u, _)) =
                    super::geom::seg_intersect(line[i - 1], line[i], t[j - 1], t[j])
                {
                    let xy = (
                        line[i - 1].0 + u * (line[i].0 - line[i - 1].0),
                        line[i - 1].1 + u * (line[i].1 - line[i - 1].1),
                    );
                    let angle = super::geom::crossing_angle(
                        super::geom::heading(line[i - 1], line[i]),
                        super::geom::heading(t[j - 1], t[j]),
                    );
                    crossings.push((xy, mi[i - 1] + u * (mi[i] - mi[i - 1]), angle));
                }
            }
        }
    }
    nodes
        .iter()
        .filter_map(|q| {
            let xy = plane.xy(q[0], q[1]);
            let (on, _, _, _) = nearest_on(&line, xy);
            let from_rec = dist(xy, rec);
            let ok = on <= ON_CARRIAGEWAY_M
                && from_rec <= NODE_AT_RECORD_M
                && dist(xy, at) <= CARRIAGEWAY_RECORD_M;
            if !ok {
                return None;
            }
            let (to_hit, _, angle) = crossings
                .iter()
                .map(|(p, m, a)| (dist(*p, xy), *m, *a))
                .min_by(|a, b| {
                    node_fit_m(on, a.0, a.2)
                        .abs()
                        .total_cmp(&node_fit_m(on, b.0, b.2).abs())
                })?;
            trace_node("osm", &c.id, on, to_hit, angle);
            if node_fit_m(on, to_hit, angle).abs() > NODE_FIT_TOL_M {
                return None;
            }
            // The stop is the node's own place on the leg's line, not the
            // intersection: at tc:12603 that is nearer the real crossing.
            let (_, i, t, _) = nearest_on(&line, xy);
            let mile = mi[i] + t * (mi.get(i + 1).copied().unwrap_or(mi[i]) - mi[i]);
            Some(NodePlace {
                mile,
                on,
                from_rec,
                to_hit,
                angle,
            })
        })
        .min_by(|a, b| a.from_rec.total_cmp(&b.from_rec))
}

/// The level crossing node on this carriageway, at its crossing of the
/// record's track: `(metres from the carriageway, metres from that
/// crossing)` of the nearest such node.
fn node_on_carriageway(nodes: &[[f64; 2]], c: &CrossingOut) -> Option<(f64, f64)> {
    let plane = Plane::around(&c.near_road);
    let line: Vec<(f64, f64)> = c.near_road.iter().map(|q| plane.xy(q.0, q.1)).collect();
    let at = plane.xy(c.cross_at.0, c.cross_at.1);
    nodes
        .iter()
        .map(|q| {
            let xy = plane.xy(q[0], q[1]);
            (nearest_on(&line, xy).0, dist(xy, at))
        })
        .filter(|(on, near)| *on <= ON_CARRIAGEWAY_M && *near <= SAME_TRACK_CROSSING_M)
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Keep a record by the other carriageway of a divided road only where it
/// blocks that carriageway (a kept crossing on another leg) and
/// OpenStreetMap has a level crossing node on this one, at its crossing of
/// the record's track, within [`CARRIAGEWAY_RECORD_M`] of the record
/// (director's rule, 2026-12-30). Two sources still: the record and the
/// map.
pub fn confirm_other_carriageways(results: &mut BTreeMap<String, LegRail>, readings: &Readings) {
    let blocking: BTreeSet<String> = results
        .values()
        .flat_map(|r| r.crossings.iter())
        .filter(|c| !c.other_carriageway)
        .map(|c| c.id.clone())
        .collect();
    for r in results.values_mut() {
        let mut notes: Vec<(String, String)> = Vec::new();
        r.crossings.retain_mut(|c| {
            if !c.other_carriageway {
                return true;
            }
            let nodes = readings.level_nodes.get(&key(c.line.probe));
            let reading = nodes.map(|n| node_on_carriageway(n, c));
            // The other carriageway's rule first: where it holds, the
            // crossing stays where this carriageway meets the track.
            // Only where the map shows the road divided here (director,
            // 2026-12-30): two one-way ways of one road.
            let carriageway = !c.drawn_off
                && c.divided
                && blocking.contains(&c.id)
                && matches!(reading, Some(Some(_)));
            if !carriageway {
                // The track drawn off, not the road: the map's node at the
                // record places the crossing.
                let tracks = readings
                    .level_tracks
                    .get(&key(c.line.probe))
                    .map_or(&[][..], |t| &t[..]);
                if let Some(p) = nodes.and_then(|n| node_at_record(n, tracks, c)) {
                    c.at_mi = (p.mile * 100.0).round() / 100.0;
                    let derived = format!(
                        "position derived from the OpenStreetMap level crossing {:.0} m from \
                         the record and {:.0} m from the leg's line: the leg's line crosses the \
                         map's track {:.0} m from the node, at {:.0} degrees, since the federal \
                         track is drawn off here",
                        p.from_rec, p.on, p.to_hit, p.angle
                    );
                    c.matched = format!("{}; {derived}", c.matched);
                    notes.push((c.id.clone(), format!("{derived}|{:.2}", c.at_mi)));
                    return true;
                }
            }
            let why = if c.drawn_off {
                format!(
                    "the federal track is drawn off, and the leg's line does not cross the map's \
                     track through a level crossing within {NODE_AT_RECORD_M:.0} m of the record"
                )
            } else if !blocking.contains(&c.id) {
                "by the other carriageway, and it blocks neither".to_string()
            } else if !c.divided {
                "by the other carriageway, but the map shows no divided road here, and the leg's \
                 line does not cross the map's track by the record"
                    .to_string()
            } else {
                match reading {
                    None => "OpenStreetMap not read here yet (pass --fetch-osm-railway)".into(),
                    Some(Some((on, near))) => {
                        c.matched = format!(
                            "{}; it blocks the other carriageway, and OpenStreetMap has a level \
                             crossing on this one, {on:.0} m from its line and {near:.0} m from \
                             where it meets the record's track (read)",
                            c.matched
                        );
                        return true;
                    }
                    Some(None) => format!(
                        "by the other carriageway; OpenStreetMap has no level crossing on this \
                         one within {CARRIAGEWAY_RECORD_M:.0} m of the record"
                    ),
                }
            };
            notes.push((c.id.clone(), why));
            false
        });
        for (id, why) in notes {
            if let Some((note, mi)) = why.rsplit_once('|') {
                if let Some(row) = r.rows.iter_mut().find(|row| row.id == id) {
                    // The record is placed by the map's node, not as the
                    // other carriageway's.
                    let matched = row.reason.split("; by the other carriageway").next();
                    row.reason = format!("{}; {note}", matched.unwrap_or_default());
                    row.at_mi = mi.parse().unwrap_or(row.at_mi);
                }
                continue;
            }
            if let Some(row) = r
                .rows
                .iter_mut()
                .find(|row| row.id == id && row.verdict == "crossing")
            {
                row.verdict = "left off";
                row.reason = why;
            }
        }
    }
}
