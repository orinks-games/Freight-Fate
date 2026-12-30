//! How the road the leg's line follows meets a track at a level crossing
//! (director, 2026-12-30, the reviewer's batch 5 findings).
//!
//! A level crossing node is a road way and a rail way sharing a node. The
//! leg may drive another way at that place: an elevated expressway over
//! the track, with the level crossing on the surface road under it
//! (Westbank Expressway, fra:928816A), or a frontage road whose own node is
//! the crossing (I-35 at Austin, fra:765743N). So the place is read from
//! the ways the leg's line follows where it crosses the node's track:
//!
//! * the place is every `railway=level_crossing` node within
//!   [`PLACE_LINE_M`] of the leg's line, and the point where the line
//!   crosses that node's own rail ways nearest the node;
//! * a way follows the line there when it lies within [`super::follow::LINE_M`] of the
//!   line and within [`super::follow::PARALLEL_DEG`] of its heading at a sample within
//!   [`HIT_SPAN_M`] of that point (`follow.rs`; service and path ways never
//!   count, frontage roads and ramps do);
//! * each such way meets the track one way ([`Meets`]): through the node
//!   itself, through another level crossing node, or not at all where it
//!   crosses the track (a bridge, a tunnel, a layer, or no shared node). A
//!   way that ends before the track says nothing.
//!
//! The ways fold into one verdict for the place ([`Across`], one `next`
//! per way). Only at grade lets a crossing block; separated, or both kinds
//! at one place, keeps the record as a conflict (director, 2026-12-30:
//! "nothing blocks"). Where the line follows the way through the node
//! itself within [`super::follow::NODE_LINE_M`], that way is the leg's road
//! there, a frontage road or a ramp too (`weak.rs`).
//!
//! The result is kept in the readings file (`osm_state.rs`, `leg_across`),
//! so `rail-layer --check` runs offline.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::follow::{at_mile, RoadIndex, REACH_M, STEP_M};
use super::geom::{dist, seg_intersect, Plane};
use super::osm_cut::Cut;
use crate::world::layers::Route;

/// A level crossing node this close to the leg's line is a place to read:
/// the node-to-line bound of a row the map's node places
/// (`osm_state::ON_CARRIAGEWAY_M`), so every place a rule can weigh is
/// read.
pub const PLACE_LINE_M: f64 = 30.0;
/// The ways under the line this far either side of where it crosses the
/// track are the ways it follows across: two samples of [`STEP_M`] each
/// way, so a way that ends at the track still counts.
pub const HIT_SPAN_M: f64 = 10.0;
/// How far from the node the line's crossing of its track is looked for.
/// The bound the node's tracks are kept to (`osm_state::NODE_TRACK_REACH_M`).
pub const HIT_REACH_M: f64 = 150.0;

const M_PER_MI: f64 = 1609.344;

/// How one way the line follows meets the track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Meets {
    /// The way holds the place's level crossing node.
    Node,
    /// The way holds another level crossing node near the place: the other
    /// carriageway of a divided road.
    OtherNode,
    /// The way crosses the track tagged `bridge`.
    Bridge,
    /// The way crosses the track tagged `tunnel`.
    Tunnel,
    /// The way crosses the track on a `layer` other than the ground.
    Layer,
    /// The way crosses the track with no node shared and no tag saying why.
    NoSharedNode,
}

impl Meets {
    pub fn separated(self) -> bool {
        !matches!(self, Meets::Node | Meets::OtherNode)
    }

    pub fn name(self) -> &'static str {
        match self {
            Meets::Node => "node",
            Meets::OtherNode => "other_node",
            Meets::Bridge => "bridge",
            Meets::Tunnel => "tunnel",
            Meets::Layer => "layer",
            Meets::NoSharedNode => "no_shared_node",
        }
    }
}

/// What the ways the line follows across the track say of the place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Across {
    /// No followed way reaches the track.
    #[default]
    Unknown,
    /// Every followed way meets the track at a level crossing node.
    AtGrade,
    /// Every followed way crosses the track with no node shared.
    Separated,
    /// The line follows ways of both kinds: nothing blocks.
    Both,
}

impl Across {
    /// The verdict once one more followed way is weighed.
    pub fn next(self, way: Meets) -> Self {
        match (self, way.separated()) {
            (Across::Unknown | Across::AtGrade, false) => Across::AtGrade,
            (Across::Unknown | Across::Separated, true) => Across::Separated,
            (Across::AtGrade, true) | (Across::Separated, false) | (Across::Both, _) => {
                Across::Both
            }
        }
    }

    /// The conflict a blocking record here is kept as, if any.
    pub fn conflict(self) -> Option<&'static str> {
        match self {
            Across::Separated => Some("followed_way_separated"),
            Across::Both => Some("followed_way_both"),
            Across::AtGrade | Across::Unknown => None,
        }
    }
}

/// One way the line follows across the track.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AcrossWay {
    /// `[ref, name]`.
    pub road: [String; 2],
    pub highway: String,
    pub meets: Meets,
    /// The mean distance from the line's samples to the way, and the metres
    /// the line follows it, within [`REACH_M`] of the crossing of the track.
    pub mean_m: f64,
    pub len_m: f64,
}

/// One level crossing node the leg's line passes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AcrossPlace {
    /// The node, as the cut gives it.
    pub node: [f64; 2],
    /// The leg's mile where its line crosses the node's track.
    pub mi: f64,
    /// Metres from the node to the leg's line.
    pub line_m: f64,
    pub across: Across,
    pub ways: Vec<AcrossWay>,
}

impl AcrossPlace {
    /// The way through the node itself, where the line follows one.
    pub fn node_way(&self) -> Option<&AcrossWay> {
        self.ways.iter().find(|w| w.meets == Meets::Node)
    }
}

/// One leg's places, by mile.
pub type Acrosses = Vec<AcrossPlace>;

/// The place of a node, where one was read within `m` metres of it.
pub fn place_at(places: &[AcrossPlace], at: (f64, f64), m: f64) -> Option<&AcrossPlace> {
    let plane = Plane::around(&[at]);
    let here = plane.xy(at.0, at.1);
    places
        .iter()
        .map(|p| (dist(plane.xy(p.node[0], p.node[1]), here), p))
        .filter(|(d, _)| *d <= m)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, p)| p)
}

/// A crossing's place: the nearest node within
/// [`super::osm_state::NODE_AT_RECORD_M`] of its record whose track the
/// leg's line crosses within [`super::matching::SAME_PLACE_MI`] of the
/// crossing's mile.
pub fn place_of(places: &[AcrossPlace], record: (f64, f64), at_mi: f64) -> Option<&AcrossPlace> {
    let plane = Plane::around(&[record]);
    let here = plane.xy(record.0, record.1);
    places
        .iter()
        .filter(|p| (p.mi - at_mi).abs() <= super::matching::SAME_PLACE_MI)
        .map(|p| (dist(plane.xy(p.node[0], p.node[1]), here), p))
        .filter(|(d, _)| *d <= super::osm_state::NODE_AT_RECORD_M)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, p)| p)
}

fn round(x: f64, k: f64) -> f64 {
    (x * k).round() / k
}

/// Every level crossing node within [`PLACE_LINE_M`] of the leg's line and
/// how the ways the line follows meet its track. Places no followed way
/// reaches are left out.
pub fn read(route: &Route, cut: &Cut, index: &RoadIndex) -> Acrosses {
    let mut out = Acrosses::new();
    for (_, line_m, n) in super::follow::places(route, cut, PLACE_LINE_M) {
        if let Some(p) = read_place(route, cut, index, n, line_m) {
            out.push(p);
        }
    }
    out.sort_by(|a, b| {
        a.mi.total_cmp(&b.mi)
            .then(a.node[0].total_cmp(&b.node[0]))
            .then(a.node[1].total_cmp(&b.node[1]))
    });
    out.dedup();
    out
}

fn read_place(
    route: &Route,
    cut: &Cut,
    index: &RoadIndex,
    n: i64,
    line_m: f64,
) -> Option<AcrossPlace> {
    let at = cut.node(n)?;
    let plane = Plane::around(&[at]);
    let node = plane.xy(at.0, at.1);
    let tracks: Vec<Vec<(f64, f64)>> = cut
        .rail_lines_through(n, HIT_REACH_M)
        .into_iter()
        .map(|(t, _)| t.iter().map(|q| plane.xy(q[0], q[1])).collect())
        .collect();
    // The leg's line within reach of the node, with each point's mile.
    let (at_mi, ..) = route.project(at.0, at.1);
    let span = (HIT_REACH_M * 2.0) / M_PER_MI;
    let lo = route.cum_mi.partition_point(|&m| m < at_mi - span);
    let hi = route.cum_mi.partition_point(|&m| m <= at_mi + span);
    let lo = lo.saturating_sub(1);
    let hi = (hi + 1).min(route.points.len());
    let line: Vec<(f64, f64)> = route.points[lo..hi]
        .iter()
        .map(|p| plane.xy(p.0, p.1))
        .collect();
    let miles = &route.cum_mi[lo..hi];
    // Where the line crosses the node's tracks, nearest the node.
    let mut hit: Option<(f64, f64)> = None;
    for t in &tracks {
        for j in 1..t.len() {
            for i in 1..line.len() {
                if let Some((u, _)) = seg_intersect(line[i - 1], line[i], t[j - 1], t[j]) {
                    let xy = (
                        line[i - 1].0 + u * (line[i].0 - line[i - 1].0),
                        line[i - 1].1 + u * (line[i].1 - line[i - 1].1),
                    );
                    let d = dist(xy, node);
                    let mi = miles[i - 1] + u * (miles[i] - miles[i - 1]);
                    if d <= HIT_REACH_M && hit.is_none_or(|h| d < h.0) {
                        hit = Some((d, mi));
                    }
                }
            }
        }
    }
    let (_, hit_mi) = hit?;
    // The ways under the line where it crosses the track.
    let steps = (HIT_SPAN_M / STEP_M) as i64;
    let mut under: BTreeSet<u32> = BTreeSet::new();
    for k in -steps..=steps {
        let mi = hit_mi + k as f64 * STEP_M / M_PER_MI;
        if let Some((p, h)) = at_mile(route, &plane, mi) {
            under.extend(index.with_line(&plane, p, h).into_iter().map(|(i, _)| i));
        }
    }
    let others: BTreeSet<i64> = cut
        .level_crossings_near(at.0, at.1, HIT_REACH_M)
        .into_iter()
        .filter(|&o| o != n)
        .collect();
    let mut ways = Vec::new();
    let mut across = Across::Unknown;
    for i in under {
        let r = index.road(i);
        let pts: Vec<(f64, f64)> = r.pts.iter().map(|q| plane.xy(q.0, q.1)).collect();
        let crosses = tracks.iter().any(|t| {
            (1..t.len()).any(|j| {
                (1..pts.len()).any(|k| seg_intersect(pts[k - 1], pts[k], t[j - 1], t[j]).is_some())
            })
        });
        let meets = if r.nodes.contains(&n) {
            Meets::Node
        } else if r.nodes.iter().any(|x| others.contains(x)) {
            Meets::OtherNode
        } else if !crosses {
            continue;
        } else {
            match r.level.as_str() {
                "bridge" => Meets::Bridge,
                "tunnel" => Meets::Tunnel,
                "layer" => Meets::Layer,
                _ => Meets::NoSharedNode,
            }
        };
        let (mean_m, len_m) = follow_of(route, &plane, index, hit_mi, i);
        across = across.next(meets);
        ways.push(AcrossWay {
            road: r.road.clone(),
            highway: r.highway.clone(),
            meets,
            mean_m: round(mean_m, 10.0),
            len_m,
        });
    }
    if across == Across::Unknown {
        return None;
    }
    Some(AcrossPlace {
        node: [at.0, at.1],
        mi: round(hit_mi, 100.0),
        line_m: round(line_m, 10.0),
        across,
        ways,
    })
}

/// The mean distance from the line to way `i` and the metres the line
/// follows it, within [`REACH_M`] of mile `at_mi`.
fn follow_of(route: &Route, plane: &Plane, index: &RoadIndex, at_mi: f64, i: u32) -> (f64, f64) {
    let steps = (REACH_M / STEP_M) as i64;
    let (mut n, mut sum) = (0u32, 0.0);
    for k in -steps..=steps {
        let mi = at_mi + k as f64 * STEP_M / M_PER_MI;
        if mi < 0.0 || mi > route.total_mi() {
            continue;
        }
        let Some((p, h)) = at_mile(route, plane, mi) else {
            continue;
        };
        if let Some((_, d)) = index.with_line(plane, p, h).into_iter().find(|w| w.0 == i) {
            n += 1;
            sum += d;
        }
    }
    let len = f64::from(n) * STEP_M;
    (if n > 0 { sum / f64::from(n) } else { 0.0 }, len)
}

/// For the reports: a place and its ways on one line.
pub fn describe(p: &AcrossPlace) -> String {
    let ways: Vec<String> = p
        .ways
        .iter()
        .map(|w| {
            format!(
                "{}/{} {} {} mean {:.1} m over {:.0} m",
                w.road[0],
                w.road[1],
                w.highway,
                w.meets.name(),
                w.mean_m,
                w.len_m
            )
        })
        .collect();
    format!(
        "{:?} at mile {:.2}, node {:.1} m from the line: {}",
        p.across,
        p.mi,
        p.line_m,
        ways.join("; ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use Across::*;
    use Meets::*;

    /// Every transition of the place's verdict.
    #[test]
    fn the_place_verdict_moves_only_by_next() {
        let table = [
            (Unknown, Node, AtGrade),
            (Unknown, OtherNode, AtGrade),
            (Unknown, Bridge, Separated),
            (Unknown, Tunnel, Separated),
            (Unknown, Layer, Separated),
            (Unknown, NoSharedNode, Separated),
            (AtGrade, Node, AtGrade),
            (AtGrade, OtherNode, AtGrade),
            (AtGrade, Bridge, Both),
            (AtGrade, NoSharedNode, Both),
            (Separated, Bridge, Separated),
            (Separated, NoSharedNode, Separated),
            (Separated, Node, Both),
            (Separated, OtherNode, Both),
            (Both, Node, Both),
            (Both, Bridge, Both),
        ];
        for (from, way, to) in table {
            assert_eq!(from.next(way), to, "{from:?} + {way:?}");
        }
    }

    #[test]
    fn a_separated_place_keeps_its_record_as_a_conflict() {
        assert_eq!(Separated.conflict(), Some("followed_way_separated"));
        assert_eq!(Both.conflict(), Some("followed_way_both"));
        assert_eq!(AtGrade.conflict(), None);
    }
}
