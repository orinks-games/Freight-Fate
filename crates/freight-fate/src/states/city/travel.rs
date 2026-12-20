//! Destination request ("Work me toward a city"), time off,
//! owner-operator region travel pickers, personal road trip mode choice,
//! and optional own-authority home-base relocation.

use std::collections::BTreeMap;

use ff_core::models::business::is_owner_operator;
use ff_core::models::carrier_home_time::CarrierHomeTime;
use ff_core::models::destination_goal::{DestinationGoalEvent, DestinationGoalState};
use ff_core::models::home_base::{can_relocate_home_base, DOMICILE_RELOCATION_FEE};
use ff_core::models::jobs::{
    make_personal_road_trip_job, make_reposition_job, reachable_cities_with,
    PERSONAL_ROAD_TRIP_MAX_MILES,
};
use ff_core::pyfmt::fmt_grouped;
use ff_core::sim::hos::{clock_text, time_of_day};
use ff_core::sim::timezones::to_local;

use crate::app::GameContext;
use crate::impl_state_for_menu;
use crate::meaningful_play::MeaningfulPlayReason;
use crate::states::base::{Label, Menu, MenuCore, MenuItem};
use crate::states::city::{
    cdl_drive_refusal, city_local_zone, launch_driving, profile, profile_mut, record_city_duty,
    DrivingLaunch, LaunchAnnouncement, DRIVE_PHASE_DELIVERY,
};
use crate::states::main_menu_career::{picker_region, region_menu_name};

use super::terminal::at_home_terminal;

/// Reachable cities from `current_city`, grouped by [`picker_region`] key,
/// with sorted `(region_key, Vec<(city_key, miles)>)`.
pub(crate) fn reachable_cities_by_region(ctx: &GameContext) -> Vec<(String, Vec<(String, f64)>)> {
    let p = profile(ctx);
    let here = ctx.world.resolve_city_key(&p.current_city);
    let authority = p.lane_authority();
    let mut by_region: BTreeMap<String, Vec<(String, f64)>> = BTreeMap::new();
    for (dest_key, miles, _) in reachable_cities_with(ctx.world, &here, authority) {
        if dest_key == here {
            continue;
        }
        let Some(city) = ctx.world.cities.get(&dest_key) else {
            continue;
        };
        by_region
            .entry(picker_region(city))
            .or_default()
            .push((dest_key, miles));
    }
    let mut regions: Vec<(String, Vec<(String, f64)>)> = by_region.into_iter().collect();
    for (_, cities) in &mut regions {
        cities.sort_by(|a, b| {
            let name_a = ctx
                .world
                .cities
                .get(&a.0)
                .map_or(a.0.as_str(), |c| c.name.as_str());
            let name_b = ctx
                .world
                .cities
                .get(&b.0)
                .map_or(b.0.as_str(), |c| c.name.as_str());
            name_a.cmp(name_b)
        });
    }
    regions.sort_by_key(|a| region_menu_name(&a.0));
    regions
}

/// Move an own-authority owner-operator's `home_city` and `home_terminal_city`
/// to `current_city` for [`DOMICILE_RELOCATION_FEE`].
pub(crate) fn relocate_home_base_here(ctx: &mut GameContext) -> Result<String, String> {
    let here = {
        let p = profile(ctx);
        if !can_relocate_home_base(
            ctx.world,
            &p.business_status,
            p.base_country(),
            &p.current_city,
            &p.home_city,
            &p.home_terminal_city,
        ) {
            return Err("Home base relocation is not available here.".to_string());
        }
        if p.money() < DOMICILE_RELOCATION_FEE {
            return Err(format!(
                "You need {} dollars to move your home base here.",
                fmt_grouped(DOMICILE_RELOCATION_FEE, 0)
            ));
        }
        ctx.world.resolve_city_key(&p.current_city)
    };
    let spoken = ctx.world.spoken_city(&here, None);
    let balance = {
        let p = profile_mut(ctx);
        p.spend(DOMICILE_RELOCATION_FEE);
        p.home_city = here.clone();
        p.home_terminal_city = here;
        p.dispatch_board_cache = None;
        p.money()
    };
    ctx.mark_meaningful_play(MeaningfulPlayReason::BusinessChanged);
    ctx.save_profile();
    Ok(format!(
        "Home base moved to {spoken} for {} dollars. Balance: {} dollars.",
        fmt_grouped(DOMICILE_RELOCATION_FEE, 0),
        fmt_grouped(balance, 0)
    ))
}

/// Launch an empty tractor drive from the terminal (commercial reposition or
/// off-duty owner-operator personal road trip).
pub(crate) fn launch_empty_drive(ctx: &mut GameContext, dest: &str, personal: bool) {
    if let Some(line) = cdl_drive_refusal(ctx) {
        ctx.audio.play("ui/error");
        ctx.say(&line);
        return;
    }
    // An on-duty move straight after a personal road trip would turn the trip
    // into the commercial reposition it is not allowed to be, and a second
    // road trip would chain past the one-day cap.
    if profile(ctx).hos.personal_travel.blocks_dispatch() {
        ctx.audio.play("ui/error");
        ctx.say(if personal {
            "Sleep or take time off here before another road trip."
        } else {
            "Sleep or take time off here before you drive for work."
        });
        return;
    }
    let world = ctx.world;
    let (job, route) = {
        let p = profile(ctx);
        let job = if personal {
            make_personal_road_trip_job(world, &p.current_city, dest)
        } else {
            make_reposition_job(world, &p.current_city, dest, false, None)
        };
        let route = world
            .supported_route(&p.current_city, dest, None)
            .ok()
            .flatten();
        (job, route)
    };
    let (Some(job), Some(route)) = (job, route) else {
        ctx.audio.play("ui/error");
        ctx.say("No route to that city.");
        return;
    };
    if personal && route.miles() > PERSONAL_ROAD_TRIP_MAX_MILES {
        ctx.audio.play("ui/error");
        let cap = ctx
            .settings
            .distance_text(PERSONAL_ROAD_TRIP_MAX_MILES, false);
        let dist = ctx.settings.distance_text(route.miles(), false);
        let destination = job.spoken_destination();
        ctx.say(&format!(
            "Personal road trips go up to {cap}, about a day's drive. {destination} is {dist} away."
        ));
        return;
    }
    profile_mut(ctx).dispatch_board_cache = None;
    let spoken_dest = job.spoken_destination().to_string();
    let hw = route.highways().first().cloned().unwrap_or_default();
    let dist = ctx.settings.distance_text(route.miles(), false);
    let line = if personal {
        if hw.is_empty() {
            format!("Personal road trip to {spoken_dest}, {dist}. Off duty, no deadline.")
        } else {
            format!("Personal road trip to {spoken_dest}, {dist} on {hw}. Off duty, no deadline.")
        }
    } else {
        format!("Drive without a trailer to {spoken_dest}, {dist} on {hw}. No pay.")
    };
    ctx.mark_meaningful_play(MeaningfulPlayReason::DriveStarted);
    launch_driving(
        ctx,
        DrivingLaunch::new(
            job,
            route,
            DRIVE_PHASE_DELIVERY,
            LaunchAnnouncement::Line(line),
        ),
    );
}

// -- Destination request ("Work me toward a city") ----------------------------------------

/// Manage an existing destination request: change or clear it.
pub struct DestinationGoalMenuState {
    menu: MenuCore<Self>,
}

impl Default for DestinationGoalMenuState {
    fn default() -> Self {
        Self::new()
    }
}

impl DestinationGoalMenuState {
    pub fn new() -> Self {
        DestinationGoalMenuState {
            menu: MenuCore::new("Destination request")
                .with_intro_help("Escape returns to the terminal."),
        }
    }

    fn clear(&mut self, ctx: &mut GameContext) {
        {
            let p = profile_mut(ctx);
            p.hos
                .apply_destination_goal_event(DestinationGoalEvent::Clear);
            p.dispatch_board_cache = None;
        }
        ctx.save_profile();
        ctx.audio.play("ui/notify");
        ctx.say_result_then("Destination request cleared.", |ctx| ctx.pop_state());
    }
}

impl Menu for DestinationGoalMenuState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn announce_entry(&mut self, ctx: &mut GameContext) {
        let p = profile(ctx);
        let prefix = match &p.hos.destination_goal {
            DestinationGoalState::WorkingToward { city } => format!(
                "Destination request: working toward {}. ",
                ctx.world.spoken_city(city, None)
            ),
            DestinationGoalState::Arrived { city } => format!(
                "Destination request: arrived in {}. ",
                ctx.world.spoken_city(city, None)
            ),
            DestinationGoalState::None => "Destination request. ".to_string(),
        };
        let current = self.current_text(ctx);
        ctx.say(&format!("{prefix}{current}"));
    }

    fn build_items(&mut self, _ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        vec![
            MenuItem::new("Change destination request", |_s: &mut Self, ctx| {
                ctx.push_state(DestinationRegionPickerState::new(2));
            })
            .help("Pick any reachable region and city on the map."),
            MenuItem::new("Clear destination request", |s: &mut Self, ctx| {
                s.clear(ctx)
            })
            .help("Stop steering dispatch offers toward a requested city."),
            MenuItem::new("Back to terminal", |s: &mut Self, ctx| s.go_back(ctx)),
        ]
    }
}

impl_state_for_menu!(DestinationGoalMenuState);

/// Pick a region to choose a personal destination request city.
pub struct DestinationRegionPickerState {
    menu: MenuCore<Self>,
    levels_above_terminal: usize,
}

impl DestinationRegionPickerState {
    pub fn new(levels_above_terminal: usize) -> Self {
        DestinationRegionPickerState {
            menu: MenuCore::new("Destination request: pick a region")
                .with_intro_help("Pick a region, then a city. Escape backs out."),
            levels_above_terminal: levels_above_terminal.max(1),
        }
    }
}

impl Menu for DestinationRegionPickerState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let regions = reachable_cities_by_region(ctx);
        let depth = self.levels_above_terminal + 1;
        let mut items: Vec<MenuItem<Self>> = regions
            .into_iter()
            .map(|(region, cities)| {
                let region_label = region_menu_name(&region);
                let count = cities.len();
                let label = format!(
                    "{region_label}, {count} {}",
                    if count == 1 { "city" } else { "cities" }
                );
                let cities_keys: Vec<(String, f64)> = cities;
                let region_clone = region.clone();
                MenuItem::new(label, move |_s: &mut Self, ctx| {
                    ctx.push_state(DestinationCityPickerState::new(
                        region_clone.clone(),
                        cities_keys.clone(),
                        depth,
                    ));
                })
                .help(format!("Cities in {region_label}."))
            })
            .collect();
        items.push(MenuItem::new("Back", |s: &mut Self, ctx| s.go_back(ctx)));
        items
    }
}

impl_state_for_menu!(DestinationRegionPickerState);

/// Pick a city inside a region as the active destination request.
pub struct DestinationCityPickerState {
    menu: MenuCore<Self>,
    cities: Vec<(String, f64)>,
    levels_above_terminal: usize,
}

impl DestinationCityPickerState {
    pub fn new(region: String, cities: Vec<(String, f64)>, levels_above_terminal: usize) -> Self {
        let title = format!("Destination request: {}", region_menu_name(&region));
        DestinationCityPickerState {
            menu: MenuCore::new(&title).with_intro_help("Escape picks another region."),
            cities,
            levels_above_terminal: levels_above_terminal.max(2),
        }
    }

    fn pick(&mut self, ctx: &mut GameContext, dest: &str) {
        let (dest_key, here_key) = {
            let p = profile(ctx);
            (
                ctx.world.resolve_city_key(dest),
                ctx.world.resolve_city_key(&p.current_city),
            )
        };
        let arrived = dest_key == here_key;
        {
            let p = profile_mut(ctx);
            p.hos
                .apply_destination_goal_event(DestinationGoalEvent::SetGoal {
                    city: dest_key.clone(),
                    current_city: here_key,
                });
            p.dispatch_board_cache = None;
        }
        ctx.save_profile();
        ctx.audio.play("ui/notify");
        let spoken = ctx.world.spoken_city(&dest_key, None);
        let msg = if arrived {
            format!("Destination request set to {spoken}. You are already there.")
        } else {
            format!("Destination request set to {spoken}.")
        };
        let pops = self.levels_above_terminal;
        ctx.say_result_then(&msg, |ctx| {
            for _ in 0..(pops - 1) {
                ctx.pop_state_with(true, false);
            }
            ctx.pop_state();
        });
    }
}

impl Menu for DestinationCityPickerState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let mut items: Vec<MenuItem<Self>> = self
            .cities
            .iter()
            .map(|(key, miles)| {
                let spoken = ctx.world.spoken_city(key, Some(true));
                let dist = ctx.settings.distance_text(*miles, false);
                let label = format!("{spoken}, {dist}");
                let dest = key.clone();
                MenuItem::new(label, move |s: &mut Self, ctx| s.pick(ctx, &dest))
                    .help(format!("Work dispatch loads toward {spoken}."))
            })
            .collect();
        items.push(MenuItem::new("Back to regions", |s: &mut Self, ctx| {
            s.go_back(ctx)
        }));
        items
    }
}

impl_state_for_menu!(DestinationCityPickerState);

// -- Take time off here -------------------------------------------------------------------

/// Multi-day time off in a destination city or at home, with optional
/// own-authority home-base relocation.
pub struct TimeOffState {
    menu: MenuCore<Self>,
    relocate_armed: bool,
    /// Opened from the home menu: the line names the home city, and the
    /// screen goes back to home rather than to the terminal.
    at_home: bool,
}

impl Default for TimeOffState {
    fn default() -> Self {
        Self::new()
    }
}

impl TimeOffState {
    pub fn new() -> Self {
        TimeOffState {
            menu: MenuCore::new("Take time off here")
                .with_intro_help("Escape returns to the terminal."),
            relocate_armed: false,
            at_home: false,
        }
    }

    /// The screen opened from the home menu.
    pub fn at_home() -> Self {
        TimeOffState {
            menu: MenuCore::new("Take time off here").with_intro_help("Escape goes back."),
            relocate_armed: false,
            at_home: true,
        }
    }

    fn take_days(&mut self, ctx: &mut GameContext, days: u32) {
        self.relocate_armed = false;
        let hours = f64::from(days) * 24.0;
        let world = ctx.world;
        let at_home = self.at_home;
        let (was_blocked, cycle_before, before_fatigue, start, end, city_key) = {
            let p = profile_mut(ctx);
            let was_blocked = p.hos.personal_travel.blocks_dispatch();
            let cycle_before = p.hos.cycle_used_min();
            let before_fatigue = p.fatigue;
            let start = p.game_hours;
            p.game_hours += hours;
            (
                was_blocked,
                cycle_before,
                before_fatigue,
                start,
                p.game_hours,
                // At home the driver is in the home city, wherever the
                // truck is parked.
                world.resolve_city_key(p.driver_city()),
            )
        };
        record_city_duty(ctx, "off_duty", start, end, "time off");
        let cycle_restarted = {
            let p = profile_mut(ctx);
            p.hos.take_time_off(hours);
            p.fatigue = 0.0;
            let restarted = p.hos.cycle_restarted_since(cycle_before);
            p.hos
                .apply_destination_goal_event(DestinationGoalEvent::TimeOffFinished);
            p.dispatch_board_cache = None;
            let market_day = p.market_day();
            p.market.advance_to(market_day);
            restarted
        };
        ctx.save_profile();
        ctx.audio.play("ui/notify");
        // The same home test as a night's sleep at the terminal.
        let home_for_badges =
            profile(ctx).carrier_home_time() != CarrierHomeTime::Working || at_home_terminal(ctx);
        let zone = city_local_zone(ctx);
        let local_hour = to_local(profile(ctx).game_hours, zone).rem_euclid(24.0);
        let city_spoken = ctx.world.spoken_city(&city_key, None);
        let day_word = if days == 1 { "day" } else { "days" };
        let cycle_note = if cycle_restarted
            && ff_core::sim::hos::cycle_limit(&ctx.settings.hos_mode).is_some()
        {
            " Weekly hours reset."
        } else {
            ""
        };
        let board_note = if was_blocked && !at_home {
            " Dispatch board open."
        } else {
            ""
        };
        let msg = format!(
            "Took {days} {day_word} off in {city_spoken}. It is {}, {}. Fully rested.{cycle_note}{board_note}",
            clock_text(local_hour),
            time_of_day(local_hour)
        );
        // Badges queue behind the result line, as after a night's sleep,
        // rather than being cut off by it.
        ctx.say_result_then(&msg, |ctx| {
            if ff_core::sim::alertness::Alertness::from_fatigue(before_fatigue)
                < ff_core::sim::alertness::Alertness::Severe
            {
                ctx.award_achievement("sleep_before_exhaustion");
            }
            ctx.award_restart_badges(home_for_badges);
            ctx.pop_state()
        });
    }

    fn relocate_here(&mut self, ctx: &mut GameContext) {
        if !self.relocate_armed {
            self.relocate_armed = true;
            let here = ctx.world.spoken_city(&profile(ctx).current_city, None);
            ctx.audio.play("ui/warning");
            if ctx.touch_hints() {
                ctx.say(&format!(
                    "Move your home base to {here} for {} dollars? Double tap again to confirm.",
                    fmt_grouped(DOMICILE_RELOCATION_FEE, 0)
                ));
            } else {
                ctx.say(&format!(
                    "Move your home base to {here} for {} dollars? Press Enter again to confirm.",
                    fmt_grouped(DOMICILE_RELOCATION_FEE, 0)
                ));
            }
            return;
        }
        self.relocate_armed = false;
        match relocate_home_base_here(ctx) {
            Ok(msg) => {
                ctx.audio.play("ui/notify");
                ctx.say_result_then(&msg, |ctx| self.refresh(ctx, true));
            }
            Err(err) => {
                ctx.audio.play("ui/error");
                ctx.say(&err);
            }
        }
    }

    fn clear_goal(&mut self, ctx: &mut GameContext) {
        self.relocate_armed = false;
        {
            let p = profile_mut(ctx);
            p.hos
                .apply_destination_goal_event(DestinationGoalEvent::Clear);
            p.dispatch_board_cache = None;
        }
        ctx.save_profile();
        ctx.audio.play("ui/notify");
        ctx.say_result_then("Destination request cleared.", |ctx| ctx.pop_state());
    }
}

impl Menu for TimeOffState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn move_by(&mut self, ctx: &mut GameContext, delta: i64) {
        self.relocate_armed = false;
        let core = self.menu_mut();
        if core.items.is_empty() {
            return;
        }
        let n = core.items.len() as i64;
        core.index = ((core.index as i64 + delta).rem_euclid(n)) as usize;
        ctx.audio.play("ui/menu_move");
        self.speak_current(ctx);
    }

    fn jump(&mut self, ctx: &mut GameContext, index: usize) {
        self.relocate_armed = false;
        let core = self.menu_mut();
        if core.items.is_empty() {
            return;
        }
        core.index = index.min(core.items.len() - 1);
        ctx.audio.play("ui/menu_move");
        self.speak_current(ctx);
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let p = profile(ctx);
        // Weekly hours are named only under the full rules: Relaxed has
        // none (Orinks, 2026-12-09).
        let weekly = ff_core::sim::hos::cycle_limit(&ctx.settings.hos_mode).is_some();
        let mut items = vec![
            MenuItem::new("Take 1 day off: 24 hours", |s: &mut Self, ctx| {
                s.take_days(ctx, 1)
            })
            .help("Advance 24 hours with full rest."),
            if weekly {
                MenuItem::new(
                    "Take 2 days off: 48 hours, resets weekly hours",
                    |s: &mut Self, ctx| s.take_days(ctx, 2),
                )
                .help("Advance 48 hours with full rest. Resets your weekly hours.")
            } else {
                MenuItem::new("Take 2 days off: 48 hours", |s: &mut Self, ctx| {
                    s.take_days(ctx, 2)
                })
                .help("Advance 48 hours with full rest.")
            },
            if weekly {
                MenuItem::new(
                    "Take 3 days off: 72 hours, resets weekly hours",
                    |s: &mut Self, ctx| s.take_days(ctx, 3),
                )
                .help("Advance 72 hours with full rest. Resets your weekly hours.")
            } else {
                MenuItem::new("Take 3 days off: 72 hours", |s: &mut Self, ctx| {
                    s.take_days(ctx, 3)
                })
                .help("Advance 72 hours with full rest.")
            },
        ];
        if can_relocate_home_base(
            ctx.world,
            &p.business_status,
            p.base_country(),
            &p.current_city,
            &p.home_city,
            &p.home_terminal_city,
        ) {
            let city = ctx.world.spoken_city(&p.current_city, None);
            let fee = fmt_grouped(DOMICILE_RELOCATION_FEE, 0);
            items.push(
                MenuItem::new(
                    Label::dynamic(move |s: &Self, ctx| {
                        if s.relocate_armed && ctx.touch_hints() {
                            format!("Move home base to {city}: double tap again to confirm")
                        } else if s.relocate_armed {
                            format!("Move home base to {city}: press Enter again to confirm")
                        } else {
                            format!("Move home base to {city}: {fee} dollars")
                        }
                    }),
                    |s: &mut Self, ctx| s.relocate_here(ctx),
                )
                .help("Relocate your own-authority home base and terminal to this city."),
            );
        }
        if p.hos.destination_goal.arrived_city().is_some() {
            items.push(
                MenuItem::new("Clear destination request", |s: &mut Self, ctx| {
                    s.clear_goal(ctx)
                })
                .help("Clear your destination request without waiting."),
            );
        }
        let back = if self.at_home {
            "Back"
        } else {
            "Back to terminal"
        };
        items.push(MenuItem::new(back, |s: &mut Self, ctx| {
            s.relocate_armed = false;
            s.go_back(ctx);
        }));
        items
    }
}

impl_state_for_menu!(TimeOffState);

// -- Owner-operator open-map travel & personal road trip mode -----------------------------

/// Region picker when driving empty across the map (owner-operators only).
pub struct BobtailRegionPickerState {
    menu: MenuCore<Self>,
}

impl Default for BobtailRegionPickerState {
    fn default() -> Self {
        Self::new()
    }
}

impl BobtailRegionPickerState {
    pub fn new() -> Self {
        BobtailRegionPickerState {
            menu: MenuCore::new("Browse cities by region").with_intro_help("Escape goes back."),
        }
    }
}

impl Menu for BobtailRegionPickerState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let regions = reachable_cities_by_region(ctx);
        let mut items: Vec<MenuItem<Self>> = regions
            .into_iter()
            .map(|(region, cities)| {
                let region_label = region_menu_name(&region);
                let count = cities.len();
                let label = format!(
                    "{region_label}, {count} {}",
                    if count == 1 { "city" } else { "cities" }
                );
                let r_clone = region.clone();
                MenuItem::new(label, move |_s: &mut Self, ctx| {
                    ctx.push_state(BobtailCityPickerState::new(r_clone.clone(), cities.clone()));
                })
                .help(format!("Cities in {region_label}."))
            })
            .collect();
        items.push(MenuItem::new("Back", |s: &mut Self, ctx| s.go_back(ctx)));
        items
    }
}

impl_state_for_menu!(BobtailRegionPickerState);

/// City picker inside a region for open-map empty travel.
pub struct BobtailCityPickerState {
    menu: MenuCore<Self>,
    cities: Vec<(String, f64)>,
}

impl BobtailCityPickerState {
    pub fn new(region: String, cities: Vec<(String, f64)>) -> Self {
        let title = format!("Drive empty: {}", region_menu_name(&region));
        BobtailCityPickerState {
            menu: MenuCore::new(&title).with_intro_help("Escape goes back."),
            cities,
        }
    }

    fn choose(&mut self, ctx: &mut GameContext, dest: &str) {
        if let Some(line) = cdl_drive_refusal(ctx) {
            ctx.audio.play("ui/error");
            ctx.say(&line);
            return;
        }
        if is_owner_operator(&profile(ctx).business_status) {
            ctx.push_state(BobtailModeState::new(ctx, dest));
        } else {
            launch_empty_drive(ctx, dest, false);
        }
    }
}

impl Menu for BobtailCityPickerState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let mut items: Vec<MenuItem<Self>> = self
            .cities
            .iter()
            .map(|(key, miles)| {
                let spoken = ctx.world.spoken_city(key, Some(true));
                let dist = ctx.settings.distance_text(*miles, false);
                let label = format!("{spoken}, {dist} empty");
                let dest = key.clone();
                MenuItem::new(label, move |s: &mut Self, ctx| s.choose(ctx, &dest))
                    .help(format!("Choose empty travel mode to {spoken}."))
            })
            .collect();
        items.push(MenuItem::new("Back to regions", |s: &mut Self, ctx| {
            s.go_back(ctx)
        }));
        items
    }
}

impl_state_for_menu!(BobtailCityPickerState);

/// Choose commercial on-duty reposition vs off-duty personal road trip.
pub struct BobtailModeState {
    menu: MenuCore<Self>,
    dest: String,
}

impl BobtailModeState {
    pub fn new(ctx: &GameContext, dest: &str) -> Self {
        let dest_key = ctx.world.resolve_city_key(dest);
        let spoken = ctx.world.spoken_city(&dest_key, None);
        let title = format!("Drive without a trailer to {spoken}");
        BobtailModeState {
            menu: MenuCore::new(&title).with_intro_help("Escape goes back."),
            dest: dest_key,
        }
    }
}

impl Menu for BobtailModeState {
    fn menu(&self) -> &MenuCore<Self> {
        &self.menu
    }

    fn menu_mut(&mut self) -> &mut MenuCore<Self> {
        &mut self.menu
    }

    fn build_items(&mut self, ctx: &mut GameContext) -> Vec<MenuItem<Self>> {
        let cap = ctx
            .settings
            .distance_text(PERSONAL_ROAD_TRIP_MAX_MILES, false);
        vec![
            MenuItem::new("Empty reposition, uses driving hours", |s: &mut Self, ctx| {
                launch_empty_drive(ctx, &s.dest, false);
            })
            .help(
                "Commercial empty move. Costs fuel and hours of service. Opens the destination dispatch board on arrival.",
            ),
            MenuItem::new("Personal road trip, uses no hours", |s: &mut Self, ctx| {
                launch_empty_drive(ctx, &s.dest, true);
            })
            .help(format!(
                "Off-duty personal travel, up to {cap}. No deadline and no hours of service used. Fuel, fatigue, weather, and traffic stay active; sleep or take time off in town before driving again."
            )),
            MenuItem::new("Back", |s: &mut Self, ctx| s.go_back(ctx)),
        ]
    }
}

impl_state_for_menu!(BobtailModeState);
