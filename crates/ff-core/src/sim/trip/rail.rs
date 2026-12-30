//! The railways along the route (`sim::trains::route`), resolved by leg and
//! direction from each leg's `corridor.rail`.

use super::Trip;
use crate::data::rail::for_direction;
use std::collections::BTreeMap;

use crate::sim::trains::route::{LineFacts, RouteRail};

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
            let mut r = for_direction(&leg.rail().rail, leg.miles, forward, *start);
            with_passenger(&mut r, &leg.rail().passenger);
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

/// Every record's passenger figure, from its leg's map keyed by line.
fn with_passenger(rail: &mut RouteRail, passenger: &BTreeMap<String, f64>) {
    let figure = |line: &mut LineFacts| {
        line.passenger_per_day = passenger.get(&line.segment).copied();
    };
    rail.crossings.iter_mut().for_each(|c| figure(&mut c.line));
    rail.separations
        .iter_mut()
        .for_each(|s| figure(&mut s.line));
    rail.beside.iter_mut().for_each(|b| figure(&mut b.line));
}
