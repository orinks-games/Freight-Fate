//! What the limit is where the map has no posting: a coverage gap between
//! two baked postings, or a leg with none at all.
//!
//! The highway/region heuristic answers there, but on its own it jumps the
//! limit up to the open-road number between two lower postings: the Tri-State
//! in Lake County read 60, then 70 for six untagged miles, then 55. Two rules
//! keep it honest.
//!
//! - **A gap between two postings takes at most the higher of them**, when
//!   both are highway-speed postings, or when both are at least 45 and the
//!   gap is short. Calibrated against the baked profile itself (2026-10-19
//!   planet data): hiding a tagged stretch between two postings of 55 or
//!   more, the road inside was posted above the higher of them for most of
//!   its length 0.1% of the time over 5 miles, 0.4% over 10, 1.9% over 40.
//!   With a 45 or 50 at one end it was 2.6% over 5 miles and 5.1% over 10,
//!   rising to 13.4% over 40, so that case stops at 10 miles. With a town
//!   limit under 45 at either end (the NY-12 lesson: a village 30 whose
//!   tagging ends) the heuristic answers unchanged, since that is how a road
//!   leaves town.
//! - **The state's truck cap binds the heuristic too.** A California rig is
//!   held to 55 on every road, posted or not.
//!
//! In Canada the open-road number is not the road-class heuristic but the
//! province's statutory default (`data::province_limits`), so an unposted
//! Canadian mile speaks a round kilometers-per-hour figure.
//!
//! ## Short of the first posting
//!
//! A leg's profile often starts some way out of town, and the miles before
//! its first posting were read as nothing. The first posting caps them only
//! where it plausibly is the same road ([`first_posting_caps`]): a highway
//! number, a posting that begins inside the start town (that town's own
//! limit, Marshalltown's 65 at mile 3.3), or a 45 or more within the short
//! gap. The same two thresholds as a coverage gap, and the same calibration.
//! Anywhere else the unposted rule answers alone. Without this, US-54 from
//! Liberal read 30 for 83 miles because its one posting, at mile 82.7, is
//! Dodge City's. "First posting" here is the first one long enough to be
//! played ([`speaking_first_posting`]): a town zone a few hundred yards long
//! keeps its own miles but says nothing about the road before it.

use crate::data::province_limits::province_limit;
use crate::data::world_constants::LIMIT_EXPLAINING_CATEGORIES;
use crate::data::world_models::{Leg, SpeedLimitSample};
use crate::data::world_parsing::posting_holds;
use crate::sim::town_limits::CANADIAN_HIGHWAY_TAIL_MPH;
use crate::sim::trip_models::{
    corridor_speed_limit, leg_state_at, statutory_truck_caps, URBAN_RADIUS_MI,
};

/// Both postings around a gap at or above this: the gap is highway between
/// them, whatever its length.
pub const GAP_HOLD_HIGHWAY_MPH: f64 = 55.0;
/// Both postings at or above this, and the gap no longer than
/// [`GAP_HOLD_SHORT_MAX_MI`]: the gap is the same road between them.
pub const GAP_HOLD_SHORT_MIN_MPH: f64 = 45.0;
pub const GAP_HOLD_SHORT_MAX_MI: f64 = 10.0;

/// The index of the posting in force at a leg offset (the last at or before
/// it, the first before any).
fn posting_index(samples: &[SpeedLimitSample], offset_mi: f64) -> Option<usize> {
    if samples.is_empty() {
        return None;
    }
    Some(
        samples
            .iter()
            .rposition(|s| s.at_mi <= offset_mi)
            .unwrap_or(0),
    )
}

/// The highest limit a coverage gap may take at a leg offset, or `None`
/// where the offset is not inside a gap held by the postings around it.
pub fn gap_ceiling_mph(leg: &Leg, offset_mi: f64) -> Option<f64> {
    let samples = leg.speed_limits();
    let i = posting_index(samples, offset_mi)?;
    if samples[i].mph.is_some() || i == 0 {
        return None;
    }
    let before = samples[i - 1].mph?;
    let after = samples.get(i + 1)?;
    let after_mph = after.mph?;
    let low = before.min(after_mph);
    let length = after.at_mi - samples[i].at_mi;
    let held = low >= GAP_HOLD_HIGHWAY_MPH
        || (low >= GAP_HOLD_SHORT_MIN_MPH && length <= GAP_HOLD_SHORT_MAX_MI);
    held.then(|| before.max(after_mph))
}

/// The first posting long enough to be played: the one that speaks for
/// the unposted road before the leg's profile.
///
/// The loader always keeps a leg's first posting, however short, so a town
/// zone a few hundred yards long can lead the profile (Circle's 0.3 mile 45
/// on MT 200, 57 miles out of Wolf Point). It keeps its own miles; it is
/// no evidence about the road before it. The test is the dwell filter's own
/// ([`posting_holds`]: real seconds at the posting's speed, the shorter
/// place bar for a drop to a town speed beside a village, any agency
/// reading). A later posting is measured after the one before it, as the
/// filter does. The first has no posting before it, so the leading gap's
/// assumed limit ([`open_road_mph`]) stands in for one. A gap marker ends
/// the search: nothing short of it speaks across the gap.
pub fn speaking_first_posting(leg: &Leg) -> Option<&SpeedLimitSample> {
    let samples = leg.speed_limits();
    let first = samples.first()?;
    let places: Vec<f64> = leg
        .landmarks()
        .iter()
        .filter(|lm| LIMIT_EXPLAINING_CATEGORIES.contains(&lm.category.as_str()))
        .map(|lm| lm.at_mi)
        .collect();
    let stand_in = SpeedLimitSample {
        at_mi: first.at_mi,
        mph: Some(open_road_mph(leg, first.at_mi, "")),
        source: String::new(),
        hgv: false,
    };
    for (i, sample) in samples.iter().enumerate() {
        sample.mph?;
        let last = if i == 0 { &stand_in } else { &samples[i - 1] };
        if posting_holds(samples, i, last, leg.miles, &places) {
            return Some(sample);
        }
    }
    None
}

/// The posting that caps an unposted offset short of the leg's first
/// posting, or `None` where the unposted rule answers alone.
///
/// A first posting within [`URBAN_RADIUS_MI`] of the leg's start caps the
/// streets before it whatever its length (rule 2 below, on the posting
/// itself). Otherwise the posting is [`speaking_first_posting`], `v` from
/// leg offset `s`, and it caps an offset `o` short of the leg's first
/// posting only where one of these holds:
///
/// 1. `v` is at least [`GAP_HOLD_HIGHWAY_MPH`]: a highway number, which the
///    module's calibration covers at any length. In Canada the floor is
///    [`CANADIAN_HIGHWAY_TAIL_MPH`], so 80 km/h counts as a highway number,
///    as it does for a highway posting carried into town.
/// 2. `s` is within [`URBAN_RADIUS_MI`] of the leg's start: the posting
///    begins in the start town, so it is that town's own.
/// 3. `v` is at least [`GAP_HOLD_SHORT_MIN_MPH`] and `s - o` is at most
///    [`GAP_HOLD_SHORT_MAX_MI`]: the short-gap rule. Only when the posting
///    is the leg's actual first: a shorter posting before it is evidence
///    the limit changes there.
///
/// Anywhere else nothing was read and the unposted rule answers, ASSUMED.
pub fn capping_posting(leg: &Leg, offset_mi: f64) -> Option<&SpeedLimitSample> {
    if !before_first_posting(leg, offset_mi) {
        return None;
    }
    // A first posting in the start town is that town's own limit however
    // short it is (Abilene's 30 at mile 0.8, 0.2 mile before the 40): its
    // streets take it, as they always have.
    let first = leg.speed_limits().first()?;
    if first.mph.is_some() && first.at_mi <= URBAN_RADIUS_MI {
        return Some(first);
    }
    let posting = speaking_first_posting(leg)?;
    let v = posting.mph?;
    let s = posting.at_mi;
    let highway = if in_canada_at(leg, s) {
        CANADIAN_HIGHWAY_TAIL_MPH
    } else {
        GAP_HOLD_HIGHWAY_MPH
    };
    // The short-gap rule reads only the leg's actual first posting. A
    // posting too short to play is still evidence that the limit changes
    // there, so the posting after it says nothing about the road before the
    // short one (Natchitoches: a 35 sits before the 45; Mount Sterling: a
    // 55 sits before the 45).
    let is_first = std::ptr::eq(posting, first);
    let caps = v >= highway
        || s <= URBAN_RADIUS_MI
        || (is_first && v >= GAP_HOLD_SHORT_MIN_MPH && s - offset_mi <= GAP_HOLD_SHORT_MAX_MI);
    caps.then_some(posting)
}

/// Whether the leg's first posting caps an unposted offset short of it
/// ([`capping_posting`]).
pub fn first_posting_caps(leg: &Leg, offset_mi: f64) -> bool {
    capping_posting(leg, offset_mi).is_some()
}

/// The open-road limit where a leg has no posting, before the gap ceiling:
/// the province's statutory default in Canada, else the highway/region
/// heuristic.
pub fn open_road_mph(leg: &Leg, offset_mi: f64, region: &str) -> f64 {
    match province_limit(&leg_state_at(leg, offset_mi)) {
        Some(row) => row.mph_for(&leg.highway),
        None => corridor_speed_limit(&leg.highway, region),
    }
}

/// Whether a leg offset lies in a Canadian province or territory.
pub fn in_canada_at(leg: &Leg, offset_mi: f64) -> bool {
    province_limit(&leg_state_at(leg, offset_mi)).is_some()
}

/// The heuristic limit where a leg has no posting, with the gap ceiling
/// applied. `heuristic` is the highway/region number for the spot.
pub fn unposted_limit(leg: &Leg, offset_mi: f64, heuristic: f64) -> f64 {
    match gap_ceiling_mph(leg, offset_mi) {
        Some(ceiling) => heuristic.min(ceiling),
        None => heuristic,
    }
}

/// The statutory truck cap for this road class in the state at a leg
/// offset, or `None` where the state has no split.
pub fn unposted_truck_cap(leg: &Leg, offset_mi: f64) -> Option<(f64, String)> {
    let state = leg_state_at(leg, offset_mi);
    let (cap, _) = statutory_truck_caps(&state, &leg.highway)?;
    Some((cap, state))
}

/// Whether a leg offset lies short of the leg's first posting: the town
/// streets and the road out of town before the map read any number.
pub fn before_first_posting(leg: &Leg, offset_mi: f64) -> bool {
    leg.speed_limits()
        .first()
        .is_some_and(|first| offset_mi < first.at_mi)
}

/// Whether a leg offset has no posting in force: a coverage gap, the miles
/// before the first posting, or a leg with no profile at all.
pub fn is_unposted(leg: &Leg, offset_mi: f64) -> bool {
    let samples = leg.speed_limits();
    before_first_posting(leg, offset_mi)
        || posting_index(samples, offset_mi).is_none_or(|i| samples[i].mph.is_none())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::world_models::{CorridorDetail, StateMileage};

    fn leg(state: &str, first_at: f64, first_mph: f64) -> Leg {
        Leg::new("A", "B", 90.0, "US-54", "flat", Vec::new()).with_detail(CorridorDetail {
            speed_limits: vec![
                SpeedLimitSample {
                    at_mi: first_at,
                    mph: Some(first_mph),
                    source: String::new(),
                    hgv: false,
                },
                SpeedLimitSample {
                    at_mi: 89.0,
                    mph: Some(30.0),
                    source: String::new(),
                    hgv: false,
                },
            ],
            state_miles: vec![StateMileage::new(state, 90.0)],
            ..Default::default()
        })
    }

    #[test]
    fn a_highway_number_caps_the_road_before_it_at_any_length() {
        let leg = leg("Kansas", 60.0, 55.0);
        assert!(first_posting_caps(&leg, 1.0));
        assert!(first_posting_caps(&leg, 59.9));
    }

    #[test]
    fn a_posting_inside_the_start_town_caps_the_streets_before_it() {
        // Marshalltown's shape, and a town 30 at the radius.
        assert!(first_posting_caps(&leg("Iowa", 3.3, 65.0), 0.5));
        assert!(first_posting_caps(
            &leg("Kansas", URBAN_RADIUS_MI, 30.0),
            0.1
        ));
    }

    #[test]
    fn a_45_caps_only_the_short_gap_before_it() {
        let leg = leg("Kansas", 40.0, 45.0);
        assert!(first_posting_caps(&leg, 30.0));
        assert!(!first_posting_caps(&leg, 29.9));
    }

    #[test]
    fn a_far_town_posting_leaves_the_road_before_it_to_the_unposted_rule() {
        // US-54 out of Liberal: Dodge City's 30 at mile 82.7.
        let leg = leg("Kansas", 82.7, 30.0);
        assert!(!first_posting_caps(&leg, 40.0));
        assert!(!first_posting_caps(&leg, 75.0), "a 30 is not the short gap");
        assert!(is_unposted(&leg, 40.0));
        // At and past the posting the rule has nothing to say.
        assert!(!first_posting_caps(&leg, 82.7));
    }

    /// A leg with the given postings, `(at_mi, mph)`; `None` is a gap.
    fn profile(state: &str, highway: &str, miles: f64, rows: &[(f64, Option<f64>)]) -> Leg {
        Leg::new("A", "B", miles, highway, "flat", Vec::new()).with_detail(CorridorDetail {
            speed_limits: rows
                .iter()
                .map(|&(at_mi, mph)| SpeedLimitSample {
                    at_mi,
                    mph,
                    source: String::new(),
                    hgv: false,
                })
                .collect(),
            state_miles: vec![StateMileage::new(state, miles)],
            ..Default::default()
        })
    }

    fn cap_mph(leg: &Leg, offset: f64) -> Option<f64> {
        capping_posting(leg, offset).and_then(|p| p.mph)
    }

    #[test]
    fn a_short_first_posting_does_not_speak_for_the_road_before_it() {
        // Wolf Point to Glendive: 57 unposted miles, a 0.3 mile 45 at
        // Circle, then the 70. The 70 covers the road before the 45.
        let leg = profile(
            "Montana",
            "MT-13",
            106.0,
            &[(57.3, Some(45.0)), (57.6, Some(70.0)), (104.5, Some(45.0))],
        );
        assert_eq!(cap_mph(&leg, 50.0), Some(70.0));
        assert_eq!(cap_mph(&leg, 10.0), Some(70.0));
        assert!(first_posting_caps(&leg, 50.0));
        // The 45 keeps its own miles: the rule only speaks short of it.
        assert!(before_first_posting(&leg, 57.2));
        assert!(!before_first_posting(&leg, 57.3));
    }

    #[test]
    fn short_first_postings_before_a_gap_leave_the_road_to_the_unposted_rule() {
        // Stuttgart to Pine Bluff: a 0.2 mile 45 and a 0.4 mile 35, then
        // a gap. Nothing long enough to be played speaks before the gap.
        let leg = profile(
            "Arkansas",
            "US-79",
            38.0,
            &[
                (18.7, Some(45.0)),
                (18.9, Some(35.0)),
                (19.3, None),
                (35.0, Some(45.0)),
            ],
        );
        assert_eq!(cap_mph(&leg, 10.0), None);
        assert_eq!(cap_mph(&leg, 18.0), None);
        assert!(!first_posting_caps(&leg, 10.0));
    }

    #[test]
    fn a_45_after_a_short_first_posting_does_not_cap_the_short_gap() {
        // Natchitoches to Ruston: a 0.3 mile 35 at 32.2, then a 1.5 mile 45.
        let leg = profile(
            "Louisiana",
            "US-167",
            77.0,
            &[
                (32.2, Some(35.0)),
                (32.5, Some(45.0)),
                (34.0, Some(55.0)),
                (34.5, Some(65.0)),
            ],
        );
        assert_eq!(cap_mph(&leg, 25.0), None);
        assert_eq!(cap_mph(&leg, 32.0), None);
        // Mount Sterling to Hazard: a 1.5 mile 55 at 19.2, then a 1.8 mile
        // 45 and a gap.
        let leg = profile(
            "Kentucky",
            "Mountain Parkway",
            93.0,
            &[
                (19.2, Some(55.0)),
                (20.7, Some(45.0)),
                (22.5, None),
                (43.0, Some(55.0)),
            ],
        );
        assert_eq!(cap_mph(&leg, 15.0), None);
        assert_eq!(cap_mph(&leg, 19.0), None);
    }

    #[test]
    fn a_45_long_enough_to_be_played_still_caps_the_short_gap() {
        let leg = profile(
            "Montana",
            "MT-13",
            106.0,
            &[(57.3, Some(45.0)), (60.0, Some(70.0))],
        );
        assert_eq!(cap_mph(&leg, 50.0), Some(45.0));
        assert_eq!(cap_mph(&leg, 47.0), None, "past the short gap");
    }

    #[test]
    fn a_first_posting_in_the_start_town_still_caps_the_streets() {
        // Marshalltown's 65 at mile 3.3, and a town 30 at the radius.
        let leg = profile(
            "Iowa",
            "US-30",
            90.0,
            &[(3.3, Some(65.0)), (89.0, Some(30.0))],
        );
        assert_eq!(cap_mph(&leg, 0.5), Some(65.0));
        let leg = profile(
            "Kansas",
            "US-54",
            90.0,
            &[(URBAN_RADIUS_MI, Some(30.0)), (89.0, Some(55.0))],
        );
        assert_eq!(cap_mph(&leg, 0.1), Some(30.0));
    }

    #[test]
    fn a_short_first_posting_in_the_start_town_still_caps_its_streets() {
        // Abilene to Fort Worth: a 0.2 mile 30 at mile 0.8, then the 40.
        let leg = profile(
            "Texas",
            "I-20",
            150.0,
            &[(0.8, Some(30.0)), (1.0, Some(40.0)), (4.3, Some(75.0))],
        );
        assert_eq!(cap_mph(&leg, 0.1), Some(30.0));
        assert_eq!(cap_mph(&leg, 0.7), Some(30.0));
    }

    #[test]
    fn in_canada_80_kmh_is_a_highway_number_and_70_is_not() {
        let kmh = |k: f64| k / crate::units::MILES_TO_KM;
        assert!(first_posting_caps(&leg("Quebec", 60.0, kmh(80.0)), 1.0));
        assert!(first_posting_caps(&leg("Quebec", 60.0, kmh(90.0)), 1.0));
        assert!(!first_posting_caps(&leg("Quebec", 60.0, kmh(70.0)), 1.0));
        // 70 km/h is 43.5 mph, under the short gap's 45 too.
        assert!(!first_posting_caps(&leg("Quebec", 60.0, kmh(70.0)), 55.0));
        // In the United States a 49.7 is not.
        assert!(!first_posting_caps(&leg("Kansas", 60.0, kmh(80.0)), 1.0));
    }
}
