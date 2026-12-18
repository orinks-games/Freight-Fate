//! Apple Game Center service for iPhone and iPad.
//!
//! Wraps [`hearken_game_center::GameCenter`] with Freight Fate's achievement
//! mapping and career leaderboard sync. Off iOS, [`GameCenterService::native`]
//! is dormant and every call is a safe no-op.

use std::collections::{HashMap, HashSet};

use ff_core::models::profile::Profile;
use hearken_game_center::{
    AuthState, DashboardPage, GameCenter, GameCenterBackend, GameCenterEvent, PlayerInfo,
};

/// Game Center leaderboard IDs for Freight Fate (`net.orinks.freightfate`).
pub const LB_TOTAL_MILES: &str = "net.orinks.freightfate.lb.total_miles";
pub const LB_DELIVERIES: &str = "net.orinks.freightfate.lb.deliveries";
pub const LB_TOTAL_EARNINGS: &str = "net.orinks.freightfate.lb.total_earnings";
pub const LB_CAREER_LEVEL: &str = "net.orinks.freightfate.lb.career_level";
pub const LB_ON_TIME_STREAK: &str = "net.orinks.freightfate.lb.on_time_streak";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeaderboardSpec {
    pub id: &'static str,
    pub name: &'static str,
}

pub const LEADERBOARDS: &[LeaderboardSpec] = &[
    LeaderboardSpec {
        id: LB_TOTAL_MILES,
        name: "Total Miles Driven",
    },
    LeaderboardSpec {
        id: LB_DELIVERIES,
        name: "Completed Deliveries",
    },
    LeaderboardSpec {
        id: LB_TOTAL_EARNINGS,
        name: "Lifetime Earnings",
    },
    LeaderboardSpec {
        id: LB_CAREER_LEVEL,
        name: "Career Level",
    },
    LeaderboardSpec {
        id: LB_ON_TIME_STREAK,
        name: "On-Time Delivery Streak",
    },
];

/// Mapping from a Freight Fate catalog achievement ID to its App Store Connect
/// Game Center achievement ID and point value.
///
/// Apple Game Center caps an app at 100 achievements and 1,000 total points.
/// Freight Fate's full in-game catalog has 184 badges, so this table selects
/// 100 progression-defining milestones across every category totaling 1,000
/// points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameCenterAchievement {
    pub catalog_id: &'static str,
    pub game_center_id: &'static str,
    pub points: u16,
}

pub const ACHIEVEMENT_MAP: &[GameCenterAchievement] = &[
    // Career & Rank (25 achievements, 285 pts)
    GameCenterAchievement {
        catalog_id: "first_day",
        game_center_id: "net.orinks.freightfate.ach.first_day",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "five_deliveries",
        game_center_id: "net.orinks.freightfate.ach.five_deliveries",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "ten_deliveries",
        game_center_id: "net.orinks.freightfate.ach.ten_deliveries",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "twenty_five_deliveries",
        game_center_id: "net.orinks.freightfate.ach.twenty_five_deliveries",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "fifty_deliveries",
        game_center_id: "net.orinks.freightfate.ach.fifty_deliveries",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "hundred_deliveries",
        game_center_id: "net.orinks.freightfate.ach.hundred_deliveries",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "thousand_miles",
        game_center_id: "net.orinks.freightfate.ach.thousand_miles",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "ten_thousand_miles",
        game_center_id: "net.orinks.freightfate.ach.ten_thousand_miles",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "fifty_thousand_miles",
        game_center_id: "net.orinks.freightfate.ach.fifty_thousand_miles",
        points: 15,
    },
    GameCenterAchievement {
        catalog_id: "level_five",
        game_center_id: "net.orinks.freightfate.ach.level_five",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "level_ten",
        game_center_id: "net.orinks.freightfate.ach.level_ten",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "level_fifteen",
        game_center_id: "net.orinks.freightfate.ach.level_fifteen",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "level_thirty",
        game_center_id: "net.orinks.freightfate.ach.level_thirty",
        points: 20,
    },
    GameCenterAchievement {
        catalog_id: "owner_operator_buyin",
        game_center_id: "net.orinks.freightfate.ach.owner_operator_buyin",
        points: 15,
    },
    GameCenterAchievement {
        catalog_id: "authority_active",
        game_center_id: "net.orinks.freightfate.ach.authority_active",
        points: 15,
    },
    GameCenterAchievement {
        catalog_id: "level_three",
        game_center_id: "net.orinks.freightfate.ach.level_three",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "garage_repair",
        game_center_id: "net.orinks.freightfate.ach.garage_repair",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "roadside_fix",
        game_center_id: "net.orinks.freightfate.ach.roadside_fix",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "bobtail_done",
        game_center_id: "net.orinks.freightfate.ach.bobtail_done",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "month_on_road",
        game_center_id: "net.orinks.freightfate.ach.month_on_road",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "top_reputation",
        game_center_id: "net.orinks.freightfate.ach.top_reputation",
        points: 15,
    },
    GameCenterAchievement {
        catalog_id: "two_hundred_deliveries",
        game_center_id: "net.orinks.freightfate.ach.two_hundred_deliveries",
        points: 20,
    },
    GameCenterAchievement {
        catalog_id: "hundred_k_miles",
        game_center_id: "net.orinks.freightfate.ach.hundred_k_miles",
        points: 25,
    },
    GameCenterAchievement {
        catalog_id: "level_twenty_five",
        game_center_id: "net.orinks.freightfate.ach.level_twenty_five",
        points: 15,
    },
    GameCenterAchievement {
        catalog_id: "max_level",
        game_center_id: "net.orinks.freightfate.ach.max_level",
        points: 25,
    },
    // Business & Fleet (11 achievements, 130 pts)
    GameCenterAchievement {
        catalog_id: "twenty_five_grand",
        game_center_id: "net.orinks.freightfate.ach.twenty_five_grand",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "hundred_grand",
        game_center_id: "net.orinks.freightfate.ach.hundred_grand",
        points: 15,
    },
    GameCenterAchievement {
        catalog_id: "half_million_earned",
        game_center_id: "net.orinks.freightfate.ach.half_million_earned",
        points: 15,
    },
    GameCenterAchievement {
        catalog_id: "first_upgrade",
        game_center_id: "net.orinks.freightfate.ach.first_upgrade",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "all_upgrades",
        game_center_id: "net.orinks.freightfate.ach.all_upgrades",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "three_trucks",
        game_center_id: "net.orinks.freightfate.ach.three_trucks",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "big_payday",
        game_center_id: "net.orinks.freightfate.ach.big_payday",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "quarter_million_bank",
        game_center_id: "net.orinks.freightfate.ach.quarter_million_bank",
        points: 15,
    },
    GameCenterAchievement {
        catalog_id: "fleet_upgrade",
        game_center_id: "net.orinks.freightfate.ach.fleet_upgrade",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "five_tractors",
        game_center_id: "net.orinks.freightfate.ach.five_tractors",
        points: 15,
    },
    GameCenterAchievement {
        catalog_id: "every_fleet_tier",
        game_center_id: "net.orinks.freightfate.ach.every_fleet_tier",
        points: 15,
    },
    // Out on the Road & Driving Skill (28 achievements, 265 pts)
    GameCenterAchievement {
        catalog_id: "first_delivery",
        game_center_id: "net.orinks.freightfate.ach.first_delivery",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "first_on_time",
        game_center_id: "net.orinks.freightfate.ach.first_on_time",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "clean_delivery",
        game_center_id: "net.orinks.freightfate.ach.clean_delivery",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "speed_limit_saint",
        game_center_id: "net.orinks.freightfate.ach.speed_limit_saint",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "long_haul",
        game_center_id: "net.orinks.freightfate.ach.long_haul",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "coast_to_coast",
        game_center_id: "net.orinks.freightfate.ach.coast_to_coast",
        points: 15,
    },
    GameCenterAchievement {
        catalog_id: "perfect_streak",
        game_center_id: "net.orinks.freightfate.ach.perfect_streak",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "mountain_clean",
        game_center_id: "net.orinks.freightfate.ach.mountain_clean",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "manual_driver",
        game_center_id: "net.orinks.freightfate.ach.manual_driver",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "hazmat_load",
        game_center_id: "net.orinks.freightfate.ach.hazmat_load",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "reefer_load",
        game_center_id: "net.orinks.freightfate.ach.reefer_load",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "heavy_haul_load",
        game_center_id: "net.orinks.freightfate.ach.heavy_haul_load",
        points: 15,
    },
    GameCenterAchievement {
        catalog_id: "high_value_load",
        game_center_id: "net.orinks.freightfate.ach.high_value_load",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "securement_load",
        game_center_id: "net.orinks.freightfate.ach.securement_load",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "tank_load",
        game_center_id: "net.orinks.freightfate.ach.tank_load",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "doubles_load",
        game_center_id: "net.orinks.freightfate.ach.doubles_load",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "port_load",
        game_center_id: "net.orinks.freightfate.ach.port_load",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "lcv_load",
        game_center_id: "net.orinks.freightfate.ach.lcv_load",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "max_gross_load",
        game_center_id: "net.orinks.freightfate.ach.max_gross_load",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "midnight_delivery",
        game_center_id: "net.orinks.freightfate.ach.midnight_delivery",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "dawn_run",
        game_center_id: "net.orinks.freightfate.ach.dawn_run",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "fuel_fumes",
        game_center_id: "net.orinks.freightfate.ach.fuel_fumes",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "spotless_long",
        game_center_id: "net.orinks.freightfate.ach.spotless_long",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "jake_only_descent",
        game_center_id: "net.orinks.freightfate.ach.jake_only_descent",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "predictive_crest",
        game_center_id: "net.orinks.freightfate.ach.predictive_crest",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "five_hundred_mile_run",
        game_center_id: "net.orinks.freightfate.ach.five_hundred_mile_run",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "first_drop_hook",
        game_center_id: "net.orinks.freightfate.ach.first_drop_hook",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "night_shift_regular",
        game_center_id: "net.orinks.freightfate.ach.night_shift_regular",
        points: 10,
    },
    // The Working Day (10 achievements, 70 pts)
    GameCenterAchievement {
        catalog_id: "first_rest_stop",
        game_center_id: "net.orinks.freightfate.ach.first_rest_stop",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "route_refuel",
        game_center_id: "net.orinks.freightfate.ach.route_refuel",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "inspection",
        game_center_id: "net.orinks.freightfate.ach.inspection",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "scale_regular",
        game_center_id: "net.orinks.freightfate.ach.scale_regular",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "hazard_avoided",
        game_center_id: "net.orinks.freightfate.ach.hazard_avoided",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "construction_zone",
        game_center_id: "net.orinks.freightfate.ach.construction_zone",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "break_taken",
        game_center_id: "net.orinks.freightfate.ach.break_taken",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "slept_on_route",
        game_center_id: "net.orinks.freightfate.ach.slept_on_route",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "first_ticket",
        game_center_id: "net.orinks.freightfate.ach.first_ticket",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "coffee_regular",
        game_center_id: "net.orinks.freightfate.ach.coffee_regular",
        points: 10,
    },
    // Weather & Seasons (9 achievements, 85 pts)
    GameCenterAchievement {
        catalog_id: "rain_driver",
        game_center_id: "net.orinks.freightfate.ach.rain_driver",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "winter_or_wind",
        game_center_id: "net.orinks.freightfate.ach.winter_or_wind",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "storm_driving",
        game_center_id: "net.orinks.freightfate.ach.storm_driving",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "four_seasons",
        game_center_id: "net.orinks.freightfate.ach.four_seasons",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "low_visibility",
        game_center_id: "net.orinks.freightfate.ach.low_visibility",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "winter_delivery",
        game_center_id: "net.orinks.freightfate.ach.winter_delivery",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "desert_summer",
        game_center_id: "net.orinks.freightfate.ach.desert_summer",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "weather_collector",
        game_center_id: "net.orinks.freightfate.ach.weather_collector",
        points: 15,
    },
    GameCenterAchievement {
        catalog_id: "christmas_delivery",
        game_center_id: "net.orinks.freightfate.ach.christmas_delivery",
        points: 10,
    },
    // Places on the Map & Radio (13 achievements, 125 pts)
    GameCenterAchievement {
        catalog_id: "state_crossing",
        game_center_id: "net.orinks.freightfate.ach.state_crossing",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "fifteen_states",
        game_center_id: "net.orinks.freightfate.ach.fifteen_states",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "thirty_states",
        game_center_id: "net.orinks.freightfate.ach.thirty_states",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "all_regions",
        game_center_id: "net.orinks.freightfate.ach.all_regions",
        points: 15,
    },
    GameCenterAchievement {
        catalog_id: "route66_run",
        game_center_id: "net.orinks.freightfate.ach.route66_run",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "radio_dial_wanderer",
        game_center_id: "net.orinks.freightfate.ach.radio_dial_wanderer",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "twenty_five_cities",
        game_center_id: "net.orinks.freightfate.ach.twenty_five_cities",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "seventy_five_cities",
        game_center_id: "net.orinks.freightfate.ach.seventy_five_cities",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "hundred_fifty_cities",
        game_center_id: "net.orinks.freightfate.ach.hundred_fifty_cities",
        points: 15,
    },
    GameCenterAchievement {
        catalog_id: "texas_triangle",
        game_center_id: "net.orinks.freightfate.ach.texas_triangle",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "radio_faded_out",
        game_center_id: "net.orinks.freightfate.ach.radio_faded_out",
        points: 5,
    },
    GameCenterAchievement {
        catalog_id: "radio_fringe_catch",
        game_center_id: "net.orinks.freightfate.ach.radio_fringe_catch",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "radio_three_states",
        game_center_id: "net.orinks.freightfate.ach.radio_three_states",
        points: 10,
    },
    // Deep Cuts / Hidden (4 achievements, 40 pts)
    GameCenterAchievement {
        catalog_id: "ten_four_day",
        game_center_id: "net.orinks.freightfate.ach.ten_four_day",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "eighty_eight_mph",
        game_center_id: "net.orinks.freightfate.ach.eighty_eight_mph",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "fifty_five_mph",
        game_center_id: "net.orinks.freightfate.ach.fifty_five_mph",
        points: 10,
    },
    GameCenterAchievement {
        catalog_id: "new_year_run",
        game_center_id: "net.orinks.freightfate.ach.new_year_run",
        points: 10,
    },
];

/// Look up the Game Center achievement ID for a Freight Fate catalog badge.
pub fn game_center_achievement_id(catalog_id: &str) -> Option<&'static str> {
    ACHIEVEMENT_MAP
        .iter()
        .find(|entry| entry.catalog_id == catalog_id)
        .map(|entry| entry.game_center_id)
}

/// Extracted leaderboard values for one or more careers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LeaderboardSnapshot {
    pub total_miles: i64,
    pub deliveries: i64,
    pub total_earnings: i64,
    pub career_level: i64,
    pub on_time_streak: i64,
}

impl LeaderboardSnapshot {
    pub fn from_profile(profile: &Profile) -> Self {
        if profile.integrity_modified {
            return Self::default();
        }
        Self {
            total_miles: profile.career.total_miles.round().max(0.0) as i64,
            deliveries: profile.career.deliveries.max(0),
            total_earnings: profile.career.total_earnings.round().max(0.0) as i64,
            career_level: profile.career.level().max(0),
            on_time_streak: profile.career.on_time_streak.max(0),
        }
    }

    pub fn merge_max(&mut self, other: Self) {
        self.total_miles = self.total_miles.max(other.total_miles);
        self.deliveries = self.deliveries.max(other.deliveries);
        self.total_earnings = self.total_earnings.max(other.total_earnings);
        self.career_level = self.career_level.max(other.career_level);
        self.on_time_streak = self.on_time_streak.max(other.on_time_streak);
    }
}

pub struct GameCenterService {
    inner: GameCenter,
    reported_achievements: HashSet<&'static str>,
    submitted_scores: HashMap<&'static str, i64>,
    manual_auth_requested: bool,
    pending_menu_notice: Option<String>,
}

impl Default for GameCenterService {
    fn default() -> Self {
        Self::dormant()
    }
}

impl GameCenterService {
    /// Native platform bridge: live GameKit on iOS, dormant on desktop/Android.
    pub fn native() -> Self {
        Self::from_inner(GameCenter::native())
    }

    /// Dormant bridge that never touches GameKit (used in headless runs/tests).
    pub fn dormant() -> Self {
        Self::from_inner(GameCenter::dormant())
    }

    /// Custom backend (such as `FakeBackend` in tests).
    pub fn with_backend(backend: Box<dyn GameCenterBackend>) -> Self {
        Self::from_inner(GameCenter::with_backend(backend))
    }

    fn from_inner(inner: GameCenter) -> Self {
        Self {
            inner,
            reported_achievements: HashSet::new(),
            submitted_scores: HashMap::new(),
            manual_auth_requested: false,
            pending_menu_notice: None,
        }
    }

    /// Start automatic Game Center authentication once the window is ready.
    pub fn start(&mut self) {
        self.inner.authenticate();
    }

    /// Player-initiated sign-in from the Game Center menu.
    pub fn authenticate_from_menu(&mut self) {
        self.manual_auth_requested = true;
        self.inner.authenticate();
    }

    pub fn is_available(&self) -> bool {
        self.inner.is_available()
    }

    pub fn is_authenticated(&self) -> bool {
        self.inner.is_authenticated()
    }

    pub fn auth_state(&self) -> &AuthState {
        self.inner.auth_state()
    }

    pub fn player(&self) -> Option<&PlayerInfo> {
        self.inner.player()
    }

    pub fn show_dashboard(&mut self, page: DashboardPage) {
        self.inner.show_dashboard(page);
    }

    /// Report a newly earned Freight Fate achievement to Game Center with banner.
    pub fn report_live_unlock(&mut self, catalog_id: &str) -> bool {
        let Some(gc_id) = game_center_achievement_id(catalog_id) else {
            return false;
        };
        if !self.inner.is_authenticated() || self.reported_achievements.contains(gc_id) {
            return false;
        }
        self.reported_achievements.insert(gc_id);
        self.inner.unlock_achievement(gc_id);
        true
    }

    /// Quietly backfill already-earned achievements without banner spam.
    pub fn backfill_achievements<I, S>(&mut self, catalog_ids: I) -> usize
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        if !self.inner.is_authenticated() {
            return 0;
        }
        let mut count = 0;
        for id in catalog_ids {
            let Some(gc_id) = game_center_achievement_id(id.as_ref()) else {
                continue;
            };
            if self.reported_achievements.insert(gc_id) {
                self.inner.unlock_achievement_silent(gc_id);
                count += 1;
            }
        }
        count
    }

    /// Submit improved leaderboard scores from a single profile.
    pub fn sync_profile_scores(&mut self, profile: &Profile) -> usize {
        self.submit_snapshot(LeaderboardSnapshot::from_profile(profile))
    }

    /// Submit the highest leaderboard scores across a set of profiles.
    pub fn sync_best_scores<'a, I>(&mut self, profiles: I) -> usize
    where
        I: IntoIterator<Item = &'a Profile>,
    {
        let mut best = LeaderboardSnapshot::default();
        for profile in profiles {
            best.merge_max(LeaderboardSnapshot::from_profile(profile));
        }
        self.submit_snapshot(best)
    }

    /// Force a fresh sync of achievements and scores (e.g. from the Game Center
    /// menu's Sync progress now option).
    pub fn force_sync<'a, I, S, P>(&mut self, catalog_ids: I, profiles: P) -> (usize, usize)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
        P: IntoIterator<Item = &'a Profile>,
    {
        if !self.inner.is_authenticated() {
            return (0, 0);
        }
        self.reported_achievements.clear();
        self.submitted_scores.clear();
        let achievements = self.backfill_achievements(catalog_ids);
        let scores = self.sync_best_scores(profiles);
        (achievements, scores)
    }

    fn submit_snapshot(&mut self, snapshot: LeaderboardSnapshot) -> usize {
        if !self.inner.is_authenticated() {
            return 0;
        }
        let pairs = [
            (LB_TOTAL_MILES, snapshot.total_miles),
            (LB_DELIVERIES, snapshot.deliveries),
            (LB_TOTAL_EARNINGS, snapshot.total_earnings),
            (LB_CAREER_LEVEL, snapshot.career_level),
            (LB_ON_TIME_STREAK, snapshot.on_time_streak),
        ];
        let mut submitted = 0;
        for (leaderboard_id, score) in pairs {
            if score <= 0 {
                continue;
            }
            let previous = self
                .submitted_scores
                .get(leaderboard_id)
                .copied()
                .unwrap_or(0);
            if score > previous {
                self.submitted_scores.insert(leaderboard_id, score);
                self.inner.submit_score(leaderboard_id, score);
                submitted += 1;
            }
        }
        submitted
    }

    /// Drain GameKit events and update internal state. Returns `true` when the
    /// player just became authenticated so the caller can backfill progress.
    pub fn poll(&mut self) -> bool {
        let mut just_authenticated = false;
        for event in self.inner.poll() {
            match event {
                GameCenterEvent::Authenticated(player) => {
                    just_authenticated = true;
                    if self.manual_auth_requested {
                        self.manual_auth_requested = false;
                        self.pending_menu_notice = Some(format!(
                            "Signed in to Game Center as {}.",
                            player.display_name
                        ));
                    }
                }
                GameCenterEvent::AuthFailed(_reason) => {
                    // Pending writes were dropped by hearken-game-center on
                    // failure, so allow them to be re-submitted after a retry.
                    self.reported_achievements.clear();
                    self.submitted_scores.clear();
                    if self.manual_auth_requested {
                        self.manual_auth_requested = false;
                        self.pending_menu_notice = Some(
                            "Could not sign in to Game Center. Check Game Center in iOS Settings."
                                .to_string(),
                        );
                    }
                }
                GameCenterEvent::AchievementReported {
                    id,
                    error: Some(err),
                    ..
                } => {
                    log::warn!("game_center: achievement {id} failed: {err}");
                    self.reported_achievements.remove(id.as_str());
                }
                GameCenterEvent::ScoreSubmitted {
                    leaderboard_id,
                    score,
                    error: Some(err),
                } => {
                    log::warn!("game_center: score {score} for {leaderboard_id} failed: {err}");
                    if self.submitted_scores.get(leaderboard_id.as_str()) == Some(&score) {
                        self.submitted_scores.remove(leaderboard_id.as_str());
                    }
                }
                GameCenterEvent::DashboardOpened => {
                    log::debug!("game_center: dashboard opened");
                }
                GameCenterEvent::DashboardClosed => {
                    log::debug!("game_center: dashboard closed");
                }
                _ => {}
            }
        }
        just_authenticated
    }

    /// Take a one-shot spoken notice for the Game Center menu, if any.
    pub fn take_menu_notice(&mut self) -> Option<String> {
        self.pending_menu_notice.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ff_core::achievements::{achievement_by_id, is_retired};
    use hearken_game_center::FakeBackend;

    fn sample_player() -> PlayerInfo {
        PlayerInfo {
            game_player_id: "G:1".into(),
            team_player_id: "T:1".into(),
            display_name: "Road Star".into(),
            alias: "Road Star".into(),
            is_underage: false,
        }
    }

    #[test]
    fn achievement_map_matches_catalog_and_apple_limits() {
        assert_eq!(ACHIEVEMENT_MAP.len(), 100);
        let mut seen_catalog = HashSet::new();
        let mut seen_gc = HashSet::new();
        let mut total_points: u32 = 0;

        for entry in ACHIEVEMENT_MAP {
            assert!(
                achievement_by_id(entry.catalog_id).is_some(),
                "unknown catalog achievement {}",
                entry.catalog_id
            );
            assert!(
                !is_retired(entry.catalog_id),
                "retired achievement {} should not be mapped",
                entry.catalog_id
            );
            assert!(
                seen_catalog.insert(entry.catalog_id),
                "duplicate catalog id {}",
                entry.catalog_id
            );
            assert!(
                seen_gc.insert(entry.game_center_id),
                "duplicate game center id {}",
                entry.game_center_id
            );
            assert!(entry
                .game_center_id
                .starts_with("net.orinks.freightfate.ach."));
            assert!((1..=100).contains(&entry.points));
            total_points += u32::from(entry.points);
        }
        assert_eq!(total_points, 1000);
    }

    #[test]
    fn leaderboards_have_unique_reverse_dns_ids() {
        let mut seen = HashSet::new();
        for lb in LEADERBOARDS {
            assert!(lb.id.starts_with("net.orinks.freightfate.lb."));
            assert!(seen.insert(lb.id));
        }
    }

    #[test]
    fn backfill_and_leaderboard_sync_deduplicate_and_respect_integrity() {
        let fake = FakeBackend::new();
        let state = fake.state();
        let mut svc = GameCenterService::with_backend(Box::new(fake.clone()));

        svc.start();
        fake.push_event(GameCenterEvent::Authenticated(sample_player()));
        assert!(svc.poll());

        let count = svc.backfill_achievements(["first_delivery", "first_delivery", "unknown_id"]);
        assert_eq!(count, 1);
        assert_eq!(svc.backfill_achievements(["first_delivery"]), 0);
        assert!(!svc.report_live_unlock("first_delivery"));
        assert!(svc.report_live_unlock("clean_delivery"));

        let mut profile = Profile::new();
        profile.career.total_miles = 1234.6;
        profile.career.deliveries = 7;
        profile.career.total_earnings = 9500.2;
        profile.career.xp = 10_000.0; // level 6
        profile.career.on_time_streak = 4;

        assert_eq!(svc.sync_profile_scores(&profile), 5);
        // Same scores do not resubmit.
        assert_eq!(svc.sync_profile_scores(&profile), 0);

        // Higher miles resubmits only the improved leaderboard.
        profile.career.total_miles = 1500.0;
        assert_eq!(svc.sync_profile_scores(&profile), 1);

        // Modified profiles are ignored.
        let mut modified = Profile::new();
        modified.integrity_modified = true;
        modified.career.total_miles = 999_999.0;
        modified.career.deliveries = 9999;
        assert_eq!(svc.sync_profile_scores(&modified), 0);

        let guard = state.lock().unwrap();
        assert_eq!(guard.reported_achievements.len(), 2);
        assert!(!guard.reported_achievements[0].show_banner);
        assert!(guard.reported_achievements[1].show_banner);
        assert_eq!(guard.submitted_scores.len(), 6);
        drop(guard);

        // Failed GameKit writes clear their dedup entry so subsequent syncs retry.
        fake.push_event(GameCenterEvent::AchievementReported {
            id: "net.orinks.freightfate.ach.first_delivery".into(),
            percent_complete: 100.0,
            error: Some("network error".into()),
        });
        fake.push_event(GameCenterEvent::ScoreSubmitted {
            leaderboard_id: LB_TOTAL_MILES.into(),
            score: 1500,
            error: Some("network error".into()),
        });
        assert!(!svc.poll());
        assert_eq!(svc.backfill_achievements(["first_delivery"]), 1);
        assert_eq!(svc.sync_profile_scores(&profile), 1);
    }
}
