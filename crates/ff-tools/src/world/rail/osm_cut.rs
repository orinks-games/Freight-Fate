//! One OpenStreetMap railway cut from the planet file, read in place of the
//! OpenStreetMap API (brief 04, part 1).
//!
//! The cut is made the way the monthly road refresh makes its road cut
//! (`/mnt/project-files/map-refresh/monthly/README.md`, part 1): the planet
//! is streamed from osm-pds and cut to the map's box, then filtered with
//! `osmium tags-filter RAW w/railway n/railway=level_crossing,crossing` (all
//! tags kept, and every node of the ways), and the legs' road ways are taken
//! from the same raw cut by id with `osmium getid`. The cut's folder holds
//! `rail*.osm.pbf`, `legways.osm.pbf` and a README giving the planet's date.
//!
//! [`Cut::answer`] gives what the API's `/api/0.6/map.json` gives for a box,
//! as far as the readers look: every node in the box, every way with a node
//! in the box, and every node of those ways.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::Duration;

use osmpbf::PrimitiveBlock;
use serde_json::{json, Value};

use super::way_tags::{is_oneway, WayTags};
use crate::http;
use crate::util::Result;
use crate::world::osm::pbf::each_block;

/// Where the rail layer's OpenStreetMap readings come from.
pub enum Ask<'a> {
    /// The live API, one box at a time, 300 ms apart.
    Api(ureq::Agent),
    /// A railway cut of one planet file.
    Cut(&'a Cut),
}

impl Ask<'_> {
    pub fn api() -> Self {
        Ask::Api(http::agent(Some(Duration::from_secs(60))))
    }

    /// What the readings' `source` names.
    pub fn name(&self) -> String {
        match self {
            Ask::Api(_) => "OpenStreetMap API /api/0.6/map.json".into(),
            Ask::Cut(c) => format!(
                "OpenStreetMap planet file of {}, railway cut (osmium tags-filter w/railway \
                 n/railway=level_crossing,crossing), answered as /api/0.6/map.json would",
                c.date
            ),
        }
    }

    /// The day a reading is taken: today from the API, the planet's date
    /// from the cut.
    pub fn day(&self, today: &str) -> String {
        match self {
            Ask::Api(_) => today.to_string(),
            Ask::Cut(c) => c.date.clone(),
        }
    }

    /// The `map.json` answer for a box.
    pub fn answer(&self, min_lat: f64, min_lon: f64, max_lat: f64, max_lon: f64) -> Result<Value> {
        match self {
            Ask::Cut(c) => Ok(c.answer(min_lat, min_lon, max_lat, max_lon)),
            Ask::Api(agent) => {
                let url = format!(
                    "https://api.openstreetmap.org/api/0.6/map.json?bbox={min_lon:.6},{min_lat:.6},{max_lon:.6},{max_lat:.6}"
                );
                let r = http::request(
                    agent,
                    "GET",
                    &url,
                    &[("User-Agent", "ff-tools rail-layer")],
                    None,
                )?;
                if r.status != 200 {
                    return Err(format!(
                        "the OpenStreetMap API answered {} for {url}",
                        r.status
                    ));
                }
                serde_json::from_slice(&r.body).map_err(|e| e.to_string())
            }
        }
    }

    /// The API's courtesy pause between boxes; none for the cut.
    pub fn pause(&self) {
        if let Ask::Api(_) = self {
            std::thread::sleep(Duration::from_millis(300));
        }
    }
}

/// The grid cell of a node index, in degrees.
const CELL_DEG: f64 = 0.01;

struct CutWay {
    id: i64,
    refs: Vec<i64>,
    tags: Vec<(String, String)>,
}

enum Item {
    Node(i64, f64, f64, Vec<(String, String)>),
    Way(CutWay),
}

/// The railway cut, indexed by place.
pub struct Cut {
    /// The planet file's date, `YYYY-MM-DD`.
    pub date: String,
    /// `(id, lat, lon)`, sorted by id.
    nodes: Vec<(i64, f64, f64)>,
    node_tags: HashMap<i64, Vec<(String, String)>>,
    ways: Vec<CutWay>,
    cells: HashMap<(i32, i32), Vec<u32>>,
    node_ways: HashMap<i64, Vec<u32>>,
}

fn cell(lat: f64, lon: f64) -> (i32, i32) {
    (
        (lat / CELL_DEG).floor() as i32,
        (lon / CELL_DEG).floor() as i32,
    )
}

/// OpenStreetMap stores degrees to seven places; read them back as the API
/// writes them, with no binary noise in the last digit.
fn deg(nano: i64) -> f64 {
    (nano as f64 / 100.0).round() / 1e7
}

fn items(block: &PrimitiveBlock) -> Vec<Item> {
    let mut out = Vec::new();
    let own = |k: &str, v: &str| (k.to_string(), v.to_string());
    for group in block.groups() {
        for n in group.dense_nodes() {
            let tags: Vec<_> = n.tags().map(|(k, v)| own(k, v)).collect();
            out.push(Item::Node(
                n.id(),
                deg(n.nano_lat()),
                deg(n.nano_lon()),
                tags,
            ));
        }
        for n in group.nodes() {
            let tags: Vec<_> = n.tags().map(|(k, v)| own(k, v)).collect();
            out.push(Item::Node(
                n.id(),
                deg(n.nano_lat()),
                deg(n.nano_lon()),
                tags,
            ));
        }
        for w in group.ways() {
            out.push(Item::Way(CutWay {
                id: w.id(),
                refs: w.refs().collect(),
                tags: w.tags().map(|(k, v)| own(k, v)).collect(),
            }));
        }
    }
    out
}

/// The railway files of a cut folder: `rail.osm.pbf`, or its parts
/// `rail-*.osm.pbf` where the file was split to fit the shared folder.
fn rail_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("cannot read {}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("rail") && n.ends_with(".osm.pbf"))
        })
        .collect();
    files.sort();
    if files.is_empty() {
        return Err(format!("{}: no rail*.osm.pbf", dir.display()));
    }
    Ok(files)
}

/// The planet's date, from the `planet: YYYY-MM-DD` line of the folder's
/// README.
fn planet_date(dir: &Path) -> Result<String> {
    let text = std::fs::read_to_string(dir.join("README.md")).map_err(|e| {
        format!(
            "{}: no README.md giving the planet's date: {e}",
            dir.display()
        )
    })?;
    text.lines()
        .find_map(|l| l.trim().strip_prefix("planet: "))
        .map(|d| d.trim().to_string())
        .ok_or_else(|| {
            format!(
                "{}: README.md has no \"planet: YYYY-MM-DD\" line",
                dir.display()
            )
        })
}

impl Cut {
    pub fn load(dir: &Path) -> Result<Self> {
        let date = planet_date(dir)?;
        let mut nodes = Vec::new();
        let mut node_tags = HashMap::new();
        let mut ways = Vec::new();
        for path in rail_files(dir)? {
            for item in each_block(&path, items)? {
                match item {
                    Item::Node(id, lat, lon, tags) => {
                        if !tags.is_empty() {
                            node_tags.insert(id, tags);
                        }
                        nodes.push((id, lat, lon));
                    }
                    Item::Way(w) => ways.push(w),
                }
            }
        }
        nodes.sort_unstable_by_key(|n| n.0);
        nodes.dedup_by_key(|n| n.0);
        ways.sort_unstable_by_key(|w: &CutWay| w.id);
        ways.dedup_by_key(|w| w.id);
        let mut cells: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (i, n) in nodes.iter().enumerate() {
            cells.entry(cell(n.1, n.2)).or_default().push(i as u32);
        }
        let mut node_ways: HashMap<i64, Vec<u32>> = HashMap::new();
        for (i, w) in ways.iter().enumerate() {
            for r in &w.refs {
                node_ways.entry(*r).or_default().push(i as u32);
            }
        }
        println!(
            "railway cut of the {date} planet: {} nodes, {} ways",
            nodes.len(),
            ways.len()
        );
        Ok(Self {
            date,
            nodes,
            node_tags,
            ways,
            cells,
            node_ways,
        })
    }

    /// The railway ways through a node, each cut to its points within
    /// `reach_m` of the node (and one beyond each end of that run).
    /// With each, the screen its own tags call for, or an empty string: the
    /// track is disused or abandoned, or tagged tourism or preserved.
    pub fn rail_lines_through(&self, node: i64, reach_m: f64) -> Vec<(Vec<[f64; 2]>, String)> {
        let Some(at) = self.node(node) else {
            return Vec::new();
        };
        self.node_ways
            .get(&node)
            .into_iter()
            .flatten()
            .map(|&i| &self.ways[i as usize])
            .filter(|w| w.tags.iter().any(|(k, _)| k == "railway"))
            .map(|w| {
                let pts: Vec<(f64, f64)> = w.refs.iter().filter_map(|r| self.node(*r)).collect();
                (near_run(&pts, at, reach_m), track_screen(&w.tags))
            })
            .filter(|l| l.0.len() >= 2)
            .collect()
    }

    /// The `railway=level_crossing` nodes within `reach_m` of a place.
    pub fn level_crossings_near(&self, lat: f64, lon: f64, reach_m: f64) -> Vec<i64> {
        let dlat = reach_m / 111_000.0 * 1.2;
        let dlon = dlat / lat.to_radians().cos().max(0.05);
        let (a, b) = (cell(lat - dlat, lon - dlon), cell(lat + dlat, lon + dlon));
        let mut out = Vec::new();
        for y in a.0..=b.0 {
            for x in a.1..=b.1 {
                for &i in self.cells.get(&(y, x)).into_iter().flatten() {
                    let n = self.nodes[i as usize];
                    let level = self.node_tags.get(&n.0).is_some_and(|t| {
                        t.iter()
                            .any(|(k, v)| k == "railway" && v == "level_crossing")
                    });
                    let dy = (n.1 - lat) * 111_320.0;
                    let dx = (n.2 - lon) * 111_320.0 * lat.to_radians().cos();
                    if level && (dx * dx + dy * dy).sqrt() <= reach_m {
                        out.push(n.0);
                    }
                }
            }
        }
        out
    }

    pub fn node(&self, id: i64) -> Option<(f64, f64)> {
        self.nodes
            .binary_search_by_key(&id, |n| n.0)
            .ok()
            .map(|i| (self.nodes[i].1, self.nodes[i].2))
    }

    fn node_json(&self, id: i64, lat: f64, lon: f64) -> Value {
        let mut v = json!({"type": "node", "id": id, "lat": lat, "lon": lon});
        if let Some(tags) = self.node_tags.get(&id) {
            v["tags"] = tags.iter().map(|(k, t)| (k.clone(), json!(t))).collect();
        }
        v
    }

    /// What `/api/0.6/map.json?bbox=` answers for the box, as far as the
    /// rail layer's readers look.
    pub fn answer(&self, min_lat: f64, min_lon: f64, max_lat: f64, max_lon: f64) -> Value {
        let (a, b) = (cell(min_lat, min_lon), cell(max_lat, max_lon));
        let mut inside: Vec<i64> = Vec::new();
        for y in a.0..=b.0 {
            for x in a.1..=b.1 {
                for &i in self.cells.get(&(y, x)).into_iter().flatten() {
                    let n = self.nodes[i as usize];
                    if (min_lat..=max_lat).contains(&n.1) && (min_lon..=max_lon).contains(&n.2) {
                        inside.push(n.0);
                    }
                }
            }
        }
        inside.sort_unstable();
        let mut way_ix: Vec<u32> = inside
            .iter()
            .flat_map(|n| self.node_ways.get(n).into_iter().flatten().copied())
            .collect();
        way_ix.sort_unstable();
        way_ix.dedup();
        let mut wanted: Vec<i64> = inside.clone();
        for &w in &way_ix {
            wanted.extend(&self.ways[w as usize].refs);
        }
        wanted.sort_unstable();
        wanted.dedup();
        let mut elements: Vec<Value> = wanted
            .iter()
            .filter_map(|&id| self.node(id).map(|(lat, lon)| self.node_json(id, lat, lon)))
            .collect();
        for &w in &way_ix {
            let w = &self.ways[w as usize];
            let tags: serde_json::Map<String, Value> =
                w.tags.iter().map(|(k, t)| (k.clone(), json!(t))).collect();
            elements.push(json!({"type": "way", "id": w.id, "nodes": w.refs, "tags": tags}));
        }
        json!({"elements": elements})
    }
}

/// A road way through a level crossing node: its `[ref, name]` and its
/// points, where the cut holds them (`crossroads.osm.pbf` made with its
/// nodes, `osmium getid -r`; an older cut without them gives none).
pub type NodeRoad = ([String; 2], Vec<(f64, f64)>);

pub fn read_node_road_lines(dir: &Path) -> Result<HashMap<i64, Vec<NodeRoad>>> {
    let items = each_block(&dir.join("crossroads.osm.pbf"), items)?;
    let mut coords: HashMap<i64, (f64, f64)> = HashMap::new();
    let mut ways: Vec<CutWay> = Vec::new();
    for it in items {
        match it {
            Item::Node(id, lat, lon, _) => {
                coords.insert(id, (lat, lon));
            }
            Item::Way(w) => ways.push(w),
        }
    }
    let mut map: HashMap<i64, Vec<NodeRoad>> = HashMap::new();
    for w in ways {
        if !w.tags.iter().any(|(k, _)| k == "highway") {
            continue;
        }
        let tag = |key: &str| {
            w.tags
                .iter()
                .find(|(k, _)| k == key)
                .map_or(String::new(), |(_, v)| v.clone())
        };
        let road = [tag("ref"), tag("name")];
        let pts: Vec<(f64, f64)> = w
            .refs
            .iter()
            .filter_map(|r| coords.get(r).copied())
            .collect();
        for r in &w.refs {
            map.entry(*r).or_default().push((road.clone(), pts.clone()));
        }
    }
    Ok(map)
}

/// A road way near a level crossing on a leg's line: its `[ref, name]`,
/// its `highway` tag and its points (`roads-near.osm.pbf`, `follow.rs`).
#[derive(Debug, Clone)]
pub struct NearRoad {
    pub road: [String; 2],
    pub highway: String,
    pub pts: Vec<(f64, f64)>,
    /// The way's id and node ids, so a reader can tell whether it holds a
    /// level crossing node and whether it is in a leg's way list
    /// (`across.rs`).
    pub id: i64,
    pub nodes: Vec<i64>,
    /// `bridge`, `tunnel` or `layer` where the way's tags lift it off or
    /// sink it under the ground, else empty.
    pub level: String,
    /// The way's `access`, `motor_vehicle` and `hgv` tags, as
    /// `key=value` joined by `;`, where any is set (READ).
    pub access: String,
}

impl NearRoad {
    /// The way is closed to the public: `access=private` or `access=no`,
    /// unless `motor_vehicle` or `hgv` opens it (`yes`, `designated`,
    /// `destination`). Such a way the leg's line follows is never the
    /// leg's road (director, 2026-12-31, Kapuskasing tc:7566: the city
    /// point lies on the mill's private road, which crosses the yard
    /// track).
    pub fn private(&self) -> bool {
        closed(&self.access)
    }
}

/// Whether `access` tags written as [`NearRoad::access`] close a way.
pub fn closed(access: &str) -> bool {
    let get = |key: &str| {
        access
            .split(';')
            .find_map(|kv| kv.strip_prefix(key).and_then(|v| v.strip_prefix('=')))
            .unwrap_or_default()
    };
    let opens = |v: &str| matches!(v, "yes" | "designated" | "destination");
    matches!(get("access"), "private" | "no") && !opens(get("motor_vehicle")) && !opens(get("hgv"))
}

/// Every road way in the cut's `roads-near.osm.pbf`: the ways within a
/// few hundred metres of each level crossing a leg's line passes, cut with
/// their nodes (`osmium extract -s complete_ways`). `None` where the cut
/// has no such file (a cut made before 2026-12-30 17:30 UTC).
pub fn read_near_roads(dir: &Path) -> Result<Option<Vec<NearRoad>>> {
    let path = dir.join("roads-near.osm.pbf");
    if !path.exists() {
        return Ok(None);
    }
    let items = each_block(&path, items)?;
    let mut coords: HashMap<i64, (f64, f64)> = HashMap::new();
    let mut ways: Vec<CutWay> = Vec::new();
    for it in items {
        match it {
            Item::Node(id, lat, lon, _) => {
                coords.insert(id, (lat, lon));
            }
            Item::Way(w) => ways.push(w),
        }
    }
    let mut out = Vec::new();
    for w in ways {
        let tag = |key: &str| {
            w.tags
                .iter()
                .find(|(k, _)| k == key)
                .map_or(String::new(), |(_, v)| v.clone())
        };
        let highway = tag("highway");
        if highway.is_empty() {
            continue;
        }
        let pts: Vec<(f64, f64)> = w
            .refs
            .iter()
            .filter_map(|r| coords.get(r).copied())
            .collect();
        let off = |v: String| !v.is_empty() && v != "no";
        let level = if off(tag("bridge")) {
            "bridge"
        } else if off(tag("tunnel")) {
            "tunnel"
        } else if !matches!(tag("layer").as_str(), "" | "0") {
            "layer"
        } else {
            ""
        };
        let access = ["access", "motor_vehicle", "hgv"]
            .iter()
            .filter_map(|k| {
                let v = tag(k);
                (!v.is_empty()).then(|| format!("{k}={v}"))
            })
            .collect::<Vec<_>>()
            .join(";");
        if pts.len() >= 2 {
            out.push(NearRoad {
                road: [tag("ref"), tag("name")],
                highway,
                pts,
                id: w.id,
                nodes: w.refs.clone(),
                level: level.to_string(),
                access,
            });
        }
    }
    Ok(Some(out))
}

/// Why a railway way's own tags say it runs no trains, or "".
pub fn track_screen(tags: &[(String, String)]) -> String {
    let get = |key: &str| tags.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
    match (
        get("railway"),
        get("usage"),
        get("railway:preserved"),
        get("tourism"),
    ) {
        (Some(r @ ("disused" | "abandoned" | "razed")), ..) => format!("osm_railway_{r}"),
        (Some(r), ..) if super::osm_state::CITY.contains(&r) => "light_rail".into(),
        (_, Some("tourism"), ..) => "osm_usage_tourism".into(),
        (_, _, Some("yes"), _) => "osm_railway_preserved".into(),
        (.., Some(_)) => "osm_tourism".into(),
        _ => String::new(),
    }
}

/// The points of a line within `reach_m` of `at`, with one point beyond
/// each end of that run, as `[lat, lon]` rounded like the cut.
pub fn near_run(pts: &[(f64, f64)], at: (f64, f64), reach_m: f64) -> Vec<[f64; 2]> {
    let m = |p: &(f64, f64)| {
        let dy = (p.0 - at.0) * 111_320.0;
        let dx = (p.1 - at.1) * 111_320.0 * at.0.to_radians().cos();
        (dx * dx + dy * dy).sqrt()
    };
    let near: Vec<usize> = (0..pts.len()).filter(|&i| m(&pts[i]) <= reach_m).collect();
    let (Some(&a), Some(&b)) = (near.first(), near.last()) else {
        return Vec::new();
    };
    let (a, b) = (a.saturating_sub(1), (b + 1).min(pts.len() - 1));
    pts[a..=b].iter().map(|p| [p.0, p.1]).collect()
}

/// The `ref`, `name`, `oneway` and `highway` tags of every way in the cut's
/// `legways.osm.pbf`.
pub fn read_way_tags(dir: &Path) -> Result<BTreeMap<i64, WayTags>> {
    let path = dir.join("legways.osm.pbf");
    let ways = each_block(&path, |block| {
        let mut out = Vec::new();
        for group in block.groups() {
            for w in group.ways() {
                let mut t = WayTags {
                    oneway_read: true,
                    ..WayTags::default()
                };
                for (k, v) in w.tags() {
                    match k {
                        "ref" => t.reference = v.to_string(),
                        "name" => t.name = v.to_string(),
                        "oneway" => t.oneway = is_oneway(v),
                        "highway" => t.highway = v.to_string(),
                        _ => {}
                    }
                }
                out.push((w.id(), t));
            }
        }
        out
    })?;
    Ok(ways.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny() -> Cut {
        let mut c = Cut {
            date: "2026-12-21".into(),
            nodes: vec![
                (1, 0.5, 0.5),
                (2, 0.5005, 0.5),
                (3, 0.6, 0.5),
                (4, 0.5, 0.5003),
            ],
            node_tags: HashMap::new(),
            ways: vec![CutWay {
                id: 10,
                refs: vec![1, 2, 3],
                tags: vec![("railway".into(), "rail".into())],
            }],
            cells: HashMap::new(),
            node_ways: HashMap::new(),
        };
        c.node_tags
            .insert(4, vec![("railway".into(), "level_crossing".into())]);
        for (i, n) in c.nodes.iter().enumerate() {
            c.cells.entry(cell(n.1, n.2)).or_default().push(i as u32);
        }
        for r in [1, 2, 3] {
            c.node_ways.insert(r, vec![0]);
        }
        c
    }

    /// Like the API: the nodes in the box, the ways with a node in it, and
    /// every node of those ways, even outside the box.
    #[test]
    fn a_box_answers_like_the_api() {
        let v = tiny().answer(0.4999, 0.4999, 0.5001, 0.5004);
        let el = v["elements"].as_array().unwrap();
        let nodes: Vec<i64> = el
            .iter()
            .filter(|e| e["type"] == "node")
            .map(|e| e["id"].as_i64().unwrap())
            .collect();
        assert_eq!(nodes, vec![1, 2, 3, 4]);
        let way = el.iter().find(|e| e["type"] == "way").unwrap();
        assert_eq!(way["tags"]["railway"], "rail");
        let lc = el.iter().find(|e| e["id"] == 4).unwrap();
        assert_eq!(lc["tags"]["railway"], "level_crossing");
        // A box holding none of the way's nodes gets no way.
        let v = tiny().answer(0.55, 0.49, 0.56, 0.51);
        assert!(v["elements"].as_array().unwrap().is_empty());
    }
}
