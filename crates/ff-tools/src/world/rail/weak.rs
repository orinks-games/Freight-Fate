//! The road rule (director, 2026-12-30, after the review of batch 1).
//! A crossing's road agrees by either of two tests.
//!
//! - By text: the row names the leg's own road at that mile, with a level
//!   crossing node within 60 m. A variant of the leg's route ("US Route
//!   14B" on a US 14 leg, Business, Alt, Truck) or a name the leg carries
//!   only through the 0.2-mile slack across a gap in its way list is not a
//!   text match.
//! - By the map: the leg's line passes a level crossing node within
//!   [`MAP_NODE_LINE_M`]; that node lies on a road way carrying the leg's
//!   ref or name at that mile, never a frontage or service way, or on the
//!   way the leg's line follows across the track there, a frontage road
//!   or a ramp too (`across.rs`, `road_holds_node`); and a counted national
//!   inventory row at grade lies within [`MAP_ROW_NODE_M`] of the node. The
//!   row's road text then does not matter; where it disagrees, `matched`
//!   names the disagreement.
//!
//! Everything else holds either way: the leg's line crosses the track, the
//! line carries trains, the motorway rule.

use super::across::AcrossPlace;
use super::geom::{dist, Plane};
use super::matching::{CrossingOut, LegRail};
use super::osm_state::{carries_trains, NodeWays};
use super::roads::{
    is_frontage, parse_refs, parse_refs_ca, road_matches_in, way_matches_in, RoadAt, RoadMatch,
    RouteRef,
};

/// The reviewer's reach (2026-12-30): a row this close to a level
/// crossing node is that crossing's row.
pub const MAP_ROW_NODE_M: f64 = 15.0;
/// The farthest a linked node may lie from the row's own track: the
/// reviewer measured every real link 0 to 12 m from its own track, and
/// the false one at Childress 106 m (review of a00ea350).
pub const LINKED_TRACK_M: f64 = 15.0;

/// The map's level crossing node lies this close to the leg's line
/// (director, 2026-12-30, the reviewer's batch 5 findings: the follow's
/// own bound, [`super::follow::NODE_LINE_M`], was 30 m here). At Westbank
/// the surface road's node lay 16 and 24 m off the two legs' line on the
/// expressway above it.
pub const MAP_NODE_LINE_M: f64 = super::follow::NODE_LINE_M;

/// A crossing kept for the map's test.
#[derive(Debug, Clone, PartialEq)]
pub struct Weak {
    /// `by_map`.
    pub kind: &'static str,
    pub parent: Option<RouteRef>,
    pub row_ref: String,
    pub row_name: String,
    /// The federal track does not reach the leg's line: the crossing stands
    /// where the map's node is.
    pub placed_by_node: bool,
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

/// The guard on a variant (director, 2026-12-30): where the node's way
/// carries only a variant of the leg's route, the leg's line must run
/// through the crossing on that way. CALIBRATED on the batch 1 review
/// (every crossing a variant attached, all confirmed real by the
/// reviewer, against the two I-25 frontage rows that must stay off). The
/// largest distance between the leg's line and the way over 200 m each
/// side does not separate them: real variants reach 106 to 199 m where the
/// leg turns off the business route near the crossing, the frontage roads
/// 17 and 25 m. The node's own distance from the leg's line does: real
/// variants 0.0 to 12.8 m, the frontage nodes 16.8 and 24.2 m. So a
/// variant counts only with its node within this of the leg's line. The
/// gap is narrow and the sample small; each batch report lists every
/// variant with both figures.
pub const VARIANT_NODE_M: f64 = 15.0;
/// The span the follow distance is reported over.
pub const FOLLOW_SPAN_M: f64 = 200.0;

/// What the map's test found for one row.
#[derive(Debug, Clone, PartialEq)]
pub enum MapTest {
    Yes {
        row_m: f64,
        line_m: f64,
        way: String,
        /// `road` (the leg's ref or name), `variant` or `name_by_slack`.
        kind: &'static str,
        /// The leg's mile at the node.
        mile: f64,
        /// For a variant, the follow distance; otherwise 0.
        follow_m: f64,
    },
    No(String),
}

fn xy_line(plane: &Plane, l: &[[f64; 2]]) -> Vec<(f64, f64)> {
    l.iter().map(|q| plane.xy(q[0], q[1])).collect()
}

/// The largest distance between the leg's line and a way, both cut to
/// [`FOLLOW_SPAN_M`] of the node, each measured against the other.
pub fn follow_m(leg: &[(f64, f64)], way: &[(f64, f64)], node: (f64, f64)) -> f64 {
    if leg.len() < 2 || way.len() < 2 {
        return f64::INFINITY;
    }
    let span = std::env::var("RAIL_FOLLOW_SPAN_M")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(FOLLOW_SPAN_M);
    // Points every 5 m, so a long straight piece is measured along its
    // length and not only at its ends.
    let dense = |l: &[(f64, f64)]| -> Vec<(f64, f64)> {
        let mut out = Vec::new();
        for w in l.windows(2) {
            let d = dist(w[0], w[1]);
            let k = (d / 5.0).ceil().max(1.0) as usize;
            for j in 0..k {
                let t = j as f64 / k as f64;
                out.push((
                    w[0].0 + t * (w[1].0 - w[0].0),
                    w[0].1 + t * (w[1].1 - w[0].1),
                ));
            }
        }
        if let Some(p) = l.last() {
            out.push(*p);
        }
        out
    };
    let near = |l: &[(f64, f64)]| -> Vec<(f64, f64)> {
        dense(l)
            .into_iter()
            .filter(|p| dist(*p, node) <= span)
            .collect()
    };
    let a = near(leg);
    let b = near(way);
    let one = |pts: &[(f64, f64)], other: &[(f64, f64)]| {
        pts.iter()
            .map(|p| super::geom::nearest_on(other, *p).0)
            .fold(0.0_f64, f64::max)
    };
    one(&a, way).max(one(&b, leg))
}

fn label(r: &[String; 2]) -> String {
    format!("{}/{}", r[0], r[1])
}

/// The words of a road's text that name it: route numbers without leading
/// zeros, ordinals as figures, and names, leaving out words any road
/// carries (street, county, southbound, frontage). `US0084` gives `84`,
/// `NINTH ST` gives `9TH`, `Buffalo Street` gives `BUFFALO`.
pub fn name_words(text: &str) -> Vec<String> {
    const COMMON: &[&str] = &[
        "US",
        "SR",
        "SH",
        "ST",
        "STREET",
        "AVE",
        "AVENUE",
        "RD",
        "ROAD",
        "DR",
        "DRIVE",
        "BLVD",
        "BOULEVARD",
        "HWY",
        "HIGHWAY",
        "CITY",
        "CTY",
        "COUNTY",
        "CO",
        "CR",
        "LS",
        "LOCAL",
        "PUBLIC",
        "N",
        "S",
        "E",
        "W",
        "NE",
        "NW",
        "SE",
        "SW",
        "NORTH",
        "SOUTH",
        "EAST",
        "WEST",
        "NORTHEAST",
        "NORTHWEST",
        "SOUTHEAST",
        "SOUTHWEST",
        "NORTHBOUND",
        "SOUTHBOUND",
        "EASTBOUND",
        "WESTBOUND",
        "FRONTAGE",
        "SERVICE",
        "ACCESS",
        "LN",
        "LANE",
        "WAY",
        "PKWY",
        "PARKWAY",
        "THE",
        "OF",
        "AND",
        "TH",
        "TBD",
        "NOT",
        "YET",
        "REPORTED",
        "BY",
        "STATE",
        "ILL",
        "IH",
        "I",
        "SH",
        "FM",
        "RR",
        "TRAIL",
        "PL",
        "PLACE",
        "CT",
        "COURT",
    ];
    const ORDINALS: &[(&str, &str)] = &[
        ("FIRST", "1ST"),
        ("SECOND", "2ND"),
        ("THIRD", "3RD"),
        ("FOURTH", "4TH"),
        ("FIFTH", "5TH"),
        ("SIXTH", "6TH"),
        ("SEVENTH", "7TH"),
        ("EIGHTH", "8TH"),
        ("NINTH", "9TH"),
        ("TENTH", "10TH"),
    ];
    let mut out = Vec::new();
    for raw in text
        .to_uppercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
    {
        if raw.is_empty() {
            continue;
        }
        // A route number glued to its letters, `US0084` or `ILL146`.
        let digits_at = raw.find(|c: char| c.is_ascii_digit());
        let is_ordinal = raw.ends_with("ST")
            || raw.ends_with("ND")
            || raw.ends_with("RD")
            || raw.ends_with("TH");
        let pieces: Vec<String> = match digits_at {
            Some(0) if is_ordinal => vec![raw.to_string()],
            Some(0) => vec![raw.trim_start_matches('0').to_string()],
            Some(k) if raw[k..].chars().all(|c| c.is_ascii_digit()) => {
                vec![
                    raw[..k].to_string(),
                    raw[k..].trim_start_matches('0').to_string(),
                ]
            }
            _ => vec![raw.to_string()],
        };
        for w in pieces {
            let w = ORDINALS
                .iter()
                .find(|(a, _)| *a == w)
                .map_or(w.clone(), |(_, b)| b.to_string());
            if w.is_empty()
                || COMMON.contains(&w.as_str())
                || (w.len() < 3 && !w.starts_with(|c: char| c.is_ascii_digit()))
            {
                continue;
            }
            out.push(w);
        }
    }
    out.sort();
    out.dedup();
    out
}

/// The map's test for one crossing (module docs).
pub fn map_test(
    c: &CrossingOut,
    leg: &RoadAt,
    nodes: &[NodeWays],
    across: &[AcrossPlace],
    linked: Option<(f64, f64)>,
) -> MapTest {
    use super::osm_state::{node_fit_m, NODE_FIT_TOL_M};
    let canadian = c.id.starts_with("tc:");
    let row = c.line.probe;
    let plane = Plane::around(&[row]);
    let mut own = leg.clone();
    own.names.retain(|n| !leg.slack_names.contains(n));
    let line: Vec<(f64, f64)> = c.near_road.iter().map(|q| plane.xy(q.0, q.1)).collect();
    let mut why = "no level crossing node within 15 m of the row".to_string();
    let mut best: Option<MapTest> = None;
    for n in nodes {
        let at = (n.at[0], n.at[1]);
        let node = plane.xy(at.0, at.1);
        let row_m = metres(&plane, row, at);
        // The row's node is the one within the bound of the row, or the
        // node the stop rule links to the row: the one the line crosses
        // (director, 2026-12-31, Madison fra:391714S, whose nearest node is
        // on the other carriageway).
        if row_m > MAP_ROW_NODE_M {
            if linked != Some(at) {
                continue;
            }
            // A linked node must lie on the row's own track and on a road
            // the row names (director, 2026-12-31, review of a00ea350):
            // Childress, fra:276675P, linked a node on a spur 106 m off the
            // BNSF main; Elkhart, fra:522662S, a node on South Main Street
            // for the Middlebury Street row; Clovis, fra:900281W, a node on
            // an unnamed frontage road under the US 84 bridge.
            let track: Vec<(f64, f64)> = c.track_line.iter().map(|q| plane.xy(q.0, q.1)).collect();
            let on_track =
                !track.is_empty() && super::geom::nearest_on(&track, node).0 <= LINKED_TRACK_M;
            let row_ref = c.weak.as_ref().map_or("", |w| w.row_ref.as_str());
            let row_name = c.weak.as_ref().map_or("", |w| w.row_name.as_str());
            let row_words = name_words(&format!("{row_ref} {row_name}"));
            let named = n.roads.iter().any(|r| {
                let mut way = RoadAt::default();
                way.add_name(&r[1]);
                way.add_ref_text(&r[0]);
                road_matches_in(&way, row_ref, row_name, canadian).matched() || {
                    let node_words = name_words(&format!("{} {}", r[0], r[1]));
                    node_words.iter().any(|w| row_words.contains(w))
                            // Two routes glued in the inventory: `SH7159` for
                            // US 71 and US 59 (Fort Smith, fra:671732N).
                            || row_words.iter().any(|w| {
                                w.len() == 4
                                    && w.chars().all(|c| c.is_ascii_digit())
                                    && node_words.iter().any(|n| *n == w[..2])
                                    && node_words.iter().any(|n| *n == w[2..])
                            })
                }
            });
            if !on_track || !named {
                why = format!(
                    "the map's level crossing the stop rule links, {row_m:.0} m from the row, \
                     {}",
                    if on_track {
                        "is on no road the row names"
                    } else {
                        "is off the row's own track"
                    }
                );
                continue;
            }
        }
        let line_m = line_off(&plane, &c.near_road, at);
        if line_m > MAP_NODE_LINE_M {
            why = format!(
                "the map's level crossing {row_m:.0} m from the row lies {line_m:.0} m off the \
                 leg's line"
            );
            continue;
        }
        // The leg's line must cross the map's own track through the node,
        // where the node explains the crossing by the offset and the angle.
        let mut crossed: Option<(f64, usize)> = None;
        for (ti, t) in n.tracks.iter().enumerate() {
            let t = xy_line(&plane, t);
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
                        let fit = node_fit_m(line_m, dist(xy, node), angle).abs();
                        if fit <= NODE_FIT_TOL_M && crossed.is_none_or(|c| fit < c.0) {
                            crossed = Some((fit, ti));
                        }
                    }
                }
            }
        }
        let Some((_, ti)) = crossed else {
            why = format!(
                "the leg's line does not cross the map's track through its level crossing \
                 {row_m:.0} m from the row"
            );
            continue;
        };
        if let Some(screen) = n.track_screens.get(ti).filter(|s| !s.is_empty()) {
            why = format!("the map's track through its level crossing is {screen}");
            continue;
        }
        let mut found: Option<(String, &'static str, f64)> = None;
        for (ri, r) in n.roads.iter().enumerate() {
            if is_frontage(&r[0]) || is_frontage(&r[1]) {
                // Measured for comparison with the variant guard only.
                if std::env::var_os("RAIL_NODE_TRACE").is_some() {
                    let way = n
                        .road_lines
                        .get(ri)
                        .map_or(Vec::new(), |l| xy_line(&plane, l));
                    println!(
                        "FRONTAGEFOLLOW\t{}\t{:.1}\t{}/{}\tline_m={line_m:.1}",
                        c.id,
                        follow_m(&line, &way, node),
                        r[0],
                        r[1]
                    );
                }
                continue;
            }
            match way_matches_in(&own, &r[0], &r[1], canadian) {
                RoadMatch::No => {}
                RoadMatch::Followed(d) => {
                    let len = d
                        .rsplit_once("; followed ")
                        .and_then(|(_, l)| l.trim_end_matches(" m").parse::<f64>().ok())
                        .unwrap_or(0.0);
                    found = Some((label(r), "road_followed", len));
                    break;
                }
                _ => {
                    found = Some((label(r), "road", 0.0));
                    break;
                }
            }
            let variant = !own.motorway
                && parse_refs(&r[0])
                    .iter()
                    .filter(|q| !q.modifier.is_empty())
                    .any(|q| {
                        own.refs.contains(&RouteRef {
                            modifier: String::new(),
                            ..q.clone()
                        })
                    });
            if variant {
                let way = n
                    .road_lines
                    .get(ri)
                    .map_or(Vec::new(), |l| xy_line(&plane, l));
                let f = follow_m(&line, &way, node);
                if std::env::var_os("RAIL_NODE_TRACE").is_some() {
                    println!(
                        "VARIANTFOLLOW\t{}\t{:.1}\t{}/{}\tline_m={line_m:.1}",
                        c.id, f, r[0], r[1]
                    );
                }
                if line_m <= VARIANT_NODE_M && found.is_none() {
                    found = Some((label(r), "variant", f));
                }
                continue;
            }
            let mut way = RoadAt::default();
            way.add_name(&r[1]);
            way.add_ref_text(&r[0]);
            let slack = way.names.iter().any(|w| leg.slack_names.contains(w))
                && road_matches_in(
                    &way,
                    c.weak.as_ref().map_or("", |w| w.row_ref.as_str()),
                    c.weak.as_ref().map_or("", |w| w.row_name.as_str()),
                    canadian,
                )
                .matched();
            if slack && found.is_none() {
                found = Some((label(r), "name_by_slack", 0.0));
            }
        }
        // The way the leg's line follows across the track holds the node
        // itself: that way is the leg's road here (director, 2026-12-30).
        if found.is_none() {
            if let Some(p) = super::across::place_at(across, at, 1.0).filter(|p| {
                p.decide() == super::across::Decision::AtGrade && p.line_m <= MAP_NODE_LINE_M
            }) {
                if let Some(w) = p.node_way().filter(|w| !w.private()) {
                    found = Some((label(&w.road), "road_holds_node", w.len_m));
                }
            }
        }
        let Some((way, kind, follow)) = found else {
            let names: Vec<String> = n
                .roads
                .iter()
                .map(|r| format!("{}/{}", r[0], r[1]))
                .collect();
            why = format!(
                "the map's level crossing {row_m:.0} m from the row is on [{}], not the leg's road",
                names.join("; ")
            );
            continue;
        };
        let (_, i, t, _) = super::geom::nearest_on(&line, node);
        let mi = &c.near_road_mi;
        let mile = match (mi.get(i), mi.get(i + 1)) {
            (Some(a), Some(b)) => a + t * (b - a),
            _ => c.at_mi,
        };
        let better = match &best {
            Some(MapTest::Yes { row_m: b, .. }) => row_m < *b,
            _ => true,
        };
        if better {
            best = Some(MapTest::Yes {
                row_m,
                line_m,
                way,
                kind,
                mile,
                follow_m: follow,
            });
        }
    }
    best.unwrap_or(MapTest::No(why))
}

/// The node the stop rule links to a crossing at a mile, from its nodes.
pub type OwnNode<'a> = dyn Fn(f64, &[NodeWays]) -> Option<(f64, f64)> + 'a;

/// Settle every crossing kept for the map's test on one leg, and print the
/// row-to-node distance of every crossing that blocks.
pub fn settle(
    leg: &str,
    result: &mut LegRail,
    across: &[AcrossPlace],
    road_at: &dyn Fn(f64) -> Option<RoadAt>,
    nodes_of: &dyn Fn((f64, f64)) -> Vec<NodeWays>,
    own_node: &OwnNode<'_>,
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
        let linked = own_node(c.at_mi, &nodes);
        let test = road_at(c.at_mi).map(|at| map_test(c, &at, &nodes, across, linked));
        let row = result
            .rows
            .iter_mut()
            .find(|r| r.id == c.id && r.verdict == "crossing");
        match test {
            Some(MapTest::Yes {
                row_m,
                line_m,
                way,
                kind,
                mile,
                follow_m,
            }) if carries_trains(&c.line) => {
                println!(
                    "ROWNODE\tmap\t{leg}\t{}\t{row_m:.1}\t{line_m:.1}\t{kind}\t{follow_m:.1}",
                    c.id
                );
                let how = match kind {
                    "variant" => format!(
                        ", a variant of the leg's route, its node {line_m:.0} m from the leg's \
                         line"
                    ),
                    "road_followed" => format!(
                        ", the road the leg's archived line follows here for {follow_m:.0} m \
                         (road_followed)"
                    ),
                    "road_holds_node" => format!(
                        ", the way the leg's archived line follows across the track for \
                         {follow_m:.0} m, which holds the level crossing (road_holds_node)"
                    ),
                    "name_by_slack" => {
                        ", the name the leg carries here only across a gap in its way list \
                         (name_by_slack)"
                            .to_string()
                    }
                    _ => String::new(),
                };
                if w.placed_by_node {
                    c.at_mi = (mile * 100.0).round() / 100.0;
                }
                let note = format!(
                    "by the map: its level crossing, {row_m:.0} m from the row and {line_m:.0} m \
                     from the leg's line, is on {way}{how}; road_text_disagrees: {}",
                    c.matched
                );
                c.matched = note.clone();
                if let Some(row) = row {
                    row.reason = note;
                }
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
    // Rows the map's test kept at one place: the best by the same rank as
    // `settle::resolve_same_place`, and none beside a text match.
    let mut order: Vec<usize> = (0..result.crossings.len()).collect();
    order.sort_by_key(|&i| super::settle::place_rank(&result.crossings[i], &result.rows));
    let mut kept: Vec<usize> = Vec::new();
    let mut gone: Vec<(String, String)> = Vec::new();
    for i in order {
        let c = &result.crossings[i];
        match kept.iter().map(|&k| &result.crossings[k]).find(|k| {
            (k.at_mi - c.at_mi).abs() < super::matching::SAME_PLACE_MI
                && (k.weak.is_some() || c.weak.is_some())
        }) {
            Some(k) => gone.push((c.id.clone(), k.id.clone())),
            None => kept.push(i),
        }
    }
    for (id, by) in &gone {
        if let Some(row) = result
            .rows
            .iter_mut()
            .find(|r| &r.id == id && r.verdict == "crossing")
        {
            row.verdict = "left off";
            row.reason = format!("same place as {by}");
        }
    }
    kept.sort_unstable();
    let mut i = 0;
    result.crossings.retain(|_| {
        let keep = kept.binary_search(&i).is_ok();
        i += 1;
        keep
    });
}

#[cfg(test)]
mod tests {

    #[test]
    fn name_words_keep_the_words_that_name_a_road() {
        assert_eq!(
            super::name_words("US0084 / US0084 SOUTHBOUND FRONTAGE"),
            vec!["84"]
        );
        assert_eq!(super::name_words("ST / NINTH ST"), vec!["9TH"]);
        // A route number with a letter: Portage la Prairie, tc:13168.
        assert_eq!(super::name_words("Hwy 1A"), vec!["1A"]);
        assert_eq!(super::name_words("/9th Street"), vec!["9TH"]);
        assert_eq!(super::name_words("city street / BUFFALO"), vec!["BUFFALO"]);
        assert_eq!(super::name_words("ILL146 / MAIN ST"), vec!["146", "MAIN"]);
        assert!(super::name_words("CITY ST / MIDDLEBURY STREET")
            .iter()
            .all(|w| !super::name_words("/South Main Street").contains(w)));
    }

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

    /// The follow distance the reports give: small for a road the leg
    /// drives along, large for one beside it or across it.
    #[test]
    fn the_follow_distance_tells_a_road_the_leg_drives_from_one_beside_it() {
        let leg: Vec<(f64, f64)> = (0..=8).map(|i| (-200.0 + 50.0 * i as f64, 0.0)).collect();
        let on: Vec<(f64, f64)> = (0..=8).map(|i| (-200.0 + 50.0 * i as f64, 3.0)).collect();
        let beside: Vec<(f64, f64)> = (0..=8).map(|i| (-200.0 + 50.0 * i as f64, 60.0)).collect();
        let away: Vec<(f64, f64)> = (0..=8).map(|i| (0.0, -200.0 + 50.0 * i as f64)).collect();
        assert!(follow_m(&leg, &on, (0.0, 0.0)) <= 3.5);
        assert!(follow_m(&leg, &beside, (0.0, 60.0)) >= 59.0);
        assert!(follow_m(&leg, &away, (0.0, 0.0)) > 100.0);
    }

    #[test]
    fn a_tracks_own_tags_screen_it() {
        let t = |pairs: &[(&str, &str)]| {
            super::super::osm_cut::track_screen(
                &pairs
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(t(&[("railway", "rail")]), "");
        assert_eq!(t(&[("railway", "disused")]), "osm_railway_disused");
        assert_eq!(
            t(&[("railway", "narrow_gauge"), ("usage", "tourism")]),
            "osm_usage_tourism"
        );
        assert_eq!(
            t(&[("railway", "rail"), ("railway:preserved", "yes")]),
            "osm_railway_preserved"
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
