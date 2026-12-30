//! The road rule (director, 2026-12-30, after the review of batch 1).
//! A crossing's road agrees by either of two tests.
//!
//! - By text: the row names the leg's own road at that mile, with a level
//!   crossing node within 60 m. A variant of the leg's route ("US Route
//!   14B" on a US 14 leg, Business, Alt, Truck) or a name the leg carries
//!   only through the 0.2-mile slack across a gap in its way list is not a
//!   text match.
//! - By the map: the leg's line passes a level crossing node within
//!   [`ON_CARRIAGEWAY_M`]; that node lies on a road way carrying the leg's
//!   ref or name at that mile, never a frontage or service way; and a
//!   counted national inventory row at grade lies within [`MAP_ROW_NODE_M`]
//!   of the node. The row's road text then does not matter; where it
//!   disagrees, `matched` names the disagreement.
//!
//! Everything else holds either way: the leg's line crosses the track, the
//! line carries trains, the motorway rule.

use super::geom::{dist, Plane};
use super::matching::{CrossingOut, LegRail};
use super::osm_state::{carries_trains, NodeWays, ON_CARRIAGEWAY_M};
use super::roads::{
    is_frontage, parse_refs, parse_refs_ca, way_matches_in, RoadAt, RoadMatch, RouteRef,
};

/// The reviewer's reach (2026-12-30): a row this close to a level
/// crossing node is that crossing's row.
pub const MAP_ROW_NODE_M: f64 = 15.0;

/// A crossing kept for the map's test.
#[derive(Debug, Clone, PartialEq)]
pub struct Weak {
    /// `by_map`.
    pub kind: &'static str,
    pub parent: Option<RouteRef>,
    pub row_ref: String,
    pub row_name: String,
}

/// The leg's route that a row's kind or lettered variant belongs to.
pub fn variant_of(
    road: &RoadAt,
    row_ref: &str,
    row_name: &str,
    canadian: bool,
) -> Option<RouteRef> {
    let parse = if canadian { parse_refs_ca } else { parse_refs };
    let mut theirs = parse(row_ref);
    theirs.extend(parse(row_name));
    if is_frontage(row_ref) || is_frontage(row_name) {
        return None;
    }
    theirs
        .into_iter()
        .filter(|r| !r.modifier.is_empty())
        .map(|r| RouteRef {
            modifier: String::new(),
            ..r
        })
        .find(|p| road.refs.contains(p))
}

/// Whether a match came only through a slack name.
pub fn by_slack(m: &RoadMatch, road: &RoadAt) -> bool {
    matches!(m, RoadMatch::Name(n) if road.slack_names.contains(n))
}

fn metres(plane: &Plane, a: (f64, f64), b: (f64, f64)) -> f64 {
    dist(plane.xy(a.0, a.1), plane.xy(b.0, b.1))
}

/// The leg's line nearest a point, in metres.
fn line_off(plane: &Plane, line: &[(f64, f64)], p: (f64, f64)) -> f64 {
    let xy: Vec<(f64, f64)> = line.iter().map(|q| plane.xy(q.0, q.1)).collect();
    let p = plane.xy(p.0, p.1);
    if xy.len() < 2 {
        return xy.first().map_or(f64::INFINITY, |q| dist(*q, p));
    }
    super::geom::nearest_on(&xy, p).0
}

/// What the map's test found for one row.
#[derive(Debug, Clone, PartialEq)]
pub enum MapTest {
    /// The node, the row's distance to it, the leg line's, and the way.
    Yes {
        row_m: f64,
        line_m: f64,
        way: String,
    },
    No(String),
}

/// The map's test for one crossing: a node within [`MAP_ROW_NODE_M`] of
/// the row, within [`ON_CARRIAGEWAY_M`] of the leg's line, on a way that
/// carries the leg's road (its own ways' refs or names, not the slack's).
pub fn map_test(c: &CrossingOut, leg: &RoadAt, nodes: &[NodeWays]) -> MapTest {
    let canadian = c.id.starts_with("tc:");
    let row = c.line.probe;
    let plane = Plane::around(&[row]);
    let mut own = leg.clone();
    own.names.retain(|n| !leg.slack_names.contains(n));
    let mut why = "no level crossing node within 15 m of the row".to_string();
    let mut best: Option<(f64, f64, String)> = None;
    for n in nodes {
        let at = (n.at[0], n.at[1]);
        let row_m = metres(&plane, row, at);
        if row_m > MAP_ROW_NODE_M {
            continue;
        }
        let line_m = line_off(&plane, &c.near_road, at);
        if line_m > ON_CARRIAGEWAY_M {
            why = format!("the map's level crossing {row_m:.0} m from the row lies {line_m:.0} m off the leg's line");
            continue;
        }
        let way = n
            .roads
            .iter()
            .filter(|r| !is_frontage(&r[0]) && !is_frontage(&r[1]))
            .find(|r| {
                way_matches_in(&own, &r[0], &r[1], canadian).matched()
                    // The leg's line runs through the node on a variant of
                    // its own route ("I 25 Business" on an I-25 leg): the
                    // leg drives the variant, its way list just says the
                    // parent.
                    || parse_refs(&r[0])
                        .iter()
                        .filter(|q| !q.modifier.is_empty())
                        .any(|q| {
                            own.refs.contains(&RouteRef {
                                modifier: String::new(),
                                ..q.clone()
                            })
                        })
            });
        match way {
            Some(r) => {
                if best.as_ref().is_none_or(|b| row_m < b.0) {
                    best = Some((row_m, line_m, format!("{}/{}", r[0], r[1])));
                }
            }
            None => {
                let names: Vec<String> = n
                    .roads
                    .iter()
                    .map(|r| format!("{}/{}", r[0], r[1]))
                    .collect();
                why = format!(
                    "the map's level crossing {row_m:.0} m from the row is on [{}], not the leg's road",
                    names.join("; ")
                );
            }
        }
    }
    match best {
        Some((row_m, line_m, way)) => MapTest::Yes { row_m, line_m, way },
        None => MapTest::No(why),
    }
}

/// Settle every crossing kept for the map's test on one leg, and print the
/// row-to-node distance of every crossing that blocks.
pub fn settle(
    leg: &str,
    result: &mut LegRail,
    road_at: &dyn Fn(f64) -> Option<RoadAt>,
    nodes_of: &dyn Fn((f64, f64)) -> Vec<NodeWays>,
) {
    let mut drop: Vec<String> = Vec::new();
    for c in result.crossings.iter_mut() {
        let nodes = nodes_of(c.line.probe);
        let Some(w) = c.weak.clone() else {
            if super::osm_state::needs_level_node(&c.id) && carries_trains(&c.line) {
                let plane = Plane::around(&[c.line.probe]);
                let d = nodes
                    .iter()
                    .map(|n| metres(&plane, c.line.probe, (n.at[0], n.at[1])))
                    .min_by(f64::total_cmp);
                if let Some(d) = d {
                    println!("ROWNODE\ttext\t{leg}\t{}\t{d:.1}", c.id);
                }
            }
            continue;
        };
        let test = road_at(c.at_mi).map(|at| map_test(c, &at, &nodes));
        let row = result
            .rows
            .iter_mut()
            .find(|r| r.id == c.id && r.verdict == "crossing");
        match test {
            Some(MapTest::Yes { row_m, line_m, way }) if carries_trains(&c.line) => {
                println!("ROWNODE\tmap\t{leg}\t{}\t{row_m:.1}\t{line_m:.1}", c.id);
                let note = format!(
                    "by the map: its level crossing, {row_m:.0} m from the row and {line_m:.0} m \
                     from the leg's line, is on {way}; road_text_disagrees: {}",
                    c.matched
                );
                c.matched = note.clone();
                if let Some(row) = row {
                    row.reason = note;
                }
                let _ = &w;
            }
            other => {
                let why = match other {
                    Some(MapTest::No(why)) => why,
                    Some(MapTest::Yes { .. }) => "the line carries no counted trains".into(),
                    None => "the leg's road is not known here".into(),
                };
                if let Some(row) = row {
                    row.verdict = "left off";
                    row.reason = format!(
                        "on another road by its text ({}); by the map, {why}",
                        c.matched
                    );
                }
                drop.push(c.id.clone());
            }
        }
    }
    result
        .crossings
        .retain(|c| !(c.weak.is_some() && drop.contains(&c.id)));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pierre: "US Route 14B" is a variant of the leg's US 14, so it is no
    /// text match; the map's test decides.
    #[test]
    fn a_variant_is_no_text_match() {
        let mut at = RoadAt::default();
        at.add_ref_text("US-14");
        assert!(
            !super::super::roads::road_matches_in(&at, "US Route 14B", "US 14B", false).matched()
        );
        assert_eq!(
            variant_of(&at, "US Route 14B", "US 14B", false).map(|p| p.to_string()),
            Some("US-14".into())
        );
    }

    /// Casper: a name the leg carries only through the slack is no text
    /// match.
    #[test]
    fn a_slack_name_is_no_text_match() {
        let mut at = RoadAt::default();
        at.add_ref_text("I-25");
        at.add_name("Bryan Stock Trail");
        at.slack_names
            .insert(super::super::roads::fold_name("Bryan Stock Trail"));
        let m = super::super::roads::road_matches_in(&at, "L", "BRYAN STOCK TRAIL", false);
        assert!(by_slack(&m, &at));
    }
}
