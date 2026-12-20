//! Voluntary carrier changes for employed company drivers.

use crate::data::world::{air_miles, World};
use crate::models::business_constants::is_owner_operator;
use crate::models::career_ladder::rank_for_level;
use crate::models::carriers::{carrier_catalog, CarrierOpening};
use crate::models::enforcement::{
    licence_band, record_band, standing_band, standing_cause, CAUSE_DEBT, CAUSE_LICENCE,
    CAUSE_RECORD, LAST_CHANCE_CARRIER_KEY, REPUTATION_TERMINATION, TRUST_FULL, TRUST_POOR,
};
use crate::models::profile::Profile;
use crate::models::solvency::{company_debt_ceiling, debt_owed};
use crate::sim::hos::HosRules;

#[cfg(test)]
mod tests;

pub const MOVE_UP_LEVEL: i64 = 4;

#[derive(Debug, PartialEq, Eq)]
pub enum CarrierMoveStatus {
    Unavailable,
    Blocked(Vec<String>),
    Available,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpeningScope {
    KeepHome,
    Relocate,
}

#[derive(Debug, PartialEq)]
pub enum CarrierMovePage {
    Browse(OpeningScope),
    Confirm(OpeningScope, CarrierOpening),
}

pub enum CarrierMoveEvent {
    Relocate,
    Review(CarrierOpening),
    Back,
}

impl CarrierMovePage {
    pub fn next(&self, event: CarrierMoveEvent) -> Option<Self> {
        use CarrierMoveEvent::*;
        use OpeningScope::KeepHome;
        match (self, event) {
            (Self::Browse(KeepHome), Relocate) => Some(Self::Browse(OpeningScope::Relocate)),
            (Self::Browse(scope), Review(opening))
                if opening.moves_home == (*scope == OpeningScope::Relocate) =>
            {
                Some(Self::Confirm(*scope, opening))
            }
            (Self::Browse(OpeningScope::Relocate), Back) => Some(Self::Browse(KeepHome)),
            (Self::Confirm(scope, _), Back) => Some(Self::Browse(*scope)),
            _ => None,
        }
    }
}

/// "Hold a clear CDL.", in this career's licence words.
fn hold_a_clear_licence(profile: &Profile) -> String {
    match profile.home_words().licence() {
        Some(licence) => format!("Hold a clear {licence}."),
        None => "Hold a clear CDL.".to_string(),
    }
}

pub fn carrier_move_status(profile: &Profile) -> CarrierMoveStatus {
    let Some(carrier) = profile.hiring_carrier() else {
        return CarrierMoveStatus::Unavailable;
    };
    if is_owner_operator(&profile.business_status) {
        return CarrierMoveStatus::Unavailable;
    }
    let mut reasons = Vec::new();
    if profile.active_trip.is_some() {
        reasons.push("Finish your current load before changing carriers.".to_string());
    }
    if profile.pay_advance >= 1.0 {
        reasons.push("Settle the pay advance on your current load.".to_string());
    }
    if carrier.key == LAST_CHANCE_CARRIER_KEY {
        if profile.career.level() < MOVE_UP_LEVEL {
            reasons.push(format!(
                "Reach level {MOVE_UP_LEVEL}: {}.",
                rank_for_level(MOVE_UP_LEVEL).title
            ));
        }
        if standing_band(profile) != TRUST_FULL {
            reasons.push(match standing_cause(profile) {
                CAUSE_LICENCE => hold_a_clear_licence(profile),
                CAUSE_RECORD => "Let your driving record clear the carrier's review.".to_string(),
                CAUSE_DEBT => "Pay down what you owe.".to_string(),
                _ => "Bring dispatch trust back to full with clean on-time runs.".to_string(),
            });
        }
    } else if licence_band(profile) != TRUST_FULL {
        reasons.push(hold_a_clear_licence(profile));
    } else if record_band(profile) == TRUST_POOR {
        reasons.push("Let your driving record clear the carrier's review.".to_string());
    } else if profile.career.reputation < REPUTATION_TERMINATION {
        reasons.push("Rebuild dispatch trust with clean on-time runs.".to_string());
    }
    if carrier.key != LAST_CHANCE_CARRIER_KEY && debt_owed(profile) >= company_debt_ceiling(profile)
    {
        reasons.push("Pay down what you owe.".to_string());
    }
    if reasons.is_empty() {
        CarrierMoveStatus::Available
    } else {
        CarrierMoveStatus::Blocked(reasons)
    }
}

pub fn carrier_move_openings(profile: &Profile, world: &World) -> Vec<CarrierOpening> {
    if carrier_move_status(profile) != CarrierMoveStatus::Available {
        return Vec::new();
    }
    let Some(current) = profile.hiring_carrier() else {
        return Vec::new();
    };
    let home = world.resolve_city_key(&profile.driver_home_city());
    let Some(origin) = world.cities.get(&home) else {
        return Vec::new();
    };
    let mut openings: Vec<_> = carrier_catalog()
        .values()
        .filter(|c| {
            c.key != current.key
                && c.key != profile.driving_record.let_go_by
                && c.key != LAST_CHANCE_CARRIER_KEY
        })
        .filter_map(|c| {
            let nearby = c.hiring_terminal_city(world, &home);
            let moves_home = nearby.is_none();
            let terminal = nearby.or_else(|| {
                c.terminal_city_keys
                    .iter()
                    .filter_map(|key| world.cities.get(key).map(|city| (key, city)))
                    .filter(|(key, city)| {
                        !city.no_freight && c.hiring_terminal_city(world, key).is_some()
                    })
                    .min_by(|(a_key, a), (b_key, b)| {
                        air_miles(origin.lat, origin.lon, a.lat, a.lon)
                            .total_cmp(&air_miles(origin.lat, origin.lon, b.lat, b.lon))
                            .then_with(|| a_key.cmp(b_key))
                    })
                    .map(|(key, _)| key.clone())
            })?;
            let city = world.cities.get(&terminal)?;
            Some((
                air_miles(origin.lat, origin.lon, city.lat, city.lon),
                CarrierOpening {
                    carrier: c,
                    home_city: if moves_home {
                        terminal.clone()
                    } else {
                        home.clone()
                    },
                    terminal_city: terminal,
                    moves_home,
                },
            ))
        })
        .collect();
    openings.sort_by(|(a_mi, a), (b_mi, b)| {
        a_mi.total_cmp(b_mi)
            .then_with(|| a.carrier.key.cmp(&b.carrier.key))
    });
    openings.into_iter().map(|(_, opening)| opening).collect()
}

pub fn apply_carrier_move(
    profile: &mut Profile,
    world: &World,
    opening: &CarrierOpening,
) -> Option<String> {
    if !carrier_move_openings(profile, world).contains(opening) {
        return None;
    }
    let former = profile.carrier_name.clone();
    let rules = HosRules::for_jurisdiction(&world.city(&opening.terminal_city).ok()?.state);
    if profile.home_city.trim().is_empty()
        && !opening.moves_home
        && opening.home_city != opening.terminal_city
    {
        profile.home_city = opening.home_city.clone();
    }
    profile.join_carrier_opening(opening);
    profile.truck_conditions.clear();
    profile.provision_truck_condition(&profile.active_truck_key(), None);
    profile.hos.set_rules(rules);
    let terminal = world.spoken_city(&opening.terminal_city, None);
    let moved = if opening.moves_home {
        format!(" Your home is now {terminal}.")
    } else {
        String::new()
    };
    Some(format!(
        "{} hires you away from {former}. Your level and record come with you. You start at their \
         {terminal} terminal, where your assigned truck is waiting.{moved}",
        opening.carrier.name
    ))
}
