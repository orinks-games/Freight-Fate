//! What an exit's sign says: the tags of the ramp that leaves its junction
//! in its direction of travel.
//!
//! Brief C of the first map refresh (2026-12-24). The read before it pooled
//! every ramp within 350 m of either carriageway's junctions and took the
//! first `destination:ref` it met, so a sign could carry the other side's
//! road direction, a crossing freeway's own ramps, or places from the
//! entrance ramps past the crossroad. Now each junction's sign comes from
//! its own ramp alone: the gore at or just past the junction whose ramp
//! leaves in the direction of travel, walked to the ramp's first fork or its
//! end. The tags read are `destination`, `destination:street`,
//! `destination:ref` and `destination:ref:to`, over `motorway_link` and
//! `trunk_link` ramps and a ramp tagged `highway=motorway`.

use std::collections::HashSet;

use ff_core::data::pavement::Ways;

use super::discover::{
    add_place, heading, names_an_exit, sayable, split_destinations, ExitNodes, Snapper,
    BRANCH_LEAVES_M, MAX_DESTINATIONS, RAMP_HEADING_M, RAMP_LEAVES_MAX_DEG, SIGN_GORE_M,
};
use super::read::LinkWay;
use super::sign_text::{drop_repeated, fold_compass, one_language, plain_place, SignLanguage};
use super::topo::{Edge, Topo};
use crate::world::osm::geo::haversine_m;

/// The direction of travel at a point of the leg for an exit's way: the
/// line's heading, turned round for the drive back. None for an exit both
/// ways (a junction on an undivided road) or off the line.
fn travel_heading(snapper: &Snapper, ways: Ways, lat: f64, lon: f64) -> Option<(f64, f64)> {
    let h = snapper.snap(lat, lon)?.heading;
    match ways {
        Ways::Forward => Some(h),
        Ways::Reverse => Some((-h.0, -h.1)),
        Ways::Both => None,
    }
}

/// The heading of a ramp from `gore` over its first [`RAMP_HEADING_M`],
/// following its first edge at each node.
fn ramp_heading(topo: &Topo, gore: i64, first: &Edge, over_m: f64) -> Option<(f64, f64)> {
    let start = *topo.locs.get(&gore)?;
    let mut at = first.to;
    let mut seen = HashSet::from([gore]);
    loop {
        let here = *topo.locs.get(&at)?;
        if haversine_m(start.0, start.1, here.0, here.1) >= over_m || !seen.insert(at) {
            return heading(start, here);
        }
        match topo.sign_edges(at).iter().find(|e| !seen.contains(&e.to)) {
            Some(e) => at = e.to,
            None => return heading(start, here),
        }
    }
}

/// Whether a ramp edge leaves the road in the direction of travel (any way
/// for an exit both ways).
///
/// The heading is taken over half of [`RAMP_HEADING_M`] as well as over all
/// of it: a short ramp that curves hard at once (I-80 exit 206 eastbound by
/// Rawlins, 120 degrees off the gore turning to 144 within 40 m) leaves
/// with traffic though its heading 60 m down does not.
fn leaves_with(topo: &Topo, gore: i64, edge: &Edge, travel: Option<(f64, f64)>) -> bool {
    let cos_max = RAMP_LEAVES_MAX_DEG.to_radians().cos();
    [RAMP_HEADING_M / 2.0, RAMP_HEADING_M].iter().any(|&over| {
        let Some(h) = ramp_heading(topo, gore, edge, over) else {
            return false;
        };
        match travel {
            Some(t) => h.0 * t.0 + h.1 * t.1 >= cos_max,
            None => true,
        }
    })
}

/// How far down a connector's branch [`off_line_m`] looks: a ramp
/// leaving a connector parts from it slowly. Assumed.
const PARTS_FROM_LINE_M: f64 = 200.0;

/// How far from the leg's line a branch from `gore` is
/// [`PARTS_FROM_LINE_M`] down (or at its end). At a connector's own exit the
/// branch nearest the line is the connector going on, not the exit's ramp.
fn off_line_m(topo: &Topo, gore: i64, first: &Edge, snapper: &Snapper) -> f64 {
    let Some(start) = topo.locs.get(&gore).copied() else {
        return f64::INFINITY;
    };
    let mut at = first.to;
    let mut seen = HashSet::from([gore]);
    loop {
        let Some(here) = topo.locs.get(&at).copied() else {
            return f64::INFINITY;
        };
        let far = haversine_m(start.0, start.1, here.0, here.1) >= PARTS_FROM_LINE_M;
        let next = topo.sign_edges(at).iter().find(|e| !seen.contains(&e.to));
        if far || !seen.insert(at) || next.is_none() {
            return snapper
                .snap(here.0, here.1)
                .map_or(f64::INFINITY, |s| s.dist_m);
        }
        if let Some(e) = next {
            at = e.to;
        }
    }
}

/// How far either side of the leg's line a ramp leaving the driver's
/// roadway can start: the line follows one carriageway, and the other lies
/// across a median. Assumed, a little over [`super::discover::CORRIDOR_M`].
const ROADWAY_REACH_M: f64 = 250.0;
/// A branch that stays this close to the line [`PARTS_FROM_LINE_M`] down
/// is the leg's own road going on, not a way off it. Assumed.
const FOLLOWED_M: f64 = 40.0;

/// Whether any ramp leaves the driver's roadway, in `ways`' direction of
/// travel, within `reach_mi` of `at_mi`, other than one the leg itself
/// follows. With none, a driver there has no way off, and an exit number
/// that only the other roadway carries is no exit this way.
pub fn way_off_near(
    topo: &Topo,
    snapper: &Snapper,
    line: &crate::world::osm::geo::LegLine,
    leg_miles: f64,
    (at_mi, reach_mi): (f64, f64),
    ways: Ways,
) -> bool {
    let mut seen: HashSet<i64> = HashSet::new();
    let steps = (2.0 * reach_mi / 0.05).ceil() as usize;
    (0..=steps).any(|i| {
        let mi = (at_mi - reach_mi + i as f64 * 0.05).clamp(0.0, leg_miles);
        let (lat, lon) = line.point_at(mi, leg_miles);
        topo.sign_gores
            .near(lat, lon, ROADWAY_REACH_M)
            .into_iter()
            .filter(|(_, gore)| seen.insert(*gore))
            .any(|(_, gore)| {
                let Some(&(glat, glon)) = topo.locs.get(&gore) else {
                    return false;
                };
                let travel = travel_heading(snapper, ways, glat, glon);
                topo.sign_edges(gore).iter().any(|e| {
                    leaves_with(topo, gore, e, travel)
                        && off_line_m(topo, gore, e, snapper) > FOLLOWED_M
                })
            })
    })
}

/// The exit's own ramp at one junction: the gore nearest the junction
/// (itself, when the ramp is drawn leaving the junction node) within
/// [`SIGN_GORE_M`] with a ramp edge leaving in the direction of travel, and
/// those edges. A ramp drawn leaving the junction node itself leaves with
/// that carriageway's traffic, however hard it turns (I-25's exit 249
/// southbound at Kaycee, 45 degrees off within 30 m): the node already
/// carries this way's traffic.
fn own_ramp(
    topo: &Topo,
    snapper: &Snapper,
    (node, lat, lon): (i64, f64, f64),
    travel: Option<(f64, f64)>,
) -> Option<(i64, Vec<Edge>)> {
    for (_, gore) in topo.sign_gores.near(lat, lon, SIGN_GORE_M) {
        // At a connector's own exit the connector itself goes on along the
        // leg's line: only the ramp that leaves the line is the exit's.
        let mut edges: Vec<Edge> = topo
            .sign_edges(gore)
            .iter()
            .filter(|e| gore == node || leaves_with(topo, gore, e, travel))
            .copied()
            .collect();
        if topo.link_junctions.contains(&gore) && edges.len() > 1 {
            let off = |e: &Edge| off_line_m(topo, gore, e, snapper);
            if let Some(i) =
                (0..edges.len()).min_by(|&a, &b| off(&edges[a]).total_cmp(&off(&edges[b])))
            {
                edges.remove(i);
            }
        }
        if !edges.is_empty() {
            return Some((gore, edges));
        }
    }
    None
}

/// The ways of one ramp from its first edge to its first fork, its end, a
/// public road it meets, or the motorway it rejoins; and the node where it
/// forks, if it does.
fn ramp_to_fork(topo: &Topo, gore: i64, first: &Edge) -> (Vec<u32>, Option<i64>) {
    let mut ways = vec![first.way];
    let mut seen = HashSet::from([gore, first.to]);
    let (mut prev, mut at) = (gore, first.to);
    for _ in 0..super::topo::WALK_CAP {
        if topo.sign_stops.contains(&at) || topo.crossroad.contains(&at) {
            break;
        }
        let next: Vec<&Edge> = topo
            .sign_edges(at)
            .iter()
            .filter(|e| e.to != prev)
            .collect();
        match next.as_slice() {
            [] => break,
            [e] => {
                if !seen.insert(e.to) {
                    break;
                }
                if ways.last() != Some(&e.way) {
                    ways.push(e.way);
                }
                prev = at;
                at = e.to;
            }
            _ => return (ways, Some(at)),
        }
    }
    (ways, None)
}

/// The ways whose tags make up one junction's sign: the ramp from its gore
/// to the first fork; where that stretch carries no sign tag at all and the
/// ramp forks, the first stretch of each branch past the fork (mappers tag
/// a split ramp's sign on its branches).
fn sign_ways(topo: &Topo, gore: i64, edges: &[Edge]) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    for first in edges {
        let (ways, fork) = ramp_to_fork(topo, gore, first);
        let signed = ways.iter().any(|w| topo.sign_way(*w).signed());
        out.extend(
            ways.iter()
                .filter(|w| !out.contains(w))
                .copied()
                .collect::<Vec<_>>(),
        );
        if signed {
            continue;
        }
        if let Some(fork) = fork {
            for branch in topo.sign_edges(fork) {
                let (ways, _) = ramp_to_fork(topo, fork, branch);
                for w in ways {
                    if !out.contains(&w) {
                        out.push(w);
                    }
                }
            }
        }
    }
    out
}

/// Whether an exit has a ramp of its own in its way of travel at any of
/// its junctions: a gore within [`SIGN_GORE_M`] with a ramp leaving that
/// way (see [`own_ramp`]), or a motorway-tagged exit branch.
pub fn has_own_ramp(topo: &Topo, exit: &ExitNodes, snapper: &Snapper) -> bool {
    exit.nodes.iter().any(|(node, lat, lon)| {
        let travel = travel_heading(snapper, exit.ways, *lat, *lon);
        own_ramp(topo, snapper, (*node, *lat, *lon), travel).is_some()
            || !branch_ramps(topo, *node, snapper, true).is_empty()
    })
}

/// A motorway-tagged branch leaving the junction that is an exit ramp: it
/// carries sign tags and ends off the leg's line.
/// `onward`: look past the branch's first way into the motorway it runs on
/// into, to tell an exit is there; the sign is read only off a branch that
/// parts from the line on its own (a bare "2" off Toronto's Gardiner at
/// exit 145 is the road the branch becomes, not the sign).
fn branch_ramps<'t>(
    topo: &'t Topo,
    node: i64,
    snapper: &Snapper,
    onward: bool,
) -> Vec<&'t LinkWay> {
    topo.branches
        .get(&node)
        .into_iter()
        .flatten()
        .filter(|b| {
            // Any node of it, or of the motorway it runs on into, well off
            // the line: a branch's first way can end before the roads part
            // far (I-880 leaving I-80 at Council Bluffs, I-84 leaving I-15
            // at Ogden).
            let reach = if onward {
                branch_reach(topo, &b.refs)
            } else {
                b.refs.clone()
            };
            reach.into_iter().any(|n| {
                topo.locs.get(&n).is_some_and(|(lat, lon)| {
                    snapper
                        .snap(*lat, *lon)
                        .is_none_or(|s| s.dist_m > BRANCH_LEAVES_M)
                })
            })
        })
        .collect()
}

/// How far along a branch and the motorway it runs on into it is looked
/// at, in metres: a ramp's length. Farther on, any road leaves a leg's
/// line somewhere. Assumed: a long ramp.
const BRANCH_REACH_M: f64 = 1500.0;

/// A branch's nodes, then those of the motorway ways it runs on into, as
/// far as [`BRANCH_REACH_M`] from its start.
fn branch_reach(topo: &Topo, refs: &[i64]) -> Vec<i64> {
    let at = |n: &i64| topo.locs.get(n).copied();
    let mut out: Vec<i64> = Vec::new();
    // (node, metres from the branch's start), walked depth first.
    let mut walk: Vec<(Vec<i64>, f64)> = vec![(refs.to_vec(), 0.0)];
    let mut seen: HashSet<i64> = HashSet::new();
    while let Some((way, mut done)) = walk.pop() {
        let mut prev = way.first().and_then(at);
        for n in &way {
            if let (Some(a), Some(b)) = (prev, at(n)) {
                done += haversine_m(a.0, a.1, b.0, b.1);
                prev = Some(b);
            }
            if done > BRANCH_REACH_M {
                break;
            }
            out.push(*n);
        }
        let Some(&last) = way.last() else { continue };
        if done <= BRANCH_REACH_M && seen.insert(last) {
            for next in topo.motorway_onward.get(&last).into_iter().flatten() {
                walk.push((next.clone(), done));
            }
        }
    }
    out
}

/// The exit's signs: places from the `destination` and
/// `destination:street` tags of the ramp that leaves each of its junctions
/// in its direction of travel, walked no further than the ramp's first fork
/// (see [`sign_ways`]), and the first `destination:ref` (with any
/// `destination:ref:to` after it), each in `lang` where the sign is
/// bilingual.
pub fn signs(
    topo: &Topo,
    exit: &ExitNodes,
    snapper: &Snapper,
    lang: SignLanguage,
) -> (Vec<String>, String) {
    let mut ramps: Vec<&LinkWay> = Vec::new();
    for (node, lat, lon) in &exit.nodes {
        let travel = travel_heading(snapper, exit.ways, *lat, *lon);
        match own_ramp(topo, snapper, (*node, *lat, *lon), travel) {
            Some((gore, edges)) => {
                for w in sign_ways(topo, gore, &edges) {
                    let way = topo.sign_way(w);
                    if !ramps.iter().any(|r| std::ptr::eq(*r, way)) {
                        ramps.push(way);
                    }
                }
            }
            None => ramps.extend(branch_ramps(topo, *node, snapper, false)),
        }
    }
    sign_of(&ramps, lang)
}

/// One sign from its ramp ways' tags, in walk order.
pub fn sign_of(ramps: &[&LinkWay], lang: SignLanguage) -> (Vec<String>, String) {
    let mut dests: Vec<String> = Vec::new();
    let mut via = String::new();
    let mut to: Vec<String> = Vec::new();
    let pick = |en: &str, fr: &str, joined: &str| -> String {
        let tagged = match lang {
            SignLanguage::English => en,
            SignLanguage::French => fr,
        };
        if tagged.is_empty() {
            joined.to_string()
        } else {
            tagged.to_string()
        }
    };
    let refs = |raw: &str| -> String {
        raw.split([';', '|'])
            .map(|chunk| {
                one_language(
                    sayable(chunk)
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .as_str(),
                    lang,
                )
            })
            .filter(|chunk| !chunk.is_empty())
            .collect::<Vec<_>>()
            .join(";")
    };
    for link in ramps {
        for street in split_destinations(&link.destination_street) {
            add_place(&mut dests, plain_place(&one_language(&street, lang)));
        }
        let raw = pick(
            &link.destination_en,
            &link.destination_fr,
            &link.destination,
        );
        for place in split_destinations(&raw) {
            add_place(&mut dests, plain_place(&one_language(&place, lang)));
        }
        let reference = pick(
            &link.destination_ref_en,
            &link.destination_ref_fr,
            &link.destination_ref,
        );
        if via.is_empty() && !reference.is_empty() && !names_an_exit(&reference) {
            via = refs(&reference);
        }
        for r in refs(&link.destination_ref_to).split(';') {
            if !r.is_empty() && !names_an_exit(r) && !to.iter().any(|t| t == r) {
                to.push(r.to_string());
            }
        }
    }
    let mut via_parts: Vec<String> = via
        .split(';')
        .filter(|v| !v.is_empty())
        .map(str::to_string)
        .collect();
    for r in to {
        if !via_parts.contains(&r) {
            via_parts.push(r);
        }
    }
    let mut via = via_parts.join(";");
    fold_compass(&mut dests, &mut via);
    drop_repeated(&mut dests);
    // A street tag that names the signed road says it twice ("Highway 15").
    dests.retain(|d| !via.split(';').any(|v| v.eq_ignore_ascii_case(d)));
    dests.truncate(MAX_DESTINATIONS);
    (dests, via)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_text_is_said_as_written() {
        assert_eq!(
            sayable("Joy–Wright Mountain Road"),
            "Joy-Wright Mountain Road"
        );
        assert_eq!(sayable("38½ Street"), "38 1/2 Street");
        assert_eq!(sayable("GA_27"), "GA 27");
        assert_eq!(sayable("\u{200b}Saint Cloud"), "Saint Cloud");
        assert_eq!(sayable("Sparrow Lake Route \"D\""), "Sparrow Lake Route D");
        assert_eq!(sayable("MS 41="), "MS 41");
        assert_eq!(
            split_destinations("Orchard Road South|Batavia"),
            vec!["Orchard Road South".to_string(), "Batavia".to_string()]
        );
    }
    use crate::world::osm::exits::read::RawNetwork;
    use crate::world::osm::exits::topo::Oneway;
    use crate::world::osm::geo::LegLine;

    fn ramp(refs: &[i64], destination: &str, reference: &str) -> LinkWay {
        LinkWay {
            refs: refs.to_vec(),
            oneway: Oneway::Forward,
            destination: destination.into(),
            destination_ref: reference.into(),
            ..LinkWay::default()
        }
    }

    /// A freeway running north along longitude -97, its northbound
    /// carriageway on the line and its southbound one 80 m west. 0.001
    /// degrees of latitude is about 111 m.
    ///
    /// * Northbound exit at junction 100: its ramp 100-101-102 ends at the
    ///   crossroad (102); an entrance ramp 102-103-104 rejoins the freeway
    ///   past it, signed for Boston.
    /// * Southbound exit at junction 200, 80 m away: ramp 200-201-202.
    /// * A crossing freeway's exit ramp at gore 300, 40 m from junction 100,
    ///   running east.
    fn freeway() -> (Topo, LegLine) {
        let w = -97.0;
        let sb = w - 0.0008;
        let mut net = RawNetwork {
            links: vec![
                ramp(&[100, 101, 102], "Northtown", "US 1 North"),
                ramp(&[102, 103, 104], "Boston", "I 93 North"),
                ramp(&[200, 201, 202], "Southville", "US 1 South"),
                ramp(&[300, 301, 302], "Crossing City", "I 90 East"),
            ],
            ..RawNetwork::default()
        };
        net.mainline.extend([100, 104, 200, 300]);
        net.crossroad.extend([102, 202, 302]);
        for (id, lat, lon) in [
            (100, 30.500, w),
            (101, 30.5015, w + 0.0006),
            (102, 30.503, w + 0.0012),
            (103, 30.5045, w + 0.0006),
            (104, 30.506, w),
            (200, 30.5005, sb),
            (201, 30.499, sb - 0.0006),
            (202, 30.4975, sb - 0.0012),
            (300, 30.5003, w + 0.0002),
            (301, 30.5005, w + 0.002),
            (302, 30.5008, w + 0.004),
        ] {
            net.locs.insert(id, (lat, lon));
        }
        let line = LegLine::new(vec![(30.0, w), (31.0, w)]);
        (Topo::build(net), line)
    }

    fn exit(ways: Ways, node: (i64, f64, f64)) -> ExitNodes {
        ExitNodes {
            at_mi: 34.5,
            exit_ref: "34".into(),
            name: String::new(),
            ways,
            nodes: vec![node],
        }
    }

    #[test]
    fn each_way_reads_only_its_own_ramp() {
        let (topo, line) = freeway();
        let snapper = Snapper::new(&line, 69.0);
        let north = exit(Ways::Forward, (100, 30.500, -97.0));
        assert_eq!(
            signs(&topo, &north, &snapper, SignLanguage::English),
            (vec!["Northtown".to_string()], "US 1 North".to_string())
        );
        let south = exit(Ways::Reverse, (200, 30.5005, -97.0008));
        assert_eq!(
            signs(&topo, &south, &snapper, SignLanguage::English),
            (vec!["Southville".to_string()], "US 1 South".to_string())
        );
    }

    #[test]
    fn a_ramp_forks_once_and_its_branches_carry_the_sign() {
        let w = -97.0;
        let mut net = RawNetwork {
            links: vec![
                ramp(&[100, 101], "", ""),
                ramp(&[101, 102, 103], "Lakeside", "MA 128 North"),
                ramp(&[101, 104, 105], "Hilltop", ""),
                // Past the left branch's end, another ramp onward.
                ramp(&[103, 106], "Faraway", "I 495 North"),
            ],
            ..RawNetwork::default()
        };
        net.mainline.insert(100);
        for (id, lat, lon) in [
            (100, 30.500, w),
            (101, 30.501, w + 0.0004),
            (102, 30.502, w + 0.0003),
            (103, 30.503, w + 0.0002),
            (104, 30.502, w + 0.0012),
            (105, 30.503, w + 0.0020),
            (106, 30.504, w + 0.0002),
        ] {
            net.locs.insert(id, (lat, lon));
        }
        net.crossroad.insert(103);
        let topo = Topo::build(net);
        let line = LegLine::new(vec![(30.0, w), (31.0, w)]);
        let snapper = Snapper::new(&line, 69.0);
        let (dests, via) = signs(
            &topo,
            &exit(Ways::Forward, (100, 30.5, w)),
            &snapper,
            SignLanguage::English,
        );
        assert_eq!(dests, ["Lakeside", "Hilltop"]);
        assert_eq!(via, "MA 128 North");
    }

    #[test]
    fn street_and_to_tags_join_the_sign_and_a_trunk_link_is_a_ramp() {
        let w = -97.0;
        let mut net = RawNetwork {
            trunk_links: vec![LinkWay {
                destination_street: "43rd Avenue".into(),
                destination_ref_to: "MA 152".into(),
                destination: "Lowell".into(),
                ..ramp(&[100, 101, 102], "", "")
            }],
            ..RawNetwork::default()
        };
        net.trunk_link_gores.insert(100);
        for (id, lat, lon) in [
            (100, 30.500, w),
            (101, 30.5015, w + 0.0006),
            (102, 30.503, w + 0.0012),
        ] {
            net.locs.insert(id, (lat, lon));
        }
        let topo = Topo::build(net);
        assert_eq!(
            topo.gore_count, 0,
            "a trunk link is not a ramp of the ramp facts"
        );
        let line = LegLine::new(vec![(30.0, w), (31.0, w)]);
        let snapper = Snapper::new(&line, 69.0);
        let (dests, via) = signs(
            &topo,
            &exit(Ways::Forward, (100, 30.5, w)),
            &snapper,
            SignLanguage::English,
        );
        assert_eq!(dests, ["43rd Avenue", "Lowell"]);
        assert_eq!(via, "MA 152");
    }

    #[test]
    fn a_ramp_tagged_motorway_is_read_where_no_link_leaves() {
        let w = -97.0;
        let mut net = RawNetwork::default();
        net.branches.insert(
            100,
            vec![
                // The leg's own road going on, signed for its own city.
                ramp(&[100, 110], "Straight Ahead", "I 24 West"),
                // The exit ramp, ending 1 km east of the line.
                ramp(&[100, 120], "Knoxville", "I 24 East"),
            ],
        );
        net.locs.insert(100, (30.5, w));
        net.locs.insert(110, (30.51, w));
        net.locs.insert(120, (30.505, w + 0.01));
        let topo = Topo::build(net);
        let line = LegLine::new(vec![(30.0, w), (31.0, w)]);
        let snapper = Snapper::new(&line, 69.0);
        let (dests, via) = signs(
            &topo,
            &exit(Ways::Forward, (100, 30.5, w)),
            &snapper,
            SignLanguage::English,
        );
        assert_eq!(dests, ["Knoxville"]);
        assert_eq!(via, "I 24 East");
    }
}
