//! `JobBoard`: seeded job generation at a city (the board half of `jobs.py`).

use std::collections::HashMap;

use indexmap::IndexMap;
use once_cell::sync::Lazy;
use parking_lot::Mutex;

use crate::data::lcv_turnpikes::{cargo_requires_lcv_turnpike, filter_lcv_turnpike_routes};
use crate::data::national_network::{cargo_requires_national_network, filter_staa_doubles_routes};
use crate::data::seasonal_weight::{seasonal_gvw_cap_kg, strictest_on_route};
use crate::data::world::{max_alternate_miles, World};
use crate::data::world_models::{City, CrossingLoad, Location, Route};
use crate::models::business_constants::DIRECT_FREIGHT_PAY_MULT;
use crate::models::carriers::carrier;
use crate::models::co_driver::{load_seed, team_load_drawn, TEAM_LOAD_PAY_MULT};
use crate::models::jobs::cross_border::{self, LaneAuthority};
use crate::models::jobs::{
    cargo_type, dispatch_deadline_hours_for_mode, market_tag_cargo_bonus, minimum_pay_for_level,
    plan_hos, plan_hos_for_mode, CargoType, Job, LoadUrgency, SeasonalWeightLimit,
    CANADIAN_BORDER_WEIGHT, DEADLINE_DISPATCH_SLACK_RANGE, FACILITY_SELECTION_WEIGHTS,
    HELD_CREDENTIAL_CARGO_WEIGHT, HELD_CREDENTIAL_FACILITY_BONUS, HOOKUP_FEE, LEVEL_DISTANCE_CAPS,
    LEVEL_DISTANCE_CAP_STEP_MI, MAX_DISPATCH_DISTANCE_MI, MIN_JOB_DISTANCE_MI, PREMIUM_LANE_LEVEL,
    PREMIUM_LANE_LONG_HAUL_BIAS, SPECIALIZED_FREIGHT_LEVEL, SPECIALIZED_FREIGHT_WEIGHT,
    THIN_OUTBOUND_ORIGIN_WEIGHT,
};
use crate::models::jobs::{required_hours, team_deadline_hours};
use crate::models::jobs::{BEHIND_HEADING_PENALTY, RETURN_LANE_MIN_POOL, RETURN_LANE_SHARE};
use crate::models::market::Market;
use crate::models::start_options::{start_option, DispatchProfile, DEFAULT_START_KEY};
use crate::pyfmt::round_py_n;
use crate::pyrandom::PyRandom;
use crate::sim::hos::HosClock;
use crate::sim::livestock::{livestock_lane_ok, LIVESTOCK_CARGO_KEY};
use crate::sim::vehicle::{
    combination_tare_kg, TrailerSet, TruckSpecs, TruckState, KG_PER_TON, TRAILER_TARE_KG,
};
use lanes::SHIPS_IN_STATE;

mod cattle;
mod ferry;
mod lanes;
mod planning;

pub use planning::city_heading_progress;

/// A team load's deadline stays this far short of the solo driver's legal
/// hours, whatever its urgency, so it never leaves room for the 10-hour
/// sleep a team load skips. A design margin, not a measurement.
pub(crate) const TEAM_SOLO_MARGIN_H: f64 = 0.5;

/// A team load's deadline in hours, before rounding: the team's honest
/// hours with the shipper's `slack` and the carrier's `carrier_slack`, never
/// wide enough for the 10-hour sleep a team load skips, and never tighter
/// than the tightest team window.
///
/// The cap covers every urgency. A standard window's slack, or the
/// carrier's, used to pass a solo driver's legal hours on a run with one
/// sleep (Chicago to Lamar: 33.3 hours against a solo 32.0), so a solo
/// driver could take the team's pay with a full night's sleep.
pub(crate) fn team_load_deadline_hours(
    miles: f64,
    slack: f64,
    carrier_slack: f64,
    route: Option<&Route>,
    world: &World,
) -> f64 {
    let team_hours = |slack: f64| team_deadline_hours(miles, slack, route, Some(world));
    let solo = required_hours(miles, route, Some(world), None);
    (team_hours(slack) * carrier_slack)
        .min(solo - TEAM_SOLO_MARGIN_H)
        .max(team_hours(DEADLINE_DISPATCH_SLACK_RANGE.0))
}

/// `(destination, route miles, route leg count)`.
pub type Candidate = (String, f64, usize);

// Reachable-destination candidates depend only on the (static) world, not the
// board seed. Cache them once across all JobBoard instances, keyed by world:
// the city hub and the tests spin up many fresh boards, and recomputing a
// supported route to every city each time scaled terribly as the network grew
// to 160+.
type CandidateCache = HashMap<usize, HashMap<String, std::sync::Arc<CandidateSet>>>;

/// What the cache holds for one origin: facts that do not depend on the
/// carrier, so every carrier's board shares them. The lane kind is worked
/// out per carrier when a board filters (`JobBoard::lane`).
#[derive(Debug, Clone, Default)]
pub(crate) struct CandidateSet {
    /// Every city in the United States or Canada with a supported route.
    pub(crate) all: Vec<Candidate>,
    /// The destinations in the origin's own country whose supported route
    /// leaves that country on the way.
    pub(crate) through: std::collections::HashSet<String>,
}
static CANDIDATES_CACHE: Lazy<Mutex<CandidateCache>> = Lazy::new(|| Mutex::new(HashMap::new()));

/// Every other city reachable from `city`, from the same cache the boards
/// fill: one supported route per city on the map, so the first ask in a city
/// is the expensive part of opening its board.
///
/// Every city a carrier of either country could run to: the lane depends on
/// the carrier, so a relay or a reposition asks the lane table for its own
/// carrier (`RelayRequest::may_run`), and a bobtail list uses
/// [`reachable_cities_for`].
pub fn reachable_cities(world: &World, city: &str) -> Vec<Candidate> {
    let board = JobBoard::new(world, Some(0), None);
    let city = world.resolve_city_key(city);
    board.candidates(&city)
}

/// The reachable cities on lanes this carrier may run (a key with no
/// carrier record runs as a US carrier).
pub fn reachable_cities_for(world: &World, city: &str, carrier_key: &str) -> Vec<Candidate> {
    reachable_cities_with(world, city, LaneAuthority::for_carrier(carrier_key))
}

/// The reachable cities on lanes this authority may run: what a driver's
/// own profile answers (`Profile::lane_authority`).
pub fn reachable_cities_with(
    world: &World,
    city: &str,
    authority: LaneAuthority,
) -> Vec<Candidate> {
    let board = JobBoard::new(world, Some(0), None).with_lane_authority(Some(authority));
    let city = world.resolve_city_key(city);
    board
        .candidates(&city)
        .into_iter()
        .filter(|c| board.carrier_may_haul("", &city, &c.0))
        .collect()
}

/// The keyword arguments of `JobBoard.offers` / `offer_to`, each with its
/// Python default.
#[derive(Debug, Clone, Copy, Default)]
pub struct OfferOptions<'a> {
    /// `count=5` (`offers` only); 0 means the default.
    pub count: usize,
    /// `level=1`; 0 means the default.
    pub level: i64,
    pub market: Option<&'a Market>,
    pub carrier_key: Option<&'a str>,
    pub direct_freight: bool,
    /// The city the truck delivered from to get here (`came_from_city`).
    /// With it, the board draws that city at `RETURN_LANE_WEIGHT` and leans
    /// away from cities behind the truck; without it (the default, and
    /// every board built for a relay) the spread is what it always was.
    pub came_from: Option<&'a str>,
    /// The driver's own answer to the lane law (`Profile::lane_authority`).
    /// `None` asks the carrier key, as a start picker or probe does.
    pub lane_authority: Option<LaneAuthority>,
    /// Career calendar hours when `JobBoard::with_calendar_hours` was not called.
    pub calendar_hours: f64,
    /// Explicit market seed for regional freight geography (`0` falls back to `market`).
    pub market_seed: u64,
    /// Explicit market day for regional freight geography (`0` falls back to `market`).
    pub market_day: i64,
    /// Driver's home city for homeward dispatch steering.
    pub home_city: &'a str,
    /// Driver's carrier home terminal city fallback when `home_city` is empty.
    pub home_terminal_city: &'a str,
    /// Active HOS mode (`"realistic"`, `"relaxed"`, etc.) for cycle-restart budgeting.
    pub hos_mode: &'a str,
    /// Deterministically force a planned two-load tour offer on multi-load boards.
    pub force_tour_offer: bool,
    /// Optional personal destination request (`"Work me toward a city"`).
    pub destination_goal: &'a str,
}

impl<'a> OfferOptions<'a> {
    /// `offers(..., level=level)`.
    pub fn level(level: i64) -> Self {
        OfferOptions {
            level,
            ..Self::default()
        }
    }

    fn count_or_default(&self) -> usize {
        if self.count == 0 {
            5
        } else {
            self.count
        }
    }

    fn level_or_default(&self) -> i64 {
        if self.level == 0 {
            1
        } else {
            self.level
        }
    }

    fn carrier(&self) -> &'a str {
        match self.carrier_key {
            Some(key) if !key.is_empty() => key,
            _ => DEFAULT_START_KEY,
        }
    }
}

/// Generates job offers at a city, filtered by the player's endorsements.
///
/// Destinations follow a career arc: low levels offer mostly single-leg hops
/// to neighboring cities, the distance cap grows with level, and every level
/// weights destination choice by proximity so freight follows plausible lanes
/// instead of teleporting across the country. New dispatches only use
/// metadata-supported corridors; the broad legacy graph remains available for
/// old saves while enrichment coverage expands.
pub struct JobBoard<'w> {
    pub world: &'w World,
    // The driver's live shift clock: deadlines plan around the hours already
    // burned, the way a real dispatcher asks what you have left.
    pub hos: Option<HosClock>,
    calendar_hours: Option<f64>,
    /// Post every load standard: a relay brings a nearby load as it is,
    /// with no hot or flexible terms.
    pub standard_only: bool,
    /// `CANADIAN_BORDER_WEIGHT`, unless a calibration run sets another.
    border_weight: f64,
    /// The career hour and the player's calendar a ferry load books its
    /// sailing on (`with_ferry_clock`).
    ferry_clock: Option<(f64, crate::sim::ferry::FerryClock)>,
    /// No ferry lanes: the board as it was before loads rode a ferry, for
    /// the before-and-after measurements. Not for play.
    ferries_off: bool,
    /// The driver's answer to the lane law; `None` asks the carrier key.
    lane_authority: Option<LaneAuthority>,
    /// An identified carrier's run band applies; a board without an employer
    /// uses the generic distance progression and default dispatch style.
    enforce_run_band: bool,
    /// Regional freight geography market identity (`(seed as u64, day)`).
    market_seed: Option<u64>,
    market_day: Option<i64>,
    /// Career clock hour when board offers are built, for tomorrow-morning pickups.
    game_hours: Option<f64>,
    /// Compatible trailer program/owned keys for unlocked tour planning.
    trailer_programs: Option<Vec<String>>,
    /// Driver's home terminal / home city key for tour continuation and homeward steering.
    home_city: Option<String>,
    /// Active HOS mode for cycle-restart deadline budgeting and homeward steering.
    hos_mode: String,
    /// Force a planned tour offer onto multi-load boards when possible.
    force_tour_offer: bool,
    /// Prevent recursive tour generation when building follow-on candidates.
    suppress_tours: bool,
    /// Optional personal destination request (`"Work me toward a city"`).
    destination_goal: Option<String>,
    rng: PyRandom,
}

impl<'w> JobBoard<'w> {
    /// `JobBoard(world, seed=None, hos=None)`; `None` seeds from the OS.
    pub fn new(world: &'w World, seed: Option<i64>, hos: Option<&HosClock>) -> Self {
        JobBoard {
            world,
            hos: hos.cloned(),
            calendar_hours: None,
            standard_only: false,
            border_weight: CANADIAN_BORDER_WEIGHT,
            ferry_clock: None,
            ferries_off: false,
            lane_authority: None,
            enforce_run_band: false,
            market_seed: None,
            market_day: None,
            game_hours: None,
            trailer_programs: None,
            home_city: None,
            hos_mode: String::new(),
            force_tour_offer: false,
            suppress_tours: false,
            destination_goal: None,
            rng: match seed {
                Some(seed) => PyRandom::new_from_i64(seed),
                None => PyRandom::new_unseeded(),
            },
        }
    }

    /// `JobBoard(world, seed=seed)`.
    pub fn seeded(world: &'w World, seed: i64) -> Self {
        Self::new(world, Some(seed), None)
    }

    /// A board drawn with another border weight: the calibration of
    /// `CANADIAN_BORDER_WEIGHT` and its guard tests use it. Not for play.
    #[doc(hidden)]
    pub fn with_border_weight(mut self, weight: f64) -> Self {
        self.border_weight = weight;
        self
    }

    /// A board that asks the driver's own answer to the lane law instead of
    /// the carrier key's (`None` leaves it asking the key).
    pub fn with_lane_authority(mut self, authority: Option<LaneAuthority>) -> Self {
        self.lane_authority = authority;
        self
    }

    /// Supply the market seed and day for regional geography weighting when
    /// calling helpers directly (such as `destination_weight`).
    pub fn with_market(mut self, market: &Market) -> Self {
        self.market_seed = Some(market.seed as u64);
        self.market_day = Some(market.day);
        self
    }

    /// Career clock hour (`profile.game_hours`) for scheduling tomorrow-morning pickups.
    pub fn with_game_hours(mut self, hours: f64) -> Self {
        self.game_hours = Some(hours);
        self
    }

    /// Trailer programs/owned trailers supported by the driver for tour planning.
    pub fn with_trailer_programs(mut self, programs: Vec<String>) -> Self {
        self.trailer_programs = Some(programs);
        self
    }

    /// Driver's home terminal or home city key for steering tour leg 2 homeward.
    pub fn with_home_city(mut self, home_city: &str) -> Self {
        if !home_city.trim().is_empty() {
            self.home_city = Some(self.world.resolve_city_key(home_city));
        }
        self
    }

    /// Driver's requested destination city key ("Work me toward a city").
    pub fn with_destination_goal(mut self, goal_city: &str) -> Self {
        if !goal_city.trim().is_empty() {
            let key = self.world.resolve_city_key(goal_city);
            if self.world.cities.contains_key(&key) {
                self.destination_goal = Some(key);
            }
        }
        self
    }

    /// The lane law's answer for this board: the driver's own when one was
    /// given, else the carrier key's.
    pub(crate) fn authority_for(&self, carrier_key: &str) -> LaneAuthority {
        self.lane_authority
            .unwrap_or_else(|| LaneAuthority::for_carrier(carrier_key))
    }

    /// The carrier record this board's rules read for `carrier_key`: none
    /// for a driver on their own authority, who finds their own freight
    /// (no run band, no highway home state, no favored freight).
    pub(crate) fn carrier_record(
        &self,
        carrier_key: &str,
    ) -> Option<&'static crate::models::carriers::Carrier> {
        if self.authority_for(carrier_key).own_authority {
            None
        } else {
            carrier(carrier_key)
        }
    }

    /// The dispatch tendencies this board draws with: the carrier's, or
    /// balanced for a driver on their own authority.
    pub(crate) fn dispatch_profile(&self, carrier_key: &str) -> DispatchProfile {
        if self.authority_for(carrier_key).own_authority {
            DispatchProfile::BALANCED
        } else {
            start_option(Some(carrier_key)).dispatch_profile()
        }
    }

    /// The carrier's extra weight on this cargo; none on own authority.
    fn cargo_bonus(&self, carrier_key: &str, cargo_key: &str) -> f64 {
        if self.authority_for(carrier_key).own_authority {
            0.0
        } else {
            start_option(Some(carrier_key)).cargo_weight_bonus_for(cargo_key)
        }
    }

    /// The level cap and the run band of the carrier record this board
    /// reads (the level cap alone on own authority).
    fn distance_cap_for_board(&self, level: i64, carrier_key: &str) -> f64 {
        let level_cap = Self::level_distance_cap_only(level);
        match self.carrier_record(carrier_key) {
            Some(c) => c.effective_distance_cap(level_cap),
            None => level_cap,
        }
    }

    pub fn with_calendar_hours(mut self, hours: f64) -> Self {
        self.calendar_hours = Some(hours);
        self
    }

    pub fn distance_cap(level: i64) -> f64 {
        Self::level_distance_cap_only(level)
    }

    /// Level distance cap combined with the carrier run-band max (tighter wins).
    pub fn distance_cap_for_carrier(level: i64, carrier_key: &str) -> f64 {
        let level_cap = Self::level_distance_cap_only(level);
        match carrier(carrier_key) {
            Some(c) => c.effective_distance_cap(level_cap),
            None => level_cap,
        }
    }

    fn level_distance_cap_only(level: i64) -> f64 {
        if let Some((_, cap)) = LEVEL_DISTANCE_CAPS.iter().find(|(l, _)| *l == level) {
            return *cap;
        }
        let base = LEVEL_DISTANCE_CAPS
            .iter()
            .find(|(l, _)| *l == 5)
            .map(|(_, cap)| *cap)
            .unwrap_or(1200.0);
        MAX_DISPATCH_DISTANCE_MI.min(base + LEVEL_DISTANCE_CAP_STEP_MI * (level - 5) as f64)
    }

    /// `board.offers(city, endorsements, count=, level=, market=,
    /// carrier_key=, direct_freight=)`.
    pub fn offers<S: AsRef<str>>(
        &mut self,
        city: &str,
        endorsements: &[S],
        opts: OfferOptions<'_>,
    ) -> Vec<Job> {
        let count = opts.count_or_default();
        let level = opts.level_or_default();
        let carrier_key = opts.carrier();
        self.apply_offer_options(&opts);
        let mut jobs: Vec<Job> = Vec::new();
        let city = self.world.resolve_city_key(city);
        let Ok(city_obj) = self.world.city(&city) else {
            return jobs;
        };
        // The lanes this carrier may haul (`cross_border::lane_permitted`),
        // and posts loads on at all (`lane_cap_mi`: away from its highway
        // home state, a carrier posts only loads home).
        let held: Vec<&str> = endorsements.iter().map(AsRef::as_ref).collect();
        let candidates: Vec<Candidate> = self
            .candidates_for(&city, carrier_key)
            .into_iter()
            .filter(|c| c.1 >= MIN_JOB_DISTANCE_MI)
            .filter(|c| self.meets_run_minimum(carrier_key, &city, &c.0, c.1))
            .filter(|c| self.city_has_freight_receiver(&c.0))
            .filter(|c| self.lane_cap_mi(level, carrier_key, &city, &c.0).is_some())
            .filter(|c| self.run_out_has_load_home(level, carrier_key, &city, &c.0, &held))
            .collect();
        let cap = self.distance_cap_for_board(level, carrier_key);
        // Each lane's cap is the tighter of the level cap and the carrier's
        // run-band max, except a highway run out of or into its home state,
        // which the level alone caps (`lane_cap_mi`). If no lane fits the
        // level cap, the existing nearest-lane fallback still stays above
        // the carrier's minimum, including on rookie national boards.
        let mut reachable: Vec<Candidate> = candidates
            .iter()
            .filter(|c| {
                self.lane_cap_mi(level, carrier_key, &city, &c.0)
                    .is_some_and(|lane_cap| c.1 <= lane_cap)
            })
            .cloned()
            .collect();
        if reachable.is_empty() && !candidates.is_empty() {
            // remote terminals (long legs all around): offer the nearest few
            let mut sorted = candidates.clone();
            sorted.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
            sorted.truncate(4);
            reachable = sorted;
        }
        // A destination no road reaches for this carrier inside the cap may
        // be offered by ferry (`ferry_lane::lane_mode`). The spread weighs it
        // by the miles the freight travels; the load pays its driven miles.
        // Appended in name order, after the road candidates, so a board with
        // no ferry lane draws exactly as before.
        let ferry = self.ferry_offers(&city, level, carrier_key, &held);
        let mut by_ferry: Vec<&Candidate> = ferry
            .values()
            .map(|(_, candidate)| candidate)
            .filter(|candidate| !reachable.iter().any(|c| c.0 == candidate.0))
            .collect();
        by_ferry.sort_by(|a, b| a.0.cmp(&b.0));
        reachable.extend(by_ferry.into_iter().cloned());
        if reachable.is_empty() {
            return jobs;
        }
        // Pick a spread of DISTINCT destinations up front so the board never
        // collapses to one back-and-forth city (a start with a single nearby
        // neighbour used to be locked into one route). Nearer cities stay likelier.
        // A city the map does not know leaves the spread exactly as it was:
        // no gate draw, no lean.
        let came_from = opts
            .came_from
            .filter(|c| !c.is_empty())
            .map(|c| self.world.resolve_city_key(c))
            .filter(|key| self.world.cities.contains_key(key));
        let dest_cycle = self.spread_destinations(
            &city,
            &reachable,
            level,
            count,
            carrier_key,
            came_from.as_deref(),
        );
        let mut in_state_cycle: Option<Vec<Candidate>> = None;
        let mut attempts = 0;
        // A board that drew nothing in its attempts draws once more, allowed
        // to look past the spread to the nearest town in reach that takes the
        // freight, so a board is empty only when no load can be built at all.
        let mut widen = false;
        while jobs.len() < count {
            if attempts >= count * 30 {
                if !jobs.is_empty() || widen {
                    break;
                }
                widen = true;
                attempts = 0;
            }
            attempts += 1;
            let Some(location) = self.choose_origin_location(city_obj, level, carrier_key, &held)
            else {
                // City has no freight-capable shipper (e.g. travel-center-only
                // ALCAN pins). Empty board is honest.
                break;
            };
            let Some(cargo_key) =
                self.choose_cargo_for_location(city_obj, location, level, carrier_key, &held)
            else {
                continue;
            };
            let cargo = cargo_type(cargo_key).expect("a catalog cargo key");
            let locked = !cargo.missing_credentials(endorsements).is_empty();
            // a locked job may appear once in a while as a teaser, otherwise skip
            if locked && !(jobs.len() == count - 1 && self.rng.random() < 0.3) {
                continue;
            }
            // Cattle run only between a sale barn and a feed yard, or a feed
            // yard and a beef plant, and only as far as the 28-hour limit
            // allows: their destination is chosen for them.
            if cargo.key == LIVESTOCK_CARGO_KEY {
                let Some((destination, miles, dest_location)) =
                    self.livestock_destination(&city, location, &candidates, level, carrier_key)
                else {
                    continue;
                };
                let origin_name = location.name.clone();
                let location = location.clone();
                if let Some(job) = self.make_job(
                    cargo,
                    &city,
                    &origin_name,
                    &destination,
                    miles,
                    opts.market,
                    level,
                    &location,
                    &dest_location,
                    carrier_key,
                    opts.direct_freight,
                ) {
                    jobs.push(job);
                }
                continue;
            }
            // A site whose freight stays in its own state (`ships_in_state`)
            // draws from the in-state cities instead, with the same weights,
            // and steps past a town with no receiver for the cargo: most
            // small Alaska towns have only a fuel stop, and a slot that kept
            // landing on one thinned the board (Wasilla 3.6 loads to 1.7).
            let in_state = location.traits.iter().any(|t| t == SHIPS_IN_STATE);
            if in_state && in_state_cycle.is_none() {
                in_state_cycle = Some(self.in_state_spread(
                    &city,
                    &candidates,
                    cap,
                    level,
                    count,
                    carrier_key,
                    came_from.as_deref(),
                ));
            }
            let cycle: &[Candidate] = match (&in_state_cycle, in_state) {
                (Some(cycle), true) => cycle,
                _ => &dest_cycle,
            };
            if cycle.is_empty() {
                continue;
            }
            let slot = jobs.len() % cycle.len();
            // Freight that does not fit the slot's lane (twins, cattle and
            // placards that stay home; freight that is not road freight on a
            // lane through the other country) takes the next destination in
            // the spread whose lane it fits, instead of being dropped, so no
            // board near the border thins out. A town with no receiver for
            // the cargo is stepped past the same way: only about one city in
            // five takes lumber and paper, and a mill whose slot landed on a
            // town that takes none lost the load (Kap Paper posted 1 load
            // from 31 picks), as did the Surrey docks' containers.
            let highway = self
                .carrier_record(carrier_key)
                .is_some_and(|c| c.highway_home_state.is_some());
            let fits_cargo = |board: &Self, c: &Candidate, cargo: &CargoType| {
                let lane_fits = match ferry.get(&c.0) {
                    Some((lane, _)) => {
                        board.cargo_fits_ferry(carrier_key, &city, &c.0, lane, cargo)
                    }
                    None => board.cargo_fits(carrier_key, &city, &c.0, cargo),
                };
                lane_fits && board.city_receives(&c.0, cargo)
            };
            let fits = |board: &Self, c: &Candidate| fits_cargo(board, c, cargo);
            // A carrier with a highway home state also looks past the spread
            // to the nearest town in reach that takes the freight: away from
            // home its board holds only loads home, and eight spread towns
            // that take none of a shipper's freight emptied the board (Dawson
            // City). Any carrier does on a board's second draw (`widen`).
            let Some((destination, miles, _legs)) = step_past(cycle, slot, |c| fits(self, c))
                .or_else(|| {
                    ((highway || widen) && !in_state)
                        .then(|| {
                            reachable
                                .iter()
                                .filter(|c| fits(self, c))
                                .min_by(|a, b| a.1.total_cmp(&b.1))
                        })
                        .flatten()
                })
                .cloned()
            else {
                continue;
            };
            // Stepping past can pile a board onto the one spread town that
            // takes most freight: a rookie's spread holds about four towns,
            // and often only one takes most of what the city ships. Once a
            // town holds half the board, a pick bound there re-draws its
            // cargo from the same site, among the freight this driver may
            // haul that another spread town takes. When there is none, the
            // pick stands as drawn, so the cap never shortens a board.
            let mut cargo = cargo;
            let (mut destination, mut miles) = (destination, miles);
            let to_town = jobs.iter().filter(|j| j.destination == destination).count();
            if 2 * to_town >= count {
                let capped = destination.clone();
                let options: Vec<(&'static CargoType, &Candidate)> =
                    Self::cargo_for_location(location, "ships", Some(level))
                        .into_iter()
                        .filter_map(cargo_type)
                        .filter(|other| other.missing_credentials(endorsements).is_empty())
                        .filter_map(|other| {
                            step_past(cycle, slot, |c| c.0 != capped && fits_cargo(self, c, other))
                                .map(|c| (other, c))
                        })
                        .collect();
                if !options.is_empty() {
                    let weights: Vec<f64> = options
                        .iter()
                        .map(|(other, _)| {
                            self.board_cargo_weight(city_obj, other.key, carrier_key, level)
                        })
                        .collect();
                    let (other, town) = options[self.rng.choices_indices_weighted(&weights, 1)[0]];
                    cargo = other;
                    destination = town.0.clone();
                    miles = town.1;
                }
            }
            // LCV freight only runs where the frozen network reaches: both
            // ends of the lane must sit in states that allow the combination.
            if cargo.lcv_lanes && !self.lcv_lane(&city, &destination) {
                continue;
            }
            // STAA twin trailers stay on the National Network approximation
            // (plus reasonable access). Skip destinations with no twin-legal
            // corridor option.
            if cargo.national_network && !self.national_network_lane(&city, &destination) {
                continue;
            }
            let Some(dest_location) = self.destination_location(&destination, cargo, level) else {
                continue;
            };
            let dest_location = dest_location.clone();
            let origin_name = location.name.clone();
            let location = location.clone();
            let job = match ferry.get(&destination) {
                Some((lane, _)) => self.make_ferry_job(
                    lane,
                    cargo,
                    &city,
                    &origin_name,
                    &destination,
                    opts.market,
                    level,
                    &location,
                    &dest_location,
                    carrier_key,
                    opts.direct_freight,
                ),
                None => self.make_job(
                    cargo,
                    &city,
                    &origin_name,
                    &destination,
                    miles,
                    opts.market,
                    level,
                    &location,
                    &dest_location,
                    carrier_key,
                    opts.direct_freight,
                ),
            };
            if let Some(job) = job {
                jobs.push(job);
            }
        }
        // Posted order: a shuffle drawn from the board's own seed after
        // every job draw, so a seed still posts the same loads and only
        // their order is new. Shortest first made the last row the longest
        // load, and since pay follows miles, nearly always the best one.
        self.rng.shuffle(&mut jobs);
        self.plan_board_options(city_obj, endorsements, &opts, &mut jobs);
        jobs
    }

    /// One offer to a specific destination, for the playtest lever.
    ///
    /// Ignores the level distance cap on purpose: a tester forcing a
    /// destination wants that run regardless of career progress. Returns
    /// None when no supported corridor reaches the destination or no
    /// unlocked cargo pairing exists.
    pub fn offer_to<S: AsRef<str>>(
        &mut self,
        city: &str,
        destination: &str,
        endorsements: &[S],
        opts: OfferOptions<'_>,
    ) -> Option<Job> {
        let level = opts.level_or_default();
        let carrier_key = opts.carrier();
        self.apply_offer_options(&opts);
        let city = self.world.resolve_city_key(city);
        let destination = self.world.resolve_city_key(destination);
        let city_obj = self.world.city(&city).ok()?;
        let matches: Vec<Candidate> = self
            .candidates_for(&city, carrier_key)
            .into_iter()
            .filter(|c| c.0 == destination)
            .collect();
        if matches.is_empty() {
            // No road this carrier may run: a ferry load, where one rides.
            return self.offer_by_ferry(
                &city,
                &destination,
                endorsements,
                level,
                carrier_key,
                opts.market,
            );
        }
        let (destination, miles, _legs) = matches
            .iter()
            .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))?
            .clone();
        let held: Vec<&str> = endorsements.iter().map(AsRef::as_ref).collect();
        for _ in 0..30 {
            let location = self.choose_origin_location(city_obj, level, carrier_key, &held)?;
            let cargo_key =
                self.choose_cargo_for_location(city_obj, location, level, carrier_key, &held)?;
            let cargo = cargo_type(cargo_key).expect("a catalog cargo key");
            if !cargo.missing_credentials(endorsements).is_empty() {
                continue;
            }
            if !self.cargo_fits(carrier_key, &city, &destination, cargo) {
                continue;
            }
            if location.traits.iter().any(|t| t == SHIPS_IN_STATE)
                && !self.same_state(&city, &destination)
            {
                continue;
            }
            if cargo.lcv_lanes && !self.lcv_lane(&city, &destination) {
                continue;
            }
            if cargo.national_network && !self.national_network_lane(&city, &destination) {
                continue;
            }
            let Some(dest_location) = self.destination_location(&destination, cargo, level) else {
                continue;
            };
            if cargo.key == LIVESTOCK_CARGO_KEY
                && !livestock_lane_ok(&location.facility_type, &dest_location.facility_type)
            {
                continue;
            }
            let dest_location = dest_location.clone();
            let origin_name = location.name.clone();
            let location = location.clone();
            if let Some(job) = self.make_job(
                cargo,
                &city,
                &origin_name,
                &destination,
                miles,
                opts.market,
                level,
                &location,
                &dest_location,
                carrier_key,
                opts.direct_freight,
            ) {
                return Some(job);
            }
        }
        None
    }

    /// A weighted spread of distinct destinations (nearer = likelier).
    ///
    /// Aims for at least three distinct cities (or as many as the network
    /// allows) so the dispatch board offers real choices instead of repeating
    /// one destination. Rookies still lean toward short hauls.
    pub(crate) fn spread_destinations(
        &mut self,
        origin: &str,
        reachable: &[Candidate],
        level: i64,
        count: usize,
        carrier_key: &str,
        came_from: Option<&str>,
    ) -> Vec<Candidate> {
        let mut best: IndexMap<String, Candidate> = IndexMap::new();
        for cand in reachable {
            match best.get(&cand.0) {
                Some(existing) if cand.1 >= existing.1 => {}
                _ => {
                    best.insert(cand.0.clone(), cand.clone());
                }
            }
        }
        let mut pool: Vec<Candidate> = best.into_values().collect();
        // The straight return is on about RETURN_LANE_SHARE of the boards
        // after a delivery, by this board's own draw, so the same board
        // reopened shows the same thing. Only when there is enough else to
        // offer.
        if let Some(from) = came_from {
            if pool.len() >= RETURN_LANE_MIN_POOL && self.rng.random() >= RETURN_LANE_SHARE {
                pool.retain(|cand| cand.0 != from);
            }
        }
        let target = pool.len().min(count.max(3));
        let exponent = if level <= 2 { 2.0 } else { 1.0 };
        let mut chosen: Vec<Candidate> = Vec::new();
        let mut available = pool.clone();
        while !available.is_empty() && chosen.len() < target {
            let weights: Vec<f64> = available
                .iter()
                .map(|cand| {
                    self.destination_weight(origin, cand, level, carrier_key, Some(exponent))
                        * self.arrival_factor(origin, &cand.0, came_from)
                })
                .collect();
            let idx = self.rng.choices_indices_weighted(&weights, 1)[0];
            let pick = available.remove(idx);
            chosen.push(pick);
        }
        if chosen.is_empty() {
            pool
        } else {
            chosen
        }
    }

    /// Weighted lane fit for a carrier's modest dispatch tendencies.
    pub fn destination_weight(
        &self,
        origin: &str,
        candidate: &Candidate,
        level: i64,
        carrier_key: &str,
        exponent: Option<f64>,
    ) -> f64 {
        let (destination, miles, _legs) = candidate;
        let miles = *miles;
        let exponent = exponent.unwrap_or(if level <= 2 { 2.0 } else { 1.0 });
        let mut weight = 1.0 / miles.powf(exponent);
        let cap = self
            .lane_cap_mi(level, carrier_key, origin, destination)
            .unwrap_or_else(|| self.distance_cap_for_board(level, carrier_key))
            .max(1.0);
        let dispatch = self.dispatch_profile(carrier_key);
        let short_haul_bias = dispatch.short_haul_bias + dispatch.local_short_haul_bias;
        if short_haul_bias != 0.0 {
            let short_factor = (1.0 - miles.min(cap) / cap).max(0.0);
            weight *= 1.0 + short_haul_bias * short_factor;
        }
        if dispatch.long_haul_bias != 0.0 {
            let long_factor = (miles / cap).min(1.0);
            weight *= 1.0 + dispatch.long_haul_bias * long_factor;
        }
        if level >= PREMIUM_LANE_LEVEL && dispatch.local_short_haul_bias == 0.0 {
            // Premium-lane seniority: dispatch shows the long freight first.
            weight *= 1.0 + PREMIUM_LANE_LONG_HAUL_BIAS * (miles / cap).min(1.0);
        }
        if dispatch.regional_bias != 0.0 {
            let origin_region = self.world.cities.get(origin).map(|c| c.region.as_str());
            let dest_region = self
                .world
                .cities
                .get(destination)
                .map(|c| c.region.as_str());
            if origin_region.is_some() && dest_region == origin_region {
                weight *= 1.0 + dispatch.regional_bias;
            }
        }
        if self.is_border_draw(carrier_key, origin, destination) {
            weight *= self.border_weight;
        }
        weight *= self.destination_geo_weight(destination);
        weight *= self.homeward_draw_weight(origin, destination);
        weight *= self.destination_goal_draw_weight(origin, destination);
        weight.max(1e-12)
    }

    /// How the way the truck arrived changes a destination's draw: a city
    /// behind the truck (more than a right-angle turn back from the arrival
    /// heading) draws down toward `1 - BEHIND_HEADING_PENALTY` at a full
    /// reversal, which the city it came from is. Cities ahead or across are
    /// untouched, and so is everything when `came_from` is None or unknown
    /// to the map. Whether the return city is on the board at all is
    /// `RETURN_LANE_SHARE`'s draw in `spread_destinations`.
    pub fn arrival_factor(&self, here: &str, destination: &str, came_from: Option<&str>) -> f64 {
        let Some(from) = came_from else {
            return 1.0;
        };
        let coords = |key: &str| self.world.cities.get(key).map(|c| (c.lat, c.lon));
        let (Some(from), Some(here), Some(dest)) =
            (coords(from), coords(here), coords(destination))
        else {
            return 1.0;
        };
        let turn = turn_angle_deg(from, here, dest);
        let behind = ((turn - 90.0) / 90.0).clamp(0.0, 1.0);
        1.0 - BEHIND_HEADING_PENALTY * behind
    }

    /// Whether turnpike doubles may run between these cities: both ends sit
    /// in ISTEA-freeze LCV states, and at least one supported corridor option
    /// stays on a listed LCV turnpike (plus staging stubs). See
    /// `data::lcv_turnpikes`.
    pub(crate) fn lcv_lane(&self, origin: &str, destination: &str) -> bool {
        use crate::data::lcv_turnpikes::city_allows_lcv_turnpike_endpoint;
        if !city_allows_lcv_turnpike_endpoint(origin)
            || !city_allows_lcv_turnpike_endpoint(destination)
        {
            return false;
        }
        let state_of = |key: &str| {
            self.world
                .cities
                .get(key)
                .map(|c| c.state_code.as_str())
                .unwrap_or("")
        };
        if !(crate::models::credentials::lcv_state(state_of(origin))
            && crate::models::credentials::lcv_state(state_of(destination)))
        {
            return false;
        }
        // A listed turnpike lane with a recorded LCV cap in every state it
        // touches; a state with no cap makes the lane illegal, not 80,000 lb.
        TrailerSet::for_cargo_between("turnpike_doubles", self.world, origin, destination).is_some()
    }

    /// Whether any supported corridor option from origin to destination stays
    /// on the National Network approximation (plus reasonable access) inside
    /// the lower-48 US so STAA twin trailers may run it. ALCAN, Canada, and
    /// Alaska lanes are refused by policy. See `data::national_network`.
    pub(crate) fn national_network_lane(&self, origin: &str, destination: &str) -> bool {
        use crate::data::national_network::{
            city_outside_lower_48, filter_staa_doubles_routes, route_outside_lower_48,
        };
        let city_blocked = |key: &str| {
            self.world
                .cities
                .get(key)
                .map(city_outside_lower_48)
                .unwrap_or_else(|| crate::data::national_network::city_key_outside_lower_48(key))
        };
        if city_blocked(origin) || city_blocked(destination) {
            return false;
        }
        match self.world.supported_route_options(origin, destination, 3) {
            Ok(routes) => {
                if routes.iter().all(route_outside_lower_48) && !routes.is_empty() {
                    return false;
                }
                !filter_staa_doubles_routes(&routes).is_empty()
            }
            Err(_) => false,
        }
    }

    /// `(destination, route miles, route leg count)` for every other city in
    /// the United States or Canada, whatever the carrier.
    pub(crate) fn candidates(&self, city: &str) -> Vec<Candidate> {
        self.candidate_set(city).all.clone()
    }

    /// The shared, carrier-free facts for one origin, from the cache.
    pub(crate) fn candidate_set(&self, city: &str) -> std::sync::Arc<CandidateSet> {
        let world_id = self.world as *const World as usize;
        {
            let cache = CANDIDATES_CACHE.lock();
            if let Some(cached) = cache.get(&world_id).and_then(|per| per.get(city)) {
                return std::sync::Arc::clone(cached);
            }
        }
        let mut computed = CandidateSet::default();
        // Every city in the two countries with a supported route. Which of
        // them a carrier may haul to is the lane table's answer, per carrier
        // (`candidates_for`); the cache holds only what every carrier shares.
        let country_of = |key: &str| {
            self.world
                .cities
                .get(key)
                .map(|c| c.country.as_str())
                .unwrap_or("US")
        };
        let origin_country = country_of(city);
        if cross_border::CarrierBase::from_code(origin_country).is_some() {
            // One search out to every city instead of one per city: the
            // routes are the same, and the loop below finds each cached.
            self.world.warm_supported_routes_from(city);
            for dest in self.world.city_names() {
                if dest == city {
                    continue;
                }
                let dest_country = country_of(&dest);
                if cross_border::CarrierBase::from_code(dest_country).is_none() {
                    continue;
                }
                if let Ok(Some(route)) = self.world.supported_route(city, &dest, None) {
                    if origin_country.eq_ignore_ascii_case(dest_country)
                        && cross_border::route_crossings(&route) > 0
                    {
                        computed.through.insert(dest.clone());
                    }
                    computed.all.push((dest, route.miles(), route.legs.len()));
                }
            }
        }
        let computed = std::sync::Arc::new(computed);
        CANDIDATES_CACHE
            .lock()
            .entry(world_id)
            .or_default()
            .insert(city.to_string(), std::sync::Arc::clone(&computed));
        computed
    }

    /// True when the city has at least one facility that receives freight.
    /// Travel centers and truck parking ship/receive nothing, so a corridor
    /// of fuel-only pins must not soak up the destination cycle.
    fn city_has_freight_receiver(&self, city: &str) -> bool {
        let Some(city_obj) = self.world.cities.get(city) else {
            return false;
        };
        city_obj
            .locations
            .iter()
            .any(|location| !Self::cargo_for_location(location, "receives", None).is_empty())
    }

    fn choose_origin_location<'c>(
        &mut self,
        city: &'c City,
        level: i64,
        carrier_key: &str,
        held: &[&str],
    ) -> Option<&'c Location> {
        let plausible: Vec<&Location> = city
            .locations
            .iter()
            .filter(|location| {
                location.min_level <= level
                    && !Self::cargo_for_location(location, "ships", Some(level)).is_empty()
            })
            .collect();
        if plausible.is_empty() {
            // No freight shipper at this city (travel_center / truck_parking
            // pins ship nothing). Do not fall back onto a fuel lot.
            return None;
        }
        let weights: Vec<f64> = plausible
            .iter()
            .map(|location| {
                let favoring =
                    (!self.authority_for(carrier_key).own_authority).then_some(carrier_key);
                let mut weight = Self::facility_weight(city, location, favoring);
                // Thin-outbound cross-docks (Fairbanks Carlile): inbound should
                // outweigh outbound, so origin selection down-weights the ship role.
                if location.traits.iter().any(|t| t == "thin_outbound") {
                    weight *= THIN_OUTBOUND_ORIGIN_WEIGHT;
                }
                // A shipper of freight this driver is credentialed for is
                // where dispatch sends this driver first.
                if Self::cargo_for_location(location, "ships", Some(level))
                    .iter()
                    .any(|key| Self::credentialed_and_held(key, held))
                {
                    weight += HELD_CREDENTIAL_FACILITY_BONUS;
                }
                weight
            })
            .collect();
        let idx = self.rng.choices_indices_weighted(&weights, 1)[0];
        Some(plausible[idx])
    }

    /// The cargo asks for a course-earned credential (one no level grants:
    /// hazmat, doubles, TWIC, LCV) and the driver holds everything it asks
    /// for. Level-granted certificates are not the point: every level-18
    /// driver holds refrigerated and high-value, so favouring their freight
    /// would favour most of the board.
    fn credentialed_and_held(cargo_key: &str, held: &[&str]) -> bool {
        cargo_type(cargo_key).is_some_and(|cargo| {
            cargo.credentials.iter().any(|key| {
                crate::models::credentials::credential(key)
                    .is_some_and(|credential| credential.grant_level.is_none())
            }) && cargo.missing_credentials(held).is_empty()
        })
    }

    fn choose_cargo_for_location(
        &mut self,
        city: &City,
        location: &Location,
        level: i64,
        carrier_key: &str,
        held: &[&str],
    ) -> Option<&'static str> {
        let cargo_keys = Self::cargo_for_location(location, "ships", Some(level));
        if cargo_keys.is_empty() {
            // Do not invent freight from the full catalog for a pin that
            // ships nothing (travel_center / truck_parking).
            return None;
        }
        let weights: Vec<f64> = cargo_keys
            .iter()
            .map(|key| {
                let weight = self.board_cargo_weight(city, key, carrier_key, level);
                if Self::credentialed_and_held(key, held) {
                    weight * HELD_CREDENTIAL_CARGO_WEIGHT
                } else {
                    weight
                }
            })
            .collect();
        let idx = self.rng.choices_indices_weighted(&weights, 1)[0];
        Some(cargo_keys[idx])
    }

    /// `_cargo_for_location(location, role, level)`.
    ///
    /// Trusts the parsed `ships` / `receives` lists. An explicit empty list
    /// (receive-only / fuel-only) must not re-inflate from the facility-type
    /// cargo table — that would make receive-only overrides ship again.
    pub fn cargo_for_location(
        location: &Location,
        role: &str,
        level: Option<i64>,
    ) -> Vec<&'static str> {
        let role_values: Vec<String> = if role == "ships" {
            location.ships.clone()
        } else {
            location.receives.clone()
        };
        let mut allowed: Vec<&'static str> = Vec::new();
        for key in &role_values {
            let Some(cargo) = cargo_type(key) else {
                continue;
            };
            if level.is_some_and(|level| cargo.min_level > level) {
                continue;
            }
            allowed.push(cargo.key);
        }
        allowed
    }

    fn destination_location(
        &mut self,
        city: &str,
        cargo: &CargoType,
        level: i64,
    ) -> Option<&'w Location> {
        let city_obj = self.world.cities.get(city)?;
        let locations = &city_obj.locations;
        let mut plausible: Vec<&'w Location> = locations
            .iter()
            .filter(|loc| {
                loc.min_level <= level
                    && Self::cargo_for_location(loc, "receives", Some(level)).contains(&cargo.key)
            })
            .collect();
        if plausible.is_empty() {
            plausible = locations
                .iter()
                .filter(|loc| Self::cargo_for_location(loc, "receives", None).contains(&cargo.key))
                .collect();
        }
        if plausible.is_empty() {
            return None;
        }
        let weights: Vec<f64> = plausible
            .iter()
            .map(|loc| Self::facility_weight(city_obj, loc, Some(DEFAULT_START_KEY)))
            .collect();
        let idx = self.rng.choices_indices_weighted(&weights, 1)[0];
        Some(plausible[idx])
    }

    fn facility_weight(city: &City, location: &Location, carrier_key: Option<&str>) -> f64 {
        let mut weight = FACILITY_SELECTION_WEIGHTS
            .iter()
            .find(|(k, _)| *k == location.facility_type)
            .map(|(_, w)| *w)
            .unwrap_or(0.85);
        let handled = |key: &str| {
            location.ships.iter().any(|k| k == key) || location.receives.iter().any(|k| k == key)
        };
        for tag in &city.market_tags {
            let boosted = market_tag_cargo_bonus(tag);
            if boosted.iter().any(|key| handled(key)) {
                weight += 0.25;
            }
        }
        if location.template {
            weight *= 0.9;
        }
        // The carrier's favored freight, read from `carriers.json` like the
        // cargo weight, so a generated start leans the same way a
        // hand-written one does.
        // No carrier (`None`, a driver on their own authority) favors nothing.
        let favors_here = carrier_key.is_some_and(|carrier_key| {
            match crate::models::carriers::carrier(carrier_key) {
                Some(c) => c.cargo_weight_bonus.iter().any(|(key, _)| handled(key)),
                None => start_option(Some(carrier_key))
                    .cargo_weight_bonus
                    .iter()
                    .any(|(key, _)| handled(key)),
            }
        });
        if favors_here {
            weight += 0.2;
        }
        weight.max(0.1)
    }

    /// `_cargo_weight(city, cargo_key, carrier_key, level)`.
    pub fn cargo_weight(city: &City, cargo_key: &str, carrier_key: &str, level: i64) -> f64 {
        Self::cargo_weight_before_carrier(city, cargo_key, level)
            + start_option(Some(carrier_key)).cargo_weight_bonus_for(cargo_key)
    }

    /// [`Self::cargo_weight`] as this board weighs it: no carrier bonus on
    /// own authority.
    fn board_cargo_weight(
        &self,
        city: &City,
        cargo_key: &str,
        carrier_key: &str,
        level: i64,
    ) -> f64 {
        Self::cargo_weight_before_carrier(city, cargo_key, level)
            + self.cargo_bonus(carrier_key, cargo_key)
    }

    /// The market and credential weight of a cargo, before any carrier's.
    fn cargo_weight_before_carrier(city: &City, cargo_key: &str, level: i64) -> f64 {
        let mut weight = 1.0;
        for tag in &city.market_tags {
            if market_tag_cargo_bonus(tag).contains(&cargo_key) {
                weight += 0.65;
            }
        }
        let cargo = cargo_type(cargo_key).expect("a catalog cargo key");
        if !cargo.credentials.is_empty() {
            // Specialized company drivers see endorsement freight favored
            // instead of rationed; junior boards keep it occasional.
            weight *= if level >= SPECIALIZED_FREIGHT_LEVEL {
                SPECIALIZED_FREIGHT_WEIGHT
            } else {
                0.8
            };
        }
        weight
    }

    #[allow(clippy::too_many_arguments)]
    fn make_job(
        &mut self,
        cargo: &'static CargoType,
        origin: &str,
        origin_location: &str,
        destination: &str,
        miles: f64,
        market: Option<&Market>,
        level: i64,
        origin_facility: &Location,
        destination_facility: &Location,
        carrier_key: &str,
        direct_freight: bool,
    ) -> Option<Job> {
        let open_route = self
            .world
            .supported_route(origin, destination, None)
            .ok()
            .flatten();
        // A tunnel or bridge that turns this load away is planned around. No
        // legal road, or one far longer than the open road, is no job: a
        // dispatcher would not book a load that cannot make the trip.
        let material = super::hazmat::commodity_for(
            cargo.key,
            &format!(
                "{origin}|{destination}|{}|{}",
                origin_facility.id, destination_facility.id
            ),
        );
        // The lane law, for every way a load reaches here: a lane this
        // carrier may not haul, or freight that does not fit it, is no job.
        let lane = self.lane(carrier_key, origin, destination);
        if !self.authority_for(carrier_key).permits(lane)
            || !lane.is_some_and(|kind| {
                cross_border::cargo_fits_lane(
                    kind,
                    self.lane_sea(origin, destination),
                    cargo,
                    material.is_some(),
                )
            })
        {
            return None;
        }
        let load = CrossingLoad::standard_rig(true)
            .with_cargo(
                cargo.key,
                cargo.tank,
                (cargo.weight_tons.1 * 2000.0).round() as u32,
            )
            .with_hazard_class(material.map(|m| m.class));
        let mut miles = miles;
        let route = if load.regulated() {
            let legal = self
                .world
                .legal_route(origin, destination, &load)
                .ok()
                .flatten();
            if let Some(open) = &open_route {
                let legal_road = legal.as_ref()?;
                if legal_road
                    .legs
                    .iter()
                    .map(|leg| leg.id)
                    .ne(open.legs.iter().map(|leg| leg.id))
                {
                    if legal_road.miles() > max_alternate_miles(open.miles()) {
                        return None;
                    }
                    miles = legal_road.miles();
                }
            }
            legal
        } else if cargo_requires_national_network(cargo.key)
            || cargo_requires_lcv_turnpike(cargo.key)
        {
            // Dispatch keeps only the lanes a set of doubles may run, so the
            // board posts the miles of the lane it will send: posting the
            // open road paid a twin load for miles it never drove.
            let options = self
                .world
                .supported_route_options(origin, destination, 3)
                .unwrap_or_default();
            let lanes = if cargo_requires_national_network(cargo.key) {
                filter_staa_doubles_routes(&options)
            } else {
                filter_lcv_turnpike_routes(&options)
            };
            let lane = lanes.into_iter().next()?;
            miles = lane.miles();
            Some(lane)
        } else {
            open_route
        };
        // Clamp to the legal gross for a stock tractor and what this freight
        // hooks: 80,000 lb for a single or STAA twin 28s, the route's
        // turnpike cap for turnpike doubles, with both trailers and the
        // converter dolly in the tare. Heavier catalog ranges exist, but a
        // dispatched load that starts illegal is a lie; the live overweight
        // check still red-lights a truck that ends up over (a heavier
        // tractor, a test load). Turnpike doubles are priced on the lanes
        // the route menu will offer, and a lane with no recorded LCV cap in
        // every state is no job at all, never an 80,000 lb one.
        let mut set = if cargo_requires_lcv_turnpike(cargo.key) {
            TrailerSet::for_cargo_between(cargo.key, self.world, origin, destination)?
        } else {
            TrailerSet::for_cargo_on_route(cargo.key, self.world, route.as_ref())?
        };
        let seasonal_weight_limit = self
            .calendar_hours
            .zip(route.as_ref())
            .and_then(|(hours, route)| strictest_on_route(route, hours))
            .map(|restriction| {
                let mut truck = TruckState::new(TruckSpecs::default());
                truck.trailer_set = set;
                set.legal_gvw_kg = seasonal_gvw_cap_kg(&truck, restriction.percent);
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
        let mult = market.map(|m| m.multiplier(cargo.key)).unwrap_or(1.0);
        let base_pay = HOOKUP_FEE + miles * rate * (1.0 + weight / 120.0);
        let direct_mult = if direct_freight {
            DIRECT_FREIGHT_PAY_MULT
        } else {
            1.0
        };
        // A fresh driver's sleeps, planned once for the team draw and the
        // stretch question below.
        let fresh_sleeps = plan_hos(miles, route.as_ref(), Some(self.world), None).sleeps;
        // A load a solo driver must sleep on the way to deliver may be booked
        // for a team: it pays more and allows no 10-hour break. Drawn from
        // the load itself, not the board's dice, so every other offer stays
        // what it was.
        let seed = load_seed(origin, destination, cargo.key, weight);
        let livestock = cargo.key == LIVESTOCK_CARGO_KEY;
        let team = !livestock && fresh_sleeps > 0 && team_load_drawn(&seed);
        // How fast the shipper needs it, drawn from the load itself too.
        // Relays stay standard, and so does a cattle run: the 28-hour limit
        // sets its deadline.
        let urgency = if self.standard_only || livestock {
            LoadUrgency::Standard
        } else {
            LoadUrgency::drawn(&seed)
        };
        let lane_rate = self.lane_rate_for(origin, destination, market);
        let pay = round_py_n(
            base_pay.max(minimum_pay_for_level(miles, level))
                * mult
                * lane_rate
                * direct_mult
                * urgency.pay_mult(),
            2,
        );
        // deadline: the honest HOS-compliant hours (driving, breaks, sleep),
        // shipper slack on top, plus a flat hour for fuel and the unexpected
        let slack_draw = self.rng.uniform(
            DEADLINE_DISPATCH_SLACK_RANGE.0,
            DEADLINE_DISPATCH_SLACK_RANGE.1,
        );
        let slack = urgency.slack(slack_draw, DEADLINE_DISPATCH_SLACK_RANGE);
        let deadline = dispatch_deadline_hours_for_mode(
            miles,
            slack,
            route.as_ref(),
            Some(self.world),
            self.hos.as_ref(),
            &self.hos_mode,
        ) * self.dispatch_profile(carrier_key).deadline_slack;
        // Speak the stretch when the driver's current clock forces a sleep a
        // fresh clock would not have needed -- the long number is the law.
        let (covers_rest, covers_restart, rest_canadian) = match &self.hos {
            Some(hos) => {
                let plan = plan_hos_for_mode(
                    miles,
                    route.as_ref(),
                    Some(self.world),
                    Some(hos),
                    &self.hos_mode,
                );
                (
                    plan.sleeps > fresh_sleeps,
                    plan.restarts > 0,
                    plan.eight_hour_nights(),
                )
            }
            None => (false, false, false),
        };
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
        job.deadline_covers_rest = covers_rest;
        job.deadline_rest_canadian = covers_rest && rest_canadian;
        job.deadline_covers_restart = covers_restart;
        job.urgency = urgency;
        job.origin_spoken = self.world.spoken_city(origin, Some(true));
        job.destination_spoken = self.world.spoken_city(destination, Some(true));
        if livestock {
            // The 28-hour limit plans a cattle run, not the dice: a run that
            // would not arrive inside it after one full 10-hour rest is no
            // load at all, so no cattle load is long enough for a team.
            if !self.plan_cattle_run(
                &mut job,
                route.as_ref(),
                origin_facility,
                destination_facility,
                slack,
                carrier_key,
            ) {
                return None;
            }
        } else if team {
            job.team = true;
            job.deadline_covers_rest = false;
            job.deadline_covers_restart = false;
            job.pay = round_py_n(job.pay * TEAM_LOAD_PAY_MULT, 2);
            let carrier_slack = self.dispatch_profile(carrier_key).deadline_slack;
            job.deadline_game_h = round_py_n(
                team_load_deadline_hours(miles, slack, carrier_slack, route.as_ref(), self.world),
                1,
            );
        }
        job.seasonal_weight_limit = seasonal_weight_limit;
        job.hazmat = material;
        Some(job)
    }
}

/// The first destination in the spread, from `slot` on and wrapping round,
/// that `fits` the load: its lane may carry the freight and the town has a
/// receiver for it. A town that does not fit is stepped past, never a
/// reason to drop the load.
pub(crate) fn step_past(
    cycle: &[Candidate],
    slot: usize,
    mut fits: impl FnMut(&Candidate) -> bool,
) -> Option<&Candidate> {
    (0..cycle.len())
        .map(|step| &cycle[(slot + step) % cycle.len()])
        .find(|c| fits(c))
}

/// Initial compass bearing from `a` to `b`, in degrees from north, for
/// `(lat, lon)` pairs in degrees.
fn bearing_deg(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (lat1, lon1) = (a.0.to_radians(), a.1.to_radians());
    let (lat2, lon2) = (b.0.to_radians(), b.1.to_radians());
    let dlon = lon2 - lon1;
    let y = dlon.sin() * lat2.cos();
    let x = lat1.cos() * lat2.sin() - lat1.sin() * lat2.cos() * dlon.cos();
    y.atan2(x).to_degrees().rem_euclid(360.0)
}

/// How far a truck that drove `from` to `here` turns to head for `to`: 0
/// straight on, 90 a right angle either way, 180 straight back.
pub fn turn_angle_deg(from: (f64, f64), here: (f64, f64), to: (f64, f64)) -> f64 {
    let arrived = bearing_deg(from, here);
    let leaving = bearing_deg(here, to);
    let diff = (leaving - arrived).rem_euclid(360.0);
    if diff > 180.0 {
        360.0 - diff
    } else {
        diff
    }
}
