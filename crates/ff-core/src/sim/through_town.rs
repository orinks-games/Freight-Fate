//! Where a route passes a city, the truck stays on the highway: the town
//! streets the leg's own route takes into the city centre are not miles this
//! trip drives.
//!
//! A leg runs from one city's centre to the next. Near each end the baked
//! route leaves the highway and follows streets to the centre, and
//! [`crate::sim::town_limits`] reads those miles as town streets. That is
//! right where a trip starts and where it ends. At a city the route only
//! passes, the truck goes by on the highway: Chicago to St. Louis stays on
//! I-55 past Joliet, and Springfield to Muskogee goes from I-44 to US-69 at
//! Joplin. Before this the limit read 40 and then "30 (assumed town limit)"
//! for seven miles at Joliet, and 25 for eight and a half at Joplin.
//!
//! This holds on every highway: Interstates, US and state routes, and
//! Canadian highways. A city with a border at it gets no window: the truck
//! has a customs booth there.
//!
//! ## The window
//!
//! DERIVED from the leg's own profile and bends, read at load and never
//! baked. A point is off the highway when it lies on a town bend (a
//! connector arc, or a bend advised at
//! [`crate::sim::town_limits::TOWN_BEND_MAX_ADVISORY_MPH`] or less, the rule
//! `town_limits` uses) or the limit as the trip reads it there is under that
//! side's street threshold ([`street_mph`]). From the city's node the scan
//! steps outward on each side, at most [`THROUGH_TOWN_REACH_MI`] and never
//! past the middle of the leg, and the window on that side ends at the
//! farthest off-highway point once [`THROUGH_TOWN_GAP_MI`] miles with no
//! such point follow it. A street posting the window reads at its edge that
//! carries on past it for less than the gap is the same street's posting
//! running out to the ramp (a 50 that ends where the Interstate's 70
//! begins), so the window takes it in.
//!
//! The held limit inside the window is DERIVED from the postings on either
//! side: each side's posting just outside its end, raised to that side's
//! street threshold, and the lower of the two. Where the Interstate is
//! posted 55 on the way into a city, the truck passes the city at 55. A
//! posting at or over the threshold outside the window stays: it is the
//! highway's own speed zone. In Canada the threshold is exactly 70 km/h, so
//! a held limit raised to it still speaks a round number.
//!
//! A bend the window leaves on the road, one that costs the truck at the
//! held limit, keeps the road's own posting ([`reach_short_of_bends`]). On
//! an Interstate the street bends are ramps and connectors and the window
//! takes them off; a US route through a town can carry a sharp mainline
//! bend on its own street (Charlottesville, a 35 bend on US-29), so the
//! window there stops short of it.
//!
//! ## The street threshold
//!
//! A screen, and one that can be wrong.
//!
//! - **Interstate, 50 mph** ([`THROUGH_TOWN_STREET_MPH`]). DERIVED from the
//!   road's class. AASHTO's "A Policy on Design Standards: Interstate
//!   System", the standard FHWA adopts in 23 CFR 625.4, sets the minimum
//!   design speed of an Interstate at 50 mph, in urban areas and in
//!   mountains. A posting under 50 on an Interstate leg near a leg end
//!   contradicts the road's own class, so it is read as a ramp or a street.
//!   Segments built before the standard can be posted lower, and the screen
//!   would take one of those for a street. [`crate::sim::stray_posting`]
//!   applies the same screen to the rest of an Interstate leg, where no bend
//!   gives the truck a reason to slow.
//! - **Any other highway in the United States, 45 mph**
//!   ([`HIGHWAY_STREET_MPH`]), and **in Canada, 70 km/h**
//!   ([`CANADA_STREET_KMH`]). ASSUMED: the owner's rule of 2026-12-08.
//!   Passing a city, a real 45 to 50 drop stays; a drop to 25 or 30 never
//!   does. A posting of 45 or more near a passed city is read as the
//!   highway's own speed zone, and one under 45 as the way to the city
//!   centre. The calibration below shows 45 is the commonest low number a
//!   US route posts away from any city, and 70 km/h the commonest in Canada.
//!   The screen can be wrong where a US route is a town's main street: the
//!   truck then holds the highway's number on a street posted 25 or 35.
//!
//! ## Calibration
//!
//! Measured 2026-12-08 on the source tree, over the 1,674 Interstate leg
//! ends with a baked profile: 1,364 have a posting under 55 within 20 miles
//! of the end. Half of those reach 2.2 miles from the end or less, 90% reach
//! 7.8 or less, and 93.4% reach 10 or less, which is the reach. More than 10
//! miles from a leg end the data posts an Interstate under 45 once in 93,861
//! miles (a 35 beside a connector arc). The gap is the length of Interstate
//! a route runs between two ramps at one city (at Joliet, 1.2 miles of I-80
//! at 55 between the ramp on and the ramp off).
//!
//! The thresholds off the Interstate, measured 2026-12-09 on the source
//! tree at f9bd9735, over every leg more than 10 miles from both its ends
//! (route miles read under 50, or under 80 km/h in Canada). US routes: 45
//! for 2,114 miles, 40 for 474, 35 for 785, 30 for 310, 25 for 206, under
//! 25 for 12. State routes: 45 for 780, 40 for 232, 35 for 340, 30 for 101,
//! 25 for 73, under 25 for 6. Canada: 70 km/h for 448, 60 for 202, 50 for
//! 426, 40 for 1. Over the 90 sweep routes (`sim_passed_city`), every one
//! of the 294 passed nodes with no border at it gets a window, 140 of them
//! off the Interstate on at least one side. Of those, the ones that hold
//! under 55 hold the road's own posting just outside the window: 45 at
//! Muskogee, Atoka, Manassas, Charlottesville, Dublin and Brunswick, 50 at
//! McAlester and Bakersfield, 70 km/h at Brandon, Nipigon and Mississauga,
//! 80 km/h at North Battleford and Lloydminster. These numbers describe the
//! map; the thresholds were not moved to fit them.
//!
//! Calibrated 2026-12-08 at the 50 threshold, over 54 long Interstate routes
//! and their 83 passed Interstate nodes: every node gets a window at a gap
//! of 1, 2 and 3 miles. From 1 to 2 miles 13 windows change. From 2 to 3, 7
//! change: 3 raise the held limit (Grand Junction 50 to 75, Brunswick 55 to
//! 65, Fayetteville 55 to 60) and 4 only grow. Kept at 2. At 2, 5 of the 83
//! hold under 55, all at 50: St. Louis, Milwaukee, Glenwood Springs and
//! Gulfport, where the Interstate itself is posted 50, and Grand Junction,
//! where a business route posted 45 starts 2.4 miles past the window.

//! ## Before the receiver's exit
//!
//! The same scan, on the inbound side of an Interstate last leg, finds where
//! the town miles start; from there to the gore of a signed destination exit
//! the truck is still on the Interstate and holds the posting just before
//! them. An in-town arrival keeps its town limits: that trip does end on the
//! town's road. The origin's town miles are the facility streets' to replace
//! (`Trip::join_highway_after_streets`).

/// Under this, a limit near a leg end on an Interstate route is a ramp or a
/// street. Also the floor of a held limit on that side, and of the arrival
/// window and the stray postings.
pub const THROUGH_TOWN_STREET_MPH: f64 = 50.0;

/// The same on any other highway in the United States: under 45 near a
/// passed city is the way to the city centre, 45 and over is the highway's
/// own speed zone.
pub const HIGHWAY_STREET_MPH: f64 = 45.0;

/// The same on a Canadian highway, in km/h: a 70 is the highway's own zone,
/// a 60 and under is a street.
pub const CANADA_STREET_KMH: f64 = 70.0;

/// The street threshold for one side of a passed city: its leg's class and
/// country. In Canada it is exactly 70 km/h in mph, so a held limit raised
/// to it still speaks a round 70.
pub fn street_mph(interstate: bool, canada: bool) -> f64 {
    if interstate {
        THROUGH_TOWN_STREET_MPH
    } else if canada {
        CANADA_STREET_KMH / crate::units::MILES_TO_KM
    } else {
        HIGHWAY_STREET_MPH
    }
}

/// How far from a city's node a window can reach, on each side.
pub const THROUGH_TOWN_REACH_MI: f64 = 10.0;

/// Miles with no off-highway point that end a window.
pub const THROUGH_TOWN_GAP_MI: f64 = 2.0;

/// The step the scan samples at.
pub const THROUGH_TOWN_STEP_MI: f64 = 0.05;

/// A street posting carried out of a window is taken in only under this:
/// at 55 and over it is a highway number.
const CARRIED_STREET_UNDER_MPH: f64 = 55.0;

/// Which town the window is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThroughTownKind {
    /// A city the route only passes, on any highway, with no border at it.
    Passed,
    /// The town miles before the receiver's signed exit.
    Arrival,
    /// A run posted under 50 in the middle of an Interstate leg with no bend
    /// to slow for (`sim::stray_posting`). Not a town: its bends stay on the
    /// road, and `node` is the route leg it is on.
    StrayPosting,
    /// A short town inside a leg that the route only passes, held under a
    /// compressed driving mode (`sim::town_pass`). The truck is on the
    /// town's road: its bends and lanes stay the town's own. `node` is the
    /// route leg it is on.
    PassedTown,
}

/// One stretch of route miles where the truck is on the highway though the
/// leg's own route reads a lower posting: a ramp or a street at a town, or
/// a stray posting mid-leg.
#[derive(Debug, Clone, PartialEq)]
pub struct ThroughTown {
    pub kind: ThroughTownKind,
    /// The route node it is for: the passed city's index in the route, or
    /// the last index for the receiver. For a stray posting, the leg.
    pub node: usize,
    pub from_mi: f64,
    pub to_mi: f64,
    /// The highway's posting carried across, never under the lower of the
    /// two sides' street thresholds ([`street_mph`]).
    pub held_mph: f64,
    /// The route mile the held limit was read at, just outside the window.
    /// Lanes and traffic read the road there too.
    pub source_mi: f64,
}

impl ThroughTown {
    pub fn contains(&self, mile: f64) -> bool {
        self.from_mi <= mile && mile <= self.to_mi
    }

    /// Whether a span of road overlaps the window.
    pub fn overlaps(&self, a: f64, b: f64) -> bool {
        a.min(b) <= self.to_mi && a.max(b) >= self.from_mi
    }
}

/// A span of route miles where the traffic bubble reads the road at another
/// mile: the highway's posting and lanes, not the street's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeldRoad {
    pub from_mi: f64,
    pub to_mi: f64,
    pub source_mi: f64,
    /// The lanes are the road's own here; only the limit is read at
    /// `source_mi` (a passed town).
    pub own_lanes: bool,
}

/// The mile to read the road at for `mile`: the source of the held span that
/// covers it, or `mile` itself.
pub fn held_road_mile(spans: &[HeldRoad], mile: f64) -> f64 {
    spans
        .iter()
        .find(|s| s.from_mi <= mile && mile <= s.to_mi)
        .map_or(mile, |s| s.source_mi)
}

/// The mile to read the lanes at for `mile`: the source of a held span
/// that covers it and reads the lanes elsewhere, or `mile` itself.
pub fn held_lane_mile(spans: &[HeldRoad], mile: f64) -> f64 {
    spans
        .iter()
        .find(|s| !s.own_lanes && s.from_mi <= mile && mile <= s.to_mi)
        .map_or(mile, |s| s.source_mi)
}

/// What one side of a window reads: `raw(d)` and `off(d)` at a distance `d`
/// out from the node on this side.
pub struct Side<'a> {
    /// The scan never goes past this distance (the reach, or half the leg).
    pub limit_mi: f64,
    /// Under this the side is off the highway ([`street_mph`]). Also this
    /// side's floor for the held limit.
    pub street_mph: f64,
    pub raw: &'a dyn Fn(f64) -> f64,
    pub town_bend: &'a dyn Fn(f64) -> bool,
}

impl Side<'_> {
    fn off(&self, d: f64) -> bool {
        // A hair under, so a 70 km/h posting is never read as under itself.
        (self.town_bend)(d) || (self.raw)(d) < self.street_mph - 1e-6
    }

    /// How far out the window reaches on this side, 0 where nothing near the
    /// node is off the highway. `gap_mi` is a parameter for calibration;
    /// the game uses [`THROUGH_TOWN_GAP_MI`].
    pub fn reach(&self, gap_mi: f64) -> f64 {
        let mut farthest = 0.0_f64;
        let mut d = THROUGH_TOWN_STEP_MI;
        while d <= self.limit_mi + 1e-9 {
            if self.off(d) {
                farthest = d;
            } else if d - farthest > gap_mi {
                break;
            }
            d += THROUGH_TOWN_STEP_MI;
        }
        if farthest <= 0.0 {
            return 0.0;
        }
        self.carry_street_posting(farthest, gap_mi)
    }

    /// Takes in a street posting read at the window's edge that runs on past
    /// it for less than the gap, ending where a different posting begins.
    fn carry_street_posting(&self, edge: f64, gap_mi: f64) -> f64 {
        let at_edge = (self.raw)(edge);
        let outside = (self.raw)(edge + THROUGH_TOWN_STEP_MI);
        if outside >= CARRIED_STREET_UNDER_MPH || outside != at_edge {
            return edge;
        }
        let mut d = edge + THROUGH_TOWN_STEP_MI;
        while d <= (edge + gap_mi).min(self.limit_mi) + 1e-9 {
            if (self.raw)(d + THROUGH_TOWN_STEP_MI) != at_edge {
                return d;
            }
            d += THROUGH_TOWN_STEP_MI;
        }
        edge
    }
}

/// The window around a passed city's node: (distance back, distance on, held
/// mph, which side the held limit came from: false for back, true for on),
/// or None where neither side has an off-highway point near the node. The
/// held limit is each side's posting outside, raised to that side's street
/// threshold, and the lower of the two.
pub fn passed_window(back: &Side, on: &Side, gap_mi: f64) -> Option<(f64, f64, f64, bool)> {
    let behind = back.reach(gap_mi);
    let ahead = on.reach(gap_mi);
    if behind <= 0.0 && ahead <= 0.0 {
        return None;
    }
    let before = (back.raw)(behind + THROUGH_TOWN_STEP_MI).max(back.street_mph);
    let after = (on.raw)(ahead + THROUGH_TOWN_STEP_MI).max(on.street_mph);
    Some(if after < before {
        (behind, ahead, after, true)
    } else {
        (behind, ahead, before, false)
    })
}

/// A bend on one side of a passed city: where it starts and ends, in miles
/// out from the node, the fastest the truck takes it before it costs
/// anything, the road's own posting there, and whether it is a town bend
/// (one a window takes off the road where it overlaps it).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SideBend {
    pub near_mi: f64,
    pub far_mi: f64,
    pub safe_mph: f64,
    pub posting_mph: f64,
    pub town: bool,
}

/// How far one side of a window reaches once the bends that cost the truck
/// at the held limit are kept on the road at its own posting.
///
/// Only bends inside the scan's reach count. A mainline bend stays on the
/// road wherever it is; a town bend stays only outside the window, so a
/// window cut short for one bend is checked again for the town bends it no
/// longer covers. A bend the truck meets driving away from the node needs
/// the road to shed from the held limit to the lower of the bend's speed
/// and the posting first (`approach_shed_mi`); one it meets on the way in is
/// entered from the posting outside, so the window starts past it. 0 where
/// nothing is left.
pub fn reach_short_of_bends(reach: f64, held_mph: f64, bends: &[SideBend], ahead: bool) -> f64 {
    let costly: Vec<&SideBend> = bends
        .iter()
        .filter(|b| b.far_mi > 0.0 && b.near_mi < reach && b.safe_mph < held_mph)
        .collect();
    let mut r = reach;
    loop {
        let next = costly
            .iter()
            // A town bend the padded window overlaps leaves the road.
            .filter(|b| !b.town || b.near_mi > r + THROUGH_TOWN_STEP_MI)
            .map(|b| {
                // The pad a window's edge gets, and a step clear of the bend.
                let near = b.near_mi.max(0.0) - 2.0 * THROUGH_TOWN_STEP_MI;
                if ahead {
                    let to = b.safe_mph.min(b.posting_mph);
                    near - crate::sim::trip_models::approach_shed_mi(held_mph, to)
                } else {
                    near
                }
            })
            .fold(r, f64::min)
            .max(0.0);
        if next >= r {
            return r;
        }
        r = next;
    }
}
