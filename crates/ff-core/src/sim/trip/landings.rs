//! Rivers the road crosses by ferry or on the ice (`data::road_season`).
//!
//! A ferry is part of the road: the truck stops at the landing, the clock
//! moves through any wait for the ferry's hours and the crossing, and the
//! drive goes on from the far bank. On the ice the river is driven as road
//! and named as any river is; nothing else is said. A trip keeps the
//! crossing it was dispatched on ([`RiverCrossingSeason::phase_for_trip`]).
//!
//! The landing works like the Whittier tunnel's gate (`sim::tunnel`): the
//! wait and the crossing move `game_minutes` here, and the game logs the
//! same minutes to the driver's hours from the event (`ferry_wait`,
//! `ferry_crossing`).

use super::Trip;
use crate::data::road_season::{RiverCrossingSeason, SeasonState};
use crate::sim::trip_models::{TripEventData, TripEventKind};
use crate::sim::trip_route_helpers::stop_offset_for_direction;
use crate::sim::tunnel::{career_local_hours, wait_text};
use crate::speech_text::SpokenMessage;

/// How far before the landing "Stop at the ferry landing." is said.
pub const LANDING_NOTICE_MI: f64 = 0.5;

/// One river crossing on the route, in route miles.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteLanding {
    /// The landing the truck reaches first, in this trip's direction.
    pub at_mi: f64,
    /// The far bank the truck is set down on: `at_mi` when the leg's line
    /// has no water span.
    pub far_at_mi: f64,
    pub leg_index: usize,
    pub crossing: RiverCrossingSeason,
}

impl Trip {
    /// Every river crossing on the route, sorted, resolved by direction.
    pub fn place_landings(&self) -> Vec<RouteLanding> {
        let mut out = Vec::new();
        for (i, (start, leg)) in self
            .leg_starts
            .iter()
            .zip(self.route.legs.iter())
            .enumerate()
        {
            let forward = self.route.cities[i] == leg.a;
            for crossing in &leg.season.rivers {
                let near = stop_offset_for_direction(crossing.at_mi, leg.miles, forward);
                let far = stop_offset_for_direction(
                    crossing.far_mi.unwrap_or(crossing.at_mi),
                    leg.miles,
                    forward,
                );
                // Driven the other way, the far bank is met first.
                let (first, last) = (near.min(far), near.max(far));
                out.push(RouteLanding {
                    at_mi: start + first,
                    far_at_mi: start + last,
                    leg_index: i,
                    crossing: crossing.clone(),
                });
            }
        }
        out.sort_by(|a, b| a.at_mi.total_cmp(&b.at_mi));
        out
    }

    /// The calendar clock now (calendar hours, the date the player hears).
    pub fn calendar_now_h(&self) -> f64 {
        self.career_hours.unwrap_or(0.0) + self.calendar_shift_h + self.game_minutes / 60.0
    }

    /// The phase of a landing on this trip now.
    pub fn landing_phase(&self, landing: &RouteLanding) -> SeasonState {
        landing
            .crossing
            .phase_for_trip(self.calendar_now_h(), self.season_day_h)
    }

    /// The landing state the agent server reports: each river crossing on
    /// the leg under the truck, with its phase.
    pub fn season_status(&self) -> Vec<(String, SeasonState)> {
        let leg = self.leg_index_at(self.position_mi);
        let mut out = Vec::new();
        if let Some(road) = self
            .route
            .legs
            .get(leg)
            .and_then(|l| l.season.road.as_ref())
        {
            out.push(("road".to_string(), road.phase_on(self.calendar_now_h())));
        }
        if let Some(port) = self
            .route
            .legs
            .get(leg)
            .and_then(|l| l.season.port.as_ref())
        {
            out.push((
                "port".to_string(),
                port.season.phase_on(self.calendar_now_h()),
            ));
        }
        for landing in self.landings.iter().filter(|l| l.leg_index == leg) {
            out.push((landing.crossing.river.clone(), self.landing_phase(landing)));
        }
        out
    }

    fn leg_index_at(&self, mi: f64) -> usize {
        self.leg_starts
            .iter()
            .rposition(|start| *start <= mi + 1e-9)
            .unwrap_or(0)
    }

    /// Whether a landing crossed by ferry on this trip lies within a river's
    /// span of `at_mi`: its boarding line names the crossing, so the river
    /// is not named over it.
    pub(crate) fn ferry_landing_covers(&self, at_mi: f64) -> bool {
        let span = crate::sim::outside::RIVER_SPAN_MI;
        self.landings.iter().any(|landing| {
            at_mi >= landing.at_mi - span
                && at_mi <= landing.far_at_mi + span
                && self.landing_phase(landing) == SeasonState::Ferry
        })
    }

    /// The next ferry landing ahead of `here` that will hold the truck, in
    /// route miles: a jump while the player sleeps ends short of it, so the
    /// landing is driven live.
    pub fn ferry_landing_ahead(&self, here: f64) -> Option<f64> {
        self.landings
            .iter()
            .enumerate()
            .filter(|(i, landing)| {
                landing.at_mi > here
                    && !self.crossed_landings.contains(i)
                    && self.landing_phase(landing) == SeasonState::Ferry
            })
            .map(|(_, landing)| landing.at_mi)
            .next()
    }

    /// Set the truck down on the far bank of landing `i` after its
    /// crossing. The water between the two miles is never driven: what
    /// stands on it (landmarks, billboards, curves, posts, a toll, a river
    /// name) is latched as passed, as a restore latches what is behind it.
    /// A posted limit at the far bank that differs from the last one heard
    /// is still said, as the first sign off the boat.
    pub(crate) fn land_on_far_bank(&mut self, i: usize) {
        let Some(landing) = self.landings.get(i) else {
            return;
        };
        let (near, far) = (landing.at_mi, landing.far_at_mi);
        if far <= near {
            return;
        }
        self.position_mi = far;
        for callout in self.landmarks.iter().chain(self.billboards.iter()) {
            if callout.at_mi > near && callout.at_mi <= far {
                if callout.category == "billboard" {
                    self.announced_billboards.insert(callout.key.clone());
                } else {
                    self.announced_landmarks.insert(callout.key.clone());
                }
            }
        }
        self.latch_passed_roadside();
        self.settle_bridge();
        self.settle_rivers();
    }

    /// The half-mile notice for a ferry landing ahead, once each. From the
    /// notice to the landing the clock runs real above the bypass speed,
    /// the customs booth's law (`Trip::border_reminder_hold_mi`), so half a
    /// mile is half a mile of stopping room at any pacing.
    pub(crate) fn check_landing_notices(&mut self) {
        let position = self.position_mi;
        let due: Vec<usize> = self
            .landings
            .iter()
            .enumerate()
            .filter(|(i, landing)| {
                let ahead = landing.at_mi - position;
                ahead > 0.0
                    && ahead <= LANDING_NOTICE_MI
                    && !self.landing_notices.contains(i)
                    && self.landing_phase(landing) == SeasonState::Ferry
            })
            .map(|(i, _)| i)
            .collect();
        for i in due {
            self.landing_notices.insert(i);
            self.border_reminder_hold_mi = Some(self.landings[i].at_mi);
            self.emit(
                TripEventKind::GpsCue,
                SpokenMessage::new("Stop at the ferry landing."),
                TripEventData {
                    context: Some("ferry_landing_notice".to_string()),
                    ..Default::default()
                },
            );
        }
    }

    /// The landing the truck reaches moving from `old` to `proposed`, if a
    /// ferry holds it there: the index of the landing. Ice and landings
    /// already crossed let the truck through.
    pub(crate) fn landing_between(&self, old: f64, proposed: f64) -> Option<usize> {
        self.landings.iter().enumerate().find_map(|(i, landing)| {
            (old < landing.at_mi
                && proposed >= landing.at_mi
                && !self.crossed_landings.contains(&i)
                && self.landing_phase(landing) == SeasonState::Ferry)
                .then_some(i)
        })
    }

    /// The truck is at landing `i`: wait for the ferry's hours if it is not
    /// running, board, and cross. Moves the clock and says what happened.
    pub(crate) fn board_ferry(&mut self, i: usize) {
        let Some(landing) = self.landings.get(i).cloned() else {
            return;
        };
        self.crossed_landings.insert(i);
        let name = landing.crossing.name.clone();
        if let Some(hours) = &landing.crossing.ferry_hours {
            let local = career_local_hours(
                self.career_hours.map(|h| h + self.calendar_shift_h),
                self.start_hour,
                self.game_minutes,
                hours.time_zone(),
            );
            let minute = (local.rem_euclid(24.0) * 60.0).floor() as u32;
            let wait = hours.wait_minutes(minute);
            if wait > 0 {
                self.game_minutes += f64::from(wait);
                self.emit(
                    TripEventKind::GpsCue,
                    SpokenMessage::new(format!(
                        "The {name} ferry starts at {}. You wait about {}.",
                        hours.opens_spoken(),
                        wait_text(i64::from(wait))
                    )),
                    TripEventData {
                        amount: Some(f64::from(wait)),
                        context: Some("ferry_wait".to_string()),
                        ..Default::default()
                    },
                );
            }
        }
        let minutes = landing.crossing.crossing_minutes;
        self.game_minutes += f64::from(minutes);
        let unit = if minutes == 1 { "minute" } else { "minutes" };
        self.emit(
            TripEventKind::GpsCue,
            SpokenMessage::new(format!(
                "Boarding the {name} ferry. The crossing takes {minutes} {unit}."
            )),
            TripEventData {
                amount: Some(f64::from(minutes)),
                context: Some("ferry_crossing".to_string()),
                ..Default::default()
            },
        );
    }

    /// Minutes a closed border port keeps the truck at `booth`, with the
    /// line that says so; None when the port keeps no hours or is open.
    /// Only the booth the truck stops at is judged, on its own country's
    /// game clock.
    pub fn port_wait(&self, booth: &crate::sim::trip_models::BorderBooth) -> Option<(u32, String)> {
        let leg = self.route.legs.get(self.leg_index_at(booth.at_mi))?;
        let port = leg.season.port.as_ref()?;
        let hours = port.hours.get(&booth.entering_country)?;
        let local = career_local_hours(
            self.career_hours.map(|h| h + self.calendar_shift_h),
            self.start_hour,
            self.game_minutes,
            hours.time_zone(),
        );
        let wait = hours.wait_minutes((local.rem_euclid(24.0) * 60.0).floor() as u32);
        if wait == 0 {
            return None;
        }
        let name = port
            .names
            .get(&booth.entering_country)
            .cloned()
            .unwrap_or_else(|| booth.name.clone());
        Some((
            wait,
            format!(
                "{name} opens at {}. You wait about {}.",
                hours.opens_spoken(),
                wait_text(i64::from(wait))
            ),
        ))
    }
}
