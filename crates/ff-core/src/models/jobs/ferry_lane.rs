//! Loads that ride a ferry: the Bellingham ship in the middle of a load.
//!
//! A ferry is a time jump (owner ruling, 2026-11-30), so a crossing is never
//! a leg of a drive. A ferry load is one job whose delivery is two drives:
//! the road to the departure port, ending at its terminal, then the road
//! from the far terminal to the receiver, with the passage between them
//! (`sim::ferry`). Nothing is added to the road graph.
//!
//! # Which loads ride (the operator's limits, `ferries.json`)
//!
//! - Only routes where a ship takes the loaded length both ways
//!   (`FerryData::loaded_length_ft`, the published overall length of a
//!   tractor with a 48-foot semitrailer), and only those sailings. The day
//!   boats and the Aurora take 60 feet, so a loaded truck rides none of them;
//!   the big ships call Haines to Skagway but not back, so that pair is left
//!   out with them ([`route_carries_loads`]).
//! - One trailer: no doubles or turnpike sets, no heavy-haul permit load, no
//!   live cattle (the 28-hour limit cannot cover a three-day crossing), no
//!   placarded material (the operator carries none of it).
//! - A gross at or under the ramps' limit: the board clamps the load's
//!   weight to it, the way it clamps to the legal gross on the road.
//! - A trailer the game gives a length over 48 feet does not ride; one with
//!   no stated length (every single-trailer program today) is taken as 48.
//!
//! # The dispatch rule ([`lane_mode`])
//!
//! 1. The all-road route, when the carrier may run it and it is inside the
//!    driver's cap: the load goes by road, as before.
//! 2. Otherwise a route with one crossing, when the carrier may run its road
//!    parts and their driven miles are inside the cap: by ferry.
//! 3. Never two crossings.
//!
//! A ferry lane joins two towns in one country, or, where the operator
//! carries border loads (`FerryOperator::border_loads`), towns in two: the
//! lower 48 and Alaska, two Alaska towns across the water, the towns no road
//! reaches (`FerryData::ferry_only`), the Maritimes and Newfoundland. It is
//! built only where it drives fewer miles than the road, or no road joins
//! the two. The lane law reads the two ends' countries and whether the lane
//! leaves their country on the way, by a road part or a port: Washington to
//! Haines stays home, Anchorage to Haines and on south is home transit, as
//! on the highway, and a US carrier never hauls between two Canadian towns.
//! The freight is the route's freight rule (`FerryData::route_freight`):
//! the Alaska Marine Highway takes the road freight list between Alaska and
//! the lower 48 and on every lane to or from a town no road reaches.

use serde::{Deserialize, Serialize};

use crate::data::ferries::{FerryData, FerryRoute, FreightRule, RouteFreight};
use crate::data::world::World;
use crate::models::jobs::catalog::CargoType;
use crate::models::jobs::cross_border::{self, LaneAuthority, LaneKind, LaneSea};
use crate::sim::ferry::{next_sailing, port_zone, FerryClock, FerryEvent, FerryPassage, Sailing};
use crate::sim::livestock::LIVESTOCK_CARGO_KEY;

/// How dispatch sends a load between two cities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaneMode {
    Road,
    Ferry,
    /// Neither way is open to this carrier inside the cap.
    NotPosted,
}

/// One way between two cities, as the dispatch rule weighs it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LaneOption {
    /// The carrier may run it (the lane law and the carrier's own rules).
    pub permitted: bool,
    /// Driven miles: a crossing counts none.
    pub miles: f64,
}

/// Whether a ferry lane saves road: with a road between the two towns, only
/// when the lane drives fewer miles than the road (Brief D). A lane that
/// drives past the destination to sail back (Haines to Skagway by way of
/// Bellingham) is never the way. With no road, the ferry is the only way.
pub fn ferry_saves_road(road_mi: Option<f64>, ferry_driven_mi: f64) -> bool {
    road_mi.is_none_or(|road| ferry_driven_mi < road)
}

/// The dispatch rule: road when the road is open and inside `cap`, else the
/// ferry when it is open, saves road (`ferry_saves_road`) and its driven
/// miles are inside `cap`.
pub fn lane_mode(
    road: Option<LaneOption>,
    ferry: Option<LaneOption>,
    cap: Option<f64>,
) -> LaneMode {
    let Some(cap) = cap else {
        return LaneMode::NotPosted;
    };
    let fits = |option: Option<LaneOption>| option.is_some_and(|o| o.permitted && o.miles <= cap);
    let saves = ferry.is_some_and(|f| ferry_saves_road(road.map(|r| r.miles), f.miles));
    if fits(road) {
        LaneMode::Road
    } else if saves && fits(ferry) {
        LaneMode::Ferry
    } else {
        LaneMode::NotPosted
    }
}

/// The ferry as the dispatch rule weighs it. Its driven miles meet the cap;
/// where the cap on the lane is the carrier's own run band
/// (`band_max_mi`), the miles the freight travels, the sea included, must
/// fit that band too: a crossing takes the truck out of the area the
/// carrier works. A level-alone lane (a highway run out or home) has none.
pub fn ferry_option(
    permitted: bool,
    driven_mi: f64,
    freight_mi: f64,
    band_max_mi: Option<f64>,
) -> LaneOption {
    LaneOption {
        permitted: permitted && band_max_mi.is_none_or(|max| freight_mi <= max),
        miles: driven_mi,
    }
}

/// A way between two cities with one crossing.
#[derive(Debug, Clone, PartialEq)]
pub struct FerryLane {
    /// Port codes.
    pub from: String,
    pub to: String,
    /// The port cities.
    pub depart_city: String,
    pub arrive_city: String,
    /// Road miles from the origin to the departure port, and from the far
    /// port to the destination; 0 where the city is the port.
    pub to_port_mi: f64,
    pub from_port_mi: f64,
    /// The two ends' countries ("US", "CA").
    pub origin_country: &'static str,
    pub destination_country: &'static str,
    /// With both ends in one country: the lane leaves it on the way, by a
    /// road part or by a port in the other country.
    pub through: bool,
}

impl FerryLane {
    pub fn driven_mi(&self) -> f64 {
        self.to_port_mi + self.from_port_mi
    }

    /// The miles the freight travels: the road parts and the sea between
    /// the two ports as the crow flies. Dispatch weighs a destination by how
    /// far the freight goes, so a port town across the water does not draw
    /// like a town down the road.
    pub fn freight_mi(&self, world: &World) -> f64 {
        let sea = match (
            world.cities.get(&self.depart_city),
            world.cities.get(&self.arrive_city),
        ) {
            (Some(a), Some(b)) => crate::data::world::air_miles(a.lat, a.lon, b.lat, b.lon),
            _ => 0.0,
        };
        self.driven_mi() + sea
    }

    /// The lane for a driver whose lane law is `authority` (a carrier's,
    /// or their own on their own authority).
    pub fn lane_kind(&self, authority: LaneAuthority) -> Option<LaneKind> {
        cross_border::lane_kind(
            authority.base,
            self.origin_country,
            self.destination_country,
            self.through,
        )
    }

    /// Whether that driver may run the road parts.
    pub fn permitted(&self, authority: LaneAuthority) -> bool {
        authority.permits(self.lane_kind(authority))
    }
}

/// Whether a route carries loads: one of its sailing patterns takes a truck
/// at its loaded length, and so does one on the route back. Read from the
/// data alone: the Bellingham ship's ports join each other, while Haines to
/// Skagway carries none (the big ship calls northbound only; the way back is
/// a 60-foot day boat), nor does Whittier to Valdez.
pub fn route_carries_loads(data: &FerryData, route: &FerryRoute) -> bool {
    let takes_loaded = |r: &FerryRoute| {
        let loaded = data.loaded_length_ft();
        r.ships()
            .any(|(max_length_ft, _)| max_length_ft + 1e-9 >= loaded)
    };
    takes_loaded(route)
        && data
            .routes
            .iter()
            .any(|back| back.from == route.to && back.to == route.from && takes_loaded(back))
}

/// Whether this freight may ride a ferry on this lane: it fits the lane as
/// on the highway, it is not placarded, it is a single trailer the route's
/// ships take, and the route's freight rule takes it
/// ([`FerryData::route_freight`]): under the road list, road freight where
/// the freight would otherwise sail; under all-but-placarded, any of it.
pub fn cargo_rides_ferry(
    kind: LaneKind,
    sea: LaneSea,
    cargo: &CargoType,
    placarded: bool,
    freight: RouteFreight,
) -> bool {
    let rule_takes = match freight.rule {
        FreightRule::RoadList => sea == LaneSea::Overland || cross_border::road_freight(cargo.key),
        FreightRule::AllButPlacarded => true,
    };
    !placarded
        && cross_border::cargo_fits_lane(kind, sea, cargo, placarded)
        && rule_takes
        && single_trailer_rides(cargo, freight.max_trailer_ft)
}

/// A catalog cargo before its material is drawn.
pub fn cargo_type_rides_ferry(
    kind: LaneKind,
    sea: LaneSea,
    cargo: &CargoType,
    freight: RouteFreight,
) -> bool {
    cargo_rides_ferry(
        kind,
        sea,
        cargo,
        cross_border::cargo_ever_placarded(cargo.key),
        freight,
    )
}

/// One trailer, no permit load, no live animals, no trailer longer than the
/// ships take.
fn single_trailer_rides(cargo: &CargoType, max_trailer_ft: f64) -> bool {
    if cargo.national_network || cargo.lcv_lanes || cargo.key == LIVESTOCK_CARGO_KEY {
        return false;
    }
    if cargo.credentials.contains(&"heavy_haul") {
        return false;
    }
    let trailer_ft = crate::models::trailers::trailer_type(cargo.equipment)
        .map(|t| t.length_ft)
        .unwrap_or(0.0);
    trailer_ft <= max_trailer_ft + 1e-9
}

/// The longest trailer the Alaska Marine Highway's ships take, read
/// (`LoadLimits::max_trailer_ft`); pinned against the data in the tests.
pub const MAX_TRAILER_FT: f64 = 48.0;

/// Whether a gross weight in pounds fits a route's ramps.
pub fn gross_rides(data: &FerryData, route: &FerryRoute, gross_lb: f64) -> bool {
    gross_lb <= data.max_gross_lb(route) + 1e-6
}

/// Where the receiver is, kept while the drive to the port names the
/// terminal as its end.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FinalStop {
    pub destination: String,
    pub destination_location: String,
    pub destination_type: String,
    pub destination_facility_id: String,
    pub destination_locality: String,
    pub destination_spoken: String,
}

/// A load's crossing: the lane, the fare and where the passage stands.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FerryLoad {
    pub from: String,
    pub to: String,
    pub depart_city: String,
    pub arrive_city: String,
    pub to_port_mi: f64,
    pub from_port_mi: f64,
    /// The fare for the loaded truck. The shipper pays it in the load's pay.
    pub fare_usd: f64,
    /// The deadline's hours for the road after the far port, slack in.
    pub after_road_h: f64,
    /// The estimate for the road to the port, rests included: where the
    /// booking looks for the first sailing the truck can make.
    #[serde(default)]
    pub to_port_h: f64,
    pub passage: FerryPassage,
    /// Set while the drive to the port runs with the terminal as its end.
    #[serde(default)]
    pub final_stop: Option<FinalStop>,
    /// The truck crosses empty (a ferry reposition): it is booked at the
    /// tractor's length, so a day boat too short for a loaded truck takes it.
    #[serde(default)]
    pub empty: bool,
    /// The towns the drive to the port ran through, carried across the
    /// crossing so the settlement can name the whole route.
    #[serde(default)]
    pub to_port_cities: Vec<String>,
}

impl FerryLoad {
    pub fn sailing(&self) -> Option<&Sailing> {
        self.passage.sailing()
    }

    /// Off the ship: the drive left is the road from the far port.
    pub fn crossed(&self) -> bool {
        matches!(self.passage, FerryPassage::Landed(_))
    }

    /// Book again for a loaded departure at `depart_h`: the first sailing
    /// the truck can make at the estimate's pace. Returns the deadline in
    /// hours from `depart_h`; `None` leaves the load as it was.
    pub fn rebook_from(
        &mut self,
        world: &World,
        data: &FerryData,
        depart_h: f64,
        clock: FerryClock,
    ) -> Option<f64> {
        let (sailing, deadline) = book(world, data, self, depart_h, self.to_port_h, clock)?;
        self.passage = FerryPassage::Booked(sailing);
        Some(deadline)
    }

    /// The deadline, in hours from a loaded departure at `depart_h`: the
    /// booked sailing's docking time, then the road after it.
    pub fn deadline_from(&self, depart_h: f64) -> Option<f64> {
        let sailing = self.sailing()?;
        Some((sailing.arrives_h - depart_h).max(0.0) + self.after_road_h)
    }
}

/// What reaching the dock did.
#[derive(Debug, Clone, PartialEq)]
pub enum CheckIn {
    /// Checked in for the booked sailing.
    OnTime(Sailing),
    /// The booked sailing's check-in had closed: booked on the next one.
    Rebooked { missed: Sailing, booked: Sailing },
}

impl FerryLoad {
    /// The length the sailing must take: the loaded truck, or the tractor
    /// alone for an empty crossing.
    pub fn booking_length_ft(&self, data: &FerryData) -> f64 {
        if self.empty {
            crate::sim::ferry::truck_length_ft(data, "", false)
        } else {
            data.loaded_length_ft()
        }
    }

    /// The truck reaches the departure terminal at career hour `at_h`:
    /// Waiting on the booked sailing, or, past its cutoff, Missed and then
    /// rebooked on the next sailing the loaded truck can check in for. The
    /// deadline does not move: a missed sailing makes the load late by the
    /// ordinary rules. `None` when there is no booking or no sailing left.
    pub fn check_in(
        &mut self,
        world: &World,
        data: &FerryData,
        at_h: f64,
        clock: FerryClock,
    ) -> Option<CheckIn> {
        if let FerryPassage::Waiting(sailing) = &self.passage {
            return Some(CheckIn::OnTime(sailing.clone()));
        }
        let state = self.passage.next(FerryEvent::ReachDock(at_h))?;
        match state {
            FerryPassage::Waiting(sailing) => {
                self.passage = FerryPassage::Waiting(sailing.clone());
                Some(CheckIn::OnTime(sailing))
            }
            FerryPassage::Missed(missed) => {
                let route = data
                    .routes
                    .iter()
                    .find(|r| r.from == self.from && r.to == self.to)?;
                let zone = port_zone(world, data, &self.from);
                let length = self.booking_length_ft(data);
                let booked = next_sailing(route, zone, at_h, clock, length)?;
                let rebooked = FerryPassage::Missed(missed.clone())
                    .next(FerryEvent::Rebook(booked.clone()))?
                    .next(FerryEvent::ReachDock(at_h))?;
                self.passage = rebooked;
                Some(CheckIn::Rebooked { missed, booked })
            }
            _ => None,
        }
    }
}

/// Book a load's sailing for a loaded departure at career hour `depart_h`:
/// the first sailing the loaded truck can check in for, reaching the port
/// `to_port_h` after leaving (the pace the deadline estimate assumes, rests
/// in). Returns the sailing and the deadline in hours from `depart_h`.
pub fn book(
    world: &World,
    data: &FerryData,
    load: &FerryLoad,
    depart_h: f64,
    to_port_h: f64,
    clock: FerryClock,
) -> Option<(Sailing, f64)> {
    let route = data
        .routes
        .iter()
        .find(|r| r.from == load.from && r.to == load.to)?;
    let zone = port_zone(world, data, &load.from);
    let length = load.booking_length_ft(data);
    let sailing = next_sailing(route, zone, depart_h + to_port_h, clock, length)?;
    let deadline = (sailing.arrives_h - depart_h).max(0.0) + load.after_road_h;
    Some((sailing, deadline))
}

impl crate::models::jobs::Job {
    /// The ferry fare inside this load's pay; 0 for a load that does not ride.
    pub fn ferry_fare_usd(&self) -> f64 {
        self.ferry.as_ref().map_or(0.0, |f| f.fare_usd)
    }

    /// The pay a company driver's settlement is figured on: the carrier
    /// pays the fare the shipper's tariff added, so the driver's share is
    /// figured on the pay without it.
    pub fn pay_without_fare(&self) -> f64 {
        (self.pay - self.ferry_fare_usd()).max(0.0)
    }

    /// The miles a drive's settlement minimum hours count: the road from
    /// the far port once the load is across, else the whole load.
    pub fn settlement_mi(&self) -> f64 {
        match &self.ferry {
            Some(f) if f.crossed() => f.from_port_mi,
            _ => self.credited_mi(),
        }
    }

    /// A ferry load still on its way to the departure port.
    pub fn ferry_ahead(&self) -> bool {
        self.ferry.as_ref().is_some_and(|f| !f.crossed())
    }

    /// The job the drive to the departure port carries: the same load,
    /// with the terminal as the place the drive ends and the receiver kept
    /// in the crossing ([`FinalStop`]). A job already pointed at the
    /// terminal, or one that does not ride, comes back unchanged.
    pub fn to_port_leg(&self, world: &World, data: &FerryData) -> Self {
        let mut job = self.clone();
        let Some(ferry) = job.ferry.as_mut() else {
            return job;
        };
        if ferry.final_stop.is_some() || ferry.crossed() {
            return job;
        }
        let Some(port) = data.port(&ferry.from) else {
            return job;
        };
        ferry.final_stop = Some(FinalStop {
            destination: self.destination.clone(),
            destination_location: self.destination_location.clone(),
            destination_type: self.destination_type.clone(),
            destination_facility_id: self.destination_facility_id.clone(),
            destination_locality: self.destination_locality.clone(),
            destination_spoken: self.destination_spoken.clone(),
        });
        job.destination = port.city.clone();
        job.destination_location = port.terminal.clone();
        job.destination_type = FERRY_TERMINAL_TYPE.to_string();
        job.destination_facility_id = String::new();
        job.destination_locality = String::new();
        job.destination_spoken = world.spoken_city(&port.city, Some(true));
        job
    }

    /// Put the receiver back after the crossing: the drive from the far
    /// terminal ends at the dock the load was booked to.
    pub fn restore_final_stop(&mut self) {
        let Some(stop) = self.ferry.as_mut().and_then(|f| f.final_stop.take()) else {
            return;
        };
        self.destination = stop.destination;
        self.destination_location = stop.destination_location;
        self.destination_type = stop.destination_type;
        self.destination_facility_id = stop.destination_facility_id;
        self.destination_locality = stop.destination_locality;
        self.destination_spoken = stop.destination_spoken;
    }

    /// The receiver's city, wherever the drive is: the final stop while the
    /// drive to the port names the terminal.
    pub fn receiver_city(&self) -> &str {
        self.ferry
            .as_ref()
            .and_then(|f| f.final_stop.as_ref())
            .map_or(self.destination.as_str(), |s| s.destination.as_str())
    }
}

/// The facility type a drive to a ferry terminal names its end by.
pub const FERRY_TERMINAL_TYPE: &str = "ferry_terminal";

#[cfg(test)]
#[path = "ferry_lane_tests.rs"]
mod tests;
