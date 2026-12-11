//! The street detail on hand-built maps, ported from the Python
//! `test_street_chain.py`. The kept-chain matcher and the truck-stop cases
//! belong to tools that are not ported.

use std::collections::HashMap;

use super::clip::{Clip, ClipWay};
use super::router::*;
use super::segments::{collapse_segments, RawEdge, Segment};
use super::street_chain::*;
use super::town::TownJudge;
use crate::pyjson;
use crate::util::repo_root;

struct Fixed(bool);

impl TownJudge for Fixed {
    fn in_town(&self, _lat: f64, _lon: f64) -> bool {
        self.0
    }

    fn source_text(&self) -> &str {
        "fixture"
    }
}

type Tags = Vec<(String, String)>;

fn tags(pairs: &[(&str, &str)]) -> Tags {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn limits() -> LimitTable {
    LimitTable::load(&repo_root().join("data/street_limits.json")).unwrap()
}

/// An exit road (posted 45) west to a signalled corner (1), Terminal Road
/// north past a stop sign (21) drawn just before Side Street (3), then a
/// service drive east from 4 to the warehouse at 5.
fn fixture(exit_maxspeed: &str) -> Clip {
    let nodes = [
        (100, 41.0000, -87.0100),
        (101, 41.0000, -87.0050),
        (1, 41.0000, -87.0000),
        (2, 41.0030, -87.0000),
        (21, 41.0048, -87.0000),
        (3, 41.0050, -87.0000),
        (30, 41.0050, -86.9950),
        (4, 41.0080, -87.0000),
        (5, 41.0080, -86.9950),
        (6, 41.0085, -86.9950),
    ];
    let ways: [(&[i64], Tags); 5] = [
        (
            &[100, 101, 1],
            tags(&[
                ("highway", "primary"),
                ("name", "Exit Road"),
                ("maxspeed", exit_maxspeed),
            ]),
        ),
        (
            &[1, 2, 21, 3, 4],
            tags(&[("highway", "tertiary"), ("name", "Terminal Road")]),
        ),
        (
            &[3, 30],
            tags(&[("highway", "residential"), ("name", "Side Street")]),
        ),
        (
            &[4, 5],
            tags(&[("highway", "service"), ("name", "Warehouse Drive")]),
        ),
        (
            &[5, 6],
            tags(&[("building", "warehouse"), ("name", "Real Warehouse")]),
        ),
    ];
    Clip {
        nodes: nodes
            .iter()
            .map(|&(id, lat, lon)| (id, (lat, lon)))
            .collect(),
        node_tags: HashMap::from([
            (1, tags(&[("highway", "traffic_signals")])),
            (21, tags(&[("highway", "stop"), ("direction", "forward")])),
        ]),
        ways: ways
            .into_iter()
            .enumerate()
            .map(|(i, (refs, tags))| ClipWay {
                id: 10 + i as i64,
                tags,
                refs: refs.to_vec(),
                gaps: vec![],
            })
            .collect(),
    }
}

const WAREHOUSE: (f64, f64) = (41.0080, -86.9950);

struct Baked {
    segments: Vec<Segment>,
    driveway: Option<Driveway>,
    counts: StreetCounts,
}

fn bake(clip: &Clip, start: Start, state: &str, bare_kmh: bool) -> Baked {
    let opts = GraphOpts {
        truck_legal: true,
        yard_roads: true,
        bare_kmh,
    };
    let bounds = target_bounds((41.0, -87.0), WAREHOUSE, &[(41.0, -87.01)]);
    let graph = RoadNet::new(clip, opts).graph(&bounds);
    let max = matches!(start, Start::Near(..)).then_some(8);
    let mut routed = route(&graph, start, WAREHOUSE, 1.2, max).unwrap();
    let (driveway, counts) = annotate(
        &mut routed.segments,
        &routed.path,
        &graph,
        &Fixed(true),
        &limits(),
        state,
    );
    Baked {
        segments: routed.segments,
        driveway,
        counts,
    }
}

fn from_terminal() -> Baked {
    bake(&fixture("45 mph"), Start::Terminal(100), "Illinois", false)
}

fn detail(seg: &Segment) -> &StreetDetail {
    seg.detail.as_ref().expect("annotated")
}

#[test]
fn a_chain_starts_at_the_ramp_terminal_and_is_kept_whole() {
    let chain = from_terminal();
    let roads: Vec<&str> = chain.segments.iter().map(|s| s.road.as_str()).collect();
    assert_eq!(roads, vec!["Exit Road", "Terminal Road", "Warehouse Drive"]);
    assert_eq!(chain.segments[0].cue, "Start on Exit Road.");
    assert_eq!(chain.segments[1].cue, "Turn left onto Terminal Road.");
    // The city-centre chain is still there for the departure.
    let default = bake(
        &fixture("45 mph"),
        Start::Near(41.0, -87.0),
        "Illinois",
        false,
    );
    let roads: Vec<&str> = default.segments.iter().map(|s| s.road.as_str()).collect();
    assert_eq!(roads, vec!["Terminal Road", "Warehouse Drive"]);
}

#[test]
fn each_street_says_whether_its_limit_was_read_or_filled_in() {
    let chain = from_terminal();
    let [exit_road, terminal_road, drive] = &chain.segments[..] else {
        panic!("three streets");
    };
    let exit = detail(exit_road);
    assert_eq!(
        (exit.limit_mph, exit.limit_source, exit.limit_basis),
        (45.0, LimitSource::Read, None)
    );
    let terminal = detail(terminal_road);
    assert_eq!(terminal.limit_source, LimitSource::Statutory);
    assert_eq!(terminal.limit_basis, Some(LimitBasis::Town));
    assert_eq!(Some(terminal.limit_mph), limits().statutory_mph("Illinois"));
    assert_eq!(terminal.limit_mph, 30.0);
    // Past the driveway no district statute reaches: the old default, labelled.
    let drive = detail(drive);
    assert_eq!(
        (drive.limit_mph, drive.limit_source, drive.limit_basis),
        (25.0, LimitSource::Assumed, None)
    );
}

#[test]
fn controls_are_read_at_the_turn_and_along_the_street() {
    let chain = from_terminal();
    let [exit_road, terminal_road, drive] = &chain.segments[..] else {
        panic!("three streets");
    };
    // The signal on the turn node; the stop sign drawn before Side Street,
    // facing the truck, binds that intersection.
    let controls = &detail(terminal_road).controls;
    assert_eq!(
        controls[0],
        ControlAt {
            at_mi: 0.0,
            kind: ControlKind::Signal
        }
    );
    assert_eq!(controls[1].kind, ControlKind::Stop);
    assert!(0.3 < controls[1].at_mi && controls[1].at_mi < terminal_road.miles);
    assert!(detail(exit_road).controls.is_empty());
    // The map is silent at the turn into the driveway: no entry, never a guess.
    assert!(detail(drive).controls.is_empty());
    assert_eq!(
        (
            chain.counts.controlled,
            chain.counts.ambiguous,
            chain.counts.conflicts
        ),
        (2, 0, 0)
    );
    // On the city-centre chain the signal is the start, not a corner.
    let default = bake(
        &fixture("45 mph"),
        Start::Near(41.0, -87.0),
        "Illinois",
        false,
    );
    let kinds: Vec<ControlKind> = detail(&default.segments[0])
        .controls
        .iter()
        .map(|c| c.kind)
        .collect();
    assert_eq!(kinds, vec![ControlKind::Stop]);
}

#[test]
fn the_driveway_is_where_the_public_street_ends() {
    let chain = from_terminal();
    let driveway = chain.driveway.expect("a driveway");
    assert!(!driveway.private);
    assert_eq!(driveway.node, 4);
    let miles: Vec<f64> = chain.segments.iter().map(|s| s.miles).collect();
    assert_eq!(
        driveway.at_mi,
        ff_core::pyfmt::round_py_n(miles[0] + miles[1], 2)
    );
    let written = driveway.to_value();
    assert_eq!(
        written.get("kind").and_then(pyjson::Value::as_str),
        Some("service_road")
    );
    assert!(written
        .get("source")
        .and_then(pyjson::Value::as_str)
        .unwrap()
        .starts_with("derived"));
    let default = bake(
        &fixture("45 mph"),
        Start::Near(41.0, -87.0),
        "Illinois",
        false,
    );
    assert_eq!(default.driveway.map(|d| d.node), Some(4));
}

#[test]
fn a_written_segment_carries_its_detail() {
    let chain = from_terminal();
    let written = chain.segments[1].to_value();
    let text = pyjson::dumps(&written, &pyjson::Options::compact());
    assert!(text.contains(r#""limit_source": "statutory""#), "{text}");
    assert!(text.contains(r#""limit_basis": "town""#), "{text}");
    assert!(
        text.contains(r#"{"at_mi": 0.0, "kind": "signal"}"#),
        "{text}"
    );
    // A read limit has no basis key at all.
    let read = pyjson::dumps(&chain.segments[0].to_value(), &pyjson::Options::compact());
    assert!(
        read.contains(r#""limit_source": "read""#) && !read.contains("limit_basis"),
        "{read}"
    );
}

/// A posted 50 in Ontario is 50 km/h: read, and its exact 31.07 mph, never
/// the 30 that a game in km/h speaks as 48.
#[test]
fn canadian_bare_maxspeed_is_kmh() {
    let chain = bake(&fixture("50"), Start::Terminal(100), "Ontario", true);
    let exit = detail(&chain.segments[0]);
    assert_eq!(
        (exit.limit_mph, exit.limit_source),
        (31.07, LimitSource::Read)
    );
    // The unposted street beside it takes the province's 50 km/h built-up
    // default, kept to the cent as the table holds it.
    let terminal = detail(&chain.segments[1]);
    assert_eq!(
        (terminal.limit_mph, terminal.limit_source),
        (31.07, LimitSource::Statutory)
    );
}

/// One unposted two-edge street, judged in town or out.
fn one_street(state: &str, town: bool, major: bool) -> StreetDetail {
    let edges: Vec<RawEdge> = (0..2)
        .map(|_| RawEdge {
            road: "IA 175".to_string(),
            miles: 0.15,
            mph: None,
            roundabout: false,
        })
        .collect();
    let mut segments = collapse_segments(&edges, None, None);
    let mut graph = RouteGraph::default();
    if major {
        graph.major.extend([(0, 1), (1, 2)]);
    }
    let path = RoutePath {
        nodes: vec![0, 1, 2],
        coords: vec![(42.31, -93.57); 3],
        edges,
        kinds: vec![EdgeKind::Street; 2],
        yard_miles: 0.0,
    };
    annotate(&mut segments, &path, &graph, &Fixed(town), &limits(), state);
    segments.remove(0).detail.unwrap()
}

/// IA 175 beside the Love's off I-35: untagged, outside any urban area. It
/// read 20 mph, Iowa's business-district figure, which no sign and no
/// statute puts on that road; Iowa Code 321.285(3) says 55.
#[test]
fn outside_town_the_rural_statute_governs_not_the_district_one() {
    let street = one_street("Iowa", false, false);
    assert_eq!(
        (street.limit_mph, street.limit_source, street.limit_basis),
        (55.0, LimitSource::Statutory, Some(LimitBasis::Rural))
    );
    let in_town = one_street("Iowa", true, false);
    assert_eq!(
        (in_town.limit_mph, in_town.limit_basis),
        (20.0, Some(LimitBasis::TownBusinessAssumed))
    );
}

#[test]
fn a_rural_numbered_highway_and_a_county_road_differ_where_the_code_says() {
    assert_eq!(one_street("Kansas", false, true).limit_mph, 65.0);
    assert_eq!(one_street("Kansas", false, false).limit_mph, 55.0);
    // The truck figure, where the code has one.
    assert_eq!(one_street("Virginia", false, true).limit_mph, 55.0);
    assert_eq!(one_street("Virginia", false, false).limit_mph, 45.0);
    assert_eq!(one_street("Montana", false, true).limit_mph, 65.0);
}

#[test]
fn ontario_and_quebec_fill_from_their_own_codes() {
    for province in ["Ontario", "Quebec"] {
        let town = one_street(province, true, false);
        assert_eq!(
            (town.limit_mph, town.limit_source),
            (31.07, LimitSource::Statutory),
            "{province}"
        );
        let rural = one_street(province, false, false);
        assert_eq!(rural.limit_source, LimitSource::Statutory, "{province}");
        assert_eq!(rural.limit_basis, Some(LimitBasis::Rural), "{province}");
    }
    assert_eq!(one_street("Ontario", false, false).limit_mph, 49.71);
}

#[test]
fn a_place_the_table_does_not_cover_is_labelled_assumed() {
    let table = limits();
    let rural = one_street("Nowhere", false, false);
    assert_eq!(
        (rural.limit_mph, rural.limit_source),
        (table.assumed_rural_mph(), LimitSource::Assumed)
    );
    let town = one_street("Nowhere", true, false);
    assert_eq!(
        (town.limit_mph, town.limit_source),
        (25.0, LimitSource::Assumed)
    );
    assert_eq!(town.limit_basis, Some(LimitBasis::Town));
}

/// Path 0-1-2-3-4, junctions at 1 and 3; a control mid-block at 2, nearer 3.
fn mid_block(control: (ControlKind, Facing), drawn_forward: bool) -> Vec<ControlAt> {
    let miles = [0.1, 0.15, 0.05, 0.1];
    let edges: Vec<RawEdge> = miles
        .iter()
        .map(|&miles| RawEdge {
            road: "A".to_string(),
            miles,
            mph: None,
            roundabout: false,
        })
        .collect();
    let mut segments = collapse_segments(&edges, None, None);
    let mut graph = RouteGraph::default();
    graph.controls.insert(2, control);
    graph.street_deg.extend([(1, 3), (3, 3)]);
    if drawn_forward {
        graph.forward.insert((1, 2));
    }
    let path = RoutePath {
        nodes: vec![0, 1, 2, 3, 4],
        coords: vec![(0.0, 0.0); 5],
        edges,
        kinds: vec![EdgeKind::Street; 4],
        yard_miles: 0.0,
    };
    annotate(
        &mut segments,
        &path,
        &graph,
        &Fixed(true),
        &limits(),
        "Nowhere",
    );
    segments.remove(0).detail.unwrap().controls
}

#[test]
fn a_stop_facing_the_other_way_binds_nothing_but_a_signal_binds_its_junction() {
    let at = |at_mi: f64, kind: ControlKind| vec![ControlAt { at_mi, kind }];
    // Drawn against the truck's travel: a stop binds nobody on this path...
    assert_eq!(
        mid_block((ControlKind::Stop, Facing::Backward), true),
        vec![]
    );
    // ...a signal still means the junction behind it is signalled.
    assert_eq!(
        mid_block((ControlKind::Signal, Facing::Backward), true),
        at(0.1, ControlKind::Signal)
    );
    // With the truck: the junction ahead.
    assert_eq!(
        mid_block((ControlKind::Stop, Facing::Forward), true),
        at(0.3, ControlKind::Stop)
    );
    // Untagged: the nearer junction, here the one ahead.
    assert_eq!(
        mid_block((ControlKind::Stop, Facing::Unstated), false),
        at(0.3, ControlKind::Stop)
    );
}

#[test]
fn control_tags_are_read_as_written() {
    let read = |pairs: &[(&str, &str)]| control_of(&tags(pairs));
    assert_eq!(
        read(&[("highway", "stop"), ("stop", "all")]),
        Some((ControlKind::AllWayStop, Facing::Unstated))
    );
    assert_eq!(
        read(&[
            ("highway", "traffic_signals"),
            ("traffic_signals:direction", "backward")
        ]),
        Some((ControlKind::Signal, Facing::Backward))
    );
    assert_eq!(
        read(&[("highway", "give_way"), ("direction", "NE")]),
        Some((ControlKind::GiveWay, Facing::Unstated))
    );
    assert_eq!(read(&[("highway", "crossing")]), None);
}

#[test]
fn exit_terminals_follow_the_games_destination_exit_rule() {
    let legs = pyjson::loads(
        r#"[{"from": "a", "to": "b", "miles": 50.0, "highway": "I-1", "corridor": {"interchanges": [
            {"at_mi": 1.0, "exit_ref": "1",
             "ramp_terminal_forward": {"node": 11, "lat": 1.0, "lon": 2.0},
             "ramp_terminal_backward": {"node": 12, "lat": 1.0, "lon": 2.0}},
            {"at_mi": 2.0, "exit_ref": "",
             "ramp_terminal_forward": {"node": 21, "lat": 1.0, "lon": 2.0},
             "ramp_terminal_backward": {"node": 22, "lat": 1.0, "lon": 2.0}},
            {"at_mi": 48.0, "exit_ref": "48",
             "ramp_terminal_forward": {"node": 481, "lat": 1.0, "lon": 2.0},
             "ramp_terminal_backward": {"node": 482, "lat": 1.0, "lon": 2.0}}
        ]}}]"#,
    )
    .unwrap();
    let found = exit_terminals(legs.as_array().unwrap());
    let nodes = |city: &str| found[city].iter().map(|t| t.node).collect::<Vec<_>>();
    // Arriving at b (travel a to b): the labelled exit nearest b, forward ramp.
    assert_eq!(nodes("b"), vec![481]);
    // Arriving at a (travel b to a): exit 1, backward ramp. The unlabelled
    // interchange is never the exit.
    assert_eq!(nodes("a"), vec![12]);
    assert_eq!(found["a"][0].exit.direction, "backward");
    assert_eq!(found["a"][0].exit.exit_ref, "1");
    // A signed exit with no number nearer the city gets a chain too, and
    // the numbered exit keeps its own; a rest area's ramp never does.
    let legs = pyjson::loads(
        r#"[{"from": "a", "to": "b", "miles": 50.0, "highway": "I-1", "corridor": {"interchanges": [
            {"at_mi": 45.0, "exit_ref": "45",
             "ramp_terminal_forward": {"node": 451, "lat": 1.0, "lon": 2.0}},
            {"at_mi": 47.0, "exit_ref": "", "via": "NJ 129 North", "destinations": ["Trenton"],
             "ramp_far_end": "surface",
             "ramp_terminal_forward": {"node": 471, "lat": 1.0, "lon": 2.0}},
            {"at_mi": 48.0, "exit_ref": "", "destinations": ["Rest Area"],
             "ramp_far_end": "surface",
             "ramp_terminal_forward": {"node": 481, "lat": 1.0, "lon": 2.0}}
        ]}}]"#,
    )
    .unwrap();
    let unnumbered = exit_terminals(legs.as_array().unwrap());
    let nodes_b: Vec<i64> = unnumbered["b"].iter().map(|t| t.node).collect();
    assert_eq!(nodes_b, vec![451, 471]);
    // The budget from a terminal is the straight line times 1.25.
    let budget = exit_budget_mi(&found["a"][0], (1.0, 2.1));
    assert!((8.5..=8.8).contains(&budget), "{budget}");
}
