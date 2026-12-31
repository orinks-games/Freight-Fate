//! Portfolios count completed freight deliveries, never cities passed or
//! credentials held. The settlement caller excludes bobtail drives.
use super::{add_unique_stat, list_stat, AchievementProfile};
use crate::models::jobs::CargoType;

const TABLE: [&str; 3] = ["grain", "food", "liquid_food"];
const PRAIRIE: [&str; 3] = ["fargo_nd_us", "winnipeg_mb_ca", "saskatoon_sk_ca"];

pub struct Delivery<'a> {
    pub cargo: &'a CargoType,
    pub destination: &'a str,
    pub mountain: bool,
    pub on_time: bool,
    pub team_miles: f64,
    pub cargo_damage_pct: f64,
    pub speeding_tickets: i64,
}

fn completes(
    profile: &mut dyn AchievementProfile,
    key: &str,
    required: &[&str],
    item: &str,
) -> bool {
    if !required.contains(&item) {
        return false;
    }
    add_unique_stat(profile, key, item);
    let seen = list_stat(profile, key);
    required
        .iter()
        .all(|&target| seen.iter().any(|s| s == target))
}

pub fn careful_badges(
    profile: &mut dyn AchievementProfile,
    load: Delivery<'_>,
) -> Vec<&'static str> {
    let mut badges = Vec::new();
    if !load.on_time
        || load.team_miles != 0.0
        || load.cargo_damage_pct != 0.0
        || load.speeding_tickets != 0
    {
        return badges;
    }
    if load.mountain && load.cargo.needs_reefer() {
        badges.push("cold_summit");
    }
    if completes(profile, "careful_table", &TABLE, load.cargo.key) {
        badges.push("farm_to_table");
    }
    if completes(profile, "careful_prairie", &PRAIRIE, load.destination) {
        badges.push("prairie_triangle");
    }
    badges
}
