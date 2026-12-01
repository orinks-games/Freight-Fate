//! Read only what falls inside a few boxes out of a country-sized `.osm.pbf`.
//! No location index of the whole file is built. Three passes: the ways that
//! pass the filter give the node ids they reference (a sorted id list, the
//! one country-sized structure, 8 bytes an id); then a node is kept only if
//! it is inside a box and either on such a way or tagged as wanted; then the
//! ways are read again with their refs cut to the nodes kept. Memory is the
//! referenced-id list plus the in-box way nodes. The border and by-id readers
//! follow the same multi-pass shape.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use osmpbf::{Element, PrimitiveBlock, RelMemberType};

use super::common::haversine_mi;
use crate::util::Result;
use crate::world::osm::pbf::each_block;

type Tags = Vec<(String, String)>;

/// A predicate over an element's tags.
pub type TagFilter = dyn Fn(&[(&str, &str)]) -> bool + Sync;

/// A latitude/longitude box, degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BBox {
    pub s: f64,
    pub w: f64,
    pub n: f64,
    pub e: f64,
}

impl BBox {
    /// A box `pad_mi` out from a point. The longitude pad uses a floor of 20
    /// miles per degree, as the Python pipeline did, so it stays finite near
    /// the pole.
    pub fn around(lat: f64, lon: f64, pad_mi: f64) -> BBox {
        let dlat = pad_mi / 69.0;
        let dlon = pad_mi / (69.0 * lat.to_radians().cos()).max(20.0);
        BBox {
            s: lat - dlat,
            w: lon - dlon,
            n: lat + dlat,
            e: lon + dlon,
        }
    }

    pub fn contains(&self, lat: f64, lon: f64) -> bool {
        lat >= self.s && lat <= self.n && lon >= self.w && lon <= self.e
    }
}

/// What lay inside the boxes.
#[derive(Debug, Default, Clone)]
pub struct Clip {
    pub nodes: HashMap<i64, (f64, f64)>,
    pub node_tags: HashMap<i64, Tags>,
    pub ways: Vec<ClipWay>,
}

/// A way that touches the boxes, its refs cut to the nodes kept.
#[derive(Debug, Clone)]
pub struct ClipWay {
    pub id: i64,
    pub tags: Tags,
    pub refs: Vec<i64>,
    /// Indexes into `refs` whose node did not follow the one before it in
    /// the source way: the nodes between lay outside the boxes. The two are
    /// not joined by road as far as this clip knows, so a graph must not
    /// draw an edge across the gap.
    pub gaps: Vec<usize>,
}

/// Which boxes can hold a point, looked up by 0.1 degree cell.
struct BoxGrid<'a> {
    boxes: &'a [BBox],
    cells: HashMap<(i32, i32), Vec<usize>>,
}

fn cell_of(v: f64) -> i32 {
    (v * 10.0).floor() as i32
}

impl<'a> BoxGrid<'a> {
    fn new(boxes: &'a [BBox]) -> Self {
        let mut cells: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (i, b) in boxes.iter().enumerate() {
            for la in cell_of(b.s)..=cell_of(b.n) {
                for lo in cell_of(b.w)..=cell_of(b.e) {
                    cells.entry((la, lo)).or_default().push(i);
                }
            }
        }
        BoxGrid { boxes, cells }
    }

    fn contains(&self, lat: f64, lon: f64) -> bool {
        self.cells
            .get(&(cell_of(lat), cell_of(lon)))
            .is_some_and(|ix| ix.iter().any(|&i| self.boxes[i].contains(lat, lon)))
    }
}

fn owned(tags: &[(&str, &str)]) -> Tags {
    tags.iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// A way's refs in order, keeping only nodes present in `nodes`.
pub fn filter_refs(refs: &[i64], nodes: &HashMap<i64, (f64, f64)>) -> Vec<i64> {
    refs.iter()
        .copied()
        .filter(|r| nodes.contains_key(r))
        .collect()
}

/// [`filter_refs`], plus where the kept refs skip over dropped ones (see
/// [`ClipWay::gaps`]).
pub fn cut_refs(refs: &[i64], nodes: &HashMap<i64, (f64, f64)>) -> (Vec<i64>, Vec<usize>) {
    let mut kept = Vec::new();
    let mut gaps = Vec::new();
    let mut dropped = false;
    for r in refs {
        if nodes.contains_key(r) {
            if dropped && !kept.is_empty() {
                gaps.push(kept.len());
            }
            kept.push(*r);
            dropped = false;
        } else {
            dropped = true;
        }
    }
    (kept, gaps)
}

/// The plain mean of a way's resolved nodes.
pub fn way_centroid(clip: &Clip, w: &ClipWay) -> Option<(f64, f64)> {
    let pts: Vec<(f64, f64)> = w
        .refs
        .iter()
        .filter_map(|r| clip.nodes.get(r).copied())
        .collect();
    if pts.is_empty() {
        return None;
    }
    let n = pts.len() as f64;
    Some((
        pts.iter().map(|p| p.0).sum::<f64>() / n,
        pts.iter().map(|p| p.1).sum::<f64>() / n,
    ))
}

type KeptNode = (i64, f64, f64, Option<Tags>);

fn way_node_ids(block: &PrimitiveBlock, way_keep: &TagFilter) -> Vec<i64> {
    let mut out = Vec::new();
    for group in block.groups() {
        for w in group.ways() {
            let tags: Vec<(&str, &str)> = w.tags().collect();
            if way_keep(&tags) {
                out.extend(w.refs());
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

fn nodes_in(
    block: &PrimitiveBlock,
    grid: &BoxGrid,
    wanted: &[i64],
    node_tag_keep: &TagFilter,
) -> Vec<KeptNode> {
    let mut out = Vec::new();
    for group in block.groups() {
        for n in group.dense_nodes() {
            if grid.contains(n.lat(), n.lon()) {
                let tags: Vec<(&str, &str)> = n.tags().collect();
                let keep = !tags.is_empty() && node_tag_keep(&tags);
                if keep || wanted.binary_search(&n.id()).is_ok() {
                    out.push((n.id(), n.lat(), n.lon(), keep.then(|| owned(&tags))));
                }
            }
        }
        for n in group.nodes() {
            if grid.contains(n.lat(), n.lon()) {
                let tags: Vec<(&str, &str)> = n.tags().collect();
                let keep = !tags.is_empty() && node_tag_keep(&tags);
                if keep || wanted.binary_search(&n.id()).is_ok() {
                    out.push((n.id(), n.lat(), n.lon(), keep.then(|| owned(&tags))));
                }
            }
        }
    }
    out
}

fn ways_touching(
    block: &PrimitiveBlock,
    nodes: &HashMap<i64, (f64, f64)>,
    way_keep: &TagFilter,
) -> Vec<ClipWay> {
    let mut out = Vec::new();
    for group in block.groups() {
        for w in group.ways() {
            let tags: Vec<(&str, &str)> = w.tags().collect();
            if !way_keep(&tags) {
                continue;
            }
            let refs: Vec<i64> = w.refs().collect();
            let (kept, gaps) = cut_refs(&refs, nodes);
            if !kept.is_empty() {
                out.push(ClipWay {
                    id: w.id(),
                    tags: owned(&tags),
                    refs: kept,
                    gaps,
                });
            }
        }
    }
    out
}

/// Read the ways (passing `way_keep`) that touch `boxes`, with the nodes of
/// those ways that lie inside them. Node tags are kept for nodes passing `node_tag_keep`. A way present
/// in several extracts is kept once.
pub fn read_clip(
    paths: &[PathBuf],
    boxes: &[BBox],
    way_keep: &TagFilter,
    node_tag_keep: &TagFilter,
) -> Result<Clip> {
    let grid = BoxGrid::new(boxes);
    let mut clip = Clip::default();
    let mut wanted: Vec<i64> = Vec::new();
    for path in paths {
        wanted.extend(each_block(path, |b| way_node_ids(b, way_keep))?);
    }
    wanted.sort_unstable();
    wanted.dedup();
    for path in paths {
        let found = each_block(path, |b| nodes_in(b, &grid, &wanted, node_tag_keep))?;
        for (id, lat, lon, tags) in found {
            clip.nodes.insert(id, (lat, lon));
            if let Some(t) = tags {
                clip.node_tags.insert(id, t);
            }
        }
    }
    let mut seen = HashSet::new();
    for path in paths {
        for w in each_block(path, |b| ways_touching(b, &clip.nodes, way_keep))? {
            if seen.insert(w.id) {
                clip.ways.push(w);
            }
        }
    }
    clip.ways.sort_by_key(|w| w.id);
    Ok(clip)
}

#[derive(Default)]
struct Wanted {
    nodes: HashSet<i64>,
    ways: HashSet<i64>,
    relations: HashSet<i64>,
}

/// The tags of named objects, keyed as given (`"node/1"`, `"way/2"`,
/// `"relation/3"`). Refs that do not parse are ignored.
pub fn read_object_tags(
    paths: &[PathBuf],
    refs: &[String],
) -> Result<HashMap<String, Vec<(String, String)>>> {
    let mut want = Wanted::default();
    for r in refs {
        let Some((kind, id)) = r.split_once('/') else {
            continue;
        };
        let Ok(id) = id.parse::<i64>() else { continue };
        match kind {
            "node" => want.nodes.insert(id),
            "way" => want.ways.insert(id),
            "relation" => want.relations.insert(id),
            _ => continue,
        };
    }
    let mut out = HashMap::new();
    if refs.is_empty() {
        return Ok(out);
    }
    for path in paths {
        let found = each_block(path, |b| {
            let mut v: Vec<(String, Tags)> = Vec::new();
            for el in b.elements() {
                let (key, tags) = match el {
                    Element::DenseNode(n) if want.nodes.contains(&n.id()) => (
                        format!("node/{}", n.id()),
                        owned(&n.tags().collect::<Vec<_>>()),
                    ),
                    Element::Node(n) if want.nodes.contains(&n.id()) => (
                        format!("node/{}", n.id()),
                        owned(&n.tags().collect::<Vec<_>>()),
                    ),
                    Element::Way(w) if want.ways.contains(&w.id()) => (
                        format!("way/{}", w.id()),
                        owned(&w.tags().collect::<Vec<_>>()),
                    ),
                    Element::Relation(r) if want.relations.contains(&r.id()) => (
                        format!("relation/{}", r.id()),
                        owned(&r.tags().collect::<Vec<_>>()),
                    ),
                    _ => continue,
                };
                v.push((key, tags));
            }
            v
        })?;
        for (k, t) in found {
            out.entry(k).or_insert(t);
        }
    }
    Ok(out)
}

/// The member ways of every administrative boundary relation of one level.
fn boundary_ways(block: &PrimitiveBlock, wanted_level: &str) -> Vec<i64> {
    let mut out = Vec::new();
    for group in block.groups() {
        for rel in group.relations() {
            let (mut admin, mut level) = (false, false);
            for (k, v) in rel.tags() {
                match k {
                    "boundary" => admin = v == "administrative",
                    "admin_level" => level = v == wanted_level,
                    _ => {}
                }
            }
            if admin && level {
                out.extend(
                    rel.members()
                        .filter(|m| m.member_type == RelMemberType::Way)
                        .map(|m| m.member_id),
                );
            }
        }
    }
    out
}

/// Each consecutive node pair of an `admin_level=2` boundary, kept when
/// either end is within reach of any `(lat, lon, reach_mi)` point.
pub fn border_segments(
    paths: &[PathBuf],
    near: &[(f64, f64, f64)],
) -> Result<Vec<[(f64, f64); 2]>> {
    boundary_segments(paths, near, "2")
}

/// The same for the boundaries of one `admin_level`: 2 is the national
/// border, 4 a province or state line.
pub fn boundary_segments(
    paths: &[PathBuf],
    near: &[(f64, f64, f64)],
    level: &str,
) -> Result<Vec<[(f64, f64); 2]>> {
    let mut way_ids: Vec<i64> = Vec::new();
    for path in paths {
        way_ids.extend(each_block(path, |b| boundary_ways(b, level))?);
    }
    way_ids.sort_unstable();
    way_ids.dedup();
    if way_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut ways: HashMap<i64, Vec<i64>> = HashMap::new();
    for path in paths {
        let found = each_block(path, |b| {
            let mut v = Vec::new();
            for group in b.groups() {
                for w in group.ways() {
                    if way_ids.binary_search(&w.id()).is_ok() {
                        v.push((w.id(), w.refs().collect::<Vec<i64>>()));
                    }
                }
            }
            v
        })?;
        for (id, refs) in found {
            ways.entry(id).or_insert(refs);
        }
    }
    let mut node_ids: Vec<i64> = ways.values().flatten().copied().collect();
    node_ids.sort_unstable();
    node_ids.dedup();
    let mut located: HashMap<i64, (f64, f64)> = HashMap::new();
    for path in paths {
        let found = each_block(path, |b| {
            let mut v = Vec::new();
            for group in b.groups() {
                for n in group.dense_nodes() {
                    if node_ids.binary_search(&n.id()).is_ok() {
                        v.push((n.id(), n.lat(), n.lon()));
                    }
                }
                for n in group.nodes() {
                    if node_ids.binary_search(&n.id()).is_ok() {
                        v.push((n.id(), n.lat(), n.lon()));
                    }
                }
            }
            v
        })?;
        for (id, lat, lon) in found {
            located.insert(id, (lat, lon));
        }
    }
    let mut ids: Vec<i64> = ways.keys().copied().collect();
    ids.sort_unstable();
    let mut out = Vec::new();
    for id in ids {
        let pts: Vec<(f64, f64)> = ways[&id]
            .iter()
            .filter_map(|r| located.get(r).copied())
            .collect();
        out.extend(segments_near(&pts, near));
    }
    Ok(out)
}

/// The consecutive pairs of `pts` with an end within reach of a `near` point.
pub fn segments_near(pts: &[(f64, f64)], near: &[(f64, f64, f64)]) -> Vec<[(f64, f64); 2]> {
    let close = |p: (f64, f64)| {
        near.iter()
            .any(|&(la, lo, reach)| haversine_mi(p.0, p.1, la, lo) <= reach)
    };
    pts.windows(2)
        .filter(|w| close(w[0]) || close(w[1]))
        .map(|w| [w[0], w[1]])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bbox_pad_uses_the_python_lon_floor() {
        let b = BBox::around(80.0, 10.0, 20.0);
        assert!((b.e - 10.0 - 1.0).abs() < 1e-9, "{b:?}");
        let b = BBox::around(0.0, 0.0, 69.0);
        assert!((b.n - 1.0).abs() < 1e-9 && (b.e - 1.0).abs() < 1e-9);
        assert!(b.contains(0.5, -0.5) && !b.contains(1.5, 0.0));
    }

    #[test]
    fn way_refs_keep_order_and_drop_outside_nodes() {
        let nodes: HashMap<i64, (f64, f64)> =
            [(5, (0.0, 0.0)), (2, (1.0, 1.0)), (9, (2.0, 2.0))].into();
        assert_eq!(filter_refs(&[5, 7, 2, 8, 9], &nodes), vec![5, 2, 9]);
    }

    #[test]
    fn centroid_is_plain_mean() {
        let mut clip = Clip::default();
        clip.nodes.insert(1, (0.0, 0.0));
        clip.nodes.insert(2, (2.0, 4.0));
        clip.nodes.insert(3, (4.0, 2.0));
        let w = ClipWay {
            id: 1,
            tags: vec![],
            refs: vec![1, 2, 3, 99],
            gaps: vec![],
        };
        assert_eq!(way_centroid(&clip, &w), Some((2.0, 2.0)));
        let empty = ClipWay {
            id: 2,
            tags: vec![],
            refs: vec![],
            gaps: vec![],
        };
        assert_eq!(way_centroid(&clip, &empty), None);
    }

    #[test]
    fn cut_refs_marks_where_a_way_left_the_boxes() {
        let nodes: HashMap<i64, (f64, f64)> = [1, 2, 4, 5, 7]
            .into_iter()
            .map(|id| (id, (0.0, 0.0)))
            .collect();
        // 0 and 3 and 6 are outside: a lead-in is no gap, the two holes are.
        let (kept, gaps) = cut_refs(&[0, 1, 2, 3, 4, 5, 6, 7, 8], &nodes);
        assert_eq!(kept, vec![1, 2, 4, 5, 7]);
        assert_eq!(gaps, vec![2, 4]);
    }

    #[test]
    fn grid_finds_boxes_across_cell_edges() {
        let boxes = [
            BBox::around(43.65, -79.38, 3.0),
            BBox::around(10.0, 10.0, 1.0),
        ];
        let g = BoxGrid::new(&boxes);
        assert!(g.contains(43.65, -79.38));
        assert!(g.contains(10.0, 10.0));
        assert!(!g.contains(43.65, -78.0));
    }

    #[test]
    fn border_segments_keep_pairs_with_an_end_in_reach() {
        let pts = [(0.0, 0.0), (0.0, 0.1), (0.0, 5.0), (0.0, 10.0)];
        let near = [(0.0, 0.0, 10.0)];
        let segs = segments_near(&pts, &near);
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[1], [(0.0, 0.1), (0.0, 5.0)]);
    }

    /// Reads a ~3 mi box around Toronto from the country extract. Ignored:
    /// the file is 6.5 GB. Run with `--ignored --nocapture`.
    #[test]
    #[ignore = "needs E:/osm/canada-latest.osm.pbf"]
    fn clip_reads_a_toronto_box_from_the_canada_extract() {
        let path = PathBuf::from("E:/osm/canada-latest.osm.pbf");
        if !path.exists() {
            println!("skipped: {} is absent", path.display());
            return;
        }
        let t = std::time::Instant::now();
        let boxes = [BBox::around(43.6532, -79.3832, 3.0)];
        let clip = read_clip(
            &[path],
            &boxes,
            &|tags| tags.iter().any(|(k, _)| *k == "highway"),
            &|tags| {
                tags.iter()
                    .any(|(k, v)| *k == "highway" && *v == "traffic_signals")
            },
        )
        .expect("read");
        println!(
            "nodes={} ways={} node_tags={} seconds={:.1}",
            clip.nodes.len(),
            clip.ways.len(),
            clip.node_tags.len(),
            t.elapsed().as_secs_f64()
        );
        assert!(!clip.nodes.is_empty());
        assert!(!clip.ways.is_empty());
    }
}
