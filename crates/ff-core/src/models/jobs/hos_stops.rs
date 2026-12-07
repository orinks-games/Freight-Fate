//! Rest-stop estimates from the active shift and remaining route.

use crate::data::world::World;
use crate::data::world_models::Route;
use crate::models::jobs::deadline::{curve_ceilings, route_drive_hours_between};
use crate::sim::hos::{enforces_shift_window, limits, HosClock, HosLimit, BREAK_MIN};
use crate::sim::trip_models::RoadStop;

/// Assumed allowance for leaving the road and parking, in game minutes.
pub const STOP_ACCESS_MIN: f64 = 5.0;
/// Extra planning allowance for slowing, traffic and finding the entrance.
pub const STOP_MARGIN_MIN: f64 = 5.0;
/// Time still available after reaching an optional, comfortably early stop.
pub const COMFORT_BUFFER_MIN: f64 = 30.0;
/// Avoid advising a stop far too early when the final legal stop is already
/// comfortable. A much earlier stop is still preferable to a tight fallback.
pub const COMFORT_BUFFER_MAX_MIN: f64 = 90.0;

#[derive(Debug, Clone, PartialEq)]
pub struct HosStopOption {
    pub stop: RoadStop,
    pub ahead_mi: f64,
    pub travel_min: f64,
}

pub struct StopPlanningRoute<'a> {
    pub route: &'a Route,
    pub stops: &'a [RoadStop],
    pub position_mi: f64,
    pub bobtail: bool,
    /// Remaining departure street time before this highway route begins.
    pub local_drive_min: f64,
    pub world: Option<&'a World>,
}

/// Purpose of the planned stop on the road ahead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HosStopPurpose {
    Break,
    Sleep,
    CycleRestart { hours: u32 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct HosStopAdvice {
    pub action: &'static str,
    pub purpose: HosStopPurpose,
    pub limit_kind: &'static str,
    pub remaining_min: f64,
    pub stop: Option<RoadStop>,
    pub ahead_mi: f64,
    pub travel_min: f64,
    /// The destination, including arrival access and planning margin, fits
    /// inside the same limit that would otherwise require this stop.
    pub destination_reachable: bool,
    pub destination_travel_min: f64,
    /// An earlier compatible stop in the useful 30-to-90-minute buffer window,
    /// or an earlier safe stop when the final fallback is tight. Otherwise the
    /// final stop itself when it has at least 30 minutes of estimated buffer.
    pub suggested: Option<HosStopOption>,
}

impl HosStopAdvice {
    /// Early optional road hint, distinguishing a comfortable plan from the
    /// legal fallback. The full estimates stay in requested readouts.
    pub fn planning_hint(
        &self,
        suggested_distance: &str,
        fallback_distance: &str,
    ) -> Option<String> {
        if self.destination_reachable {
            return None;
        }
        let mut action = self.action.to_string();
        if let Some(first) = action.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        Some(match &self.stop {
            Some(stop) => match &self.suggested {
                Some(suggested) if suggested.stop.at_mi < stop.at_mi => format!(
                    "{action} stop: {suggested_name}, {suggested_distance} ahead. Last legal stop: {last_name}, {fallback_distance} ahead.",
                    suggested_name = suggested.stop.spoken_name(),
                    last_name = stop.spoken_name(),
                ),
                Some(_) => format!(
                    "{action} stop: {name}, {fallback_distance} ahead. Also the last legal stop.",
                    name = stop.spoken_name(),
                ),
                None => format!(
                    "No {lower} stop with 30 minutes to spare. Last legal stop: {name}, {fallback_distance} ahead.",
                    lower = self.action,
                    name = stop.spoken_name(),
                ),
            },
            None => format!(
                "No reachable {lower} stop before your hours limit.",
                lower = self.action,
            ),
        })
    }

    pub fn summary(&self, suggested_distance: &str, fallback_distance: &str) -> String {
        if self.destination_reachable {
            return format!(
                "Destination fits this shift, about {:.0} minutes. No rest stop needed first.",
                self.destination_travel_min.ceil()
            );
        }
        match &self.stop {
            Some(stop) if self.suggested.as_ref().is_some_and(|s| s.stop.at_mi < stop.at_mi) => {
                let suggested = self.suggested.as_ref().expect("checked above");
                format!(
                    "{action} stop {suggested_name}, {suggested_distance}, {suggested_minutes:.0} minutes. {buffer:.0} minutes to the limit. Last legal: {last_name}, {fallback_distance}, {last_minutes:.0} minutes.",
                    action = self.action,
                    suggested_name = suggested.stop.spoken_name(),
                    suggested_minutes = suggested.travel_min.ceil(),
                    buffer = (self.remaining_min - suggested.travel_min).floor(),
                    last_name = stop.spoken_name(),
                    last_minutes = self.travel_min.ceil(),
                )
            }
            Some(stop) => format!(
                "Last legal {action} stop {name}, {fallback_distance}, {minutes:.0} minutes. {buffer:.0} minutes to the limit. {earlier} Stop here.",
                action = self.action,
                name = stop.spoken_name(),
                minutes = self.travel_min.ceil(),
                buffer = (self.remaining_min - self.travel_min).floor(),
                earlier = if self.suggested.is_some() {
                    "This stop also leaves time to spare."
                } else {
                    "No earlier stop leaves 30 minutes to spare."
                },
            ),
            None => format!(
                "No {action} stop left before your hours limit, {minutes:.0} minutes remaining. Stop soon. A shoulder rest can draw a ticket.",
                action = self.action, minutes = self.remaining_min.max(0.0),
            ),
        }
    }

    /// Short automatic road call. Full estimates remain in requested readouts.
    pub fn road_warning(&self, distance: &str) -> Option<String> {
        let stop = self.stop.as_ref()?;
        Some(format!(
            "Last reachable {action} stop: {name}, {distance} ahead. Plan to stop here.",
            action = self.action,
            name = stop.spoken_name(),
        ))
    }
}

/// Minutes to the nearest stop ahead with parking where the driver can
/// sleep, estimated the way [`plan_hos_stop`] estimates its stops; `None`
/// when the route knows of none. Used for a rest call's moved appointment.
pub fn nearest_sleep_stop_travel_min(request: &StopPlanningRoute<'_>) -> Option<f64> {
    let stop = request
        .stops
        .iter()
        .filter(|stop| {
            stop.at_mi >= request.position_mi
                && stop.at_mi <= request.route.miles()
                && stop.parking != "none"
                && stop.accessible_to(request.bobtail)
                && stop.actions.iter().any(|a| a == "sleep")
        })
        .min_by(|a, b| a.at_mi.total_cmp(&b.at_mi))?;
    let ceilings = curve_ceilings(request.route);
    Some(
        route_drive_hours_between(
            request.route,
            request.position_mi,
            stop.at_mi,
            request.world,
            &ceilings,
        ) * 60.0
            + request.local_drive_min.max(0.0)
            + STOP_ACCESS_MIN,
    )
}

/// Last compatible stop whose estimated arrival leaves a five-minute margin.
pub fn plan_hos_stop(
    request: &StopPlanningRoute<'_>,
    clock: &HosClock,
    mode: &str,
) -> Option<HosStopAdvice> {
    plan_hos_stop_ahead(request, clock, mode, true)
}

/// [`plan_hos_stop`] against the limit that comes first on the road ahead
/// ([`HosClock::next_limit_ahead`]): under Canadian rules on a road that
/// enters the United States, a US limit nearer than the Canadian ones plans
/// the stop.
pub fn plan_hos_stop_ahead(
    request: &StopPlanningRoute<'_>,
    clock: &HosClock,
    mode: &str,
    road_ahead_stays_in_canada: bool,
) -> Option<HosStopAdvice> {
    let limit = clock.next_limit_ahead(mode, road_ahead_stays_in_canada)?;
    let (_, duty_limit, _) = limits(mode)?;
    let window_needs_sleep = enforces_shift_window(mode)
        && duty_limit - clock.duty_min <= limit.remaining_min + BREAK_MIN + STOP_MARGIN_MIN;
    let cycle_needs_sleep = clock
        .cycle_remaining_min(mode)
        .is_some_and(|left| left <= limit.remaining_min + BREAK_MIN + STOP_MARGIN_MIN);
    let needs_sleep = limit.kind != "break" || window_needs_sleep || cycle_needs_sleep;
    let action = if needs_sleep { "sleep" } else { "break" };
    let purpose =
        stop_purpose_for_limit(limit.kind, action, mode, clock, road_ahead_stays_in_canada);
    Some(plan_hos_stop_for_limit(request, limit, action, purpose))
}

/// Sleep/cycle-specific stop advice ignoring 30-minute break limits, used when
/// the driver explicitly plans a sleep stop (`StopPlanPurpose::Sleep`).
pub fn plan_hos_sleep_stop_ahead(
    request: &StopPlanningRoute<'_>,
    clock: &HosClock,
    mode: &str,
    road_ahead_stays_in_canada: bool,
) -> Option<HosStopAdvice> {
    let limit = clock.next_sleep_limit_ahead(mode, road_ahead_stays_in_canada)?;
    let purpose =
        stop_purpose_for_limit(limit.kind, "sleep", mode, clock, road_ahead_stays_in_canada);
    Some(plan_hos_stop_for_limit(request, limit, "sleep", purpose))
}

fn stop_purpose_for_limit(
    limit_kind: &str,
    action: &str,
    mode: &str,
    clock: &HosClock,
    road_ahead_stays_in_canada: bool,
) -> HosStopPurpose {
    if mode == "realistic" && limit_kind == "cycle" {
        let hours = if clock.rules.is_canadian() && road_ahead_stays_in_canada {
            36
        } else {
            34
        };
        HosStopPurpose::CycleRestart { hours }
    } else if action == "break" {
        HosStopPurpose::Break
    } else {
        HosStopPurpose::Sleep
    }
}

/// Apply the planned stop's rest effect to a copy of `clock`, confirming that
/// a [`HosStopPurpose::CycleRestart`] resets weekly cycle hours cleanly.
pub fn simulate_clock_after_stop(clock: &HosClock, purpose: HosStopPurpose) -> HosClock {
    let mut after = clock.clone();
    match purpose {
        HosStopPurpose::Break => after.on_duty(BREAK_MIN),
        HosStopPurpose::Sleep => after.sleep(),
        HosStopPurpose::CycleRestart { hours } => after.sleeper(f64::from(hours) * 60.0),
    }
    after
}

fn plan_hos_stop_for_limit(
    request: &StopPlanningRoute<'_>,
    limit: HosLimit,
    action: &'static str,
    purpose: HosStopPurpose,
) -> HosStopAdvice {
    let ceilings = curve_ceilings(request.route);
    let destination_travel_min = route_drive_hours_between(
        request.route,
        request.position_mi,
        request.route.miles(),
        request.world,
        &ceilings,
    ) * 60.0
        + request.local_drive_min.max(0.0)
        + STOP_ACCESS_MIN;
    let destination_reachable = destination_travel_min + STOP_MARGIN_MIN <= limit.remaining_min;
    let mut plan = HosStopAdvice {
        action,
        purpose,
        limit_kind: limit.kind,
        remaining_min: limit.remaining_min,
        stop: None,
        ahead_mi: 0.0,
        travel_min: 0.0,
        destination_reachable,
        destination_travel_min,
        suggested: None,
    };
    if destination_reachable {
        return plan;
    }
    let mut comfortable = Vec::new();
    for stop in request.stops {
        if stop.at_mi < request.position_mi
            || stop.at_mi > request.route.miles()
            || stop.parking == "none"
            || !stop.accessible_to(request.bobtail)
            || !stop
                .actions
                .iter()
                .any(|a| a == action || (action == "break" && a == "sleep"))
        {
            continue;
        }
        let minutes = route_drive_hours_between(
            request.route,
            request.position_mi,
            stop.at_mi,
            request.world,
            &ceilings,
        ) * 60.0
            + request.local_drive_min.max(0.0)
            + STOP_ACCESS_MIN;
        if minutes + STOP_MARGIN_MIN <= limit.remaining_min {
            if minutes + COMFORT_BUFFER_MIN <= limit.remaining_min {
                comfortable.push(HosStopOption {
                    stop: stop.clone(),
                    ahead_mi: stop.at_mi - request.position_mi,
                    travel_min: minutes,
                });
            }
            if plan
                .stop
                .as_ref()
                .is_none_or(|previous| stop.at_mi > previous.at_mi)
            {
                plan.stop = Some(stop.clone());
                plan.ahead_mi = stop.at_mi - request.position_mi;
                plan.travel_min = minutes;
            }
        }
    }
    if let Some(last) = &plan.stop {
        let earlier = comfortable
            .into_iter()
            .filter(|option| option.stop.at_mi < last.at_mi)
            .max_by(|a, b| a.stop.at_mi.total_cmp(&b.stop.at_mi));
        let last_buffer = plan.remaining_min - plan.travel_min;
        plan.suggested = if earlier
            .as_ref()
            .is_some_and(|option| plan.remaining_min - option.travel_min <= COMFORT_BUFFER_MAX_MIN)
            || last_buffer < COMFORT_BUFFER_MIN
        {
            earlier
        } else if last_buffer >= COMFORT_BUFFER_MIN {
            Some(HosStopOption {
                stop: last.clone(),
                ahead_mi: plan.ahead_mi,
                travel_min: plan.travel_min,
            })
        } else {
            None
        };
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::world_models::{Leg, Stop};
    use crate::sim::trip::Trip;

    fn route() -> Route {
        Route::from_legs(
            vec!["A".into(), "B".into()],
            vec![Leg::new("A", "B", 100.0, "I-80", "flat", vec![])],
        )
    }

    fn long_route() -> Route {
        Route::from_legs(
            vec!["A".into(), "B".into()],
            vec![Leg::new("A", "B", 300.0, "I-80", "flat", vec![])],
        )
    }

    fn just_reaches(route: &Route, mile: f64) -> f64 {
        route_drive_hours_between(route, 0.0, mile, None, &curve_ceilings(route)) * 60.0
            + STOP_ACCESS_MIN
            + STOP_MARGIN_MIN
            + 0.1
    }

    fn rest(at_mi: f64, action: &str) -> RoadStop {
        let mut stop = RoadStop::new("Rest", at_mi, "travel_center");
        stop.actions = vec![action.into()];
        stop
    }

    #[test]
    fn nearest_sleep_stop_is_the_first_one_ahead_with_parking() {
        let route = long_route();
        let mut no_parking = rest(20.0, "sleep");
        no_parking.parking = "none".into();
        let stops = vec![
            rest(5.0, "sleep"),
            no_parking,
            rest(30.0, "break"),
            rest(60.0, "sleep"),
            rest(40.0, "sleep"),
        ];
        let request = StopPlanningRoute {
            route: &route,
            stops: &stops,
            position_mi: 10.0,
            bobtail: false,
            local_drive_min: 0.0,
            world: None,
        };
        let want = route_drive_hours_between(&route, 10.0, 40.0, None, &curve_ceilings(&route))
            * 60.0
            + STOP_ACCESS_MIN;
        assert_eq!(nearest_sleep_stop_travel_min(&request), Some(want));
        let none = StopPlanningRoute {
            stops: &[],
            ..request
        };
        assert_eq!(nearest_sleep_stop_travel_min(&none), None);
    }

    #[test]
    fn access_margin_and_local_departure_can_make_stop_unreachable() {
        let route = route();
        let stops = vec![rest(11.0, "sleep")];
        let clock = HosClock {
            duty_min: 820.0,
            ..Default::default()
        };
        let mut request = StopPlanningRoute {
            route: &route,
            stops: &stops,
            position_mi: 10.0,
            bobtail: false,
            local_drive_min: 0.0,
            world: None,
        };
        assert!(plan_hos_stop(&request, &clock, "realistic")
            .unwrap()
            .stop
            .is_some());
        request.local_drive_min = 15.0;
        assert!(plan_hos_stop(&request, &clock, "realistic")
            .unwrap()
            .stop
            .is_none());
    }

    #[test]
    fn reachable_destination_does_not_recommend_an_unneeded_stop() {
        let route = route();
        let stops = vec![rest(95.0, "sleep")];
        let clock = HosClock {
            duty_min: 700.0,
            ..Default::default()
        };
        let request = StopPlanningRoute {
            route: &route,
            stops: &stops,
            position_mi: 90.0,
            bobtail: false,
            local_drive_min: 0.0,
            world: None,
        };
        let plan = plan_hos_stop(&request, &clock, "realistic").unwrap();
        assert!(plan.destination_reachable);
        assert!(plan.stop.is_none());
        assert!(plan
            .summary("5 miles", "5 miles")
            .contains("No rest stop needed first"));
    }

    #[test]
    fn late_duty_window_requires_sleep_before_break_deadline() {
        let route = route();
        let stops = vec![rest(11.0, "sleep"), rest(12.0, "break"), rest(13.0, "food")];
        let clock = HosClock {
            duty_min: 800.0,
            since_break_min: 460.0,
            ..Default::default()
        };
        let request = StopPlanningRoute {
            route: &route,
            stops: &stops,
            position_mi: 10.0,
            bobtail: false,
            local_drive_min: 0.0,
            world: None,
        };
        let plan = plan_hos_stop(&request, &clock, "realistic").unwrap();
        assert_eq!(plan.action, "sleep");
        assert_eq!(plan.stop.unwrap().at_mi, 11.0);
        assert!(plan_hos_stop(&request, &clock, "off").is_none());
        let restored = HosClock::from_dict(&clock.to_dict());
        assert_eq!(
            plan_hos_stop(&request, &clock, "realistic"),
            plan_hos_stop(&request, &restored, "realistic")
        );
    }

    #[test]
    fn route_stops_respect_reverse_direction_and_vehicle_access() {
        // Confirmed parking: a nameless travel center with only assumed
        // parking is screened to bobtail-only at load, which is not what
        // this case is about.
        let stop = Stop {
            name: "Reverse stop".into(),
            at_mi: 20.0,
            actions: vec!["sleep".into()],
            directions: vec!["reverse".into()],
            parking: "confirmed".into(),
            ..Default::default()
        };
        let route = Route::from_legs(
            vec!["B".into(), "A".into()],
            vec![Leg::new("A", "B", 100.0, "I-80", "flat", vec![stop])],
        );
        let stops = Trip::route_stops(&route, false);
        assert_eq!(stops.len(), 1);
        assert_eq!(stops[0].at_mi, 80.0);
    }

    #[test]
    fn sleep_hint_picks_a_comfortable_earlier_stop_and_keeps_the_legal_fallback() {
        let route = route();
        let stops = vec![rest(5.0, "sleep"), rest(10.0, "sleep"), rest(40.0, "sleep")];
        let remaining = just_reaches(&route, 40.0);
        let clock = HosClock {
            duty_min: 840.0 - remaining,
            ..Default::default()
        };
        let request = StopPlanningRoute {
            route: &route,
            stops: &stops,
            position_mi: 0.0,
            bobtail: false,
            local_drive_min: 0.0,
            world: None,
        };
        let advice = plan_hos_stop(&request, &clock, "realistic").unwrap();
        assert_eq!(advice.action, "sleep");
        assert_eq!(advice.stop.as_ref().unwrap().at_mi, 40.0);
        let suggested = advice.suggested.as_ref().unwrap();
        assert_eq!(suggested.stop.at_mi, 10.0);
        assert!(remaining - suggested.travel_min >= COMFORT_BUFFER_MIN);
        assert!(remaining - suggested.travel_min <= COMFORT_BUFFER_MAX_MIN);
        let hint = advice.planning_hint("10 miles", "40 miles").unwrap();
        assert!(hint.starts_with("Sleep stop:"), "{hint}");
        assert!(hint.contains("10 miles"), "{hint}");
        assert!(hint.contains("Last legal stop:"), "{hint}");
        assert!(hint.contains("40 miles"), "{hint}");
        let summary = advice.summary("10 miles", "40 miles");
        assert!(summary.starts_with("sleep stop "), "{summary}");
        assert!(summary.contains("Last legal: "), "{summary}");
    }

    #[test]
    fn distant_early_stop_is_not_suggested_when_last_stop_has_buffer() {
        let route = long_route();
        let stops = vec![rest(5.0, "sleep"), rest(80.0, "sleep")];
        let remaining = just_reaches(&route, 80.0) + 35.0;
        let clock = HosClock {
            duty_min: 840.0 - remaining,
            ..Default::default()
        };
        let request = StopPlanningRoute {
            route: &route,
            stops: &stops,
            position_mi: 0.0,
            bobtail: false,
            local_drive_min: 0.0,
            world: None,
        };
        let advice = plan_hos_stop(&request, &clock, "realistic").unwrap();
        assert_eq!(advice.stop.as_ref().unwrap().at_mi, 80.0);
        assert_eq!(advice.suggested.as_ref().unwrap().stop.at_mi, 80.0);
        let hint = advice.planning_hint("80 miles", "80 miles").unwrap();
        assert!(hint.contains("Also the last legal stop."), "{hint}");
    }

    #[test]
    fn distant_early_stop_is_still_suggested_when_last_fallback_is_tight() {
        let route = long_route();
        let stops = vec![rest(5.0, "sleep"), rest(150.0, "sleep")];
        let remaining = just_reaches(&route, 150.0);
        let clock = HosClock {
            duty_min: 840.0 - remaining,
            ..Default::default()
        };
        let request = StopPlanningRoute {
            route: &route,
            stops: &stops,
            position_mi: 0.0,
            bobtail: false,
            local_drive_min: 0.0,
            world: None,
        };
        let advice = plan_hos_stop(&request, &clock, "realistic").unwrap();
        assert_eq!(advice.suggested.as_ref().unwrap().stop.at_mi, 5.0);
        assert_eq!(advice.stop.as_ref().unwrap().at_mi, 150.0);
        assert!(remaining - advice.suggested.as_ref().unwrap().travel_min > COMFORT_BUFFER_MAX_MIN);
    }

    #[test]
    fn break_hint_uses_compatible_accessible_stops_and_retains_sleep_stop_as_fallback() {
        let route = route();
        let mut blocked = rest(30.0, "break");
        blocked.vehicle_access = "bobtail_only".into();
        let mut no_parking = rest(35.0, "break");
        no_parking.parking = "none".into();
        let stops = vec![
            rest(10.0, "break"),
            rest(20.0, "fuel"),
            blocked,
            no_parking,
            rest(40.0, "sleep"),
        ];
        let remaining = just_reaches(&route, 40.0);
        let clock = HosClock {
            since_break_min: 480.0 - remaining,
            ..Default::default()
        };
        let request = StopPlanningRoute {
            route: &route,
            stops: &stops,
            position_mi: 0.0,
            bobtail: false,
            local_drive_min: 0.0,
            world: None,
        };
        let advice = plan_hos_stop(&request, &clock, "realistic").unwrap();
        assert_eq!(advice.action, "break");
        assert_eq!(advice.suggested.as_ref().unwrap().stop.at_mi, 10.0);
        assert_eq!(advice.stop.as_ref().unwrap().at_mi, 40.0);
        let hint = advice.planning_hint("10 miles", "40 miles").unwrap();
        assert!(hint.starts_with("Break stop:"), "{hint}");
        assert!(hint.contains("Last legal stop:"), "{hint}");
    }

    #[test]
    fn tight_only_stop_is_named_as_fallback_without_a_comfort_claim() {
        let route = route();
        let stops = vec![rest(40.0, "sleep")];
        let remaining = just_reaches(&route, 40.0);
        let clock = HosClock {
            duty_min: 840.0 - remaining,
            ..Default::default()
        };
        let request = StopPlanningRoute {
            route: &route,
            stops: &stops,
            position_mi: 0.0,
            bobtail: false,
            local_drive_min: 0.0,
            world: None,
        };
        let advice = plan_hos_stop(&request, &clock, "realistic").unwrap();
        assert!(advice.suggested.is_none());
        let hint = advice.planning_hint("40 miles", "40 miles").unwrap();
        assert!(
            hint.contains("No sleep stop with 30 minutes to spare"),
            "{hint}"
        );
        assert!(hint.contains("Last legal stop:"), "{hint}");
    }

    #[test]
    fn realistic_cycle_limit_recommends_sleep_stop_even_when_break_is_earlier() {
        let route = long_route();
        let stops = vec![
            rest(35.0, "break"),
            rest(60.0, "sleep"),
            rest(100.0, "sleep"),
        ];
        let cycle_left = just_reaches(&route, 100.0);
        let mut clock = HosClock {
            since_break_min: 480.0 - just_reaches(&route, 40.0),
            ..Default::default()
        };
        clock.cycle_entries.push(crate::sim::hos::CycleEntry {
            end_min: clock.cycle_clock_min,
            on_duty_min: 70.0 * 60.0 - cycle_left,
        });
        let request = StopPlanningRoute {
            route: &route,
            stops: &stops,
            position_mi: 0.0,
            bobtail: false,
            local_drive_min: 0.0,
            world: None,
        };
        let sleep_advice = plan_hos_sleep_stop_ahead(&request, &clock, "realistic", true).unwrap();
        assert_eq!(sleep_advice.limit_kind, "cycle");
        assert_eq!(sleep_advice.action, "sleep");
        assert_eq!(
            sleep_advice.purpose,
            HosStopPurpose::CycleRestart { hours: 34 }
        );
        assert!(!sleep_advice.destination_reachable);
        assert_eq!(sleep_advice.suggested.as_ref().unwrap().stop.at_mi, 60.0);
        assert_eq!(sleep_advice.stop.as_ref().unwrap().at_mi, 100.0);
        let after = simulate_clock_after_stop(&clock, sleep_advice.purpose);
        assert_eq!(after.cycle_remaining_min("realistic"), Some(70.0 * 60.0));
    }

    #[test]
    fn relaxed_mode_ignores_cycle_and_duty_window_in_stop_planning() {
        let route = route(); // 100 miles (~93 min travel)
        let stops = vec![rest(30.0, "break"), rest(40.0, "sleep")];
        let mut clock = HosClock {
            duty_min: 830.0, // only 10 min in 14h window, ignored under relaxed
            since_break_min: 480.0 - just_reaches(&route, 40.0),
            ..Default::default()
        };
        clock.cycle_entries.push(crate::sim::hos::CycleEntry {
            end_min: clock.cycle_clock_min,
            on_duty_min: 70.0 * 60.0, // cycle spent, ignored under relaxed
        });
        let request = StopPlanningRoute {
            route: &route,
            stops: &stops,
            position_mi: 0.0,
            bobtail: false,
            local_drive_min: 0.0,
            world: None,
        };
        let advice = plan_hos_stop(&request, &clock, "relaxed").unwrap();
        assert_eq!(advice.action, "break");
        assert_eq!(advice.purpose, HosStopPurpose::Break);
        assert_eq!(advice.limit_kind, "break");
        // Under relaxed mode, sleep planning sees full 11h driving left so destination is reachable.
        let sleep_advice = plan_hos_sleep_stop_ahead(&request, &clock, "relaxed", true).unwrap();
        assert_eq!(sleep_advice.limit_kind, "drive");
        assert_eq!(sleep_advice.purpose, HosStopPurpose::Sleep);
        assert!(sleep_advice.destination_reachable);
    }
}
