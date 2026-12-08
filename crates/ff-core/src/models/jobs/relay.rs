//! Dispatch relaying a load from a nearby city when the board here is thin.
//!
//! A dispatcher never sends a truck empty for its own sake. A company driver
//! deadheads because the carrier has a load waiting at a shipper in another
//! town, and the empty miles are the first leg of that assignment. So when
//! the board in the driver's city comes up short -- too few loads they can
//! take, or pay well under what the next town over is offering -- dispatch
//! looks at the boards of the nearest freight towns, picks the load that
//! pays best for the hours it takes including the deadhead, and offers THAT:
//! one assignment, deadhead paid at the empty-mile rate, then the loaded run.
//!
//! Everything here is deterministic from the board's own seed, so the same
//! board relays the same load every time it is reopened.

use crate::data::ferries::{FerryData, FerryRoute};
use crate::data::world::World;
use crate::models::market::Market;
use crate::music::crc32;
use crate::pyfmt::round_py_n;
use crate::sim::ferry::{
    fare_for, next_sailing, port_zone, truck_length_ft, FerryClock, FerryPassage,
};

use super::board::{reachable_cities, Candidate, JobBoard, OfferOptions};
use super::cargo_type;
use super::deadline::{required_hours, route_drive_hours};
use super::ferry_lane::FerryLoad;
use super::{assigned_reposition_pay, make_reposition_job, Job, MIN_JOB_DISTANCE_MI};

/// Fewer loads than this that the driver can actually take, and the board
/// is thin. Three is the smallest board that still reads as a choice.
pub const THIN_BOARD_LOADS: usize = 3;
/// The board is also thin when its best load, per hour of driving, pays
/// less than this share of the best load a relay would bring: dispatch does
/// not leave a truck earning four-fifths of what the next town pays.
pub const RELAY_RATE_RATIO: f64 = 0.8;
/// A town is also thin when a market within a relay's range has this many
/// times its freight (shippers and receivers on the map). On this map every
/// board fills its rows and pays by the same model, so the shape of the
/// freight around a town is what tells a Tonopah from a Reno: 52 of the
/// 624 towns sit beside a market with twice their freight (probed
/// 2026-09-12), the desert and small-farm towns a carrier really does route
/// its trucks out of.
pub const THIN_MARKET_RATIO: usize = 2;
/// How many of the nearest freight towns dispatch looks at.
pub const RELAY_CANDIDATE_CITIES: usize = 3;
/// How far a relay's deadhead may run, by career level. A working day's
/// empty miles (400) is the most a carrier will eat to reposition a seasoned
/// truck; a new driver is kept close to home. A level-1 driver was relayed
/// about 300 empty miles from North Carolina to Virginia under the old flat
/// 400 (player report, 2026-10-15). Tunable.
pub const RELAY_RANGE_L1_MI: f64 = 75.0;
pub const RELAY_RANGE_L2_MI: f64 = 125.0;
pub const RELAY_RANGE_L3_MI: f64 = 200.0;
pub const RELAY_RANGE_L4_MI: f64 = 300.0;
/// Level 5 and up.
pub const RELAY_RANGE_MI: f64 = 400.0;
/// A relay's deadhead may be at most this share of its loaded miles: no
/// carrier sends a truck 75 miles empty for a 100-mile load.
pub const RELAY_DEADHEAD_LOAD_SHARE: f64 = 0.25;

/// The longest deadhead a relay may give a driver at `level`.
pub fn relay_range_mi(level: i64) -> f64 {
    match level {
        ..=1 => RELAY_RANGE_L1_MI,
        2 => RELAY_RANGE_L2_MI,
        3 => RELAY_RANGE_L3_MI,
        4 => RELAY_RANGE_L4_MI,
        _ => RELAY_RANGE_MI,
    }
}

/// Whether a deadhead of `deadhead_mi` is in proportion to a load of
/// `loaded_mi` (`RELAY_DEADHEAD_LOAD_SHARE`).
pub fn deadhead_fits_load(deadhead_mi: f64, loaded_mi: f64) -> bool {
    deadhead_mi <= RELAY_DEADHEAD_LOAD_SHARE * loaded_mi
}

/// What dispatch asks for when it weighs a relay.
pub struct RelayRequest<'a> {
    /// The city the truck is parked in (any spelling the world resolves).
    pub here: &'a str,
    pub endorsements: &'a [&'a str],
    pub level: i64,
    pub market: Option<&'a Market>,
    pub carrier_key: Option<&'a str>,
    pub direct_freight: bool,
    /// The board's own seed; the candidate boards draw from it.
    pub seed: i64,
    /// The driver's own answer to the lane law (`Profile::lane_authority`);
    /// `None` asks the carrier key.
    pub lane_authority: Option<crate::models::jobs::cross_border::LaneAuthority>,
}

impl RelayRequest<'_> {
    /// Whether the carrier may send the truck from `here` to `town`: the
    /// lane table, empty or loaded, so a carrier without the authority
    /// never deadheads through the other country for a relay.
    fn may_run(&self, world: &World, here: &str, town: &str) -> bool {
        let carrier = match self.carrier_key {
            Some(key) if !key.is_empty() => key,
            _ => crate::models::start_options::DEFAULT_START_KEY,
        };
        JobBoard::new(world, Some(0), None)
            .with_lane_authority(self.lane_authority)
            .carrier_may_haul(carrier, here, town)
    }
}

/// A load relayed from a nearby city, its deadhead priced and timed.
#[derive(Debug, Clone, PartialEq)]
pub struct RelayLoad {
    /// The load as the board shows it: pay includes the deadhead at the
    /// empty-mile rate; the deadline does not, since the delivery clock
    /// starts at the shipper.
    pub job: Job,
    pub deadhead_mi: f64,
    pub deadhead_h: f64,
    pub deadhead_pay: f64,
    /// Dollars per hour of driving, deadhead included.
    pub rate_per_h: f64,
}

/// Whether the driver could take this load at all: real freight, and every
/// credential it needs in hand.
pub fn usable<S: AsRef<str>>(job: &Job, endorsements: &[S]) -> bool {
    !job.bobtail && job.cargo.missing_credentials(endorsements).is_empty()
}

/// Dollars per hour of driving a load pays, with `extra_pay` earned over
/// `extra_h` more hours folded in (the deadhead). Zero when the hours are.
pub fn load_rate_per_hour(job: &Job, world: &World, extra_pay: f64, extra_h: f64) -> f64 {
    let route = world
        .supported_route(&job.origin, &job.destination, None)
        .ok()
        .flatten();
    let hours = required_hours(job.distance_mi, route.as_ref(), Some(world), None) + extra_h;
    if hours <= 0.0 {
        return 0.0;
    }
    (job.pay + extra_pay) / hours
}

/// How much freight a town has: the shippers and receivers on its map.
pub fn freight_density(world: &World, city_key: &str) -> usize {
    world.city(city_key).map(|c| c.locations.len()).unwrap_or(0)
}

/// The towns a relay draws from: the nearest freight towns within the
/// level's range (`relay_range_mi`), the thicker freight of equals first.
/// Nearest first, not thickest: a dispatcher fills a thin board from the
/// next town over, and ranking by freight let a big market at the edge of
/// the range beat every closer town (the 300-mile North Carolina deadhead).
fn relay_towns<'a>(
    world: &World,
    here: &str,
    nearby: &'a [Candidate],
    level: i64,
) -> Vec<&'a Candidate> {
    let range = relay_range_mi(level);
    let density = |key: &str| freight_density(world, key);
    let mut towns: Vec<&Candidate> = nearby
        .iter()
        .filter(|(city, miles, _)| {
            city != here && *miles >= MIN_JOB_DISTANCE_MI && *miles <= range && density(city) > 0
        })
        .collect();
    towns.sort_by(|a, b| a.1.total_cmp(&b.1).then(density(&b.0).cmp(&density(&a.0))));
    towns.truncate(RELAY_CANDIDATE_CITIES);
    towns
}

/// Work out ahead what opening a company board in `city` will ask the world
/// for -- a route to every city, then the same from each relay town -- so the
/// board opens on warm caches. Meant for a background thread: it only fills
/// the shared route and candidate caches. The first board in a new city
/// used to compute all of it on Enter (2026-09-28).
pub fn warm_dispatch_routes(world: &World, city: &str) {
    // Every level's towns are a subset of the widest range's.
    let here = world.resolve_city_key(city);
    let mut nearby = reachable_cities(world, &here);
    nearby.sort_by(|a, b| a.1.total_cmp(&b.1));
    for (town, _, _) in relay_towns(world, &here, &nearby, i64::MAX) {
        let _ = world.supported_route(&here, town, None);
        let _ = reachable_cities(world, town);
    }
}

/// The best load a relay would bring, or None when the boards nearby hold
/// nothing the driver can take. `nearby` is every reachable city with its
/// route miles, as the board computes them.
pub fn best_relay(
    world: &World,
    request: &RelayRequest<'_>,
    nearby: &[Candidate],
) -> Option<RelayLoad> {
    let here = world.resolve_city_key(request.here);
    let mut best: Option<RelayLoad> = None;
    for (city, _, _) in relay_towns(world, &here, nearby, request.level) {
        if !request.may_run(world, &here, city) {
            continue;
        }
        let Some(deadhead) = world.supported_route(&here, city, None).ok().flatten() else {
            continue;
        };
        let deadhead_mi = round_py_n(deadhead.miles(), 1);
        // The road miles can run past the candidate's own figure.
        if deadhead_mi > relay_range_mi(request.level) {
            continue;
        }
        let deadhead_h = route_drive_hours(Some(&deadhead), 0.0, Some(world));
        let deadhead_pay = assigned_reposition_pay(deadhead_mi, request.carrier_key);
        let seed = request.seed ^ i64::from(crc32(city.as_bytes()));
        let mut board = JobBoard::new(world, Some(seed), None);
        board.standard_only = true;
        let offers = board.offers(
            city,
            request.endorsements,
            OfferOptions {
                count: THIN_BOARD_LOADS,
                level: request.level,
                market: request.market,
                carrier_key: request.carrier_key,
                direct_freight: request.direct_freight,
                came_from: None,
                lane_authority: request.lane_authority,
                ..OfferOptions::default()
            },
        );
        for job in offers {
            // Only in proportion to the load. No fallback past this: a load
            // that can't carry its deadhead isn't relayed, and the driver
            // keeps the local board, which always has its own rows.
            if !usable(&job, request.endorsements)
                || !deadhead_fits_load(deadhead_mi, job.distance_mi)
            {
                continue;
            }
            let rate_per_h = load_rate_per_hour(&job, world, deadhead_pay, deadhead_h);
            if best.as_ref().is_some_and(|b| b.rate_per_h >= rate_per_h) {
                continue;
            }
            best = Some(RelayLoad {
                job,
                deadhead_mi,
                deadhead_h,
                deadhead_pay,
                rate_per_h,
            });
        }
    }
    best
}

/// Dispatch's decision: the load to relay onto a thin local board, or None
/// when the board here is good enough. `local` is the board as generated
/// for this city.
pub fn relay_load(
    world: &World,
    request: &RelayRequest<'_>,
    local: &[Job],
    nearby: &[Candidate],
) -> Option<RelayLoad> {
    let usable_local: Vec<&Job> = local
        .iter()
        .filter(|job| usable(job, request.endorsements))
        .collect();
    let best_local_rate = usable_local
        .iter()
        .map(|job| load_rate_per_hour(job, world, 0.0, 0.0))
        .fold(0.0, f64::max);
    let mut relay = best_relay(world, request, nearby)?;
    let here = world.resolve_city_key(request.here);
    let here_density = freight_density(world, &here);
    let range = relay_range_mi(request.level);
    let market_density = nearby
        .iter()
        .filter(|(city, miles, _)| {
            *city != here && *miles >= MIN_JOB_DISTANCE_MI && *miles <= range
        })
        .map(|(city, _, _)| freight_density(world, city))
        .max()
        .unwrap_or(0);
    let thin = usable_local.len() < THIN_BOARD_LOADS
        || best_local_rate < RELAY_RATE_RATIO * relay.rate_per_h
        || market_density >= here_density * THIN_MARKET_RATIO;
    if !thin {
        return None;
    }
    // The deadhead is part of the assignment: paid at the empty-mile rate.
    // Not added to the deadline: the delivery clock starts at the shipper,
    // so its hours there were a free extension on the loaded run
    // (2026-09-28). The board's hours fit and the departure check already
    // count the deadhead.
    relay.job.pay = round_py_n(relay.job.pay + relay.deadhead_pay, 2);
    relay.job.relay_deadhead_pay = relay.deadhead_pay;
    Some(relay)
}

/// The carrier's answer to a board with nothing on it: when the driver's
/// city has no load and no relay, dispatch sends the truck empty to the
/// nearest city whose own board has a load this driver can take, as a
/// carrier-assigned reposition paid at the empty-mile rate. A town that
/// receives freight but ships none (the Alaska Highway towns before a
/// shipper is surveyed) would otherwise leave a company driver parked for
/// good. Nearest by road; the destination's board is drawn the way a relay
/// town's is, so it respects the carrier's lanes and cabotage. None only
/// when no reachable city has a load for the driver.
pub fn fallback_reposition(
    world: &World,
    request: &RelayRequest<'_>,
    nearby: &[Candidate],
) -> Option<Job> {
    let here = world.resolve_city_key(request.here);
    let ships = |key: &str| {
        world.city(key).is_ok_and(|city| {
            city.locations
                .iter()
                .any(|loc| !JobBoard::cargo_for_location(loc, "ships", None).is_empty())
        })
    };
    let mut towns: Vec<&Candidate> = nearby
        .iter()
        .filter(|(city, miles, _)| *city != here && *miles > 0.0)
        .collect();
    towns.sort_by(|a, b| a.1.total_cmp(&b.1));
    for (city, _, _) in towns {
        if !ships(city) || !request.may_run(world, &here, city) {
            continue;
        }
        if has_load(world, request, city) {
            return make_reposition_job(world, &here, city, true, request.carrier_key);
        }
    }
    None
}

/// Whether the board a driver would find in `city` has a load they can
/// take: drawn the way a relay town's board is.
fn has_load(world: &World, request: &RelayRequest<'_>, city: &str) -> bool {
    let seed = request.seed ^ i64::from(crc32(city.as_bytes()));
    let mut board = JobBoard::new(world, Some(seed), None);
    board.standard_only = true;
    board
        .offers(
            city,
            request.endorsements,
            OfferOptions {
                count: THIN_BOARD_LOADS,
                level: request.level,
                market: request.market,
                carrier_key: request.carrier_key,
                direct_freight: request.direct_freight,
                came_from: None,
                lane_authority: request.lane_authority,
                ..OfferOptions::default()
            },
        )
        .iter()
        .any(|job| usable(job, request.endorsements))
}

/// [`fallback_reposition`] across the water: when no town by road has a
/// load for the driver and their city is a ferry port, the carrier sends
/// the truck empty on the ship to a far port whose board has a load for
/// them. Only routes whose ships take a loaded truck count
/// (`ferry_lane::route_carries_loads`), read from `data/ferries.json`. With
/// more than one, the shortest crossing wins and the soonest sailing (at
/// `when`, career hours and the calendar the timetable is read on) breaks a
/// tie. The carrier pays the fare; the driver drives no miles, so the
/// assigned reposition pays nothing. The sailing is booked where the board
/// knows the clock (`FerryLoad::rebook_from`).
pub fn ferry_reposition(
    world: &World,
    request: &RelayRequest<'_>,
    data: &FerryData,
    when: (f64, FerryClock),
) -> Option<Job> {
    let here = world.resolve_city_key(request.here);
    let loaded = data.load_limits.loaded_length_ft.value;
    // The truck crosses empty, so the soonest sailing is the first that
    // takes the tractor alone.
    let empty_ft = truck_length_ft(data, "", false);
    let mut choices: Vec<(u32, f64, &FerryRoute)> = data
        .routes_from(&here)
        .into_iter()
        .filter(|route| super::ferry_lane::route_carries_loads(data, route))
        .filter_map(|route| {
            let crossing = FerryData::shortest_crossing_minutes(route, loaded)?;
            let zone = port_zone(world, data, &route.from);
            let soonest = next_sailing(route, zone, when.0, when.1, empty_ft)
                .map_or(f64::INFINITY, |s| s.departs_h);
            Some((crossing, soonest, route))
        })
        .collect();
    choices.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    for (_, _, route) in choices {
        let (Some(from), Some(to)) = (data.port(&route.from), data.port(&route.to)) else {
            continue;
        };
        if to.city == here || !has_load(world, request, &to.city) {
            continue;
        }
        let fare = fare_for(route, empty_ft).unwrap_or(0.0);
        let mut job = Job::new(
            cargo_type("general").expect("general freight is on the catalog"),
            0.0,
            &here,
            "company yard",
            &to.city,
            0.0,
            0.0,
            24.0,
        );
        job.origin_type = "company_yard".to_string();
        job.destination_location = to.terminal.clone();
        job.destination_type = super::ferry_lane::FERRY_TERMINAL_TYPE.to_string();
        job.bobtail = true;
        job.assigned = true;
        job.origin_spoken = world.spoken_city(&here, Some(true));
        job.destination_spoken = world.spoken_city(&to.city, Some(true));
        job.ferry = Some(FerryLoad {
            from: route.from.clone(),
            to: route.to.clone(),
            depart_city: from.city.clone(),
            arrive_city: to.city.clone(),
            to_port_mi: 0.0,
            from_port_mi: 0.0,
            fare_usd: fare,
            after_road_h: 0.0,
            to_port_h: 0.0,
            passage: FerryPassage::None,
            final_stop: None,
            empty: true,
            to_port_cities: Vec::new(),
        });
        return Some(job);
    }
    None
}

/// Whether an owner-operator in a ferry port may board for the far port
/// with less cash than the fare (director's ruling 3): their board holds no
/// load they can take, the bobtail row has no town, and the ship goes to a
/// town whose board has a load for them, the same test the ferry relay
/// makes. The fare then runs the balance below zero, as a toll does.
pub fn may_board_on_debt(
    world: &World,
    request: &RelayRequest<'_>,
    data: &FerryData,
    board: &[Job],
    bobtail_towns: usize,
    to_code: &str,
) -> bool {
    if bobtail_towns > 0 || board.iter().any(|job| usable(job, request.endorsements)) {
        return false;
    }
    let here = world.resolve_city_key(request.here);
    let Some(to) = data.port(to_code) else {
        return false;
    };
    data.routes_from(&here)
        .iter()
        .any(|route| route.to == to_code)
        && to.city != here
        && has_load(world, request, &to.city)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::world::get_world;

    fn nearby(world: &World, here: &str) -> Vec<Candidate> {
        let here = world.resolve_city_key(here);
        let mut out = Vec::new();
        for dest in world.city_names() {
            if dest == here {
                continue;
            }
            if let Ok(Some(route)) = world.supported_route(&here, &dest, None) {
                out.push((dest, route.miles(), route.legs.len()));
            }
        }
        out
    }

    fn request<'a>(here: &'a str, endorsements: &'a [&'a str]) -> RelayRequest<'a> {
        RelayRequest {
            here,
            endorsements,
            level: 3,
            market: None,
            carrier_key: None,
            direct_freight: false,
            seed: 7,
            lane_authority: None,
        }
    }

    #[test]
    fn test_an_empty_board_relays_a_paid_deadhead_to_a_nearby_load() {
        let world = get_world();
        let endorsements: [&str; 0] = [];
        let request = request("Sherman", &endorsements);
        let nearby = nearby(world, "Sherman");
        let relay = relay_load(world, &request, &[], &nearby).expect("a load within range");
        let here = world.resolve_city_key("Sherman");
        assert_ne!(world.resolve_city_key(&relay.job.origin), here);
        assert!(relay.deadhead_mi >= MIN_JOB_DISTANCE_MI);
        assert!(relay.deadhead_mi <= relay_range_mi(request.level));
        assert!(deadhead_fits_load(relay.deadhead_mi, relay.job.distance_mi));
        assert!(relay.deadhead_pay > 0.0);
        assert!(relay.deadhead_h > 0.0);
        assert!(!relay.job.bobtail);
        // The same board relays the same load.
        let again = relay_load(world, &request, &[], &nearby).expect("deterministic");
        assert_eq!(again.job.origin, relay.job.origin);
        assert_eq!(again.job.destination, relay.job.destination);
        assert_eq!(again.job.pay, relay.job.pay);
    }

    #[test]
    fn local_relay_pays_for_the_empty_move_after_reload() {
        use crate::models::business::company_driver_pay;
        use crate::models::jobs::{job_from_payload, job_payload};
        let world = get_world();
        let mut request = request("Joliet", &[]);
        request.carrier_key = Some("des_plaines_cartage");
        let relay = relay_load(world, &request, &[], &nearby(world, "Joliet"))
            .expect("local relay available");
        let job = job_from_payload(&job_payload(&relay.job)).unwrap();
        assert_eq!(relay.deadhead_pay, 126.0);
        assert_eq!(
            company_driver_pay(&job, job.pay, true, request.carrier_key, None, None),
            342.30
        );
    }

    #[test]
    fn test_a_full_board_paying_well_is_left_alone() {
        let world = get_world();
        let endorsements: [&str; 0] = [];
        let request = request("Sherman", &endorsements);
        let nearby = nearby(world, "Sherman");
        let relay = best_relay(world, &request, &nearby).expect("a relay exists to compare");
        // Three local loads the driver can take, each paying far more per
        // hour than the best relay: no reason to send anyone anywhere.
        let mut rich = relay.job.clone();
        rich.origin = world.resolve_city_key("Sherman");
        rich.pay = relay.job.pay * 4.0;
        let local = vec![rich.clone(), rich.clone(), rich];
        assert!(relay_load(world, &request, &local, &nearby).is_none());
        // Two loads, however rich, is a thin board.
        let local = vec![local[0].clone(), local[1].clone()];
        assert!(relay_load(world, &request, &local, &nearby).is_some());
    }

    #[test]
    fn test_a_board_paying_far_under_the_next_town_is_thin() {
        let world = get_world();
        let endorsements: [&str; 0] = [];
        let request = request("Sherman", &endorsements);
        let nearby = nearby(world, "Sherman");
        let relay = best_relay(world, &request, &nearby).expect("a relay exists to compare");
        let mut poor = relay.job.clone();
        poor.origin = world.resolve_city_key("Sherman");
        poor.pay = relay.job.pay * 0.2;
        let local = vec![poor.clone(), poor.clone(), poor.clone(), poor];
        let chosen = relay_load(world, &request, &local, &nearby).expect("the poor board relays");
        assert!(chosen.job.pay > relay.job.pay, "the deadhead is paid");
        // The delivery clock starts at the shipper: the deadhead's hours are
        // not the loaded run's to spend.
        assert_eq!(chosen.job.deadline_game_h, relay.job.deadline_game_h);
    }

    #[test]
    fn test_a_small_town_beside_a_big_market_relays_even_off_a_full_board() {
        // Tonopah, Nevada: a thin town with Reno's and Las Vegas's markets
        // within a day's deadhead. A full, well-paid local board does not
        // keep a carrier's truck there. The load comes from the nearest
        // towns, nearest first: since the roads to Bishop and Austin were
        // built (2026-11-22) those are Bishop, Austin and Mammoth Lakes,
        // not the market that made the board thin.
        let world = get_world();
        let endorsements: [&str; 0] = [];
        // A seasoned driver: Reno and Las Vegas are over 200 miles out.
        let mut request = request("Tonopah", &endorsements);
        request.level = 5;
        let nearby = nearby(world, "Tonopah");
        let relay = best_relay(world, &request, &nearby).expect("a market in range");
        let mut rich = relay.job.clone();
        rich.origin = world.resolve_city_key("Tonopah");
        rich.pay = relay.job.pay * 4.0;
        let local = vec![rich.clone(), rich.clone(), rich.clone(), rich];
        let chosen = relay_load(world, &request, &local, &nearby).expect("Tonopah relays");
        assert!(
            ["bishop_ca_us", "austin_nv_us", "mammoth_lakes_ca_us"]
                .contains(&chosen.job.origin.as_str()),
            "relayed from {}",
            chosen.job.origin
        );
        // Chicago is nobody's thin market: the same full board stays put.
        let chicago = self::request("Chicago", &endorsements);
        let around_chicago = self::nearby(world, "Chicago");
        let relay =
            best_relay(world, &chicago, &around_chicago).expect("a relay exists to compare");
        let mut rich = relay.job.clone();
        rich.origin = world.resolve_city_key("Chicago");
        rich.pay = relay.job.pay * 4.0;
        let local = vec![rich.clone(), rich.clone(), rich.clone(), rich];
        assert!(relay_load(world, &chicago, &local, &around_chicago).is_none());
    }

    #[test]
    fn test_nothing_nearby_means_no_relay() {
        let world = get_world();
        let endorsements: [&str; 0] = [];
        let request = request("Sherman", &endorsements);
        assert!(relay_load(world, &request, &[], &[]).is_none());
    }

    #[test]
    fn test_relay_range_grows_with_level() {
        assert_eq!(relay_range_mi(1), 75.0);
        assert_eq!(relay_range_mi(2), 125.0);
        assert_eq!(relay_range_mi(3), 200.0);
        assert_eq!(relay_range_mi(4), 300.0);
        assert_eq!(relay_range_mi(5), 400.0);
        assert_eq!(relay_range_mi(9), 400.0);
    }

    #[test]
    #[cfg_attr(
        not(feature = "slow-tests"),
        ignore = "sweep: a relay from every North Carolina town"
    )]
    fn test_a_level_1_relay_from_north_carolina_stays_close() {
        let world = get_world();
        let endorsements: [&str; 0] = [];
        let mut checked = 0;
        for here in world.city_names() {
            if world.city(&here).map(|c| c.state.as_str()) != Ok("North Carolina") {
                continue;
            }
            let mut request = request(&here, &endorsements);
            request.level = 1;
            let around = nearby(world, &here);
            if let Some(relay) = relay_load(world, &request, &[], &around) {
                checked += 1;
                assert!(
                    relay.deadhead_mi <= RELAY_RANGE_L1_MI,
                    "{here}: {}",
                    relay.deadhead_mi
                );
                assert!(
                    deadhead_fits_load(relay.deadhead_mi, relay.job.distance_mi),
                    "{here}"
                );
            }
        }
        assert!(checked > 0, "some North Carolina town relays at level 1");
    }

    #[test]
    fn test_a_short_load_cannot_carry_a_long_deadhead() {
        assert!(deadhead_fits_load(50.0, 200.0));
        assert!(!deadhead_fits_load(50.0, 100.0));
        // On a real board: every relay's load is at least four times its
        // deadhead, so no short load rides a long empty leg.
        let world = get_world();
        let endorsements: [&str; 0] = [];
        for (here, level) in [("Sherman", 3), ("Tonopah", 5), ("Sherman", 1)] {
            let mut request = request(here, &endorsements);
            request.level = level;
            let around = nearby(world, here);
            if let Some(relay) = best_relay(world, &request, &around) {
                assert!(
                    relay.job.distance_mi >= 4.0 * relay.deadhead_mi,
                    "{here} L{level}"
                );
            }
        }
    }
}
