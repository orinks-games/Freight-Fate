//! How a drive reaches the facility it ends at: by the town's exit, or by
//! driving its own route to the gate.
//!
//! One value per drive, decided when the drive starts and never moved after
//! ([`ArrivalWay::for_drive`]). The driving state reads it wherever the old
//! code asked "is this a delivery?" about the exit, so a pickup and a
//! delivery to the same kind of facility arrive the same way.
//!
//! - A delivery always takes the town's exit. Its ramp ends at the gate, or
//!   hands off to the facility's street chain when Facility streets is on.
//! - A pickup in another town takes that town's exit too, unless the
//!   shipper's street chain was joined onto the route (Facility streets on,
//!   and the facility has a real chain). Before 2026-12-10 every such pickup
//!   drove a two-mile "service road" with a 30 and a 15 on it, Facility
//!   streets or not (owner's drive into Sheridan, Wyoming).
//! - A pickup in the town the truck is already in drives its approach: there
//!   is no highway to leave.

use crate::data::world_models::Route;

/// How this drive reaches its facility.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrivalWay {
    /// Off the highway at the arrival town's exit; the ramp ends at the gate
    /// or at the start of the facility's streets.
    TownExit,
    /// The route itself runs to the gate: the town's own streets, or a
    /// highway with the facility's street chain on the end.
    RouteEnd,
}

/// Which drive is being decided for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveKind {
    Pickup,
    Delivery,
    /// The driving school's practice drive, which ends with its lesson.
    School,
}

impl ArrivalWay {
    /// The arrival for a drive of `kind` over `route`. `ends_on_streets` is
    /// whether the route carries a facility approach of its own (the trip's
    /// `facility_approach_start_leg`): a same-town approach, or a street
    /// chain joined onto a corridor.
    pub fn for_drive(kind: DriveKind, ends_on_streets: bool) -> Self {
        match kind {
            DriveKind::Delivery => ArrivalWay::TownExit,
            DriveKind::Pickup if !ends_on_streets => ArrivalWay::TownExit,
            DriveKind::Pickup | DriveKind::School => ArrivalWay::RouteEnd,
        }
    }

    /// Whether the drive leaves the highway at the arrival town's exit.
    pub fn by_town_exit(self) -> bool {
        self == ArrivalWay::TownExit
    }

    /// The agent server's word for it.
    pub fn label(self) -> &'static str {
        match self {
            ArrivalWay::TownExit => "town_exit",
            ArrivalWay::RouteEnd => "route_end",
        }
    }
}

/// Whether a facility approach is a real street chain: more than one street,
/// with posted street speeds. A single leg is the synthetic access road every
/// facility had in 1.8, which no arrival drives any more except a same-town
/// pickup's.
pub fn is_street_chain(approach: &Route) -> bool {
    approach.legs.len() >= 2 && approach.legs.iter().any(|leg| leg.local_speed_mph > 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrival_way_table() {
        use ArrivalWay::*;
        use DriveKind::*;
        let table = [
            (Delivery, false, TownExit),
            (Delivery, true, TownExit),
            (Pickup, false, TownExit),
            (Pickup, true, RouteEnd),
            (School, false, RouteEnd),
            (School, true, RouteEnd),
        ];
        for (kind, streets, want) in table {
            assert_eq!(
                ArrivalWay::for_drive(kind, streets),
                want,
                "{kind:?} {streets}"
            );
        }
    }
}
