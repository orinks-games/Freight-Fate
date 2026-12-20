//! The posted-limit profile of one leg, read off OpenStreetMap.
//!
//! A port of the speed-limit half of the deleted `bake_curve_geometry.py`
//! (the sweep that wrote today's `corridor.speed_limits`), reading ways from
//! a local extract instead of Overpass and the road from the geometry
//! archive instead of a router. It reads the archived line about every
//! quarter mile, straight road included ([`sample_points`]): a stored point
//! takes the limit of the nearest posted way within 90 m, preferring one
//! that carries the leg's own route number, and a reading between two far
//! stored points takes only a way on the road its segment is on, or holds
//! the last limit when there is none ([`bake_leg`]). A run longer than four miles
//! with no posted way becomes an explicit gap (`mph: null`), so the game
//! falls back to its highway heuristic there instead of holding the last
//! posting for miles. Then the old anchor repair runs, so the result is
//! clean by construction.

use ff_core::pyfmt::round_py_n;
use regex::Regex;
use std::sync::LazyLock;

use super::geo::{LegLine, OsmWay, WayIndex, M_PER_MI};
use super::region::LegRegions;
use crate::pyjson::{Object, Value};

/// How near a way must be to govern a sample point.
pub const MATCH_CORRIDOR_M: f64 = 90.0;
/// One sample per this much road (a quarter mile).
pub const SAMPLE_M: f64 = 402.0;
/// A posting-free run longer than this becomes an explicit gap.
pub const SPEED_GAP_MI: f64 = 4.0;
/// No US interstate mainline posts below this, so a lower match beside the
/// leg's Interstate is a frontage road or a ramp.
pub const INTERSTATE_MIN_PLAUSIBLE_MPH: f64 = 45.0;
/// How far from a leg's end its town streets may run: the game's urban
/// radius (`ff_core::sim::trip_models::URBAN_RADIUS_MI`).
pub const TOWN_REACH_MI: f64 = 6.0;

const KMH_TO_MPH: f64 = 0.621371;
const NON_NUMERIC: &[&str] = &["none", "signals", "walk", "variable", "no", "unknown"];

static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d+(?:\.\d+)?)").unwrap());
static DIGITS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+").unwrap());

/// An OSM `maxspeed` value in mph, rounded to the nearest 5 (half to even,
/// as Python's `round`), or `None` when it carries no posted number. A bare
/// number is mph, as in the United States, unless `bare_kmh` (Canada).
#[cfg(test)]
pub fn parse_maxspeed_in(raw: &str, bare_kmh: bool) -> Option<f64> {
    read_maxspeed(raw, bare_kmh).map(|(mph, _)| mph)
}

/// `parse_maxspeed_in`, plus the number on the sign when it is in km/h.
fn read_maxspeed(raw: &str, bare_kmh: bool) -> Option<(f64, Option<i64>)> {
    for token in raw.split([';', ',']) {
        let token = token.trim().to_lowercase();
        if token.is_empty() || NON_NUMERIC.contains(&token.as_str()) || token.contains("knots") {
            continue;
        }
        let Some(m) = NUMBER.captures(&token) else {
            continue;
        };
        let Ok(value) = m[1].parse::<f64>() else {
            continue;
        };
        let (mph, kmh) = if token.contains("mph") {
            (value, None)
        } else if bare_kmh || ["km/h", "kmh", "kph"].iter().any(|u| token.contains(u)) {
            (value * KMH_TO_MPH, Some(value.round() as i64))
        } else {
            (value, None)
        };
        let mph = (mph / 5.0).round_ties_even() * 5.0;
        if mph < 5.0 {
            continue;
        }
        return Some((mph.min(85.0), kmh));
    }
    None
}

/// A way's limit: the truck tag when it parses, else the general one;
/// bare numbers are km/h when `bare_kmh`.
#[cfg(test)]
pub fn way_limit_in(
    maxspeed: Option<&str>,
    maxspeed_hgv: Option<&str>,
    bare_kmh: bool,
) -> Option<(f64, bool)> {
    way_reading_in(maxspeed, maxspeed_hgv, bare_kmh).map(|(mph, hgv, _)| (mph, hgv))
}

/// `way_limit_in`, plus the km/h on the sign when the tag read is in km/h.
pub fn way_reading_in(
    maxspeed: Option<&str>,
    maxspeed_hgv: Option<&str>,
    bare_kmh: bool,
) -> Option<(f64, bool, Option<i64>)> {
    let parse = |raw: &str| read_maxspeed(raw, bare_kmh);
    if let Some((mph, kmh)) = maxspeed_hgv.and_then(parse) {
        return Some((mph, true, kmh));
    }
    maxspeed.and_then(parse).map(|(mph, kmh)| (mph, false, kmh))
}

fn digit_groups(text: &str) -> Vec<&str> {
    DIGITS.find_iter(text).map(|m| m.as_str()).collect()
}

/// Whether any number in an OSM `ref` ("US 60;SR 77") is one of the leg's.
fn ref_matches_shield(route_ref: &str, shield: &[&str]) -> bool {
    !shield.is_empty() && digit_groups(route_ref).iter().any(|d| shield.contains(d))
}

/// The roads a label names: "I-55 / MS-7" is two, "I-80" one.
fn label_parts(highway: &str) -> impl Iterator<Item = &str> {
    highway.split('/').map(str::trim).filter(|p| !p.is_empty())
}

fn part_is_interstate(part: &str) -> bool {
    part.to_uppercase().starts_with("I-")
}

/// Whether the whole leg is an interstate: every road its label names is
/// one. A combined label ("I-55 / MS-7", "US-4 / I-89") rides other roads
/// too, so its interstate miles are found per sample instead
/// ([`interstate_numbers`]).
pub fn is_interstate(highway: &str) -> bool {
    let mut parts = label_parts(highway).peekable();
    parts.peek().is_some() && parts.all(part_is_interstate)
}

/// The interstate numbers in a label ("I-55 / MS-7" -> ["55"]).
fn interstate_numbers(highway: &str) -> Vec<&str> {
    label_parts(highway)
        .filter(|p| part_is_interstate(p))
        .flat_map(digit_groups)
        .collect()
}

/// Whether an OSM `ref` ("I 55;US 51") carries one of these interstate
/// numbers on an interstate shield, not just the same digits.
fn ref_carries_interstate(route_ref: &str, numbers: &[&str]) -> bool {
    route_ref.split(';').any(|r| {
        let r = r.trim().to_uppercase();
        (r.starts_with("I ") || r.starts_with("I-"))
            && digit_groups(&r).iter().any(|d| numbers.contains(d))
    })
}

/// One step of the profile. `mph` of `None` is a coverage gap; `assumed`
/// is the source of a jurisdiction's unposted default (Alaska's, a
/// province's), used where no posted way was found.
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub at_mi: f64,
    pub mph: Option<i64>,
    pub hgv: bool,
    pub assumed: Option<&'static str>,
    /// The number on a km/h sign, as read (Canada); `mph` is its rounded
    /// conversion, kept for readers that want one.
    pub kmh: Option<i64>,
}

/// How far past a country border the first posting read can sit and still
/// be moved back to the border: four samples. The guard either side of the
/// line and a way that starts short of it leave a sample or two unread; a
/// longer stretch with nothing read is coverage missing, not the border.
const BORDER_SNAP_MI: f64 = 1.0;

/// One place the limit is read: metres run, `(lat, lon)`, and for a sample
/// between two stored points, the index of the point that ends its segment.
pub type SamplePoint = (f64, (f64, f64), Option<usize>);

/// Where along `line` to read the limit.
///
/// The stored line follows OpenStreetMap's nodes, so its points crowd
/// together in bends and lie miles apart on straight road. A point is read
/// when it is [`SAMPLE_M`] or more past the last reading, and the last
/// point always. Inside a segment longer than [`SAMPLE_M`] a reading is
/// also taken every [`SAMPLE_M`] from the last one, and the segment's end
/// point is read too, so a change of limit between two far points lands
/// where the way changes, not at the next point.
pub fn sample_points(line: &LegLine) -> Vec<SamplePoint> {
    let n = line.points.len();
    let mut out: Vec<SamplePoint> = Vec::new();
    let mut last_m = -1e9;
    for i in 0..n {
        let at = line.cum_m[i];
        let long = i > 0 && at - line.cum_m[i - 1] > SAMPLE_M;
        if long {
            // The last reading is no further back than the segment's start
            // less SAMPLE_M, so the first step lands inside this segment.
            let mut m = last_m + SAMPLE_M;
            while m < at - 1.0 {
                out.push((m, line.point_on_segment(i, m), Some(i)));
                last_m = m;
                m += SAMPLE_M;
            }
        }
        if long || at - last_m >= SAMPLE_M || i == n - 1 {
            out.push((at, line.points[i], None));
            last_m = at;
        }
    }
    out
}

/// An OSM `ref`'s route numbers, one per road, spelled one way
/// ("US-60;SR 77" -> ["US 60", "SR 77"]).
fn ref_routes(route_ref: &str) -> impl Iterator<Item = String> + '_ {
    route_ref
        .split(';')
        .map(|r| {
            r.replace('-', " ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_uppercase()
        })
        .filter(|r| !r.is_empty())
}

/// Whether two ways are the same road: the same way, a route number in
/// common, or the same name.
fn same_road(a: &OsmWay, b: &OsmWay) -> bool {
    a.id == b.id
        || ref_routes(&a.route_ref).any(|r| ref_routes(&b.route_ref).any(|s| s == r))
        || (!a.name.is_empty() && a.name == b.name)
}

/// The best way a reading has found so far: mph, from the truck tag, on the
/// leg's route number, distance in metres, the sign's km/h, the way.
type Candidate<'a> = (f64, bool, bool, f64, Option<i64>, &'a OsmWay);

/// What one reading found: mph, from the truck tag, the source of an
/// assumed default, the km/h on the sign, and the way it was read from.
type Reading<'a> = (
    i64,
    bool,
    Option<&'static str>,
    Option<i64>,
    Option<&'a OsmWay>,
);

/// The coverage-aware step function for one leg, before the anchor repair.
/// `regions` says which samples are in Canada (bare numbers are km/h),
/// which are in Alaska (no posted way means the 55 mph default), and where
/// the country borders are (a posting that changes there starts there).
///
/// A stored point is a node of the road and reads the nearest posted way,
/// preferring the leg's own route. A sample between two stored points lies
/// on a straight chord that can cut a corner of the road, so it reads only
/// the road its segment is on. When the ways read at both ends carry the
/// leg's route number, that is a way carrying the route number. Otherwise
/// it is a way that is the same road as the ways read at both ends (a route
/// number or a name in common), or one carrying the leg's route number; an
/// unread end takes the other end's road, and with both ends unread only
/// the route number qualifies. Finding none, it
/// is skipped, and the last limit holds as it did when nothing was read
/// there at all (director's ruling, 2026-12-09).
pub fn bake_leg(
    highway: &str,
    line: &LegLine,
    leg_miles: f64,
    index: &WayIndex,
    regions: &LegRegions,
) -> Vec<Sample> {
    let raw_mi = line.length_m() / M_PER_MI;
    let scale = if leg_miles > 0.0 && raw_mi > 0.0 {
        leg_miles / raw_mi
    } else {
        1.0
    };
    let mile = |m: f64| round_py_n(m / M_PER_MI * scale, 1);
    let shield = digit_groups(highway);
    // The floor applies only where the Interstate itself is in the
    // corridor. A leg is labelled for the road it rides most, but its first
    // and last miles are town streets from the city pin to the freeway, and
    // their real 20 to 40 mph postings must survive (2026-11-23: the floor
    // on the whole leg threw them out and the open-road figure filled the
    // town).
    let interstate_nums = interstate_numbers(highway);
    let interstate = is_interstate(highway);
    // A combined label's interstate numbers: there the street floor holds
    // only where one of its interstates is in the corridor.
    let mixed_interstates = if interstate {
        Vec::new()
    } else {
        interstate_numbers(highway)
    };
    let mean_lat = line.points.iter().map(|p| p.0).sum::<f64>() / line.points.len() as f64;
    let coslat = mean_lat.to_radians().cos();
    let total_mi = mile(line.length_m());

    // The reading at one place, from the ways `allow` lets through. The
    // unposted default is taken only when `default_ok`.
    let read_at = |lat: f64,
                   lon: f64,
                   at_mi: f64,
                   allow: &dyn Fn(&OsmWay) -> bool,
                   default_ok: bool|
     -> Option<Reading> {
        let canada = regions.in_canada(at_mi);
        let near = index.near(lat, lon, MATCH_CORRIDOR_M + 1e-9, coslat);
        // The nearest way that carries the leg's route number, else the
        // nearest of any; ways whose tag has no number do not count.
        let mut best: Option<Candidate> = None;
        let mut on_interstate = interstate;
        for &(way, d) in &near {
            if !mixed_interstates.is_empty()
                && ref_carries_interstate(&way.route_ref, &mixed_interstates)
            {
                on_interstate = true;
            }
            if !allow(way) {
                continue;
            }
            let Some((mph, hgv)) = way.limit(canada) else {
                continue;
            };
            let on_shield = ref_matches_shield(&way.route_ref, &shield);
            let better = match best {
                None => true,
                Some((_, _, b_on, b_d, _, _)) => {
                    (on_shield && !b_on) || (on_shield == b_on && d < b_d)
                }
            };
            if better {
                best = Some((mph, hgv, on_shield, d, way.sign_kmh(canada), way));
            }
        }
        let beside_interstate = !interstate_nums.is_empty()
            && near
                .iter()
                .any(|(way, _)| ref_matches_shield(&way.route_ref, &interstate_nums));
        // Away from the towns at its ends an Interstate leg keeps the floor
        // even where no Interstate way is in reach: measured on the
        // 2026-10-19 planet, the sub-45 matches left mid-leg that way were
        // mostly beside the freeway itself (I-90 over the Des Moines River,
        // I-95 at Mystic), where the archived route runs wide of the way.
        let mid_leg = interstate && at_mi > TOWN_REACH_MI && at_mi < total_mi - TOWN_REACH_MI;
        // A combined label floors where one of its interstates is in the
        // corridor (`on_interstate`), as before.
        let floored = beside_interstate || mid_leg || (on_interstate && !interstate);
        let read = best
            .filter(|b| !(floored && b.0 < INTERSTATE_MIN_PLAUSIBLE_MPH))
            .map(|(mph, hgv, _, _, kmh, way)| (mph as i64, hgv, None, kmh, Some(way)));
        let unposted = || {
            regions
                .unposted_default(at_mi)
                .filter(|_| default_ok)
                .map(|(mph, source)| (mph, false, Some(source), None, None))
        };
        read.or_else(unposted)
    };
    let any = |_: &OsmWay| true;
    let point_reading = |i: usize| {
        let (lat, lon) = line.points[i];
        read_at(lat, lon, mile(line.cum_m[i]), &any, true)
    };

    let mut samples: Vec<Sample> = Vec::new();
    let mut hole_start: Option<f64> = None;
    // The readings at the two ends of the segment last sampled between.
    let mut ends: Option<(usize, [Option<Reading>; 2])> = None;
    for (at_m, (lat, lon), between) in sample_points(line) {
        let at_mi = mile(at_m);
        if regions.near_border(at_mi) {
            continue;
        }
        let reading = match between {
            None => read_at(lat, lon, at_mi, &any, true),
            Some(i) => {
                if ends.as_ref().is_none_or(|(j, _)| *j != i) {
                    ends = Some((i, [point_reading(i - 1), point_reading(i)]));
                }
                let Some((_, end_reads)) = &ends else {
                    continue;
                };
                let end_ways: Vec<&OsmWay> =
                    end_reads.iter().flatten().filter_map(|r| r.4).collect();
                let default_ok = end_reads.iter().flatten().any(|r| r.2.is_some());
                // An unread end takes the other end's road. Both ends on the
                // leg's route: only the route. Otherwise a road both ends
                // are on, or the route.
                let on_route = !end_ways.is_empty()
                    && end_ways
                        .iter()
                        .all(|e| ref_matches_shield(&e.route_ref, &shield));
                let allow = |way: &OsmWay| {
                    ref_matches_shield(&way.route_ref, &shield)
                        || (!on_route
                            && !end_ways.is_empty()
                            && end_ways.iter().all(|e| same_road(way, e)))
                };
                // Unread between two points: the last limit holds.
                let Some(read) = read_at(lat, lon, at_mi, &allow, default_ok) else {
                    continue;
                };
                Some(read)
            }
        };
        let Some((mph, hgv, assumed, kmh, _)) = reading else {
            hole_start.get_or_insert(at_mi);
            continue;
        };
        if let Some(start) = hole_start.take() {
            if samples.last().is_some_and(|s| s.mph.is_some()) && at_mi - start > SPEED_GAP_MI {
                samples.push(Sample {
                    at_mi: start,
                    mph: None,
                    hgv: false,
                    assumed: None,
                    kmh: None,
                });
            }
        }
        if samples.last().is_some_and(|s| {
            s.mph == Some(mph) && s.hgv == hgv && s.assumed == assumed && s.kmh == kmh
        }) {
            continue;
        }
        // The new limit is posted at the border, not where the next sample
        // past it happened to fall.
        let at_mi = samples
            .last()
            .and_then(|prev| regions.border_between(prev.at_mi, at_mi))
            .filter(|border| at_mi - border <= BORDER_SNAP_MI)
            .map_or(at_mi, |border| round_py_n(border, 1));
        let row = Sample {
            at_mi,
            mph: Some(mph),
            hgv,
            assumed,
            kmh,
        };
        match samples.last_mut() {
            Some(last) if last.at_mi == at_mi => *last = row,
            _ => samples.push(row),
        }
    }
    if let Some(start) = hole_start {
        if samples.last().is_some_and(|s| s.mph.is_some()) && total_mi - start > SPEED_GAP_MI {
            samples.push(Sample {
                at_mi: start,
                mph: None,
                hgv: false,
                assumed: None,
                kmh: None,
            });
        }
    }
    samples
}

const SURFACE_ANCHOR_MAX_MPH: f64 = 45.0;
const SURFACE_NEXT_MIN_MPH: f64 = 55.0;
const SURFACE_MIN_SPAN_MI: f64 = 5.0;
const SURFACE_SOLE_SAMPLE_MIN_LEG_MI: f64 = 15.0;

/// The anchor repair (`repair_interstate_anchor_limits.py`), applied to one
/// fresh profile. An Interstate leg is left as `bake_leg` read it: the
/// sub-45 floor already ran there, sample by sample, wherever the
/// Interstate was in the corridor, and a sub-45 posting it kept is a town
/// street at the leg's end, not a frontage road. A surface leg
/// loses a city-street mile-0 anchor that the road's own character
/// contradicts, or a lone street posting owning a long leg. Returns how
/// many postings it dropped.
pub fn repair(highway: &str, leg_miles: f64, samples: &mut Vec<Sample>) -> usize {
    let before = samples.len();
    if is_interstate(highway) {
        return 0;
    }
    let numeric: Vec<&Sample> = samples.iter().filter(|s| s.mph.is_some()).collect();
    let mph = |s: &Sample| s.mph.map(|m| m as f64).unwrap_or(0.0);
    let first_is_numeric = samples.first().is_some_and(|s| s.mph.is_some());
    let anchor = numeric.len() >= 2
        && first_is_numeric
        && numeric[0].at_mi == 0.0
        && mph(numeric[0]) < SURFACE_ANCHOR_MAX_MPH
        && mph(numeric[1]) >= SURFACE_NEXT_MIN_MPH
        && numeric[1].at_mi >= SURFACE_MIN_SPAN_MI
        && !samples
            .iter()
            .any(|s| s.mph.is_none() && s.at_mi < numeric[1].at_mi);
    let sole = numeric.len() == 1
        && first_is_numeric
        && samples.len() == 1
        && leg_miles >= SURFACE_SOLE_SAMPLE_MIN_LEG_MI
        && mph(numeric[0]) < SURFACE_ANCHOR_MAX_MPH
        && (numeric[0].at_mi == 0.0 || numeric[0].at_mi == leg_miles);
    if anchor || sole {
        samples.remove(0);
    }
    before - samples.len()
}

/// The world-source rows, keyed and ordered as the existing data writes them.
/// A read posting carries `source`; an unposted default carries its own.
pub fn world_rows(samples: &[Sample], source: &str) -> Vec<Value> {
    samples
        .iter()
        .map(|s| {
            let mut row = Object::new();
            row.insert("at_mi", Value::Float(s.at_mi));
            match s.mph {
                Some(mph) => {
                    row.insert("mph", Value::Int(i128::from(mph)));
                    if let Some(kmh) = s.kmh {
                        row.insert("kmh", Value::Int(i128::from(kmh)));
                    }
                    let source = s.assumed.unwrap_or(source);
                    row.insert("source", Value::Str(source.to_string()));
                    row.insert("hgv", Value::Bool(s.hgv));
                }
                None => row.insert("mph", Value::Null),
            }
            Value::Object(row)
        })
        .collect()
}

#[cfg(test)]
#[path = "bake_tests.rs"]
mod tests;
