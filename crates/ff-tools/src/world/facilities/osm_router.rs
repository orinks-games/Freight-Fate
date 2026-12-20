//! The road-graph router behind `facility-approaches`: for each routable
//! facility, the default chain from the city context and one chain from every
//! ramp terminal a delivery into the city can arrive at, each with its street
//! detail. Ported from the routing half of the Python
//! `build_facility_approaches.py`.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use ff_core::pyfmt::round_py_n;

use super::approaches_record::{
    clean_segment, routed_approach_miles, ApproachTarget, Chain, RouteFailure, RouteOutcome,
    Router, MAX_YARD_STRETCH_MI, OWNER_ALLOWED_LONG_YARD_ROADS,
};
use super::chain_match::{match_path, same_chain, MATCH_SHAPE};
use super::clip::{read_clip, BBox};
use super::outbound::{departure_path, reversed};
use super::replay::{self, ReplayPaths};
use super::router::{
    nearest, route, target_bounds, GraphOpts, RoadNet, RouteGraph, RoutePath, Routed, Start,
};
use super::segments::{collapse_segments, Segment, MAX_SPOKEN_SEGMENTS};
use super::street_chain::{annotate, annotate_way, exit_budget_mi, ExitTerminal, LimitTable};
use super::street_cost::{
    path_secs, priced_time_scale, with_corner_reading, with_replay, with_replay_chain,
    CornerReading,
};
use super::street_fill::{fill_limits, TownCache};
use super::town::TownJudge;
use super::wheel_seconds::segments_wheel_secs;
use crate::pyjson::{Object, Value};
use crate::pyobj;
use crate::util::Result;

/// What the router needs besides the extract.
pub struct RouterInputs {
    pub judge: Box<dyn TownJudge>,
    pub limits: LimitTable,
    /// City key to its ramp terminals, sorted by node.
    pub terminals: BTreeMap<String, Vec<ExitTerminal>>,
    pub max_route_mi: f64,
    pub accessed: String,
    /// A bare `maxspeed` number is km/h (Canada).
    pub bare_kmh: bool,
}

pub struct OsmRouter {
    net: RoadNet,
    inputs: RouterInputs,
    /// The exit chains of the target last routed, until its row takes them.
    exits: RefCell<HashMap<String, Object>>,
    checks: RefCell<PriceCheck>,
    town: RefCell<TownCache>,
    /// Recorded paths to re-annotate on, in place of the search
    /// (`replay.rs`).
    replay: Option<ReplayPaths>,
}

/// The bake's check of the router against what it stores: for each chain,
/// the router's price of the path it chose beside the wheel-seconds
/// estimate of the stored streets (`wheel_seconds`). Where they part by
/// [`PRICE_CHECK_S`] or more, the router chose by a price the game does not
/// drive. A chain cut to its last (or first) streets is counted apart: the
/// router priced streets the stored chain no longer has. A report, not a
/// gate.
#[derive(Default)]
struct PriceCheck {
    chains: usize,
    apart: usize,
    capped: usize,
    capped_apart: usize,
    /// Of `apart`: chains whose router price moves to within the margin once
    /// each edge is timed at its stored segment's limit. The rest part on
    /// corners or street lengths.
    apart_on_limits: usize,
    /// Chains whose two searches ([`CornerReading`]) found one path.
    same_path: usize,
    /// Chains kept from the search that prices a corner at the turn, where
    /// the other search found another path.
    at_turn: usize,
    /// Chains kept from the search that prices a corner after the lookout.
    after_lookout: usize,
}

/// The value of a chain's `corner_reading` field when its streets come from
/// the search that prices each corner after the lookout. A chain without
/// the field comes from the search that prices it at the turn.
pub const AFTER_LOOKOUT: &str = "after_lookout";

/// Of two routings of one chain, one per [`CornerReading`], the one whose
/// stored streets the wheel-seconds estimate prices lower; the at-the-turn
/// one on a tie. Each is `(nodes, segments, item)`. Neither search is
/// exact (see `CornerReading`), so the estimate of what the game will drive
/// decides. True when the chain comes from the after-the-lookout search.
fn cheaper<T>(
    checks: &RefCell<PriceCheck>,
    at_turn: Option<(&[i64], &[Segment], T)>,
    after: Option<(&[i64], &[Segment], T)>,
) -> Option<(T, bool)> {
    let full = priced_time_scale();
    let mut c = checks.borrow_mut();
    match (at_turn, after) {
        (Some(a), Some(b)) if a.0 == b.0 => {
            c.same_path += 1;
            Some((a.2, false))
        }
        (Some(a), Some(b)) => {
            if segments_wheel_secs(b.1, full) < segments_wheel_secs(a.1, full) {
                c.after_lookout += 1;
                Some((b.2, true))
            } else {
                c.at_turn += 1;
                Some((a.2, false))
            }
        }
        (Some(a), None) => {
            c.at_turn += 1;
            Some((a.2, false))
        }
        (None, Some(b)) => {
            c.after_lookout += 1;
            Some((b.2, true))
        }
        (None, None) => None,
    }
}

const PRICE_CHECK_S: f64 = 10.0;

/// A terminal's search budget when it is within the route limit.
fn exit_start(terminal: &ExitTerminal, t: &ApproachTarget, max_route_mi: f64) -> Option<f64> {
    let budget = exit_budget_mi(terminal, (t.lat, t.lon));
    (budget <= max_route_mi).then_some(budget)
}

fn bounds_of(t: &ApproachTarget, terminals: &[ExitTerminal], max_route_mi: f64) -> BBox {
    let starts: Vec<(f64, f64)> = terminals
        .iter()
        .filter(|term| exit_start(term, t, max_route_mi).is_some())
        .map(|term| (term.lat, term.lon))
        .collect();
    target_bounds((t.start_lat, t.start_lon), (t.lat, t.lon), &starts)
}

fn is_road(tags: &[(&str, &str)]) -> bool {
    tags.iter().any(|(k, _)| *k == "highway")
}

fn is_barrier_or_control(tags: &[(&str, &str)]) -> bool {
    tags.iter().any(|(k, v)| {
        *k == "barrier" || (*k == "highway" && ["traffic_signals", "stop", "give_way"].contains(v))
    })
}

impl OsmRouter {
    /// Read the roads around every target out of the extracts.
    pub fn read(
        pbfs: &[PathBuf],
        targets: &[&ApproachTarget],
        inputs: RouterInputs,
    ) -> Result<Self> {
        let none = Vec::new();
        let boxes: Vec<BBox> = targets
            .iter()
            .map(|t| {
                let terminals = inputs.terminals.get(&t.city).unwrap_or(&none);
                bounds_of(t, terminals, inputs.max_route_mi)
            })
            .collect();
        let clip = read_clip(pbfs, &boxes, &is_road, &is_barrier_or_control)?;
        println!(
            "Road graph: {} ways, {} nodes around {} facilities.",
            clip.ways.len(),
            clip.nodes.len(),
            targets.len()
        );
        let opts = GraphOpts {
            truck_legal: true,
            yard_roads: true,
            bare_kmh: inputs.bare_kmh,
        };
        Ok(OsmRouter {
            net: RoadNet::new(&clip, opts),
            inputs,
            exits: RefCell::new(HashMap::new()),
            checks: RefCell::new(PriceCheck::default()),
            town: RefCell::new(TownCache::default()),
            replay: replay::from_env()?,
        })
    }

    /// Count one stored chain in the price check, and with
    /// `FF_PRICE_CHECK=FILE` set write its line there.
    fn check_price(
        &self,
        g: &RouteGraph,
        t: &ApproachTarget,
        kind: &str,
        path: &RoutePath,
        segments: &[Segment],
    ) {
        let full = priced_time_scale();
        let router_s = path_secs(g, &path.nodes, &path.edges, full, None);
        let stored_s = segments_wheel_secs(segments, full);
        let mut stored_limits = vec![f64::NAN; path.edges.len()];
        for seg in segments {
            let mph = seg.detail.as_ref().map_or(seg.speed_mph, |d| d.limit_mph);
            for slot in stored_limits
                .iter_mut()
                .take(seg.end_edge)
                .skip(seg.first_edge)
            {
                *slot = mph;
            }
        }
        let limits: Vec<f64> = stored_limits
            .iter()
            .zip(&path.edges)
            .map(|(mph, e)| {
                if mph.is_nan() {
                    e.mph.unwrap_or(25.0)
                } else {
                    *mph
                }
            })
            .collect();
        let at_stored_s = path_secs(g, &path.nodes, &path.edges, full, Some(&limits));
        let path_mi: f64 = path.edges.iter().map(|e| e.miles).sum();
        let kept_mi: f64 = segments.iter().map(|s| s.raw_miles).sum();
        let capped = path_mi - kept_mi > 0.01;
        let apart = (router_s - stored_s).abs() >= PRICE_CHECK_S;
        let mut checks = self.checks.borrow_mut();
        checks.chains += 1;
        match (capped, apart) {
            (false, true) => {
                checks.apart += 1;
                if (at_stored_s - stored_s).abs() < PRICE_CHECK_S {
                    checks.apart_on_limits += 1;
                }
            }
            (true, true) => {
                checks.capped += 1;
                checks.capped_apart += 1;
            }
            (true, false) => checks.capped += 1,
            (false, false) => {}
        }
        let Some(file) = std::env::var_os("FF_PRICE_CHECK") else {
            return;
        };
        let line = format!(
            "{{\"facility\": \"{}\", \"chain\": \"{kind}\", \"router_s\": {:.1}, \"at_stored_limits_s\": {:.1}, \"stored_s\": {:.1}, \"capped\": {capped}}}\n",
            t.facility_id, router_s, at_stored_s, stored_s
        );
        use std::io::Write;
        if let Ok(mut out) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(file)
        {
            let _ = out.write_all(line.as_bytes());
        }
    }

    /// Route and annotate one chain.
    fn chain(
        &self,
        g: &RouteGraph,
        t: &ApproachTarget,
        start: Start,
        approach_miles: f64,
        max_segments: Option<usize>,
    ) -> std::result::Result<(Routed, Object), RouteFailure> {
        let routing = |reading| {
            with_corner_reading(reading, || {
                let mut routed = route(g, start, (t.lat, t.lon), approach_miles, max_segments)?;
                let notes = annotate(
                    &mut routed.segments,
                    &routed.path,
                    g,
                    self.inputs.judge.as_ref(),
                    &self.inputs.limits,
                    &t.state,
                );
                Ok((routed, notes))
            })
        };
        let at_turn = routing(CornerReading::AtTurn);
        let after = routing(CornerReading::AfterLookout);
        let late = cheaper(
            &self.checks,
            at_turn
                .as_ref()
                .ok()
                .map(|(r, _)| (r.path.nodes.as_slice(), r.segments.as_slice(), ())),
            after
                .as_ref()
                .ok()
                .map(|(r, _)| (r.path.nodes.as_slice(), r.segments.as_slice(), ())),
        )
        .map(|(_, late)| late);
        let (routed, (driveway, counts)) = match late {
            Some(true) => after?,
            Some(false) => at_turn?,
            None => return Err(after.err().unwrap_or(RouteFailure::Disconnected)),
        };
        trace_path(t, start, &routed);
        let kind = match start {
            Start::Terminal(_) => "exit",
            Start::Near(..) => "default",
        };
        self.check_price(g, t, kind, &routed.path, &routed.segments);
        let mut fields = pyobj! { "street_counts" => counts.to_value() };
        if let Some(driveway) = driveway {
            fields.insert("driveway", driveway.to_value());
        }
        if late == Some(true) {
            fields.insert("corner_reading", AFTER_LOOKOUT.into());
        }
        if let Some(moved) = resnapped(g, t, &routed) {
            fields.insert("end_resnapped", moved);
        }
        Ok((routed, fields))
    }

    /// The chain out of the site to where `arrival` starts, routed on its
    /// own so it keeps to one-way streets (`outbound.rs`).
    fn departure(
        &self,
        g: &RouteGraph,
        t: &ApproachTarget,
        arrival: &Routed,
        approach_miles: f64,
    ) -> Option<Value> {
        let start = *arrival.path.nodes.first()?;
        let turned = reversed(g);
        let limits = (
            self.inputs.judge.as_ref(),
            &self.inputs.limits,
            t.state.as_str(),
        );
        let routing = |reading| {
            with_corner_reading(reading, || {
                let (path, mut segments) = with_replay_chain("departure", || {
                    departure_path(
                        g,
                        &turned,
                        &arrival.path,
                        approach_miles,
                        Some(MAX_SPOKEN_SEGMENTS),
                    )
                })?;
                let notes = annotate_way(&mut segments, &path, g, limits, true);
                Some((path, segments, notes))
            })
        };
        let at_turn = routing(CornerReading::AtTurn);
        let after = routing(CornerReading::AfterLookout);
        let (_, late) = cheaper(
            &self.checks,
            at_turn
                .as_ref()
                .map(|(p, s, _)| (p.nodes.as_slice(), s.as_slice(), ())),
            after
                .as_ref()
                .map(|(p, s, _)| (p.nodes.as_slice(), s.as_slice(), ())),
        )?;
        let (path, segments, (driveway, counts)) = if late { after? } else { at_turn? };
        self.check_price(g, t, "departure", &path, &segments);
        let mut chain = pyobj! {
            "terminal_node" => start,
            "total_miles" => round_py_n(segments.iter().map(|s| s.miles).sum(), 2),
            "segments" => written(&segments),
            "street_counts" => counts.to_value(),
        };
        if let Some(driveway) = driveway {
            chain.insert("driveway", driveway.to_value());
        }
        if late {
            chain.insert("corner_reading", AFTER_LOOKOUT.into());
        }
        Some(Value::Object(chain))
    }

    fn exit_chains(&self, g: &RouteGraph, t: &ApproachTarget) -> Object {
        let mut chains: Vec<Value> = Vec::new();
        let mut failed: Vec<Value> = Vec::new();
        let mut fail = |node: i64, code: &str| {
            failed.push(Value::Object(pyobj! {
                "terminal_node" => node,
                "route_failure" => code,
            }));
        };
        for terminal in self.inputs.terminals.get(&t.city).into_iter().flatten() {
            let Some(budget) = exit_start(terminal, t, self.inputs.max_route_mi) else {
                fail(terminal.node, RouteFailure::BeyondRouteLimit.code());
                continue;
            };
            let label = format!("exit:{}", terminal.node);
            let routed = with_replay_chain(&label, || {
                self.chain(g, t, Start::Terminal(terminal.node), budget, None)
            });
            match routed {
                Err(failure) => fail(terminal.node, failure.code()),
                // The yard-stretch rule holds here as on the default chain;
                // no other floor does, because a short chain from a terminal
                // is simply a facility by the exit.
                Ok((routed, _)) if routed.path.yard_miles > MAX_YARD_STRETCH_MI => {
                    fail(terminal.node, RouteFailure::YardTooLong.code());
                }
                Ok((routed, fields)) => {
                    let mut chain = pyobj! {
                        "terminal_node" => terminal.node,
                        "exit" => terminal.exit.to_value(),
                        "total_miles" => routed.total_miles,
                        "segments" => written(&routed.segments),
                    };
                    for (key, value) in fields.iter() {
                        chain.insert(key.clone(), value.clone());
                    }
                    if routed.path.yard_miles != 0.0 {
                        chain.insert("yard_miles", routed.path.yard_miles.into());
                    }
                    chains.push(Value::Object(chain));
                }
            }
        }
        pyobj! { "exit_chains" => chains, "exit_chains_failed" => failed }
    }
}

/// With `FF_CHAIN_TRACE=FILE` set, one JSON line per routed chain: the
/// facility, where it started and the node path, for comparing two bakes
/// street by street. A diagnostic of the tool; nothing in the bake reads it.
fn trace_path(t: &ApproachTarget, start: Start, routed: &Routed) {
    let from = match start {
        Start::Terminal(node) => node.to_string(),
        Start::Near(..) => "city".to_string(),
    };
    trace_nodes(t, &from, &routed.path.nodes);
}

/// One trace line: `from` is the start terminal, `city`, or `matched` for an
/// older chain read back off the map.
fn trace_nodes(t: &ApproachTarget, from: &str, path_nodes: &[i64]) {
    let Some(path) = std::env::var_os("FF_CHAIN_TRACE") else {
        return;
    };
    let nodes: Vec<String> = path_nodes.iter().map(i64::to_string).collect();
    let line = format!(
        "{{\"facility\": \"{}\", \"city\": \"{}\", \"from\": \"{from}\", \"nodes\": [{}]}}\n",
        t.facility_id,
        t.city,
        nodes.join(", ")
    );
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = file.write_all(line.as_bytes());
    }
}

/// DERIVED: where a chain over public roads ends at a node other than the
/// one nearest the endpoint, because the truck cannot legally reach that
/// one (`router::reachable_snap`), how far its end stands from the endpoint.
fn resnapped(g: &RouteGraph, t: &ApproachTarget, routed: &Routed) -> Option<Value> {
    if routed.path.yard_miles != 0.0 {
        return None;
    }
    let last = *routed.path.nodes.last()?;
    let (snap, _) = super::router::nearest(&g.nodes, t.lat, t.lon)?;
    if last == snap {
        return None;
    }
    let (lat, lon) = g.nodes[&last];
    let miles = super::common::haversine_mi(t.lat, t.lon, lat, lon);
    Some(Value::Object(pyobj! {
        "miles" => round_py_n(miles, 2),
        "source" => "derived: the road node nearest the endpoint cannot be reached on \
                     legal streets (one-way streets, gates and truck signs honoured), so the \
                     chain ends at the nearest node that can, this far from the endpoint",
    }))
}

/// With `FF_DISCONNECT_TRACE=FILE` set, one JSON line per default chain the
/// router calls disconnected (`router::disconnect_diag`). A diagnostic of the
/// tool; nothing in the bake reads it.
fn trace_disconnect(t: &ApproachTarget, g: &RouteGraph, start: Start) {
    let Some(path) = std::env::var_os("FF_DISCONNECT_TRACE") else {
        return;
    };
    let line = format!(
        "{{\"facility\": \"{}\", \"city\": \"{}\", \"diag\": {}}}\n",
        t.facility_id,
        t.city,
        super::router::disconnect_diag(g, start, (t.lat, t.lon))
    );
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = file.write_all(line.as_bytes());
    }
}

fn written(segments: &[Segment]) -> Vec<Value> {
    segments
        .iter()
        .map(|seg| clean_segment(&seg.to_value()))
        .collect()
}

/// The row block of a chain whose last link is the facility's own road.
fn yard_road_block(t: &ApproachTarget, routed: &Routed, accessed: &str) -> Value {
    let yard_miles = routed.path.yard_miles;
    let owner_allowed = OWNER_ALLOWED_LONG_YARD_ROADS.contains(&t.facility_id.as_str())
        && yard_miles > MAX_YARD_STRETCH_MI;
    let spoken_as = routed.segments.last().map_or("", |seg| seg.road.as_str());
    Value::Object(pyobj! {
        "miles" => round_py_n(yard_miles, 2),
        "public_miles" => round_py_n(routed.total_miles - yard_miles, 2),
        "spoken_as" => spoken_as,
        "source" => format!(
            "Read: the last link of this chain, at the facility, is the facility's own road, \
             tagged access=private in the local OpenStreetMap extract; the public roads alone \
             do not reach the endpoint. Only its geometry is used: it is spoken as a service \
             road, never by a name or ref of its own, and its miles do not count toward the \
             chain floor. Accessed {accessed}.{}",
            if owner_allowed {
                " The owner allowed this site's long private road by name on 2026-09-17."
            } else {
                ""
            }
        ),
    })
}

impl OsmRouter {
    /// One site's chains, by search, or on its recorded paths under
    /// [`with_replay`].
    fn route_searched(&self, t: &ApproachTarget) -> RouteOutcome {
        let none = Vec::new();
        let terminals = self.inputs.terminals.get(&t.city).unwrap_or(&none);
        let mut g = self
            .net
            .graph(&bounds_of(t, terminals, self.inputs.max_route_mi));
        fill_limits(
            &mut g,
            self.inputs.judge.as_ref(),
            &self.inputs.limits,
            &t.state,
            &mut self.town.borrow_mut(),
        );
        let exits = self.exit_chains(&g, t);
        self.exits.borrow_mut().insert(t.facility_id.clone(), exits);
        let start = Start::Near(t.start_lat, t.start_lon);
        let miles = routed_approach_miles(t);
        let routed = with_replay_chain("default", || {
            self.chain(&g, t, start, miles, Some(MAX_SPOKEN_SEGMENTS))
        });
        match routed {
            Err(failure) => {
                if failure == RouteFailure::Disconnected {
                    trace_disconnect(t, &g, start);
                }
                RouteOutcome::Failed(failure)
            }
            Ok((routed, mut fields)) => {
                if routed.path.yard_miles != 0.0 {
                    let block = yard_road_block(t, &routed, &self.inputs.accessed);
                    fields.insert("yard_road", block);
                }
                if let Some(departure) = self.departure(&g, t, &routed, miles) {
                    fields.insert("departure", departure);
                }
                RouteOutcome::Chain(Chain {
                    segments: routed.segments.iter().map(Segment::to_value).collect(),
                    total_miles: routed.total_miles,
                    yard_miles: routed.path.yard_miles,
                    fields,
                })
            }
        }
    }
}

impl Router for OsmRouter {
    fn route(&self, t: &ApproachTarget) -> RouteOutcome {
        match self.replay.as_ref().and_then(|r| r.get(&t.facility_id)) {
            Some(paths) => with_replay(paths.clone(), || self.route_searched(t)),
            None => self.route_searched(t),
        }
    }

    fn match_chain(&self, t: &ApproachTarget, recorded: &[Value]) -> Option<Value> {
        let none = Vec::new();
        let terminals = self.inputs.terminals.get(&t.city).unwrap_or(&none);
        let g = self
            .net
            .graph(&bounds_of(t, terminals, self.inputs.max_route_mi));
        let failure = |code: &str| Some(Value::Object(pyobj! { "failure" => code }));
        let mut every = g.nodes.clone();
        every.extend(g.yard_nodes.iter().map(|(k, v)| (*k, *v)));
        let Some((end, _)) = nearest(&every, t.lat, t.lon) else {
            return failure(super::chain_match::MATCH_NO_END);
        };
        let path = match match_path(&g, end, recorded) {
            Ok(path) => path,
            Err(code) => return failure(code),
        };
        trace_nodes(t, "matched", &path.nodes);
        let mut segments = collapse_segments(&path.edges, Some(&path.coords), None);
        let (driveway, counts) = annotate(
            &mut segments,
            &path,
            &g,
            self.inputs.judge.as_ref(),
            &self.inputs.limits,
            &t.state,
        );
        let fresh = written(&segments);
        if !same_chain(&fresh, recorded) {
            return failure(MATCH_SHAPE);
        }
        let mut found = pyobj! {
            "segments" => fresh,
            "street_counts" => counts.to_value(),
        };
        if let Some(driveway) = driveway {
            found.insert("driveway", driveway.to_value());
        }
        Some(Value::Object(found))
    }

    fn report(&self) -> Option<String> {
        let c = self.checks.borrow();
        Some(format!(
            "Price check, the router's price of each chain against the estimate of its \
             stored streets (relaxed pacing): {} chains; {} of the {} whole chains differ \
             by {PRICE_CHECK_S} s or more ({} of them only on the limit the router \
             guessed for a street); {} of the {} chains cut to {} streets do. Corner \
             readings: {} chains found one path both ways; of the rest, {} kept the \
             path priced at the turn and {} the path priced after the lookout.",
            c.chains,
            c.apart,
            c.chains - c.capped,
            c.apart_on_limits,
            c.capped_apart,
            c.capped,
            MAX_SPOKEN_SEGMENTS,
            c.same_path,
            c.at_turn,
            c.after_lookout
        ))
    }

    fn exit_fields(&self, t: &ApproachTarget) -> Object {
        self.exits
            .borrow_mut()
            .remove(&t.facility_id)
            .unwrap_or_default()
    }
}
