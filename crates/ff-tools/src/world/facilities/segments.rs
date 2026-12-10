//! A routed path as the streets a driver hears: same-road runs merged, turn
//! cues and angles read off the path's bearings, and a speed per street.
//! Ported from `collapse_segments` and its helpers in the Python
//! `build_local_geometry.py`; the wording and the constants are that tool's.

use ff_core::pyfmt::round_py_n;

use super::common::haversine_mi;
use super::street_chain::StreetDetail;
use super::street_cost::street_stem;
use crate::pyjson::{Object, Value};

/// What to call a road the map has no name for. A service way really is a
/// service road and an unnamed residential street really is a side street;
/// the article is part of the label because every cue interpolates it
/// ("Turn right onto a service road.").
pub const UNNAMED_SERVICE: &str = "a service road";
pub const UNNAMED_STREET: &str = "a side street";
/// Every label that stands in for a name. The third is the wording retired
/// on 2026-08-25, still present in rows baked before then.
const GENERIC_ROADS: [&str; 3] = [UNNAMED_SERVICE, UNNAMED_STREET, "unnamed public road"];
/// A `*_link` way with no name of its own: the slip lane inside a junction.
/// It is never spoken; its length joins the street it leaves.
pub const JUNCTION_LINK: &str = "<junction link>";
/// The most streets one chain speaks. A longer path keeps the streets at
/// the destination end (owner ruling 2026-09-17).
pub const MAX_SPOKEN_SEGMENTS: usize = 8;
/// A junction counts as a turn once the heading swings this far; gentler
/// bends read "Continue onto".
pub(super) const TURN_MIN_DEG: f64 = 28.0;
/// Bearings are read this far out from the junction on each side, so a
/// node-dense kerb radius does not decide the whole manoeuvre.
pub(super) const TURN_LOOKOUT_MI: f64 = 0.04;

/// Does this label name a road, or merely describe one?
pub fn is_named(road: &str) -> bool {
    !road.is_empty() && !GENERIC_ROADS.contains(&road)
}

/// One edge of a path: its road label, length, and the way's posted limit
/// where the map tags one.
#[derive(Clone, Debug, PartialEq)]
pub struct RawEdge {
    pub road: String,
    pub miles: f64,
    pub mph: Option<f64>,
    /// READ: the edge is on a `junction=roundabout` (or `circular`) way.
    pub roundabout: bool,
}

/// One spoken street of a chain.
#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    pub road: String,
    /// Rounded to two places, never under 0.05.
    pub miles: f64,
    pub cue: String,
    pub speed_mph: f64,
    /// READ: the heading change onto this street, 0.0 where there is no
    /// corner (the first street, a near-straight name change).
    pub turn_deg: f64,
    /// The segment's edge span in the path, junction links included.
    pub first_edge: usize,
    pub end_edge: usize,
    /// Unrounded miles, and the miles a `maxspeed` tag covers.
    pub raw_miles: f64,
    pub read_miles: f64,
    /// The limit's provenance and the controls, once
    /// [`annotate`](super::street_chain::annotate) has filled them.
    pub detail: Option<StreetDetail>,
}

impl Segment {
    /// The segment as a row holds it, before the writer's cleaning.
    pub fn to_value(&self) -> Value {
        let mut out = Object::new();
        out.insert("road", self.road.as_str().into());
        out.insert("miles", self.miles.into());
        out.insert("cue", self.cue.as_str().into());
        out.insert("speed_mph", self.speed_mph.into());
        out.insert("turn_deg", self.turn_deg.into());
        if let Some(detail) = &self.detail {
            detail.write_into(&mut out);
        }
        Value::Object(out)
    }
}

/// A run of edges on one road, before it is worded.
#[derive(Clone)]
struct Run {
    road: String,
    miles: f64,
    start_edge: usize,
    first_edge: usize,
    end_edge: usize,
    /// (posted mph, miles carrying it), in first-seen order.
    speed_miles: Vec<(f64, f64)>,
    /// Every edge of the run is on a roundabout.
    roundabout: bool,
}

pub(super) fn add_speed(speed_miles: &mut Vec<(f64, f64)>, mph: f64, miles: f64) {
    match speed_miles.iter_mut().find(|(have, _)| *have == mph) {
        Some(entry) => entry.1 += miles,
        None => speed_miles.push((mph, miles)),
    }
}

/// The posted limit covering the most miles (ties to the higher limit), or
/// the default where no way on the run carries one: 25 for a named street,
/// 15 for a road with no name of its own.
pub(super) fn resolve_speed(speed_miles: &[(f64, f64)], road: &str) -> f64 {
    let mut best: Option<(f64, f64)> = None;
    for &(mph, miles) in speed_miles {
        if best.is_none_or(|(b_mph, b_miles)| (miles, mph) > (b_miles, b_mph)) {
            best = Some((mph, miles));
        }
    }
    match best {
        Some((mph, _)) => mph,
        None if is_named(road) => 25.0,
        None => 15.0,
    }
}

/// The label without its trailing route ref: "Gateway Drive (US 2)" and
/// "Gateway Drive" are one street whose ways are tagged unevenly.
pub(super) fn street_name(road: &str) -> &str {
    match road.rfind(" (") {
        Some(at) if road.ends_with(')') => &road[..at],
        _ => road,
    }
}

fn join(first: &Run, second: &Run) -> Run {
    let keep = if first.miles >= second.miles {
        first
    } else {
        second
    };
    let mut speed_miles = Vec::new();
    for part in [first, second] {
        for &(mph, miles) in &part.speed_miles {
            add_speed(&mut speed_miles, mph, miles);
        }
    }
    Run {
        road: keep.road.clone(),
        miles: first.miles + second.miles,
        start_edge: first.start_edge,
        first_edge: first.first_edge,
        end_edge: second.end_edge,
        speed_miles,
        roundabout: first.roundabout && second.roundabout,
    }
}

fn same_street(a: &Run, b: &Run) -> bool {
    is_named(&a.road) && street_name(&a.road) == street_name(&b.road)
}

/// Join runs that are one street heard as several: neighbours with the same
/// street name become one run labelled as the longer; a nameless run between
/// two runs of one street, with no turn at either end, is a gap in that
/// street's name tag and is folded in. Without `coords` nothing is folded.
fn merge_same_street(mut runs: Vec<Run>, coords: Option<&[(f64, f64)]>) -> Vec<Run> {
    let straight_into = |runs: &[Run], i: usize| {
        coords.is_some_and(|c| {
            turn_geometry(
                c,
                runs[i].start_edge,
                runs[i - 1].start_edge,
                runs[i].end_edge,
            )
            .0
            .is_none()
        })
    };
    loop {
        if let Some(i) = (1..runs.len()).find(|&i| same_street(&runs[i - 1], &runs[i])) {
            let joined = join(&runs[i - 1], &runs[i]);
            runs.splice(i - 1..=i, [joined]);
            continue;
        }
        // "Northwest 36th Street" running straight on as "North 36th
        // Street" is one street whose quadrant changed: no "Continue onto".
        let quadrant = (1..runs.len()).find(|&i| {
            is_named(&runs[i - 1].road)
                && is_named(&runs[i].road)
                && street_stem(&runs[i - 1].road) == street_stem(&runs[i].road)
                && straight_into(&runs, i)
        });
        if let Some(i) = quadrant {
            let joined = join(&runs[i - 1], &runs[i]);
            runs.splice(i - 1..=i, [joined]);
            continue;
        }
        // A piece between two runs of one street is that street: a gap in
        // its name tag or a ref-only way, or a differently named piece no
        // longer than the "now" distance with the truck straight at both
        // ends (a divided road's median crossing), each run straight through;
        // or a roundabout the truck leaves on the street it came in on, at
        // any length, since `junction=roundabout` is the reading.
        let gap = (1..runs.len().saturating_sub(1)).find(|&i| {
            same_street(&runs[i - 1], &runs[i + 1])
                && (runs[i].roundabout
                    || ((!is_named(&runs[i].road)
                        || ref_of(&runs[i].road, &runs[i - 1].road)
                        || runs[i].miles <= START_STUB_MI)
                        && straight_into(&runs, i)
                        && straight_into(&runs, i + 1)))
        });
        let Some(i) = gap else {
            return runs;
        };
        let mut folded = join(&runs[i - 1], &runs[i]);
        folded.road = runs[i - 1].road.clone();
        let joined = join(&folded, &runs[i + 1]);
        runs.splice(i - 1..=i + 1, [joined]);
    }
}

/// Is `label` only a route ref that `street` carries: "US 66 Hist" inside
/// "Central Avenue Northwest (US 66 Hist)"? A way tagged with the ref and no
/// name is a gap in that street's name tag, not another street.
fn ref_of(label: &str, street: &str) -> bool {
    let Some(refs) = street
        .strip_suffix(')')
        .and_then(|s| s.rfind(" (").map(|at| &s[at + 2..]))
    else {
        return false;
    };
    refs.split(';').any(|r| r.trim() == label)
}

/// A first street this short is heard as "Start on X. Then turn right now
/// onto Y.": the game says "now" for a turn this close (`TURN_NOW_MI` in
/// `driving_turns.rs`, 0.05 mile). A nameless one is the stub where the
/// ramp meets the street, and it joins the street after it.
pub const START_STUB_MI: f64 = 0.05;

/// Fold a nameless first run no longer than [`START_STUB_MI`] into the
/// street after it, so the chain starts where the ramp meets that street.
fn fold_start_stub(mut runs: Vec<Run>) -> Vec<Run> {
    if runs.len() > 1 && !is_named(&runs[0].road) && runs[0].miles <= START_STUB_MI {
        let mut joined = join(&runs[0], &runs[1]);
        joined.road = runs[1].road.clone();
        runs.splice(0..=1, [joined]);
    }
    runs
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Turn {
    Left,
    Right,
}

/// The heading change at a road-name boundary: the side, or `None` for
/// near-straight, and the angle turned through. `boundary` indexes the shared
/// junction node; each bearing is sampled [`TURN_LOOKOUT_MI`] along its road,
/// clamped to that road's own extent so a short next street cannot borrow the
/// manoeuvre after it. The angle is READ from the way geometry.
pub fn turn_geometry(
    coords: &[(f64, f64)],
    boundary: usize,
    prev_start: usize,
    next_end: usize,
) -> (Option<Turn>, f64) {
    let junction = coords[boundary];
    let before = point_along(coords, boundary, false, prev_start);
    let after = point_along(coords, boundary, true, next_end);
    if before == junction || after == junction {
        return (None, 0.0);
    }
    let inbound = bearing_deg(before, junction);
    let outbound = bearing_deg(junction, after);
    let delta = (outbound - inbound + 180.0).rem_euclid(360.0) - 180.0;
    if delta >= TURN_MIN_DEG {
        (Some(Turn::Right), delta.abs())
    } else if delta <= -TURN_MIN_DEG {
        (Some(Turn::Left), delta.abs())
    } else {
        (None, 0.0)
    }
}

/// The coordinate about [`TURN_LOOKOUT_MI`] from `coords[start]`, walking
/// forward or back, never past index `stop`.
fn point_along(coords: &[(f64, f64)], start: usize, forward: bool, stop: usize) -> (f64, f64) {
    let mut total = 0.0;
    let mut i = start;
    while i != stop && total < TURN_LOOKOUT_MI {
        let j = if forward {
            i + 1
        } else {
            match i.checked_sub(1) {
                Some(j) => j,
                None => break,
            }
        };
        if j >= coords.len() {
            break;
        }
        total += haversine_mi(coords[i].0, coords[i].1, coords[j].0, coords[j].1);
        i = j;
    }
    coords[i]
}

/// Initial great-circle bearing from `a` to `b`, degrees 0 to 360.
pub(super) fn bearing_deg(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (p1, p2) = (a.0.to_radians(), b.0.to_radians());
    let dlmb = (b.1 - a.1).to_radians();
    let x = dlmb.sin() * p2.cos();
    let y = p1.cos() * p2.sin() - p1.sin() * p2.cos() * dlmb.cos();
    x.atan2(y).to_degrees().rem_euclid(360.0)
}

/// Merge same-road edge runs into spoken segments.
///
/// `coords` is the node coordinate per path point (one more than `edges`).
/// With it each road-name boundary gets a side and an angle; without it the
/// cues stay directionless ("Turn onto"). A path with more than
/// `max_segments` streets keeps the LAST ones, since paths run from the city
/// to the facility, and the kept part is relabelled to start on its first
/// street. `None` keeps every street (a chain from a ramp terminal).
pub fn collapse_segments(
    edges: &[RawEdge],
    coords: Option<&[(f64, f64)]>,
    max_segments: Option<usize>,
) -> Vec<Segment> {
    collapse_segments_from(edges, coords, max_segments, true)
}

/// [`collapse_segments`], with `fold_start` false for a chain that starts on
/// a yard's own road (a departure): that first stretch is the yard, not the
/// stub where a ramp meets the street, and it stays its own segment.
pub fn collapse_segments_from(
    edges: &[RawEdge],
    coords: Option<&[(f64, f64)]>,
    max_segments: Option<usize>,
    fold_start: bool,
) -> Vec<Segment> {
    let mut runs: Vec<Run> = Vec::new();
    let mut lead_link_miles = 0.0;
    for (i, edge) in edges.iter().enumerate() {
        if edge.road == JUNCTION_LINK {
            match runs.last_mut() {
                Some(run) => {
                    run.miles += edge.miles;
                    run.end_edge = i + 1;
                }
                None => lead_link_miles += edge.miles,
            }
            continue;
        }
        match runs.last_mut() {
            Some(run) if run.road == edge.road => {
                run.miles += edge.miles;
                run.end_edge = i + 1;
                run.roundabout &= edge.roundabout;
            }
            _ => {
                runs.push(Run {
                    road: edge.road.clone(),
                    miles: edge.miles + lead_link_miles,
                    start_edge: i,
                    first_edge: if lead_link_miles != 0.0 { 0 } else { i },
                    end_edge: i + 1,
                    speed_miles: Vec::new(),
                    roundabout: edge.roundabout,
                });
                lead_link_miles = 0.0;
            }
        }
        if let (Some(mph), Some(run)) = (edge.mph, runs.last_mut()) {
            add_speed(&mut run.speed_miles, mph, edge.miles);
        }
    }
    let runs = merge_same_street(runs, coords);
    let runs = if fold_start {
        fold_start_stub(runs)
    } else {
        runs
    };
    let mut out: Vec<Segment> = Vec::with_capacity(runs.len());
    for (i, run) in runs.iter().enumerate() {
        let road = &run.road;
        let mut turn_deg = 0.0;
        let cue = if i == 0 {
            format!("Start on {road}.")
        } else {
            match coords {
                Some(c) => {
                    let (turn, deg) =
                        turn_geometry(c, run.start_edge, runs[i - 1].start_edge, run.end_edge);
                    turn_deg = deg;
                    match turn {
                        Some(Turn::Left) => format!("Turn left onto {road}."),
                        Some(Turn::Right) => format!("Turn right onto {road}."),
                        None => format!("Continue onto {road}."),
                    }
                }
                None => format!("Turn onto {road}."),
            }
        };
        out.push(Segment {
            road: road.clone(),
            miles: round_py_n(run.miles.max(0.05), 2),
            cue,
            speed_mph: resolve_speed(&run.speed_miles, road),
            turn_deg: round_py_n(turn_deg, 1),
            first_edge: run.first_edge,
            end_edge: run.end_edge,
            raw_miles: run.miles,
            read_miles: run.speed_miles.iter().map(|(_, miles)| miles).sum(),
            detail: None,
        });
    }
    if let Some(max) = max_segments {
        if out.len() > max {
            out.drain(..out.len() - max);
            if let Some(first) = out.first_mut() {
                first.cue = format!("Start on {}.", first.road);
                // The junction onto this street was cut off with the streets
                // before it, so its angle goes too.
                first.turn_deg = 0.0;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edge(road: &str, miles: f64) -> RawEdge {
        RawEdge {
            road: road.to_string(),
            miles,
            mph: None,
            roundabout: false,
        }
    }

    fn roads_miles(segments: &[Segment]) -> Vec<(&str, f64)> {
        segments
            .iter()
            .map(|s| (s.road.as_str(), s.miles))
            .collect()
    }

    fn roads(segments: &[Segment]) -> Vec<&str> {
        segments.iter().map(|s| s.road.as_str()).collect()
    }

    #[test]
    fn long_chain_keeps_the_streets_at_the_facility() {
        let edges: Vec<RawEdge> = (0..12).map(|i| edge(&format!("Street {i}"), 0.2)).collect();
        let kept = collapse_segments(&edges, None, Some(MAX_SPOKEN_SEGMENTS));
        let want: Vec<String> = (4..12).map(|i| format!("Street {i}")).collect();
        assert_eq!(roads(&kept), want);
        assert_eq!(kept[0].cue, "Start on Street 4.");
        assert_eq!(kept[0].turn_deg, 0.0);
        assert_eq!(kept[1].cue, "Turn onto Street 5.");
        // A chain from a ramp terminal is kept whole.
        assert_eq!(collapse_segments(&edges, None, None).len(), 12);
    }

    #[test]
    fn junction_link_joins_the_street_it_leaves() {
        let folded = collapse_segments(
            &[
                edge("Main Street", 0.5),
                edge(JUNCTION_LINK, 0.1),
                edge("Redwood Highway (US 101)", 1.0),
            ],
            None,
            Some(8),
        );
        assert_eq!(
            roads_miles(&folded),
            vec![("Main Street", 0.6), ("Redwood Highway (US 101)", 1.0)]
        );
        // At the very start there is no street behind it, so it joins the next.
        let lead = collapse_segments(
            &[edge(JUNCTION_LINK, 0.1), edge("Main Street", 0.5)],
            None,
            Some(8),
        );
        assert_eq!(roads_miles(&lead), vec![("Main Street", 0.6)]);
        assert_eq!((lead[0].first_edge, lead[0].end_edge), (0, 2));
    }

    #[test]
    fn one_street_under_several_refs_is_heard_once() {
        let one_street = collapse_segments(
            &[
                edge("Pine Street", 0.3),
                edge("Saint John Avenue (US 51 Bus)", 0.2),
                edge("Saint John Avenue", 0.1),
                edge("Saint John Avenue (TN 211)", 0.6),
                edge("West Main Street", 0.4),
            ],
            None,
            Some(8),
        );
        assert_eq!(
            roads_miles(&one_street),
            vec![
                ("Pine Street", 0.3),
                ("Saint John Avenue (TN 211)", 0.9),
                ("West Main Street", 0.4),
            ]
        );
    }

    #[test]
    fn nameless_gap_folds_only_when_the_road_runs_straight() {
        let east: Vec<(f64, f64)> = (0..4)
            .map(|i| (41.0, -87.0 + 0.005 * f64::from(i)))
            .collect();
        let gap = [
            edge("Main Street", 0.26),
            edge(UNNAMED_STREET, 0.26),
            edge("Main Street", 0.26),
        ];
        let straight = collapse_segments(&gap, Some(&east), Some(8));
        assert_eq!(roads(&straight), vec!["Main Street"]);
        let dogleg = [east[0], east[1], (41.005, east[1].1), (41.005, east[2].1)];
        let turned = collapse_segments(&gap, Some(&dogleg), Some(8));
        assert_eq!(
            roads(&turned),
            vec!["Main Street", UNNAMED_STREET, "Main Street"]
        );
        assert_eq!(turned[1].cue, "Turn left onto a side street.");
        assert_eq!(turned[1].turn_deg, 90.0);
        assert_eq!(turned[2].cue, "Turn right onto Main Street.");
        // Without coordinates there is no way to tell, so nothing is folded.
        assert_eq!(collapse_segments(&gap, None, Some(8)).len(), 3);
    }

    #[test]
    fn a_ref_only_way_inside_a_named_street_is_that_street() {
        let east: Vec<(f64, f64)> = (0..4)
            .map(|i| (35.08, -106.65 + 0.005 * f64::from(i)))
            .collect();
        let gap = [
            edge("Central Avenue Northwest (US 66 Hist)", 0.3),
            edge("US 66 Hist", 0.26),
            edge("Central Avenue Northwest (US 66 Hist)", 0.3),
        ];
        let folded = collapse_segments(&gap, Some(&east), None);
        assert_eq!(
            roads(&folded),
            vec!["Central Avenue Northwest (US 66 Hist)"]
        );
    }

    #[test]
    fn a_nameless_stub_at_the_start_joins_the_first_street() {
        let stub = collapse_segments(
            &[edge(UNNAMED_STREET, 0.04), edge("Clearbrook Road", 0.6)],
            None,
            None,
        );
        assert_eq!(roads_miles(&stub), vec![("Clearbrook Road", 0.64)]);
        assert_eq!(stub[0].cue, "Start on Clearbrook Road.");
        // A named first street is where the ramp really lands: kept.
        let named = collapse_segments(
            &[
                edge("South Canal Street", 0.04),
                edge("West Harrison Street", 0.6),
            ],
            None,
            None,
        );
        assert_eq!(named.len(), 2);
    }

    #[test]
    fn a_short_median_piece_straight_through_is_the_street() {
        // BC 11's divided carriageways, with the 0.04 mile median piece
        // tagged McCallum Road, all due east.
        let east: Vec<(f64, f64)> = [0.0, 0.004, 0.0048, 0.009]
            .iter()
            .map(|d| (49.05, -122.3 + d))
            .collect();
        let chain = [
            edge("Abbotsford-Mission Highway (BC 11)", 0.18),
            edge("McCallum Road", 0.04),
            edge("Abbotsford-Mission Highway (BC 11)", 0.2),
        ];
        let folded = collapse_segments(&chain, Some(&east), None);
        assert_eq!(roads(&folded), vec!["Abbotsford-Mission Highway (BC 11)"]);
        // A longer piece is a street of its own.
        let long = [
            chain[0].clone(),
            edge("McCallum Road", 0.06),
            chain[2].clone(),
        ];
        assert_eq!(collapse_segments(&long, Some(&east), None).len(), 3);
    }

    #[test]
    fn a_roundabout_left_on_the_same_street_is_that_street() {
        // Vye Road through the Riverside Roundabout: in, round, and out on
        // Vye Road again, however it bends.
        let coords = [
            (49.0, -122.3),
            (49.0, -122.29),
            (49.001, -122.289),
            (49.0, -122.288),
            (49.0, -122.28),
        ];
        let mut round = edge("Riverside Roundabout", 0.05);
        round.roundabout = true;
        let chain = [
            edge("Vye Road", 0.5),
            round.clone(),
            round,
            edge("Vye Road", 0.4),
        ];
        let folded = collapse_segments(&chain, Some(&coords), None);
        assert_eq!(roads(&folded), vec!["Vye Road"]);
        // Leaving on another street keeps the roundabout's own name.
        let mut away = chain.clone();
        away[3] = edge("Riverside Road", 0.4);
        assert_eq!(collapse_segments(&away, Some(&coords), None).len(), 3);
    }

    #[test]
    fn a_quadrant_change_straight_on_is_one_street() {
        let east: Vec<(f64, f64)> = (0..3)
            .map(|i| (41.0, -87.0 + 0.005 * f64::from(i)))
            .collect();
        let renamed = [
            edge("Northwest 36th Street", 0.4),
            edge("North 36th Street", 0.26),
        ];
        let straight = collapse_segments(&renamed, Some(&east), None);
        assert_eq!(roads(&straight), vec!["Northwest 36th Street"]);
        // Turning onto the other quadrant's street is still a turn.
        let corner = [east[0], east[1], (41.005, east[1].1)];
        let turned = collapse_segments(&renamed, Some(&corner), None);
        assert_eq!(turned.len(), 2);
        assert_eq!(turned[1].cue, "Turn left onto North 36th Street.");
    }

    #[test]
    fn speed_is_the_limit_covering_the_most_miles() {
        let posted = |miles: f64, mph: Option<f64>| RawEdge {
            road: "Dock Road".to_string(),
            miles,
            mph,
            roundabout: false,
        };
        let seg = collapse_segments(
            &[
                posted(0.2, Some(30.0)),
                posted(0.5, Some(40.0)),
                posted(0.4, None),
            ],
            None,
            Some(8),
        );
        assert_eq!(seg[0].speed_mph, 40.0);
        assert!((seg[0].read_miles - 0.7).abs() < 1e-12);
        assert!((seg[0].raw_miles - 1.1).abs() < 1e-12);
        // A tie goes to the higher limit.
        let tie = collapse_segments(
            &[posted(0.3, Some(30.0)), posted(0.3, Some(45.0))],
            None,
            None,
        );
        assert_eq!(tie[0].speed_mph, 45.0);
        // No reading: 25 for a named street, 15 for a described one.
        assert_eq!(
            collapse_segments(&[edge("Dock Road", 0.3)], None, None)[0].speed_mph,
            25.0
        );
        assert_eq!(
            collapse_segments(&[edge(UNNAMED_SERVICE, 0.3)], None, None)[0].speed_mph,
            15.0
        );
    }

    #[test]
    fn a_short_street_is_never_under_a_twentieth_of_a_mile() {
        let seg = collapse_segments(&[edge("Dock Road", 0.012)], None, None);
        assert_eq!(seg[0].miles, 0.05);
    }
}
