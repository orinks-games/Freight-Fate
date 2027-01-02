//! The trip's side of [`crate::sim::stray_posting`]: the low runs on each
//! Interstate leg of this route, which of them the truck holds the
//! Interstate's posting through, and why the others are left.

use crate::data::curves::{
    bend_bank, leg_design_speed, route_curves, superelevation_at, RouteCurve,
};
use crate::data::world_models::Leg;
use crate::sim::limit_gaps::in_canada_at;
use crate::sim::stray_posting::{
    low_runs, min_held_piece_mi, split_run, BendSpan, LeftFor, LowRun, Reading, STRAY_JOIN_GAP_MI,
};
use crate::sim::through_town::{ThroughTown, ThroughTownKind};

use super::destination_exit::{destination_arrival, DestinationArrival};
use super::through_towns::is_town_bend;
use super::Trip;

/// One low run on an Interstate leg of the route, and what became of it.
#[derive(Debug, Clone)]
pub struct StrayRun {
    /// The route leg it is on.
    pub leg: usize,
    pub run: LowRun,
    /// None where some of the run is held.
    pub left: Option<LeftFor>,
    /// The first bend that costs the truck at the held limit, where one does.
    pub bend: Option<RouteCurve>,
    /// The pieces held at the held limit: the whole run, or what its costly
    /// bends leave.
    pub held: Vec<(f64, f64)>,
    /// The pieces that keep the run's own posting, each with its bend.
    pub kept: Vec<(f64, f64, RouteCurve)>,
}

/// The Interstate part in leg miles, measured from A toward B. The map
/// has no road class per mile. For the three Interstate-to-numbered-road
/// legs, use the junction where the archived route leaves the Interstate.
/// Read its mile from the forward carriageway even when driving B to A.
/// A sign naming the next road alone is insufficient: I-55 exit 211
/// already signs MS 7, but this route stays on I-55 to exit 227.
/// If the junction goes missing, keep the postings on that mixed leg.
fn interstate_prefix(leg: &Leg) -> f64 {
    let exit = match (leg.a.as_str(), leg.b.as_str(), leg.highway.as_str()) {
        ("bangor_me_us", "madawaska_me_us", "I-95 / US-1") => "302",
        ("grenada_ms_us", "oxford_ms_us", "I-55 / MS-7") => "227",
        ("watertown_ny_us", "ogdensburg_ny_us", "I-81 / NY-37") => "172",
        _ => return leg.miles,
    };
    leg.interchanges_toward(true)
        .find(|junction| junction.exit_ref == exit)
        .map_or(0.0, |junction| junction.at_mi)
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
        self.stray_runs_split_with(windows, join_gap_mi, &min_held_piece_mi)
    }

    /// The same with a given shortest held piece, a function of the held
    /// limit. Calibration.
    pub fn stray_runs_split_with(
        &self,
        windows: &[ThroughTown],
        join_gap_mi: f64,
        min_piece: &dyn Fn(f64) -> f64,
    ) -> Vec<StrayRun> {
        if self.route.legs.is_empty() || self.is_facility_approach_route() {
            return Vec::new();
        }
        let total = self.total_miles();
        let driven = self.town_streets_driven;
        let off_from = self.held_runs_off_from();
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
        let (bends, spans) = self.held_run_bends(windows);
        let mut out = Vec::new();
        for (i, leg) in self.route.legs.iter().enumerate() {
            if !self.leg_is_interstate(i) {
                continue;
            }
            // Bound the search itself so a surface-road posting cannot
            // serve as the far neighbour of a low run on the Interstate.
            let origin = self.leg_starts[i];
            let prefix = interstate_prefix(leg);
            let (start, end) = if self.route.cities[i] == leg.a {
                (origin, origin + prefix)
            } else {
                (origin + (leg.miles - prefix), origin + leg.miles)
            };
            for run in low_runs(start, end.min(total), join_gap_mi, &read) {
                let (held, kept) = match run.held {
                    None => (Vec::new(), Vec::new()),
                    Some((held_mph, _)) => {
                        let posting = |m: f64| self.raw_corridor_limit_at(m);
                        let split = split_run(&run, held_mph, &spans, &posting, min_piece);
                        let kept: Vec<_> = split
                            .kept
                            .iter()
                            .map(|k| (k.from_mi, k.to_mi, bends[k.bend]))
                            .collect();
                        (split.held, kept)
                    }
                };
                let left = if run.held.is_none() {
                    Some(LeftFor::Neighbour)
                } else if held.is_empty() {
                    Some(LeftFor::Bend)
                } else {
                    None
                };
                let bend = kept.first().map(|k| k.2);
                out.push(StrayRun {
                    leg: i,
                    run,
                    left,
                    bend,
                    held,
                    kept,
                });
            }
        }
        out
    }

    /// Past the receiver's exit gore, or into an in-town arrival's town
    /// miles, the truck is leaving the highway: no neighbour there.
    pub(super) fn held_runs_off_from(&self) -> f64 {
        let total = self.total_miles();
        match destination_arrival(self.world, self, true) {
            DestinationArrival::Exit { at_mi, .. } => at_mi,
            DestinationArrival::InTown { at_mi } => at_mi.min(total - self.arrival_town_reach()),
        }
    }

    /// The bends a held run is split at, and their spans judged at the
    /// held-run bend rule (`stray_bend_safe_mph`): every bend the road
    /// keeps. A window's town bends, and the driven streets', are off it.
    pub(super) fn held_run_bends(
        &self,
        windows: &[ThroughTown],
    ) -> (Vec<RouteCurve>, Vec<BendSpan>) {
        let driven = self.town_streets_driven;
        let bends: Vec<RouteCurve> = route_curves(&self.route, &self.route.cities, false)
            .into_iter()
            .filter(|c| {
                let (lo, hi) = (c.start_mi.min(c.end_mi), c.start_mi.max(c.end_mi));
                let in_window = windows.iter().any(|w| {
                    !matches!(
                        w.kind,
                        ThroughTownKind::StrayPosting | ThroughTownKind::PassedTown
                    ) && w.overlaps(lo, hi)
                }) || driven.is_some_and(|(until_mi, _)| lo <= until_mi);
                !(is_town_bend(c) && in_window)
            })
            .collect();
        let spans: Vec<BendSpan> = bends
            .iter()
            .map(|c| BendSpan {
                from_mi: c.start_mi.min(c.end_mi),
                to_mi: c.start_mi.max(c.end_mi),
                safe_mph: self.stray_bend_safe_mph(c),
            })
            .collect();
        (bends, spans)
    }

    /// Whether the route is in Canada here: the design standard the rule
    /// rests on is the United States'.
    pub(crate) fn in_canada_at_mile(&self, mile: f64) -> bool {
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

    /// The held runs beside the given windows, as stretches the trip reads
    /// at their held limit.
    pub fn place_stray_postings(&self, windows: &[ThroughTown]) -> Vec<ThroughTown> {
        let mut out = Vec::new();
        for s in self.stray_runs_with_gap(windows, STRAY_JOIN_GAP_MI) {
            let Some((held_mph, at)) = s.run.held else {
                continue;
            };
            // Lanes and traffic read the road where the held limit was read;
            // inside a window or the driven streets, where theirs was.
            let source_mi = match (
                windows.iter().find(|w| w.contains(at)),
                self.town_streets_driven,
            ) {
                (Some(w), _) => w.source_mi,
                (None, Some((until_mi, _))) if at < until_mi => until_mi,
                _ => at,
            };
            for (from_mi, to_mi) in s.held {
                out.push(ThroughTown {
                    kind: ThroughTownKind::StrayPosting,
                    node: s.leg,
                    from_mi,
                    to_mi,
                    held_mph,
                    source_mi,
                });
            }
        }
        out
    }
}
