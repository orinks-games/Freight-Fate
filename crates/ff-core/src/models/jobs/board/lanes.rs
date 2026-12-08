//! The board's side of the lane law (`cross_border` has the table): which
//! cities a carrier may send a load to, what each lane is, and freight that
//! stays in the state it ships from.

use super::{Candidate, JobBoard};
use crate::models::carriers::LaneEnd;
use crate::models::jobs::cross_border::{self, CarrierBase, LaneKind};
use crate::models::jobs::{CargoType, MIN_JOB_DISTANCE_MI};

/// A location trait: a load shipped from this site ends in the site's own
/// state or province. The Port of Alaska and the Alaska distribution yards
/// are where freight that came north by sea is handed to Alaska carriers;
/// it does not leave the state by road again.
pub const SHIPS_IN_STATE: &str = "ships_in_state";

impl<'w> JobBoard<'w> {
    /// The longest load this carrier dispatches from `origin` to
    /// `destination` at `level`, or `None` when it posts none on that lane
    /// (`Carrier::lane_cap_mi`: a carrier with a highway home state runs a
    /// load out or home on the level's cap alone, and away from home posts
    /// only loads back). A carrier key the catalog does not know takes the
    /// level's cap.
    pub fn lane_cap_mi(
        &self,
        level: i64,
        carrier_key: &str,
        origin: &str,
        destination: &str,
    ) -> Option<f64> {
        let level_cap = Self::distance_cap(level);
        let Some(carrier) = self.carrier_record(carrier_key) else {
            return Some(level_cap);
        };
        // A load home ends where a road reaches (Brief D, ruling 1): from
        // outside a highway carrier's home state, a home-state town no road
        // reaches is never a load home, since nothing there leads the
        // driver on home.
        if let Some(home) = carrier.highway_home_state.as_deref() {
            if !self.in_state(origin, home)
                && self.in_state(destination, home)
                && super::ferry::ferry_only(self.world, destination)
            {
                return None;
            }
        }
        let end = |key: &str| {
            let (country, state_code) = self
                .world
                .cities
                .get(key)
                .map(|c| (c.country.as_str(), c.state_code.as_str()))
                .unwrap_or(("US", ""));
            LaneEnd {
                country,
                state_code,
            }
        };
        carrier.lane_cap_mi(level_cap, end(origin), end(destination))
    }

    /// The carrier's band, except on a highway lane the level alone caps or
    /// a driver on their own authority who has no run band.
    fn lane_run_band(
        &self,
        carrier_key: &str,
        origin: &str,
        destination: &str,
    ) -> Option<&'static crate::models::carriers::RunBand> {
        let carrier = self.carrier_record(carrier_key)?;
        let end = |key: &str| {
            let (country, state_code) = self
                .world
                .cities
                .get(key)
                .map(|c| (c.country.as_str(), c.state_code.as_str()))
                .unwrap_or(("US", ""));
            LaneEnd {
                country,
                state_code,
            }
        };
        carrier
            .lane_band_max_mi(end(origin), end(destination))
            .map(|_| &carrier.run_band)
    }

    pub(crate) fn lane_band_max_mi(
        &self,
        carrier_key: &str,
        origin: &str,
        destination: &str,
    ) -> Option<f64> {
        self.lane_run_band(carrier_key, origin, destination)
            .map(|band| band.max_mi)
    }

    pub(crate) fn meets_run_minimum(
        &self,
        carrier_key: &str,
        origin: &str,
        destination: &str,
        freight_mi: f64,
    ) -> bool {
        !self.enforce_run_band
            || self
                .lane_run_band(carrier_key, origin, destination)
                .is_none_or(|band| freight_mi >= band.min_mi)
    }

    /// Whether this carrier may send a load from `origin` to `destination`
    /// as far as its highway home state goes: always, unless the load is a
    /// run out of that state to a town whose sites ship nothing, at this
    /// level and with the credentials the driver holds, that the carrier
    /// may haul back to the town the load left from and that town receives. A run out ends only where a load home
    /// waits; a town that ships nothing for the way back (Watson Lake, Fort
    /// Nelson) would set the driver down at an empty board.
    pub(crate) fn run_out_has_load_home(
        &self,
        level: i64,
        carrier_key: &str,
        origin: &str,
        destination: &str,
        held: &[&str],
    ) -> bool {
        let Some(state) = self
            .carrier_record(carrier_key)
            .and_then(|c| c.highway_home_state.as_deref())
        else {
            return true;
        };
        let in_home = |key: &str| {
            self.world
                .cities
                .get(key)
                .is_some_and(|c| c.country == "US" && c.state_code == state)
        };
        if !in_home(origin) || in_home(destination) {
            return true;
        }
        let Some(town) = self.world.cities.get(destination) else {
            return false;
        };
        // Every road between Alaska and the rest of the United States
        // crosses Canada, so a load home from the lower 48 is home transit.
        let through = town.country == "US";
        let authority = self.authority_for(carrier_key);
        let kind = cross_border::lane_kind(authority.base, &town.country, "US", through);
        if !authority.permits(kind) {
            return false;
        }
        let Some(kind) = kind else {
            return false;
        };
        // The way back to the town the load left from is in reach at this
        // level (the same road), so a load home there means one is on the
        // board.
        // A load home ends where a road reaches (Brief D, ruling 1): from a
        // home-state town no road reaches, at the home-state road towns its
        // own ship calls at (Haines and Skagway from Juneau).
        let homes = self.load_home_ends(origin, state);
        town.locations
            .iter()
            .filter(|loc| loc.min_level <= level)
            .flat_map(|loc| Self::cargo_for_location(loc, "ships", Some(level)))
            .filter_map(crate::models::jobs::cargo_type)
            .any(|cargo| {
                cargo.missing_credentials(held).is_empty()
                    && homes.iter().any(|home| {
                        let sea = self.lane_sea(destination, home);
                        cross_border::cargo_type_fits_lane(kind, sea, cargo)
                            && self.city_receives(home, cargo)
                    })
            })
    }

    /// Where a load home to `origin` ends: `origin` itself, or for a town no
    /// road reaches, the home-state road towns a ship that carries loads
    /// sails to from it.
    fn load_home_ends(&self, origin: &str, state: &str) -> Vec<String> {
        if !super::ferry::ferry_only(self.world, origin) {
            return vec![origin.to_string()];
        }
        let Some(data) = crate::data::ferries::ferries() else {
            return Vec::new();
        };
        let mut ends: Vec<String> = data
            .routes_from(origin)
            .into_iter()
            .filter(|r| crate::models::jobs::ferry_lane::route_carries_loads(data, r))
            .filter_map(|r| {
                data.port(&r.to)
                    .map(|p| self.world.resolve_city_key(&p.city))
            })
            .filter(|k| self.in_state(k, state) && !super::ferry::ferry_only(self.world, k))
            .collect();
        ends.sort();
        ends.dedup();
        ends
    }

    /// Whether `key` is a United States town in the state `state`.
    fn in_state(&self, key: &str, state: &str) -> bool {
        self.world
            .cities
            .get(key)
            .is_some_and(|c| c.country == "US" && c.state_code.eq_ignore_ascii_case(state))
    }

    fn country_of(&self, key: &str) -> &str {
        self.world
            .cities
            .get(key)
            .map(|c| c.country.as_str())
            .unwrap_or("US")
    }

    /// Whether the supported road between two cities in one country leaves
    /// that country on the way, from the shared cache.
    pub(crate) fn route_enters_other_country(&self, origin: &str, destination: &str) -> bool {
        self.candidate_set(origin).through.contains(destination)
    }

    /// The lane between two cities for a carrier based in `base`.
    pub(crate) fn lane_for_base(
        &self,
        base: CarrierBase,
        origin: &str,
        destination: &str,
    ) -> Option<LaneKind> {
        let origin_country = self.country_of(origin);
        let destination_country = self.country_of(destination);
        let through = origin_country.eq_ignore_ascii_case(destination_country)
            && self.route_enters_other_country(origin, destination);
        cross_border::lane_kind(base, origin_country, destination_country, through)
    }

    /// The lane between two cities for this carrier.
    pub(crate) fn lane(
        &self,
        carrier_key: &str,
        origin: &str,
        destination: &str,
    ) -> Option<LaneKind> {
        self.lane_for_base(self.authority_for(carrier_key).base, origin, destination)
    }

    /// Whether `CANADIAN_BORDER_WEIGHT` applies to this draw: a carrier
    /// based in Canada, an origin in Canada and a destination in the United
    /// States. A Canadian destination reached through the United States
    /// stays domestic.
    pub(crate) fn is_border_draw(
        &self,
        carrier_key: &str,
        origin: &str,
        destination: &str,
    ) -> bool {
        self.authority_for(carrier_key).base == CarrierBase::Ca
            && self.country_of(origin).eq_ignore_ascii_case("CA")
            && self.country_of(destination).eq_ignore_ascii_case("US")
    }

    /// Whether this carrier may haul a load between the two cities.
    pub(crate) fn carrier_may_haul(
        &self,
        carrier_key: &str,
        origin: &str,
        destination: &str,
    ) -> bool {
        self.authority_for(carrier_key)
            .permits(self.lane(carrier_key, origin, destination))
    }

    /// The candidates from `city` on lanes this carrier may haul.
    pub(crate) fn candidates_for(&self, city: &str, carrier_key: &str) -> Vec<Candidate> {
        let set = self.candidate_set(city);
        let authority = self.authority_for(carrier_key);
        let origin_country = self.country_of(city);
        set.all
            .iter()
            .filter(|c| {
                let destination_country = self.country_of(&c.0);
                let through = set.through.contains(&c.0);
                authority.permits(cross_border::lane_kind(
                    authority.base,
                    origin_country,
                    destination_country,
                    through,
                ))
            })
            .cloned()
            .collect()
    }

    /// Whether this cargo may ride the lane between the two cities for this
    /// carrier, before its material is drawn.
    pub(crate) fn cargo_fits(
        &self,
        carrier_key: &str,
        origin: &str,
        destination: &str,
        cargo: &CargoType,
    ) -> bool {
        let sea = self.lane_sea(origin, destination);
        self.lane(carrier_key, origin, destination)
            .is_some_and(|kind| cross_border::cargo_type_fits_lane(kind, sea, cargo))
    }

    /// Whether freight between the two cities would otherwise go by sea.
    pub(crate) fn lane_sea(&self, origin: &str, destination: &str) -> cross_border::LaneSea {
        let ends = |key: &str| {
            self.world
                .cities
                .get(key)
                .map(|c| (c.country.as_str(), c.state_code.as_str()))
                .unwrap_or(("US", ""))
        };
        let (oc, os) = ends(origin);
        let (dc, ds) = ends(destination);
        cross_border::LaneSea::between(oc, os, dc, ds)
    }

    /// Whether any site in the city receives this cargo, at any level.
    pub(crate) fn city_receives(&self, city: &str, cargo: &CargoType) -> bool {
        self.world.cities.get(city).is_some_and(|c| {
            c.locations
                .iter()
                .any(|loc| Self::cargo_for_location(loc, "receives", None).contains(&cargo.key))
        })
    }

    /// Whether two cities are in the same state or province.
    pub(crate) fn same_state(&self, a: &str, b: &str) -> bool {
        let state = |key: &str| {
            self.world
                .cities
                .get(key)
                .map(|c| (c.country.as_str(), c.state_code.as_str()))
        };
        matches!((state(a), state(b)), (Some(x), Some(y)) if x == y)
    }

    /// The destination spread for a `ships_in_state` site: the in-state part
    /// of the candidates, drawn the way the board draws its own spread
    /// (inside the cap, else the nearest few), so a board at a marked site
    /// is as full as any other.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn in_state_spread(
        &mut self,
        city: &str,
        candidates: &[Candidate],
        cap: f64,
        level: i64,
        count: usize,
        carrier_key: &str,
        came_from: Option<&str>,
    ) -> Vec<Candidate> {
        let in_state: Vec<Candidate> = candidates
            .iter()
            .filter(|c| c.1 >= MIN_JOB_DISTANCE_MI && self.same_state(city, &c.0))
            .cloned()
            .collect();
        let mut reachable: Vec<Candidate> =
            in_state.iter().filter(|c| c.1 <= cap).cloned().collect();
        if reachable.is_empty() {
            let mut sorted = in_state;
            sorted.sort_by(|a, b| a.1.total_cmp(&b.1));
            sorted.truncate(4);
            reachable = sorted;
        }
        if reachable.is_empty() {
            return reachable;
        }
        self.spread_destinations(city, &reachable, level, count, carrier_key, came_from)
    }
}
