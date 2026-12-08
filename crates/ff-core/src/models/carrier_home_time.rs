//! Off-duty home time keeps the driver and the company truck separate.

use serde::Deserialize;

use crate::data::world::World;
use crate::models::business::is_owner_operator;
use crate::models::home_base::IMPOUND_LOT_FACILITY;
use crate::models::profile::Profile;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HomeParkingPolicy {
    #[default]
    #[serde(alias = "inert")]
    TerminalOnly,
    HomeAllowed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeTimeEvent {
    ParkAtTerminalAndGoHome,
    ParkAtHomeAndGoHome,
    ReturnToWork,
    CarrierChanged,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum CarrierHomeTime {
    #[default]
    Working,
    AtHomeTruckAtTerminal,
    AtHomeTruckAtHome,
}

impl CarrierHomeTime {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::AtHomeTruckAtTerminal => "at_home_truck_at_terminal",
            Self::AtHomeTruckAtHome => "at_home_truck_at_home",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "working" => Some(Self::Working),
            "at_home_truck_at_terminal" => Some(Self::AtHomeTruckAtTerminal),
            "at_home_truck_at_home" => Some(Self::AtHomeTruckAtHome),
            _ => None,
        }
    }

    #[must_use]
    pub const fn next(self, event: HomeTimeEvent) -> Option<Self> {
        match (self, event) {
            (Self::Working, HomeTimeEvent::ParkAtTerminalAndGoHome) => {
                Some(Self::AtHomeTruckAtTerminal)
            }
            (Self::Working, HomeTimeEvent::ParkAtHomeAndGoHome) => Some(Self::AtHomeTruckAtHome),
            (
                Self::AtHomeTruckAtTerminal | Self::AtHomeTruckAtHome,
                HomeTimeEvent::ReturnToWork | HomeTimeEvent::CarrierChanged,
            ) => Some(Self::Working),
            _ => None,
        }
    }
}

impl Profile {
    pub fn carrier_home_time(&self) -> CarrierHomeTime {
        self.carrier_home_time
    }

    pub fn driver_city(&self) -> &str {
        match self.carrier_home_time {
            CarrierHomeTime::Working => &self.current_city,
            _ => &self.home_city,
        }
    }

    pub fn can_start_carrier_home_time(&self, world: &World, event: HomeTimeEvent) -> bool {
        if self.carrier_home_time != CarrierHomeTime::Working
            || self.active_trip.is_some()
            || self.home_city.trim().is_empty()
            || self.truck.is_empty()
            || self.parked_facility == IMPOUND_LOT_FACILITY
            || is_owner_operator(&self.business_status)
        {
            return false;
        }
        let Some(carrier) = self.hiring_carrier() else {
            return false;
        };
        let home = world.resolve_city_key(&self.home_city);
        let here = world.resolve_city_key(&self.current_city);
        let terminal = world.resolve_city_key(&self.home_terminal_city);
        if !world.cities.contains_key(&home) || !carrier.terminal_city_keys.contains(&terminal) {
            return false;
        }
        match event {
            HomeTimeEvent::ParkAtTerminalAndGoHome => here == terminal,
            HomeTimeEvent::ParkAtHomeAndGoHome => {
                here == home
                    && carrier.home_time_policy == HomeParkingPolicy::HomeAllowed
                    && (home == terminal
                        || world
                            .supported_route(&home, &terminal, None)
                            .is_ok_and(|r| r.is_some()))
            }
            _ => false,
        }
    }

    pub fn apply_carrier_home_time(&mut self, world: &World, event: HomeTimeEvent) -> bool {
        if matches!(
            event,
            HomeTimeEvent::ParkAtTerminalAndGoHome | HomeTimeEvent::ParkAtHomeAndGoHome
        ) && !self.can_start_carrier_home_time(world, event)
        {
            return false;
        }
        let Some(next) = self.carrier_home_time.next(event) else {
            return false;
        };
        self.carrier_home_time = next;
        if event == HomeTimeEvent::ParkAtTerminalAndGoHome {
            self.parked_facility.clear();
        }
        if next != CarrierHomeTime::Working {
            self.hos.off_duty(0.0);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{CarrierHomeTime::*, HomeTimeEvent::*};

    #[test]
    fn home_time_transition_table() {
        let events = [
            ParkAtTerminalAndGoHome,
            ParkAtHomeAndGoHome,
            ReturnToWork,
            CarrierChanged,
        ];
        for (state, expected) in [
            (
                Working,
                [
                    Some(AtHomeTruckAtTerminal),
                    Some(AtHomeTruckAtHome),
                    None,
                    None,
                ],
            ),
            (
                AtHomeTruckAtTerminal,
                [None, None, Some(Working), Some(Working)],
            ),
            (
                AtHomeTruckAtHome,
                [None, None, Some(Working), Some(Working)],
            ),
        ] {
            assert_eq!(events.map(|event| state.next(event)), expected);
            assert_eq!(super::CarrierHomeTime::from_key(state.key()), Some(state));
        }
    }
}
