//! The limit the router times each street edge at: the one the stored
//! segment will give the game, by the span rules (`street_spans.rs`). A
//! tagged edge keeps its own reading. An untagged edge takes what
//! [`street_chain::street_limit`] gives an untagged street there: the
//! statute in town or outside, else assumed. A roundabout edge counts as
//! untagged, as a junction piece does in the stored segment.
//!
//! DERIVED, and an estimate of the segment's limit, not a copy: a path is
//! not known while it is searched, so an untagged stretch between two
//! readings, which the segment fills from the readings beside it, is timed
//! here at the statute, as is a short untagged end that the segment gives
//! the reading beside it (rule 4), and a stretch under 420 feet is not
//! folded. The
//! bake's report counts the chains where the router's price and the stored
//! chain's disagree.

use std::collections::HashMap;

use ff_core::pyfmt::round_py_n;

use super::router::RouteGraph;
use super::segments::{resolve_speed, JUNCTION_LINK};
use super::street_chain::{street_limit, LimitTable, StretchPlace};
use super::town::TownJudge;

/// Whether each edge's midpoint is in town, by node pair, for one state:
/// the graphs of one city's sites overlap, and the boundary test is the
/// slow part of a fill.
#[derive(Default)]
pub struct TownCache {
    state: String,
    in_town: HashMap<(i64, i64), bool>,
}

/// Fill `g.fill_mph` with the limit the game will drive on every public
/// edge but a junction link, which takes the street it leaves.
pub fn fill_limits(
    g: &mut RouteGraph,
    judge: &dyn TownJudge,
    limits: &LimitTable,
    state: &str,
    cache: &mut TownCache,
) {
    if cache.state != state {
        cache.state = state.to_string();
        cache.in_town.clear();
    }
    let mut fill = HashMap::new();
    for (&from, edges) in &g.edges {
        for edge in edges {
            if edge.road.as_ref() == JUNCTION_LINK {
                continue;
            }
            let pair = (from.min(edge.to), from.max(edge.to));
            if fill.contains_key(&pair) {
                continue;
            }
            let roundabout = g.roundabout.contains(&(from, edge.to));
            let mut place = StretchPlace {
                read_mph: edge.mph.filter(|_| !roundabout),
                // A service way lies at the chain's ends, past the driveway.
                past_driveway: g.service.contains(&(from, edge.to)),
                fallback_mph: resolve_speed(&[], &edge.road),
                ..StretchPlace::default()
            };
            if place.read_mph.is_none() && !place.past_driveway {
                let (Some(pa), Some(pb)) = (g.nodes.get(&from), g.nodes.get(&edge.to)) else {
                    continue;
                };
                let lat = round_py_n((pa.0 + pb.0) / 2.0, 4);
                let lon = round_py_n((pa.1 + pb.1) / 2.0, 4);
                let in_town = *cache
                    .in_town
                    .entry(pair)
                    .or_insert_with(|| judge.in_town_in(state, lat, lon));
                if in_town {
                    place.town_mi = edge.miles;
                } else {
                    place.rural_mi = edge.miles;
                    if g.major.contains(&(from, edge.to)) {
                        place.major_mi = edge.miles;
                    }
                }
            }
            fill.insert(pair, street_limit(&place, limits, state).0);
        }
    }
    g.fill_mph = fill;
}
