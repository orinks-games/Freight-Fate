//! Which exits a leg passes: its exit junctions, read off the extract and
//! placed on the leg's archived road.
//!
//! A port of the discovery half of the deleted `tools/build_interchanges.py`
//! (its local-extract path). An exit is the `highway=motorway_junction`
//! nodes of one exit number within 200 m of the archived line, one per
//! carriageway, collapsed into one record at their mean mile. What changed
//! from the Python: a junction must lie on a motorway or trunk way running
//! along the leg (a crossing freeway's junctions near the crossing are its
//! exits, not the leg's), and destinations come from the exit's own ramps,
//! walked from the gore, instead of any signed ramp within 350 m, which took
//! the mainline entrance ramps' signs too.
//!
//! Each carriageway is read apart (brief C of the first map refresh,
//! 2026-12-24). A junction belongs to the direction of travel its road
//! carries traffic in, so an exit is one record per way, and its sign comes
//! only from the ramp that leaves that junction, walked to the ramp's first
//! fork or its end. Pooling every ramp within 350 m of either carriageway
//! had read the other side's numbers, the crossing freeway's own ramps and
//! the entrance ramps past the crossroad into the sign.

use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use regex::Regex;

use ff_core::data::pavement::Ways;

use super::read::{Junction, Neighbours};
use super::topo::Topo;
use crate::world::osm::geo::{haversine_m, LegLine, M_PER_MI};

/// A junction this close to the archived line is on the leg's road.
pub const CORRIDOR_M: f64 = 200.0;

/// Where the carriageways part around an interchange or a wide median, the
/// archived line follows one of them and the other's junctions lie farther
/// off. A junction up to this far is still the leg's when its own road
/// carries the leg's route number ([`own_road`]): I-16 exit 54 eastbound at
/// Dublin, Georgia, is 443 m from the line.
pub const FAR_CARRIAGEWAY_M: f64 = 600.0;
/// A junction carried only by a ramp way counts when the leg's line runs
/// this near it: the leg drives that connector. Assumed, a lane's width
/// and the line's drawing error.
pub const ON_CONNECTOR_M: f64 = 30.0;
/// Exits closer than this crowd each other's spoken cues; the richer stays.
pub const MIN_EXIT_SPACING_MI: f64 = 2.0;
/// Nodes of one exit number farther apart than this are two exits (a leg
/// across a state line can pass two exits with one number). Wider than the
/// spacing above because a split interchange's carriageways diverge apart:
/// I-65 exit 127 at Louisville's are 2.0 miles apart. Assumed, from that
/// measurement; the report counts the splits.
pub const SAME_EXIT_MAX_GAP_MI: f64 = 3.0;
/// Control cities per exit, for speech brevity.
pub const MAX_DESTINATIONS: usize = 3;
/// The exit's own gore lies at its junction node or just past it, on the
/// same carriageway; a ramp drawn leaving a little downstream of the tagged
/// junction is still its ramp. Assumed: a quarter of the 350 m the pooled
/// read searched, which reached the other carriageway and the crossing road.
pub const SIGN_GORE_M: f64 = 150.0;
/// A ramp leaves its carriageway at a shallow angle, so its heading over
/// its first stretch lies within this of the direction of travel. Assumed:
/// the same half right angle as [`ALONG_MAX_DEG`]; a crossing road's ramp
/// runs near 90 degrees, the other carriageway's near 180.
pub const RAMP_LEAVES_MAX_DEG: f64 = 45.0;
/// How far down a ramp its leaving heading is measured: past the first
/// short edges a mapper draws at the gore.
pub const RAMP_HEADING_M: f64 = 60.0;
/// A motorway-tagged branch ends this far from the leg's line when it is an
/// exit ramp and not the leg's own road going on.
pub const BRANCH_LEAVES_M: f64 = 2.0 * CORRIDOR_M;
/// A junction's road runs along the leg when its heading is within this of
/// the line's (either carriageway). Assumed: half a right angle, between a
/// parallel carriageway (0) and a crossing road (90).
pub const ALONG_MAX_DEG: f64 = 45.0;

const RAW_MARKERS: &[&str] = &["node/", "way/", "relation/", "amenity=", "highway="];
/// Lane-control and vehicle-class words that ride in OSM destination tags.
/// A destination made up only of these ("Cars Only", "Trucks - Buses") is
/// lane signage, not a place to head toward.
const VEHICLE_CONTROL_WORDS: &[&str] = &[
    "cars", "car", "trucks", "truck", "buses", "bus", "vehicles", "only", "no", "hov", "express",
    "local", "left", "right", "lane", "lanes", "exit", "toll", "ezpass",
];

static WORDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[a-z]+").unwrap());

/// A sayable place from a tag value, or empty.
/// Sign text as a voice can say it: a mapper's underscore is a space
/// ("Rabbit_Valley", "GA_27"), dashes are hyphens ("Joy–Wright Mountain
/// Road"), a half is "1/2" ("38½ Street"), and a zero-width space, a
/// double quote (Sparrow Lake Route "D") or a trailing "=" goes.
pub fn sayable(value: &str) -> String {
    value
        .replace(['\u{200b}', '\u{feff}', '"', '“', '”'], "")
        .replace(['–', '—', '‑', '‐'], "-")
        .replace('½', " 1/2")
        .replace('_', " ")
        .trim_end_matches('=')
        .to_string()
}

pub fn clean_place(value: &str) -> String {
    let text = sayable(value)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let lowered = text.to_lowercase();
    if text.is_empty() || RAW_MARKERS.iter().any(|m| lowered.contains(m)) {
        return String::new();
    }
    let words: Vec<&str> = WORDS
        .find_iter(&lowered)
        .map(|m| m.as_str())
        .filter(|w| *w != "and")
        .collect();
    if !words.is_empty() && words.iter().all(|w| VEHICLE_CONTROL_WORDS.contains(w)) {
        return String::new();
    }
    // "BUS ONLY Government Street" is a lane sign with a street on it, not a
    // place a truck heads toward.
    if words
        .windows(2)
        .any(|w| matches!(w[0], "bus" | "buses" | "hov" | "transit") && w[1] == "only")
    {
        return String::new();
    }
    unshout(&text)
}

/// Ordinary sign words of four or five letters that a sign may print in
/// capitals. Any other capital word that short stays as written, because
/// it is far more often an initialism a voice must spell (NASA, USFS,
/// SEPTA, IKEA, OMSI), and lowering it ("Nasa", "Usfs") makes a screen
/// reader say it as a word. Taken from the words the 2026-12-14 dry run
/// saw on signs, plus the sign words and state names of that length.
const SHOUTED_SIGN_WORDS: &[&str] = &[
    // Compass points.
    "NORTH", "SOUTH", "EAST", "WEST", // Words of the sign itself.
    "ROUTE", "LOOP", "SPUR", "PIKE", "ROAD", "EXIT", "ONLY", "LANE", "LANES", "TOLL", "CASH",
    "TRUCK", "CARS", "CITY", "TOWN", "PARK", "LAKE", "FORT", "MAIN", "MALL", "PLAZA", "BEACH",
    "RIVER", "HILL", "HILLS", "VIEW", "POINT", "PORT", "STATE", "COUNTY", "UPPER", "LOWER",
    // State names of four or five letters.
    "IDAHO", "IOWA", "MAINE", "OHIO", "TEXAS", "UTAH",
];

/// Shouted words of six letters or more are read as words: an initialism
/// that long is rare on a sign, and "BUSINESS", "PIKEPASS" or "DOWNTOWN"
/// are the usual ones.
const SHOUTED_WORD_MIN_LETTERS: usize = 6;

/// Sign text in capitals spoken as a word reads ("Hwy 1 EAST" to "Hwy 1
/// East"). Only shouted ordinary words are lowered: the compass points,
/// the short sign words above, and any word of six letters or more. Other
/// capital words stay as written, since those are codes and initials (YYC,
/// NASA, USFS).
fn unshout(text: &str) -> String {
    text.split(' ')
        .map(|w| {
            let letters: String = w.chars().filter(|c| c.is_alphabetic()).collect();
            let shouted = !letters.is_empty() && w.chars().all(|c| !c.is_lowercase());
            let ordinary = letters.chars().count() >= SHOUTED_WORD_MIN_LETTERS
                || SHOUTED_SIGN_WORDS.contains(&letters.as_str());
            if shouted && ordinary {
                let mut chars = w.chars();
                chars
                    .next()
                    .map(|c| c.to_string() + &chars.as_str().to_lowercase())
                    .unwrap_or_default()
            } else {
                w.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A `destination:ref` that names the exit itself ("EXIT 171"), not a route.
pub(super) fn names_an_exit(reference: &str) -> bool {
    reference
        .split_whitespace()
        .next()
        .is_some_and(|w| w.eq_ignore_ascii_case("exit"))
}

/// The places in a `destination` tag, in order, once each.
pub fn split_destinations(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    // A "|" separates lanes in a lane-by-lane tag put in the plain one.
    for piece in raw.split([';', '|']) {
        let place = clean_place(piece);
        if !place.is_empty() && !out.contains(&place) {
            out.push(place);
        }
    }
    out
}

/// One leg's archived line, ready for nearest-point lookups.
pub struct Snapper<'a> {
    line: &'a LegLine,
    cells: HashMap<(i64, i64), Vec<usize>>,
    /// Leg miles per metre of line.
    scale: f64,
}

/// Snap cell in degrees; a cell and its neighbours cover 1 km and more.
const SNAP_DEG: f64 = 0.01;

fn snap_cell(lat: f64, lon: f64) -> (i64, i64) {
    (
        (lat / SNAP_DEG).floor() as i64,
        (lon / SNAP_DEG).floor() as i64,
    )
}

/// Where a point falls on the line.
#[derive(Debug, Clone, Copy)]
pub struct Snap {
    /// Miles from the leg's start, on the leg's own mileage.
    pub at_mi: f64,
    pub dist_m: f64,
    /// The line's heading there, as a local east/north unit vector.
    pub heading: (f64, f64),
}

impl<'a> Snapper<'a> {
    pub fn new(line: &'a LegLine, leg_miles: f64) -> Self {
        let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (i, pair) in line.points.windows(2).enumerate() {
            let (a, b) = (
                snap_cell(pair[0].0, pair[0].1),
                snap_cell(pair[1].0, pair[1].1),
            );
            for y in a.0.min(b.0) - 1..=a.0.max(b.0) + 1 {
                for x in a.1.min(b.1) - 1..=a.1.max(b.1) + 1 {
                    cells.entry((y, x)).or_default().push(i);
                }
            }
        }
        let length = line.length_m();
        let scale = if length > 0.0 && leg_miles > 0.0 {
            leg_miles / length
        } else {
            1.0 / M_PER_MI
        };
        Self { line, cells, scale }
    }

    /// The nearest point on the line within about a kilometre, or None.
    pub fn snap(&self, lat: f64, lon: f64) -> Option<Snap> {
        let kx = lat.to_radians().cos();
        let mut best: Option<Snap> = None;
        for &i in self.cells.get(&snap_cell(lat, lon)).into_iter().flatten() {
            let (a, b) = (self.line.points[i], self.line.points[i + 1]);
            let (ax, ay) = ((a.1 - lon) * kx, a.0 - lat);
            let (dx, dy) = ((b.1 - a.1) * kx, b.0 - a.0);
            let seg2 = dx * dx + dy * dy;
            let t = if seg2 == 0.0 {
                0.0
            } else {
                (-(ax * dx + ay * dy) / seg2).clamp(0.0, 1.0)
            };
            let p = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            let d = haversine_m(lat, lon, p.0, p.1);
            if best.is_none_or(|s| d < s.dist_m) {
                let along = self.line.cum_m[i] + (self.line.cum_m[i + 1] - self.line.cum_m[i]) * t;
                let norm = seg2.sqrt();
                let heading = if norm > 0.0 {
                    (dx / norm, dy / norm)
                } else {
                    (0.0, 0.0)
                };
                best = Some(Snap {
                    at_mi: along * self.scale,
                    dist_m: d,
                    heading,
                });
            }
        }
        best
    }

    /// The grid cells (in [`Grid`] units) the line passes through.
    pub fn cells(&self) -> impl Iterator<Item = &(i64, i64)> {
        self.cells.keys()
    }
}

/// A local east/north unit vector from `a` to `b`.
pub fn heading(a: (f64, f64), b: (f64, f64)) -> Option<(f64, f64)> {
    let kx = a.0.to_radians().cos();
    let (dx, dy) = ((b.1 - a.1) * kx, b.0 - a.0);
    let norm = dx.hypot(dy);
    (norm > 0.0).then(|| (dx / norm, dy / norm))
}

/// Junctions bucketed in [`SNAP_DEG`] cells.
pub struct JunctionIndex<'a> {
    pub junctions: &'a [Junction],
    cells: HashMap<(i64, i64), Vec<usize>>,
}

impl<'a> JunctionIndex<'a> {
    pub fn new(junctions: &'a [Junction]) -> Self {
        let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (i, j) in junctions.iter().enumerate() {
            cells.entry(snap_cell(j.lat, j.lon)).or_default().push(i);
        }
        Self { junctions, cells }
    }

    /// The junctions in any cell the line's index covers, in id order.
    pub fn along(&self, snapper: &Snapper) -> Vec<&'a Junction> {
        let mut found: Vec<usize> = snapper
            .cells()
            .flat_map(|c| self.cells.get(c).into_iter().flatten().copied())
            .collect();
        found.sort_unstable();
        found.dedup();
        found.into_iter().map(|i| &self.junctions[i]).collect()
    }
}

/// One exit before its ramps are read: its junction nodes and its mile.
#[derive(Debug, Clone)]
pub struct ExitNodes {
    pub at_mi: f64,
    pub exit_ref: String,
    pub name: String,
    /// The direction of travel along the leg the exit's junctions serve.
    pub ways: Ways,
    /// `(node id, lat, lon)` of each carriageway's junction.
    pub nodes: Vec<(i64, f64, f64)>,
}

/// A stretch of the leg and the road numbers (`ref`) of the OSM way the
/// archived route follows there, from the leg's lane segments.
#[derive(Debug, Clone, PartialEq)]
pub struct RoadStretch {
    pub start_mi: f64,
    pub end_mi: f64,
    pub road: String,
}

/// How far either side of a junction the leg's own road numbers are taken
/// from: a leg changing roads at an interchange passes the old road's last
/// exits and the new road's first within this. Assumed, half the
/// [`MIN_EXIT_SPACING_MI`].
pub const OWN_ROAD_WINDOW_MI: f64 = 1.0;

/// A parallel road's junction is dropped only where the leg's own road has
/// a junction of its own this near, the same way: proof the line runs on
/// the leg's road there and not on the other one. Assumed, the
/// [`MIN_EXIT_SPACING_MI`].
pub const OWN_ROAD_PROOF_MI: f64 = MIN_EXIT_SPACING_MI;

/// A road's route numbers, the kind word and any banner left off, since
/// tags spell those differently ("PTH 1" and "1", "I 80 BUS"): "I 91;US 5"
/// to 91 and 5, "I 35W" to 35W. A ref with no number is its own word
/// ("GSP", the Garden State Parkway); a road with no ref has none.
fn road_numbers(road: &str) -> impl Iterator<Item = String> + '_ {
    road.split(';').filter_map(|r| {
        r.split(|c: char| c.is_whitespace() || c == '-')
            .find(|w| w.starts_with(|c: char| c.is_ascii_digit()))
            .or_else(|| Some(r.trim()).filter(|r| !r.is_empty()))
            .map(str::to_uppercase)
    })
}

/// How a junction's road compares with the leg's own road at its mile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OwnRoad {
    /// They share a route number.
    Same,
    /// Both carry numbers and share none.
    Other,
    /// One or both carry no number, or the leg has no road read there.
    Unknown,
}

/// Compare a junction's road numbers with those of the leg's road within
/// [`OWN_ROAD_WINDOW_MI`] of its mile. CT 15's exit 64A beside I-91 at
/// Meriden is `Other`: the two run side by side, close enough to the line
/// for either.
fn own_road(stretches: &[RoadStretch], at_mi: f64, roads: &[&str]) -> OwnRoad {
    let leg: Vec<String> = stretches
        .iter()
        .filter(|s| {
            s.start_mi <= at_mi + OWN_ROAD_WINDOW_MI && s.end_mi >= at_mi - OWN_ROAD_WINDOW_MI
        })
        .flat_map(|s| road_numbers(&s.road))
        .collect();
    let own: Vec<String> = roads.iter().flat_map(|r| road_numbers(r)).collect();
    if leg.is_empty() || own.is_empty() {
        OwnRoad::Unknown
    } else if own.iter().any(|t| leg.contains(t)) {
        OwnRoad::Same
    } else {
        OwnRoad::Other
    }
}

/// What the discovery pass dropped, for the report.
#[derive(Debug, Default, Clone, Copy)]
pub struct DiscoverCounts {
    pub near_line: usize,
    /// On no motorway or trunk way (a collector or ramp junction).
    pub off_mainline: usize,
    pub crossing_road: usize,
    /// On a numbered road beside the leg's own, which has a junction of its
    /// own nearby (see [`own_road`]).
    pub other_road: usize,
    pub at_leg_end: usize,
    /// One exit number seen twice on a leg, farther apart than one exit.
    pub split_numbers: usize,
}

/// What became of one numbered junction on the leg's road, for the
/// junction audit (see [`super::audit`]): the way of travel it serves, if
/// its road runs along the line, and why discovery dropped it, if it did.
#[derive(Debug, Clone)]
pub struct Fate {
    pub exit_ref: String,
    pub at_mi: f64,
    pub ways: Option<Ways>,
    pub dropped: Option<&'static str>,
}

pub const NO_MAINLINE: &str = "on no motorway or trunk way";
pub const JOINS_HERE: &str = "the leg joins or leaves the road at this exit";
pub const CROSSES: &str = "on a road crossing the leg's line";
pub const NEAR_LEG_END: &str = "within a mile of a leg end";
pub const BESIDE: &str = "on a numbered road beside the leg's own";
pub const FAR_OFF: &str = "over 200 m from the line, on a road not the leg's own";

/// Whether the leg changes roads within [`OWN_ROAD_WINDOW_MI`] of `at_mi`,
/// leaving or joining `roads`: some stretch there carries none of their
/// numbers.
fn leg_changes_road(stretches: &[RoadStretch], at_mi: f64, roads: &[&str]) -> bool {
    let own: Vec<String> = roads.iter().flat_map(|r| road_numbers(r)).collect();
    stretches
        .iter()
        .filter(|s| {
            s.start_mi <= at_mi + OWN_ROAD_WINDOW_MI && s.end_mi >= at_mi - OWN_ROAD_WINDOW_MI
        })
        .any(|s| !road_numbers(&s.road).any(|n| own.contains(&n)))
}

/// The exits on one leg, ordered by mile, before spacing.
#[allow(clippy::too_many_arguments)] // the leg's inputs, then its tallies
pub fn exit_nodes(
    junctions: &[&Junction],
    neighbours: &Neighbours,
    locs: &HashMap<i64, (f64, f64)>,
    snapper: &Snapper,
    leg_miles: f64,
    roads: &[RoadStretch],
    counts: &mut DiscoverCounts,
    fates: &mut Vec<Fate>,
) -> Vec<ExitNodes> {
    let cos_max = ALONG_MAX_DEG.to_radians().cos();
    let mut by_key: BTreeMap<String, Vec<(f64, &Junction, Ways)>> = BTreeMap::new();
    let mut kept: Vec<(f64, &Junction, Ways, OwnRoad)> = Vec::new();
    let mut near_end: Vec<(f64, &Junction, Ways, OwnRoad)> = Vec::new();
    for j in junctions {
        let Some(snap) = snapper.snap(j.lat, j.lon) else {
            continue;
        };
        if snap.dist_m > FAR_CARRIAGEWAY_M {
            continue;
        }
        let through_roads: Vec<&str> = neighbours
            .get(&j.id)
            .into_iter()
            .flatten()
            .filter(|t| !t.link)
            .map(|t| t.road.as_str())
            .collect();
        let road = own_road(roads, snap.at_mi, &through_roads);
        let numbered = !j.exit_ref.trim().is_empty();
        let mut fate = |ways: Option<Ways>, dropped: Option<&'static str>| {
            if numbered {
                fates.push(Fate {
                    exit_ref: j.exit_ref.split_whitespace().collect(),
                    at_mi: snap.at_mi,
                    ways,
                    dropped,
                });
            }
        };
        if snap.dist_m > CORRIDOR_M && road != OwnRoad::Same {
            fate(None, Some(FAR_OFF));
            continue;
        }
        counts.near_line += 1;
        // A junction on a connector ramp counts only where the leg drives
        // that ramp itself, and only when no motorway or trunk way carries
        // the junction.
        let on_main = neighbours
            .get(&j.id)
            .is_some_and(|ts| ts.iter().any(|t| !t.link));
        let use_links = !on_main && snap.dist_m <= ON_CONNECTOR_M;
        let headings: Vec<((f64, f64), bool)> = neighbours
            .get(&j.id)
            .into_iter()
            .flatten()
            .filter(|t| !t.link || use_links)
            .filter_map(|t| {
                let a = t
                    .before
                    .and_then(|n| locs.get(&n))
                    .copied()
                    .unwrap_or((j.lat, j.lon));
                let b = t
                    .after
                    .and_then(|n| locs.get(&n))
                    .copied()
                    .unwrap_or((j.lat, j.lon));
                heading(a, b).map(|h| (h, t.two_way))
            })
            .collect();
        if headings.is_empty() {
            counts.off_mainline += 1;
            fate(None, Some(NO_MAINLINE));
            continue;
        }
        // Which way along the leg the junction's road carries traffic: a
        // junction on the other carriageway serves the drive the other way.
        let (mut forward, mut reverse) = (false, false);
        for (h, two_way) in &headings {
            let dot = h.0 * snap.heading.0 + h.1 * snap.heading.1;
            if dot.abs() < cos_max {
                continue;
            }
            forward |= dot > 0.0 || *two_way;
            reverse |= dot < 0.0 || *two_way;
        }
        let ways = match (forward, reverse) {
            (true, true) => Ways::Both,
            (true, false) => Ways::Forward,
            (false, true) => Ways::Reverse,
            (false, false) => {
                counts.crossing_road += 1;
                if leg_changes_road(roads, snap.at_mi, &through_roads) {
                    fate(None, Some(JOINS_HERE));
                } else {
                    fate(None, Some(CROSSES));
                }
                continue;
            }
        };
        if !(1.0 < snap.at_mi && snap.at_mi < leg_miles - 1.0) {
            near_end.push((snap.at_mi, *j, ways, road));
            continue;
        }
        // A junction on another numbered road is settled below, once its
        // leg-road neighbours are known.
        if road != OwnRoad::Other {
            fate(Some(ways), None);
        }
        kept.push((snap.at_mi, j, ways, road));
    }
    // A junction within a mile of a leg end is the exit the leg starts or
    // ends at, unless the other carriageway's side of the same numbered
    // interchange lies past that mile: then the leg passes this side too
    // (US 61 exit 189B leaving Dubuque, I-240 exit 5B leaving Asheville).
    for (at_mi, j, ways, road) in near_end {
        let exit_ref: String = j.exit_ref.split_whitespace().collect();
        let paired = !exit_ref.is_empty()
            && kept.iter().any(|(mi, k, w, _)| {
                *w != ways
                    && k.exit_ref.split_whitespace().collect::<String>() == exit_ref
                    && (mi - at_mi).abs() <= MIN_EXIT_SPACING_MI
            });
        if paired {
            if road != OwnRoad::Other {
                fates.push(Fate {
                    exit_ref,
                    at_mi,
                    ways: Some(ways),
                    dropped: None,
                });
            }
            kept.push((at_mi, j, ways, road));
            continue;
        }
        counts.at_leg_end += 1;
        if !exit_ref.is_empty() && road != OwnRoad::Other {
            fates.push(Fate {
                exit_ref,
                at_mi,
                ways: Some(ways),
                dropped: Some(NEAR_LEG_END),
            });
        }
    }
    // A junction on another numbered road goes only where the leg's own road
    // shows a junction of its own nearby the same way, and has junctions of
    // its own on both sides of it, either way: a road the leg only runs
    // beside (I-205's 21B beside I-84 westbound, between I-84's 7 and 9).
    // Where the leg's own junctions all lie behind (or all ahead), the leg
    // has changed roads there, and the lane data's road name is the old one
    // (I-86's exit 37 after the leg leaves I-390; I-69's exit 2 at Fulton).
    let proven = |at: f64, ways: Ways| {
        let own = |side: f64, same_way: bool| {
            kept.iter().any(|(mi, _, w, road)| {
                *road == OwnRoad::Same
                    && (!same_way || *w == ways || *w == Ways::Both || ways == Ways::Both)
                    && (mi - at).abs() <= OWN_ROAD_PROOF_MI
                    && (mi - at) * side >= 0.0
            })
        };
        (own(1.0, true) || own(-1.0, true)) && own(1.0, false) && own(-1.0, false)
    };
    // Nor where the other way's side of the same number is no such
    // junction: the two are one interchange on the leg's road (I-40 exit
    // 268 westbound by Buffalo Valley, its road labelled US 70 in the lane
    // data; I-74 exit 8 north of Mount Airy).
    let looks_beside: Vec<bool> = kept
        .iter()
        .map(|(mi, _, w, road)| *road == OwnRoad::Other && proven(*mi, *w))
        .collect();
    let other_side_on_leg = |at: f64, ways: Ways, exit_ref: &str| {
        !exit_ref.is_empty()
            && kept
                .iter()
                .zip(&looks_beside)
                .any(|((mi, k, w, _), beside)| {
                    !beside
                        && *w != ways
                        && k.exit_ref.split_whitespace().collect::<String>() == exit_ref
                        && (mi - at).abs() <= MIN_EXIT_SPACING_MI
                })
    };
    for &(at_mi, j, ways, road) in &kept {
        let exit_ref: String = j.exit_ref.split_whitespace().collect();
        let beside = road == OwnRoad::Other
            && proven(at_mi, ways)
            && !other_side_on_leg(at_mi, ways, &exit_ref);
        if road == OwnRoad::Other && !j.exit_ref.trim().is_empty() {
            fates.push(Fate {
                exit_ref: j.exit_ref.split_whitespace().collect(),
                at_mi,
                ways: Some(ways),
                dropped: beside.then_some(BESIDE),
            });
        }
        if beside {
            counts.other_road += 1;
            continue;
        }
        let exit_ref: String = j.exit_ref.split_whitespace().collect();
        let key = if exit_ref.is_empty() {
            format!(
                "{}:mi:{}",
                ways.name(),
                (at_mi / 0.5).round_ties_even() as i64
            )
        } else {
            format!("{}:ref:{exit_ref}", ways.name())
        };
        by_key.entry(key).or_default().push((at_mi, j, ways));
    }
    let mut exits = Vec::new();
    for mut same in by_key.into_values() {
        same.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.id.cmp(&b.1.id)));
        let mut groups: Vec<Vec<(f64, &Junction, Ways)>> = vec![vec![same[0]]];
        for item in same.into_iter().skip(1) {
            let last = groups.last().and_then(|g| g.last()).map_or(item.0, |l| l.0);
            if item.0 - last > SAME_EXIT_MAX_GAP_MI {
                counts.split_numbers += 1;
                groups.push(Vec::new());
            }
            if let Some(g) = groups.last_mut() {
                g.push(item);
            }
        }
        for group in groups {
            let at_mi = group.iter().map(|g| g.0).sum::<f64>() / group.len() as f64;
            let exit_ref = group
                .iter()
                .map(|g| g.1.exit_ref.split_whitespace().collect::<String>())
                .find(|r| !r.is_empty())
                .unwrap_or_default();
            let name = group
                .iter()
                .map(|g| clean_place(&g.1.name))
                .find(|n| !n.is_empty())
                .unwrap_or_default();
            exits.push(ExitNodes {
                at_mi,
                exit_ref,
                name,
                ways: group[0].2,
                nodes: group.iter().map(|g| (g.1.id, g.1.lat, g.1.lon)).collect(),
            });
        }
    }
    exits.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi));
    exits
}

/// Gores within `radius_m` of any of an exit's junctions, with the distance
/// to the nearest one, nearest first, each once.
pub fn gores_near(topo: &Topo, exit: &ExitNodes, radius_m: f64) -> Vec<(f64, i64)> {
    let mut best: BTreeMap<i64, f64> = BTreeMap::new();
    for (_, lat, lon) in &exit.nodes {
        for (d, gore) in topo.gores.near(*lat, *lon, radius_m) {
            let slot = best.entry(gore).or_insert(f64::INFINITY);
            *slot = slot.min(d);
        }
    }
    let mut out: Vec<(f64, i64)> = best.into_iter().map(|(g, d)| (d, g)).collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    out
}

/// Add a sign's place once. One ramp's misspelling of a place another ramp
/// at the same exit spells right ("Delware Memorial Bridge" beside
/// "Delaware Memorial Bridge" at Delaware's I-95 exit 5C) is the same
/// place: two names one letter apart keep the longer, since a slip on a
/// sign tag drops a letter far more often than it adds one.
pub(super) fn add_place(dests: &mut Vec<String>, place: String) {
    if let Some(i) = dests.iter().position(|d| one_letter_apart(d, &place)) {
        if place.chars().count() > dests[i].chars().count() {
            dests[i] = place;
        }
        return;
    }
    if !dests.contains(&place) {
        dests.push(place);
    }
}

/// Equal, or one letter added, dropped or changed, in names long enough
/// (8 letters) that a one-letter difference is not two real places. The
/// refresh gate uses it too, to tell a dropped duplicate from a lost place.
pub fn one_letter_apart(a: &str, b: &str) -> bool {
    let a: Vec<char> = a.to_lowercase().chars().collect();
    let b: Vec<char> = b.to_lowercase().chars().collect();
    if a.len().min(b.len()) < 8 || a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    a.len().max(b.len()) - prefix - suffix <= 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::osm::exits::read::Through;

    #[test]
    fn lane_signs_and_raw_tags_are_not_places() {
        assert_eq!(clean_place("  Fort   Worth "), "Fort Worth");
        assert_eq!(clean_place("Trucks - Buses"), "");
        assert_eq!(clean_place("Buses And Cars Only"), "");
        assert_eq!(clean_place("highway=primary"), "");
        assert_eq!(clean_place("BUS ONLY Government Street"), "");
        assert_eq!(clean_place("Hwy 1 EAST"), "Hwy 1 East");
        assert_eq!(clean_place("Hope BUSINESS ROUTE"), "Hope Business Route");
        assert_eq!(clean_place("Airport YYC"), "Airport YYC");
        assert_eq!(clean_place("Rabbit_Valley"), "Rabbit Valley");
        assert_eq!(clean_place("_Fruita__"), "Fruita");
        assert!(names_an_exit("EXIT 171"));
        assert!(!names_an_exit("BC 5"));
        assert_eq!(
            split_destinations("Dallas;Fort Worth;Dallas;Cars Only"),
            vec!["Dallas", "Fort Worth"]
        );
        let mut dests = Vec::new();
        for place in [
            "New Castle",
            "Delaware Memorial Bridge",
            "Delware Memorial Bridge",
            "Newark",
        ] {
            add_place(&mut dests, place.to_string());
        }
        assert_eq!(dests, ["New Castle", "Delaware Memorial Bridge", "Newark"]);
        // Short names one letter apart are different places.
        assert!(!one_letter_apart("Salem", "Salen"));
        assert!(one_letter_apart(
            "Delware Memorial Bridge",
            "Delaware Memorial Bridge"
        ));
        assert!(!one_letter_apart("Port Norris", "Port Morris Bay"));
    }

    fn junction(id: i64, lat: f64, exit_ref: &str) -> Junction {
        Junction {
            id,
            lat,
            lon: -97.0001,
            exit_ref: exit_ref.into(),
            name: String::new(),
        }
    }

    /// A side in a leg's first mile stays when the interchange's other
    /// side lies past that mile (Dubuque's 189B, Asheville's 5B); a lone
    /// side there is the exit the leg starts from, and goes. Junctions on a
    /// connector ramp count only where the line runs on it.
    #[test]
    fn a_first_mile_side_stays_beside_its_other_side() {
        let line = LegLine::new(vec![(30.0, -97.0), (31.0, -97.0)]);
        let snapper = Snapper::new(&line, 100.0);
        // Mile 0.5 northbound, mile 1.6 southbound; and a lone 1A at 0.3.
        let mi = |m: f64| 30.0 + m / 100.0;
        let js = [
            junction(1, mi(0.5), "189B"),
            junction(2, mi(1.6), "189B"),
            junction(3, mi(0.3), "1A"),
            junction(4, mi(50.0), "147"),
        ];
        let through = |before, after, link| Through {
            before: Some(before),
            after: Some(after),
            two_way: false,
            road: String::new(),
            link,
        };
        let mut neighbours = HashMap::new();
        neighbours.insert(1, vec![through(11, 12, false)]);
        neighbours.insert(2, vec![through(22, 21, false)]);
        neighbours.insert(3, vec![through(11, 12, false)]);
        neighbours.insert(4, vec![through(41, 42, true)]);
        let mut locs = HashMap::new();
        locs.insert(11, (mi(0.2), -97.0001));
        locs.insert(12, (mi(0.8), -97.0001));
        locs.insert(21, (mi(1.3), -97.0001));
        locs.insert(22, (mi(1.9), -97.0001));
        locs.insert(41, (mi(49.8), -97.0001));
        locs.insert(42, (mi(50.2), -97.0001));
        let refs: Vec<&Junction> = js.iter().collect();
        let mut counts = DiscoverCounts::default();
        let mut fates = Vec::new();
        let exits = exit_nodes(
            &refs,
            &neighbours,
            &locs,
            &snapper,
            100.0,
            &[],
            &mut counts,
            &mut fates,
        );
        let got: Vec<(&str, Ways)> = exits
            .iter()
            .map(|e| (e.exit_ref.as_str(), e.ways))
            .collect();
        assert_eq!(
            got,
            vec![
                ("189B", Ways::Forward),
                ("189B", Ways::Reverse),
                ("147", Ways::Forward)
            ]
        );
        assert_eq!(counts.at_leg_end, 1);
        assert!(fates
            .iter()
            .any(|f| f.exit_ref == "1A" && f.dropped == Some(NEAR_LEG_END)));
        // The same connector junction 100 m off the line is not the leg's.
        let far = [Junction {
            lon: -96.9989,
            ..junction(4, mi(50.0), "147")
        }];
        let refs: Vec<&Junction> = far.iter().collect();
        let mut fates = Vec::new();
        let exits = exit_nodes(
            &refs,
            &neighbours,
            &locs,
            &snapper,
            100.0,
            &[],
            &mut counts,
            &mut fates,
        );
        assert!(exits.is_empty());
        assert_eq!(fates[0].dropped, Some(NO_MAINLINE));
    }

    #[test]
    fn each_carriageway_makes_its_own_exit_and_a_crossing_road_none() {
        // A north-south leg, 100 miles over about 69 miles of line.
        let line = LegLine::new(vec![(30.0, -97.0), (31.0, -97.0)]);
        let snapper = Snapper::new(&line, 100.0);
        let js = [
            junction(1, 30.5, "50 A"),
            junction(2, 30.501, "50A"),
            junction(3, 30.7, "60"),
        ];
        let mut neighbours = HashMap::new();
        let mut locs = HashMap::new();
        // 1 and 2 sit on north-south carriageways, 3 on an east-west road.
        let through = |before, after| Through {
            before: Some(before),
            after: Some(after),
            two_way: false,
            road: String::new(),
            link: false,
        };
        neighbours.insert(1, vec![through(11, 12)]);
        neighbours.insert(2, vec![through(22, 21)]);
        neighbours.insert(3, vec![through(31, 32)]);
        locs.insert(11, (30.49, -97.0001));
        locs.insert(12, (30.51, -97.0001));
        locs.insert(21, (30.49, -97.0001));
        locs.insert(22, (30.51, -97.0001));
        locs.insert(31, (30.7, -97.01));
        locs.insert(32, (30.7, -96.99));
        let refs: Vec<&Junction> = js.iter().collect();
        let mut counts = DiscoverCounts::default();
        let exits = exit_nodes(
            &refs,
            &neighbours,
            &locs,
            &snapper,
            100.0,
            &[],
            &mut counts,
            &mut Vec::new(),
        );
        // Junction 1's road carries traffic north, along the leg; 2's south.
        assert_eq!(exits.len(), 2);
        assert!(exits
            .iter()
            .all(|e| e.exit_ref == "50A" && e.nodes.len() == 1));
        let way = |w: Ways| exits.iter().find(|e| e.ways == w).unwrap();
        assert_eq!(way(Ways::Forward).nodes[0].0, 1);
        assert_eq!(way(Ways::Reverse).nodes[0].0, 2);
        assert!((way(Ways::Forward).at_mi - 50.0).abs() < 0.01);
        assert_eq!(counts.crossing_road, 1);
        // An undivided road's junction serves both ways.
        neighbours.insert(
            1,
            vec![Through {
                two_way: true,
                ..through(11, 12)
            }],
        );
        let exits = exit_nodes(
            &refs[..1],
            &neighbours,
            &locs,
            &snapper,
            100.0,
            &[],
            &mut counts,
            &mut Vec::new(),
        );
        assert_eq!(exits[0].ways, Ways::Both);
    }

    #[test]
    fn a_far_carriageway_counts_only_on_the_legs_own_road() {
        // A north-south leg on I 16; a southbound junction 450 m east of the
        // archived line, where the carriageways part.
        let line = LegLine::new(vec![(30.0, -97.0), (31.0, -97.0)]);
        let snapper = Snapper::new(&line, 100.0);
        let js = [junction(1, 30.5, "54")];
        let off = -97.0 + 450.0 / (111_000.0 * 30.5_f64.to_radians().cos());
        let js = [Junction {
            lon: off,
            ..js[0].clone()
        }];
        let roads = [RoadStretch {
            start_mi: 0.0,
            end_mi: 100.0,
            road: "I 16".into(),
        }];
        let mut locs = HashMap::new();
        locs.insert(11, (30.51, off));
        locs.insert(12, (30.49, off));
        let on = |road: &str| {
            HashMap::from([(
                1,
                vec![Through {
                    before: Some(11),
                    after: Some(12),
                    two_way: false,
                    road: road.into(),
                    link: false,
                }],
            )])
        };
        let refs: Vec<&Junction> = js.iter().collect();
        let mut counts = DiscoverCounts::default();
        let exits = exit_nodes(
            &refs,
            &on("I 16"),
            &locs,
            &snapper,
            100.0,
            &roads,
            &mut counts,
            &mut Vec::new(),
        );
        assert_eq!(exits.len(), 1);
        assert_eq!(exits[0].ways, Ways::Reverse);
        // The same distance on another road, or an unnumbered one, is not
        // the leg's.
        for road in ["US 80", ""] {
            let exits = exit_nodes(
                &refs,
                &on(road),
                &locs,
                &snapper,
                100.0,
                &roads,
                &mut counts,
                &mut Vec::new(),
            );
            assert!(exits.is_empty(), "{road:?}");
        }
    }

    #[test]
    fn a_junction_on_a_parallel_numbered_road_is_not_the_legs() {
        let roads = [
            RoadStretch {
                start_mi: 0.0,
                end_mi: 20.3,
                road: "I 91".into(),
            },
            RoadStretch {
                start_mi: 20.3,
                end_mi: 40.0,
                road: "I 91;US 5".into(),
            },
        ];
        // CT 15's exit 64A beside I-91 at Meriden.
        assert_eq!(own_road(&roads, 20.2, &["CT 15"]), OwnRoad::Other);
        assert_eq!(own_road(&roads, 20.2, &["I 91"]), OwnRoad::Same);
        assert_eq!(own_road(&roads, 20.2, &["US 5"]), OwnRoad::Same);
        // Unnumbered on either side proves nothing; kind words and banners
        // are left off.
        assert_eq!(own_road(&roads, 20.2, &[""]), OwnRoad::Unknown);
        assert_eq!(own_road(&[], 20.2, &["CT 15"]), OwnRoad::Unknown);
        let pth = [RoadStretch {
            start_mi: 0.0,
            end_mi: 9.0,
            road: "PTH 1".into(),
        }];
        assert_eq!(own_road(&pth, 2.0, &["1"]), OwnRoad::Same);
        let gsp = [RoadStretch {
            start_mi: 0.0,
            end_mi: 44.0,
            road: "GSP".into(),
        }];
        assert_eq!(own_road(&gsp, 42.4, &["GSP"]), OwnRoad::Same);
        assert_eq!(own_road(&gsp, 42.4, &["NJ 47"]), OwnRoad::Other);
        assert_eq!(own_road(&pth, 2.0, &["I 80 BUS;PTH 1"]), OwnRoad::Same);
        // Within a mile of the leg's own change of road.
        let change = [
            RoadStretch {
                start_mi: 0.0,
                end_mi: 10.0,
                road: "CT 15".into(),
            },
            RoadStretch {
                start_mi: 10.0,
                end_mi: 40.0,
                road: "I 91".into(),
            },
        ];
        assert_eq!(own_road(&change, 10.8, &["CT 15"]), OwnRoad::Same);
        assert_eq!(own_road(&change, 11.5, &["CT 15"]), OwnRoad::Other);
    }

    /// Every capital word the 2026-12-14 dry run lowered, and what it
    /// should read now. Initialisms stay; shouted words become words.
    #[test]
    fn only_shouted_ordinary_words_are_lowered() {
        for (sign, want) in [
            ("NORTH Bend", "North Bend"),
            ("Hwy 1 SOUTH", "Hwy 1 South"),
            ("I 30 WEST", "I 30 West"),
            ("EAST Moline", "East Moline"),
            ("DOWNTOWN Ann Arbor", "Downtown Ann Arbor"),
            ("PIKEPASS Only", "Pikepass Only"),
            ("Battleship TEXAS", "Battleship Texas"),
            (
                "NASA John C. Stennis Space Center",
                "NASA John C. Stennis Space Center",
            ),
            ("OMSI", "OMSI"),
            ("USFS Road 20", "USFS Road 20"),
            ("USDA Forest Service", "USDA Forest Service"),
            ("USGS", "USGS"),
            ("SEPTA", "SEPTA"),
            ("IKEA", "IKEA"),
            ("UMBC", "UMBC"),
            ("CCBC Essex", "CCBC Essex"),
            ("Circuit ICAR", "Circuit ICAR"),
            ("I 30 West HOV", "I 30 West HOV"),
            ("Hope BUSINESS ROUTE", "Hope Business Route"),
            ("CITY CENTRE", "City Centre"),
            ("US-30", "US-30"),
        ] {
            assert_eq!(clean_place(sign), want, "{sign}");
        }
    }
}
