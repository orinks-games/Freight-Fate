//! The trip's side of [`crate::sim::stray_posting`]: the low runs on each
//! Interstate leg of this route, which of them the truck holds the
//! Interstate's posting through, and why the others are left.

use crate::data::curves::{bend_bank, leg_design_speed, route_curves, superelevation_at, RouteCurve};
use crate::sim::limit_gaps::in_canada_at;
use crate::sim::stray_posting::{low_runs, LeftFor, LowRun, Reading, STRAY_JOIN_GAP_MI};
use crate::sim::through_town::{ThroughTown, ThroughTownKind};
use crate::sim::trip_models::approach_shed_mi;

use super::destination_exit::{destination_arrival, DestinationArrival};
use super::through_towns::is_town_bend;
use super::Trip;

/// One low run on an Interstate leg of the route, and what became of it.
#[derive(Debug, Clone)]
pub struct StrayRun {
    /// The route leg it is on.
    pub leg: usize,
    pub run: LowRun,
    /// None where the run is held.
    pub left: Option<LeftFor>,
    /// The first bend that costs the truck at the held limit, where one does.
    pub bend: Option<RouteCurve>,
}

impl Trip {
    /// The fastest the truck takes `cr` before it costs anything, judged for
    /// a held run: [`Trip::bend_costs_above_mph`] at the bend's own leg's
    /// design speed, with the road steering the bend (`lane_steers`
    /// Some(true)), which is never above the roll-only answer that full lane
    /// keeping gets. ASSUMED: the grip the truck starts the trip with.
    ///
    /// Not the keyboard-only answer (Some(false)). Measured 2026-12-08 over
    /// the 841 Interstate legs: of 11,373 mainline bends posted 55 or more,
    /// 3,037 cost a truck steered by the keyboard alone at their own
    /// posting, against 269 with the road steering or on roll alone. The
    /// Interstate's own postings do not meet that standard, so a held run
    /// is not asked to.
    pub fn stray_bend_safe_mph(&self, cr: &RouteCurve) -> f64 {
        self.stray_bend_safe_with(cr, Some(true))
    }

    /// The same with a given lane answer. Calibration.
    pub fn stray_bend_safe_with(&self, cr: &RouteCurve, lane_steers: Option<bool>) -> f64 {
        let (leg_i, _) = self.leg_at_mile(cr.start_mi.min(cr.end_mi));
        let design = self
            .route
            .legs
            .get(leg_i)
            .map_or(55.0, |leg| leg_design_speed(leg));
        let radius_ft = (cr.min_radius_ft as f64).max(1.0);
        self.truck.curve_safe_mph(
            radius_ft,
            bend_bank(radius_ft, Some(design)),
            superelevation_at(radius_ft, design),
            lane_steers,
        )
    }

    /// Every low run on the route's Interstate legs, beside the given
    /// windows, joined across `join_gap_mi`. A parameter for calibration;
    /// the trip uses [`STRAY_JOIN_GAP_MI`].
    pub fn stray_runs_with_gap(&self, windows: &[ThroughTown], join_gap_mi: f64) -> Vec<StrayRun> {
        if self.route.legs.is_empty() || self.is_facility_approach_route() {
            return Vec::new();
        }
        let total = self.total_miles();
        let driven = self.town_streets_driven;
        // Past the receiver's exit gore, or into an in-town arrival's town
        // miles, the truck is leaving the Interstate: no neighbour there.
        let off_from = match destination_arrival(self.world, self, true) {
            DestinationArrival::Exit { at_mi, .. } => at_mi,
            DestinationArrival::InTown { at_mi } => at_mi.min(total - self.arrival_town_reach()),
        };
        let read = |m: f64| {
            if let Some((until_mi, highway)) = driven {
                if m < until_mi {
                    return Reading::Held(highway);
                }
            }
            if let Some(w) = windows.iter().find(|w| w.contains(m)) {
                return Reading::Held(w.held_mph);
            }
            if m >= off_from || self.in_canada_at_mile(m) {
                return Reading::Off;
            }
            Reading::Road(self.raw_corridor_limit_at(m))
        };
        // The bends the road keeps: a window's town bends, and the driven
        // streets', are off it.
        let bends: Vec<RouteCurve> = route_curves(&self.route, &self.route.cities, false)
            .into_iter()
            .filter(|c| {
                let (lo, hi) = (c.start_mi.min(c.end_mi), c.start_mi.max(c.end_mi));
                let in_window = windows.iter().any(|w| w.overlaps(lo, hi))
                    || driven.is_some_and(|(until_mi, _)| lo <= until_mi);
                !(is_town_bend(c) && in_window)
            })
            .collect();
        let mut out = Vec::new();
        for (i, leg) in self.route.legs.iter().enumerate() {
            if !self.leg_is_interstate(i) {
                continue;
            }
            let start = self.leg_starts[i];
            let end = (start + leg.miles).min(total);
            for run in low_runs(start, end, join_gap_mi, &read) {
                let (left, bend) = match run.held {
                    None => (Some(LeftFor::Neighbour), None),
                    Some((held, _)) => match self.costly_bend(&bends, &run, held) {
                        Some(bend) => (Some(LeftFor::Bend), Some(bend)),
                        None => (None, None),
                    },
                };
                out.push(StrayRun {
                    leg: i,
                    run,
                    left,
                    bend,
                });
            }
        }
        out
    }

    /// Whether the route is in Canada here: the design standard the rule
    /// rests on is the United States'.
    fn in_canada_at_mile(&self, mile: f64) -> bool {
        let (leg_i, leg_start) = self.leg_at_mile(mile);
        let leg = &self.route.legs[leg_i];
        let offset = (mile - leg_start).clamp(0.0, leg.miles.max(0.0));
        let leg_offset = if self.route.cities[leg_i] == leg.a {
            offset
        } else {
            leg.miles - offset
        };
        in_canada_at(leg, leg_offset)
    }

    /// The first bend that overlaps the run, or starts past it closer than
    /// the truck needs to shed the held limit to the bend's speed, and costs
    /// the truck at the held limit.
    fn costly_bend(&self, bends: &[RouteCurve], run: &LowRun, held: f64) -> Option<RouteCurve> {
        bends.iter().copied().find(|c| {
            let (lo, hi) = (c.start_mi.min(c.end_mi), c.start_mi.max(c.end_mi));
            if hi < run.from_mi {
                return false;
            }
            let safe = self.stray_bend_safe_mph(c);
            if safe >= held {
                return false;
            }
            lo <= run.to_mi || lo - run.to_mi < approach_shed_mi(held, safe)
        })
    }

    /// The held runs beside the given windows, as stretches the trip reads
    /// at their held limit.
    pub fn place_stray_postings(&self, windows: &[ThroughTown]) -> Vec<ThroughTown> {
        self.stray_runs_with_gap(windows, STRAY_JOIN_GAP_MI)
            .into_iter()
            .filter(|s| s.left.is_none())
            .filter_map(|s| {
                let (held_mph, at) = s.run.held?;
                // Lanes and traffic read the road where the held limit was
                // read; inside a window or the driven streets, where theirs
                // was.
                let source_mi = match (windows.iter().find(|w| w.contains(at)), self.town_streets_driven) {
                    (Some(w), _) => w.source_mi,
                    (None, Some((until_mi, _))) if at < until_mi => until_mi,
                    _ => at,
                };
                Some(ThroughTown {
                    kind: ThroughTownKind::StrayPosting,
                    node: s.leg,
                    from_mi: s.run.from_mi,
                    to_mi: s.run.to_mi,
                    held_mph,
                    source_mi,
                })
            })
            .collect()
    }
}
