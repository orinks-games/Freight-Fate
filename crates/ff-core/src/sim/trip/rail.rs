//! The railways along the route (`sim::trains::route`), resolved by leg and
//! direction from each leg's `corridor.rail`.

use super::Trip;
use crate::data::rail::for_direction;
use crate::sim::trains::route::RouteRail;

impl Trip {
    /// Every railway record on the route in route miles, each list in mile
    /// order, turned for the direction each leg is driven. Empty on a
    /// facility approach route. Nothing here is wired into the drive yet:
    /// the simulation reads it.
    pub fn place_rail(&self) -> RouteRail {
        let mut out = RouteRail::default();
        if self.is_facility_approach_route() {
            return out;
        }
        for (i, (start, leg)) in self
            .leg_starts
            .iter()
            .zip(self.route.legs.iter())
            .enumerate()
        {
            let forward = self.route.cities[i] == leg.a;
            let r = for_direction(&leg.rail().rail, leg.miles, forward, *start);
            out.crossings.extend(r.crossings);
            out.separations.extend(r.separations);
            out.beside.extend(r.beside);
        }
        out.crossings.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi));
        out.separations.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi));
        out.beside.sort_by(|a, b| a.from_mi.total_cmp(&b.from_mi));
        out
    }
}
