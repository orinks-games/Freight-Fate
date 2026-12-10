//! The trip's side of [`crate::sim::through_town`]: where the windows are on
//! this route, the limit inside them, and the street bends and lanes they
//! take off the road the truck drives.
//!
//! A passed city gets a window on any highway, each side read at its own
//! leg's street threshold: 50 on an Interstate, 45 on any other road in the
//! United States, 70 km/h in Canada. The arrival window and the stray
//! postings stay on Interstate legs, and trip starts and the mid-leg
//! postings of US, state and Canadian routes are left as they are.

use crate::data::curves::{route_curves, RouteCurve};
use crate::sim::through_town::{
    passed_window, reach_short_of_bends, street_mph, HeldRoad, Side, SideBend, ThroughTown,
    ThroughTownKind, THROUGH_TOWN_GAP_MI, THROUGH_TOWN_REACH_MI, THROUGH_TOWN_STEP_MI,
    THROUGH_TOWN_STREET_MPH,
};
use crate::sim::town_limits::TOWN_BEND_MAX_ADVISORY_MPH;
use crate::sim::trip_models::highway_class;

use super::destination_exit::{destination_arrival, DestinationArrival};
use super::lookups::LaneRun;
use super::Trip;

/// One scan step: the road between a window's last off-highway sample
/// and the first one outside it is unread, so the window covers it. Less
/// left a sliver of the street posting, a few hundred feet at Springfield,
/// between the window and the highway's.
const EDGE_PAD_MI: f64 = THROUGH_TOWN_STEP_MI;

/// A street corner or a ramp: the bends a window takes off the road.
pub fn is_town_bend(curve: &RouteCurve) -> bool {
    curve.connector || curve.advisory_mph <= TOWN_BEND_MAX_ADVISORY_MPH
}

impl Trip {
    /// The posted limit where the truck is, as it drives: the origin's
    /// streets once driven, then a through-town window, then the leg's own
    /// reading. A work zone answers ahead of this in `speed_limit_at`.
    pub fn corridor_limit_at(&self, mile: f64) -> f64 {
        if let Some((until_mi, highway)) = self.town_streets_driven {
            if mile < until_mi {
                return highway;
            }
        }
        if let Some(window) = self.through_town_at(mile) {
            return window.held_mph;
        }
        self.raw_corridor_limit_at(mile)
    }

    /// The window covering a route mile, if any.
    pub fn through_town_at(&self, mile: f64) -> Option<&ThroughTown> {
        self.through_towns.iter().find(|w| w.contains(mile))
    }

    /// Whether the truck is on the highway here though the leg's own
    /// route is on the origin's streets, a ramp or a passed town's streets.
    pub fn on_interstate_past_town(&self, mile: f64) -> bool {
        self.town_streets_driven
            .is_some_and(|(until_mi, _)| mile < until_mi)
            || self.through_town_at(mile).is_some()
    }

    /// The mile whose road a lane question is asked of: inside a window, the
    /// highway's just outside it. A passed town keeps its own lanes.
    pub fn lane_road_mile(&self, mile: f64) -> f64 {
        if let Some((until_mi, _)) = self.town_streets_driven {
            if mile < until_mi {
                return until_mi;
            }
        }
        self.through_town_at(mile)
            .filter(|w| w.kind != ThroughTownKind::PassedTown)
            .map_or(mile, |w| w.source_mi)
    }

    /// The mile whose posting the held limit is: inside any held stretch,
    /// where its limit was read. Truck limits are asked of it.
    pub fn limit_road_mile(&self, mile: f64) -> f64 {
        if let Some((until_mi, _)) = self.town_streets_driven {
            if mile < until_mi {
                return until_mi;
            }
        }
        self.through_town_at(mile).map_or(mile, |w| w.source_mi)
    }

    /// The truck drove the origin's own streets to the on-ramp (the facility
    /// street chain), so the town miles at the start of this trip's first
    /// leg are behind it: from here they read the highway limit the ramp
    /// joins, the first highway-speed one within `TOWN_DEPARTURE_SCAN_MI`,
    /// and their street bends leave the road. Nothing changes where the trip
    /// already starts at a highway limit.
    pub fn join_highway_after_streets(&mut self) {
        self.town_streets_driven = None;
        self.town_streets_driven = self.highway_limit_leaving_town(0.0, 0.0);
        if self.town_streets_driven.is_some() {
            self.drop_through_town_bends();
            self.replace_stray_postings();
            // Built again on the next check, with the Interstate's lanes.
            self.lane_runs = None;
        }
        self.sync_traffic_held_road();
    }

    /// The assumed town limit's source where the truck is in a town stretch
    /// at a leg end, or None. Diagnostic: the agent server's inspector.
    pub fn town_limit_source_at(&self, mile: f64) -> Option<String> {
        if self.on_interstate_past_town(mile) {
            return None;
        }
        let (leg_i, leg_start) = self.leg_at_mile(mile);
        let leg = &self.route.legs[leg_i];
        let forward = self.route.cities[leg_i] == leg.a;
        let offset = if forward {
            mile - leg_start
        } else {
            leg.miles - (mile - leg_start)
        };
        self.town_ends
            .get(leg_i)?
            .stretch_at(offset)
            .map(|s| format!("{} mph, {}", s.mph, s.source))
    }

    /// Whether leg `i` is an Interstate.
    pub(super) fn leg_is_interstate(&self, i: usize) -> bool {
        self.route
            .legs
            .get(i)
            .is_some_and(|leg| highway_class(&leg.highway) == "interstate")
    }

    fn country_of_node(&self, i: usize) -> Option<&str> {
        let key = self.route.cities.get(i)?;
        self.world.cities.get(key).map(|c| c.country.as_str())
    }

    /// Every window on this route, in route order. Read after the town ends
    /// and before anything else reads a limit. `gap_mi` is a parameter for
    /// calibration; the trip uses [`THROUGH_TOWN_GAP_MI`].
    pub fn place_through_towns_with_gap(&self, gap_mi: f64) -> Vec<ThroughTown> {
        let legs = self.route.legs.len();
        if legs == 0 || self.is_facility_approach_route() {
            return Vec::new();
        }
        let curves = route_curves(&self.route, &self.route.cities, false);
        let bends: Vec<(f64, f64)> = curves
            .iter()
            .filter(|c| is_town_bend(c))
            .map(|c| (c.start_mi.min(c.end_mi), c.start_mi.max(c.end_mi)))
            .collect();
        let on_bend = |mile: f64| bends.iter().any(|(lo, hi)| *lo <= mile && mile <= *hi);
        let raw = |mile: f64| self.raw_corridor_limit_at(mile);
        let total = self.total_miles();
        let mut out = Vec::new();
        for k in 1..legs {
            // A border at the city: the truck has a customs booth there.
            let here = self.country_of_node(k);
            if here != self.country_of_node(k - 1) || here != self.country_of_node(k + 1) {
                continue;
            }
            // Both legs are in the node's country, by the check above.
            let canada = here == Some("CA");
            let m = self.leg_starts[k];
            let back_raw = |d: f64| raw(m - d);
            let back_bend = |d: f64| on_bend(m - d);
            let on_raw = |d: f64| raw(m + d);
            let on_bend_ahead = |d: f64| on_bend(m + d);
            let back = Side {
                limit_mi: THROUGH_TOWN_REACH_MI.min(self.route.legs[k - 1].miles / 2.0),
                street_mph: street_mph(self.leg_is_interstate(k - 1), canada),
                raw: &back_raw,
                town_bend: &back_bend,
            };
            let on = Side {
                limit_mi: THROUGH_TOWN_REACH_MI.min(self.route.legs[k].miles / 2.0),
                street_mph: street_mph(self.leg_is_interstate(k), canada),
                raw: &on_raw,
                town_bend: &on_bend_ahead,
            };
            if let Some((behind, ahead, held_mph, from_on)) = passed_window(&back, &on, gap_mi) {
                // A bend left on the road that costs the truck at the held
                // limit keeps the road's own posting: a mainline bend, or a
                // town bend the window no longer covers once it is cut.
                let side_bends = |ahead_side: bool| -> Vec<SideBend> {
                    curves
                        .iter()
                        .filter_map(|c| {
                            let (lo, hi) = (c.start_mi.min(c.end_mi), c.start_mi.max(c.end_mi));
                            let (near_mi, far_mi) = if ahead_side {
                                (lo - m, hi - m)
                            } else {
                                (m - hi, m - lo)
                            };
                            (far_mi > 0.0 && near_mi < THROUGH_TOWN_REACH_MI).then(|| SideBend {
                                near_mi,
                                far_mi,
                                safe_mph: self.stray_bend_safe_mph(c),
                                posting_mph: self.raw_corridor_limit_at(lo),
                                town: is_town_bend(c),
                            })
                        })
                        .collect()
                };
                // The held limit is still the posting read past the scan.
                let source_mi = if from_on {
                    m + ahead + THROUGH_TOWN_STEP_MI
                } else {
                    m - behind - THROUGH_TOWN_STEP_MI
                };
                let behind = reach_short_of_bends(behind, held_mph, &side_bends(false), false);
                let ahead = reach_short_of_bends(ahead, held_mph, &side_bends(true), true);
                if behind <= 0.0 && ahead <= 0.0 {
                    continue;
                }
                // Half a step either side: the edge samples are the window's.
                out.push(ThroughTown {
                    kind: ThroughTownKind::Passed,
                    node: k,
                    from_mi: m - behind - EDGE_PAD_MI,
                    to_mi: m + ahead + EDGE_PAD_MI,
                    held_mph,
                    source_mi: source_mi.clamp(0.0, total),
                });
            }
        }
        if let Some(window) = self.arrival_window(gap_mi, &on_bend) {
            out.push(window);
        }
        out
    }

    /// The town miles before the receiver's signed exit, on an Interstate
    /// last leg: the truck is still on the Interstate until it takes the
    /// exit. An in-town arrival keeps its town limits.
    fn arrival_window(&self, gap_mi: f64, on_bend: &dyn Fn(f64) -> bool) -> Option<ThroughTown> {
        let last = self.route.legs.len() - 1;
        if !self.leg_is_interstate(last) {
            return None;
        }
        let DestinationArrival::Exit { at_mi: exit_mi, .. } =
            destination_arrival(self.world, self, true)
        else {
            return None;
        };
        let total = self.total_miles();
        let behind = self.inbound_town_reach(gap_mi, on_bend);
        let from_mi = total - behind - EDGE_PAD_MI;
        // Up to the gore: the exit, its ramp and the streets after it are
        // driven as they are.
        let to_mi = exit_mi - 0.01;
        if behind <= 0.0 || from_mi >= to_mi {
            return None;
        }
        let source_mi = (from_mi - THROUGH_TOWN_STEP_MI).max(0.0);
        Some(ThroughTown {
            kind: ThroughTownKind::Arrival,
            node: last + 1,
            from_mi,
            to_mi,
            held_mph: self
                .raw_corridor_limit_at(source_mi)
                .max(THROUGH_TOWN_STREET_MPH),
            source_mi,
        })
    }

    /// How far back from the trip's end the last leg's town miles reach:
    /// the window scan on the inbound side.
    fn inbound_town_reach(&self, gap_mi: f64, on_bend: &dyn Fn(f64) -> bool) -> f64 {
        let Some(last) = self.route.legs.len().checked_sub(1) else {
            return 0.0;
        };
        let total = self.total_miles();
        let raw = |d: f64| self.raw_corridor_limit_at(total - d);
        let bend = |d: f64| on_bend(total - d);
        let side = Side {
            limit_mi: THROUGH_TOWN_REACH_MI.min(self.route.legs[last].miles / 2.0),
            street_mph: THROUGH_TOWN_STREET_MPH,
            raw: &raw,
            town_bend: &bend,
        };
        side.reach(gap_mi)
    }

    /// The same, at the game's gap, for an in-town arrival.
    pub(super) fn arrival_town_reach(&self) -> f64 {
        let bends: Vec<(f64, f64)> = route_curves(&self.route, &self.route.cities, false)
            .iter()
            .filter(|c| is_town_bend(c))
            .map(|c| (c.start_mi.min(c.end_mi), c.start_mi.max(c.end_mi)))
            .collect();
        let on_bend = |mile: f64| bends.iter().any(|(lo, hi)| *lo <= mile && mile <= *hi);
        self.inbound_town_reach(THROUGH_TOWN_GAP_MI, &on_bend)
    }

    /// Where leg `i`'s "Continue on" cue goes: 0.1 mile into the leg, or 0.1
    /// mile past the window of the town at its start, where the truck is
    /// back on the open highway.
    pub(super) fn continue_cue_mi(&self, i: usize) -> f64 {
        let start = self.leg_starts[i];
        let end = start + self.route.legs[i].miles;
        self.through_towns
            .iter()
            .find(|w| w.kind == ThroughTownKind::Passed && w.node == i)
            .map(|w| w.to_mi + 0.1)
            .filter(|at| *at < end)
            .unwrap_or(start + 0.1)
    }

    /// Every window on this route at the game's gap, then the stray
    /// postings held beside them (`sim::stray_posting`), then the passed
    /// towns held beside both (`sim::town_pass`).
    pub fn place_through_towns(&self) -> Vec<ThroughTown> {
        let mut held = self.place_through_towns_with_gap(THROUGH_TOWN_GAP_MI);
        let strays = self.place_stray_postings(&held);
        held.extend(strays);
        let towns = self.place_town_passes(&held);
        held.extend(towns);
        held
    }

    /// Places the stray postings again beside the windows already placed:
    /// the driven streets changed what neighbours them. The passed towns
    /// beside them move with them.
    fn replace_stray_postings(&mut self) {
        self.through_towns.retain(|w| {
            w.kind != ThroughTownKind::StrayPosting && w.kind != ThroughTownKind::PassedTown
        });
        let strays = self.place_stray_postings(&self.through_towns);
        self.through_towns.extend(strays);
        let towns = self.place_town_passes(&self.through_towns);
        self.through_towns.extend(towns);
    }

    /// Takes the street bends inside a window, and on the origin's streets
    /// once driven, off the road. Mainline bends stay, and so does every
    /// bend in a held stray posting: those are roads the truck drives.
    pub fn drop_through_town_bends(&mut self) {
        let spans = self.spans_read_elsewhere(false);
        self.curves.retain(|c| {
            let (lo, hi) = (c.start_mi.min(c.end_mi), c.start_mi.max(c.end_mi));
            !(is_town_bend(c) && spans.iter().any(|s| lo <= s.to_mi && hi >= s.from_mi))
        });
    }

    /// The held spans whose lanes are read elsewhere: every one but a
    /// passed town's.
    fn lane_spans(&self) -> Vec<HeldRoad> {
        let mut spans = self.held_road_spans();
        spans.retain(|s| !s.own_lanes);
        spans
    }

    /// The lane runs with each window's street lanes replaced by the
    /// highway's, read just outside it, so no lane drop is called for a
    /// street the truck does not drive.
    pub(super) fn lane_runs_past_towns(&self, runs: Vec<LaneRun>) -> Vec<LaneRun> {
        let spans = self.lane_spans();
        if spans.is_empty() {
            return runs;
        }
        let mut out = Vec::with_capacity(runs.len() + spans.len());
        for run in runs {
            let mut pieces = vec![run];
            for span in &spans {
                pieces = pieces
                    .into_iter()
                    .flat_map(|r| {
                        if r.end_mi <= span.from_mi || r.start_mi >= span.to_mi {
                            return vec![r];
                        }
                        let mut kept = Vec::new();
                        if r.start_mi < span.from_mi {
                            kept.push(LaneRun {
                                end_mi: span.from_mi,
                                ..r.clone()
                            });
                        }
                        if r.end_mi > span.to_mi {
                            kept.push(LaneRun {
                                start_mi: span.to_mi,
                                ..r.clone()
                            });
                        }
                        kept
                    })
                    .collect();
            }
            out.extend(pieces);
        }
        for span in &spans {
            if let Some((lanes, divided)) = self.lanes_at(Some(span.source_mi)) {
                out.push(LaneRun {
                    start_mi: span.from_mi,
                    end_mi: span.to_mi,
                    lanes: crate::sim::trip_models::MAX_DRIVABLE_LANES.min(lanes),
                    divided,
                });
            }
        }
        out
    }

    /// The windows, the held stray postings and the origin's driven streets
    /// as spans of road read at another mile.
    fn held_road_spans(&self) -> Vec<HeldRoad> {
        self.spans_read_elsewhere(true)
    }

    /// The same, with the stray postings and passed towns only if `strays`:
    /// their bends are roads the truck drives.
    fn spans_read_elsewhere(&self, strays: bool) -> Vec<HeldRoad> {
        let mut spans: Vec<HeldRoad> = self
            .through_towns
            .iter()
            .filter(|w| {
                strays
                    || !matches!(
                        w.kind,
                        ThroughTownKind::StrayPosting | ThroughTownKind::PassedTown
                    )
            })
            .map(|w| HeldRoad {
                from_mi: w.from_mi,
                to_mi: w.to_mi,
                source_mi: w.source_mi,
                own_lanes: w.kind == ThroughTownKind::PassedTown,
            })
            .collect();
        if let Some((until_mi, _)) = self.town_streets_driven {
            spans.insert(
                0,
                HeldRoad {
                    from_mi: 0.0,
                    to_mi: until_mi,
                    source_mi: until_mi,
                    own_lanes: false,
                },
            );
        }
        spans
    }

    /// Hands the windows, and the origin's driven streets, to the traffic
    /// bubble, so the cars around the truck run the highway's posting and
    /// lanes there too.
    pub fn sync_traffic_held_road(&mut self) {
        self.traffic_manager.held_road = self.held_road_spans();
    }
}
