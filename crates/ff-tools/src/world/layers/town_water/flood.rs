//! The land flood: whether the road reaches the town over land round
//! the end of a water, or over a road bridge or tunnel.

use std::collections::{HashMap, HashSet};

use super::*;

/// The grid the way round the end of a water is searched on, in metres.
const ROUND_CELL_M: f64 = 50.0;
/// A flood from the road that fills no more squares than this (2.5 square
/// kilometres) is a pond the road point was drawn inside.
const POND_SQUARES: usize = 1000;
/// How many grid squares a bridge end may step outward to reach land.
const LAND_STEPS: i64 = 8;
/// A road point this close to a bridge is on it.
const ON_BRIDGE_M: f64 = 100.0;

impl Water {
    /// Whether the road at `from` reaches the town at `to` without a boat:
    /// over land round the end of `water` (a lake's end, the head of a
    /// cove), or over a road bridge or tunnel. The edges of the water are
    /// drawn as walls on a grid of [`ROUND_CELL_M`] squares that reaches
    /// [`CROSSING_MI`] past both ends; each bridge joins the squares at its
    /// two ends; and the land is flooded from the road to see whether it
    /// reaches the town. A bridge out to an island joins the island and no
    /// more.
    pub(super) fn way_across(&self, water: u32, from: Pt, to: Pt) -> bool {
        let centre = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
        let k = centre.0.to_radians().cos().max(0.05);
        let m_per_deg = M_PER_MI * 69.09;
        let reach_mi = haversine_m(from.0, from.1, to.0, to.1) / M_PER_MI / 2.0 + CROSSING_MI;
        let half = (reach_mi * M_PER_MI / ROUND_CELL_M).ceil() as i64;
        let n = (2 * half + 1) as usize;
        let to_cell = |p: Pt| -> (i64, i64) {
            let x = ((p.1 - centre.1) * k * m_per_deg / ROUND_CELL_M).round() as i64 + half;
            let y = ((p.0 - centre.0) * m_per_deg / ROUND_CELL_M).round() as i64 + half;
            (x, y)
        };
        let inside = |(x, y): (i64, i64)| x >= 0 && y >= 0 && x < n as i64 && y < n as i64;
        let mut wall = vec![false; n * n];
        let dlat = reach_mi / 69.09;
        let dlon = dlat / k;
        let (lo, hi) = (
            cell((centre.0 - dlat, centre.1 - dlon)),
            cell((centre.0 + dlat, centre.1 + dlon)),
        );
        // An edge filed under two cells is drawn twice; that does no harm.
        for y in lo.0..=hi.0 {
            for x in lo.1..=hi.1 {
                for &e in self.edge_cells.get(&(y, x)).into_iter().flatten() {
                    let edge = self.edges[e as usize];
                    if self.water_of[edge.body as usize] != water {
                        continue;
                    }
                    let (a, b) = (to_cell(edge.a), to_cell(edge.b));
                    let steps = ((b.0 - a.0).abs().max((b.1 - a.1).abs()) * 2).max(1);
                    let mut last = a;
                    for s in 0..=steps {
                        let t = s as f64 / steps as f64;
                        let p = (
                            edge.a.0 + t * (edge.b.0 - edge.a.0),
                            edge.a.1 + t * (edge.b.1 - edge.a.1),
                        );
                        let c = to_cell(p);
                        // A diagonal step also fills the corner square, so
                        // the flood cannot slip between two wall squares.
                        for q in [c, (last.0, c.1)] {
                            if inside(q) {
                                wall[q.1 as usize * n + q.0 as usize] = true;
                            }
                        }
                        last = c;
                    }
                }
            }
        }
        // A point drawn onto a wall moves to the nearest open square.
        let open = |p: Pt| -> Option<(i64, i64)> {
            let c = to_cell(p);
            (0..=2i64).find_map(|r| {
                (-r..=r)
                    .flat_map(|dy| (-r..=r).map(move |dx| (c.0 + dx, c.1 + dy)))
                    .find(|&q| inside(q) && !wall[q.1 as usize * n + q.0 as usize])
            })
        };
        let (Some(start), Some(goal)) = (open(from), open(to)) else {
            return false;
        };
        let index = |c: (i64, i64)| c.1 as usize * n + c.0 as usize;
        let mut links: HashMap<usize, Vec<(i64, i64)>> = HashMap::new();
        let mut starts = vec![start];
        let mut structures_seen: HashSet<u32> = HashSet::new();
        let mut seen: HashSet<u32> = HashSet::new();
        for y in lo.0..=hi.0 {
            for x in lo.1..=hi.1 {
                for &i in self.crossing_cells.get(&(y, x)).into_iter().flatten() {
                    if !seen.insert(i) {
                        continue;
                    }
                    let crossing = &self.crossings[i as usize];
                    let on_it = crossing
                        .coords
                        .windows(2)
                        .any(|s| seg_mi(from, s[0], s[1]) * M_PER_MI <= ON_BRIDGE_M);
                    if !structures_seen.insert(crossing.structure) && !on_it {
                        continue;
                    }
                    let st = &self.structures[crossing.structure as usize];
                    // Each end steps outward, away from the middle of the
                    // structure, up to [`LAND_STEPS`] squares, and every open
                    // square on the way counts as its landing: a bridge over a
                    // river narrower than a square lands on its own bank, and
                    // an end drawn into a sliver between two mapped shores
                    // still reaches the land beyond.
                    let land = |p: Pt| -> Vec<(i64, i64)> {
                        let c = st.centre;
                        let (dy, dx) = ((p.0 - c.0) * m_per_deg, (p.1 - c.1) * k * m_per_deg);
                        let len = dy.hypot(dx).max(1.0);
                        (0..=LAND_STEPS)
                            .filter_map(|step| {
                                let d = step as f64 * ROUND_CELL_M / len;
                                let q = to_cell((p.0 + d * (p.0 - c.0), p.1 + d * (p.1 - c.1)));
                                (inside(q) && !wall[index(q)]).then_some(q)
                            })
                            .collect()
                    };
                    let landed: Vec<(i64, i64)> = st.ends.iter().flat_map(|&p| land(p)).collect();
                    // A road on this bridge starts from all of its ends.
                    if on_it {
                        starts.extend(landed.iter().copied());
                    }
                    if let Some((&hub, rest)) = landed.split_first() {
                        for &c in rest {
                            links.entry(index(hub)).or_default().push(c);
                            links.entry(index(c)).or_default().push(hub);
                        }
                    }
                }
            }
        }
        let mut seen_cell = vec![false; n * n];
        for &c in &starts {
            seen_cell[index(c)] = true;
        }
        let mut queue = std::collections::VecDeque::from(starts);
        // A road point drawn inside a pond (a causeway, a loose route line)
        // floods only the pond; it then starts again from the nearest land
        // outside it.
        for _ in 0..3 {
            let mut flooded = 0usize;
            while let Some((x, y)) = queue.pop_front() {
                if (x, y) == goal {
                    return true;
                }
                flooded += 1;
                let over = links.get(&index((x, y))).into_iter().flatten().copied();
                let next = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .map(|(dx, dy)| (x + dx, y + dy))
                    .into_iter()
                    .filter(|&c| inside(c) && !wall[index(c)]);
                for c in next.chain(over) {
                    if !seen_cell[index(c)] {
                        seen_cell[index(c)] = true;
                        queue.push_back(c);
                    }
                }
            }
            if flooded > POND_SQUARES {
                break;
            }
            let outside = (1..=LAND_STEPS * 2).find_map(|r| {
                (-r..=r)
                    .flat_map(|dy| (-r..=r).map(move |dx| (start.0 + dx, start.1 + dy)))
                    .find(|&q| inside(q) && !wall[index(q)] && !seen_cell[index(q)])
            });
            let Some(c) = outside else { break };
            seen_cell[index(c)] = true;
            queue.push_back(c);
        }
        false
    }
}
