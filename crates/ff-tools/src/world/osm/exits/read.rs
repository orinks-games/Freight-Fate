//! Read the motorway ramp network out of an `.osm.pbf` extract.
//!
//! Four passes over the file, so no location index of the whole country is
//! held: the tagged nodes (exit junctions, traffic controls, toll booths),
//! the motorway and ramp ways, the public roads that touch a ramp, and last
//! the locations of the ramp nodes. Blocks decode in parallel. The planet
//! cut can be pre-filtered to highways first (`osmium tags-filter FILE
//! w/highway n/highway n/barrier=toll_booth`), which makes every pass
//! several times faster and changes nothing read here.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::time::Instant;

use osmpbf::{BlobDecode, BlobReader, PrimitiveBlock};
use rayon::iter::{ParallelBridge, ParallelIterator};

use super::topo::{is_public_crossroad, parse_advisory_mph, Oneway};
use crate::util::Result;

/// A `highway=motorway_junction` node: where an exit leaves the motorway.
#[derive(Debug, Clone, PartialEq)]
pub struct Junction {
    pub id: i64,
    pub lat: f64,
    pub lon: f64,
    /// The `ref` tag, the signed exit number ("31B"), trimmed.
    pub exit_ref: String,
    pub name: String,
    /// Not a tagged junction: a node where a ramp leaves a motorway or
    /// trunk way with no `highway=motorway_junction` tag (see
    /// [`untagged_diverges`]). Its number is the ramp's `junction:ref`.
    pub untagged: bool,
}

/// One `highway=motorway_link` way.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LinkWay {
    pub refs: Vec<i64>,
    pub oneway: Oneway,
    pub destination: String,
    pub destination_ref: String,
    /// A bilingual sign's halves, from `destination:lang:en` and
    /// `destination:lang:fr` (and the same for `destination:ref`), empty
    /// when the sign carries no such tag.
    pub destination_en: String,
    pub destination_fr: String,
    pub destination_ref_en: String,
    pub destination_ref_fr: String,
    /// `destination:street`: the street the ramp lands on, as the sign
    /// prints it beside the places.
    pub destination_street: String,
    /// `destination:ref:to`: the roads a sign marks "To" (reached by way of
    /// the road the ramp lands on).
    pub destination_ref_to: String,
    /// `junction:ref`: the exit number a ramp carries itself.
    pub junction_ref: String,
    /// `maxspeed:advisory` resolved for travel along the way's node order,
    /// and against it.
    pub advisory_along: Option<f64>,
    pub advisory_against: Option<f64>,
}

/// A traffic control node. `kind` is `signal`, `stop` or `give_way`.
#[derive(Debug, Clone, PartialEq)]
pub struct Control {
    pub id: i64,
    pub lat: f64,
    pub lon: f64,
    pub kind: &'static str,
}

/// One motorway or trunk way through a junction node: the node before and
/// after it in the direction traffic moves (either may be absent at a way
/// end), and whether traffic moves both ways on the way (an undivided
/// road, or a trunk with no `oneway` tag), so either way of travel passes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Through {
    pub before: Option<i64>,
    pub after: Option<i64>,
    pub two_way: bool,
    /// The way's `ref` (its road numbers, `;`-separated), or empty.
    pub road: String,
    /// The way is a `motorway_link`: a junction on a connector the leg
    /// drives (US 23 to I-96 West by Brighton, exit 147).
    pub link: bool,
}

/// Per junction node, each road through it.
pub type Neighbours = HashMap<i64, Vec<Through>>;

/// Everything the exit bake reads from OpenStreetMap.
#[derive(Debug, Default)]
pub struct RawNetwork {
    pub junctions: Vec<Junction>,
    pub links: Vec<LinkWay>,
    /// Ramp nodes that are also on a `highway=motorway` way.
    pub mainline: HashSet<i64>,
    /// Ramp nodes that are also on a `highway=trunk` way.
    pub trunk: HashSet<i64>,
    /// Ramp nodes shared with a public road (see [`is_public_crossroad`]).
    pub crossroad: HashSet<i64>,
    /// Crossroad nodes on a roundabout.
    pub roundabout: HashSet<i64>,
    pub toll: HashSet<i64>,
    pub controls: Vec<Control>,
    /// For each junction node, the motorway and trunk ways through it as the
    /// node before and after it (either may be absent at a way end).
    pub junction_neighbours: Neighbours,
    /// `highway=trunk_link` ways. Kept apart from `links`, which hold the
    /// ramp graph the ramp facts walk: a trunk link is a public road there
    /// (a ramp ends where it meets one). Only the sign read walks them, for
    /// an exit whose ramp is tagged a trunk link (Quebec's A-20 exit 35).
    pub trunk_links: Vec<LinkWay>,
    /// Motorway ways that start at a junction node and carry destination
    /// tags: an exit ramp tagged `highway=motorway` (I-24 exit 178 at
    /// Chattanooga), keyed by that junction node. Read for its sign only.
    pub branches: HashMap<i64, Vec<LinkWay>>,
    /// The motorway ways running on from each node where one starts, in
    /// travel order: how far a branch goes after its first way.
    pub motorway_onward: HashMap<i64, Vec<Vec<i64>>>,
    /// Trunk-link nodes on a motorway or trunk way: where a trunk-link
    /// ramp leaves or rejoins the road.
    pub trunk_link_gores: HashSet<i64>,
    /// Exit junctions that only ramp ways carry: a connector's own exits,
    /// whose ramps leave a ramp rather than a motorway (see
    /// [`Through::link`]).
    pub link_junctions: HashSet<i64>,
    /// The `ref` of each way asked for by id (the ways the legs' lane
    /// segments say the archived route follows), for telling the leg's own
    /// road from a parallel one.
    pub way_roads: HashMap<i64, String>,
    pub locs: HashMap<i64, (f64, f64)>,
}

/// Where a one-way ramp leaves a motorway or trunk way at a node with no
/// junction tag: an exit OpenStreetMap left unmarked (I-84's exit 208
/// westbound at Burley, A-55's 173 southbound). Each becomes a junction
/// numbered only from that ramp's own `junction:ref`, never from the other
/// carriageway; one with no number and no sign is dropped later, with
/// every exit that says nothing. Located once the node pass has run.
fn untagged_diverges(ways: &[MotorwayWay], tagged: &HashSet<i64>) -> Vec<Junction> {
    let main: HashSet<i64> = ways
        .iter()
        .filter_map(|w| match w {
            MotorwayWay::Motorway(m) | MotorwayWay::Trunk(m) => Some(m),
            _ => None,
        })
        .flat_map(|m| m.refs.iter().copied())
        .collect();
    let mut found: BTreeMap<i64, String> = BTreeMap::new();
    for way in ways {
        let (link, untagged_one_way) = match way {
            MotorwayWay::Link(l) => (l, true),
            MotorwayWay::TrunkLink(l) => (l, false),
            _ => continue,
        };
        let start = match link.oneway {
            Oneway::Forward => link.refs.first(),
            Oneway::Untagged if untagged_one_way => link.refs.first(),
            Oneway::Reverse => link.refs.last(),
            _ => None,
        };
        let Some(&start) = start.filter(|n| main.contains(n) && !tagged.contains(n)) else {
            continue;
        };
        let number = found.entry(start).or_default();
        if number.is_empty() {
            number.clone_from(&link.junction_ref);
        }
    }
    found
        .into_iter()
        .map(|(id, exit_ref)| Junction {
            id,
            lat: f64::NAN,
            lon: f64::NAN,
            exit_ref,
            name: String::new(),
            untagged: true,
        })
        .collect()
}

/// Run `f` over every data block of `path` in parallel and gather the results.
fn each_block<T: Send>(
    path: &Path,
    f: impl Fn(&PrimitiveBlock) -> Vec<T> + Sync + Send,
) -> Result<Vec<T>> {
    let reader =
        BlobReader::from_path(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    reader
        .par_bridge()
        .map(|blob| -> Result<Vec<T>> {
            let blob = blob.map_err(|e| format!("{}: {e}", path.display()))?;
            match blob.decode() {
                Ok(BlobDecode::OsmData(block)) => Ok(f(&block)),
                Ok(_) => Ok(Vec::new()),
                Err(e) => Err(format!("{}: {e}", path.display())),
            }
        })
        .try_reduce(Vec::new, |mut a, mut b| {
            a.append(&mut b);
            Ok(a)
        })
}

enum TaggedNode {
    Junction(Junction),
    Control(Control),
    Toll(i64),
}

fn tagged_node<'a>(
    id: i64,
    lat: f64,
    lon: f64,
    tags: impl Iterator<Item = (&'a str, &'a str)>,
) -> Option<TaggedNode> {
    let (mut highway, mut barrier, mut signals, mut exit_ref, mut name) = ("", "", "", "", "");
    let mut name_en = None;
    for (k, v) in tags {
        match k {
            "highway" => highway = v,
            "barrier" => barrier = v,
            "traffic_signals" => signals = v,
            "ref" => exit_ref = v,
            "name" => name = v,
            "name:en" => name_en = Some(v),
            _ => {}
        }
    }
    if barrier == "toll_booth" {
        return Some(TaggedNode::Toll(id));
    }
    let kind = match highway {
        "motorway_junction" => {
            return Some(TaggedNode::Junction(Junction {
                id,
                lat,
                lon,
                exit_ref: exit_ref.trim().to_string(),
                name: crate::world::spoken_name::spoken_name(name, name_en),
                untagged: false,
            }))
        }
        "traffic_signals" => "signal",
        "stop" => "stop",
        "give_way" => "give_way",
        _ => return None,
    };
    // A ramp meter meters the on-ramp flow; it is not the terminal's light.
    if signals == "ramp_meter" {
        return None;
    }
    Some(TaggedNode::Control(Control { id, lat, lon, kind }))
}

fn tagged_nodes_of(block: &PrimitiveBlock) -> Vec<TaggedNode> {
    let mut out = Vec::new();
    for group in block.groups() {
        for n in group.dense_nodes() {
            if n.tags().next().is_some() {
                out.extend(tagged_node(n.id(), n.lat(), n.lon(), n.tags()));
            }
        }
        for n in group.nodes() {
            out.extend(tagged_node(n.id(), n.lat(), n.lon(), n.tags()));
        }
    }
    out
}

enum MotorwayWay {
    Link(LinkWay),
    TrunkLink(LinkWay),
    Motorway(MainWay),
    Trunk(MainWay),
    /// Any other road asked for by id: its `ref`.
    Road(i64, String),
}

/// A motorway or trunk way, as the junction pass reads it.
struct MainWay {
    id: i64,
    road: String,
    refs: Vec<i64>,
    oneway: Oneway,
    /// Its sign tags, when it carries any (see [`RawNetwork::branches`]).
    sign: Option<LinkWay>,
}

/// The sign and advisory tags of a ramp way.
fn link_way(refs: Vec<i64>, tags: &[(&str, &str)]) -> LinkWay {
    let get = |key: &str| {
        tags.iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| *v)
            .unwrap_or("")
    };
    let advisory = |suffix: &str| {
        [
            format!("maxspeed:advisory:{suffix}"),
            "maxspeed:advisory".into(),
        ]
        .iter()
        .find_map(|key| parse_advisory_mph(get(key)))
    };
    LinkWay {
        refs,
        oneway: Oneway::parse(get("oneway")),
        destination: crate::world::spoken_name::spoken_name(
            get("destination"),
            Some(get("destination:en")),
        ),
        destination_ref: get("destination:ref").trim().to_string(),
        destination_en: get("destination:lang:en").trim().to_string(),
        destination_fr: get("destination:lang:fr").trim().to_string(),
        destination_ref_en: get("destination:ref:lang:en").trim().to_string(),
        destination_ref_fr: get("destination:ref:lang:fr").trim().to_string(),
        destination_street: get("destination:street").trim().to_string(),
        destination_ref_to: get("destination:ref:to").trim().to_string(),
        junction_ref: get("junction:ref").trim().to_string(),
        advisory_along: advisory("forward"),
        advisory_against: advisory("backward"),
    }
}

impl LinkWay {
    /// Whether the way carries any sign tag the read uses.
    pub fn signed(&self) -> bool {
        [
            &self.destination,
            &self.destination_ref,
            &self.destination_en,
            &self.destination_fr,
            &self.destination_ref_en,
            &self.destination_ref_fr,
            &self.destination_street,
            &self.destination_ref_to,
        ]
        .iter()
        .any(|t| !t.trim().is_empty())
    }
}

fn motorway_ways_of(block: &PrimitiveBlock, wanted_ways: &HashSet<i64>) -> Vec<MotorwayWay> {
    let mut out = Vec::new();
    for group in block.groups() {
        for way in group.ways() {
            let mut highway = "";
            let mut tags: Vec<(&str, &str)> = Vec::new();
            for (k, v) in way.tags() {
                if k == "highway" {
                    highway = v;
                }
                tags.push((k, v));
            }
            let road = || {
                tags.iter()
                    .find(|(k, _)| *k == "ref")
                    .map(|(_, v)| v.trim().to_string())
                    .unwrap_or_default()
            };
            let main = |tags: &[(&str, &str)]| {
                let sign = link_way(way.refs().collect(), tags);
                MainWay {
                    id: way.id(),
                    road: road(),
                    refs: way.refs().collect(),
                    oneway: sign.oneway,
                    sign: sign.signed().then_some(sign),
                }
            };
            match highway {
                "motorway" => out.push(MotorwayWay::Motorway(main(&tags))),
                "trunk" => out.push(MotorwayWay::Trunk(main(&tags))),
                "motorway_link" => {
                    out.push(MotorwayWay::Link(link_way(way.refs().collect(), &tags)))
                }
                "trunk_link" => out.push(MotorwayWay::TrunkLink(link_way(
                    way.refs().collect(),
                    &tags,
                ))),
                _ if wanted_ways.contains(&way.id()) => {
                    out.push(MotorwayWay::Road(way.id(), road()))
                }
                _ => {}
            }
        }
    }
    out
}

/// Ramp nodes on a public road, flagged when that road is a roundabout.
fn crossroads_of(block: &PrimitiveBlock, link_nodes: &HashSet<i64>) -> Vec<(i64, bool)> {
    let mut out = Vec::new();
    for group in block.groups() {
        for way in group.ways() {
            let (mut highway, mut access, mut roundabout) = ("", "", false);
            for (k, v) in way.tags() {
                match k {
                    "highway" => highway = v,
                    "access" => access = v,
                    "junction" => roundabout = matches!(v, "roundabout" | "circular"),
                    _ => {}
                }
            }
            if !is_public_crossroad(highway, access) {
                continue;
            }
            for id in way.refs() {
                if link_nodes.contains(&id) {
                    out.push((id, roundabout));
                }
            }
        }
    }
    out
}

fn locations_of(block: &PrimitiveBlock, wanted: &HashSet<i64>) -> Vec<(i64, f64, f64)> {
    let mut out = Vec::new();
    for group in block.groups() {
        for n in group.dense_nodes() {
            if wanted.contains(&n.id()) {
                out.push((n.id(), n.lat(), n.lon()));
            }
        }
        for n in group.nodes() {
            if wanted.contains(&n.id()) {
                out.push((n.id(), n.lat(), n.lon()));
            }
        }
    }
    out
}

fn timed<T>(label: &str, path: &Path, f: impl FnOnce() -> Result<T>) -> Result<T> {
    let started = Instant::now();
    let out = f()?;
    println!(
        "  {}: {label} ({:.0} s)",
        path.display(),
        started.elapsed().as_secs_f64()
    );
    Ok(out)
}

/// Read the ramp network from every extract. Overlapping extracts are fine:
/// node ids are global, so a node or way seen twice is kept once.
pub fn read_network(paths: &[impl AsRef<Path>], wanted_ways: &HashSet<i64>) -> Result<RawNetwork> {
    let mut net = RawNetwork::default();
    let mut seen_junction: HashSet<i64> = HashSet::new();
    let mut seen_control: HashSet<i64> = HashSet::new();
    for path in paths {
        let path = path.as_ref();
        let nodes = timed("tagged nodes", path, || each_block(path, tagged_nodes_of))?;
        for node in nodes {
            match node {
                TaggedNode::Junction(j) => {
                    if seen_junction.insert(j.id) {
                        net.junctions.push(j);
                    }
                }
                TaggedNode::Control(c) => {
                    if seen_control.insert(c.id) {
                        net.controls.push(c);
                    }
                }
                TaggedNode::Toll(id) => {
                    net.toll.insert(id);
                }
            }
        }
    }
    net.junctions.sort_by_key(|j| j.id);
    net.controls.sort_by_key(|c| c.id);

    let mut junction_ids: HashSet<i64> = net.junctions.iter().map(|j| j.id).collect();
    let mut motorway_nodes: HashSet<i64> = HashSet::new();
    let mut trunk_nodes: HashSet<i64> = HashSet::new();
    let mut seen_links: HashSet<Vec<i64>> = HashSet::new();
    let mut seen_trunk_links: HashSet<Vec<i64>> = HashSet::new();
    for path in paths {
        let path = path.as_ref();
        let ways = timed("motorway and ramp ways", path, || {
            each_block(path, |b| motorway_ways_of(b, wanted_ways))
        })?;
        for j in untagged_diverges(&ways, &junction_ids) {
            junction_ids.insert(j.id);
            net.junctions.push(j);
        }
        for way in ways {
            let motorway = matches!(way, MotorwayWay::Motorway(_));
            match way {
                MotorwayWay::Link(link) => {
                    if link.refs.len() >= 2 && seen_links.insert(link.refs.clone()) {
                        // A ramp drawn as one-way runs in its node order
                        // unless tagged against it.
                        let reversed = link.oneway == Oneway::Reverse;
                        let two_way = link.oneway == Oneway::Both;
                        let refs = &link.refs;
                        for (i, id) in refs.iter().enumerate() {
                            if !junction_ids.contains(id) {
                                continue;
                            }
                            let before = i.checked_sub(1).map(|b| refs[b]);
                            let after = refs.get(i + 1).copied();
                            let (before, after) = if reversed {
                                (after, before)
                            } else {
                                (before, after)
                            };
                            let through = Through {
                                before,
                                after,
                                two_way,
                                road: String::new(),
                                link: true,
                            };
                            let entry = net.junction_neighbours.entry(*id).or_default();
                            if !entry.contains(&through) {
                                entry.push(through);
                            }
                        }
                        net.links.push(link);
                    }
                }
                MotorwayWay::TrunkLink(link) => {
                    if link.refs.len() >= 2 && seen_trunk_links.insert(link.refs.clone()) {
                        net.trunk_links.push(link);
                    }
                }
                MotorwayWay::Road(id, road) => {
                    net.way_roads.insert(id, road);
                }
                MotorwayWay::Motorway(MainWay {
                    id,
                    road,
                    refs,
                    oneway,
                    sign,
                })
                | MotorwayWay::Trunk(MainWay {
                    id,
                    road,
                    refs,
                    oneway,
                    sign,
                }) => {
                    if wanted_ways.contains(&id) {
                        net.way_roads.insert(id, road.clone());
                    }
                    // A motorway is one-way unless tagged otherwise; a trunk
                    // is two-way unless tagged one-way.
                    let (two_way, reversed) = match oneway {
                        Oneway::Forward => (false, false),
                        Oneway::Reverse => (false, true),
                        Oneway::Both => (true, false),
                        Oneway::Untagged => (!motorway, false),
                    };
                    for (i, id) in refs.iter().enumerate() {
                        if junction_ids.contains(id) {
                            let before = i.checked_sub(1).map(|b| refs[b]);
                            let after = refs.get(i + 1).copied();
                            let (before, after) = if reversed {
                                (after, before)
                            } else {
                                (before, after)
                            };
                            let through = Through {
                                before,
                                after,
                                two_way,
                                road: road.clone(),
                                link: false,
                            };
                            let entry = net.junction_neighbours.entry(*id).or_default();
                            if !entry.contains(&through) {
                                entry.push(through);
                            }
                        }
                    }
                    if let Some(sign) = sign.filter(|_| motorway && !reversed) {
                        if refs.len() >= 2 && junction_ids.contains(&refs[0]) {
                            let at = net.branches.entry(refs[0]).or_default();
                            if !at.iter().any(|b| b.refs == sign.refs) {
                                at.push(sign);
                            }
                        }
                    }
                    if motorway && refs.len() >= 2 && !two_way {
                        let mut along = refs.clone();
                        if reversed {
                            along.reverse();
                        }
                        net.motorway_onward.entry(along[0]).or_default().push(along);
                    }
                    if motorway {
                        motorway_nodes.extend(refs);
                    } else {
                        trunk_nodes.extend(refs);
                    }
                }
            }
        }
    }
    // The extracts' block order is not fixed, so sort for a stable bake.
    net.links.sort_by(|a, b| a.refs.cmp(&b.refs));
    net.trunk_links.sort_by(|a, b| a.refs.cmp(&b.refs));
    for at in net.branches.values_mut() {
        at.sort_by(|a, b| a.refs.cmp(&b.refs));
    }
    for at in net.motorway_onward.values_mut() {
        at.sort();
        at.dedup();
    }
    let link_nodes: HashSet<i64> = net.links.iter().flat_map(|w| w.refs.clone()).collect();
    net.mainline = link_nodes
        .iter()
        .copied()
        .filter(|n| motorway_nodes.contains(n))
        .collect();
    net.trunk = link_nodes
        .iter()
        .copied()
        .filter(|n| trunk_nodes.contains(n))
        .collect();
    net.trunk_link_gores = net
        .trunk_links
        .iter()
        .flat_map(|w| w.refs.iter().copied())
        .filter(|n| motorway_nodes.contains(n) || trunk_nodes.contains(n))
        .collect();
    net.link_junctions = net
        .junction_neighbours
        .iter()
        .filter(|(_, ts)| ts.iter().all(|t| t.link))
        .map(|(id, _)| *id)
        .collect();
    drop(motorway_nodes);
    drop(trunk_nodes);

    for path in paths {
        let path = path.as_ref();
        let found = timed("public roads meeting a ramp", path, || {
            each_block(path, |b| crossroads_of(b, &link_nodes))
        })?;
        for (id, roundabout) in found {
            net.crossroad.insert(id);
            if roundabout {
                net.roundabout.insert(id);
            }
        }
    }

    let mut wanted = link_nodes;
    for through in net.junction_neighbours.values() {
        for t in through {
            wanted.extend(t.before.iter().chain(t.after.iter()));
        }
    }
    for way in net
        .trunk_links
        .iter()
        .chain(net.branches.values().flatten())
    {
        wanted.extend(way.refs.iter().copied());
    }
    for path in paths {
        let path = path.as_ref();
        let found = timed("ramp node locations", path, || {
            each_block(path, |b| locations_of(b, &wanted))
        })?;
        for (id, lat, lon) in found {
            net.locs.entry(id).or_insert((lat, lon));
        }
    }
    for j in net.junctions.iter_mut().filter(|j| j.untagged) {
        if let Some(&(lat, lon)) = net.locs.get(&j.id) {
            (j.lat, j.lon) = (lat, lon);
        }
    }
    net.junctions.retain(|j| j.lat.is_finite());
    net.junctions.sort_by_key(|j| j.id);
    println!(
        "  {} exit junctions, {} ramp ways over {} nodes, {} traffic controls, {} toll booths",
        net.junctions.len(),
        net.links.len(),
        net.locs.len(),
        net.controls.len(),
        net.toll.len()
    );
    Ok(net)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn main_way(refs: &[i64]) -> MotorwayWay {
        MotorwayWay::Motorway(MainWay {
            id: 1,
            road: "I 84".into(),
            refs: refs.to_vec(),
            oneway: Oneway::Forward,
            sign: None,
        })
    }

    fn ramp(refs: &[i64], oneway: Oneway, junction_ref: &str) -> MotorwayWay {
        MotorwayWay::Link(LinkWay {
            refs: refs.to_vec(),
            oneway,
            junction_ref: junction_ref.into(),
            ..LinkWay::default()
        })
    }

    #[test]
    fn a_ramp_leaving_an_untagged_node_is_a_junction_with_its_own_number() {
        let ways = [
            main_way(&[1, 2, 3, 4, 5]),
            // Leaves at 2, numbered on the ramp; leaves at 4, unnumbered.
            ramp(&[2, 20, 21], Oneway::Forward, "24"),
            ramp(&[4, 40], Oneway::Untagged, ""),
            // An on-ramp ends on the road: no exit.
            ramp(&[30, 3], Oneway::Forward, "9"),
            // Tagged oneway=-1, it runs from 5 to 50: it leaves at 5.
            ramp(&[50, 5], Oneway::Reverse, ""),
        ];
        let found = untagged_diverges(&ways, &HashSet::from([1]));
        let got: Vec<(i64, &str)> = found.iter().map(|j| (j.id, j.exit_ref.as_str())).collect();
        assert_eq!(got, vec![(2, "24"), (4, ""), (5, "")]);
        assert!(found.iter().all(|j| j.untagged));
        // A tagged junction is not read again.
        assert!(untagged_diverges(&ways, &HashSet::from([2, 4, 5]))
            .iter()
            .all(|j| j.id != 2 && j.id != 4));
    }
}
