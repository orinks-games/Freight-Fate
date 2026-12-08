//! Geographic freight weighting, directional lane pricing, planned
//! two-load tours, and tomorrow-morning pickup windows on `JobBoard`.

use sha2::{Digest, Sha256};

use crate::data::world::{air_miles, World};
use crate::data::world_models::City;
use crate::models::carrier_home::truck_is_away;
use crate::models::freight_geography;
use crate::models::jobs::{Job, JobBoard, OfferOptions, MIN_JOB_DISTANCE_MI};
use crate::models::market::Market;
use crate::models::trailers::compatible_with_programs;
use crate::sim::livestock::LIVESTOCK_CARGO_KEY;
use crate::sim::timezones::{city_zone, to_local};

/// Local hour from which afternoon/evening boards may post a next-morning pickup.
const AFTERNOON_READY_MIN_HOUR: f64 = 14.0;
/// Morning local hour (7:00 AM) for a tomorrow-morning pickup window.
const MORNING_PICKUP_LOCAL_HOUR: f64 = 7.0;
/// Minimum level at which dispatch starts offering planned two-load tours.
const TOUR_MIN_LEVEL: i64 = 3;

fn deterministic_roll(tag: &[u8], parts: &[&str], modulo: u64) -> u64 {
    let mut hasher = Sha256::new();
    hasher.update(tag);
    for part in parts {
        hasher.update(b":");
        hasher.update(part.as_bytes());
    }
    let digest = hasher.finalize();
    let raw = u64::from_le_bytes(digest[..8].try_into().unwrap_or([0; 8]));
    raw % modulo.max(1)
}

impl<'w> JobBoard<'w> {
    pub(super) fn apply_offer_options(&mut self, opts: &OfferOptions<'_>) {
        self.enforce_run_band = opts.carrier_key.is_some_and(|key| !key.is_empty());
        if opts.lane_authority.is_some() {
            self.lane_authority = opts.lane_authority;
        }
        if opts.calendar_hours != 0.0 {
            self.calendar_hours = Some(opts.calendar_hours);
        }
        if let Some(market) = opts.market {
            self.market_seed = Some(market.seed as u64);
            self.market_day = Some(market.day);
        } else {
            if opts.market_seed != 0 {
                self.market_seed = Some(opts.market_seed);
            }
            if opts.market_day != 0 {
                self.market_day = Some(opts.market_day);
            }
        }
        // A home set with `with_home_city` came from
        // `home_base::home_time_target` and stands. Otherwise the terminal
        // comes first, the same order as that function, so the board and
        // the homeward line never steer to two different homes.
        if self.home_city.is_none() {
            let raw = if !opts.home_terminal_city.trim().is_empty() {
                opts.home_terminal_city
            } else {
                opts.home_city
            };
            let key = self.world.resolve_city_key(raw);
            if !raw.trim().is_empty() && !key.is_empty() {
                self.home_city = Some(key);
            }
        }
        if !opts.hos_mode.trim().is_empty() {
            self.hos_mode = opts.hos_mode.to_string();
        }
        if opts.force_tour_offer {
            self.force_tour_offer = true;
        }
        let goal_raw = opts.destination_goal.trim();
        if !goal_raw.is_empty() {
            let key = self.world.resolve_city_key(goal_raw);
            if self.world.cities.contains_key(&key) {
                self.destination_goal = Some(key);
            }
        }
    }

    fn geography_enabled(&self, market: Option<&Market>) -> bool {
        market.is_some() || self.market_seed.is_some() || self.calendar_hours.is_some()
    }

    fn homeward_steering_active(&self) -> bool {
        if crate::sim::hos::limits(&self.hos_mode).is_none() {
            return false;
        }
        let Some(hos) = &self.hos else {
            return false;
        };
        if self.hos_mode == "realistic" {
            hos.cycle_remaining_min("realistic")
                .is_some_and(|rem| rem <= crate::sim::hos::CYCLE_SPEAK_MIN)
        } else {
            // Away/wind-down window under relaxed HOS: worked 36+ hours since restart.
            hos.cycle_used_min() >= 36.0 * 60.0
        }
    }
}

/// Compute heading progress `(ends_at_target, progress_fraction)` from
/// `origin` to `destination` relative to `target_raw` using great-circle
/// air miles. `progress_fraction` is in `[0.0, 1.0]` (`1.0` when delivering
/// directly to the target, or `(d_orig - d_dest) / d_orig` when closing at
/// least 25 air miles toward it).
pub fn city_heading_progress(
    world: &World,
    origin: &str,
    destination: &str,
    target_raw: &str,
) -> (bool, f64) {
    let target_trimmed = target_raw.trim();
    if target_trimmed.is_empty() {
        return (false, 0.0);
    }
    let target_key = world.resolve_city_key(target_trimmed);
    let origin_key = world.resolve_city_key(origin);
    if origin_key == target_key {
        return (false, 0.0);
    }
    let dest_key = world.resolve_city_key(destination);
    if dest_key == target_key {
        return (true, 1.0);
    }
    let (Some(target_c), Some(orig_c), Some(dest_c)) = (
        world.cities.get(&target_key),
        world.cities.get(&origin_key),
        world.cities.get(&dest_key),
    ) else {
        return (false, 0.0);
    };
    let d_orig = air_miles(orig_c.lat, orig_c.lon, target_c.lat, target_c.lon);
    let d_dest = air_miles(dest_c.lat, dest_c.lon, target_c.lat, target_c.lon);
    if d_orig > 1.0 && d_orig - d_dest >= 25.0 {
        let progress = ((d_orig - d_dest) / d_orig).clamp(0.0, 1.0);
        (false, progress)
    } else {
        (false, 0.0)
    }
}

impl<'a> JobBoard<'a> {
    /// Boost destination draw up to ~2.5x when steering toward home is active
    /// and `destination` brings the truck materially closer to home.
    pub(crate) fn homeward_draw_weight(&self, origin: &str, destination: &str) -> f64 {
        if !self.homeward_steering_active() {
            return 1.0;
        }
        let Some(home_raw) = self.home_city.as_deref() else {
            return 1.0;
        };
        let (ends_at, progress) = city_heading_progress(self.world, origin, destination, home_raw);
        if ends_at {
            2.5
        } else if progress > 0.0 {
            1.0 + 1.5 * progress
        } else {
            1.0
        }
    }

    pub(crate) fn destination_goal_draw_weight(&self, origin: &str, destination: &str) -> f64 {
        let Some(goal_raw) = self.destination_goal.as_deref() else {
            return 1.0;
        };
        let (ends_at, progress) = city_heading_progress(self.world, origin, destination, goal_raw);
        if ends_at {
            3.5
        } else if progress > 0.0 {
            1.0 + 2.0 * progress
        } else {
            1.0
        }
    }

    /// Regional outbound balance weight for `destination` from
    /// [`freight_geography::destination_draw_weight`].
    pub(crate) fn destination_geo_weight(&self, destination: &str) -> f64 {
        if !self.geography_enabled(None) {
            return 1.0;
        }
        let Some(dest_city) = self.world.cities.get(destination) else {
            return 1.0;
        };
        let doy =
            freight_geography::day_of_year_from_calendar_hours(self.calendar_hours.unwrap_or(0.0));
        let (seed, mday) = (self.market_seed.unwrap_or(0), self.market_day.unwrap_or(0));
        freight_geography::destination_draw_weight(&dest_city.region, doy, seed, mday)
    }

    /// Directional lane rate multiplier from `origin` to `destination` via
    /// [`freight_geography::lane_rate_multiplier`].
    pub(crate) fn lane_rate_for(
        &self,
        origin: &str,
        destination: &str,
        market: Option<&Market>,
    ) -> f64 {
        if !self.geography_enabled(market) {
            return 1.0;
        }
        let origin_region = self
            .world
            .cities
            .get(origin)
            .map(|c| c.region.as_str())
            .unwrap_or("");
        let dest_region = self
            .world
            .cities
            .get(destination)
            .map(|c| c.region.as_str())
            .unwrap_or("");
        if origin_region.is_empty() || dest_region.is_empty() {
            return 1.0;
        }
        let doy =
            freight_geography::day_of_year_from_calendar_hours(self.calendar_hours.unwrap_or(0.0));
        let (seed, mday) = market
            .map(|m| (m.seed as u64, m.day))
            .unwrap_or_else(|| (self.market_seed.unwrap_or(0), self.market_day.unwrap_or(0)));
        freight_geography::lane_rate_multiplier(origin_region, dest_region, doy, seed, mday)
    }

    /// Post-shuffle Option C planning passes: never touches `self.rng`, so
    /// existing seeded draws stay invariant.
    pub(super) fn plan_board_options<S: AsRef<str>>(
        &self,
        city: &City,
        endorsements: &[S],
        opts: &OfferOptions<'_>,
        jobs: &mut [Job],
    ) {
        if self.standard_only || jobs.is_empty() {
            return;
        }
        self.ensure_destination_goal_offer(city, endorsements, opts, jobs);
        let tour_eligible =
            self.force_tour_offer || (jobs.len() >= 3 && opts.level.max(1) >= TOUR_MIN_LEVEL);
        if !self.suppress_tours && tour_eligible {
            self.attach_planned_tour(city, endorsements, opts, jobs);
        }
        if let Some(now_h) = self.game_hours {
            self.attach_tomorrow_morning_pickup(city, endorsements, opts, jobs, now_h);
        }
    }

    fn ensure_destination_goal_offer<S: AsRef<str>>(
        &self,
        city: &City,
        endorsements: &[S],
        opts: &OfferOptions<'_>,
        jobs: &mut [Job],
    ) {
        if jobs.is_empty() {
            return;
        }
        let Some(goal_raw) = self.destination_goal.as_deref() else {
            return;
        };
        let goal_key = self.world.resolve_city_key(goal_raw);
        if goal_key == city.key {
            return;
        }
        let Some(goal_c) = self.world.cities.get(&goal_key) else {
            return;
        };
        let d_orig = air_miles(city.lat, city.lon, goal_c.lat, goal_c.lon);
        let dest_progress = |dest_raw: &str| -> Option<(bool, f64)> {
            let dk = self.world.resolve_city_key(dest_raw);
            if dk == goal_key {
                return Some((true, 1.0));
            }
            let dc = self.world.cities.get(&dk)?;
            let d_dest = air_miles(dc.lat, dc.lon, goal_c.lat, goal_c.lon);
            // The board's "works you toward" note: 40 air miles and a
            // fair share of the distance, so the offer this adds carries it.
            let progress = if d_orig > 1.0 {
                ((d_orig - d_dest) / d_orig).clamp(0.0, 1.0)
            } else {
                0.0
            };
            (d_orig - d_dest >= 40.0
                && progress >= crate::models::dispatch_fit::DESTINATION_GOAL_NOTE_MIN_PROGRESS)
                .then_some((false, progress))
        };
        let has_helpful_offer = jobs.iter().any(|job| {
            !job.bobtail
                && self.is_unlocked_for_board(job, endorsements, opts)
                && self.job_compatible_with_programs(job, opts)
                && dest_progress(job.receiver_city()).is_some()
        });
        if has_helpful_offer {
            return;
        }
        let level = opts.level_or_default();
        let carrier_key = opts.carrier();
        let held: Vec<&str> = endorsements.iter().map(AsRef::as_ref).collect();
        let mut ranked: Vec<(bool, bool, f64, String)> = self
            .candidates_for(&city.key, carrier_key)
            .into_iter()
            .filter(|c| c.1 >= MIN_JOB_DISTANCE_MI && self.city_has_freight_receiver(&c.0))
            .filter(|c| self.meets_run_minimum(carrier_key, &city.key, &c.0, c.1))
            .filter(|c| self.run_out_has_load_home(level, carrier_key, &city.key, &c.0, &held))
            .filter_map(|c| {
                let (ends_at, progress) = dest_progress(&c.0)?;
                let cap = self.lane_cap_mi(level, carrier_key, &city.key, &c.0)?;
                let within_cap = c.1 <= cap;
                Some((within_cap, ends_at, progress, c.0))
            })
            .collect();
        if ranked.is_empty() {
            return;
        }
        ranked.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| b.2.total_cmp(&a.2))
                .then_with(|| a.3.cmp(&b.3))
        });

        let seed_tag = format!(
            "{}:{}:{}:{}:goal",
            city.key,
            goal_key,
            self.market_seed.unwrap_or(0),
            self.market_day.unwrap_or(0)
        );
        let goal_seed = i64::from(crate::music::crc32(seed_tag.as_bytes()));
        let mut side_board = JobBoard::new(self.world, Some(goal_seed), None)
            .with_lane_authority(self.lane_authority);
        side_board.hos = self.hos.clone();
        if let Some(cal_h) = self.calendar_hours {
            side_board = side_board.with_calendar_hours(cal_h);
        }
        if let Some(game_h) = self.game_hours {
            side_board = side_board.with_game_hours(game_h);
        }
        if let Some(programs) = &self.trailer_programs {
            side_board.trailer_programs = Some(programs.clone());
        }
        if let Some(home) = &self.home_city {
            side_board.home_city = Some(home.clone());
        }
        side_board.market_seed = self.market_seed;
        side_board.market_day = self.market_day;
        side_board.hos_mode = self.hos_mode.clone();

        for (_, _, _, dest_key) in ranked.into_iter().take(8) {
            let Some(mut job) = side_board.offer_to(
                &city.key,
                &dest_key,
                endorsements,
                OfferOptions {
                    count: opts.count,
                    level: opts.level,
                    market: opts.market,
                    carrier_key: opts.carrier_key,
                    direct_freight: opts.direct_freight,
                    came_from: opts.came_from,
                    lane_authority: opts.lane_authority,
                    calendar_hours: opts.calendar_hours,
                    market_seed: opts.market_seed,
                    market_day: opts.market_day,
                    home_city: opts.home_city,
                    home_terminal_city: opts.home_terminal_city,
                    hos_mode: opts.hos_mode,
                    force_tour_offer: false,
                    destination_goal: "",
                },
            ) else {
                continue;
            };
            crate::models::jobs::normalize_job_cities(&mut job, self.world);
            if self.is_unlocked_for_board(&job, endorsements, opts)
                && self.job_compatible_with_programs(&job, opts)
            {
                let slot = jobs
                    .iter()
                    .rposition(|j| !j.bobtail && self.is_unlocked_for_board(j, endorsements, opts))
                    .unwrap_or(jobs.len() - 1);
                jobs[slot] = job;
                break;
            }
        }
    }

    fn is_unlocked_for_board<S: AsRef<str>>(
        &self,
        job: &Job,
        endorsements: &[S],
        opts: &OfferOptions<'_>,
    ) -> bool {
        let held: Vec<&str> = endorsements.iter().map(AsRef::as_ref).collect();
        let program_refs: Option<Vec<&str>> = self
            .trailer_programs
            .as_ref()
            .map(|list| list.iter().map(String::as_str).collect());
        job.locked_reason(
            &held,
            opts.level.max(1),
            program_refs.as_deref(),
            // Trailer programs only bind a driver who pays for them; the
            // caller passes them for owner-operators alone (leased drivers
            // included), so their presence is the test.
            false,
        )
        .is_empty()
    }

    fn attach_planned_tour<S: AsRef<str>>(
        &self,
        city: &City,
        endorsements: &[S],
        opts: &OfferOptions<'_>,
        jobs: &mut [Job],
    ) {
        let carrier_key = opts.carrier();
        if !self.force_tour_offer
            && self
                .carrier_record(carrier_key)
                .is_some_and(|c| truck_is_away(self.world, c, &city.key))
        {
            return;
        }
        let carrier_ident = if self.authority_for(carrier_key).own_authority || opts.direct_freight
        {
            ""
        } else {
            carrier_key
        };
        let seed_str = self.market_seed.unwrap_or(0).to_string();
        let day_str = self.market_day.unwrap_or(0).to_string();
        let level_str = opts.level.to_string();
        let first_dest = jobs.first().map(|j| j.destination.as_str()).unwrap_or("");
        if !self.force_tour_offer
            && deterministic_roll(
                b"ff-tour-v1",
                &[
                    &city.key,
                    carrier_ident,
                    &level_str,
                    &seed_str,
                    &day_str,
                    first_dest,
                ],
                3,
            ) != 0
        {
            return;
        }

        let eligible_indices: Vec<usize> = jobs
            .iter()
            .enumerate()
            .filter(|(_, job)| {
                !job.bobtail
                    && job.ferry.is_none()
                    && job.cargo.key != LIVESTOCK_CARGO_KEY
                    && self.is_unlocked_for_board(job, endorsements, opts)
                    && self.job_compatible_with_programs(job, opts)
            })
            .map(|(i, _)| i)
            .collect();
        if eligible_indices.is_empty() {
            return;
        }
        let pick_pos = if self.force_tour_offer {
            0
        } else {
            deterministic_roll(
                b"ff-tour-slot-v1",
                &[&city.key, &day_str, first_dest],
                eligible_indices.len() as u64,
            ) as usize
        };
        let idx = eligible_indices[pick_pos];
        let leg1 = &jobs[idx];

        let leg1_seed = crate::models::co_driver::load_seed(
            &leg1.origin,
            &leg1.destination,
            leg1.cargo.key,
            leg1.weight_tons,
        );
        let tour_seed = i64::from(crate::music::crc32(
            format!("{leg1_seed}:{}:{}:tour", city.key, day_str).as_bytes(),
        ));
        let mut next_board = JobBoard::new(self.world, Some(tour_seed), None)
            .with_lane_authority(self.lane_authority);
        next_board.suppress_tours = true;
        if let Some(cal_h) = self.calendar_hours {
            let leg1_h = (leg1.distance_mi / 55.0).max(1.0);
            next_board = next_board.with_calendar_hours(cal_h + leg1_h);
        }
        if let Some(programs) = &self.trailer_programs {
            next_board.trailer_programs = Some(programs.clone());
        }
        if let Some(home) = &self.home_city {
            next_board.home_city = Some(home.clone());
        }
        if let Some(goal) = &self.destination_goal {
            next_board.destination_goal = Some(goal.clone());
        }
        let candidates = next_board.offers(
            &leg1.destination,
            endorsements,
            OfferOptions {
                count: 5,
                level: opts.level,
                market: opts.market,
                carrier_key: opts.carrier_key,
                direct_freight: opts.direct_freight,
                came_from: Some(&city.key),
                lane_authority: opts.lane_authority,
                destination_goal: self.destination_goal.as_deref().unwrap_or(""),
                ..OfferOptions::default()
            },
        );
        let best_next = self.pick_best_continuation(city, leg1, candidates, endorsements, opts);
        if let Some(mut next_job) = best_next {
            crate::models::jobs::normalize_job_cities(&mut next_job, self.world);
            jobs[idx].tour_next_leg = Some(Box::new(next_job));
        }
    }

    fn job_compatible_with_programs(&self, job: &Job, _opts: &OfferOptions<'_>) -> bool {
        match &self.trailer_programs {
            Some(programs) => {
                compatible_with_programs(job.cargo.key, programs.iter().map(String::as_str))
            }
            None => true,
        }
    }

    fn pick_best_continuation<S: AsRef<str>>(
        &self,
        origin_city: &City,
        leg1: &Job,
        candidates: Vec<Job>,
        endorsements: &[S],
        opts: &OfferOptions<'_>,
    ) -> Option<Job> {
        let doy =
            freight_geography::day_of_year_from_calendar_hours(self.calendar_hours.unwrap_or(0.0));
        let (seed, mday) = (self.market_seed.unwrap_or(0), self.market_day.unwrap_or(0));
        let target_city = self
            .destination_goal
            .as_deref()
            .filter(|g| !g.trim().is_empty())
            .or(self.home_city.as_deref())
            .map(|h| self.world.resolve_city_key(h))
            .and_then(|k| self.world.cities.get(&k));
        let leg1_dest = self.world.cities.get(&leg1.destination);

        let mut viable: Vec<Job> = candidates
            .into_iter()
            .filter(|next| {
                !next.bobtail
                    && next.ferry.is_none()
                    && next.cargo.key != LIVESTOCK_CARGO_KEY
                    && next.cargo.missing_credentials(endorsements).is_empty()
                    && self.job_compatible_with_programs(next, opts)
                    && self.is_unlocked_for_board(next, endorsements, opts)
            })
            .collect();
        if viable.is_empty() {
            return None;
        }
        // Prefer a triangle or target-bound leg instead of bouncing straight back to origin.
        if viable
            .iter()
            .any(|next| next.destination != origin_city.key)
        {
            viable.retain(|next| next.destination != origin_city.key);
        }

        viable.into_iter().max_by(|a, b| {
            let score = |job: &Job| {
                let hrs = (job.distance_mi / 55.0).max(1.0);
                let rate = job.pay / hrs;
                let outbound_mult = self
                    .world
                    .cities
                    .get(&job.destination)
                    .and_then(|c| freight_geography::regional_balance(&c.region, doy, seed, mday))
                    .map_or(1.0, |b| b.outbound.clamp(0.7, 1.3));
                let target_mult = match (
                    target_city,
                    leg1_dest,
                    self.world.cities.get(&job.destination),
                ) {
                    (Some(target), Some(mid), Some(end)) => {
                        let mid_d = air_miles(mid.lat, mid.lon, target.lat, target.lon);
                        let end_d = air_miles(end.lat, end.lon, target.lat, target.lon);
                        if end.key == target.key {
                            1.35
                        } else if end_d < mid_d {
                            1.15
                        } else {
                            1.0
                        }
                    }
                    _ => 1.0,
                };
                rate * outbound_mult * target_mult
            };
            score(a).total_cmp(&score(b))
        })
    }

    fn attach_tomorrow_morning_pickup<S: AsRef<str>>(
        &self,
        city: &City,
        endorsements: &[S],
        opts: &OfferOptions<'_>,
        jobs: &mut [Job],
        now_h: f64,
    ) {
        if jobs.len() < 2 {
            return;
        }
        let zone = city_zone(city);
        let local_hour = to_local(now_h, zone).rem_euclid(24.0);
        if local_hour < AFTERNOON_READY_MIN_HOUR {
            return;
        }
        let seed_str = self.market_seed.unwrap_or(0).to_string();
        let day_str = self.market_day.unwrap_or(0).to_string();
        let hour_bucket = (local_hour.floor() as i64).to_string();
        let carrier_key = opts.carrier();
        let carrier_ident = if self.authority_for(carrier_key).own_authority || opts.direct_freight
        {
            ""
        } else {
            carrier_key
        };
        if deterministic_roll(
            b"ff-morning-pickup-v1",
            &[&city.key, carrier_ident, &seed_str, &day_str, &hour_bucket],
            3,
        ) != 0
        {
            return;
        }

        // Prefer a secondary slot so the player always has at least one ready-now
        // option right alongside a tomorrow-morning load.
        let candidate_idx = (1..jobs.len()).chain(std::iter::once(0)).find(|&i| {
            let job = &jobs[i];
            !job.bobtail
                && job.ferry.is_none()
                && job.cargo.key != LIVESTOCK_CARGO_KEY
                && job.tour_next_leg.is_none()
                && self.is_unlocked_for_board(job, endorsements, opts)
                && self.job_compatible_with_programs(job, opts)
        });
        let Some(idx) = candidate_idx else {
            return;
        };
        let wait_h = (24.0 - local_hour) + MORNING_PICKUP_LOCAL_HOUR;
        jobs[idx].ready_at_game_h = Some(now_h + wait_h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::world::get_world;
    use crate::models::jobs::{job_from_payload, job_payload};
    use crate::models::market::Market;

    #[test]
    fn destination_weight_reflects_geography_and_season_when_active() {
        let world = get_world();
        let market = Market::with_seed(5);
        // March 21 (day 80): California outbound > Florida outbound.
        let march = JobBoard::seeded(world, 1)
            .with_market(&market)
            .with_calendar_hours(0.0);
        // May 15 (~55 days after March 21 = day 135): produce season lifts Florida.
        let may = JobBoard::seeded(world, 1)
            .with_market(&market)
            .with_calendar_hours(55.0 * 24.0);

        let chicago = world.resolve_city_key("Chicago");
        let la = (world.resolve_city_key("Los Angeles"), 2000.0, 4);
        let miami = (world.resolve_city_key("Miami"), 2000.0, 4);

        let w_la_mar = march.destination_weight(&chicago, &la, 12, "northstar", None);
        let w_mia_mar = march.destination_weight(&chicago, &miami, 12, "northstar", None);
        assert!(w_la_mar > w_mia_mar, "LA {w_la_mar} vs Miami {w_mia_mar}");

        let w_mia_may = may.destination_weight(&chicago, &miami, 12, "northstar", None);
        assert!(
            w_mia_may > w_mia_mar,
            "Produce season should lift Miami draw: May {w_mia_may} vs March {w_mia_mar}"
        );
    }

    #[test]
    fn homeward_steering_boosts_homebound_destination_weight_by_two_and_a_half() {
        let world = get_world();
        let mut hos = crate::sim::hos::HosClock::default();
        hos.cycle_entries.push(crate::sim::hos::CycleEntry {
            end_min: hos.cycle_clock_min,
            on_duty_min: 55.0 * 60.0, // 15h remaining in cycle
        });
        let mut board = JobBoard::new(world, Some(1), Some(&hos)).with_home_city("Chicago");
        board.hos_mode = "realistic".to_string();

        let minneapolis = world.resolve_city_key("Minneapolis");
        let chicago = world.resolve_city_key("Chicago");
        let fargo = world.resolve_city_key("Fargo");
        assert!((board.homeward_draw_weight(&minneapolis, &chicago) - 2.5).abs() < 1e-6);
        assert!((board.homeward_draw_weight(&minneapolis, &fargo) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn lane_rate_shifts_offer_to_pay_asymmetrically_between_headhaul_and_thin_regions() {
        let world = get_world();
        let market = Market::with_seed(7);
        let chicago = world.resolve_city_key("Chicago");
        let miami = world.resolve_city_key("Miami");

        let outbound = JobBoard::seeded(world, 12)
            .with_calendar_hours(0.0)
            .offer_to(
                &chicago,
                &miami,
                &[] as &[&str],
                OfferOptions {
                    level: 12,
                    market: Some(&market),
                    ..Default::default()
                },
            )
            .expect("Chicago to Miami offer");
        let backhaul = JobBoard::seeded(world, 12)
            .with_calendar_hours(0.0)
            .offer_to(
                &miami,
                &chicago,
                &[] as &[&str],
                OfferOptions {
                    level: 12,
                    market: Some(&market),
                    ..Default::default()
                },
            )
            .expect("Miami to Chicago offer");

        assert!(
            outbound.lane_rate_mult > 1.05,
            "expected outbound premium: {}",
            outbound.lane_rate_mult
        );
        assert!(
            backhaul.lane_rate_mult < 0.95,
            "expected backhaul discount: {}",
            backhaul.lane_rate_mult
        );
        let restored = job_from_payload(&job_payload(&outbound)).unwrap();
        assert!((restored.lane_rate_mult - outbound.lane_rate_mult).abs() < 1e-6);
    }

    #[test]
    fn planned_two_load_tours_are_unlocked_triangle_runs_and_round_trip() {
        let world = get_world();
        let market = Market::with_seed(42);
        let endorsements = ["refrigerated", "heavy_haul"];
        let jobs = JobBoard::seeded(world, 3)
            .with_calendar_hours(24.0)
            .with_home_city("Chicago")
            .with_trailer_programs(vec!["dry_van".into(), "reefer".into()])
            .offers(
                "Chicago",
                &endorsements,
                OfferOptions {
                    count: 8,
                    level: 6,
                    market: Some(&market),
                    carrier_key: Some("northstar"),
                    force_tour_offer: true,
                    ..Default::default()
                },
            );
        let job = jobs
            .into_iter()
            .find(|j| j.tour_next_leg.is_some())
            .expect("force_tour_offer guarantees a tour on a multi-load board");
        let next = job.tour_next_leg.as_ref().unwrap();
        assert_eq!(
            world.resolve_city_key(&next.origin),
            world.resolve_city_key(&job.destination)
        );
        assert_ne!(
            world.resolve_city_key(&next.destination),
            world.resolve_city_key(&job.origin),
            "tour avoids bouncing straight back when triangle exists"
        );
        assert!(next.tour_next_leg.is_none());
        assert!(next
            .locked_reason(&endorsements, 6, Some(&["dry_van", "reefer"]), true)
            .is_empty());

        let restored = job_from_payload(&job_payload(&job)).unwrap();
        assert_eq!(restored.tour_next_leg, job.tour_next_leg);
    }

    /// A leased driver's carrier key names the carrier, not the business, so
    /// the trailer programs the caller passes are what lock a load. Before
    /// this, a tour (and its second leg) could land on a reefer load a
    /// dry-van-only leased driver could not take (agent drive, 2026-12-07).
    #[test]
    fn planned_tours_respect_trailer_programs_under_a_carrier_key() {
        let world = get_world();
        let market = Market::with_seed(42);
        let endorsements = ["refrigerated", "heavy_haul"];
        let mut tours = 0;
        for seed in 1..=12 {
            let jobs = JobBoard::seeded(world, seed)
                .with_calendar_hours(24.0)
                .with_home_city("Chicago")
                .with_trailer_programs(vec!["dry_van".into()])
                .offers(
                    "Chicago",
                    &endorsements,
                    OfferOptions {
                        count: 8,
                        level: 12,
                        market: Some(&market),
                        carrier_key: Some("northstar"),
                        force_tour_offer: true,
                        ..Default::default()
                    },
                );
            for job in jobs.iter().filter(|j| j.tour_next_leg.is_some()) {
                tours += 1;
                let next = job.tour_next_leg.as_ref().unwrap();
                for leg in [job, next.as_ref()] {
                    assert!(
                        compatible_with_programs(leg.cargo.key, ["dry_van"]),
                        "seed {seed}: tour leg {} needs a program the driver lacks",
                        leg.cargo.key
                    );
                }
            }
        }
        assert!(tours > 0, "no seed offered a tour to check");
    }

    #[test]
    fn afternoon_boards_offer_tomorrow_morning_pickups_while_morning_boards_stay_ready_now() {
        let world = get_world();
        let market = Market::with_seed(11);
        let chicago_zone = city_zone(world.city("chicago_il_us").unwrap());
        // 8 AM local in Chicago (game_hours = 9.0 Eastern = 8.0 Central): never tomorrow-morning.
        for seed in 0..20 {
            let morning_jobs = JobBoard::seeded(world, seed)
                .with_calendar_hours(9.0)
                .with_game_hours(9.0)
                .offers(
                    "Chicago",
                    &[] as &[&str],
                    OfferOptions {
                        count: 6,
                        level: 5,
                        market: Some(&market),
                        ..Default::default()
                    },
                );
            assert!(morning_jobs.iter().all(|j| j.ready_at_game_h.is_none()));
        }

        // 6 PM local in Chicago (game_hours = 19.0 Eastern = 18.0 Central).
        let mut found = None;
        for seed in 0..30 {
            let mut m = Market::with_seed(seed);
            m.day = seed;
            let evening_jobs = JobBoard::seeded(world, seed)
                .with_calendar_hours(19.0)
                .with_game_hours(19.0)
                .offers(
                    "Chicago",
                    &[] as &[&str],
                    OfferOptions {
                        count: 6,
                        level: 5,
                        market: Some(&m),
                        ..Default::default()
                    },
                );
            let waiting: Vec<&Job> = evening_jobs
                .iter()
                .filter(|j| j.ready_at_game_h.is_some())
                .collect();
            if let Some(job) = waiting.first().copied() {
                // At most one tomorrow-morning offer, leaving ready-now choices on the board.
                assert_eq!(waiting.len(), 1);
                assert!(evening_jobs.iter().any(|j| j.ready_at_game_h.is_none()));
                found = Some(job.clone());
                break;
            }
        }
        let job = found.expect("an evening board with a tomorrow-morning pickup");
        let ready_at = job.ready_at_game_h.unwrap();
        let wait_h = job.pickup_wait_h(19.0);
        assert!(
            (wait_h - 13.0).abs() < 0.05,
            "6 PM -> 7 AM is 13h, got {wait_h}"
        );
        let local_ready = to_local(ready_at, chicago_zone).rem_euclid(24.0);
        assert!(
            (local_ready - 7.0).abs() < 0.05,
            "local ready {local_ready}"
        );

        let restored = job_from_payload(&job_payload(&job)).unwrap();
        assert_eq!(restored.ready_at_game_h, job.ready_at_game_h);
    }

    #[test]
    fn destination_goal_draw_weight_boosts_closer_and_direct_cities() {
        let world = get_world();
        let board = JobBoard::seeded(world, 7).with_destination_goal("phoenix_az_us");
        let w_direct = board.destination_goal_draw_weight("chicago_il_us", "phoenix_az_us");
        let w_closer = board.destination_goal_draw_weight("chicago_il_us", "albuquerque_nm_us");
        let w_away = board.destination_goal_draw_weight("chicago_il_us", "boston_ma_us");
        assert!(w_direct > w_closer, "{w_direct} vs {w_closer}");
        assert!(w_closer > w_away, "{w_closer} vs {w_away}");
        assert!((w_away - 1.0).abs() < 1e-9);
    }

    #[test]
    fn offers_with_destination_goal_includes_load_toward_phoenix() {
        let world = get_world();
        let market = Market::with_seed(5);
        for seed in 0..5 {
            let jobs = JobBoard::seeded(world, seed).offers(
                "denver_co_us",
                &[] as &[&str],
                OfferOptions {
                    count: 5,
                    level: 10,
                    market: Some(&market),
                    direct_freight: true,
                    lane_authority: Some(crate::models::jobs::cross_border::LaneAuthority {
                        base: crate::models::jobs::cross_border::CarrierBase::Us,
                        crosses: false,
                        own_authority: true,
                    }),
                    destination_goal: "phoenix_az_us",
                    ..Default::default()
                },
            );
            let phoenix_c = &world.cities["phoenix_az_us"];
            let denver_c = &world.cities["denver_co_us"];
            let d_den = air_miles(denver_c.lat, denver_c.lon, phoenix_c.lat, phoenix_c.lon);
            let has_helpful = jobs.iter().any(|j| {
                let dk = world.resolve_city_key(j.receiver_city());
                if dk == "phoenix_az_us" {
                    return true;
                }
                world.cities.get(&dk).is_some_and(|dc| {
                    d_den - air_miles(dc.lat, dc.lon, phoenix_c.lat, phoenix_c.lon) >= 40.0
                })
            });
            assert!(
                has_helpful,
                "seed {seed} from Denver with destination_goal Phoenix should offer a load moving meaningfully toward Phoenix: {:?}",
                jobs.iter().map(|j| &j.destination).collect::<Vec<_>>()
            );
        }
    }
}
