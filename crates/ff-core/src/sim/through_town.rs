//! Where an Interstate route passes a city, the truck stays on the
//! Interstate: the town streets the leg's own route takes into the city
//! centre are not miles this trip drives.
//!
//! A leg runs from one city's centre to the next. Near each end the baked
//! route leaves the Interstate on a ramp and follows streets to the centre,
//! and [`crate::sim::town_limits`] reads those miles as town streets. That is
//! right where a trip starts and where it ends. At a city the route only
//! passes, with an Interstate on both sides, the truck goes by on the
//! Interstate: Chicago to St. Louis stays on I-55 past Joliet. Before this
//! the limit there read 40 and then "30 (assumed town limit)" for seven
//! miles, at Joliet, Bloomington and Springfield alike.
//!
//! ## The window
//!
//! DERIVED from the leg's own profile and bends, read at load and never
//! baked. A point is off the Interstate when it lies on a town bend (a
//! connector arc, or a bend advised at
//! [`crate::sim::town_limits::TOWN_BEND_MAX_ADVISORY_MPH`] or less, the rule
//! `town_limits` uses) or the limit as the trip reads it there is under
//! [`THROUGH_TOWN_STREET_MPH`]. From the city's node the scan steps outward
//! on each side, at most [`THROUGH_TOWN_REACH_MI`] and never past the middle
//! of the leg, and the window on that side ends at the farthest
//! off-Interstate point once [`THROUGH_TOWN_GAP_MI`] miles with no such point
//! follow it. A street posting the window reads at its edge that carries on
//! past it for less than the gap is the same street's posting running out to
//! the ramp (a 50 that ends where the Interstate's 70 begins), so the window
//! takes it in.
//!
//! The held limit inside the window is DERIVED from the postings on either
//! side: the lower of the limits just outside its two ends, and never under
//! [`THROUGH_TOWN_STREET_MPH`]. Where the Interstate is posted 55 on the way
//! into a city, the truck passes the city at 55. A posting of 50 to 54
//! outside the window stays: it is the Interstate's own urban limit.
//!
//! ## The street threshold
//!
//! DERIVED from the road's class, and a screen that can be wrong. AASHTO's
//! "A Policy on Design Standards: Interstate System", the standard FHWA
//! adopts in 23 CFR 625.4, sets the minimum design speed of an Interstate
//! at 50 mph, in urban areas and in mountains. A posting under 50 on an
//! Interstate leg near a leg end contradicts the road's own class, so it is
//! read as a ramp or a street. Segments built before the standard can be
//! posted lower, and the screen would take one of those for a street.
//! [`crate::sim::stray_posting`] applies the same screen to the rest of an
//! Interstate leg, where no bend gives the truck a reason to slow.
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
/// street. Also the floor of a held limit.
pub const THROUGH_TOWN_STREET_MPH: f64 = 50.0;

/// How far from a city's node a window can reach, on each side.
pub const THROUGH_TOWN_REACH_MI: f64 = 10.0;

/// Miles with no off-Interstate point that end a window.
pub const THROUGH_TOWN_GAP_MI: f64 = 2.0;

/// The step the scan samples at.
pub const THROUGH_TOWN_STEP_MI: f64 = 0.05;

/// A street posting carried out of a window is taken in only under this:
/// at 55 and over it is a highway number.
const CARRIED_STREET_UNDER_MPH: f64 = 55.0;

/// Which town the window is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThroughTownKind {
    /// A city the route only passes, with an Interstate on both sides.
    Passed,
    /// The town miles before the receiver's signed exit.
    Arrival,
    /// A run posted under 50 in the middle of an Interstate leg with no bend
    /// to slow for (`sim::stray_posting`). Not a town: its bends stay on the
    /// road, and `node` is the route leg it is on.
    StrayPosting,
}

/// One stretch of route miles where the truck is on the Interstate though
/// the leg's own route reads a lower posting: a ramp or a street at a town,
/// or a stray posting mid-leg.
#[derive(Debug, Clone, PartialEq)]
pub struct ThroughTown {
    pub kind: ThroughTownKind,
    /// The route node it is for: the passed city's index in the route, or
    /// the last index for the receiver. For a stray posting, the leg.
    pub node: usize,
    pub from_mi: f64,
    pub to_mi: f64,
    /// The Interstate's posting carried across, never under
    /// [`THROUGH_TOWN_STREET_MPH`].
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
/// mile: the Interstate's posting and lanes, not the street's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeldRoad {
    pub from_mi: f64,
    pub to_mi: f64,
    pub source_mi: f64,
}

/// The mile to read the road at for `mile`: the source of the held span that
/// covers it, or `mile` itself.
pub fn held_road_mile(spans: &[HeldRoad], mile: f64) -> f64 {
    spans
        .iter()
        .find(|s| s.from_mi <= mile && mile <= s.to_mi)
        .map_or(mile, |s| s.source_mi)
}

/// What one side of a window reads: `raw(d)` and `off(d)` at a distance `d`
/// out from the node on this side.
pub struct Side<'a> {
    /// The scan never goes past this distance (the reach, or half the leg).
    pub limit_mi: f64,
    pub raw: &'a dyn Fn(f64) -> f64,
    pub town_bend: &'a dyn Fn(f64) -> bool,
}

impl Side<'_> {
    fn off(&self, d: f64) -> bool {
        (self.town_bend)(d) || (self.raw)(d) < THROUGH_TOWN_STREET_MPH
    }

    /// How far out the window reaches on this side, 0 where nothing near the
    /// node is off the Interstate. `gap_mi` is a parameter for calibration;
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
/// or None where neither side has an off-Interstate point near the node.
pub fn passed_window(back: &Side, on: &Side, gap_mi: f64) -> Option<(f64, f64, f64, bool)> {
    let behind = back.reach(gap_mi);
    let ahead = on.reach(gap_mi);
    if behind <= 0.0 && ahead <= 0.0 {
        return None;
    }
    let before = (back.raw)(behind + THROUGH_TOWN_STEP_MI);
    let after = (on.raw)(ahead + THROUGH_TOWN_STEP_MI);
    let (held, from_on) = if after < before {
        (after, true)
    } else {
        (before, false)
    };
    Some((behind, ahead, held.max(THROUGH_TOWN_STREET_MPH), from_on))
}
