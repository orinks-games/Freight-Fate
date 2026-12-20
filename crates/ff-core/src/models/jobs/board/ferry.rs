//! The board's side of loads that ride a ferry (`jobs::ferry_lane` has the
//! rule): which destinations a carrier is offered by ferry, and the load
//! itself, booked on its sailing.

use std::collections::HashMap;
use std::sync::Arc;

use once_cell::sync::Lazy;
use parking_lot::Mutex;

use super::{Candidate, JobBoard};
use crate::data::ferries::{ferries, FerryData};
use crate::data::seasonal_weight::{seasonal_gvw_cap_kg, strictest_on_route};
use crate::data::world::World;
use crate::data::world_models::{Location, Route};
use crate::models::business_constants::DIRECT_FREIGHT_PAY_MULT;
use crate::models::jobs::cross_border;
use crate::models::jobs::ferry_lane;
use crate::models::jobs::ferry_lane::{
    book, cargo_rides_ferry, cargo_type_rides_ferry, ferry_option, lane_mode, route_carries_loads,
    FerryLane, FerryLoad, LaneMode, LaneOption,
};
use crate::models::jobs::{
    cargo_type, dispatch_deadline_hours, minimum_pay_for_level, required_hours, CargoType, Job,
    LoadUrgency, SeasonalWeightLimit, DEADLINE_DISPATCH_SLACK_RANGE, HOOKUP_FEE,
    MIN_JOB_DISTANCE_MI,
};
use crate::models::market::Market;
use crate::pyfmt::round_py_n;
use crate::sim::ferry::{fare_for, FerryClock, FerryPassage};
use crate::sim::vehicle::{
    combination_tare_kg, TrailerSet, TruckSpecs, TruckState, KG_PER_TON, TRAILER_TARE_KG,
};

/// Pounds to kilograms.
const KG_PER_LB: f64 = 0.453_592_37;

type FerryCache = HashMap<usize, HashMap<String, Arc<HashMap<String, FerryLane>>>>;
static FERRY_CACHE: Lazy<Mutex<FerryCache>> = Lazy::new(|| Mutex::new(HashMap::new()));

/// Whether no road reaches a city (`FerryData::ferry_only`).
pub(crate) fn ferry_only(world: &World, key: &str) -> bool {
    ferries().is_some_and(|data| data.ferry_only(world, key))
}

impl<'w> JobBoard<'w> {
    /// The career clock a ferry load books on: the board's own when the game
    /// set one, else the calendar hours as the career's (probes and tests).
    pub fn with_ferry_clock(mut self, now_h: f64, clock: FerryClock) -> Self {
        self.ferry_clock = Some((now_h, clock));
        self
    }

    /// A board with no ferry lanes, as boards were before loads rode one.
    /// The before-and-after measurements use it. Not for play.
    #[doc(hidden)]
    pub fn without_ferries(mut self) -> Self {
        self.ferries_off = true;
        self
    }

    fn ferry_now(&self) -> (f64, FerryClock) {
        self.ferry_clock
            .unwrap_or((self.calendar_hours.unwrap_or(0.0), FerryClock::CAREER))
    }

    /// The best way with one crossing from `origin` to every city it
    /// reaches, from the shared cache: for each destination, the
    /// lane with the fewest driven miles, the shortest crossing breaking a
    /// tie. A lane is offered only where it drives fewer miles than the road
    /// between the two, or no road joins them.
    pub(crate) fn ferry_lanes(&self, origin: &str) -> Arc<HashMap<String, FerryLane>> {
        let world_id = self.world as *const World as usize;
        if let Some(cached) = FERRY_CACHE
            .lock()
            .get(&world_id)
            .and_then(|per| per.get(origin))
        {
            return Arc::clone(cached);
        }
        let computed = Arc::new(
            ferries().map_or_else(HashMap::new, |data| self.compute_ferry_lanes(data, origin)),
        );
        FERRY_CACHE
            .lock()
            .entry(world_id)
            .or_default()
            .insert(origin.to_string(), Arc::clone(&computed));
        computed
    }

    fn compute_ferry_lanes(&self, data: &FerryData, origin: &str) -> HashMap<String, FerryLane> {
        let mut best: HashMap<String, (FerryLane, u32)> = HashMap::new();
        let country = |key: &str| -> Option<&'static str> {
            match self.world.cities.get(key).map(|c| c.country.as_str()) {
                Some("US") => Some("US"),
                Some("CA") => Some("CA"),
                _ => None,
            }
        };
        let Some(origin_country) = country(origin) else {
            return HashMap::new();
        };
        let loaded = data.loaded_length_ft();
        let origin_set = self.candidate_set(origin);
        let road_mi = |destination: &str| {
            origin_set
                .all
                .iter()
                .find(|c| c.0 == destination)
                .map(|c| c.1)
        };
        for route in data.routes.iter().filter(|r| route_carries_loads(data, r)) {
            let (Some(depart), Some(arrive)) = (data.port(&route.from), data.port(&route.to))
            else {
                continue;
            };
            let Some(crossing) = FerryData::shortest_crossing_minutes(route, loaded) else {
                continue;
            };
            if arrive.city == origin {
                continue;
            }
            let border_loads = data.operator_of(route).border_loads;
            // A port in the other country takes the lane out of the
            // origin's country, whatever the roads do.
            let port_leaves = country(&depart.city) != Some(origin_country)
                || country(&arrive.city) != Some(origin_country);
            let (to_port_mi, through_to) = if depart.city == origin {
                (0.0, false)
            } else {
                match origin_set.all.iter().find(|c| c.0 == depart.city) {
                    Some(c) => (c.1, origin_set.through.contains(&depart.city)),
                    None => continue,
                }
            };
            let arrive_set = self.candidate_set(&arrive.city);
            let far_side = std::iter::once((arrive.city.clone(), 0.0, false)).chain(
                arrive_set
                    .all
                    .iter()
                    .map(|c| (c.0.clone(), c.1, arrive_set.through.contains(&c.0))),
            );
            for (destination, from_port_mi, through_from) in far_side {
                if destination == origin || destination == depart.city {
                    continue;
                }
                let Some(destination_country) = country(&destination) else {
                    continue;
                };
                // Without border loads both ends and both ports are in one
                // country: the Alaska Marine Highway joins US towns only.
                if !border_loads && (destination_country != origin_country || port_leaves) {
                    continue;
                }
                let lane = FerryLane {
                    from: route.from.clone(),
                    to: route.to.clone(),
                    depart_city: depart.city.clone(),
                    arrive_city: arrive.city.clone(),
                    to_port_mi,
                    from_port_mi,
                    origin_country,
                    destination_country,
                    through: through_to || through_from || port_leaves,
                };
                // The ferry is the way the freight goes only where it saves
                // road: a lane that drives past the destination to sail back
                // is never built (`lane_mode` asks the same).
                if !ferry_lane::ferry_saves_road(road_mi(&destination), lane.driven_mi()) {
                    continue;
                }
                let key = (lane.driven_mi(), crossing);
                match best.get(&destination) {
                    Some((existing, existing_crossing))
                        if (existing.driven_mi(), *existing_crossing) <= key => {}
                    _ => {
                        best.insert(destination, (lane, crossing));
                    }
                }
            }
        }
        best.into_iter().map(|(k, (lane, _))| (k, lane)).collect()
    }

    /// The ferry lane dispatch sends this load on, or `None` when it goes by
    /// road or not at all (`ferry_lane::lane_mode`).
    pub(crate) fn ferry_lane_for(
        &self,
        level: i64,
        carrier_key: &str,
        origin: &str,
        destination: &str,
        held: &[&str],
    ) -> Option<FerryLane> {
        let lanes = self.ferry_lanes(origin);
        let lane = lanes.get(destination)?;
        let freight_mi = lane.freight_mi(self.world);
        let home = self.run_out_has_load_home(level, carrier_key, origin, destination, held);
        let road = self
            .candidate_set(origin)
            .all
            .iter()
            .find(|c| c.0 == destination)
            .map(|c| LaneOption {
                permitted: home
                    && self.carrier_may_haul(carrier_key, origin, destination)
                    && self.meets_run_minimum(carrier_key, origin, destination, c.1),
                miles: c.1,
            });
        let ferry = Some(ferry_option(
            home && lane.permitted(self.authority_for(carrier_key))
                && self.meets_run_minimum(carrier_key, origin, destination, freight_mi),
            lane.driven_mi(),
            freight_mi,
            self.lane_band_max_mi(carrier_key, origin, destination),
        ));
        let cap = self.lane_cap_mi(level, carrier_key, origin, destination);
        (lane_mode(road, ferry, cap) == LaneMode::Ferry).then(|| lane.clone())
    }

    /// Every destination this board offers by ferry, by destination. The
    /// candidate the spread weighs carries the miles the freight travels
    /// (`FerryLane::freight_mi`); the load is paid on its driven miles.
    pub(crate) fn ferry_offers(
        &self,
        city: &str,
        level: i64,
        carrier_key: &str,
        held: &[&str],
    ) -> HashMap<String, (FerryLane, Candidate)> {
        let mut out = HashMap::new();
        if self.ferries_off {
            return out;
        }
        for destination in self.ferry_lanes(city).keys() {
            if !self.city_has_freight_receiver(destination) {
                continue;
            }
            let Some(lane) = self.ferry_lane_for(level, carrier_key, city, destination, held)
            else {
                continue;
            };
            let freight_mi = lane.freight_mi(self.world);
            if freight_mi < MIN_JOB_DISTANCE_MI {
                continue;
            }
            let candidate = (destination.clone(), freight_mi, 0);
            out.insert(destination.clone(), (lane, candidate));
        }
        out
    }

    /// The sea test a ferry load's freight meets: freight to or from a town
    /// no road reaches is the road freight list on every lane, in state or
    /// out, as freight between Alaska and the lower 48 is; the barge carries
    /// the rest.
    pub(crate) fn ferry_sea(&self, origin: &str, destination: &str) -> cross_border::LaneSea {
        if ferry_only(self.world, origin) || ferry_only(self.world, destination) {
            cross_border::LaneSea::Sails
        } else {
            self.lane_sea(origin, destination)
        }
    }

    /// Whether this cargo may ride the ferry lane for this carrier, before
    /// its material is drawn.
    pub(crate) fn cargo_fits_ferry(
        &self,
        carrier_key: &str,
        origin: &str,
        destination: &str,
        lane: &FerryLane,
        cargo: &CargoType,
    ) -> bool {
        let Some(freight) =
            ferries().and_then(|data| Some(data.route_freight(data.route(&lane.from, &lane.to)?)))
        else {
            return false;
        };
        lane.lane_kind(self.authority_for(carrier_key))
            .is_some_and(|kind| {
                cargo_type_rides_ferry(kind, self.ferry_sea(origin, destination), cargo, freight)
            })
    }

    /// A load on a ferry lane: priced on its driven miles with the fare in
    /// its pay, its weight clamped to the ramps, booked on the first sailing
    /// the loaded truck can make, and due at that sailing's docking time
    /// plus the road after it. `None` when the freight may not ride.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn make_ferry_job(
        &mut self,
        lane: &FerryLane,
        cargo: &'static CargoType,
        origin: &str,
        origin_location: &str,
        destination: &str,
        market: Option<&Market>,
        level: i64,
        origin_facility: &Location,
        destination_facility: &Location,
        carrier_key: &str,
        direct_freight: bool,
    ) -> Option<Job> {
        let data = ferries()?;
        let route = data.route(&lane.from, &lane.to)?;
        let material = super::super::hazmat::commodity_for(
            cargo.key,
            &format!(
                "{origin}|{destination}|{}|{}",
                origin_facility.id, destination_facility.id
            ),
        );
        let kind = lane.lane_kind(self.authority_for(carrier_key))?;
        if !lane.permitted(self.authority_for(carrier_key))
            || !cargo_rides_ferry(
                kind,
                self.ferry_sea(origin, destination),
                cargo,
                material.is_some(),
                data.route_freight(route),
            )
        {
            return None;
        }
        let part = |from: &str, to: &str, miles: f64| -> Option<Option<Route>> {
            if miles <= 0.0 {
                return Some(None);
            }
            self.world
                .supported_route(from, to, None)
                .ok()
                .flatten()
                .map(Some)
        };
        let to_port = part(origin, &lane.depart_city, lane.to_port_mi)?;
        let from_port = part(&lane.arrive_city, destination, lane.from_port_mi)?;
        let mut set = TrailerSet::for_cargo_on_route(
            cargo.key,
            self.world,
            to_port.as_ref().or(from_port.as_ref()),
        )?;
        if set.units != 1 {
            return None;
        }
        set.legal_gvw_kg = set.legal_gvw_kg.min(data.max_gross_lb(route) * KG_PER_LB);
        let restriction = self.calendar_hours.and_then(|hours| {
            [to_port.as_ref(), from_port.as_ref()]
                .into_iter()
                .flatten()
                .filter_map(|r| strictest_on_route(r, hours))
                .min_by_key(|r| r.percent)
        });
        let seasonal_weight_limit = restriction.map(|restriction| {
            let mut truck = TruckState::new(TruckSpecs::default());
            truck.trailer_set = set;
            set.legal_gvw_kg = set
                .legal_gvw_kg
                .min(seasonal_gvw_cap_kg(&truck, restriction.percent));
            SeasonalWeightLimit {
                highway: restriction.highway.to_string(),
                percent: restriction.percent,
            }
        });
        let tare = combination_tare_kg(&TruckSpecs::default()) - TRAILER_TARE_KG + set.tare_kg;
        let max_tons = ((set.legal_gvw_kg - tare) / KG_PER_TON).max(0.0);
        let hi = cargo.weight_tons.1.min(max_tons);
        let lo = cargo.weight_tons.0.min(hi);
        let weight = self.rng.uniform(lo, hi);
        let rate = cargo.rate_per_mile * self.rng.uniform(0.9, 1.15);
        let miles = lane.driven_mi();
        let mult = market.map(|m| m.multiplier(cargo.key)).unwrap_or(1.0);
        let base_pay = HOOKUP_FEE + miles * rate * (1.0 + weight / 120.0);
        let direct_mult = if direct_freight {
            DIRECT_FREIGHT_PAY_MULT
        } else {
            1.0
        };
        let seed = crate::models::co_driver::load_seed(origin, destination, cargo.key, weight);
        let urgency = if self.standard_only {
            LoadUrgency::Standard
        } else {
            LoadUrgency::drawn(&seed)
        };
        let fare = fare_for(route, data.loaded_length_ft())?;
        let lane_rate = self.lane_rate_for(origin, destination, market);
        let pay = round_py_n(
            base_pay.max(minimum_pay_for_level(miles, level))
                * mult
                * lane_rate
                * direct_mult
                * urgency.pay_mult()
                + fare,
            2,
        );
        let slack_draw = self.rng.uniform(
            DEADLINE_DISPATCH_SLACK_RANGE.0,
            DEADLINE_DISPATCH_SLACK_RANGE.1,
        );
        let slack = urgency.slack(slack_draw, DEADLINE_DISPATCH_SLACK_RANGE);
        let carrier_slack = self.dispatch_profile(carrier_key).deadline_slack;
        // The road after the far port starts on a rested clock: the
        // crossing is days off duty.
        let after_road_h = dispatch_deadline_hours(
            lane.from_port_mi,
            slack,
            from_port.as_ref(),
            Some(self.world),
            None,
        ) * carrier_slack;
        let to_port_h = required_hours(
            lane.to_port_mi,
            to_port.as_ref(),
            Some(self.world),
            self.hos.as_ref(),
        );
        let mut load = FerryLoad {
            from: lane.from.clone(),
            to: lane.to.clone(),
            depart_city: lane.depart_city.clone(),
            arrive_city: lane.arrive_city.clone(),
            to_port_mi: round_py_n(lane.to_port_mi, 1),
            from_port_mi: round_py_n(lane.from_port_mi, 1),
            fare_usd: fare,
            after_road_h,
            to_port_h,
            passage: FerryPassage::None,
            final_stop: None,
            empty: false,
            to_port_cities: Vec::new(),
        };
        let (now_h, clock) = self.ferry_now();
        let (sailing, deadline) = book(self.world, data, &load, now_h, to_port_h, clock)?;
        load.passage = FerryPassage::Booked(sailing);
        let mut job = Job::new(
            cargo,
            weight,
            origin,
            origin_location,
            destination,
            round_py_n(miles, 1),
            pay,
            round_py_n(deadline, 1),
        );
        job.market_mult = mult;
        job.lane_rate_mult = lane_rate;
        job.origin_type = origin_facility.facility_type.clone();
        job.destination_location = destination_facility.name.clone();
        job.destination_type = destination_facility.facility_type.clone();
        job.origin_facility_id = origin_facility.id.clone();
        job.destination_facility_id = destination_facility.id.clone();
        job.origin_locality = origin_facility.locality.clone();
        job.destination_locality = destination_facility.locality.clone();
        job.urgency = urgency;
        job.origin_spoken = self.world.spoken_city(origin, Some(true));
        job.destination_spoken = self.world.spoken_city(destination, Some(true));
        job.seasonal_weight_limit = seasonal_weight_limit;
        job.hazmat = None;
        job.ferry = Some(load);
        Some(job)
    }

    /// A ferry load to one destination, for the playtest lever, when no road
    /// reaches it for this carrier.
    pub(crate) fn offer_by_ferry<S: AsRef<str>>(
        &mut self,
        city: &str,
        destination: &str,
        endorsements: &[S],
        level: i64,
        carrier_key: &str,
        market: Option<&Market>,
    ) -> Option<Job> {
        let lane = self.ferry_lanes(city).get(destination)?.clone();
        if self.ferries_off || !lane.permitted(self.authority_for(carrier_key)) {
            return None;
        }
        let city_obj = self.world.city(city).ok()?;
        let held: Vec<&str> = endorsements.iter().map(AsRef::as_ref).collect();
        for _ in 0..60 {
            let location = self.choose_origin_location(city_obj, level, carrier_key, &held)?;
            let cargo_key =
                self.choose_cargo_for_location(city_obj, location, level, carrier_key, &held)?;
            let cargo = cargo_type(cargo_key)?;
            if !cargo.missing_credentials(endorsements).is_empty()
                || !self.cargo_fits_ferry(carrier_key, city, destination, &lane, cargo)
            {
                continue;
            }
            let Some(dest_location) = self.destination_location(destination, cargo, level) else {
                continue;
            };
            let dest_location = dest_location.clone();
            let origin_name = location.name.clone();
            let location = location.clone();
            if let Some(job) = self.make_ferry_job(
                &lane,
                cargo,
                city,
                &origin_name,
                destination,
                market,
                level,
                &location,
                &dest_location,
                carrier_key,
                false,
            ) {
                return Some(job);
            }
        }
        None
    }
}

#[cfg(test)]
#[path = "ferry_tests.rs"]
mod tests;
