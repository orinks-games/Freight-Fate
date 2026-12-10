//! The street router and the yard-road rule on tiny hand-built maps, ported
//! from the Python `test_facility_approaches.py` and `test_yard_roads.py`.
//! Those ran the whole row builder; these stop at the route, and the cases
//! that judge a written row (the chain floor on public miles, what a merge
//! keeps) sit with the command's own tests.
//!
//! East of the city context along one parallel, 0.01 degrees of longitude is
//! about 0.52 miles.

use std::collections::HashMap;

use ff_core::pyfmt::round_py_n;

use super::approaches_record::RouteFailure;
use super::clip::{Clip, ClipWay};
use super::common::haversine_mi;
use super::router::*;
use super::segments::{JUNCTION_LINK, UNNAMED_SERVICE};
use super::yard_roads::{is_blocking_barrier, is_yard_road};

type Tags = Vec<(String, String)>;
type Way<'a> = (&'a [i64], &'a [(&'a str, &'a str)]);

fn tags(pairs: &[(&str, &str)]) -> Tags {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

struct Map {
    nodes: HashMap<i64, (f64, f64)>,
    node_tags: HashMap<i64, Tags>,
}

impl Map {
    fn new(nodes: &[(i64, f64, f64)]) -> Self {
        Map {
            nodes: nodes
                .iter()
                .map(|&(id, lat, lon)| (id, (lat, lon)))
                .collect(),
            node_tags: HashMap::new(),
        }
    }

    fn gate(mut self, node: i64) -> Self {
        self.node_tags.insert(node, tags(&[("barrier", "gate")]));
        self
    }

    fn clip(&self, ways: &[Way]) -> Clip {
        Clip {
            nodes: self.nodes.clone(),
            node_tags: self.node_tags.clone(),
            ways: ways
                .iter()
                .enumerate()
                .map(|(i, (refs, t))| ClipWay {
                    id: 100 + i as i64,
                    tags: tags(t),
                    refs: refs.to_vec(),
                    gaps: vec![],
                })
                .collect(),
        }
    }

    /// Route from the city context at node 1 to node `end`, as the facility
    /// command would: yard roads read, truck rules on.
    fn route(&self, ways: &[Way], end: i64) -> Result<Routed, RouteFailure> {
        self.route_clip(&self.clip(ways), end)
    }

    fn route_clip(&self, clip: &Clip, end: i64) -> Result<Routed, RouteFailure> {
        let start = self.nodes[&1];
        let end = self.nodes[&end];
        let opts = GraphOpts {
            truck_legal: true,
            yard_roads: true,
            bare_kmh: false,
        };
        let graph = RoadNet::new(clip, opts).graph(&target_bounds(start, end, &[]));
        let straight = haversine_mi(start.0, start.1, end.0, end.1);
        let approach_miles = round_py_n((straight * 1.25).min(35.0), 1).max(2.1);
        route(
            &graph,
            Start::Near(start.0, start.1),
            end,
            approach_miles,
            Some(8),
        )
    }
}

fn roads(routed: &Routed) -> Vec<&str> {
    routed.segments.iter().map(|s| s.road.as_str()).collect()
}

// Main Street runs east from the city context (1) to the plant entrance (4),
// 1.57 miles. Beyond it the plant's road (4-5-6), and inside the fence a
// short public-tagged lane (6-7) reaches the dock at 7.
fn plant() -> Map {
    Map::new(&[
        (1, 41.0, -87.00),
        (2, 41.0, -86.99),
        (3, 41.0, -86.98),
        (4, 41.0, -86.97),
        (5, 41.0, -86.966),
        (6, 41.0, -86.963),
        (7, 41.0, -86.961),
    ])
}

const MAIN_STREET: Way = (
    &[1, 2, 3, 4],
    &[("highway", "tertiary"), ("name", "Main Street")],
);
const DOCK_LANE: Way = (&[6, 7], &[("highway", "service"), ("name", "Dock Lane")]);
const PUBLIC_PLANT: Way = (
    &[4, 5, 6],
    &[("highway", "service"), ("name", "Plant Road")],
);
const PRIVATE_PLANT: Way = (
    &[4, 5, 6],
    &[
        ("highway", "service"),
        ("name", "Acme Private Drive"),
        ("ref", "PVT 1"),
        ("access", "private"),
    ],
);

#[test]
fn routes_tiny_facility_fixture() {
    let map = Map::new(&[(1, 41.0, -87.0), (2, 41.0, -86.995), (3, 41.0, -86.99)]);
    let routed = map
        .route(
            &[
                (
                    &[1, 2],
                    &[("highway", "tertiary"), ("name", "Terminal Road")],
                ),
                (
                    &[2, 3],
                    &[("highway", "service"), ("name", "Warehouse Drive")],
                ),
                (
                    &[3, 2],
                    &[("building", "warehouse"), ("name", "Real Warehouse")],
                ),
            ],
            3,
        )
        .unwrap();
    assert_eq!(roads(&routed), vec!["Terminal Road", "Warehouse Drive"]);
    assert_eq!(routed.segments[0].cue, "Start on Terminal Road.");
    assert_eq!(routed.segments[1].cue, "Continue onto Warehouse Drive.");
    assert_eq!(routed.path.nodes, vec![1, 2, 3]);
    assert_eq!(routed.path.kinds, vec![EdgeKind::Street, EdgeKind::Service]);
    assert_eq!(routed.total_miles, 0.52);
}

/// Agent drive 2026-09-01: "Turn left onto unnamed public road" into a
/// cross-dock. A nameless way is spoken by its class.
#[test]
fn says_what_an_unnamed_road_is() {
    let map = Map::new(&[
        (1, 41.0, -87.0),
        (2, 41.0, -86.995),
        (3, 41.0, -86.99),
        (4, 41.0, -86.985),
    ]);
    let routed = map
        .route(
            &[
                (
                    &[1, 2],
                    &[("highway", "tertiary"), ("name", "Terminal Road")],
                ),
                (&[2, 3], &[("highway", "residential")]),
                (&[3, 4], &[("highway", "service")]),
            ],
            4,
        )
        .unwrap();
    assert_eq!(
        roads(&routed),
        vec!["Terminal Road", "a side street", "a service road"]
    );
    let spoken: Vec<&str> = routed.segments.iter().map(|s| s.cue.as_str()).collect();
    let spoken = spoken.join(" ");
    assert!(!spoken.contains("unnamed public road"), "{spoken}");
    assert!(spoken.contains("onto a service road"), "{spoken}");
    // The generic labels keep the 15 mph a nameless way gets; the named
    // street keeps its 25.
    let speeds: Vec<f64> = routed.segments.iter().map(|s| s.speed_mph).collect();
    assert_eq!(speeds, vec![25.0, 15.0, 15.0]);
}

fn label(pairs: &[(&str, &str)]) -> Option<String> {
    road_label(&tags(pairs))
}

#[test]
fn road_label_table() {
    // An unnamed slip lane is part of the turn, never a street of its own.
    assert_eq!(
        label(&[("highway", "primary_link")]).as_deref(),
        Some(JUNCTION_LINK)
    );
    // A link's ref is as often an exit number, so only a real name is spoken.
    assert_eq!(
        label(&[("highway", "trunk_link"), ("ref", "12B")]).as_deref(),
        Some(JUNCTION_LINK)
    );
    // A town's main street classed `trunk` is a street; a motorway is not.
    assert_eq!(
        label(&[("highway", "trunk"), ("name", "Main Street")]).as_deref(),
        Some("Main Street")
    );
    assert_eq!(
        label(&[
            ("highway", "trunk"),
            ("motorroad", "yes"),
            ("ref", "US 101")
        ]),
        None
    );
    assert_eq!(label(&[("highway", "motorway"), ("ref", "I 5")]), None);
    // Name and ref, once each.
    assert_eq!(
        label(&[
            ("highway", "primary"),
            ("name", "Gateway Drive"),
            ("ref", "US 2")
        ])
        .as_deref(),
        Some("Gateway Drive (US 2)")
    );
    assert_eq!(
        label(&[
            ("highway", "primary"),
            ("name", "FM 3183"),
            ("ref", "fm 3183")
        ])
        .as_deref(),
        Some("FM 3183")
    );
    assert_eq!(
        label(&[("highway", "secondary"), ("ref", "138")]).as_deref(),
        Some("138")
    );
    // A drive-through, a parking aisle and a busway are `highway=service`
    // and none is a road a combination can use.
    for service in ["drive-through", "drive_through", "parking_aisle", "bus"] {
        let got = label(&[
            ("highway", "service"),
            ("service", service),
            ("name", "Starbucks Drive-Through"),
        ]);
        assert_eq!(got, None, "{service}");
    }
    // The service ways that are how a yard and a dock are reached stay.
    assert_eq!(
        label(&[("highway", "service")]).as_deref(),
        Some(UNNAMED_SERVICE)
    );
    for service in ["driveway", "alley", "yard"] {
        assert_eq!(
            label(&[("highway", "service"), ("service", service)]).as_deref(),
            Some(UNNAMED_SERVICE),
            "{service}"
        );
    }
    // Who upstream says may use it. A permit is a refusal.
    for access in ["permit", "residents", "employees", "emergency", "private"] {
        let got = label(&[
            ("highway", "service"),
            ("access", access),
            ("name", "Route 127 Bike Path"),
        ]);
        assert_eq!(got, None, "{access}");
    }
    // A truck bound for the site is the traffic these name.
    for access in ["customers", "delivery", "destination", "permissive"] {
        assert_eq!(
            label(&[
                ("highway", "service"),
                ("access", access),
                ("name", "Dock Road")
            ])
            .as_deref(),
            Some("Dock Road"),
            "{access}"
        );
    }
}

#[test]
fn a_way_cut_by_the_clip_is_not_joined_across_the_gap() {
    // Node 3 of Main Street fell outside the boxes: 2 and 4 are not joined.
    let map = plant();
    let mut clip = map.clip(&[MAIN_STREET]);
    clip.ways[0].refs = vec![1, 2, 4];
    clip.ways[0].gaps = vec![2];
    assert_eq!(map.route_clip(&clip, 4), Err(RouteFailure::Disconnected));
    clip.ways[0].gaps.clear();
    assert!(map.route_clip(&clip, 4).is_ok());
}

#[test]
fn a_posted_limit_is_read_in_the_countrys_unit() {
    let map = plant();
    let clip = map.clip(&[(
        &[1, 2, 3, 4],
        &[
            ("highway", "tertiary"),
            ("name", "Main Street"),
            ("maxspeed", "50"),
        ],
    )]);
    let bounds = target_bounds(map.nodes[&1], map.nodes[&4], &[]);
    let speed = |bare_kmh: bool| {
        let opts = GraphOpts {
            truck_legal: true,
            yard_roads: false,
            bare_kmh,
        };
        let graph = RoadNet::new(&clip, opts).graph(&bounds);
        route(&graph, Start::Terminal(1), map.nodes[&4], 2.1, None)
            .unwrap()
            .segments[0]
            .speed_mph
    };
    // 50 km/h is its exact conversion, so the game speaks it as 50 again.
    assert_eq!(speed(true), 31.07);
    assert_eq!(speed(false), 50.0);
}

#[test]
fn a_terminal_must_be_on_the_graph() {
    let map = plant();
    let graph = RoadNet::new(
        &map.clip(&[MAIN_STREET]),
        GraphOpts {
            truck_legal: true,
            yard_roads: false,
            bare_kmh: false,
        },
    )
    .graph(&target_bounds(map.nodes[&1], map.nodes[&4], &[]));
    let end = map.nodes[&4];
    assert_eq!(
        route(&graph, Start::Terminal(999), end, 2.1, None).err(),
        Some(RouteFailure::TerminalOffGraph)
    );
    let from_terminal = route(&graph, Start::Terminal(2), end, 2.1, None).unwrap();
    assert_eq!(from_terminal.path.nodes, vec![2, 3, 4]);
}

#[test]
fn snap_distances_and_budget_are_failures_with_their_own_codes() {
    // The endpoint is 1.6 miles past the last road node.
    let far = Map::new(&[(1, 41.0, -87.0), (2, 41.0, -86.99), (9, 41.0, -86.96)]);
    let street: Way = (&[1, 2], &[("highway", "tertiary"), ("name", "Main Street")]);
    assert_eq!(
        far.route(&[street], 9).err(),
        Some(RouteFailure::NoTargetRoad)
    );
    assert_eq!(far.route(&[], 9).err(), Some(RouteFailure::NoStartRoad));
    // A way round exists but is far longer than the search for a facility
    // 0.52 miles off (budget 3.78 miles): north 2.8 miles, across, and back.
    let detour = Map::new(&[
        (1, 41.0, -87.0),
        (2, 41.04, -87.0),
        (3, 41.04, -86.99),
        (4, 41.0, -86.99),
    ]);
    let ring: Way = (
        &[1, 2, 3, 4],
        &[("highway", "secondary"), ("name", "Ring Road")],
    );
    assert_eq!(
        detour.route(&[ring], 4).err(),
        Some(RouteFailure::OverBudget)
    );
}

#[test]
fn a_yard_reached_only_over_its_own_private_road_gains_a_chain() {
    let routed = plant()
        .route(&[MAIN_STREET, PRIVATE_PLANT, DOCK_LANE], 7)
        .unwrap();
    // The last segment is the canonical phrase, never the way's name, and the
    // fragment inside the fence is part of the yard stretch, not a street.
    assert_eq!(roads(&routed), vec!["Main Street", UNNAMED_SERVICE]);
    let spoken: String = routed
        .segments
        .iter()
        .map(|s| format!("{}{}", s.cue, s.road))
        .collect();
    assert!(
        !spoken.contains("Acme") && !spoken.contains("PVT"),
        "{spoken}"
    );
    assert!(!spoken.to_lowercase().contains("private"), "{spoken}");
    assert!(!spoken.contains("Dock Lane"), "{spoken}");
    let yard = routed.path.yard_miles;
    assert!((0.4..=0.5).contains(&yard), "{yard}");
    let public = routed.total_miles - yard;
    assert!((1.5..=1.65).contains(&public), "{public}");
    assert_eq!(
        routed.path.kinds,
        [vec![EdgeKind::Street; 3], vec![EdgeKind::Private; 3]].concat()
    );
}

#[test]
fn a_gate_on_the_yards_own_road_is_a_yards_gate() {
    let routed = plant()
        .gate(5)
        .route(&[MAIN_STREET, PRIVATE_PLANT, DOCK_LANE], 7)
        .unwrap();
    assert_eq!(routed.segments.last().unwrap().road, UNNAMED_SERVICE);
}

#[test]
fn a_private_way_is_never_a_shortcut_mid_route() {
    // The public way round is a 3-mile dogleg north (1-10-11-4); another
    // plant's private road cuts straight across (1-4, 1.57 miles). Both the
    // public search and the yard-road fallback must take the dogleg.
    let mut map = plant();
    map.nodes.insert(10, (41.012, -87.00));
    map.nodes.insert(11, (41.012, -86.97));
    let dogleg: Way = (
        &[1, 10, 11, 4],
        &[("highway", "secondary"), ("name", "Ring Road")],
    );
    let shortcut: Way = (
        &[1, 2, 3, 4],
        &[
            ("highway", "service"),
            ("access", "private"),
            ("name", "Other Plant"),
        ],
    );
    let routed = map
        .route(&[dogleg, shortcut, PRIVATE_PLANT, DOCK_LANE], 7)
        .unwrap();
    assert_eq!(roads(&routed), vec!["Ring Road", UNNAMED_SERVICE]);
    let yard = routed.path.yard_miles;
    assert!((0.4..=0.5).contains(&yard), "{yard}");
    assert!(routed.total_miles - yard > 3.0);

    // With a public street to the dock, the private cut is not looked at.
    let public = map
        .route(&[dogleg, shortcut, PUBLIC_PLANT, DOCK_LANE], 7)
        .unwrap();
    assert_eq!(public.path.yard_miles, 0.0);
    assert_eq!(public.segments[0].road, "Ring Road");
    assert!(public.total_miles > 3.0);
}

#[test]
fn ways_closed_to_the_truck_stay_refused() {
    let closed: [&[(&str, &str)]; 6] = [
        &[("access", "no")],
        &[("access", "military")],
        &[("access", "private"), ("military", "base")],
        &[("access", "private"), ("hgv", "no")],
        &[("access", "private"), ("motor_vehicle", "no")],
        &[("access", "private"), ("service", "emergency_access")],
    ];
    for extra in closed {
        let mut plant_tags = vec![("highway", "service"), ("name", "Acme Private Drive")];
        plant_tags.extend_from_slice(extra);
        let got = plant().route(&[MAIN_STREET, (&[4, 5, 6], &plant_tags), DOCK_LANE], 7);
        assert_eq!(got.err(), Some(RouteFailure::Disconnected), "{extra:?}");
    }
}

#[test]
fn a_gate_on_a_public_way_is_not_routed_through() {
    // Main Street itself is gated at node 3, short of the plant entrance.
    let got = plant()
        .gate(3)
        .route(&[MAIN_STREET, PRIVATE_PLANT, DOCK_LANE], 7);
    assert_eq!(got.err(), Some(RouteFailure::Disconnected));
}

/// A movable bridge's traffic gate drops only while the span is up: Chicago
/// tags the river bridges' gates as `barrier=lift_gate` nodes on the
/// approach, and read as gates they closed every bridge downtown.
#[test]
fn a_movable_bridges_traffic_gate_does_not_close_the_street() {
    let mut map = plant();
    // The bascule span runs from node 3 to node 8; the gate stands on the
    // approach way (2-3), which shares node 3 with the span.
    map.nodes.insert(8, (41.0, -86.9796));
    map.nodes.insert(9, (41.0, -86.995));
    map.node_tags.insert(9, tags(&[("barrier", "lift_gate")]));
    let lead: Way = (&[1, 2], &[("highway", "tertiary"), ("name", "Main Street")]);
    let approach: Way = (
        &[2, 9, 3],
        &[("highway", "tertiary"), ("name", "Main Street")],
    );
    let span: Way = (
        &[3, 8],
        &[
            ("highway", "tertiary"),
            ("name", "Main Street"),
            ("bridge", "movable"),
            ("bridge:movable", "bascule"),
        ],
    );
    let beyond: Way = (&[8, 4], &[("highway", "tertiary"), ("name", "Main Street")]);
    let ways = [lead, approach, span, beyond, PUBLIC_PLANT, DOCK_LANE];
    let routed = map.route(&ways, 7).unwrap();
    assert_eq!(
        roads(&routed),
        vec!["Main Street", "Plant Road", "Dock Lane"]
    );

    // A way that touches no span keeps its gate closed, and so does a gate
    // with an access tag of its own.
    let plain_span: Way = (&[3, 8], &[("highway", "tertiary"), ("name", "Main Street")]);
    let closed = [lead, approach, plain_span, beyond, PUBLIC_PLANT, DOCK_LANE];
    assert!(map.route(&closed, 7).is_err());
    let mut signed = map;
    signed
        .node_tags
        .insert(9, tags(&[("barrier", "lift_gate"), ("access", "private")]));
    assert!(signed.route(&ways, 7).is_err());
}

/// Owner ruling 2026-09-20. A way signed against trucks is a FACT about the
/// road; an untagged gate is a GUESS. The two get their own codes so a merge
/// can drop a chain for the first and keep one through the second.
#[test]
fn a_public_chain_honours_gates_and_truck_signs_with_their_own_codes() {
    let open = plant()
        .route(&[MAIN_STREET, PUBLIC_PLANT, DOCK_LANE], 7)
        .unwrap();
    assert_eq!(roads(&open), vec!["Main Street", "Plant Road", "Dock Lane"]);

    let gated = plant()
        .gate(5)
        .route(&[MAIN_STREET, PUBLIC_PLANT, DOCK_LANE], 7);
    assert_eq!(gated.err(), Some(RouteFailure::Gated));

    let signed_plant: Way = (
        &[4, 5, 6],
        &[
            ("highway", "service"),
            ("name", "Plant Road"),
            ("hgv", "no"),
        ],
    );
    let signed = plant().route(&[MAIN_STREET, signed_plant, DOCK_LANE], 7);
    assert_eq!(signed.err(), Some(RouteFailure::TruckBanned));
}

#[test]
fn a_gate_at_the_dock_is_still_arrived_at() {
    // Every yard has a gate at its own door.
    let routed = plant()
        .gate(7)
        .route(&[MAIN_STREET, PUBLIC_PLANT, DOCK_LANE], 7)
        .unwrap();
    assert_eq!(routed.path.nodes.last(), Some(&7));
}

#[test]
fn the_yard_rule_reads_tags_and_nothing_else() {
    let routable = ["service", "residential"];
    let yard = |pairs: &[(&str, &str)]| is_yard_road(&tags(pairs), &routable);
    assert!(yard(&[("highway", "service"), ("access", "private")]));
    assert!(!yard(&[("highway", "service")]));
    assert!(!yard(&[("highway", "motorway"), ("access", "private")]));
    assert!(!yard(&[("highway", "track"), ("access", "private")]));
    assert!(is_blocking_barrier(&tags(&[("barrier", "lift_gate")])));
    assert!(!is_blocking_barrier(&tags(&[("barrier", "cattle_grid")])));
    assert!(!is_blocking_barrier(&tags(&[
        ("barrier", "gate"),
        ("access", "yes")
    ])));
}

/// Every way of a fixture is its own named tertiary street.
fn street(name: &str) -> Vec<(&str, &str)> {
    vec![("highway", "tertiary"), ("name", name)]
}

#[test]
fn a_chain_with_fewer_corners_beats_a_staircase_a_little_shorter() {
    // From 1 to the dock at 20: an L of two streets with one corner, which
    // dips a little south and so runs 0.07 mile longer, or a staircase of
    // eight streets and seven corners.
    let mut nodes = vec![(1, 41.0, -87.0), (10, 40.9995, -86.98), (20, 41.01, -86.98)];
    for k in 0..8 {
        let lat = 41.0 + 0.0025 * f64::from((k + 2) / 2);
        let lon = -87.0 + 0.005 * f64::from((k + 1) / 2);
        nodes.push((30 + i64::from(k), lat, lon));
    }
    let map = Map::new(&nodes);
    let names: Vec<String> = (0..8).map(|k| format!("Step {k} Street")).collect();
    let mut stair_refs: Vec<[i64; 2]> = Vec::new();
    let mut prev = 1;
    for k in 0..8 {
        let next = if k == 7 { 20 } else { 30 + k };
        stair_refs.push([prev, next]);
        prev = next;
    }
    let stair_tags: Vec<Vec<(&str, &str)>> = names.iter().map(|n| street(n)).collect();
    let main = street("Main Street");
    let dock = street("Dock Road");
    let mut ways: Vec<Way> = vec![(&[1, 10], &main), (&[10, 20], &dock)];
    for (refs, t) in stair_refs.iter().zip(&stair_tags) {
        ways.push((refs, t));
    }
    let routed = map.route(&ways, 20).unwrap();
    assert_eq!(roads(&routed), vec!["Main Street", "Dock Road"]);
}

#[test]
fn a_one_way_street_is_driven_only_its_own_way() {
    let map = plant();
    let wrong = [
        ("highway", "tertiary"),
        ("name", "Main Street"),
        ("oneway", "-1"),
    ];
    assert!(map.route(&[(&[1, 2, 3, 4], &wrong)], 4).is_err());
    let right = [
        ("highway", "tertiary"),
        ("name", "Main Street"),
        ("oneway", "yes"),
    ];
    assert_eq!(
        roads(&map.route(&[(&[1, 2, 3, 4], &right)], 4).unwrap()),
        vec!["Main Street"]
    );
}

#[test]
fn a_low_or_light_street_is_closed_to_the_truck() {
    let map = plant();
    let low = [
        ("highway", "tertiary"),
        ("name", "Main Street"),
        ("maxheight", "12'6\""),
    ];
    assert_eq!(
        map.route(&[(&[1, 2, 3, 4], &low)], 4).unwrap_err(),
        RouteFailure::TruckBanned
    );
    let light = [
        ("highway", "tertiary"),
        ("name", "Main Street"),
        ("maxweight", "10"),
    ];
    assert_eq!(
        map.route(&[(&[1, 2, 3, 4], &light)], 4).unwrap_err(),
        RouteFailure::TruckBanned
    );
    // 13 ft 6 in is the truck's own legal height, signed as the law.
    let legal = [
        ("highway", "tertiary"),
        ("name", "Main Street"),
        ("maxheight", "13'6\""),
    ];
    assert!(map.route(&[(&[1, 2, 3, 4], &legal)], 4).is_ok());
}

#[test]
fn an_endpoint_on_a_one_way_stub_is_reached_at_the_nearest_legal_node() {
    // Main Street runs east 1-2-3. The site's nearest node, 4, sits on Exit
    // Lane, one way out of the site onto Main Street (4 -> 3): the truck
    // cannot drive in on it, so the chain ends at 3, on Main Street.
    let map = Map::new(&[
        (1, 41.0, -87.0),
        (2, 41.0, -86.99),
        (3, 41.0, -86.98),
        (4, 41.0006, -86.979),
    ]);
    let main: Way = (
        &[1, 2, 3],
        &[("highway", "tertiary"), ("name", "Main Street")],
    );
    let exit: Way = (
        &[4, 3],
        &[
            ("highway", "service"),
            ("name", "Exit Lane"),
            ("oneway", "yes"),
        ],
    );
    let routed = map.route(&[main, exit], 4).unwrap();
    assert_eq!(routed.path.nodes.last(), Some(&3));
    assert_eq!(roads(&routed), vec!["Main Street"]);
}

#[test]
fn a_town_centre_on_a_one_way_stub_starts_at_the_nearest_node_that_leaves() {
    // The town centre's nearest node, 1, is the end of Plaza Lane, one way
    // into the square (2 -> 1) with no way out. The chain starts at 2.
    let map = Map::new(&[
        (1, 41.0, -87.0),
        (2, 41.0006, -86.999),
        (3, 41.0006, -86.99),
        (4, 41.0006, -86.98),
    ]);
    let plaza: Way = (
        &[2, 1],
        &[
            ("highway", "residential"),
            ("name", "Plaza Lane"),
            ("oneway", "yes"),
        ],
    );
    let main: Way = (
        &[2, 3, 4],
        &[("highway", "tertiary"), ("name", "Main Street")],
    );
    let routed = map.route(&[plaza, main], 4).unwrap();
    assert_eq!(routed.path.nodes.first(), Some(&2));
    assert_eq!(roads(&routed), vec!["Main Street"]);
}

#[test]
fn a_resnapped_end_is_one_the_truck_can_also_leave() {
    // As above, but In Lane (3 -> 5) runs one way into a dead end beside the
    // site: the truck could drive in and never out, so the chain ends at 3.
    let map = Map::new(&[
        (1, 41.0, -87.0),
        (2, 41.0, -86.99),
        (3, 41.0, -86.98),
        (4, 41.0006, -86.979),
        (5, 41.0005, -86.9792),
    ]);
    let main: Way = (
        &[1, 2, 3],
        &[("highway", "tertiary"), ("name", "Main Street")],
    );
    let exit: Way = (
        &[4, 3],
        &[
            ("highway", "service"),
            ("name", "Exit Lane"),
            ("oneway", "yes"),
        ],
    );
    let dead_end: Way = (
        &[3, 5],
        &[
            ("highway", "service"),
            ("name", "In Lane"),
            ("oneway", "yes"),
        ],
    );
    let routed = map.route(&[main, exit, dead_end], 4).unwrap();
    assert_eq!(routed.path.nodes.last(), Some(&3));
}
