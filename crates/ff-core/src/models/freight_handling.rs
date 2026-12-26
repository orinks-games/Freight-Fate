//! The real-time work heard at each end of a load. Business time comes
//! from the pickup or delivery plan and is independent of the sound.

use super::jobs::CargoType;
use crate::sim::livestock::LIVESTOCK_CARGO_KEY;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FreightHandling {
    SwapLoaded,
    SwapEmpty,
    FreightLoad,
    FreightUnload,
    BulkLoad,
    BulkUnload,
    CattleLoad,
    CattleUnload,
}

impl FreightHandling {
    pub const ALL: [Self; 8] = [
        Self::SwapLoaded,
        Self::SwapEmpty,
        Self::FreightLoad,
        Self::FreightUnload,
        Self::BulkLoad,
        Self::BulkUnload,
        Self::CattleLoad,
        Self::CattleUnload,
    ];

    pub fn pickup(cargo: &CargoType, drop_hook: bool) -> Self {
        if drop_hook {
            Self::SwapLoaded
        } else if cargo.key == LIVESTOCK_CARGO_KEY {
            Self::CattleLoad
        } else if cargo.tank {
            Self::BulkLoad
        } else {
            Self::FreightLoad
        }
    }

    pub fn delivery(cargo: &CargoType, drop_hook: bool) -> Self {
        if drop_hook {
            Self::SwapEmpty
        } else if cargo.key == LIVESTOCK_CARGO_KEY {
            Self::CattleUnload
        } else if cargo.tank {
            Self::BulkUnload
        } else {
            Self::FreightUnload
        }
    }

    pub const fn cue(self) -> &'static str {
        match self {
            Self::SwapLoaded => "poi/swap_loaded",
            Self::SwapEmpty => "poi/swap_empty",
            Self::FreightLoad => "poi/freight_load",
            Self::FreightUnload => "poi/freight_unload",
            Self::BulkLoad => "poi/bulk_load",
            Self::BulkUnload => "poi/bulk_unload",
            Self::CattleLoad => "poi/cattle_load",
            Self::CattleUnload => "poi/cattle_unload",
        }
    }

    pub const fn seconds(self) -> f64 {
        match self {
            Self::SwapLoaded | Self::SwapEmpty => 8.0,
            _ => 7.0,
        }
    }
}

pub const LEGACY_FREIGHT_CUE: &str = "poi/dock_and_deliver";

pub fn is_freight_handling_cue(key: &str) -> bool {
    key == LEGACY_FREIGHT_CUE
        || FreightHandling::ALL
            .iter()
            .any(|handling| handling.cue() == key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::jobs::{cargo_type, CARGO_CATALOG};

    #[test]
    fn freight_handling_follows_the_plan_and_cargo() {
        let general = cargo_type("general").unwrap();
        let cattle = cargo_type(LIVESTOCK_CARGO_KEY).unwrap();
        let liquid = CARGO_CATALOG.values().find(|cargo| cargo.tank).unwrap();
        for (cargo, drop_hook, pickup, delivery, seconds) in [
            (general, true, "poi/swap_loaded", "poi/swap_empty", 8.0),
            (
                general,
                false,
                "poi/freight_load",
                "poi/freight_unload",
                7.0,
            ),
            (liquid, false, "poi/bulk_load", "poi/bulk_unload", 7.0),
            (cattle, false, "poi/cattle_load", "poi/cattle_unload", 7.0),
        ] {
            let pickup_handling = FreightHandling::pickup(cargo, drop_hook);
            let delivery_handling = FreightHandling::delivery(cargo, drop_hook);
            assert_eq!(pickup_handling.cue(), pickup);
            assert_eq!(delivery_handling.cue(), delivery);
            assert_eq!(pickup_handling.seconds(), seconds);
            assert_eq!(delivery_handling.seconds(), seconds);
        }
    }
}
