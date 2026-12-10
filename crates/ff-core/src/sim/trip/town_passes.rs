//! The trip's side of [`crate::sim::town_pass`]: the passed towns this
//! route holds at highway speed, the driving mode change that places or
//! drops them, and the town names they still explain.

use crate::data::world_constants::LIMIT_PLACE_NEAR_MI;
use crate::sim::stray_posting::{min_held_piece_mi, split_run, LowRun, Reading};
use crate::sim::through_town::{ThroughTown, ThroughTownKind};
use crate::sim::town_pass::{
    real_seconds_inside, short_enough, town_runs, TownPassEvent, TOWN_PASS_BOOTH_APPROACH_MI,
};
use crate::sim::trip_models::posted_sample_at;

use super::Trip;

/// After a customs booth the truck starts from the booth: the road just
/// past it is the booth's too (`destination_exit::PAST_BOOTH_MI`).
const PAST_BOOTH_MI: f64 = 0.1;

/// Why a town run inside a leg was not held, or that it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TownRunVerdict {
    /// Held, whole or in the pieces its bends leave.
    Held,
    /// A neighbour is not highway, or is miles that are no neighbour.
    Neighbour,
    /// A limit in it is a truck posting.
    TruckPosting,
    /// It is on a customs booth's approach.
    Border,
    /// The truck would be inside it for the bar or longer.
    TooLong,
    /// Its bends keep all of it.
    Bend,
}

/// One town run on the route, judged.
#[derive(Debug, Clone)]
pub struct TownRunJudged {
    pub leg: usize,
    pub run: LowRun,
    /// Real seconds inside it at its postings, at the trip's driving mode.
    pub real_s: f64,
    pub verdict: TownRunVerdict,
    /// The pieces held at the held limit.
    pub held: Vec<(f64, f64)>,
}

impl Trip {
    /// Every town run inside a leg of this route beside the given windows,
    /// judged at `time_scale`. Judged whatever the setting: calibration and
    /// the inventory read it. The trip places only what
    /// [`Trip::place_town_passes`] keeps.
    pub fn judge_town_runs(&self, windows: &[ThroughTown], time_scale: f64) -> Vec<TownRunJudged> {
        if self.route.legs.is_empty() || self.is_facility_approach_route() {
            return Vec::new();
        }
        let total = self.total_miles();
        let driven = self.town_streets_driven;
        let off_from = self.held_runs_off_from();
        let read = |m: f64| {
            let canada = self.in_canada_at_mile(m);
            if let Some((until_mi, highway)) = driven {
                if m < until_mi {
                    return (Reading::Held(highway), canada);
                }
            }
            if let Some(w) = windows.iter().find(|w| w.contains(m)) {
                return (Reading::Held(w.held_mph), canada);
            }
            if m >= off_from {
                return (Reading::Off, canada);
            }
            (Reading::Road(self.raw_corridor_limit_at(m)), canada)
        };
        let booths = self.booth_miles();
        let (_, spans) = self.held_run_bends(windows);
        let posting = |m: f64| self.raw_corridor_limit_at(m);
        let mut out = Vec::new();
        for i in 0..self.route.legs.len() {
            let start = self.leg_starts[i];
            let end = (start + self.route.legs[i].miles).min(total);
            for run in town_runs(start, end, &read) {
                let real_s = real_seconds_inside(run.from_mi, run.to_mi, time_scale, &posting);
                let mut held = Vec::new();
                let verdict = if run.held.is_none() {
                    TownRunVerdict::Neighbour
                } else if self.truck_posting_in(run.from_mi, run.to_mi) {
                    TownRunVerdict::TruckPosting
                } else if booths.iter().any(|b| {
                    run.from_mi <= b + PAST_BOOTH_MI && run.to_mi >= b - TOWN_PASS_BOOTH_APPROACH_MI
                }) {
                    TownRunVerdict::Border
                } else if !short_enough(real_s) {
                    TownRunVerdict::TooLong
                } else {
                    let held_mph = run.held.map_or(0.0, |h| h.0);
                    held = split_run(&run, held_mph, &spans, &posting, &min_held_piece_mi).held;
                    if held.is_empty() {
                        TownRunVerdict::Bend
                    } else {
                        TownRunVerdict::Held
                    }
                };
                out.push(TownRunJudged {
                    leg: i,
                    run,
                    real_s,
                    verdict,
                    held,
                });
            }
        }
        out
    }

    /// The passed towns held beside the given windows, as stretches the
    /// trip reads at their held limit. None unless the trip holds them.
    pub fn place_town_passes(&self, windows: &[ThroughTown]) -> Vec<ThroughTown> {
        if !self.town_pass.holds() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for judged in self.judge_town_runs(windows, self.time_scale) {
            let Some((held_mph, at)) = judged.run.held else {
                continue;
            };
            // The limit is read where the neighbour's was: inside a window
            // or the driven streets, where theirs was.
            let source_mi = match (
                windows.iter().find(|w| w.contains(at)),
                self.town_streets_driven,
            ) {
                (Some(w), _) => w.source_mi,
                (None, Some((until_mi, _))) if at < until_mi => until_mi,
                _ => at,
            };
            for (from_mi, to_mi) in judged.held {
                out.push(ThroughTown {
                    kind: ThroughTownKind::PassedTown,
                    node: judged.leg,
                    from_mi,
                    to_mi,
                    held_mph,
                    source_mi,
                });
            }
        }
        out
    }

    /// The held passed town covering a route mile, if any.
    pub fn passed_town_at(&self, mile: f64) -> Option<&ThroughTown> {
        self.through_towns
            .iter()
            .find(|w| w.kind == ThroughTownKind::PassedTown && w.contains(mile))
    }

    /// Whether a town name at `at_mi` names a held passed town: inside it,
    /// or within `LIMIT_PLACE_NEAR_MI` of it. Such a name explains a limit.
    pub fn names_held_town(&self, at_mi: f64) -> bool {
        self.through_towns.iter().any(|w| {
            w.kind == ThroughTownKind::PassedTown
                && w.from_mi - LIMIT_PLACE_NEAR_MI <= at_mi
                && at_mi <= w.to_mi + LIMIT_PLACE_NEAR_MI
        })
    }

    /// The driving mode in force changed, at a stop: the passed towns are
    /// placed or dropped for it, and the town names they explain follow.
    /// Real time gives back every posted limit. Congestion zones and
    /// enforcement posts stay as they were placed at departure.
    pub fn set_driving_mode(&mut self, time_scale: f64) {
        self.time_scale = time_scale;
        let next = self.town_pass.next(TownPassEvent::DrivingMode(time_scale));
        if next == self.town_pass {
            return;
        }
        self.town_pass = next;
        self.through_towns
            .retain(|w| w.kind != ThroughTownKind::PassedTown);
        let towns = self.place_town_passes(&self.through_towns);
        self.through_towns.extend(towns);
        self.sync_traffic_held_road();
        self.lane_runs = None;
        let explains: Vec<bool> = self
            .landmarks
            .iter()
            .map(|c| c.category == "village" && self.village_explains_drop(c.at_mi))
            .collect();
        for (callout, explains) in self.landmarks.iter_mut().zip(explains) {
            if callout.category == "village" {
                callout.explains_limit = explains;
            }
        }
    }

    /// Whether any posting strictly between two route miles is a truck
    /// posting (`maxspeed:hgv`).
    fn truck_posting_in(&self, from_mi: f64, to_mi: f64) -> bool {
        let step = crate::sim::through_town::THROUGH_TOWN_STEP_MI;
        let mut m = from_mi + step / 2.0;
        while m < to_mi {
            let (leg_i, leg_start) = self.leg_at_mile(m);
            let leg = &self.route.legs[leg_i];
            let offset = (m - leg_start).clamp(0.0, leg.miles.max(0.0));
            let leg_offset = if self.route.cities[leg_i] == leg.a {
                offset
            } else {
                leg.miles - offset
            };
            if posted_sample_at(leg, leg_offset).is_some_and(|s| s.hgv) {
                return true;
            }
            m += step;
        }
        false
    }

    /// Route miles of the customs booths, where the route crosses a border.
    fn booth_miles(&self) -> Vec<f64> {
        let country = |key: &str| self.world.cities.get(key).map(|c| c.country.clone());
        let crosses = self
            .route
            .cities
            .windows(2)
            .any(|pair| country(&pair[0]) != country(&pair[1]));
        if !crosses {
            return Vec::new();
        }
        self.build_navigation_cues_and_border_booths()
            .1
            .iter()
            .map(|b| b.at_mi)
            .collect()
    }
}
