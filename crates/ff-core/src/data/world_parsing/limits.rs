//! The baked maxspeed profile: parse, order, and the real-seconds dwell
//! filter that drops way-boundary slivers (the speed-limit half of
//! `world_parsing.py`).

use std::collections::HashMap;

use serde_json::Value;

use super::records::object;
use super::{get_bool, get_str, parse_at_mi, py_float};
use crate::data::world_constants::{
    LIMIT_ARTIFACT_MAX_RUN_MI, LIMIT_ARTIFACT_PLACE_GUARD_MI, LIMIT_DWELL_FALLBACK_MPH,
    LIMIT_DWELL_FULL_COMPRESSION_MPH, LIMIT_DWELL_LOW_SPEED_SCALE, LIMIT_DWELL_REAL_S,
    LIMIT_DWELL_REFERENCE_SCALE, LIMIT_PLACE_DWELL_REAL_S, LIMIT_PLACE_NEAR_MI,
    LIMIT_PLACE_TOWN_MPH,
};

/// A posting the corrections ledger wrote from an agency's own reading: the
/// `source` of every such row starts with this (`cargo tools
/// speed-limit-corrections`). The source vouches that the sign exists.
pub const AGENCY_READ_PREFIX: &str = "Agency read: ";

/// A posting the corrections ledger wrote from a "derived" record: two
/// sources disagree (a state's layer and a recently edited OpenStreetMap)
/// and the lower of the two stands. Both sources vouch that a sign is there;
/// they differ only on its number, and the ledger keeps the lower one.
pub const DERIVED_LOWER_PREFIX: &str = "Derived (lower of two sources): ";

/// The `source` of a posting the dwell filter derived from a town's short
/// agency steps, read as one zone.
pub const DERIVED_ZONE_PREFIX: &str = "Derived: agency zones ";

/// How far before a country line its first sign may sit on the stored
/// mileage, and how far past it, in miles. The line is placed from boundary
/// geometry and the postings from way geometry, both rescaled to leg miles,
/// so they disagree by a tenth or two; a sign more than a mile and a half in
/// is another posting, not the border's.
const BORDER_SIGN_BEFORE_MI: f64 = 0.3;
const BORDER_SIGN_REACH_MI: f64 = 1.5;

/// The provinces and territories, as the boundary relations name them: a
/// line between one of these and a state is a country line.
const PROVINCES: &[&str] = &[
    "Alberta",
    "British Columbia",
    "Manitoba",
    "New Brunswick",
    "Newfoundland and Labrador",
    "Northwest Territories",
    "Nova Scotia",
    "Nunavut",
    "Ontario",
    "Prince Edward Island",
    "Quebec",
    "Saskatchewan",
    "Yukon",
];

/// Whether `state` (a crossing's state name) is in Canada.
pub fn is_province(state: &str) -> bool {
    PROVINCES.contains(&state)
}
use crate::data::world_models::{DataError, SpeedLimitSample};
use crate::pyfmt::py_str_float;
use crate::units::MILES_TO_KM;

pub fn parse_speed_limit(
    raw: &Value,
    leg_miles: f64,
    from_city: &str,
    to_city: &str,
) -> Result<SpeedLimitSample, DataError> {
    let raw = object(raw, from_city, to_city, "speed limit")?;
    let at_mi = parse_at_mi(raw, leg_miles, from_city, to_city, "speed limit", true)?;
    let mph = match raw.get("mph") {
        None => return Err(DataError::key("'mph'")),
        // Coverage-gap marker: OSM tagging ends here; the runtime reverts to
        // the highway/region heuristic instead of holding the last posting.
        Some(Value::Null) => None,
        Some(v) => {
            let mph = py_float(v)?;
            if !(5.0..=85.0).contains(&mph) {
                return Err(DataError::value(format!(
                    "{from_city} to {to_city} speed limit has unrealistic mph {}",
                    py_str_float(mph)
                )));
            }
            Some(mph)
        }
    };
    // A km/h sign keeps its own number (`kmh`, as read); the stored `mph` is
    // that number rounded to 5 for readers that want one. The game drives
    // the sign: 100 km/h is 62.14 mph here, which speaks as 100 in metric
    // and 62 in imperial, and is the limit cruise and tickets hold to.
    let mph = match (mph, raw.get("kmh").and_then(Value::as_f64)) {
        (Some(_), Some(kmh)) if (10.0..=140.0).contains(&kmh) => Some(kmh / MILES_TO_KM),
        (mph, _) => mph,
    };
    Ok(SpeedLimitSample {
        at_mi,
        mph,
        source: get_str(raw, "source"),
        hgv: get_bool(raw, "hgv", false),
    })
}

/// Parse the baked maxspeed profile, ordered along the leg.
///
/// Sorting by `at_mi` lets the runtime treat it as a step function without
/// trusting the order the samples happen to be stored in. The dwell filter
/// then drops the postings that are way boundaries rather than signs.
pub fn parse_speed_limits(
    raw_samples: &[Value],
    leg_miles: f64,
    from_city: &str,
    to_city: &str,
    places: &[f64],
    crossings: &[f64],
) -> Result<Vec<SpeedLimitSample>, DataError> {
    let mut samples: Vec<(SpeedLimitSample, bool)> = raw_samples
        .iter()
        .map(|s| {
            let kmh = s.get("kmh").and_then(Value::as_f64).is_some();
            parse_speed_limit(s, leg_miles, from_city, to_city).map(|p| (p, kmh))
        })
        .collect::<Result<_, _>>()?;
    // Python's sort is stable; so is `sort_by`.
    samples.sort_by(|a, b| a.0.at_mi.partial_cmp(&b.0.at_mi).expect("finite at_mi"));
    let (moves, gaps) = border_signs(&samples, crossings);
    let mut samples: Vec<SpeedLimitSample> = samples.into_iter().map(|(s, _)| s).collect();
    // The country's first sign stands at the line: a tenth of a mile left
    // between the two (geometry, not road) held the other country's number
    // there, and "Truck limit 113 kilometers per hour" was Montana's 70 in
    // Alberta.
    let mut signs = Vec::new();
    for (sign_at, line) in moves {
        // Anything between the line and the sign is the other country's.
        samples.retain(|s| !(s.at_mi > line && s.at_mi < sign_at));
        if let Some(s) = samples.iter_mut().find(|s| s.at_mi == sign_at) {
            s.at_mi = s.at_mi.min(line);
            signs.push(s.at_mi);
        }
    }
    // A line with no sign of its own near it is unposted from the line on:
    // a gap marker there hands the stretch to the region's default instead
    // of letting the other country's number hold.
    for &at_mi in &gaps {
        samples.push(SpeedLimitSample {
            at_mi,
            mph: None,
            source: "assumed: no posting in this country's unit near the line".into(),
            hgv: false,
        });
    }
    samples.sort_by(|a, b| a.at_mi.partial_cmp(&b.at_mi).expect("finite at_mi"));
    let keep: Vec<f64> = signs.iter().chain(&gaps).copied().collect();
    Ok(dwell_filter_with_signs(&samples, leg_miles, places, &keep))
}

/// The postings a country line puts up, by mile: at each crossing where the
/// unit on the signs changes (km/h on one side, mph on the other), the first
/// posting in the new unit from `BORDER_SIGN_BEFORE_MI` before the line to
/// `BORDER_SIGN_REACH_MI` past it.
///
/// Every country posts its limit at the line, but the postings there are
/// short (the port of entry's lanes, a town at the line), so the dwell
/// filter dropped them and the last posting from the other country held on:
/// north of Coutts the truck kept Montana's 70 mph into Alberta and spoke it
/// as 113 km/h (2.0 alpha drive, 2026-11-22). The line is a little early or
/// late against the stored mileage, hence the window before it.
///
/// Returns each sign with its line, and the lines with no sign in the new unit inside the
/// window (Lacolle, where the first Quebec posting is four miles in).
fn border_signs(
    samples: &[(SpeedLimitSample, bool)],
    crossings: &[f64],
) -> (Vec<(f64, f64)>, Vec<f64>) {
    let mut out = Vec::new();
    let mut gaps = Vec::new();
    for &line in crossings {
        let from = line - BORDER_SIGN_BEFORE_MI;
        let Some(before_kmh) = samples
            .iter()
            .rev()
            .find(|(s, _)| s.at_mi < from && s.mph.is_some())
            .map(|&(_, kmh)| kmh)
        else {
            continue;
        };
        if let Some((sign, _)) = samples.iter().find(|(s, kmh)| {
            s.mph.is_some()
                && *kmh != before_kmh
                && s.at_mi >= from
                && s.at_mi <= line + BORDER_SIGN_REACH_MI
        }) {
            out.push((sign.at_mi, line));
        } else {
            gaps.push(line);
        }
    }
    (out, gaps)
}

/// How much road `seconds` of real time is, at a posting's own speed.
///
/// Compression is not one number: the trip's clock ramps from crawling pace up
/// to the configured pacing at highway speed, so slow road already runs closer
/// to real time. That is what makes a seconds-sized bar the right one here --
/// it asks for two and a quarter miles of a 70 and two thirds of a mile of a
/// 30, which is very close to the difference between a way boundary and a
/// village main street.
pub fn limit_dwell_floor_mi(seconds: f64, mph: Option<f64>) -> f64 {
    let speed = mph.unwrap_or(LIMIT_DWELL_FALLBACK_MPH).max(5.0);
    let ramp = (speed / LIMIT_DWELL_FULL_COMPRESSION_MPH).min(1.0);
    let scale = LIMIT_DWELL_LOW_SPEED_SCALE
        + (LIMIT_DWELL_REFERENCE_SCALE - LIMIT_DWELL_LOW_SPEED_SCALE) * ramp;
    seconds * speed * scale / 3600.0
}

/// Drop postings too short to be signage, so the limit stops flickering.
///
/// OSM splits a way wherever any tag changes, so the baked profile carries
/// postings that hold for a few hundred feet -- an 80 that drops to 45 and
/// back over four tenths of a mile is a way boundary, not a sign, and no
/// agency posts one. Real driving hides them: a tenth of a mile is seconds of
/// a real hour. Time compression does not, and the player hears the limit
/// reduce and normalize with nothing on the road to explain it (reported
/// 2026-08-11, and again on 2026-08-12 after the first attempt at this).
///
/// That first attempt asked for a fixed MILE, and a mile is not one
/// experience: at 70 the truck is through it in under three real seconds and
/// at 30 it takes over ten. So the bar is real seconds now -- the same law
/// the keeper ease, the turn call and the zone warning already follow -- and
/// converting it back to miles at each posting's own speed does for free what
/// the mile bar needed an exception to do, because slow road is barely
/// compressed. A 70 has to hold for over two miles; a 30 needs two thirds of
/// one.
///
/// The exception survives for the case seconds alone still cannot judge: a
/// genuinely short main street. A place within `LIMIT_PLACE_NEAR_MI` halves
/// the bar, but only for a drop to a speed a place actually posts. Shaving
/// five off a highway limit beside a village is not the village's doing, and
/// the old unconditional pass is what kept 763 sub-three-second postings,
/// including quarter-mile interstate trims.
///
/// Sibling of the timezone dwell filter and the state-crossing sanitizer: the
/// same "a boundary that does not last is not a boundary" rule, applied to
/// the third profile baked out of way geometry. The run is measured against
/// the last posting KEPT, so a chain of slivers collapses whole rather than
/// each one surviving by measuring only its neighbour.
pub fn dwell_filter_speed_limits(
    samples: &[SpeedLimitSample],
    leg_miles: f64,
    places: &[f64],
) -> Vec<SpeedLimitSample> {
    dwell_filter_with_signs(samples, leg_miles, places, &[])
}

/// [`dwell_filter_speed_limits`], keeping the postings at `signs` (miles)
/// however short: a country line's first sign (see [`border_signs`]).
///
/// Three rules serve the agency readings the corrections ledger writes
/// (`source` starting [`AGENCY_READ_PREFIX`]), which are signs however short:
///
/// - A posting's run goes on through the rows after it that post the same
///   number ([`run_end`]), for every posting: a ledger span ends where the
///   old posting ended, and the same number often carries on past it.
/// - An agency reading takes the place bar at any number, lowering or
///   raising ([`dwell_bar_s`]): the six-second bar is there because an
///   OpenStreetMap posting may be a way boundary, and an agency reading is a
///   sign. The end of a zone is as real as its start.
/// - Short agency steps on one side of the last kept posting read as one
///   zone ([`agency_zone`]).
pub fn dwell_filter_with_signs(
    samples: &[SpeedLimitSample],
    leg_miles: f64,
    places: &[f64],
    signs: &[f64],
) -> Vec<SpeedLimitSample> {
    let Some(first) = samples.first() else {
        return Vec::new();
    };
    let mut kept: Vec<SpeedLimitSample> = vec![first.clone()];
    let mut i = 1;
    while i < samples.len() {
        let sample = &samples[i];
        if signs.contains(&sample.at_mi) {
            kept.push(sample.clone());
            i += 1;
            continue;
        }
        let last = kept.last().expect("kept starts non-empty");
        if !holds_alone(samples, i, last, leg_miles, places) {
            if let Some((zone, next)) = agency_zone(samples, i, last, leg_miles, places, signs) {
                kept.push(zone);
                i = next;
                continue;
            }
            i += 1; // gone before it can be a sign; the last one kept carries on
            continue;
        }
        if sample.mph != last.mph {
            kept.push(sample.clone());
        } // else a way boundary that changed nothing else
        i += 1;
    }
    kept
}

/// Where the posting at `i` stops reading: the next row that posts a
/// different number (`mph` or `hgv`), or the leg's end. A row that repeats
/// the number is a boundary in the data, not a new sign.
fn run_end(samples: &[SpeedLimitSample], i: usize, leg_miles: f64) -> f64 {
    let sample = &samples[i];
    samples[i + 1..]
        .iter()
        .find(|s| s.mph != sample.mph || s.hgv != sample.hgv)
        .map_or(leg_miles, |s| s.at_mi)
}

/// An agency reading, or a zone derived from agency readings: a sign the
/// source vouches for.
pub fn is_agency_read(sample: &SpeedLimitSample) -> bool {
    sample.source.starts_with(AGENCY_READ_PREFIX) || sample.source.starts_with(DERIVED_ZONE_PREFIX)
}

/// A posting whose source vouches that the sign exists: an agency reading,
/// a zone derived from agency readings, or the ledger's lower of two
/// sources that both read a sign there. These are judged against the place
/// bar at any number and may join a short agency zone. Only the first two
/// count as an agency's own number ([`is_agency_read`]).
fn is_vouched_sign(sample: &SpeedLimitSample) -> bool {
    is_agency_read(sample) || sample.source.starts_with(DERIVED_LOWER_PREFIX)
}

/// Whether `sample` lowers the limit from `last` (the posting kept before
/// it) to a town speed.
fn drops_to_town(sample: &SpeedLimitSample, last: &SpeedLimitSample) -> bool {
    matches!((sample.mph, last.mph), (Some(s), Some(k)) if s < k && s <= LIMIT_PLACE_TOWN_MPH)
}

/// The real seconds a posting must hold to be read on its own.
///
/// An agency reading takes the place bar whatever its number: the source
/// vouches that the sign exists. For the rest, a place explains a REDUCTION
/// TO A TOWN SPEED and nothing else. Passing through Strawberry is why the
/// number drops to 35; it is never why the road briefly allows more, and
/// never why an 80 becomes a 75.
fn dwell_bar_s(sample: &SpeedLimitSample, last: &SpeedLimitSample, places: &[f64]) -> f64 {
    let explained = is_vouched_sign(sample)
        || (drops_to_town(sample, last)
            && places
                .iter()
                .any(|at| (sample.at_mi - at).abs() <= LIMIT_PLACE_NEAR_MI));
    if explained {
        LIMIT_PLACE_DWELL_REAL_S
    } else {
        LIMIT_DWELL_REAL_S
    }
}

/// Whether the posting at `i` lasts long enough to be played after `last`:
/// the dwell filter's own test ([`holds_alone`]), for a caller judging the
/// profile the filter kept.
pub fn posting_holds(
    samples: &[SpeedLimitSample],
    i: usize,
    last: &SpeedLimitSample,
    leg_miles: f64,
    places: &[f64],
) -> bool {
    holds_alone(samples, i, last, leg_miles, places)
}

/// Whether the posting at `i` lasts long enough to be read alone, after
/// `last`.
fn holds_alone(
    samples: &[SpeedLimitSample],
    i: usize,
    last: &SpeedLimitSample,
    leg_miles: f64,
    places: &[f64],
) -> bool {
    let sample = &samples[i];
    let bar = dwell_bar_s(sample, last, places);
    run_end(samples, i, leg_miles) - sample.at_mi >= limit_dwell_floor_mi(bar, sample.mph)
}

/// Short agency steps on one side of the last kept posting, read as one
/// zone.
///
/// Each step into a town is short, so each can fail alone and the highway
/// number carry through the town: on US-281 into Hamilton, Texas, TxDOT
/// posts 70, 60, 50, 40, 35 and 30 over under three miles and the game read
/// 75 all the way. The run starts at `i` and takes consecutive rows that are
/// agency reads, not truck postings, not signs, fail the bar alone, and all
/// lie on the side of `last` (the posting kept before the run) that the
/// first one does: all below it or all above it. Steps down followed by
/// steps up are two runs, the second judged against what the first kept.
///
/// The run is read when the real seconds its rows hold (each row's length to
/// the next row, at one second's floor for its own speed) reach the place
/// bar. It becomes one posting at the run's start, at the number that holds
/// the most real seconds (a tie goes to the lower number). Returns the zone
/// and the index of the first row after the run.
fn agency_zone(
    samples: &[SpeedLimitSample],
    i: usize,
    last: &SpeedLimitSample,
    leg_miles: f64,
    places: &[f64],
    signs: &[f64],
) -> Option<(SpeedLimitSample, usize)> {
    let side = |s: &SpeedLimitSample| match (s.mph, last.mph) {
        (Some(m), Some(k)) => m.partial_cmp(&k).filter(|o| o.is_ne()),
        _ => None,
    };
    let first_side = side(&samples[i])?;
    let member = |j: usize| {
        let s = &samples[j];
        is_vouched_sign(s)
            && !s.hgv
            && !signs.contains(&s.at_mi)
            && side(s) == Some(first_side)
            && !holds_alone(samples, j, last, leg_miles, places)
    };
    let mut held: Vec<(f64, f64)> = Vec::new(); // (mph, real seconds), in run order
    let mut j = i;
    while j < samples.len() && member(j) {
        let s = &samples[j];
        let mph = s.mph.expect("a member posts a number");
        let end = samples.get(j + 1).map_or(leg_miles, |n| n.at_mi);
        let seconds = (end - s.at_mi) / limit_dwell_floor_mi(1.0, Some(mph));
        match held.iter_mut().find(|(m, _)| *m == mph) {
            Some((_, total)) => *total += seconds,
            None => held.push((mph, seconds)),
        }
        j += 1;
    }
    let total: f64 = held.iter().map(|(_, s)| s).sum();
    if held.is_empty() || total < LIMIT_PLACE_DWELL_REAL_S {
        return None;
    }
    let (mph, _) = held.iter().copied().fold(held[0], |best, (m, s)| {
        if s > best.1 || (s == best.1 && m < best.0) {
            (m, s)
        } else {
            best
        }
    });
    let numbers: Vec<String> = held.iter().map(|(m, _)| py_str_mph(*m)).collect();
    let numbers = match numbers.as_slice() {
        [one] => one.clone(),
        [rest @ .., tail] => format!("{} and {tail}", rest.join(", ")),
        [] => unreachable!("held is not empty"),
    };
    let first = &samples[i];
    Some((
        SpeedLimitSample {
            at_mi: first.at_mi,
            mph: Some(mph),
            source: format!(
                "{DERIVED_ZONE_PREFIX}of {numbers} mph, each too short to read alone, \
                 read as one zone at {}. First: {}",
                py_str_mph(mph),
                first.source
            ),
            hgv: false,
        },
        j,
    ))
}

/// A posted number as a sign shows it: whole numbers without a decimal.
fn py_str_mph(mph: f64) -> String {
    if mph.fract() == 0.0 {
        format!("{mph:.0}")
    } else {
        format!("{mph:.1}")
    }
}

/// One posting `tools/screen_limit_artifacts.py` named: the route geometry
/// there is not on the leg's own highway, so the limit it carries is a ramp's
/// or a side street's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlaggedLimit {
    pub at_mi: f64,
    pub mph: f64,
}

/// The named postings in `limit_artifacts.jsonl`, by leg id (`from:to`).
///
/// A missing or empty file names nothing, the same fail-open the curve
/// artifact list takes. A row that does not parse is skipped: the list is
/// tooling output, and a bad row must not stop the world loading.
pub fn flagged_limits_from(text: &str) -> HashMap<String, Vec<FlaggedLimit>> {
    let mut out: HashMap<String, Vec<FlaggedLimit>> = HashMap::new();
    for line in text.lines() {
        let Ok(row) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let (Some(leg), Some(at_mi), Some(mph)) = (
            row.get("leg").and_then(Value::as_str),
            row.get("at_mi").and_then(Value::as_f64),
            row.get("mph").and_then(Value::as_f64),
        ) else {
            continue; // the meta line, or a malformed row
        };
        out.entry(leg.to_string())
            .or_default()
            .push(FlaggedLimit { at_mi, mph });
    }
    out
}

/// Fold named drop-and-return postings back into their neighbours.
///
/// Runs on the profile the dwell filter kept. A posting goes when the limit
/// drops from A to B and returns to A within `LIMIT_ARTIFACT_MAX_RUN_MI`, the
/// offline screen named B (OpenStreetMap shows the route there on a ramp or a
/// different road, not on the leg's highway), and nothing on the map explains
/// it: no village or town within `LIMIT_ARTIFACT_PLACE_GUARD_MI` of either
/// end. The return to A goes with it, so A simply carries on.
///
/// The bake is never edited: the screen names postings and this decides, so
/// the guard can be re-judged without re-reading OpenStreetMap. Returns the
/// profile and how many postings it folded.
pub fn fold_limit_artifacts(
    kept: Vec<SpeedLimitSample>,
    flagged: &[FlaggedLimit],
    places: &[f64],
) -> (Vec<SpeedLimitSample>, usize) {
    if flagged.is_empty() || kept.len() < 3 {
        return (kept, 0);
    }
    let mut out: Vec<SpeedLimitSample> = Vec::with_capacity(kept.len());
    let mut folded = 0;
    let mut i = 0;
    while i < kept.len() {
        let sample = &kept[i];
        if let (Some(before), Some(after)) = (out.last(), kept.get(i + 1)) {
            // A flagged row stores the posting's mph rounded to 5; a km/h
            // sign is driven at its own conversion (100 is 62.14), so the two
            // name the same posting within half a step. The screen names the
            // row it saw; a kept posting stands for the same-number rows
            // after it too (`run_end`), so the named row may be one of those.
            let named = sample.mph.is_some_and(|mph| {
                flagged.iter().any(|f| {
                    (f.mph - mph).abs() < 2.5
                        && f.at_mi > sample.at_mi - 0.005
                        && f.at_mi < after.at_mi
                })
            });
            let returns = before.mph.is_some()
                && before.mph == after.mph
                && matches!((sample.mph, before.mph), (Some(b), Some(a)) if b < a);
            let short = after.at_mi - sample.at_mi < LIMIT_ARTIFACT_MAX_RUN_MI;
            let explained = places.iter().any(|at| {
                *at >= sample.at_mi - LIMIT_ARTIFACT_PLACE_GUARD_MI
                    && *at <= after.at_mi + LIMIT_ARTIFACT_PLACE_GUARD_MI
            });
            if named && returns && short && !explained {
                folded += 1;
                i += 2; // the posting and the return to the limit before it
                continue;
            }
        }
        out.push(sample.clone());
        i += 1;
    }
    (out, folded)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(at_mi: f64, mph: Option<f64>) -> SpeedLimitSample {
        SpeedLimitSample {
            at_mi,
            mph,
            source: String::new(),
            hgv: false,
        }
    }

    #[test]
    fn a_kmh_sign_is_driven_at_its_own_number() {
        let raw = serde_json::json!({"at_mi": 1.0, "mph": 60, "kmh": 100, "source": "read"});
        let mph = parse_speed_limit(&raw, 10.0, "a", "b")
            .unwrap()
            .mph
            .unwrap();
        assert!((mph * MILES_TO_KM - 100.0).abs() < 1e-9, "{mph}");
        assert_eq!(mph.round(), 62.0);
        // A posting with no sign number keeps its mph.
        let raw = serde_json::json!({"at_mi": 1.0, "mph": 55, "source": "read"});
        assert_eq!(
            parse_speed_limit(&raw, 10.0, "a", "b").unwrap().mph,
            Some(55.0)
        );
        // A gap stays a gap.
        let raw = serde_json::json!({"at_mi": 1.0, "mph": null, "kmh": 100});
        assert_eq!(parse_speed_limit(&raw, 10.0, "a", "b").unwrap().mph, None);
    }

    #[test]
    fn dwell_filter_drops_slivers_and_keeps_a_village_main_street() {
        // An 80 that drops to 45 and back inside four tenths of a mile is a way
        // boundary; with no place to explain it, it goes.
        let kept = dwell_filter_speed_limits(
            &[
                sample(0.0, Some(80.0)),
                sample(10.0, Some(45.0)),
                sample(10.4, Some(80.0)),
            ],
            50.0,
            &[],
        );
        assert_eq!(kept.len(), 1);
        // The same drop beside a village survives the shorter bar: three real
        // seconds of a 35 is 0.44 miles, and this main street holds for half a
        // mile.
        let kept = dwell_filter_speed_limits(
            &[
                sample(0.0, Some(80.0)),
                sample(10.0, Some(35.0)),
                sample(10.5, Some(80.0)),
            ],
            50.0,
            &[10.2],
        );
        assert_eq!(
            kept.iter().map(|s| s.mph).collect::<Vec<_>>(),
            vec![Some(80.0), Some(35.0), Some(80.0)]
        );
    }

    #[test]
    fn a_country_line_keeps_its_first_sign_in_each_direction() {
        let row = |at: f64, mph: i64, kmh: Option<i64>| match kmh {
            Some(k) => serde_json::json!({"at_mi": at, "mph": mph, "kmh": k}),
            None => serde_json::json!({"at_mi": at, "mph": mph}),
        };
        // Shelby to Lethbridge: the line at 35.5, Montana's 70 for trucks,
        // the port's short postings, then Alberta's 50 and 110.
        let north = [
            row(3.1, 70, None),
            row(35.0, 55, None),
            row(35.4, 25, None),
            row(35.6, 30, Some(50)),
            row(36.8, 70, Some(110)),
        ];
        let kept = parse_speed_limits(&north, 101.0, "a", "b", &[], &[35.5]).unwrap();
        // Alberta's 50 km/h starts at the line, not a tenth of a mile in.
        let at_line = kept.iter().find(|s| s.at_mi == 35.5).and_then(|s| s.mph);
        assert_eq!(at_line.map(|m| (m * MILES_TO_KM).round()), Some(50.0));
        // Without the line Montana's 70 held from 35.5 to 35.6.
        let kept = parse_speed_limits(&north, 101.0, "a", "b", &[], &[]).unwrap();
        assert!(kept.iter().any(|s| s.at_mi == 35.6));
        // Southbound the first mph posting is the line's.
        let south = [
            row(5.2, 70, Some(110)),
            row(64.8, 20, Some(30)),
            row(65.4, 25, None),
            row(65.6, 70, None),
        ];
        let kept = parse_speed_limits(&south, 101.0, "a", "b", &[], &[65.5]).unwrap();
        assert!(kept.iter().any(|s| s.at_mi == 65.4 && s.mph == Some(25.0)));
    }

    fn flag(at_mi: f64, mph: f64) -> FlaggedLimit {
        FlaggedLimit { at_mi, mph }
    }

    fn mphs(samples: &[SpeedLimitSample]) -> Vec<Option<f64>> {
        samples.iter().map(|s| s.mph).collect()
    }

    fn reno_ramp() -> Vec<SpeedLimitSample> {
        vec![
            sample(0.0, Some(65.0)),
            sample(12.0, Some(45.0)),
            sample(12.9, Some(65.0)),
            sample(30.0, Some(55.0)),
        ]
    }

    #[test]
    fn a_named_ramp_posting_folds_into_the_highway_limit() {
        let (kept, folded) = fold_limit_artifacts(reno_ramp(), &[flag(12.0, 45.0)], &[]);
        assert_eq!(folded, 1);
        assert_eq!(mphs(&kept), vec![Some(65.0), Some(55.0)]);
        assert_eq!(kept[1].at_mi, 30.0);
    }

    #[test]
    fn a_town_beside_the_posting_keeps_it() {
        // The guard is the map's own reason, judged at load: a town within a
        // quarter mile of either end keeps the posting even when it is named.
        for place in [11.8, 12.4, 13.1] {
            let (kept, folded) = fold_limit_artifacts(reno_ramp(), &[flag(12.0, 45.0)], &[place]);
            assert_eq!(folded, 0, "place at {place}");
            assert_eq!(kept.len(), 4);
        }
        let (_, folded) = fold_limit_artifacts(reno_ramp(), &[flag(12.0, 45.0)], &[13.2]);
        assert_eq!(folded, 1, "a town past the guard does not explain it");
    }

    #[test]
    fn only_a_named_short_drop_and_return_folds() {
        // Not named: kept.
        let (_, folded) = fold_limit_artifacts(reno_ramp(), &[flag(12.0, 35.0)], &[]);
        assert_eq!(folded, 0);
        // Named, but the limit does not come back to where it was.
        let steps = vec![
            sample(0.0, Some(65.0)),
            sample(12.0, Some(45.0)),
            sample(12.9, Some(55.0)),
        ];
        assert_eq!(fold_limit_artifacts(steps, &[flag(12.0, 45.0)], &[]).1, 0);
        // Named, but a rise rather than a drop.
        let rise = vec![
            sample(0.0, Some(45.0)),
            sample(12.0, Some(65.0)),
            sample(12.9, Some(45.0)),
        ];
        assert_eq!(fold_limit_artifacts(rise, &[flag(12.0, 65.0)], &[]).1, 0);
        // Named, but it holds for the screen's longest span or more.
        let long = vec![
            sample(0.0, Some(65.0)),
            sample(12.0, Some(45.0)),
            sample(14.5, Some(65.0)),
        ];
        assert_eq!(fold_limit_artifacts(long, &[flag(12.0, 45.0)], &[]).1, 0);
        // The first posting has nothing before it to return to.
        let first = vec![sample(0.0, Some(45.0)), sample(0.9, Some(65.0))];
        assert_eq!(fold_limit_artifacts(first, &[flag(0.0, 45.0)], &[]).1, 0);
    }

    #[test]
    fn a_named_row_inside_a_same_number_run_still_folds() {
        // Richardson Highway at 137: the screen named the assumed 55 at
        // 137.3; the map's own 55 at 137.0 now starts the run it belongs to.
        let rows = vec![
            sample(97.8, Some(65.0)),
            sample(137.0, Some(55.0)),
            sample(137.3, Some(55.0)),
            sample(139.4, Some(65.0)),
        ];
        let kept = dwell_filter_speed_limits(&rows, 151.0, &[]);
        assert_eq!(kept[1].at_mi, 137.0);
        let (kept, folded) = fold_limit_artifacts(kept, &[flag(137.3, 55.0)], &[]);
        assert_eq!(folded, 1);
        assert_eq!(mphs(&kept), vec![Some(65.0)]);
        // A named row past the posting's end is another posting.
        let (_, folded) = fold_limit_artifacts(reno_ramp(), &[flag(12.9, 45.0)], &[]);
        assert_eq!(folded, 0);
    }

    #[test]
    fn the_list_reader_skips_the_meta_line_and_bad_rows() {
        let text = concat!(
            r#"{"meta": {"layer": "limit_artifacts"}}"#,
            "\n",
            r#"{"leg": "reno_nv_us:sacramento_ca_us", "at_mi": 12.0, "mph": 45.0}"#,
            "\n",
            "not json\n",
            r#"{"leg": "reno_nv_us:sacramento_ca_us", "at_mi": 20.5, "mph": 25}"#,
            "\n",
        );
        let flagged = flagged_limits_from(text);
        assert_eq!(flagged.len(), 1);
        assert_eq!(
            flagged["reno_nv_us:sacramento_ca_us"],
            vec![flag(12.0, 45.0), flag(20.5, 25.0)]
        );
    }
}

#[cfg(test)]
#[path = "limits_zone_tests.rs"]
mod zone_tests;
